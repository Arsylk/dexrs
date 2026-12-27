//! Legalise's unreported-exception clause: a checked exception that printed code throws and
//! its method or lambda may not declare is rethrown through a generic helper the class
//! gains,
//!
//! ```text
//! static <X extends Throwable> RuntimeException dexrs$sneaky(Throwable t) throws X { throw (X) t; }
//! ```
//!
//! which throws the same exception object (its class kept) while javac infers `X` as
//! `RuntimeException` at the call (JLS §18.4), so nothing has to be declared. The body
//! becomes `try { body } catch (E1 | E2 e) { throw dexrs$sneaky(e); }` over the maximal
//! unreported classes: the exception leaves the code exactly as before. The helper is a
//! synthesised member (`dexrs_ast::SynthMethodAst`) whose name the alias table never
//! assigns; a class gets it once. A class that declares a method printed under that name
//! itself (dex-rs output compiled and decompiled again) is left alone: its methods keep
//! their tier drop.
//!
//! What code throws is what javac sees in the printed code ([`super::thrown`]), so that the
//! clause catches exactly the classes javac wants reported, and none it calls "never
//! thrown". What may be declared is
//!
//! - for a method its printed `throws` clause, which the plan keeps within what the methods
//!   it overrides declare;
//! - for a static initialiser nothing (JLS §11.2.3): its block is wrapped, `static { try {
//!   body } catch (E1 | E2 e) { throw dexrs$sneaky(e); } }`, after the field-initialisers
//!   pass has taken the stores it could (legalise runs after the fixpoint), which leaves in
//!   the block every store whose right-hand side calls a method declaring one of those
//!   exceptions;
//! - for a lambda the clause of its interface's method. An expression body becomes a block
//!   first. A method reference whose method declares more than that (`v7::e` for a
//!   `Supplier`) becomes the lambda making the call, `() -> v7.e()`. The reference `x::m`
//!   checks a variable `x` for null where it stands (JLS §15.13.3), which a lambda does not:
//!   it becomes one only when the statement before checks `x`, or when it is the first thing
//!   its statement evaluates, which then gets such a statement before it. A reference bound
//!   to any other expression but `this` stays, since a lambda would move its evaluation.
//!
//! Constructors override nothing and are left alone, as are initialisers outside lambdas.
//! A body this clause wrapped before is analysed again and its clause brought up to date.

use dexrs_ast::{
    CatchClause, Expr, ExprKind, JParam, JRefQualifier, JType, JTypeParam, JTypeVarOwner,
    LambdaBody, LambdaOrigin, LocalDecl, LocalId, MemberAst, MemberKey, MethodKind, Provenance,
    Stmt, SynthMethodAst, UnitAst,
};
use dexrs_ir::{Fuel, InvokeTarget, Op};
use dexrs_model::{AccessFlags, InvokeKind, MethodId, Prim, TypeId};

use super::thrown::{Parameters, Throws, declared_throws, function_of, parameters};
use crate::expr::cx::{Cx, Owner, rewrite_code, rewrite_inits};
use crate::facts::UnitFacts;
use crate::{class, walk};

/// The helper's name.
pub(crate) const SNEAKY: &str = "dexrs$sneaky";

/// The helper for class `class`, caused by member `cause`.
fn helper(
    throwable: TypeId,
    runtime: TypeId,
    cause: MemberKey,
    t_name: Option<dexrs_model::StringId>,
) -> SynthMethodAst {
    let throwable = JType::class(throwable);
    let x = JType::TypeVar {
        owner: JTypeVarOwner::Synth,
        index: 0,
        name: "X".into(),
    };
    let mut s = SynthMethodAst::new(
        SNEAKY.into(),
        cause,
        AccessFlags(AccessFlags::PRIVATE.0 | AccessFlags::STATIC.0),
        JType::class(runtime),
    );
    s.type_params.push(JTypeParam {
        name: "X".into(),
        bounds: vec![throwable.clone()],
    });
    s.throws.push(x.clone());
    let mut decl = LocalDecl::param(throwable.clone());
    if let Some(n) = t_name {
        decl = decl.named(n);
    }
    if let Some(t) = s.body.add_local(decl) {
        s.params.push(JParam {
            local: t,
            annotations: Vec::new(),
        });
        s.body.stmts.push(Stmt::Throw(Expr::synth(
            ExprKind::Cast {
                ty: x.clone(),
                e: Box::new(Expr::local(t, throwable)),
            },
            x,
        )));
    }
    s
}

/// The body and the clause of the wrapper this clause makes, when `stmts` is one.
fn wrapped(stmts: &mut [Stmt]) -> Option<(&mut Vec<Stmt>, &mut CatchClause)> {
    let [
        Stmt::Try {
            resources,
            body,
            catches,
            finally: None,
        },
    ] = stmts
    else {
        return None;
    };
    let [clause] = catches.as_mut_slice() else {
        return None;
    };
    let rethrows = matches!(clause.body.as_slice(),
        [Stmt::Throw(Expr { kind: ExprKind::SynthCall { name, .. }, .. })] if &**name == SNEAKY);
    (rethrows && resources.is_empty()).then_some((body, clause))
}

/// Wraps `stmts`, a whole method or lambda body that may declare `declared`, when it leaves
/// a checked exception unreported; returns whether it changed.
fn settle(
    cx: &mut Cx<'_>,
    stmts: &mut Vec<Stmt>,
    declared: &[JType],
    params: &Parameters,
    runtime: TypeId,
) -> bool {
    let classes = |types: Vec<TypeId>| types.into_iter().map(JType::class).collect::<Vec<_>>();
    if let Some((body, clause)) = wrapped(stmts) {
        let throws = Throws::new(cx, params);
        let Some(types) = throws.unreported(throws.list(body), declared) else {
            return false;
        };
        let types = classes(types);
        let changed = clause.types != types;
        clause.types = types;
        return changed;
    }
    let types = {
        let throws = Throws::new(cx, params);
        throws.unreported(throws.list(stmts), declared)
    };
    let Some(types) = types else {
        return false;
    };
    let throwable = JType::class(cx.program().throwable_type());
    let Some(e) = cx.add_local(LocalDecl::var(throwable.clone())) else {
        return false;
    };
    let call = Expr::synth(
        ExprKind::SynthCall {
            class: cx.class.ty,
            name: SNEAKY.into(),
            recv: None,
            type_args: Vec::new(),
            args: vec![Expr::local(e, throwable)],
        },
        JType::class(runtime),
    );
    let body = std::mem::take(stmts);
    stmts.push(Stmt::Try {
        resources: Vec::new(),
        body,
        catches: vec![CatchClause {
            types: classes(types),
            param: e,
            body: vec![Stmt::Throw(call)],
        }],
        finally: None,
    });
    true
}

/// Wraps the body of the method `cx` describes.
fn method(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>, params: &Parameters, runtime: TypeId) -> bool {
    let Some(m) = cx.method() else {
        return false;
    };
    match m.kind {
        MethodKind::Instance | MethodKind::Static => settle(cx, stmts, &m.throws, params, runtime),
        MethodKind::StaticInit => settle(cx, stmts, &[], params, runtime),
        MethodKind::Constructor => false,
    }
}

/// Wraps the body of `e` when it is a lambda, or a method reference that must become one.
fn function(cx: &mut Cx<'_>, e: &mut Expr, params: &Parameters, runtime: TypeId) -> bool {
    if matches!(e.kind, ExprKind::MethodRef { .. }) {
        let Some(lambda) = reference(cx, e, params, false) else {
            return false;
        };
        *e = lambda;
    }
    let ty = e.ty.clone();
    let ExprKind::Lambda { body, .. } = &mut e.kind else {
        return false;
    };
    // Most lambdas throw nothing checked: the function type is looked up only when needed.
    let any = {
        let throws = Throws::new(cx, params);
        match &*body {
            LambdaBody::Expr(x) => !throws.expression(x).is_empty(),
            LambdaBody::Block(stmts) => !throws.list(stmts).is_empty(),
        }
    };
    if !any {
        return false;
    }
    let Some(f) = function_of(cx, &ty) else {
        return false;
    };
    match body {
        LambdaBody::Block(stmts) => settle(cx, stmts, &f.throws, params, runtime),
        LambdaBody::Expr(x) => {
            let left = {
                let throws = Throws::new(cx, params);
                throws.unreported(throws.expression(x), &f.throws)
            };
            if left.is_none() {
                return false;
            }
            let x = walk::take_expr(x);
            let mut stmts = vec![if f.void {
                Stmt::Expr(x)
            } else {
                Stmt::Return(Some(x))
            }];
            settle(cx, &mut stmts, &f.throws, params, runtime);
            *body = LambdaBody::Block(stmts);
            true
        }
    }
}

/// The lambda making the call method reference `e` makes, when its method declares a
/// checked exception the function type does not; one bound to a variable only when `checked`
/// says that it is known not to be null there.
fn reference(cx: &mut Cx<'_>, e: &Expr, params: &Parameters, checked: bool) -> Option<Expr> {
    let ExprKind::MethodRef {
        qualifier,
        method: Some(m),
        type_args,
    } = &e.kind
    else {
        return None;
    };
    let m = *m;
    let (owner, access) = {
        let program = cx.program();
        let (t, d) = [InvokeKind::Virtual, InvokeKind::Static, InvokeKind::Direct]
            .into_iter()
            .find_map(|k| program.resolve_method_decl(m, k))?;
        (program.class_decl(t)?, d.access)
    };
    let kind = if access.is_static() {
        InvokeKind::Static
    } else if access.is_constructor() || access.is_private() {
        InvokeKind::Direct
    } else if owner.access.is_interface() {
        InvokeKind::Interface
    } else {
        InvokeKind::Virtual
    };
    let declared = declared_throws(cx, m, kind);
    if declared.is_empty() {
        return None;
    }
    let f = function_of(cx, &e.ty)?;
    {
        let throws = Throws::new(cx, params);
        throws.unreported(throws.clause(&declared), &f.throws)?;
    }
    let jtype = |t: TypeId| {
        dexrs_types::Type::of_descriptor(cx.symbols(), t)
            .and_then(|x| crate::type_to_jtype(&x, cx.facts.sigs))
    };
    let mut types: Vec<JType> = class::util::param_types(cx.facts, m)
        .iter()
        .map(|&t| jtype(t))
        .collect::<Option<_>>()?;
    let ret = class::util::return_type(cx.facts, m)?;
    let ret = if cx.symbols().prim(ret) == Some(Prim::Void) {
        JType::VOID
    } else {
        jtype(ret)?
    };
    // The receiver: `this`, or the first parameter for an instance method of a class.
    let (bound, unbound) = match qualifier {
        JRefQualifier::Expr(q)
            if matches!(q.kind, ExprKind::This | ExprKind::OuterThis(_))
                || (checked && walk::as_local(q).is_some()) =>
        {
            (Some(q.clone()), false)
        }
        JRefQualifier::Type(_) if kind == InvokeKind::Static || access.is_constructor() => {
            (None, false)
        }
        JRefQualifier::Type(t) => {
            types.insert(0, t.clone());
            (None, true)
        }
        _ => return None,
    };
    if types.len() != f.primitive.len() {
        return None;
    }
    // A generic interface passes a box where the method takes a primitive: the lambda's
    // parameter is the box, which the call unboxes as the reference does.
    for (t, primitive) in types.iter_mut().zip(&f.primitive) {
        if let (JType::Prim(p), false) = (&*t, primitive) {
            *t = JType::class(cx.box_of(*p)?);
        }
    }
    let origin = origin(cx, e.prov, m);
    let mut inputs = Vec::with_capacity(types.len());
    let mut args = Vec::with_capacity(types.len());
    for t in types {
        let id = cx.add_local(LocalDecl::var(t.clone()))?;
        inputs.push(id);
        args.push(Expr::local(id, t));
    }
    let recv = if unbound {
        Some(Box::new(args.remove(0)))
    } else {
        bound
    };
    let call = match qualifier {
        JRefQualifier::Type(t) if access.is_constructor() => Expr::synth(
            ExprKind::New {
                outer: None,
                ty: t.clone(),
                ctor: Some(m),
                args,
                body: None,
            },
            t.clone(),
        ),
        _ => Expr::synth(
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(m),
                kind,
                type_args: type_args.clone(),
                args,
            },
            ret,
        ),
    };
    Some(Expr::new(
        ExprKind::Lambda {
            params: inputs,
            typed_params: false,
            body: LambdaBody::Expr(Box::new(call)),
            origin,
        },
        e.ty.clone(),
        e.prov,
    ))
}

/// Turns the references bound to a variable in the statements of `list` that need it into
/// lambdas ([`reference`]), keeping the null check each makes.
fn bound_references(cx: &mut Cx<'_>, list: &mut Vec<Stmt>, params: &Parameters) -> bool {
    let mut changed = false;
    let mut i = 0;
    while i < list.len() {
        let before = i
            .checked_sub(1)
            .and_then(|p| list.get(p))
            .and_then(|s| class::null_check_of(s, cx.facts));
        let Some(s) = list.get_mut(i) else {
            break;
        };
        let mut bound: Vec<LocalId> = Vec::new();
        s.for_each_expr(|e| {
            walk::for_each_expr_in(e, &mut |x| bound.extend(bound_to(x)));
        });
        bound.retain(|&x| before == Some(x) || class::starts_with_ref(s, x));
        let mut check = None;
        for x in bound {
            let check_of_x = if before == Some(x) {
                None
            } else {
                let Some(c) = null_check(cx, x) else {
                    continue;
                };
                Some(c)
            };
            let mut hit = false;
            walk::stmt_parts_mut(s, &mut |p| {
                if let walk::PartMut::Expr(e) = p {
                    hit |= walk::rewrite_expr_tree(e, |e| {
                        if bound_to(e) != Some(x) {
                            return false;
                        }
                        let Some(lambda) = reference(cx, e, params, true) else {
                            return false;
                        };
                        *e = lambda;
                        true
                    })
                    .changed;
                }
            });
            changed |= hit;
            if hit && check_of_x.is_some() {
                check = check_of_x;
            }
        }
        if let Some(c) = check {
            list.insert(i, c);
            i += 1;
        }
        i += 1;
    }
    changed
}

/// The variable method reference `e` is bound to.
fn bound_to(e: &Expr) -> Option<LocalId> {
    match &e.kind {
        ExprKind::MethodRef {
            qualifier: JRefQualifier::Expr(q),
            ..
        } => walk::as_local(q),
        _ => None,
    }
}

/// `x.getClass();`, the null check javac writes for `x::m`.
fn null_check(cx: &Cx<'_>, x: LocalId) -> Option<Stmt> {
    let symbols = cx.symbols();
    let get = symbols.lookup_method_desc("Ljava/lang/Object;->getClass()Ljava/lang/Class;")?;
    let ty = cx.local_type(x)?.clone();
    Some(Stmt::Expr(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::local(x, ty))),
            target: InvokeTarget::Method(get),
            kind: InvokeKind::Virtual,
            type_args: Vec::new(),
            args: Vec::new(),
        },
        JType::class(symbols.lookup_type("Ljava/lang/Class;")?),
    )))
}

/// The fold record of the lambda that takes the place of the method reference to `m`
/// folded at `prov` (`docs/KOTLIN.md` §8, read by the verifier): the call site or the d8
/// lambda class of the instruction there, else the method.
fn origin(cx: &Cx<'_>, prov: Option<Provenance>, m: MethodId) -> LambdaOrigin {
    let site = prov.and_then(|p| {
        let ir = cx.facts.ir(p.method)?;
        ir.insts
            .iter()
            .filter(|i| i.at == p.at)
            .find_map(|i| match i.op {
                Op::Invoke {
                    target: InvokeTarget::CallSite(site),
                    ..
                } => Some(LambdaOrigin::InvokeCustom(site)),
                Op::Invoke {
                    target: InvokeTarget::Method(c),
                    kind: InvokeKind::Direct,
                    ..
                } => d8_class(cx, cx.symbols().get_method(c)?.class),
                Op::NewInstance { ty, .. } => d8_class(cx, ty),
                _ => None,
            })
    });
    site.unwrap_or(LambdaOrigin::Impl(m))
}

/// The record of lambda class `ty`, when it is a class of the unit a pass hid.
fn d8_class(cx: &Cx<'_>, ty: TypeId) -> Option<LambdaOrigin> {
    let class = cx.unit.classes.iter().find(|c| c.ty == ty)?;
    class.hidden.is_some().then_some(LambdaOrigin::D8Class {
        class: class.id,
        forwarder: None,
    })
}

/// Whether class `c` may take the helper: it declares no method printed under its name.
fn takes_helper(cx: &Cx<'_>) -> bool {
    !class::util::declares_method_named(cx.facts, cx.class, SNEAKY)
}

/// Runs the clause over every body and initialiser of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(runtime) = facts.plan.known().runtime_exception else {
        return false;
    };
    let mut causes: Vec<(TypeId, MemberKey)> = Vec::new();
    let bodies = rewrite_code(
        unit,
        facts,
        fuel,
        |_| true,
        super::rewrites_synth,
        |cx, stmts| {
            if !takes_helper(cx) {
                return false;
            }
            let params = parameters(stmts);
            let mut changed = false;
            if walk::any_expr(stmts, |e| bound_to(e).is_some()) {
                changed |=
                    walk::rewrite_stmt_lists(stmts, |list| bound_references(cx, list, &params))
                        .changed;
            }
            changed |= walk::rewrite_exprs(stmts, |e| function(cx, e, &params, runtime)).changed;
            changed |= method(cx, stmts, &params, runtime);
            if changed {
                let cause = match cx.owner {
                    Owner::Method(m) => MemberKey::Method(m.id),
                    Owner::Synth(s) => s.cause,
                    Owner::Field(_) | Owner::EnumConstant => return changed,
                };
                causes.push((cx.class.ty, cause));
            }
            changed
        },
    );
    let inits = rewrite_inits(unit, facts, fuel, |cx, e, _| {
        if !takes_helper(cx) {
            return false;
        }
        let params = Parameters::default();
        let changed = walk::rewrite_expr_tree(e, |x| function(cx, x, &params, runtime)).changed;
        if changed {
            let cause = match cx.owner {
                Owner::Field(f) => MemberKey::Field(f.id),
                _ => MemberKey::Class(cx.class.id),
            };
            causes.push((cx.class.ty, cause));
        }
        changed
    });
    let throwable = facts.program.throwable_type();
    let t_name = facts.symbols().lookup_string("t");
    for (class, cause) in causes {
        let Some(c) = unit.classes.iter_mut().find(|c| c.ty == class) else {
            continue;
        };
        if c.synth_method(SNEAKY).is_none() {
            c.members
                .push(MemberAst::Synth(helper(throwable, runtime, cause, t_name)));
        }
    }
    bodies | inits
}
