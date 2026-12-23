//! Enums (`docs/DECOMPILE.md` §8): a class extending `java.lang.Enum` whose `<clinit>`
//! builds its constants and the array of them into one static field, recognised by that
//! shape and never by member names, which R8 renames: the name and ordinal constructor
//! parameters, constant bodies in anonymous subclasses, constants built through access
//! constructors.
//!
//! **Condition.** The class is `ACC_ENUM`, extends `java.lang.Enum`, and its `<clinit>`
//! starts with one store per `ACC_ENUM` field, in ordinal order (`A = new E("A", 0, ..)`,
//! or R8's `E e = new E("A", 0, ..); A = e;`), each creating the enum or an `ACC_ENUM`
//! anonymous subclass of the unit (or any other subclass that only that creation names:
//! R8's bodies stripped of their annotations, kotlinc's named entry classes without
//! `ACC_ENUM`) through constructors that only delegate down to a
//! constructor of the enum taking the name and ordinal first and passing them to
//! `Enum(String, int)` (or, R8's propagation into an enum's one constant, passing that
//! constant's own name or ordinal, or both, as literals); a creation of the enum that
//! `<clinit>` keeps in a local stored in no field (a constant whose field R8 or Redex
//! removed), is a constant printed under its name ([`JEnumConstantNamed`]) when Java can
//! declare that name, and what `<clinit>` reads of the local after the constants' array
//! (`map.put(1, l)`) becomes `valueOf(name)`; R8 may have inlined trivial constructors, so
//! an enum without constructors is created through `Enum(String, int)` directly, and a
//! subclass through the enum's constructor; the name is the one the constant's field
//! prints under (an R8-renamed field would change `name()`: left alone until the alias
//! table names such fields), the ordinal its position, the other arguments need no
//! variable of `<clinit>`. A delegating constructor's argument may compute from its
//! parameters (Kotlin's `$default` constructor: `(mask & 1) == 0 ? z : false`) when every
//! argument of the creation is pure and the computation over them is a constant choice
//! (`int` and `boolean` operators on literals); the constant then passes the chosen value,
//! and an enum's synthetic constructor only `<clinit>` calls is hidden. Before and between
//! the constants, d8's hoisted argument values (`Integer num = Integer.valueOf(0); Class
//! cls = Integer.TYPE;`, reused through register copies) are declarations of a literal, a
//! class literal, a boxing call of a literal or a static final field of a framework class,
//! or a static final field of another program class when the next constant reads every
//! such pending value first and in their order (its class's initialiser runs where it ran),
//! read in the constants' arguments in place of their variables (a constant may also reach
//! its field through copies, `T l = new ..; T l2 = l; F = l2;`); none may be read after the
//! constants. Then the array
//! of the constants in order goes into a static field of type `E[]`, whatever its name
//! (javac's `$VALUES`): directly, from a static method of the class returning it (javac's
//! `$values()`, which only `<clinit>` calls, also through a local, `E[] a = $values(); F =
//! a;`), or through R8's local (`E[] a = new E[n]; a[0] = A; ..; F = a;`), or kotlinc's
//! (before 1.9) local allocated before the constants, each constant stored into it right
//! after its field (`E[] a = new E[n]; E l = new E(..); A = l; a[0] = l; ..; F = a;`), or
//! Redex's local filled by `System.arraycopy(new E[]{..}, 0, a, at, len);` runs. A constant
//! may also be created through Redex's static creating method of the enum, `return new E(p0,
//! p1, ..);`, which only `<clinit>` may call (it is then hidden). When an IR stage
//! cleaned `<clinit>` (`docs/DEOBF.md` §6.2, §7.1), folding the call of `$values()` into the
//! array it returns and removing it, the array is stored directly, and the static method
//! of the class without parameters that returns that array, which only `<clinit>`'s
//! original code called and no printed code calls, is still its method. After it, kotlinc
//! (1.9 and later) stores `$ENTRIES = EnumEntriesKt.enumEntries(a)` (R8: `e = wq.b.a(d)`):
//! a statement `G = s(a);` storing into a static synthetic field of the class the result of
//! a static call whose one argument is the array (its local or its field) stays in the
//! static block with the array read as `values()`, when `s` only keeps it: on the lifted IR
//! (bounded, charged to the fuel) `s` passes its parameter only to one constructor called on
//! a new instance, which only stores it into a private final field of its own class (any
//! other callee, one without code included, is a refusal: `values()` is a copy, the same
//! constants in a new array). Every constructor of the enum is structured and uses the name and
//! ordinal parameters only to pass them on. Members with the generated bodies of `values()`
//! (`return (E[]) F.clone();`) and `valueOf(String)` (`return (E) Enum.valueOf(E.class,
//! s);`) are recognised whatever their names; a member named so without that body would
//! clash with the one javac generates. The array field is read only by the enum's own code,
//! and only as `F.clone()`, `F[i]`, `F.length` or `for (x : F)`, which `values()` (a copy)
//! can stand for. When any of this fails the enum is left alone, and the class-level
//! fallback of `docs/DECOMPILE.md` §11 prints it.
//!
//! **Rewrite.** The constants become [`JEnumConstant`]s in ordinal order with the remaining
//! arguments and, for a subclass, its body; their fields, the array field, its method and
//! the generated members are hidden ([`HideKind::EnumSupport`]), except a renamed generated
//! member that something calls, which stays an ordinary member whose body calls `values()`
//! or `valueOf(..)`; the constant statements and the array store leave `<clinit>`; the
//! enum's reads of the array call `values()` (a call of the member javac generates, which
//! has no method id when R8 removed it: an `ExprKind::SynthCall` of the enum named
//! `values`); every constructor loses the name and ordinal parameters, its
//! `Enum(String, int)` call is kept and marked implicit, and a `this(..)` call drops the
//! two arguments.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Expr, ExprKind, HiddenReason, HideKind, JEnumConstant, JEnumConstantNamed, JType, JavaFold,
    Literal, LocalId, MemberAst, MemberKey, MethodAst, Stmt, UnitAst,
};
use dexrs_ir::{Def, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{ClassId, FieldId, MethodId, TypeId};

use super::util::{self, Where};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::walk;

/// The enums pass.
pub(crate) struct Enums;

/// The registered value.
pub(crate) static ENUMS: Enums = Enums;

/// A member javac generates for an enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Generated {
    /// `static E[] values()`.
    Values,
    /// `static E valueOf(String)`.
    ValueOf,
}

/// Where `<clinit>` stores the array of the constants.
#[derive(Debug)]
struct ArrayStore {
    /// The static field.
    field: FieldId,
    /// How many statements, from the end of the constants, build and store it.
    used: usize,
    /// The static method of the class that returns it (javac's `$values()`), if any.
    source: Option<MethodId>,
    /// The local R8 builds it in, if any.
    local: Option<LocalId>,
}

/// One recovered constant.
#[derive(Debug)]
struct Constant {
    /// Its `ACC_ENUM` field; `None` for a constant whose field R8 or Redex removed, which
    /// prints under [`name`](Self::name) ([`dexrs_ast::JEnumConstantNamed`]).
    field: Option<FieldId>,
    /// The name `<clinit>` passes, which `name()` returns.
    name: String,
    /// The local of `<clinit>` holding a constant without a field, which only the array of
    /// the constants reads.
    local: Option<LocalId>,
    ctor: MethodId,
    args: Vec<Expr>,
    body: Option<(usize, ClassId)>,
}

/// A constant as the array of the constants holds it: its field, or the local of
/// `<clinit>` holding a constant without a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Field(FieldId),
    Local(LocalId),
    /// A creation of a constant without a field in the array itself (`plan` proved it).
    Inline,
}

/// The rewrite of one enum, proved.
#[derive(Debug)]
struct Plan {
    class: usize,
    constants: Vec<Constant>,
    /// How many leading statements of `<clinit>` the constants and `$VALUES` take.
    clinit_stmts: usize,
    clinit: MethodId,
    values_field: Option<FieldId>,
    /// The methods of the enum (`<clinit>` among them) whose reads of the array become
    /// `values()`.
    readers: Vec<MethodId>,
    /// The generated members R8 renamed that something calls: kept, calling the generated
    /// one.
    renamed: Vec<(MethodId, Generated)>,
    support: Vec<MethodId>,
    /// R8's locals holding a constant, read later: replaced by the constant's field.
    shared: BTreeMap<LocalId, FieldId>,
    /// The locals holding a constant without a field that are read after the array, with the
    /// `valueOf(name)` each read becomes.
    named_reads: BTreeMap<LocalId, Expr>,
    /// The local the array was built in, when kotlinc's `$ENTRIES` store still reads it:
    /// replaced by `values()`.
    array_local: Option<LocalId>,
}

impl ClassPass for Enums {
    const NAME: &'static str = "enums";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let enum_ty = util::lookup_type(facts, "Ljava/lang/Enum;");
        let candidates: Vec<usize> = unit
            .classes
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.kind == dexrs_ast::JClassKind::Enum
                    && c.enum_constants.is_empty()
                    && c.hidden.is_none()
                    && enum_ty.is_some()
                    && facts.program.class(c.ty).and_then(|d| d.superclass) == enum_ty
            })
            .map(|(i, _)| i)
            .collect();
        if candidates.is_empty() {
            return false;
        }
        // One walk of the unit, charged once, gives every candidate's facts: positions (a
        // rewrite only hides and edits code, so they stay valid, and the guard restores the
        // unit before each run) and who reads `$VALUES` and calls `$values()`.
        if fuel.consume(util::unit_size(unit)).is_err() {
            return false;
        }
        let w = Where::new(unit);
        let uses = SupportUses::new(unit, &candidates);
        // What each `$ENTRIES` callee does with the array, read once per run.
        let mut kept: BTreeMap<MethodId, Result<(), &'static str>> = BTreeMap::new();
        let mut scratch = log.scratch();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, fuel| {
            scratch = log.scratch();
            let bad: BTreeSet<usize> = exclude.iter().filter_map(|k| w.class_of(*k)).collect();
            let mut changed = false;
            for ci in &candidates {
                let Some(c) = unit.classes.get(*ci) else {
                    continue;
                };
                // Each enum's own work: its static initialiser and its members.
                let own = c
                    .methods()
                    .find(|m| m.kind == dexrs_ast::MethodKind::StaticInit)
                    .map_or(0, |m| walk::node_count(&m.body.stmts) as u64);
                if fuel
                    .consume(own.saturating_add(c.members.len() as u64).saturating_add(1))
                    .is_err()
                {
                    break;
                }
                let key = MemberKey::Class(c.id);
                if already_rewritten(c) {
                    continue;
                }
                if bad.contains(ci) {
                    scratch.skipped(Self::NAME, key, "rewritten enum fails the type check");
                    continue;
                }
                match plan(unit, facts, *ci, &w, &uses, fuel, &mut kept) {
                    Ok(p) => {
                        rewrite(unit, facts, &p, &w);
                        changed = true;
                        scratch.fired(Self::NAME, key, "enum constants recovered");
                    }
                    Err(why) => scratch.skipped(Self::NAME, key, why),
                }
            }
            changed
        });
        // What a run the guard undid recorded describes code that is gone.
        if guard.gave_up {
            for k in &guard.left {
                log.skipped(Self::NAME, *k, "rewritten enum fails the type check");
            }
        } else {
            log.append(scratch);
        }
        guard.changed
    }
}

/// Whether the enum's support members are already hidden (an enum without constants is
/// rewritten once).
fn already_rewritten(c: &dexrs_ast::ClassAst) -> bool {
    c.members.iter().any(|m| {
        matches!(m, MemberAst::Method(x) if x.hidden.as_ref().is_some_and(|h| h.why == HideKind::EnumSupport))
    })
}

/// Who reads the candidates' static fields (`$VALUES` among them) and calls their
/// `$values()` methods, from one walk of the unit.
struct SupportUses {
    field_reads: BTreeMap<FieldId, BTreeSet<util::Owner>>,
    /// Calls of the candidates' static methods without parameters (the array's method).
    calls: BTreeMap<MethodId, BTreeSet<util::Owner>>,
    /// Whether the walk saw all the code.
    complete: bool,
}

impl SupportUses {
    fn new(unit: &UnitAst, candidates: &[usize]) -> Self {
        let mut fields: BTreeSet<FieldId> = BTreeSet::new();
        let mut methods: BTreeSet<MethodId> = BTreeSet::new();
        for ci in candidates {
            let Some(c) = unit.classes.get(*ci) else {
                continue;
            };
            fields.extend(c.fields().filter(|f| f.access.is_static()).map(|f| f.id));
            methods.extend(
                c.methods()
                    .filter(|m| m.access.is_static() && m.params.is_empty())
                    .map(|m| m.id),
            );
        }
        let mut field_reads: BTreeMap<FieldId, BTreeSet<util::Owner>> = BTreeMap::new();
        let mut calls: BTreeMap<MethodId, BTreeSet<util::Owner>> = BTreeMap::new();
        let complete = util::for_each_unit_expr(unit, &mut |_, owner, e| match &e.kind {
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            } if methods.contains(m) => {
                calls.entry(*m).or_default().insert(owner);
            }
            ExprKind::Field { field, .. } if fields.contains(field) => {
                field_reads.entry(*field).or_default().insert(owner);
            }
            _ => {}
        });
        Self {
            field_reads,
            calls,
            complete,
        }
    }
}

/// Proves the shape of the enum at `ci`; `w` and `uses` describe `unit`.
#[allow(
    clippy::too_many_lines,
    reason = "one proof of the enum's shape, in the order of docs/DECOMPILE.md §8"
)]
fn plan(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    w: &Where,
    uses: &SupportUses,
    fuel: &mut Fuel,
    kept: &mut BTreeMap<MethodId, Result<(), &'static str>>,
) -> Result<Plan, &'static str> {
    let c = unit.classes.get(ci).ok_or("no class")?;
    let clinit = c
        .methods()
        .find(|m| m.kind == dexrs_ast::MethodKind::StaticInit)
        .ok_or("no static initialiser")?;
    if !util::has_code(clinit) {
        return Err("static initialiser not structured");
    }
    let enum_fields: BTreeSet<FieldId> = c
        .fields()
        .filter(|f| f.access.is_enum() && f.access.is_static())
        .map(|f| f.id)
        .collect();
    let stmts: Vec<&Stmt> = clinit
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    if stmts.len() != clinit.body.stmts.len() {
        return Err("comments in the static initialiser");
    }
    // The constants. The uses of `<clinit>`'s locals are counted once, for every constant
    // stored through a local.
    let mut constants: Vec<Constant> = Vec::new();
    let mut shared: BTreeMap<LocalId, FieldId> = BTreeMap::new();
    // d8's hoisted argument values (`Integer num = Integer.valueOf(0); Class<Integer> cls =
    // Integer.TYPE;` before or between the constants, reused through registers): each local
    // with its pure, this-free value, substituted into the constants' arguments.
    let mut hoisted: BTreeMap<LocalId, Expr> = BTreeMap::new();
    // Hoisted reads of a static final field of another program class not yet read by a
    // constant: the next constant must read them all, in their order (their class's
    // initialiser then runs where it ran).
    let mut pending: Vec<LocalId> = Vec::new();
    // The enum's constructors the constants reach, and its synthetic ones they delegate
    // through (Kotlin's `$default` constructor).
    let mut reached: BTreeSet<MethodId> = BTreeSet::new();
    let mut delegates: BTreeSet<MethodId> = BTreeSet::new();
    let mut local_uses: Option<Option<Vec<walk::LocalUses>>> = None;
    let mut final_local = |l: LocalId| {
        let counted = local_uses.get_or_insert_with(|| {
            let (u, w) = walk::local_uses(&clinit.body);
            (!w.truncated).then_some(u)
        });
        util::effectively_final_in(counted.as_deref(), &clinit.body, l)
    };
    // The locals of the constants without a field.
    let mut named_locals: Vec<LocalId> = Vec::new();
    let mut i = 0;
    // kotlinc's (before 1.9) array allocated before the constants, each constant stored into
    // it after its field: `E[] a = new E[n]; E l = new E(..); F0 = l; a[0] = l; ..; F = a;`.
    // The allocation has no effect but its array (its length a literal).
    let mut prealloc: Option<(LocalId, usize)> = None;
    if let Some(Stmt::Declare {
        local,
        init: Some(e),
    }) = stmts.first()
    {
        if let ExprKind::NewArray {
            dims, init: None, ..
        } = &util::strip_repairs(e).kind
        {
            let n = match dims.as_slice() {
                [d] => match d.kind {
                    ExprKind::Lit(Literal::Int(n)) => usize::try_from(n).ok(),
                    _ => None,
                },
                _ => None,
            };
            if let Some(n) = n {
                if !final_local(*local) {
                    return Err("constant variable assigned twice");
                }
                prealloc = Some((*local, n));
                i = 1;
            }
        }
    }
    while let Some(s) = stmts.get(i) {
        // `F = new ..;` or `T l = new ..; [T l2 = l; ..] F = lk;`
        let (field, new, used) = if let Some((t, v)) = walk::as_assignment(s) {
            let Some((None, f)) = walk::as_field(t) else {
                break;
            };
            if !enum_fields.contains(&f) {
                break;
            }
            (Some(f), v, 1)
        } else if let Stmt::Declare {
            local,
            init: Some(v),
        } = s
        {
            // Copies of the constant being built (`T l2 = l;`), then the store of the last.
            let mut copies: Vec<LocalId> = vec![*local];
            let mut j = i + 1;
            while let Some(Stmt::Declare {
                local: c2,
                init: Some(x),
            }) = stmts.get(j)
            {
                if walk::as_local(util::strip_repairs(x)) != copies.last().copied() {
                    break;
                }
                copies.push(*c2);
                j += 1;
            }
            let store = stmts
                .get(j)
                .and_then(|n| walk::as_assignment(n))
                .and_then(|(t, r)| match walk::as_field(t) {
                    Some((None, f)) if enum_fields.contains(&f) => Some((f, r)),
                    _ => None,
                })
                .filter(|(_, r)| walk::as_local(util::strip_repairs(r)) == copies.last().copied());
            if let Some((f, _)) = store {
                for l in &copies {
                    if !final_local(*l) {
                        return Err("constant variable assigned twice");
                    }
                    shared.insert(*l, f);
                }
                (Some(f), v, j + 1 - i)
            } else {
                // Not stored: a hoisted argument value, a constant without a field, or the
                // end of the constants.
                let mut value = v.clone();
                if !util::subst_locals_expr(&mut value, &hoisted) {
                    return Err("code too deep to search");
                }
                // A creation of the enum stored in no field: a constant whose field R8 or
                // Redex removed, when only the array of the constants reads its local.
                if copies.len() == 1
                    && matches!(
                        util::strip_repairs(&value).kind,
                        ExprKind::New { .. } | ExprKind::Call { .. }
                    )
                    && chain(unit, facts, w, c.ty, &value, &mut BTreeSet::new()).is_ok()
                {
                    if !final_local(*local) {
                        return Err("constant variable assigned twice");
                    }
                    named_locals.push(*local);
                    (None, v, 1)
                } else {
                    let program_read =
                        !hoisted_value(facts, &value) && program_static_final(facts, c.ty, &value);
                    if !hoisted_value(facts, &value) && !program_read {
                        break;
                    }
                    if !final_local(*local) {
                        return Err("constant variable assigned twice");
                    }
                    if program_read {
                        pending.push(*local);
                    }
                    hoisted.insert(*local, value);
                    i += 1;
                    continue;
                }
            }
        } else {
            break;
        };
        let k = constants.len();
        if !pending.is_empty() {
            // The pending reads, in the order the arguments evaluate them.
            let mut order: Vec<LocalId> = Vec::new();
            let w = walk::for_each_expr_in(new, &mut |x| {
                if let Some(l) = walk::as_local(x) {
                    if pending.contains(&l) && !order.contains(&l) {
                        order.push(l);
                    }
                }
            });
            if w.truncated || order != pending {
                return Err("a hoisted constant argument would initialise its class elsewhere");
            }
            pending.clear();
        }
        let mut new = new.clone();
        if !util::subst_locals_expr(&mut new, &hoisted) {
            return Err("code too deep to search");
        }
        let (name, ordinal, args, body, through) =
            chain(unit, facts, w, c.ty, &new, &mut delegates)?;
        reached.insert(through);
        // The constant prints under its field's name, which must be the name `name()`
        // returns (R8 renames the fields; the alias table would have to name them); a
        // constant without a field under that name, which must be one Java can declare.
        if let Some(f) = field {
            if facts.plan.aliases().field_name(facts.symbols(), f) != name.as_str() {
                return Err("constant name differs from its field");
            }
        } else {
            if body.is_some() {
                return Err("a constant without a field has a body");
            }
            if !declarable_constant_name(facts, c, &name, &constants) {
                return Err("a constant without a field has a name Java cannot declare");
            }
        }
        if usize::try_from(ordinal).ok() != Some(k) {
            return Err("ordinal out of order");
        }
        if args.iter().any(reads_code_state) {
            return Err("constant argument reads a variable");
        }
        if field.is_some() && constants.iter().any(|x| x.field == field) {
            return Err("constant stored twice");
        }
        constants.push(Constant {
            field,
            local: if field.is_none() {
                named_locals.last().copied()
            } else {
                None
            },
            name,
            ctor: through,
            args,
            body,
        });
        i += used;
        // kotlinc's store of the constant into the array allocated before them.
        if let Some((a, _)) = prealloc {
            let slot = field.map_or_else(
                || named_locals.last().map(|l| Slot::Local(*l)),
                |f| Some(Slot::Field(f)),
            );
            let stored = stmts
                .get(i)
                .and_then(|n| walk::as_assignment(n))
                .is_some_and(|(t, v)| match &t.kind {
                    ExprKind::ArrayIndex { arr, idx } => {
                        walk::as_local(arr) == Some(a)
                            && matches!(idx.kind, ExprKind::Lit(Literal::Int(x)) if usize::try_from(x).ok() == Some(k))
                            && slot.is_some_and(|sl| is_constant(v, sl, &shared))
                    }
                    _ => false,
                });
            if !stored {
                return Err("the constants' array is not the constants in order");
            }
            i += 1;
        }
    }
    if constants.iter().filter(|k| k.field.is_some()).count() != enum_fields.len() {
        return Err("not every enum field built in order");
    }
    // Constants without a field whose creations the structurer folded into the array (each
    // read once, there): the items after the constants built before it, each a creation of
    // the enum, created in array order, which is their ordinal order, after every constant
    // before them.
    let built = constants.len();
    if prealloc.is_none() {
        let items = array_items(facts, stmts.get(i..).unwrap_or_default());
        for (k, x) in items.iter().enumerate().skip(built) {
            // The hoisted values it reads were all read by a constant before it (`pending`).
            let mut x = util::strip_repairs(x).clone();
            if !util::subst_locals_expr(&mut x, &hoisted) {
                return Err("code too deep to search");
            }
            if !matches!(x.kind, ExprKind::New { .. } | ExprKind::Call { .. })
                || !pending.is_empty()
                || x.ty.class_id().is_none()
            {
                break;
            }
            let (name, ordinal, args, body, through) =
                chain(unit, facts, w, c.ty, &x, &mut delegates)?;
            reached.insert(through);
            if body.is_some() {
                return Err("a constant without a field has a body");
            }
            if !declarable_constant_name(facts, c, &name, &constants) {
                return Err("a constant without a field has a name Java cannot declare");
            }
            if usize::try_from(ordinal).ok() != Some(k) {
                return Err("ordinal out of order");
            }
            if args.iter().any(reads_code_state) {
                return Err("constant argument reads a variable");
            }
            constants.push(Constant {
                field: None,
                local: None,
                name,
                ctor: through,
                args,
                body,
            });
        }
    }
    // The array of the constants into one static field, whatever its name (R8 renames
    // javac's `$VALUES` and may inline `$values()`).
    let order: Vec<Slot> = constants
        .iter()
        .map(|k| {
            k.field
                .map(Slot::Field)
                .or(k.local.map(Slot::Local))
                .unwrap_or(Slot::Inline)
        })
        .collect();
    let rest = stmts.get(i..).unwrap_or_default();
    let found = match prealloc {
        None => array_store(unit, facts, w, c, rest, &order, &shared)?,
        Some((a, n)) => {
            // Every element stored, in order, by the loop: then `F = a;`.
            if n != order.len() {
                return Err("the constants' array is not the constants in order");
            }
            let (t, v) = rest
                .first()
                .and_then(|s| walk::as_assignment(s))
                .ok_or("no store of the constants' array")?;
            let field = array_field(facts, c, t).ok_or("no store of the constants' array")?;
            if walk::as_local(util::strip_repairs(v)) != Some(a) {
                return Err("no store of the constants' array");
            }
            ArrayStore {
                field,
                used: 1,
                source: None,
                local: Some(a),
            }
        }
    };
    // The hoisted values leave `<clinit>` with the constants and their array: nothing
    // after them reads one.
    if !hoisted.is_empty() {
        let after: Vec<Stmt> = clinit
            .body
            .stmts
            .get(i + found.used..)
            .unwrap_or_default()
            .to_vec();
        if !util::surely_none(&after, |e| {
            walk::as_local(e).is_some_and(|l| hoisted.contains_key(&l))
        }) {
            return Err("a hoisted constant argument is read after the constants");
        }
    }
    // A constant without a field that `<clinit>` reads again after the array (a static map of
    // the constants): the local goes, so each read becomes `valueOf(name)`, the same instance
    // (its name is unique, and the constants' array is set before the static block runs).
    let mut named_reads: BTreeMap<LocalId, Expr> = BTreeMap::new();
    if !named_locals.is_empty() {
        let after = clinit.body.stmts.get(i + found.used..).unwrap_or_default();
        let string = util::lookup_type(facts, "Ljava/lang/String;").ok_or("no String class")?;
        let names: BTreeMap<LocalId, &str> = constants
            .iter()
            .filter_map(|k| Some((k.local?, k.name.as_str())))
            .collect();
        let w = walk::for_each_expr(after, &mut |e| {
            let named = walk::as_local(e).and_then(|l| Some((l, *names.get(&l)?)));
            if let Some((l, name)) = named {
                named_reads.entry(l).or_insert_with(|| {
                    let name = Expr::lit(Literal::Str(name.into()), JType::class(string));
                    generated_call(c.ty, Generated::ValueOf, Some(name))
                });
            }
        });
        if w.truncated {
            return Err("code too deep to search");
        }
    }
    let values_field = found.field;
    let mut support: Vec<MethodId> = found.source.into_iter().collect();
    if found.source.is_none() && facts.plan.stage().is_some_and(|s| s.cleaned(clinit.id)) {
        support.extend(cleaned_values_method(facts, c, clinit.id, &order, uses));
    }
    i += found.used;
    // kotlinc's `$ENTRIES = EnumEntriesKt.enumEntries($VALUES);` after the array store reads
    // the array (its local or its field) as the argument of a call kept in the static block,
    // which then passes `values()`, a copy: only when the callee just keeps it.
    let later: &[Stmt] = clinit.body.stmts.get(i..).unwrap_or_default();
    let is_array = |e: &Expr| {
        let e = walk::strip_casts(e);
        matches!(walk::as_field(e), Some((None, g)) if g == values_field)
            || found.local.is_some_and(|a| walk::as_local(e) == Some(a))
    };
    let mut entries: BTreeSet<usize> = BTreeSet::new();
    for (j, s) in later.iter().enumerate() {
        if let Some(callee) = entries_store(facts, c, s, values_field, &enum_fields, &is_array) {
            let r = if let Some(r) = kept.get(&callee) {
                *r
            } else {
                let r = keeps_array(facts, callee, fuel);
                kept.insert(callee, r);
                r
            };
            r?;
            entries.insert(j);
        }
    }
    if let Some(a) = found.local {
        let other: Vec<Stmt> = later
            .iter()
            .enumerate()
            .filter(|(j, _)| !entries.contains(j))
            .map(|(_, s)| s.clone())
            .collect();
        if !util::surely_none(&other, |e| walk::as_local(e) == Some(a)) {
            return Err("the constants' array is read again");
        }
    }
    if !facts.all_refs_in_unit(RefKey::Field(values_field)) {
        return Err("the constants' array is read by another unit");
    }
    // The members javac generates, recognised by their bodies whatever their names:
    // hidden, or, renamed and called, kept as ordinary members calling `values()` or
    // `valueOf(..)`. A member with the signature of one that is not its shape would clash
    // with the one javac generates.
    let mut renamed: Vec<(MethodId, Generated)> = Vec::new();
    let string = util::lookup_type(facts, "Ljava/lang/String;");
    for m in c.methods() {
        let name = util::method_name(facts, m.id);
        let params = util::param_types(facts, m.id);
        let generated = if m.access.is_static()
            && params.is_empty()
            && is_values_body(m, values_field, facts)
        {
            Some((Generated::Values, "values"))
        } else if m.access.is_static()
            && params.len() == 1
            && params.first().copied() == string
            && is_value_of_body(m, c.ty, facts)
        {
            Some((Generated::ValueOf, "valueOf"))
        } else {
            None
        };
        if let Some((g, javac)) = generated {
            let called = !crate::refs::referring_classes(
                facts.program,
                facts.plan.decl_refs(),
                RefKey::Method(m.id),
            )
            .is_empty();
            if name != Some(javac) && called {
                renamed.push((m.id, g));
            } else {
                support.push(m.id);
            }
        } else {
            if name == Some("values") && params.is_empty() {
                return Err("values() body");
            }
            if name == Some("valueOf") && params.len() == 1 && params.first().copied() == string {
                return Err("valueOf() body");
            }
        }
    }
    // The synthetic constructors the constants delegate through, which nothing else calls,
    // are the compiler's (Kotlin's `$default`): hidden once the constants pass their values.
    for d in &delegates {
        let only_clinit = facts
            .program
            .xrefs_to_method(*d)
            .iter()
            .all(|x| x.method == clinit.id)
            && facts.program.handle_refs_to_method(*d).is_empty();
        // A creating method another caller uses would create an instance that is no
        // constant.
        if !only_clinit && util::method_name(facts, *d) != Some("<init>") {
            return Err("an enum's creating method is called elsewhere");
        }
        if only_clinit && !support.contains(d) {
            support.push(*d);
        }
    }
    // Every constructor: name and ordinal only passed on (or propagated as literals by R8,
    // with their unused parameters either kept or removed from the constructor signature).
    let mut kept_ctor_sigs: BTreeSet<Vec<TypeId>> = BTreeSet::new();
    for m in util::ctors(c) {
        if support.contains(&m.id) {
            continue;
        }
        if !util::has_code(m) {
            return Err("a constructor is not structured");
        }
        let drop = ctor_drop(m, facts).ok_or("a constructor uses the name or ordinal")?;
        // One that passes literals is right only for the constant that passes the same
        // (`chain` checked it): no other may call it.
        if drop.has_fixed() && !reached.contains(&m.id) {
            return Err("a constructor uses the name or ordinal");
        }
        // A `this(..)` call drops its first two arguments: its target must take the name
        // and ordinal first.
        let target = util::ctor_call_at(&m.body.stmts).and_then(|at| match m.body.stmts.get(at) {
            Some(Stmt::CtorCall {
                kind: dexrs_ast::CtorKind::This,
                ctor,
                ..
            }) => Some(*ctor),
            _ => None,
        });
        if let Some(t) = target {
            let first = t
                .and_then(|t| w.method(t))
                .and_then(|pos| util::method_at(unit, pos))
                .and_then(|tm| ctor_drop(tm, facts))
                .is_some_and(|td| td.name_param == Some(0) && td.ordinal_param == Some(1));
            if !first {
                return Err("a constructor uses the name or ordinal");
            }
        }
        // Dropping R8-removed parameters from two constructors must not make their erased
        // signatures collide in Java.
        let positions = drop.drop_positions();
        let remaining: Vec<TypeId> = util::param_types(facts, m.id)
            .iter()
            .enumerate()
            .filter(|(idx, _)| !positions.contains(idx))
            .map(|(_, &ty)| ty)
            .collect();
        if !kept_ctor_sigs.insert(remaining) {
            return Err("a constructor uses the name or ordinal");
        }
    }
    // The array's own method is called by `<clinit>` alone; the array is read only by the
    // enum's code, where `values()` can stand for it (a copy, so only reads qualify).
    let in_clinit = util::Owner::Method(clinit.id);
    let stray_call = found
        .source
        .and_then(|m| uses.calls.get(&m))
        .is_some_and(|owners| owners.iter().any(|o| *o != in_clinit));
    if !uses.complete || stray_call {
        return Err("the constants' array method is called elsewhere");
    }
    let mut readers: Vec<MethodId> = Vec::new();
    for o in uses.field_reads.get(&values_field).into_iter().flatten() {
        let util::Owner::Method(m) = o else {
            return Err("the constants' array is read outside a method");
        };
        if support.contains(m) || renamed.iter().any(|(x, _)| x == m) {
            continue;
        }
        if util::method_class(facts, *m) != Some(c.ty) {
            return Err("the constants' array is read by another class");
        }
        let body = w
            .method(*m)
            .and_then(|pos| util::method_at(unit, pos))
            .ok_or("the constants' array is read by another class")?;
        let skip = if *m == clinit.id { i } else { 0 };
        let code: Vec<Stmt> = body
            .body
            .stmts
            .iter()
            .skip(skip)
            .enumerate()
            .filter(|(j, _)| *m != clinit.id || !entries.contains(j))
            .map(|(_, s)| s.clone())
            .collect();
        if !only_read(facts, &code, values_field) {
            return Err("the constants' array is written or passed on");
        }
        readers.push(*m);
    }
    // The subclasses: anonymous, of the unit, made for this constant only.
    for k in &constants {
        if let Some((sci, sid)) = k.body {
            let s = unit.classes.get(sci).ok_or("no subclass")?;
            if !facts.all_refs_in_unit(RefKey::Class(s.ty)) {
                return Err("constant body named by another unit");
            }
            if constants
                .iter()
                .filter(|x| x.body.map(|b| b.1) == Some(sid))
                .count()
                != 1
            {
                return Err("one subclass for two constants");
            }
        }
    }
    Ok(Plan {
        class: ci,
        constants,
        clinit_stmts: i,
        clinit: clinit.id,
        values_field: Some(values_field),
        readers,
        renamed,
        support,
        shared,
        named_reads,
        array_local: found.local.filter(|_| !entries.is_empty()),
    })
}

/// Whether `e`, the value of a local `<clinit>` declares before or between the constants, is
/// one d8 hoists out of the constants' arguments and that may be read at each use instead:
/// pure and free of `this`, with no effect whose order matters. A literal, a class literal
/// (a primitive one included), a boxing call of a literal (`Integer.valueOf(0)`, which
/// javac compiles `0` in an `Object` slot to), or a read of a static final field of a
/// framework class (`Integer.TYPE`, `Boolean.FALSE`: initialised by the platform, never
/// written again). A static field of a program class is not: its class's initialiser would
/// run at another point.
fn hoisted_value(facts: &UnitFacts<'_>, e: &Expr) -> bool {
    let e = util::strip_repairs(e);
    match &e.kind {
        ExprKind::Lit(_) | ExprKind::ClassLit(_) => true,
        ExprKind::Field { obj: None, field } => {
            let Some(class) = util::field_class(facts, *field) else {
                return false;
            };
            facts.program.class(class).is_none()
                && facts.program.is_framework(class)
                && facts
                    .program
                    .field_decl(*field)
                    .is_some_and(|d| d.access.is_static() && d.access.is_final())
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args,
            ..
        } => {
            let [a] = args.as_slice() else {
                return false;
            };
            let known = facts.plan.known();
            let Some(prim) = util::method_class(facts, *m).and_then(|t| known.unbox(t)) else {
                return false;
            };
            let Some(box_ty) = known.box_of(prim) else {
                return false;
            };
            let desc = format!(
                "({}){}",
                char::from(prim.descriptor()),
                facts.symbols().type_desc(box_ty)
            );
            util::method_name(facts, *m) == Some("valueOf")
                && facts
                    .symbols()
                    .get_method(*m)
                    .is_some_and(|s| facts.symbols().proto_descriptor(s.proto) == desc)
                && matches!(util::strip_repairs(a).kind, ExprKind::Lit(_))
        }
        _ => false,
    }
}

/// Whether `e` reads a static final field of a program class other than enum `ty`: a value
/// d8 hoists out of the constants' arguments (protobuf's field types reading its Java types'
/// constants) that reads the same at every use once its class is initialised; the first
/// read must stay where it was (the caller checks the next constant reads it first).
fn program_static_final(facts: &UnitFacts<'_>, ty: TypeId, e: &Expr) -> bool {
    let ExprKind::Field { obj: None, field } = &util::strip_repairs(e).kind else {
        return false;
    };
    let Some(class) = util::field_class(facts, *field) else {
        return false;
    };
    class != ty
        && facts.program.class(class).is_some()
        && facts
            .program
            .field_decl(*field)
            .is_some_and(|d| d.access.is_static() && d.access.is_final())
}

/// Whether a constant without a field can print under `name`, the name `<clinit>` passes
/// for it (which `name()` returns): a Java identifier that is no reserved word, that no
/// field of enum `c` prints under (by the alias table) and no other constant takes, and
/// that is no root package of the program (a field named so would obscure the qualified
/// names that start with it, JLS §6.4.2).
fn declarable_constant_name(
    facts: &UnitFacts<'_>,
    c: &dexrs_ast::ClassAst,
    name: &str,
    constants: &[Constant],
) -> bool {
    let s = facts.symbols();
    let aliases = facts.plan.aliases();
    dexrs_ast::is_java_identifier(name)
        && !dexrs_ast::is_reserved_word(name)
        && !c.fields().any(|f| aliases.field_name(s, f.id) == name)
        && !constants.iter().any(|k| k.name == name)
        && !facts.plan.root_packages(facts.program).contains(name)
}

/// Whether `e` reads something an enum constant's arguments cannot: a variable, `this`,
/// or a lambda (whose parameters are variables); a walk too deep counts as reading.
fn reads_code_state(e: &Expr) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr_in(e, &mut |x| {
        hit |= matches!(
            x.kind,
            ExprKind::Local(_)
                | ExprKind::This
                | ExprKind::Super
                | ExprKind::OuterThis(_)
                | ExprKind::OuterSuper(_)
                | ExprKind::Lambda { .. }
        );
    });
    hit || w.truncated
}

/// Whether `x` is constant `f`: its field, or R8's local holding it (`shared`).
fn is_constant(x: &Expr, slot: Slot, shared: &BTreeMap<LocalId, FieldId>) -> bool {
    let x = util::strip_repairs(x);
    match slot {
        Slot::Field(f) => {
            matches!(walk::as_field(x), Some((None, g)) if g == f)
                || walk::as_local(x).is_some_and(|l| shared.get(&l) == Some(&f))
        }
        Slot::Local(l) => walk::as_local(x) == Some(l),
        Slot::Inline => matches!(x.kind, ExprKind::New { .. } | ExprKind::Call { .. }),
    }
}

/// The items of the array of the constants that the statements `rest` (of `<clinit>`, after
/// the constants) start by storing, in order: `F = new E[]{..};`, `E[] a = new E[]{..};`, or
/// Redex's `E[] a = new E[n];` and `System.arraycopy(new E[]{..}, 0, a, at, len);` runs, the
/// runs' items in turn (their positions [`arraycopy_runs`] checks); empty otherwise.
fn array_items<'e>(facts: &UnitFacts<'_>, rest: &[&'e Stmt]) -> Vec<&'e Expr> {
    let init = match rest.first() {
        Some(Stmt::Declare { init: Some(e), .. }) => e,
        Some(s) => match walk::as_assignment(s) {
            Some((_, v)) => v,
            None => return Vec::new(),
        },
        None => return Vec::new(),
    };
    match &util::strip_repairs(init).kind {
        ExprKind::NewArray {
            init: Some(items), ..
        } => items.iter().collect(),
        ExprKind::NewArray { init: None, .. } => {
            let mut out = Vec::new();
            for s in rest.iter().skip(1) {
                let Stmt::Expr(call) = s else {
                    break;
                };
                let ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } = &call.kind
                else {
                    break;
                };
                if !util::is_method(
                    facts,
                    *m,
                    "Ljava/lang/System;",
                    "arraycopy",
                    "(Ljava/lang/Object;ILjava/lang/Object;II)V",
                ) {
                    break;
                }
                match args.first().map(|a| &util::strip_repairs(a).kind) {
                    Some(ExprKind::NewArray {
                        init: Some(items), ..
                    }) => out.extend(items.iter()),
                    _ => break,
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Whether `e` is `new E[]{F0, F1, ..}` with exactly the constants `order`, or an empty
/// array for an enum without constants.
fn is_constant_array(e: &Expr, order: &[Slot], shared: &BTreeMap<LocalId, FieldId>) -> bool {
    match &util::strip_repairs(e).kind {
        ExprKind::NewArray {
            init: Some(items), ..
        } => {
            items.len() == order.len()
                && items
                    .iter()
                    .zip(order)
                    .all(|(x, f)| is_constant(x, *f, shared))
        }
        ExprKind::NewArray {
            dims, init: None, ..
        } => {
            order.is_empty()
                && matches!(dims.as_slice(), [d] if matches!(d.kind, ExprKind::Lit(Literal::Int(0))))
        }
        _ => false,
    }
}

/// Whether `values()` is `return (E[]) $VALUES.clone();`.
fn is_values_body(m: &MethodAst, values_field: FieldId, facts: &UnitFacts<'_>) -> bool {
    let [Stmt::Return(Some(e))] = m.body.stmts.as_slice() else {
        return false;
    };
    let e = walk::strip_casts(e);
    let ExprKind::Call {
        recv: Some(r),
        args,
        ..
    } = &e.kind
    else {
        return false;
    };
    args.is_empty()
        && is_clone(facts, e)
        && matches!(walk::as_field(walk::strip_casts(r)), Some((None, f)) if f == values_field)
}

/// Whether call `e` calls `clone()`.
fn is_clone(facts: &UnitFacts<'_>, e: &Expr) -> bool {
    walk::called_method(e).is_some_and(|m| util::method_name(facts, m) == Some("clone"))
}

/// Whether `valueOf(String)` is `return (E) Enum.valueOf(E.class, name);`.
fn is_value_of_body(m: &MethodAst, ty: TypeId, facts: &UnitFacts<'_>) -> bool {
    let [Stmt::Return(Some(e))] = m.body.stmts.as_slice() else {
        return false;
    };
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(v),
        args,
        ..
    } = &walk::strip_casts(e).kind
    else {
        return false;
    };
    let Some(p) = m.params.first().map(|x| x.local) else {
        return false;
    };
    util::is_method(
        facts,
        *v,
        "Ljava/lang/Enum;",
        "valueOf",
        "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;",
    ) && matches!(args.as_slice(), [c, n]
        if matches!(&c.kind, ExprKind::ClassLit(t) if t.class_id() == Some(ty))
            && walk::as_local(n) == Some(p))
}

/// The static field `f` of class `c` holding an array of the enum, when `e` (an assignment
/// target) is one.
fn array_field(facts: &UnitFacts<'_>, c: &dexrs_ast::ClassAst, e: &Expr) -> Option<FieldId> {
    let (None, f) = walk::as_field(e)? else {
        return None;
    };
    let decl = c.field(f)?;
    let ty = util::field_type(facts, f)?;
    let element = facts.symbols().element_type(ty)?;
    (decl.access.is_static() && element == c.ty && util::desc(facts, ty).starts_with("[L"))
        .then_some(f)
}

/// Finds, at the start of `rest` (the statements of `<clinit>` after the constants), the
/// store of the array of the constants `order` into a static field of class `c`:
/// `F = new E[]{..};`, `F = m();` for a static method of the class whose body returns that
/// array (javac's `$values()`, any name), or R8's inlined forms `E[] a = new E[]{..}; F = a;`
/// and `E[] a = new E[n]; a[0] = A; ..; F = a;`.
fn array_store(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    c: &dexrs_ast::ClassAst,
    rest: &[&Stmt],
    order: &[Slot],
    shared: &BTreeMap<LocalId, FieldId>,
) -> Result<ArrayStore, &'static str> {
    const NO_STORE: &str = "no store of the constants' array";
    let first = rest.first().ok_or(NO_STORE)?;
    // `F = <array>` or `F = m()`.
    if let Some((t, v)) = walk::as_assignment(first) {
        let field = array_field(facts, c, t).ok_or(NO_STORE)?;
        if let Some(m) = values_method(unit, facts, w, c, v, order)? {
            return Ok(ArrayStore {
                field,
                used: 1,
                source: Some(m),
                local: None,
            });
        }
        if !is_constant_array(v, order, shared) {
            return Err("the constants' array is not the constants in order");
        }
        return Ok(ArrayStore {
            field,
            used: 1,
            source: None,
            local: None,
        });
    }
    // R8: the array in a local first.
    let Stmt::Declare {
        local,
        init: Some(init),
    } = first
    else {
        return Err(NO_STORE);
    };
    let mut used = 1;
    let mut source = None;
    match &init.kind {
        ExprKind::NewArray { init: Some(_), .. } => {
            if !is_constant_array(init, order, shared) {
                return Err("the constants' array is not the constants in order");
            }
        }
        ExprKind::NewArray {
            dims, init: None, ..
        } => {
            let n = match dims.as_slice() {
                [d] => match d.kind {
                    ExprKind::Lit(dexrs_ast::Literal::Int(n)) => usize::try_from(n).ok(),
                    _ => None,
                },
                _ => None,
            }
            .ok_or("the constants' array is not the constants in order")?;
            if n != order.len() {
                return Err("the constants' array is not the constants in order");
            }
            // Redex: the constants copied in runs from arrays of them,
            // `System.arraycopy(new E[]{..}, 0, a, at, len);`, covering `a` in order.
            if let Some(copied) = arraycopy_runs(
                facts,
                rest.get(used..).unwrap_or_default(),
                *local,
                order,
                shared,
            ) {
                used += copied;
            } else {
                for (k, f) in order.iter().enumerate() {
                    let s = rest.get(used).ok_or(NO_STORE)?;
                    let (t, v) = walk::as_assignment(s)
                        .ok_or("the constants' array is not the constants in order")?;
                    let ExprKind::ArrayIndex { arr, idx } = &t.kind else {
                        return Err("the constants' array is not the constants in order");
                    };
                    let at = match idx.kind {
                        ExprKind::Lit(dexrs_ast::Literal::Int(i)) => usize::try_from(i).ok(),
                        _ => None,
                    };
                    if walk::as_local(arr) != Some(*local)
                        || at != Some(k)
                        || !is_constant(v, *f, shared)
                    {
                        return Err("the constants' array is not the constants in order");
                    }
                    used += 1;
                }
            }
        }
        // kotlinc's `E[] a = $values(); $VALUES = a;` (R8: `a = b(); d = a;`), the local read
        // again by the `$ENTRIES` store.
        _ => source = Some(values_method(unit, facts, w, c, init, order)?.ok_or(NO_STORE)?),
    }
    let s = rest.get(used).ok_or(NO_STORE)?;
    let (t, v) = walk::as_assignment(s).ok_or(NO_STORE)?;
    let field = array_field(facts, c, t).ok_or(NO_STORE)?;
    if walk::as_local(util::strip_repairs(v)) != Some(*local) {
        return Err(NO_STORE);
    }
    Ok(ArrayStore {
        field,
        used: used + 1,
        source,
        local: Some(*local),
    })
}

/// How many statements at the start of `rest` fill the array in local `a` with the constants
/// `order` through `System.arraycopy(new E[]{..}, 0, a, at, len);` (Redex's form for long
/// enums): each copies a fresh array of the next constants, from its start, to the next
/// position, its whole length, until the array is full; `None` when `rest` does not start
/// so. The copies have no other effect: their bounds hold and their source arrays are new.
fn arraycopy_runs(
    facts: &UnitFacts<'_>,
    rest: &[&Stmt],
    a: LocalId,
    order: &[Slot],
    shared: &BTreeMap<LocalId, FieldId>,
) -> Option<usize> {
    let lit = |e: &Expr| match util::strip_repairs(e).kind {
        ExprKind::Lit(Literal::Int(n)) => usize::try_from(n).ok(),
        _ => None,
    };
    let mut at = 0usize;
    let mut used = 0usize;
    while at < order.len() {
        let Stmt::Expr(call) = rest.get(used)? else {
            return None;
        };
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = &call.kind
        else {
            return None;
        };
        if !util::is_method(
            facts,
            *m,
            "Ljava/lang/System;",
            "arraycopy",
            "(Ljava/lang/Object;ILjava/lang/Object;II)V",
        ) {
            return None;
        }
        let [src, from, dst, to, len] = args.as_slice() else {
            return None;
        };
        let ExprKind::NewArray {
            init: Some(items), ..
        } = &util::strip_repairs(src).kind
        else {
            return None;
        };
        let n = lit(len)?;
        if lit(from)? != 0
            || lit(to)? != at
            || walk::as_local(util::strip_repairs(dst)) != Some(a)
            || n == 0
            || items.len() != n
            || !items
                .iter()
                .zip(order.get(at..at.checked_add(n)?)?)
                .all(|(x, f)| is_constant(x, *f, shared))
        {
            return None;
        }
        at += n;
        used += 1;
    }
    (used > 0).then_some(used)
}

/// The static method of class `c` that `v` calls without arguments when its body returns
/// the array of the constants `order` (javac's or kotlinc's `$values()`, any name); `None`
/// when `v` is no static call.
fn values_method(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    c: &dexrs_ast::ClassAst,
    v: &Expr,
    order: &[Slot],
) -> Result<Option<MethodId>, &'static str> {
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &util::strip_repairs(v).kind
    else {
        return Ok(None);
    };
    // Another method cannot read a constant `<clinit>` holds in a local.
    if !args.is_empty()
        || util::method_class(facts, *m) != Some(c.ty)
        || order.iter().any(|s| !matches!(s, Slot::Field(_)))
    {
        return Err("the constants' array from another method");
    }
    let vm = w
        .method(*m)
        .and_then(|pos| util::method_at(unit, pos))
        .ok_or("the constants' array from another method")?;
    if !vm.access.is_static() {
        return Err("the constants' array from another method");
    }
    let [Stmt::Return(Some(e))] = vm.body.stmts.as_slice() else {
        return Err("the constants' array method does more");
    };
    if !is_constant_array(e, order, &BTreeMap::new()) {
        return Err("the constants' array is not the constants in order");
    }
    Ok(Some(*m))
}

/// The array's method of enum `c` when an IR stage cleaned its `<clinit>` (`clinit`) and
/// folded the call into the array it returns (module docs): the one static method of the
/// class without parameters whose body returns the array of the constants `order`, which
/// the original code of `<clinit>` alone calls (the program's references) and no printed
/// code calls.
fn cleaned_values_method(
    facts: &UnitFacts<'_>,
    c: &dexrs_ast::ClassAst,
    clinit: MethodId,
    order: &[Slot],
    uses: &SupportUses,
) -> Option<MethodId> {
    if order.iter().any(|s| !matches!(s, Slot::Field(_))) {
        return None;
    }
    let mut found = None;
    for m in c.methods() {
        if !m.access.is_static() || !m.params.is_empty() || m.hidden.is_some() {
            continue;
        }
        let [Stmt::Return(Some(e))] = m.body.stmts.as_slice() else {
            continue;
        };
        if !is_constant_array(e, order, &BTreeMap::new()) {
            continue;
        }
        let p = facts.program;
        let sites = p.xrefs_to_method(m.id);
        if sites.is_empty()
            || sites.iter().any(|x| x.method != clinit)
            || !p.handle_refs_to_method(m.id).is_empty()
            || uses.calls.contains_key(&m.id)
            || found.replace(m.id).is_some()
        {
            return None;
        }
    }
    found
}

/// The refusal when the callee of a `$ENTRIES` store may do more with the array than keep
/// it.
const PASSED_ON: &str = "the constants' array is passed to code that may use it otherwise";

/// Whether `s` is Kotlin 1.9+'s standard library `kotlin.enums.EnumEntriesKt.enumEntries(E[])`:
/// wraps the passed array in a read-only `EnumEntriesList` without mutating or leaking it.
fn is_kotlin_enum_entries(facts: &UnitFacts<'_>, s: MethodId) -> bool {
    util::is_method(
        facts,
        s,
        "Lkotlin/enums/EnumEntriesKt;",
        "enumEntries",
        "([Ljava/lang/Enum;)Lkotlin/enums/EnumEntries;",
    )
}

/// The static method `s` statement `st` calls when it is kotlinc's `$ENTRIES` store, `G =
/// s(a);` (or `s(a);`, its result discarded): `G` a static synthetic field of class `c`
/// other than the array field and the constants, and the one argument the array
/// (`is_array`: its local or its field, casts aside).
fn entries_store(
    facts: &UnitFacts<'_>,
    c: &dexrs_ast::ClassAst,
    st: &Stmt,
    values_field: FieldId,
    constants: &BTreeSet<FieldId>,
    is_array: &dyn Fn(&Expr) -> bool,
) -> Option<MethodId> {
    // `G = s(a);`, or `s(a);` with the result discarded (R8 removes an unread `$ENTRIES`).
    let v = if let Some((t, v)) = walk::as_assignment(st) {
        let (None, g) = walk::as_field(t)? else {
            return None;
        };
        let decl = c.field(g)?;
        if g == values_field
            || constants.contains(&g)
            || !decl.access.is_static()
            || !decl.access.is_synthetic()
        {
            return None;
        }
        v
    } else if let Stmt::Expr(e) = st {
        e
    } else {
        return None;
    };
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(s),
        kind: InvokeKind::Static,
        args,
        ..
    } = &walk::strip_casts(v).kind
    else {
        return None;
    };
    let [a] = args.as_slice() else {
        return None;
    };
    (is_array(a) && (facts.program.method_def(*s).is_some() || is_kotlin_enum_entries(facts, *s)))
        .then_some(*s)
}

/// Whether static method `s` (kotlinc's `EnumEntriesKt.enumEntries(E[])`, renamed or not)
/// only keeps the array it is given, so that `values()`, a copy of it, can stand for it:
/// on its lifted IR (bounded, charged to `fuel`), its one parameter goes only, as a
/// non-receiver argument, to one constructor called on a new instance, and that constructor
/// uses its parameter only to store it into a private final field its own class declares,
/// both besides Kotlin's `Intrinsics.checkNotNullParameter` null checks. When `s` is Kotlin's
/// external stdlib `kotlin.enums.EnumEntriesKt.enumEntries(Enum[])` absent from a single-DEX
/// slice, it is accepted by its known stdlib contract.
fn keeps_array(facts: &UnitFacts<'_>, s: MethodId, fuel: &mut Fuel) -> Result<(), &'static str> {
    if facts.program.method_def(s).is_none() && is_kotlin_enum_entries(facts, s) {
        return Ok(());
    }
    let ir = facts.ir(s).ok_or(PASSED_ON)?;
    fuel.consume(ir.insts.len() as u64 + ir.blocks.len() as u64 + 1)
        .map_err(|_| "budget")?;
    let [p] = ir.params.as_slice() else {
        return Err(PASSED_ON);
    };
    let mut target: Option<(MethodId, usize)> = None;
    each_use(&ir, *p, &mut |op, vals| match op {
        _ if is_null_check(facts, &ir, op, vals) => true,
        Op::Invoke {
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(t),
            args,
            dst: None,
        } if target.is_none() && util::is_ctor(facts, *t) => {
            let a = ir.operands_of(*args);
            let at: Vec<usize> = (0..a.len())
                .filter(|k| a.get(*k).is_some_and(|v| vals.contains(v)))
                .collect();
            let fresh = a.first().and_then(|r| ir.value(*r)).is_some_and(|r| {
                matches!(r.def, Def::Inst(d)
                    if matches!(ir.inst(d).map(|x| &x.op), Some(Op::NewInstance { .. })))
            });
            match at.as_slice() {
                [k] if *k > 0 && fresh => {
                    target = Some((*t, *k));
                    true
                }
                _ => false,
            }
        }
        _ => false,
    })?;
    let (ctor, k) = target.ok_or(PASSED_ON)?;
    let class = util::method_class(facts, ctor).ok_or(PASSED_ON)?;
    let cir = facts.ir(ctor).ok_or(PASSED_ON)?;
    fuel.consume(cir.insts.len() as u64 + cir.blocks.len() as u64 + 1)
        .map_err(|_| "budget")?;
    let this = *cir.params.first().ok_or(PASSED_ON)?;
    let q = *cir.params.get(k).ok_or(PASSED_ON)?;
    let mut stored = false;
    each_use(&cir, q, &mut |op, vals| match op {
        _ if is_null_check(facts, &cir, op, vals) => true,
        Op::InstancePut {
            obj, field, value, ..
        } if *obj == this && vals.contains(value) && !vals.contains(obj) => {
            let own = util::field_class(facts, *field) == Some(class);
            let kept = facts
                .program
                .field_def(*field)
                .and_then(|(d, i)| d.fields.get(i))
                .is_some_and(|d| d.access.is_private() && d.access.is_final());
            stored |= own && kept;
            own && kept
        }
        _ => false,
    })?;
    if stored { Ok(()) } else { Err(PASSED_ON) }
}

/// Whether `op` of `ir` is Kotlin's parameter null check,
/// `Intrinsics.checkNotNullParameter(v, "name")`, of one of the values `vals`: it only
/// throws when the value is null, which the constants' array never is.
fn is_null_check(facts: &UnitFacts<'_>, ir: &MethodIr, op: &Op, vals: &BTreeSet<ValueId>) -> bool {
    let Op::Invoke {
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(t),
        args,
        dst: None,
    } = op
    else {
        return false;
    };
    let a = ir.operands_of(*args);
    util::is_method(
        facts,
        *t,
        "Lkotlin/jvm/internal/Intrinsics;",
        "checkNotNullParameter",
        "(Ljava/lang/Object;Ljava/lang/String;)V",
    ) && a.first().is_some_and(|v| vals.contains(v))
        && a.get(1).is_none_or(|v| !vals.contains(v))
}

/// Calls `ok` on every instruction of `ir` that uses value `v` or a cast of it (with the set
/// of those values), and fails when `ok` refuses one, when a phi merges them, or when a
/// terminator uses them. Casts of `v` are followed in instruction order.
fn each_use(
    ir: &MethodIr,
    v: ValueId,
    ok: &mut dyn FnMut(&Op, &BTreeSet<ValueId>) -> bool,
) -> Result<(), &'static str> {
    let mut vals: BTreeSet<ValueId> = BTreeSet::from([v]);
    // A cast defined in a later block than one of its uses is not seen in order: two passes
    // over the blocks find every cast first.
    for _ in 0..2 {
        for b in &ir.blocks {
            for id in &b.insts {
                let inst = ir.inst(*id).ok_or(PASSED_ON)?;
                if let Op::CheckCast { dst, obj, .. } = &inst.op {
                    if vals.contains(obj) {
                        vals.insert(*dst);
                    }
                }
            }
        }
    }
    for b in &ir.blocks {
        if b.term.uses().iter().flatten().any(|u| vals.contains(u)) {
            return Err(PASSED_ON);
        }
        for id in &b.insts {
            let inst = ir.inst(*id).ok_or(PASSED_ON)?;
            if !ir.uses_of(inst).any(|u| vals.contains(&u)) {
                continue;
            }
            match &inst.op {
                Op::CheckCast { obj, .. } if vals.contains(obj) => {}
                op => {
                    if !ok(op, &vals) {
                        return Err(PASSED_ON);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether every use of static field `f` in `stmts` reads the array without changing or
/// passing it: `f.clone()`, `f[i]` (not stored into), `f.length` or `for (x : f)`, the
/// uses `values()`, which returns a copy, can stand for. A walk too deep counts as no.
fn only_read(facts: &UnitFacts<'_>, stmts: &[Stmt], f: FieldId) -> bool {
    let is_f =
        |e: &Expr| matches!(walk::as_field(util::strip_repairs(e)), Some((None, g)) if g == f);
    let (mut all, mut good, mut looped, mut bad) = (0usize, 0usize, 0usize, false);
    let w = walk::for_each_node(
        stmts,
        &mut |s| {
            if let Stmt::ForEach { iter, .. } = s {
                if is_f(iter) {
                    looped += 1;
                }
            }
        },
        &mut |e| {
            if matches!(walk::as_field(e), Some((None, g)) if g == f) {
                all += 1;
            }
            match &e.kind {
                ExprKind::Call {
                    recv: Some(r),
                    args,
                    ..
                } if args.is_empty() && is_f(r) => {
                    good += usize::from(is_clone(facts, e));
                }
                ExprKind::ArrayIndex { arr, .. } | ExprKind::ArrayLength(arr) if is_f(arr) => {
                    good += 1;
                }
                ExprKind::Assign { target, .. } | ExprKind::Unary { e: target, .. }
                    if matches!(&target.kind, ExprKind::ArrayIndex { arr, .. } if is_f(arr))
                        || is_f(target) =>
                {
                    bad = true;
                }
                _ => {}
            }
        },
    );
    !w.truncated && !bad && all == good + looped
}

/// How an enum constructor handles its implicit `name` and `ordinal` arguments.
struct CtorDrop {
    /// Index of the `name` parameter in `m.params` to drop, if present.
    name_param: Option<usize>,
    /// Index of the `ordinal` parameter in `m.params` to drop, if present.
    ordinal_param: Option<usize>,
    /// String literal passed directly to `Enum(String, int)`, if any.
    fixed_name: Option<String>,
    /// Int literal passed directly to `Enum(String, int)`, if any.
    fixed_ordinal: Option<i64>,
}

impl CtorDrop {
    fn drop_positions(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(2);
        if let Some(i) = self.name_param {
            out.push(i);
        }
        if let Some(j) = self.ordinal_param {
            out.push(j);
        }
        out
    }

    const fn has_fixed(&self) -> bool {
        self.fixed_name.is_some() || self.fixed_ordinal.is_some()
    }
}

/// The implicit `name` and `ordinal` parameters of enum constructor `m`, when they are used
/// only as the first two arguments of its constructor call; or, with the literal name and/or
/// ordinal it passes to `Enum(String, int)` instead (R8 propagates a single constant's name
/// and/or ordinal into its constructor and may either leave the dead parameter or strip it
/// from the signature: [`chain`] then requires the constant to match).
fn ctor_drop(m: &MethodAst, facts: &UnitFacts<'_>) -> Option<CtorDrop> {
    let at = util::ctor_call_at(&m.body.stmts)?;
    let Stmt::CtorCall {
        args,
        ctor,
        kind,
        outer: None,
        ..
    } = m.body.stmts.get(at)?
    else {
        return None;
    };
    let (Some(a0), Some(a1)) = (args.first(), args.get(1)) else {
        return None;
    };
    let lit = *kind == dexrs_ast::CtorKind::Super;
    if lit && !is_enum_ctor(facts, (*ctor)?) {
        return None;
    }
    let position = |e: &Expr| {
        let l = walk::as_local(e)?;
        m.params.iter().position(|p| p.local == l)
    };
    let mut param_uses = vec![0usize; m.params.len()];
    let w = walk::for_each_expr(&m.body.stmts, &mut |e| {
        if let Some(l) = walk::as_local(e) {
            if let Some(idx) = m.params.iter().position(|p| p.local == l) {
                if let Some(slot) = param_uses.get_mut(idx) {
                    *slot += 1;
                }
            }
        }
    });
    if w.truncated {
        return None;
    }
    let string_ty = util::lookup_type(facts, "Ljava/lang/String;");
    let param_is_string = |idx: usize| {
        m.params
            .get(idx)
            .and_then(|p| m.body.local(p.local))
            .is_some_and(|l| matches!(l.ty, JType::Class { ty, .. } if Some(ty) == string_ty))
    };
    let param_is_int = |idx: usize| {
        m.params
            .get(idx)
            .and_then(|p| m.body.local(p.local))
            .is_some_and(|l| l.ty == JType::INT)
    };
    let p0 = position(a0);
    let p1 = position(a1);
    if !lit {
        // Delegating `this(..)` call: must forward params 0 and 1 without using them elsewhere.
        if p0 != Some(0) || p1 != Some(1) {
            return None;
        }
        if param_uses.first() != Some(&1) || param_uses.get(1) != Some(&1) {
            return None;
        }
        return Some(CtorDrop {
            name_param: Some(0),
            ordinal_param: Some(1),
            fixed_name: None,
            fixed_ordinal: None,
        });
    }
    // `super(a0, a1)` calling `Enum(String, int)`.
    let (name_param, fixed_name) = if let ExprKind::Lit(Literal::Str(n)) = &a0.kind {
        // R8 either kept an unused String parameter at slot 0 or stripped it.
        let dead =
            (p1 != Some(0) && param_uses.first() == Some(&0) && param_is_string(0)).then_some(0);
        (dead, Some(n.to_string_lossy()))
    } else {
        let idx = p0?;
        if param_uses.get(idx) != Some(&1) {
            return None;
        }
        (Some(idx), None)
    };
    let (ordinal_param, fixed_ordinal) = if let Some(o) = int_literal(a1) {
        // R8 either kept an unused int parameter (slot 1 when name is at 0, else slot 0)
        // or stripped it completely (e.g. `<init>(String name, String value)`).
        let cand = usize::from(name_param == Some(0));
        let dead =
            (name_param != Some(cand) && param_uses.get(cand) == Some(&0) && param_is_int(cand))
                .then_some(cand);
        (dead, Some(o))
    } else {
        let idx = p1?;
        if Some(idx) == name_param || param_uses.get(idx) != Some(&1) {
            return None;
        }
        (Some(idx), None)
    };
    Some(CtorDrop {
        name_param,
        ordinal_param,
        fixed_name,
        fixed_ordinal,
    })
}

/// The `int`-promotable integral literal value of `e`, including `byte`/`short`/`char`
/// literals and integral casts over them (which d8/R8 produce when sharing a constant
/// register between the `int` ordinal and a narrow parameter).
fn int_literal(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Lit(Literal::Int(n)) => Some(i64::from(*n)),
        ExprKind::Lit(Literal::Byte(n)) => Some(i64::from(*n)),
        ExprKind::Lit(Literal::Short(n)) => Some(i64::from(*n)),
        ExprKind::Lit(Literal::Char(n)) => Some(i64::from(*n)),
        ExprKind::Cast {
            ty: JType::Prim(p),
            e: inner,
        } => {
            let v = int_literal(inner)?;
            match p {
                dexrs_model::Prim::Byte => Some(i64::from(v as i8)),
                dexrs_model::Prim::Short => Some(i64::from(v as i16)),
                dexrs_model::Prim::Char => Some(i64::from(v as u16)),
                dexrs_model::Prim::Int => Some(i64::from(v as i32)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Follows the constructor chain of the creation `new_expr` down to the constructor of
/// enum `ty` that takes the name and ordinal first (or to `Enum(String, int)` itself, for an
/// enum without constructors): the name, the ordinal, the arguments after them, the
/// anonymous subclass created, if any, and that constructor. The enum's own
/// synthetic constructors it delegates through join `delegates`.
#[allow(clippy::type_complexity, reason = "one tuple of the chain's results")]
fn chain(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    ty: TypeId,
    new_expr: &Expr,
    delegates: &mut BTreeSet<MethodId>,
) -> Result<(String, i64, Vec<Expr>, Option<(usize, ClassId)>, MethodId), &'static str> {
    let (first, args, created) = match &new_expr.kind {
        ExprKind::New {
            ctor: Some(first),
            args,
            outer: None,
            body: None,
            ty: t,
        } => (*first, args.clone(), t.class_id()),
        // Redex's creating method: a static method of the enum whose body is `return new
        // E(p0, p1, ..);`, its parameters passed on in order, each once; the call evaluates
        // its arguments as the creation would. It joins `delegates` (only `<clinit>` may call
        // it).
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(f),
            args,
            ..
        } if util::method_class(facts, *f) == Some(ty) => {
            let fm = w
                .method(*f)
                .and_then(|pos| util::method_at(unit, pos))
                .ok_or("constant is no creation")?;
            let [Stmt::Return(Some(e))] = fm.body.stmts.as_slice() else {
                return Err("constant is no creation");
            };
            let ExprKind::New {
                ctor: Some(c0),
                args: inner,
                outer: None,
                body: None,
                ty: t,
            } = &util::strip_repairs(e).kind
            else {
                return Err("constant is no creation");
            };
            let params: Vec<LocalId> = fm.params.iter().map(|p| p.local).collect();
            if !fm.access.is_static()
                || inner.len() != params.len()
                || args.len() != params.len()
                || !inner
                    .iter()
                    .zip(&params)
                    .all(|(x, p)| walk::as_local(util::strip_repairs(x)) == Some(*p))
            {
                return Err("constant is no creation");
            }
            delegates.insert(*f);
            (*c0, args.clone(), t.class_id())
        }
        _ => return Err("constant is no creation"),
    };
    let created = created.ok_or("constant is no creation")?;
    let mut ctor = first;
    let mut args: Vec<Expr> = args;
    // R8 inlines trivial constructors: a constant body may be created through the enum's own
    // constructor, and the enum through `Enum(String, int)`. The class created still says
    // whether the constant has a body. Java runs the constructors the creation skips, so a
    // skipped class must declare none.
    let has_ctor = |t: TypeId| {
        facts
            .program
            .class(t)
            .is_none_or(|d| d.methods.iter().any(|m| util::is_ctor(facts, m.id)))
    };
    let mut body: Option<(usize, ClassId)> = None;
    if created != ty {
        if util::method_class(facts, first) != Some(created) && has_ctor(created) {
            return Err("constant bypasses its class's constructors");
        }
        body = Some(constant_body(unit, facts, w, ty, created)?);
    }
    if is_enum_ctor(facts, first) {
        if has_ctor(ty) {
            return Err("constant bypasses its class's constructors");
        }
        let [n, o] = args.as_slice() else {
            return Err("no name and ordinal");
        };
        let ExprKind::Lit(Literal::Str(n)) = &n.kind else {
            return Err("name is no literal");
        };
        let o = int_literal(o).ok_or("ordinal is no literal")?;
        return Ok((n.to_string_lossy(), o, Vec::new(), body, first));
    }
    for _ in 0..16 {
        let pos = w.method(ctor).ok_or("constructor outside the unit")?;
        let m = util::method_at(unit, pos).ok_or("constructor outside the unit")?;
        let class = unit.classes.get(pos.0).ok_or("no class")?;
        if !util::has_code(m) {
            return Err("constructor not structured");
        }
        if args.len() != m.params.len() {
            return Err("argument count differs");
        }
        if class.ty != ty {
            match body {
                None => body = Some(constant_body(unit, facts, w, ty, class.ty)?),
                Some((_, id)) if id == class.id => {}
                Some(_) => return Err("constant through two subclasses"),
            }
        } else if !m.access.is_synthetic() {
            // The constructor the source constant calls.
            let drop = ctor_drop(m, facts).ok_or("constructor uses the name or ordinal")?;
            let name = if let Some(pn) = drop.name_param {
                let n = args.get(pn).ok_or("no name and ordinal")?;
                let ExprKind::Lit(Literal::Str(s)) = &n.kind else {
                    return Err("name is no literal");
                };
                let s = s.to_string_lossy();
                if drop.fixed_name.as_deref().is_some_and(|f| f != s) {
                    return Err("constructor uses the name or ordinal");
                }
                s
            } else {
                drop.fixed_name.clone().ok_or("no name and ordinal")?
            };
            let ordinal = if let Some(po) = drop.ordinal_param {
                let o = args.get(po).ok_or("no name and ordinal")?;
                let Some(v) = int_literal(o) else {
                    return Err("ordinal is no literal");
                };
                if drop.fixed_ordinal.is_some_and(|f| f != v) {
                    return Err("constructor uses the name or ordinal");
                }
                v
            } else {
                drop.fixed_ordinal.ok_or("no name and ordinal")?
            };
            let positions = drop.drop_positions();
            util::drop_args(&mut args, &positions);
            return Ok((name, ordinal, args, body, m.id));
        }
        if class.ty == ty && m.hidden.is_none() {
            delegates.insert(m.id);
        }
        // Delegation only: the call is the whole body.
        let stmts: Vec<&Stmt> = m
            .body
            .stmts
            .iter()
            .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
            .collect();
        let [
            Stmt::CtorCall {
                ctor: Some(next),
                args: next_args,
                outer: None,
                ..
            },
        ] = stmts.as_slice()
        else {
            return Err("constructor does more than delegate");
        };
        let subst: BTreeMap<LocalId, Expr> = m
            .params
            .iter()
            .map(|p| p.local)
            .zip(args.iter().cloned())
            .collect();
        let mut mapped = Vec::with_capacity(next_args.len());
        for a in next_args {
            let mut a = a.clone();
            // Parameters and literals pass on as they are; a computation over them (Kotlin's
            // `$default` constructor: `(mask & 1) == 0 ? z : false`) passes on when the
            // constant's arguments make it a constant choice, which the constant then
            // passes directly. Every argument of the creation must then be pure: the
            // folded call evaluates only the ones it keeps.
            let mut computed = false;
            let mut ok = true;
            walk::for_each_expr_in(&a, &mut |x| match &x.kind {
                ExprKind::Local(l) => ok &= subst.contains_key(l),
                ExprKind::Lit(_) | ExprKind::Cast { .. } => {}
                ExprKind::Binary { .. } | ExprKind::Unary { .. } | ExprKind::Cond { .. } => {
                    computed = true;
                }
                _ => ok = false,
            });
            if !ok {
                return Err("delegation computes an argument");
            }
            util::subst_locals_expr(&mut a, &subst);
            if computed {
                let known = facts.plan.known();
                if !args.iter().all(|x| util::is_pure_value(known, x)) {
                    return Err("delegation computes an argument");
                }
                a = fold_choice(&a, 0).ok_or("delegation computes an argument")?;
            }
            mapped.push(a);
        }
        // A tag argument for an access constructor (d8's null, R8's int) is dropped by the
        // next constructor's own call; keep everything and go on.
        ctor = *next;
        args = mapped;
    }
    Err("constructor chain too long")
}

/// The position and id of `sub`, a constant body of enum `ty` in the unit: javac's `ACC_ENUM`
/// anonymous subclass, or any other subclass of the enum (R8's stripped bodies, kotlinc's
/// named entry classes) that only one constant's creation names.
fn constant_body(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    ty: TypeId,
    sub: TypeId,
) -> Result<(usize, ClassId), &'static str> {
    const OUTSIDE: &str = "constant body outside the unit";
    let at = w.class(sub).ok_or(OUTSIDE)?;
    let class = unit.classes.get(at).ok_or(OUTSIDE)?;
    let def = facts.program.class(sub).ok_or("subclass not defined")?;
    let anonymous = facts
        .program
        .class_decl(sub)
        .is_some_and(|d| d.nested && d.simple_name.is_none());
    if def.superclass != Some(ty)
        || !(def.access.is_enum() && anonymous || only_created_by_clinit(facts, class, ty))
    {
        return Err("constant of another class");
    }
    Ok((at, class.id))
}

/// Whether `m` is `java.lang.Enum(String, int)`.
fn is_enum_ctor(facts: &UnitFacts<'_>, m: MethodId) -> bool {
    util::is_method(
        facts,
        m,
        "Ljava/lang/Enum;",
        "<init>",
        "(Ljava/lang/String;I)V",
    )
}

/// The value argument `e` of a delegating constructor call stands for once its parameters
/// are replaced by the constant's arguments: `e` itself when it computes nothing, the
/// branch a constant condition chooses (`(3 & 1) == 0 ? z : false` is `false`), or the
/// literal a constant `int`/`boolean` computation gives; `None` when it computes something
/// that depends on more than literals. Bounded by the walk depth.
fn fold_choice(e: &Expr, depth: usize) -> Option<Expr> {
    if depth > walk::WALK_DEPTH {
        return None;
    }
    match &e.kind {
        ExprKind::Cond { c, t, e: f } => {
            let Literal::Bool(b) = fold_lit(c, depth + 1)? else {
                return None;
            };
            fold_choice(if b { t } else { f }, depth + 1)
        }
        ExprKind::Binary { .. } | ExprKind::Unary { .. } => {
            let lit = fold_lit(e, depth + 1)?;
            Some(Expr::synth(ExprKind::Lit(lit), e.ty.clone()))
        }
        ExprKind::Cast { ty, e: x } => {
            let inner = fold_choice(x, depth + 1)?;
            let mut out = e.clone();
            out.kind = ExprKind::Cast {
                ty: ty.clone(),
                e: Box::new(inner),
            };
            Some(out)
        }
        _ => Some(e.clone()),
    }
}

/// The `int` or `boolean` literal a computation over literals gives: the bitwise and
/// comparison operators of Kotlin's default masks, `!`, and the conditional operators;
/// `None` for anything else (or an overflow).
fn fold_lit(e: &Expr, depth: usize) -> Option<Literal> {
    use dexrs_ast::{JBinOp, JUnOp};
    if depth > walk::WALK_DEPTH {
        return None;
    }
    match &e.kind {
        ExprKind::Lit(l @ (Literal::Int(_) | Literal::Bool(_))) => Some(l.clone()),
        ExprKind::Unary {
            op: JUnOp::Not,
            e: x,
        } => match fold_lit(x, depth + 1)? {
            Literal::Bool(b) => Some(Literal::Bool(!b)),
            _ => None,
        },
        ExprKind::Binary { op, l, r } => {
            let (a, b) = (fold_lit(l, depth + 1)?, fold_lit(r, depth + 1)?);
            match (a, b) {
                (Literal::Int(a), Literal::Int(b)) => Some(match op {
                    JBinOp::And => Literal::Int(a & b),
                    JBinOp::Or => Literal::Int(a | b),
                    JBinOp::Xor => Literal::Int(a ^ b),
                    JBinOp::Add => Literal::Int(a.checked_add(b)?),
                    JBinOp::Sub => Literal::Int(a.checked_sub(b)?),
                    JBinOp::Eq => Literal::Bool(a == b),
                    JBinOp::Ne => Literal::Bool(a != b),
                    JBinOp::Lt => Literal::Bool(a < b),
                    JBinOp::Le => Literal::Bool(a <= b),
                    JBinOp::Gt => Literal::Bool(a > b),
                    JBinOp::Ge => Literal::Bool(a >= b),
                    _ => return None,
                }),
                (Literal::Bool(a), Literal::Bool(b)) => Some(Literal::Bool(match op {
                    JBinOp::CondAnd | JBinOp::And => a && b,
                    JBinOp::CondOr | JBinOp::Or => a || b,
                    JBinOp::Xor | JBinOp::Ne => a != b,
                    JBinOp::Eq => a == b,
                    _ => return None,
                })),
                _ => None,
            }
        }
        ExprKind::Cond { c, t, e: f } => match fold_lit(c, depth + 1)? {
            Literal::Bool(true) => fold_lit(t, depth + 1),
            Literal::Bool(false) => fold_lit(f, depth + 1),
            _ => None,
        },
        _ => None,
    }
}

/// Whether subclass `s` of enum `ty` is named only where the enum's `<clinit>` creates it:
/// its type by one `new-instance` there, its constructors only from there or from
/// themselves, its other members only from its own code, and no declaration elsewhere (a
/// field, a prototype, a superclass) names it. A constant body prints nowhere else, so
/// nothing else may need its name.
fn only_created_by_clinit(facts: &UnitFacts<'_>, s: &dexrs_ast::ClassAst, ty: TypeId) -> bool {
    let p = facts.program;
    let in_clinit = |m: MethodId| {
        util::method_class(facts, m) == Some(ty) && util::method_name(facts, m) == Some("<clinit>")
    };
    let sites = p.xrefs_to_type(s.ty);
    if sites.len() != 1 || !sites.iter().all(|x| in_clinit(x.method)) {
        return false;
    }
    let own = |m: MethodId| util::method_class(facts, m) == Some(s.ty);
    for m in s.methods() {
        let ctor = m.kind == dexrs_ast::MethodKind::Constructor;
        let ok = p
            .xrefs_to_method(m.id)
            .iter()
            .all(|x| own(x.method) || ctor && in_clinit(x.method));
        if !ok {
            return false;
        }
    }
    for f in s.fields() {
        if !p.xrefs_to_field(f.id).iter().all(|x| own(x.method)) {
            return false;
        }
    }
    let (Some(sid), Some(eid)) = (p.class_id(s.ty), p.class_id(ty)) else {
        return false;
    };
    // The enum itself names it in `<clinit>` (above) and its member-class list; none of its
    // declarations may.
    let Some(e) = p.class(ty) else {
        return false;
    };
    let symbols = facts.symbols();
    let names = |t: TypeId| symbols.element_type(t).unwrap_or(t) == s.ty;
    let in_decls = e
        .fields
        .iter()
        .any(|f| symbols.get_field(f.id).is_some_and(|x| names(x.ty)))
        || e.methods.iter().any(|m| {
            symbols
                .get_method(m.id)
                .and_then(|x| symbols.get_proto(x.proto))
                .is_some_and(|pr| names(pr.ret) || pr.params.iter().any(|t| names(*t)))
        });
    !in_decls
        && crate::refs::referring_classes(p, facts.plan.decl_refs(), RefKey::Class(s.ty))
            .into_iter()
            .all(|c| c == sid || c == eid)
}

/// A call of member `g` that javac generates for enum `t` (`values()`, `valueOf(arg)`),
/// which has no method id when R8 removed or renamed it.
fn generated_call(t: TypeId, g: Generated, arg: Option<Expr>) -> Expr {
    let (name, ty) = match g {
        Generated::Values => ("values", JType::class(t).array_of()),
        Generated::ValueOf => ("valueOf", JType::class(t)),
    };
    Expr::synth(
        ExprKind::SynthCall {
            class: t,
            name: name.into(),
            recv: None,
            type_args: Vec::new(),
            args: arg.into_iter().collect(),
        },
        ty,
    )
}

/// Applies plan `p`; `w` holds the positions of `unit`.
fn rewrite(unit: &mut UnitAst, facts: &UnitFacts<'_>, p: &Plan, w: &Where) {
    // Hide the support members and the constant fields; the subclasses' constructors.
    for m in &p.support {
        w.hide(
            unit,
            MemberKey::Method(*m),
            HiddenReason::new(HideKind::EnumSupport),
        );
    }
    if let Some(f) = p.values_field {
        w.hide(
            unit,
            MemberKey::Field(f),
            HiddenReason::new(HideKind::EnumSupport),
        );
    }
    for k in &p.constants {
        let Some(field) = k.field else {
            continue;
        };
        w.hide(
            unit,
            MemberKey::Field(field),
            HiddenReason::new(HideKind::EnumSupport),
        );
        if let Some((sci, sid)) = k.body {
            let ctor_ids: Vec<MethodId> = unit
                .classes
                .get(sci)
                .map(|s| util::ctors(s).map(|m| m.id).collect())
                .unwrap_or_default();
            for m in ctor_ids {
                w.hide(
                    unit,
                    MemberKey::Method(m),
                    HiddenReason::new(HideKind::EnumSupport),
                );
            }
            w.hide(
                unit,
                MemberKey::Class(sid),
                HiddenReason::absorbed(HideKind::Anonymous, MemberKey::Field(field)),
            );
        }
    }
    // The enum's constructors.
    let ty = unit.classes.get(p.class).map(|c| c.ty);
    let ctor_ids: Vec<MethodId> = unit
        .classes
        .get(p.class)
        .map(|c| util::ctors(c).map(|m| m.id).collect())
        .unwrap_or_default();
    for id in ctor_ids {
        let Some(m) = w.method(id).and_then(|pos| util::method_at_mut(unit, pos)) else {
            continue;
        };
        let Some(drop) = ctor_drop(m, facts) else {
            continue;
        };
        let positions = drop.drop_positions();
        if let Some(Stmt::CtorCall {
            kind,
            args,
            implicit,
            ..
        }) = m
            .body
            .stmts
            .iter_mut()
            .find(|s| matches!(s, Stmt::CtorCall { .. }))
        {
            match kind {
                dexrs_ast::CtorKind::Super => *implicit = true,
                dexrs_ast::CtorKind::This => util::drop_args(args, &positions),
            }
        }
        util::drop_params(m, &positions);
    }
    // <clinit>: the constants and the $VALUES store go; shared locals read the fields;
    // other reads of $VALUES call values().
    if let Some(m) = w
        .method(p.clinit)
        .and_then(|pos| util::method_at_mut(unit, pos))
    {
        let rest: Vec<Stmt> = m
            .body
            .stmts
            .split_off(p.clinit_stmts.min(m.body.stmts.len()));
        m.body.stmts = rest;
        let shared: BTreeMap<LocalId, Expr> = p
            .shared
            .iter()
            .map(|(l, f)| {
                let t = ty.map_or(JType::Null, JType::class);
                (
                    *l,
                    Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: *f,
                        },
                        t,
                    ),
                )
            })
            .collect();
        util::subst_locals(&mut m.body.stmts, &shared);
        util::subst_locals(&mut m.body.stmts, &p.named_reads);
        // kotlinc's `$ENTRIES` store passes `values()` instead of the array's local.
        if let (Some(a), Some(t)) = (p.array_local, ty) {
            let values = BTreeMap::from([(a, generated_call(t, Generated::Values, None))]);
            util::subst_locals(&mut m.body.stmts, &values);
        }
        if m.body.stmts.is_empty() {
            m.hidden = Some(HiddenReason::new(HideKind::EnumSupport));
        }
    }
    // Reads of the array in the enum's code call `values()`, which returns a copy of it
    // (`plan` proved every use only reads).
    if let (Some(vf), Some(t)) = (p.values_field, ty) {
        for id in &p.readers {
            let Some(m) = w.method(*id).and_then(|pos| util::method_at_mut(unit, pos)) else {
                continue;
            };
            walk::rewrite_exprs(&mut m.body.stmts, |e| {
                let is_f = |x: &Expr| matches!(walk::as_field(util::strip_repairs(x)), Some((None, f)) if f == vf);
                let whole = match &e.kind {
                    ExprKind::Call {
                        recv: Some(r),
                        args,
                        ..
                    } => args.is_empty() && is_f(r) && is_clone(facts, e),
                    _ => is_f(e),
                };
                if !whole {
                    return false;
                }
                walk::replace_expr(e, generated_call(t, Generated::Values, None));
                true
            });
        }
    }
    // Renamed generated members something calls: they call the generated one.
    if let Some(t) = ty {
        for (id, g) in &p.renamed {
            let Some(m) = w.method(*id).and_then(|pos| util::method_at_mut(unit, pos)) else {
                continue;
            };
            let arg = m.params.first().and_then(|x| {
                m.body
                    .local(x.local)
                    .map(|d| Expr::local(x.local, d.ty.clone()))
            });
            m.body.stmts = vec![Stmt::Return(Some(generated_call(t, *g, arg)))];
        }
    }
    // The constants.
    if let Some(c) = unit.classes.get_mut(p.class) {
        for (ordinal, k) in p.constants.iter().enumerate() {
            let Some(field) = k.field else {
                c.named_enum_constants.push((
                    ordinal,
                    JEnumConstantNamed {
                        name: k.name.as_str().into(),
                        args: k.args.clone(),
                        body: None,
                        locals: Vec::new(),
                        annotations: Vec::new(),
                        comments: Vec::new(),
                    },
                ));
                continue;
            };
            // The constant carries its field's annotations (as §9 prints them: the skeleton
            // gave the field its RUNTIME and BUILD ones).
            let annotations = c
                .field(field)
                .map(|f| f.annotations.clone())
                .unwrap_or_default();
            c.enum_constants.push(JEnumConstant {
                field,
                args: k.args.clone(),
                body: k.body.map(|b| b.1),
                locals: Vec::new(),
                annotations,
                comments: Vec::new(),
            });
            c.folds.push(JavaFold::EnumConstant {
                field,
                ctor: k.ctor,
            });
        }
    }
}
