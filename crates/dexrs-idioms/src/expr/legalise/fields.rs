//! Legalise's field clause: a field access that name lookup from the receiver's static type
//! would bind to another field (a field of the same name declared in a class between the
//! receiver's type and the field's declaring class hides it, JLS §8.3) is written through a
//! cast of the receiver to the declaring class, `((Declaring) recv).f`.
//!
//! The lookup is followed through the superclass chain while the classes are ones the
//! program defines (whose fields it knows by name); an access whose chain leaves them
//! before reaching the declaring class is left as it is. Names are the printed ones
//! (`docs/DECOMPILE.md` §8, "Legalise and printed names"): the accessed field's alias
//! against each class's fields under their aliases, so that a field the alias table renamed
//! to the name of a field of a class in between is seen as javac sees it; which field the
//! access means stays the model's resolution of the reference. A field of the accessed
//! field's DEX name counts too: it can only add a cast, and keeps the output with no plugin
//! what it was before lookups went by printed names (the plan's own renames, `f<id>`, are
//! where the two lookups differ).
//!
//! **Cost.** Each class's fields are indexed by name once per run (printed and DEX names,
//! charged to the fuel with the class's field count), so that a class of the chain costs one
//! lookup, and the answer is remembered per field and class the lookup starts from: the
//! work grows with the accesses and the fields, not with their product.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{Expr, ExprKind, JType, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{FieldId, TypeId};

use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::util::{cast, field_name};
use crate::facts::UnitFacts;
use crate::walk;

/// How many superclasses the lookup follows.
const MAX_CHAIN: usize = 64;

/// The class that declares field `f` (resolution from the class the reference names).
fn declaring(cx: &Cx<'_>, f: FieldId) -> Option<TypeId> {
    cx.program().resolve_field_decl(f).map(|(t, _)| t)
}

/// One DEX class's field names: printed (under their aliases) and DEX.
#[derive(Default)]
struct FieldNames {
    printed: BTreeSet<Box<str>>,
    dex: BTreeSet<Box<str>>,
}

/// What one run of the clause learnt, shared by the bodies and initialisers it rewrites:
/// each class's field names, and the answers of [`hidden`] by field and starting class.
#[derive(Default)]
struct Lookups {
    names: BTreeMap<TypeId, FieldNames>,
    hidden: BTreeMap<(FieldId, TypeId), Option<bool>>,
}

impl Lookups {
    /// Whether class `ty` (defined by `def`) declares a field printed as `name` or, with
    /// `dex`, one whose DEX name is `dex`; its names are indexed on the first question,
    /// charging its field count to the fuel.
    fn declares(
        &mut self,
        cx: &Cx<'_>,
        ty: TypeId,
        def: &dexrs_model::ClassDef,
        name: &str,
        dex: Option<&str>,
    ) -> bool {
        let index = self.names.entry(ty).or_insert_with(|| {
            cx.charge(def.fields.len() as u64);
            let symbols = cx.symbols();
            let aliases = cx.facts.plan.aliases();
            let mut out = FieldNames::default();
            for fd in &def.fields {
                out.printed
                    .insert(aliases.field_name(symbols, fd.id).into());
                if let Some(d) = field_name(symbols, fd.id) {
                    out.dex.insert(d.into());
                }
            }
            out
        });
        index.printed.contains(name) || dex.is_some_and(|d| index.dex.contains(d))
    }
}

/// Whether name lookup of `f`'s printed name (or its DEX name) from class `from` finds a
/// field another class than `decl` declares first. Remembered per `f` and `from` (`decl`
/// is `f`'s declaring class).
fn hidden(
    cx: &Cx<'_>,
    lookups: &mut Lookups,
    f: FieldId,
    from: TypeId,
    decl: TypeId,
) -> Option<bool> {
    if let Some(r) = lookups.hidden.get(&(f, from)) {
        return *r;
    }
    let r = hidden_uncached(cx, lookups, f, from, decl);
    lookups.hidden.insert((f, from), r);
    r
}

/// [`hidden`], computed.
fn hidden_uncached(
    cx: &Cx<'_>,
    lookups: &mut Lookups,
    f: FieldId,
    from: TypeId,
    decl: TypeId,
) -> Option<bool> {
    let symbols = cx.symbols();
    symbols.get_field(f)?;
    let name = cx.facts.plan.aliases().field_name(symbols, f);
    let dex = field_name(symbols, f);
    let program = cx.program();
    let mut cur = Some(from);
    for _ in 0..MAX_CHAIN {
        let ty = cur?;
        if ty == decl {
            return Some(false);
        }
        let def = program.class(ty)?;
        if lookups.declares(cx, ty, def, name, dex) {
            return Some(true);
        }
        // An interface constant of the same name is found as well (JLS §8.3.3): left alone.
        cur = def.superclass;
    }
    None
}

/// Casts the receiver of field access `e` when lookup would find another field.
fn rewrite_expr(cx: &Cx<'_>, lookups: &mut Lookups, e: &mut Expr) -> bool {
    let ExprKind::Field {
        obj: Some(obj),
        field,
    } = &mut e.kind
    else {
        return false;
    };
    if matches!(obj.kind, ExprKind::Super | ExprKind::OuterSuper(_)) {
        return false;
    }
    let Some(decl) = declaring(cx, *field) else {
        return false;
    };
    if matches!(obj.kind, ExprKind::This) && cx.class.ty == decl {
        return false;
    }
    let Some(recv) = cx.sure_type(obj) else {
        return false;
    };
    let Some(from) = cx.erased_class(&recv) else {
        return false;
    };
    if from == decl || hidden(cx, lookups, *field, from, decl) != Some(true) {
        return false;
    }
    let old = walk::take_expr(obj);
    walk::replace_expr(obj, cast(JType::class(decl), old));
    true
}

/// Runs the clause over every body and initialiser of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let mut lookups = Lookups::default();
    let a = rewrite_code(
        unit,
        facts,
        fuel,
        |m| {
            walk::any_expr(&m.body.stmts, |e| {
                matches!(e.kind, ExprKind::Field { obj: Some(_), .. })
            })
        },
        super::rewrites_synth,
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            walk::rewrite_exprs(stmts, |e| rewrite_expr(cx, &mut lookups, e)).changed
        },
    );
    let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
        let cx: &Cx<'_> = cx;
        walk::rewrite_expr_tree(e, |x| rewrite_expr(cx, &mut lookups, x)).changed
    });
    a | b
}
