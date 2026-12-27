//! Legalise's field clause: a field access that name lookup from the receiver's static type
//! would bind to another field, or to none, is written so that it finds the field.
//!
//! - A field of the same name declared in a class between the receiver's type and the
//!   field's declaring class hides it (JLS §8.3), and a private field is no member of a
//!   subclass or of a type variable's bound (§8.2): the receiver is cast to the declaring
//!   class, `((Declaring) recv).f`.
//! - A protected field of another package may be reached only through the class the code is
//!   in or a subclass (JLS §6.6.2.1), which that cast is not. On `this` the access is
//!   `super.f` when lookup from the superclass finds the field; otherwise it is left as it
//!   is (the alias table renames what hides it, `docs/DECOMPILE.md` §2).
//! - A static field that a field of the class the reference names hides is named through
//!   its declaring class.
//!
//! The lookup is followed through the superclass chain while the classes are ones the
//! program defines (whose fields it knows by name); an access whose chain leaves them
//! before reaching the declaring class is left as it is. Names are the printed ones
//! (`docs/DECOMPILE.md` §8, "Legalise and printed names"): the accessed field's alias
//! against each class's fields under their aliases, so that a field the alias table renamed
//! to the name of a field of a class in between is seen as javac sees it; which field the
//! access means stays the model's resolution of the reference.
//!
//! **Cost.** Each class's fields are indexed by printed name once per run (charged to the
//! fuel with the class's field count), so that a class of the chain costs one lookup, and
//! the answer is remembered per field and class the lookup starts from: the work grows with
//! the accesses and the fields, not with their product.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{Expr, ExprKind, JType, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, FieldId, Subtype, TypeId};

use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::walk;

/// How many superclasses the lookup follows.
const MAX_CHAIN: usize = 64;

/// The class that declares field `f` (resolution from the class the reference names).
fn declaring(cx: &Cx<'_>, f: FieldId) -> Option<TypeId> {
    cx.program().resolve_field_decl(f).map(|(t, _)| t)
}

/// What one run of the clause learnt, shared by the bodies and initialisers it rewrites:
/// each class's printed field names, and the answers of [`hidden`] by field and starting
/// class.
#[derive(Default)]
struct Lookups {
    names: BTreeMap<TypeId, BTreeSet<Box<str>>>,
    hidden: BTreeMap<(FieldId, TypeId), Option<bool>>,
}

impl Lookups {
    /// Whether class `ty` (defined by `def`) declares a field printed as `name`; its names
    /// are indexed on the first question, charging its field count to the fuel.
    fn declares(
        &mut self,
        cx: &Cx<'_>,
        ty: TypeId,
        def: &dexrs_model::ClassDef,
        name: &str,
    ) -> bool {
        self.names
            .entry(ty)
            .or_insert_with(|| {
                cx.charge(def.fields.len() as u64);
                let symbols = cx.symbols();
                let aliases = cx.facts.plan.aliases();
                def.fields
                    .iter()
                    .map(|fd| aliases.field_name(symbols, fd.id).into())
                    .collect()
            })
            .contains(name)
    }
}

/// Whether name lookup of `f`'s printed name from class `from` finds a field another class
/// than `decl` declares first. Remembered per `f` and `from` (`decl` is `f`'s declaring
/// class).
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
    let program = cx.program();
    let mut cur = Some(from);
    for _ in 0..MAX_CHAIN {
        let ty = cur?;
        if ty == decl {
            return Some(false);
        }
        let def = program.class(ty)?;
        if lookups.declares(cx, ty, def, name) {
            return Some(true);
        }
        // An interface constant of the same name is found as well (JLS §8.3.3): left alone.
        cur = def.superclass;
    }
    None
}

/// The access flags the program declares field `f` with.
fn access(cx: &Cx<'_>, f: FieldId) -> Option<AccessFlags> {
    cx.program().resolve_field_decl(f).map(|(_, d)| d.access)
}

/// The package part of class `ty`'s descriptor.
fn package<'a>(cx: &Cx<'a>, ty: TypeId) -> &'a str {
    let d = cx.symbols().type_desc(ty);
    d.rfind('/').and_then(|i| d.get(..i)).unwrap_or("")
}

/// Names static field `field` through the class that declares it when lookup from the class
/// the reference names would find another field.
fn name_static(cx: &Cx<'_>, lookups: &mut Lookups, field: &mut FieldId) -> bool {
    let symbols = cx.symbols();
    let (Some(sym), Some(decl)) = (symbols.get_field(*field), declaring(cx, *field)) else {
        return false;
    };
    if sym.class == decl || hidden(cx, lookups, *field, sym.class, decl) != Some(true) {
        return false;
    }
    let Some(own) = symbols.find_field(decl, sym.name, sym.ty) else {
        return false;
    };
    *field = own;
    true
}

/// Casts the receiver of field access `e`, or makes it `super`, when lookup would find
/// another field or none.
fn rewrite_expr(cx: &Cx<'_>, lookups: &mut Lookups, e: &mut Expr) -> bool {
    if let ExprKind::Field { obj: None, field } = &mut e.kind {
        return name_static(cx, lookups, field);
    }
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
    let on_this = matches!(obj.kind, ExprKind::This);
    if on_this && cx.class.ty == decl {
        return false;
    }
    let Some(recv) = cx.sure_type(obj) else {
        return false;
    };
    let flags = access(cx, *field);
    let private = flags.is_some_and(AccessFlags::is_private);
    let variable = matches!(recv, JType::TypeVar { .. } | JType::Intersection(_));
    let Some(from) = cx.erased_class(&recv) else {
        return false;
    };
    if private && (variable || from != decl) {
        // Only a receiver known to be of the declaring class has the field; the cast of
        // one that is not would not compile or could fail.
        if from != decl && cx.program().is_subtype(from, decl) != Subtype::Yes {
            return false;
        }
    } else if from == decl || hidden(cx, lookups, *field, from, decl) != Some(true) {
        return false;
    } else if flags.is_some_and(AccessFlags::is_protected)
        && package(cx, cx.class.ty) != package(cx, decl)
    {
        // The cast would reach the field from outside the class's own hierarchy.
        let sup = cx.program().superclass(cx.class.ty);
        let found =
            on_this && sup.is_some_and(|s| hidden(cx, lookups, *field, s, decl) == Some(false));
        if found {
            obj.kind = ExprKind::Super;
        }
        return found;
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
        |m| walk::any_expr(&m.body.stmts, |e| matches!(e.kind, ExprKind::Field { .. })),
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
