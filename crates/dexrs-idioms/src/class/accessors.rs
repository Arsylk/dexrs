//! Accessors (`docs/DECOMPILE.md` §8): a static synthetic method whose body is one field
//! read, one field write, or one call and return (`-$$Nest$[s]f{get,put}…`,
//! `-$$Nest$[s]m…`, `$r8$lambda$…` forwarders; javac 8 and Kotlin `access$NNN`) is folded
//! into its callers, and hidden once no printed body calls it.
//!
//! A call is rewritten only when the caller and the member the accessor reaches print in
//! the same unit (Java lets every class of a top-level class reach the private members of
//! the others). The accessor's expression replaces the call with each parameter replaced by
//! the matching argument; that keeps the evaluation order only when the parameters occur
//! at most once each and in their order, and an argument whose parameter does not occur at
//! all is dropped only when it is pure. An `invoke-super` through the accessor's parameter
//! becomes `super.m(..)` in the accessor's own class and `Outer.super.m(..)` where the
//! argument is `Outer.this`; anywhere else the call is left alone.
//!
//! **Cleaned accessors.** An IR stage (`docs/DEOBF.md` §6.2, §7.1) may fold the value an
//! accessor forwards and remove its call, or keep the call for its effect before the folded
//! value: `return true;`, `{}`, `h.m(x); return false;`. Such a body of a static synthetic
//! method the stage cleaned (at most one call statement, then nothing, `return;` or a
//! return of a value that reads no variable) is an accessor whose calls cannot be folded
//! (its value no longer says what it forwarded), hidden on the same conditions once no
//! printed body calls it: the stage folded those calls too, removing them or keeping them
//! for their effect. A method a method handle names is none (printed code does not count a
//! call site's handle, and the lambdas pass, which runs later, inlines javac's `lambda$…`
//! implementation of an `invoke-custom` site, cleaned or not). Without a stage nothing is
//! cleaned and nothing changes.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{Expr, ExprKind, HiddenReason, HideKind, LocalId, MemberKey, Stmt, UnitAst};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{MethodId, TypeId};

use super::util::{self, Owner};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::{hide, walk};

/// The accessors pass.
pub(crate) struct Accessors;

/// The registered value.
pub(crate) static ACCESSORS: Accessors = Accessors;

/// What an accessor does, with its parameters still in place.
#[derive(Clone, Debug)]
struct Accessor {
    /// The class that declares it.
    class: TypeId,
    /// Its parameters, in order.
    params: Vec<LocalId>,
    /// The expression its body evaluates (the returned value, or the statement expression).
    expr: Expr,
    /// The parameters in the order the expression reads them (each at most once).
    order: Vec<LocalId>,
}

impl ClassPass for Accessors {
    const NAME: &'static str = "accessors";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let (accessors, cleaned) = find(unit, facts, log);
        if accessors.is_empty() && cleaned.is_empty() {
            return false;
        }
        if fuel
            .consume(u64::try_from(accessors.len() + cleaned.len()).unwrap_or(u64::MAX))
            .is_err()
        {
            return false;
        }
        let mut fired: Vec<(Owner, MethodId)> = Vec::new();
        let mut refused: Vec<(Owner, MethodId, &'static str)> = Vec::new();
        // Fast read-only check before `util::guarded`: avoid cloning the whole `UnitAst` when
        // `accessors` is empty or no expression calls any accessor outside its own body.
        let has_call = if accessors.is_empty() {
            false
        } else {
            let mut hit = false;
            util::for_each_unit_expr(unit, &mut |_, owner, e| {
                if hit {
                    return;
                }
                if let ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(m),
                    kind: InvokeKind::Static,
                    ..
                } = &e.kind
                {
                    if accessors.contains_key(m) && owner != Owner::Method(*m) {
                        hit = true;
                    }
                }
            });
            hit
        };
        let guard = if has_call {
            util::guarded(unit, facts, fuel, |unit, exclude, _| {
                fired.clear();
                refused.clear();
                util::rewrite_unit_exprs(unit, &mut |class, owner, e| {
                    let ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(m),
                        kind: InvokeKind::Static,
                        args,
                        ..
                    } = &e.kind
                    else {
                        return false;
                    };
                    let Some(acc) = accessors.get(m) else {
                        return false;
                    };
                    if owner == Owner::Method(*m) || exclude.contains(&owner.key()) {
                        return false;
                    }
                    match inline(facts.plan.known(), acc, args, class) {
                        Ok(new) => {
                            let id = *m;
                            walk::replace_expr(e, new);
                            fired.push((owner, id));
                            true
                        }
                        Err(why) => {
                            refused.push((owner, *m, why));
                            false
                        }
                    }
                })
                .0
            })
        } else {
            let _ = fuel.consume(util::unit_size(unit));
            util::Guarded::default()
        };
        // A run the guard undid folded nothing.
        if guard.gave_up {
            fired.clear();
            refused.clear();
        }
        let mut changed = guard.changed;
        for k in &guard.left {
            log.skipped(Self::NAME, *k, "folded code fails the type check");
        }
        for (owner, _) in &fired {
            let subject = owner.key();
            log.fired(Self::NAME, subject, "accessor call folded");
        }
        for (_, m, why) in &refused {
            log.skipped(Self::NAME, MemberKey::Method(*m), why);
        }
        // Hide the accessors nothing printed calls any more. One collection serves them
        // all: an accessor only another accessor calls stays printed until the next round.
        let refs = crate::printed_refs(unit, facts.symbols());
        if refs.truncated {
            return changed;
        }
        for m in accessors.keys().chain(&cleaned) {
            let key = MemberKey::Method(*m);
            if hide::hidden_reason(unit, key).is_some() {
                continue;
            }
            if refs.methods.contains(m) {
                log.skipped(Self::NAME, key, "still called by printed code");
                continue;
            }
            if !facts.all_refs_in_unit(RefKey::Method(*m)) {
                log.skipped(Self::NAME, key, "called from another unit");
                continue;
            }
            if hide::hide(unit, key, HiddenReason::new(HideKind::Accessor)) {
                changed = true;
                log.fired(Self::NAME, key, "accessor hidden");
            }
        }
        changed
    }
}

/// The accessors of `unit`: static synthetic methods at tier 1 or 2 whose body is one
/// field access or call, reaching a member that prints in this unit; and the cleaned
/// accessors (the module's **Cleaned accessors**), which are only hidden.
fn find(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    log: &mut Log,
) -> (BTreeMap<MethodId, Accessor>, BTreeSet<MethodId>) {
    let mut out = BTreeMap::new();
    let mut cleaned = BTreeSet::new();
    for c in &unit.classes {
        for m in c.methods() {
            if !m.access.is_static()
                || !m.access.is_synthetic()
                || m.kind != dexrs_ast::MethodKind::Static
                || !util::has_code(m)
                || m.hidden.is_some()
            {
                continue;
            }
            match accessor_of(c.ty, m, facts) {
                Ok(a) => {
                    out.insert(m.id, a);
                }
                Err(_) if is_cleaned_accessor(m, facts) => {
                    cleaned.insert(m.id);
                }
                Err(why) => log.skipped(Accessors::NAME, MemberKey::Method(m.id), why),
            }
        }
    }
    (out, cleaned)
}

/// Whether `m`, a static synthetic method, is an accessor an IR stage cleaned: the stage
/// cleaned it, no method handle names it (a call site's implementation method, which no
/// printed code counts as called), and its body is at most one call statement (a forwarded
/// call kept for its effect) followed by nothing, `return;`, or the return of a value that
/// reads no variable and holds no lambda or raw node (the folded value).
fn is_cleaned_accessor(m: &dexrs_ast::MethodAst, facts: &UnitFacts<'_>) -> bool {
    if !facts.plan.stage().is_some_and(|s| s.cleaned(m.id))
        || !facts.program.handle_refs_to_method(m.id).is_empty()
    {
        return false;
    }
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let (effects, value) = match stmts.as_slice() {
        [rest @ .., Stmt::Return(v)] => (rest, v.as_ref()),
        all => (all, None),
    };
    let call = |e: &Expr| matches!(walk::strip_casts(e).kind, ExprKind::Call { .. });
    let effects_ok = match effects {
        [] => true,
        [Stmt::Expr(e)] => call(e) && !holds_raw(e),
        _ => false,
    };
    effects_ok && value.is_none_or(reads_nothing)
}

/// Whether `e` holds a raw node.
fn holds_raw(e: &Expr) -> bool {
    let mut raw = false;
    let w = walk::for_each_expr_in(e, &mut |x| raw |= x.kind.raw_name().is_some());
    raw || w.truncated
}

/// Whether `e` reads no variable and holds no lambda or raw node: a literal, an array of
/// literals, a static field, and operations over those.
fn reads_nothing(e: &Expr) -> bool {
    let mut ok = true;
    let w = walk::for_each_expr_in(e, &mut |x| {
        ok &= !matches!(
            x.kind,
            ExprKind::Local(_)
                | ExprKind::This
                | ExprKind::OuterThis(_)
                | ExprKind::Lambda { .. }
                | ExprKind::Call { .. }
                | ExprKind::New { .. }
        ) && x.kind.raw_name().is_none();
    });
    ok && !w.truncated
}

/// The accessor `m` of class `class` is, or why it is none.
fn accessor_of(
    class: TypeId,
    m: &dexrs_ast::MethodAst,
    facts: &UnitFacts<'_>,
) -> Result<Accessor, &'static str> {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let ([Stmt::Return(Some(expr)) | Stmt::Expr(expr)] | [Stmt::Expr(expr), Stmt::Return(None)]) =
        stmts.as_slice()
    else {
        return Err("body is not one expression");
    };
    let inner = walk::strip_casts(expr);
    let member_class = match &inner.kind {
        ExprKind::Field { field, .. } => util::field_class(facts, *field),
        ExprKind::Assign {
            target, op: None, ..
        } => match &target.kind {
            ExprKind::Field { field, .. } => util::field_class(facts, *field),
            _ => return Err("assigns no field"),
        },
        ExprKind::Call {
            target: InvokeTarget::Method(t),
            kind,
            ..
        } if *kind != InvokeKind::Custom => {
            if *kind == InvokeKind::Super {
                Some(class)
            } else {
                util::method_class(facts, *t)
            }
        }
        ExprKind::New {
            ctor: Some(t),
            body: None,
            outer: None,
            ..
        } => util::method_class(facts, *t),
        _ => return Err("body is no field access or call"),
    };
    if !member_class.is_some_and(|t| facts.type_in_unit(t)) {
        return Err("reaches a member outside the unit");
    }
    let params = util::param_locals(m);
    // Parameters in evaluation order, each at most once, and nothing else local.
    let mut order = Vec::new();
    let mut other = false;
    let w = walk::for_each_expr_in(expr, &mut |e| {
        if let Some(l) = walk::as_local(e) {
            if params.contains(&l) {
                order.push(l);
            } else {
                other = true;
            }
        }
        if matches!(e.kind, ExprKind::Lambda { .. }) {
            other = true;
        }
    });
    if w.truncated || other {
        return Err("reads other locals");
    }
    let mut seen = Vec::new();
    for l in &order {
        if seen.contains(l) {
            return Err("reads a parameter twice");
        }
        seen.push(*l);
    }
    let positions: Vec<usize> = order
        .iter()
        .filter_map(|l| params.iter().position(|p| p == l))
        .collect();
    if !positions.is_sorted() {
        return Err("reads its parameters out of order");
    }
    // A raw node other than invoke-super through the first parameter is no accessor.
    let mut raw = false;
    walk::for_each_expr_in(expr, &mut |e| {
        if let Some(name) = e.kind.raw_name() {
            raw |= !(name == "invoke-super on another object" && super_through_param(e, &params));
        }
    });
    if raw {
        return Err("holds a raw node");
    }
    Ok(Accessor {
        class,
        params,
        expr: expr.clone(),
        order,
    })
}

/// Whether `e` is an `invoke-super` whose receiver is a parameter.
fn super_through_param(e: &Expr, params: &[LocalId]) -> bool {
    matches!(
        &e.kind,
        ExprKind::Call {
            kind: InvokeKind::Super,
            recv: Some(r),
            ..
        } if walk::as_local(r).is_some_and(|l| params.contains(&l))
    )
}

/// The accessor's expression with its parameters replaced by `args`, for a call in code of
/// class `caller`.
fn inline(
    known: &crate::plan::KnownTypes,
    acc: &Accessor,
    args: &[Expr],
    caller: TypeId,
) -> Result<Expr, &'static str> {
    if args.len() != acc.params.len() {
        return Err("argument count differs");
    }
    for (p, a) in acc.params.iter().zip(args) {
        if !acc.order.contains(p) && !util::is_pure_value(known, a) {
            return Err("drops an argument with effects");
        }
    }
    let subst: BTreeMap<LocalId, Expr> = acc
        .params
        .iter()
        .copied()
        .zip(args.iter().cloned())
        .collect();
    let mut e = acc.expr.clone();
    // An invoke-super through a parameter: `super` or `Outer.super`.
    let mut bad = false;
    walk::rewrite_expr_tree(&mut e, |x| {
        if let ExprKind::Call {
            kind: InvokeKind::Super,
            recv: Some(r),
            ..
        } = &mut x.kind
        {
            if let Some(l) = walk::as_local(r) {
                let new = match subst.get(&l).map(|a| &a.kind) {
                    Some(ExprKind::This) if caller == acc.class => ExprKind::Super,
                    Some(ExprKind::OuterThis(t)) if *t == acc.class => ExprKind::OuterSuper(*t),
                    _ => {
                        bad = true;
                        return false;
                    }
                };
                r.kind = new;
                return true;
            }
        }
        false
    });
    if bad {
        return Err("invoke-super has no Java form at the call");
    }
    if !util::subst_locals_expr(&mut e, &subst) {
        return Err("too deep");
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{JType, LocalDecl};

    fn acc(params: usize, expr: Expr, order: Vec<u32>) -> Accessor {
        Accessor {
            class: TypeId(1),
            params: (0..params)
                .map(|i| LocalId(u32::try_from(i).unwrap()))
                .collect(),
            expr,
            order: order.into_iter().map(LocalId).collect(),
        }
    }

    #[test]
    fn inlining_substitutes_arguments_and_refuses_dropped_effects() {
        let _ = LocalDecl::var(JType::INT);
        let a = acc(1, Expr::local(LocalId(0), JType::INT), vec![0]);
        let call = Expr::synth(ExprKind::This, JType::class(TypeId(1)));
        let known = crate::plan::KnownTypes::default();
        let e = inline(&known, &a, std::slice::from_ref(&call), TypeId(1)).unwrap();
        assert!(matches!(e.kind, ExprKind::This));
        // An unused parameter whose argument is a call is refused.
        let b = acc(1, Expr::lit(dexrs_ast::Literal::Int(1), JType::INT), vec![]);
        let effect = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(MethodId(9)),
                kind: InvokeKind::Static,
                type_args: vec![],
                args: vec![],
            },
            JType::INT,
        );
        assert!(inline(&known, &b, &[effect], TypeId(1)).is_err());
        assert!(
            inline(&known, &b, &[], TypeId(1)).is_err(),
            "argument count"
        );
    }
}
