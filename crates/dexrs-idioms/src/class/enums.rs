//! Enums (`docs/DECOMPILE.md` §8): a class extending `java.lang.Enum` with `$VALUES`
//! (assigned directly or from a private static synthetic `$values()`), `values()`,
//! `valueOf()`, the name and ordinal constructor parameters, `<clinit>` building the
//! constants, constant bodies in anonymous subclasses, and constants built through access
//! constructors.
//!
//! **Condition.** The class is `ACC_ENUM`, extends `java.lang.Enum`, and its `<clinit>`
//! has the javac or d8 shape: it starts with one store per `ACC_ENUM` field, in ordinal
//! order (`A = new E("A", 0, ..)`, or R8's `E e = new E("A", 0, ..); A = e;`), each
//! creating the enum or an `ACC_ENUM` anonymous subclass of the unit through constructors
//! that only delegate down to a constructor of the enum taking the name and ordinal first
//! and passing them to `Enum(String, int)`; the name is the field's, the ordinal its
//! position, the other arguments need no variable of `<clinit>`; then `$VALUES` is assigned
//! from `$values()` or from an array of the constants in order. Every constructor of the
//! enum is structured and uses the name and ordinal parameters only to pass them on;
//! `values()` and `valueOf(String)` have the generated bodies. When any of this fails the
//! enum is left alone, and the class-level fallback of `docs/DECOMPILE.md` §11 prints it.
//!
//! **Rewrite.** The constants become [`JEnumConstant`]s with the remaining arguments and,
//! for a subclass, its body; their fields, `$VALUES`, `$values()`, `values()`, `valueOf()`
//! and the subclasses' constructors are hidden ([`HideKind::EnumSupport`]); the constant
//! statements and the `$VALUES` store leave `<clinit>`, whose other reads of `$VALUES` read
//! `values()` instead; every constructor loses the name and ordinal parameters, its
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
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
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
    values_method: Option<MethodId>,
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
        let uses = SupportUses::new(unit, facts, &candidates);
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
    values_calls: BTreeMap<MethodId, BTreeSet<util::Owner>>,
    /// Whether the walk saw all the code.
    complete: bool,
}

impl SupportUses {
    fn new(unit: &UnitAst, facts: &UnitFacts<'_>, candidates: &[usize]) -> Self {
        let mut fields: BTreeSet<FieldId> = BTreeSet::new();
        let mut methods: BTreeSet<MethodId> = BTreeSet::new();
        for ci in candidates {
            let Some(c) = unit.classes.get(*ci) else {
                continue;
            };
            fields.extend(c.fields().filter(|f| f.access.is_static()).map(|f| f.id));
            methods.extend(
                c.methods()
                    .filter(|m| util::method_name(facts, m.id) == Some("$values"))
                    .map(|m| m.id),
            );
        }
        let mut field_reads: BTreeMap<FieldId, BTreeSet<util::Owner>> = BTreeMap::new();
        let mut values_calls: BTreeMap<MethodId, BTreeSet<util::Owner>> = BTreeMap::new();
        let complete = util::for_each_unit_expr(unit, &mut |_, owner, e| match &e.kind {
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            } if methods.contains(m) => {
                values_calls.entry(*m).or_default().insert(owner);
            }
            ExprKind::Field { field, .. } if fields.contains(field) => {
                field_reads.entry(*field).or_default().insert(owner);
            }
            _ => {}
        });
        Self {
            field_reads,
            values_calls,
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
    let enum_fields: Vec<FieldId> = c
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
    // The constants.
    let mut constants: Vec<Constant> = Vec::new();
    let mut shared: BTreeMap<LocalId, FieldId> = BTreeMap::new();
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
            if !util::effectively_final(&clinit.body, *local) {
                return Err("constant variable assigned twice");
            }
            shared.insert(*local, f);
            (f, v, 2)
        } else {
            break;
        };
        let k = constants.len();
        let (name, ordinal, args, body) = chain(unit, facts, w, c.ty, new)?;
        if util::field_name(facts, field) != Some(name.as_str()) {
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
    // `$VALUES = $values();` or `$VALUES = new E[]{..};`
    let s = stmts.get(i).ok_or("no $VALUES store")?;
    let (t, v) = walk::as_assignment(s).ok_or("no $VALUES store")?;
    let Some((None, values_field)) = walk::as_field(t) else {
        return Err("no $VALUES store");
    };
    let vf = c.field(values_field).ok_or("$VALUES not in the class")?;
    if !vf.access.is_static()
        || !vf.access.is_synthetic()
        || util::field_name(facts, values_field) != Some("$VALUES")
    {
        return Err("no $VALUES store");
    }
    let mut support = Vec::new();
    let order: Vec<FieldId> = constants.iter().map(|k| k.field).collect();
    let array = match &v.kind {
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.is_empty() => {
            let (_, vm) = w
                .method(*m)
                .and_then(|pos| util::method_at(unit, pos).map(|x| (pos, x)))
                .ok_or("$values() not in the unit")?;
            if util::method_name(facts, *m) != Some("$values")
                || !vm.access.is_static()
                || !vm.access.is_synthetic()
                || util::method_class(facts, *m) != Some(c.ty)
            {
                return Err("$VALUES from another method");
            }
            support.push(*m);
            match vm.body.stmts.as_slice() {
                [Stmt::Return(Some(e))] => e.clone(),
                _ => return Err("$values() body"),
            }
        }
        _ => v.clone(),
    };
    if !is_constant_array(&array, &order) {
        return Err("$VALUES is not the constants in order");
    }
    i += 1;
    // values() and valueOf(String).
    let mut values_method = None;
    for m in c.methods() {
        match util::method_name(facts, m.id) {
            Some("values") if m.params.is_empty() && m.access.is_static() => {
                if !is_values_body(m, values_field) {
                    return Err("values() body");
                }
                support.push(m.id);
                values_method = Some(m.id);
            }
            Some("valueOf")
                if m.access.is_static()
                    && util::param_types(facts, m.id).len() == 1
                    && util::desc(
                        facts,
                        util::param_types(facts, m.id)
                            .first()
                            .copied()
                            .unwrap_or(c.ty),
                    ) == "Ljava/lang/String;" =>
            {
                if !is_value_of_body(m, c.ty, facts) {
                    return Err("valueOf() body");
                }
                support.push(m.id);
            }
            _ => {}
        }
    }
    // Every constructor: name and ordinal only passed on.
    for m in util::ctors(c) {
        if !util::has_code(m) {
            return Err("a constructor is not structured");
        }
        ctor_drop(m, facts).ok_or("a constructor uses the name or ordinal")?;
    }
    // $values() and $VALUES are read nowhere else but values() and <clinit>.
    let in_clinit = util::Owner::Method(clinit.id);
    let stray_call = support
        .first()
        .filter(|m| util::method_name(facts, **m) == Some("$values"))
        .and_then(|m| uses.values_calls.get(m))
        .is_some_and(|owners| owners.iter().any(|o| *o != in_clinit));
    let stray_read = uses.field_reads.get(&values_field).is_some_and(|owners| {
        owners
            .iter()
            .any(|o| *o != in_clinit && !matches!(o, util::Owner::Method(m) if support.contains(m)))
    });
    if !uses.complete || stray_call || stray_read {
        return Err("$VALUES read outside the enum's support");
    }
    if values_method.is_none() && has_other_values_reads(clinit, values_field, i) {
        return Err("$VALUES read without values()");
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
        values_method,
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

/// Whether `e` is `new E[]{F0, F1, ..}` with exactly the constants `order`, or an empty
/// array for an enum without constants.
fn is_constant_array(e: &Expr, order: &[FieldId]) -> bool {
    match &e.kind {
        ExprKind::NewArray {
            init: Some(items), ..
        } => {
            items.len() == order.len()
                && items
                    .iter()
                    .zip(order)
                    .all(|(x, f)| matches!(walk::as_field(x), Some((None, g)) if g == *f))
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
fn is_values_body(m: &MethodAst, values_field: FieldId) -> bool {
    let [Stmt::Return(Some(e))] = m.body.stmts.as_slice() else {
        return false;
    };
    let ExprKind::Call {
        recv: Some(r),
        args,
        ..
    } = &walk::strip_casts(e).kind
    else {
        return false;
    };
    args.is_empty() && matches!(walk::as_field(r), Some((None, f)) if f == values_field)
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

/// Whether `<clinit>` reads `$VALUES` after its first `skip` statements.
fn has_other_values_reads(clinit: &MethodAst, values_field: FieldId, skip: usize) -> bool {
    let rest: Vec<Stmt> = clinit.body.stmts.iter().skip(skip).cloned().collect();
    !util::surely_none(
        &rest,
        |e| matches!(walk::as_field(e), Some((None, f)) if f == values_field),
    )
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
        if let (Some(vf), Some(vm), Some(t)) = (p.values_field, p.values_method, ty) {
            walk::rewrite_exprs(&mut m.body.stmts, |e| {
                if !matches!(walk::as_field(e), Some((None, f)) if f == vf) {
                    return false;
                }
                let call = Expr::synth(
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(vm),
                        kind: InvokeKind::Static,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    JType::class(t).array_of(),
                );
                walk::replace_expr(e, call);
                true
            });
        }
        if m.body.stmts.is_empty() {
            m.hidden = Some(HiddenReason::new(HideKind::EnumSupport));
        }
    }
    // The constants.
    if let Some(c) = unit.classes.get_mut(p.class) {
        for k in &p.constants {
            c.enum_constants.push(JEnumConstant {
                field: k.field,
                args: k.args.clone(),
                body: k.body.map(|b| b.1),
                locals: Vec::new(),
                annotations: Vec::new(),
                comments: Vec::new(),
            });
        }
    }
}
