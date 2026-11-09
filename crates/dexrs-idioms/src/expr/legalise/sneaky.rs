//! Legalise's undeclarable-exception clause: a checked exception an override may not
//! declare ([`MethodThrows::undeclarable`](crate::MethodThrows::undeclarable)) is rethrown
//! through a generic helper the class gains,
//!
//! ```text
//! static <X extends Throwable> RuntimeException dexrs$sneaky(Throwable t) throws X { throw (X) t; }
//! ```
//!
//! which throws the same exception object (its class kept) while javac infers `X` as
//! `RuntimeException` at the call (JLS §18.4), so nothing has to be declared. The method's
//! body becomes `try { body } catch (E1 | E2 e) { throw dexrs$sneaky(e); }` over the
//! maximal undeclarable types: the exception leaves the method exactly as before. The
//! helper is a synthesised member (`dexrs_ast::SynthMethodAst`) whose name the alias table
//! never assigns; a class gets it once. A class that declares a method printed under that
//! name itself (dex-rs output compiled and decompiled again) is left alone: its methods keep
//! their tier drop. A static initialiser may declare nothing, so the
//! plan makes everything it raises undeclarable: its block is wrapped the same way, `static
//! { try { body } catch (E1 | E2 e) { throw dexrs$sneaky(e); } }`, after the
//! field-initialisers pass has taken the stores it could (legalise runs after the
//! fixpoint), which leaves in the block every store whose right-hand side calls a method
//! declaring one of those exceptions. Constructors override nothing and are left alone.

use dexrs_ast::{
    CatchClause, Expr, ExprKind, JParam, JType, JTypeParam, JTypeVarOwner, LocalDecl, MemberAst,
    MemberKey, MethodKind, Stmt, SynthMethodAst, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, MethodId, Subtype, TypeId};

use crate::expr::cx::{Cx, rewrite_methods};
use crate::facts::UnitFacts;

/// The helper's name.
pub(crate) const SNEAKY: &str = "dexrs$sneaky";

/// The helper for class `class`, caused by method `cause`.
fn helper(
    throwable: TypeId,
    runtime: TypeId,
    cause: MethodId,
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
        MemberKey::Method(cause),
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

/// Whether `stmts` already is the wrapper this clause makes.
fn wrapped(stmts: &[Stmt]) -> bool {
    matches!(stmts, [Stmt::Try { catches, .. }]
        if catches.iter().any(|c| matches!(c.body.as_slice(),
            [Stmt::Throw(Expr { kind: ExprKind::SynthCall { name, .. }, .. })] if &**name == SNEAKY)))
}

/// The maximal elements of `types` under subtyping.
fn maximal(cx: &Cx<'_>, types: &[TypeId]) -> Vec<TypeId> {
    let mut out: Vec<TypeId> = Vec::new();
    for t in types {
        let jt = JType::class(*t);
        let dominated = types
            .iter()
            .any(|o| o != t && cx.subtype(&jt, &JType::class(*o)) == Subtype::Yes);
        if !dominated && !out.contains(t) {
            out.push(*t);
        }
    }
    out
}

/// Wraps the body of the method `cx` describes; returns whether it did.
fn wrap(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>, runtime: TypeId) -> bool {
    let Some(m) = cx.method() else {
        return false;
    };
    if !matches!(
        m.kind,
        MethodKind::Instance | MethodKind::Static | MethodKind::StaticInit
    ) || wrapped(stmts)
        || crate::class::util::declares_method_named(cx.facts, cx.class, SNEAKY)
    {
        return false;
    }
    let Some(t) = cx.facts.plan.throws(m.id) else {
        return false;
    };
    if t.undeclarable.is_empty() {
        return false;
    }
    let types = maximal(cx, &t.undeclarable);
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
            types: types.into_iter().map(JType::class).collect(),
            param: e,
            body: vec![Stmt::Throw(call)],
        }],
        finally: None,
    });
    true
}

/// Runs the clause over every method of `unit` with undeclarable exceptions.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(runtime) = facts.plan.known().runtime_exception else {
        return false;
    };
    let mut causes: Vec<(TypeId, MethodId)> = Vec::new();
    let changed = rewrite_methods(
        unit,
        facts,
        fuel,
        |m| {
            facts
                .plan
                .throws(m.id)
                .is_some_and(|t| !t.undeclarable.is_empty())
        },
        |cx, stmts| {
            let done = wrap(cx, stmts, runtime);
            if let (true, Some(m)) = (done, cx.method()) {
                causes.push((cx.class.ty, m.id));
            }
            done
        },
    );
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
    changed
}
