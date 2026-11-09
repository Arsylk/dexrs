//! Enums (`docs/DECOMPILE.md` §8): a class extending `java.lang.Enum` whose `<clinit>`
//! builds its constants and the array of them into one static field, recognised by that
//! shape and never by member names, which R8 renames: the name and ordinal constructor
//! parameters, constant bodies in anonymous subclasses, constants built through access
//! constructors.
//!
//! **Condition.** The class is `ACC_ENUM`, extends `java.lang.Enum`, and its `<clinit>`
//! starts with one store per `ACC_ENUM` field, in ordinal order (`A = new E("A", 0, ..)`,
//! or R8's `E e = new E("A", 0, ..); A = e;`), each creating the enum or an `ACC_ENUM`
//! anonymous subclass of the unit through constructors that only delegate down to a
//! constructor of the enum taking the name and ordinal first and passing them to
//! `Enum(String, int)`; the name is the one the constant's field prints under (an R8-renamed
//! field would change `name()`: left alone until the alias table names such fields), the
//! ordinal its position, the other arguments need no variable of `<clinit>`. Then the array
//! of the constants in order goes into a static field of type `E[]`, whatever its name
//! (javac's `$VALUES`): directly, from a static method of the class returning it (javac's
//! `$values()`, which only `<clinit>` calls), or through R8's local (`E[] a = new E[n];
//! a[0] = A; ..; F = a;`). Every constructor of the enum is structured and uses the name and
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
    Expr, ExprKind, HiddenReason, HideKind, JEnumConstant, JType, Literal, LocalId, MemberAst,
    MemberKey, MethodAst, Stmt, UnitAst,
};
use dexrs_ir::{Fuel, InvokeTarget};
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
    field: FieldId,
    args: Vec<Expr>,
    body: Option<(usize, ClassId)>,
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
                match plan(unit, facts, *ci, &w, &uses) {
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
fn plan(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    w: &Where,
    uses: &SupportUses,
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
    let mut local_uses: Option<Option<Vec<walk::LocalUses>>> = None;
    let mut i = 0;
    while let Some(s) = stmts.get(i) {
        // `F = new ..;` or `T l = new ..; F = l;`
        let (field, new, used) = if let Some((t, v)) = walk::as_assignment(s) {
            let Some((None, f)) = walk::as_field(t) else {
                break;
            };
            if !enum_fields.contains(&f) {
                break;
            }
            (f, v, 1)
        } else if let Stmt::Declare {
            local,
            init: Some(v),
        } = s
        {
            let Some((t, r)) = stmts.get(i + 1).and_then(|n| walk::as_assignment(n)) else {
                break;
            };
            let Some((None, f)) = walk::as_field(t) else {
                break;
            };
            if walk::as_local(r) != Some(*local) || !enum_fields.contains(&f) {
                break;
            }
            let counted = local_uses.get_or_insert_with(|| {
                let (u, w) = walk::local_uses(&clinit.body);
                (!w.truncated).then_some(u)
            });
            if !util::effectively_final_in(counted.as_deref(), &clinit.body, *local) {
                return Err("constant variable assigned twice");
            }
            shared.insert(*local, f);
            (f, v, 2)
        } else {
            break;
        };
        let k = constants.len();
        let (name, ordinal, args, body) = chain(unit, facts, w, c.ty, new)?;
        // The constant prints under its field's name, which must be the name `name()`
        // returns (R8 renames the fields; the alias table would have to name them).
        if facts.plan.aliases().field_name(facts.symbols(), field) != name.as_str() {
            return Err("constant name differs from its field");
        }
        if usize::try_from(ordinal).ok() != Some(k) {
            return Err("ordinal out of order");
        }
        if args.iter().any(reads_code_state) {
            return Err("constant argument reads a variable");
        }
        if constants.iter().any(|x| x.field == field) {
            return Err("constant stored twice");
        }
        constants.push(Constant { field, args, body });
        i += used;
    }
    if constants.len() != enum_fields.len() {
        return Err("not every enum field built in order");
    }
    // The array of the constants into one static field, whatever its name (R8 renames
    // javac's `$VALUES` and may inline `$values()`).
    let order: Vec<FieldId> = constants.iter().map(|k| k.field).collect();
    let rest = stmts.get(i..).unwrap_or_default();
    let found = array_store(unit, facts, w, c, rest, &order, &shared)?;
    let values_field = found.field;
    let mut support: Vec<MethodId> = found.source.into_iter().collect();
    i += found.used;
    if let Some(a) = found.local {
        let later: Vec<Stmt> = clinit.body.stmts.iter().skip(i).cloned().collect();
        if !util::surely_none(&later, |e| walk::as_local(e) == Some(a)) {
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
    // Every constructor: name and ordinal only passed on.
    for m in util::ctors(c) {
        if !util::has_code(m) {
            return Err("a constructor is not structured");
        }
        ctor_drop(m, facts).ok_or("a constructor uses the name or ordinal")?;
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
        let code: Vec<Stmt> = body.body.stmts.iter().skip(skip).cloned().collect();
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
    })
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
fn is_constant(x: &Expr, f: FieldId, shared: &BTreeMap<LocalId, FieldId>) -> bool {
    let x = util::strip_repairs(x);
    matches!(walk::as_field(x), Some((None, g)) if g == f)
        || walk::as_local(x).is_some_and(|l| shared.get(&l) == Some(&f))
}

/// Whether `e` is `new E[]{F0, F1, ..}` with exactly the constants `order`, or an empty
/// array for an enum without constants.
fn is_constant_array(e: &Expr, order: &[FieldId], shared: &BTreeMap<LocalId, FieldId>) -> bool {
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
    order: &[FieldId],
    shared: &BTreeMap<LocalId, FieldId>,
) -> Result<ArrayStore, &'static str> {
    const NO_STORE: &str = "no store of the constants' array";
    let first = rest.first().ok_or(NO_STORE)?;
    // `F = <array>` or `F = m()`.
    if let Some((t, v)) = walk::as_assignment(first) {
        let field = array_field(facts, c, t).ok_or(NO_STORE)?;
        if let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = &util::strip_repairs(v).kind
        {
            if !args.is_empty() || util::method_class(facts, *m) != Some(c.ty) {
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
            return Ok(ArrayStore {
                field,
                used: 1,
                source: Some(*m),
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
        _ => return Err(NO_STORE),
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
        source: None,
        local: Some(*local),
    })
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

/// The first two parameters of enum constructor `m` (name and ordinal), when they are used
/// only as the first two arguments of its constructor call.
fn ctor_drop(m: &MethodAst, facts: &UnitFacts<'_>) -> Option<(LocalId, LocalId)> {
    let name = m.params.first()?.local;
    let ordinal = m.params.get(1)?.local;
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
    if args.len() < 2
        || args.first().and_then(walk::as_local) != Some(name)
        || args.get(1).and_then(walk::as_local) != Some(ordinal)
    {
        return None;
    }
    if *kind == dexrs_ast::CtorKind::Super {
        let target = (*ctor)?;
        if !util::is_method(
            facts,
            target,
            "Ljava/lang/Enum;",
            "<init>",
            "(Ljava/lang/String;I)V",
        ) {
            return None;
        }
    }
    // Used nowhere else.
    let mut uses = 0usize;
    let w = walk::for_each_expr(&m.body.stmts, &mut |e| {
        if matches!(walk::as_local(e), Some(l) if l == name || l == ordinal) {
            uses += 1;
        }
    });
    (!w.truncated && uses == 2).then_some((name, ordinal))
}

/// Follows the constructor chain of the creation `new_expr` down to the constructor of
/// enum `ty` that takes the name and ordinal first: the name, the ordinal, the arguments
/// after them, and the anonymous subclass created, if any.
#[allow(clippy::type_complexity, reason = "one tuple of the chain's results")]
fn chain(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    w: &Where,
    ty: TypeId,
    new_expr: &Expr,
) -> Result<(String, i64, Vec<Expr>, Option<(usize, ClassId)>), &'static str> {
    let ExprKind::New {
        ctor: Some(first),
        args,
        outer: None,
        body: None,
        ..
    } = &new_expr.kind
    else {
        return Err("constant is no creation");
    };
    let mut ctor = *first;
    let mut args: Vec<Expr> = args.clone();
    let mut body: Option<(usize, ClassId)> = None;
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
            // A constant body: an ACC_ENUM anonymous subclass of the enum.
            let def = facts
                .program
                .class(class.ty)
                .ok_or("subclass not defined")?;
            let anonymous = facts
                .program
                .class_decl(class.ty)
                .is_some_and(|d| d.nested && d.simple_name.is_none());
            if !def.access.is_enum() || def.superclass != Some(ty) || !anonymous {
                return Err("constant of another class");
            }
            match body {
                None => body = Some((pos.0, class.id)),
                Some((_, id)) if id == class.id => {}
                Some(_) => return Err("constant through two subclasses"),
            }
        } else if !m.access.is_synthetic() {
            // The constructor the source constant calls.
            let (Some(n), Some(o)) = (args.first(), args.get(1)) else {
                return Err("no name and ordinal");
            };
            let ExprKind::Lit(Literal::Str(name)) = &n.kind else {
                return Err("name is no literal");
            };
            let ExprKind::Lit(Literal::Int(ordinal)) = o.kind else {
                return Err("ordinal is no literal");
            };
            ctor_drop(m, facts).ok_or("constructor uses the name or ordinal")?;
            return Ok((
                name.to_string_lossy(),
                i64::from(ordinal),
                args.split_off(2),
                body,
            ));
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
            let only_params_or_literals = {
                let mut ok = true;
                walk::for_each_expr_in(&a, &mut |x| {
                    ok &= match &x.kind {
                        ExprKind::Local(l) => subst.contains_key(l),
                        ExprKind::Lit(_) | ExprKind::Cast { .. } => true,
                        _ => false,
                    };
                });
                ok
            };
            if !only_params_or_literals {
                return Err("delegation computes an argument");
            }
            util::subst_locals_expr(&mut a, &subst);
            mapped.push(a);
        }
        // A tag argument for an access constructor (d8's null, R8's int) is dropped by the
        // next constructor's own call; keep everything and go on.
        ctor = *next;
        args = mapped;
    }
    Err("constructor chain too long")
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
        w.hide(
            unit,
            MemberKey::Field(k.field),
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
                HiddenReason::absorbed(HideKind::Anonymous, MemberKey::Field(k.field)),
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
        if ctor_drop(m, facts).is_none() {
            continue;
        }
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
                dexrs_ast::CtorKind::This => util::drop_args(args, &[0, 1]),
            }
        }
        util::drop_params(m, &[0, 1]);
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
        for k in &p.constants {
            // The constant carries its field's annotations (as §9 prints them: the skeleton
            // gave the field its RUNTIME and BUILD ones).
            let annotations = c
                .field(k.field)
                .map(|f| f.annotations.clone())
                .unwrap_or_default();
            c.enum_constants.push(JEnumConstant {
                field: k.field,
                args: k.args.clone(),
                body: k.body.map(|b| b.1),
                locals: Vec::new(),
                annotations,
                comments: Vec::new(),
            });
        }
    }
}
