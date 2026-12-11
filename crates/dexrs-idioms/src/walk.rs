//! Pattern matching over bodies: walking statements and expressions, finding them by shape,
//! rewriting them in place, and replacing an expression without losing its provenance.
//!
//! Every walk is bounded: it descends at most [`WALK_DEPTH`] levels of statements and
//! expressions together (twice what [`dexrs_ast::verify()`] accepts, so a verifiable body is
//! always walked completely) and reports in [`Walked::truncated`] when it stopped short. A
//! pass that needs to have seen everything (to prove that a local is used nowhere else, or
//! that nothing refers to a member) must treat a truncated walk as "unknown" and leave the
//! code alone.
//!
//! The walks reach the bodies of block lambdas, which share their method's local table, but
//! not the bodies of anonymous and local classes, which are other classes of the unit.

use dexrs_ast::{Body, Expr, ExprKind, JRefQualifier, LambdaBody, Literal, LocalId, Stmt};
use dexrs_ast::{ElvisDefault, KBlock, TemplatePart, WhenCond};
use dexrs_ast::{JType, JUnOp};
use dexrs_model::FieldId;

/// How deep the walks descend, statements and expressions counted together.
pub const WALK_DEPTH: usize = 2 * dexrs_ast::MAX_DEPTH;

/// What a walk saw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Walked {
    /// The statements and expressions visited.
    pub nodes: usize,
    /// Whether the walk stopped at [`WALK_DEPTH`] somewhere.
    pub truncated: bool,
}

/// A direct part of a statement or expression, read-only.
#[derive(Clone, Copy, Debug)]
pub enum Part<'a> {
    /// A sub-expression.
    Expr(&'a Expr),
    /// A nested statement list (a block, a loop body, a lambda's block body, ...).
    Stmts(&'a [Stmt]),
}

/// A direct part of a statement or expression, mutable.
#[derive(Debug)]
pub enum PartMut<'a> {
    /// A sub-expression.
    Expr(&'a mut Expr),
    /// A nested statement list.
    Stmts(&'a mut Vec<Stmt>),
    /// The single statement a label applies to.
    Stmt(&'a mut Stmt),
}

/// Calls `f` on the direct parts of `s` in source order: its expressions and its nested
/// statement lists (`for`: initialiser, condition, updates, body; `try`: resource
/// initialisers, body, each catch body, `finally`).
pub fn stmt_parts<'a>(s: &'a Stmt, f: &mut impl FnMut(Part<'a>)) {
    match s {
        Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Monitor { obj: e, .. } => f(Part::Expr(e)),
        Stmt::Assert { cond, message } => {
            f(Part::Expr(cond));
            if let Some(m) = message {
                f(Part::Expr(m));
            }
        }
        Stmt::Declare { init, .. } | Stmt::Return(init) => {
            if let Some(e) = init {
                f(Part::Expr(e));
            }
        }
        Stmt::If { cond, then, else_ } => {
            f(Part::Expr(cond));
            f(Part::Stmts(then));
            f(Part::Stmts(else_));
        }
        Stmt::While { cond, body, .. } => {
            f(Part::Expr(cond));
            f(Part::Stmts(body));
        }
        Stmt::DoWhile { body, cond, .. } => {
            f(Part::Stmts(body));
            f(Part::Expr(cond));
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            f(Part::Stmts(init));
            if let Some(c) = cond {
                f(Part::Expr(c));
            }
            for u in update {
                f(Part::Expr(u));
            }
            f(Part::Stmts(body));
        }
        Stmt::ForEach { iter, body, .. }
        | Stmt::ForIn {
            range: iter, body, ..
        } => {
            f(Part::Expr(iter));
            f(Part::Stmts(body));
        }
        Stmt::ComposeKey { keys, body } => {
            for k in keys {
                f(Part::Expr(k));
            }
            f(Part::Stmts(body));
        }
        Stmt::Switch { subject, cases } => {
            f(Part::Expr(subject));
            for c in cases {
                f(Part::Stmts(&c.body));
            }
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                if let Some(e) = &r.init {
                    f(Part::Expr(e));
                }
            }
            f(Part::Stmts(body));
            for c in catches {
                f(Part::Stmts(&c.body));
            }
            if let Some(fin) = finally {
                f(Part::Stmts(fin));
            }
        }
        Stmt::Synchronized { lock, body } => {
            f(Part::Expr(lock));
            f(Part::Stmts(body));
        }
        Stmt::CtorCall { outer, args, .. } => {
            if let Some(o) = outer {
                f(Part::Expr(o));
            }
            for a in args {
                f(Part::Expr(a));
            }
        }
        Stmt::Labeled { stmt, .. } => f(Part::Stmts(std::slice::from_ref(&**stmt))),
        Stmt::Nested(body) => f(Part::Stmts(body)),
        Stmt::LocalClass(_) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Comment(_) => {}
    }
}

/// [`stmt_parts`], mutably.
pub fn stmt_parts_mut(s: &mut Stmt, f: &mut impl FnMut(PartMut<'_>)) {
    match s {
        Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Monitor { obj: e, .. } => f(PartMut::Expr(e)),
        Stmt::Assert { cond, message } => {
            f(PartMut::Expr(cond));
            if let Some(m) = message {
                f(PartMut::Expr(m));
            }
        }
        Stmt::Declare { init, .. } | Stmt::Return(init) => {
            if let Some(e) = init {
                f(PartMut::Expr(e));
            }
        }
        Stmt::If { cond, then, else_ } => {
            f(PartMut::Expr(cond));
            f(PartMut::Stmts(then));
            f(PartMut::Stmts(else_));
        }
        Stmt::While { cond, body, .. } => {
            f(PartMut::Expr(cond));
            f(PartMut::Stmts(body));
        }
        Stmt::DoWhile { body, cond, .. } => {
            f(PartMut::Stmts(body));
            f(PartMut::Expr(cond));
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            f(PartMut::Stmts(init));
            if let Some(c) = cond {
                f(PartMut::Expr(c));
            }
            for u in update {
                f(PartMut::Expr(u));
            }
            f(PartMut::Stmts(body));
        }
        Stmt::ForEach { iter, body, .. }
        | Stmt::ForIn {
            range: iter, body, ..
        } => {
            f(PartMut::Expr(iter));
            f(PartMut::Stmts(body));
        }
        Stmt::ComposeKey { keys, body } => {
            for k in keys {
                f(PartMut::Expr(k));
            }
            f(PartMut::Stmts(body));
        }
        Stmt::Switch { subject, cases } => {
            f(PartMut::Expr(subject));
            for c in cases {
                f(PartMut::Stmts(&mut c.body));
            }
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                if let Some(e) = &mut r.init {
                    f(PartMut::Expr(e));
                }
            }
            f(PartMut::Stmts(body));
            for c in catches {
                f(PartMut::Stmts(&mut c.body));
            }
            if let Some(fin) = finally {
                f(PartMut::Stmts(fin));
            }
        }
        Stmt::Synchronized { lock, body } => {
            f(PartMut::Expr(lock));
            f(PartMut::Stmts(body));
        }
        Stmt::CtorCall { outer, args, .. } => {
            if let Some(o) = outer {
                f(PartMut::Expr(o));
            }
            for a in args {
                f(PartMut::Expr(a));
            }
        }
        Stmt::Labeled { stmt, .. } => f(PartMut::Stmt(stmt)),
        Stmt::Nested(body) => f(PartMut::Stmts(body)),
        Stmt::LocalClass(_) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Comment(_) => {}
    }
}

/// Calls `f` on the direct parts of `e` in evaluation order: its sub-expressions, and the
/// statements of a block lambda's body.
pub fn expr_parts<'a>(e: &'a Expr, f: &mut impl FnMut(Part<'a>)) {
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::OuterThis(_)
        | ExprKind::OuterSuper(_)
        | ExprKind::ClassLit(_)
        | ExprKind::ExternField { .. }
        | ExprKind::MethodHandleConst(_)
        | ExprKind::MethodTypeConst(_) => {}
        ExprKind::Field { obj, .. } => {
            if let Some(o) = obj {
                f(Part::Expr(o));
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            f(Part::Expr(arr));
            f(Part::Expr(idx));
        }
        ExprKind::ArrayLength(a) => f(Part::Expr(a)),
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                f(Part::Expr(r));
            }
            for a in args {
                f(Part::Expr(a));
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                f(Part::Expr(o));
            }
            for a in args {
                f(Part::Expr(a));
            }
        }
        ExprKind::NewArray { dims, init, .. } => {
            for d in dims {
                f(Part::Expr(d));
            }
            if let Some(items) = init {
                for x in items {
                    f(Part::Expr(x));
                }
            }
        }
        ExprKind::ArrayLit(items) | ExprKind::CallSite { args: items, .. } => {
            for x in items {
                f(Part::Expr(x));
            }
        }
        ExprKind::Unary { e: x, .. }
        | ExprKind::Cast { e: x, .. }
        | ExprKind::InstanceOf { e: x, .. } => f(Part::Expr(x)),
        ExprKind::Binary { l, r, .. } => {
            f(Part::Expr(l));
            f(Part::Expr(r));
        }
        ExprKind::Assign { target, value, .. } => {
            f(Part::Expr(target));
            f(Part::Expr(value));
        }
        ExprKind::Cond { c, t, e: x } => {
            f(Part::Expr(c));
            f(Part::Expr(t));
            f(Part::Expr(x));
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(b) => f(Part::Expr(b)),
            LambdaBody::Block(stmts) => f(Part::Stmts(stmts)),
        },
        ExprKind::MethodRef { qualifier, .. } => {
            if let JRefQualifier::Expr(q) = qualifier {
                f(Part::Expr(q));
            }
        }
        k => kotlin_parts(k, f),
    }
}

/// [`expr_parts`], mutably.
pub fn expr_parts_mut(e: &mut Expr, f: &mut impl FnMut(PartMut<'_>)) {
    match &mut e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::OuterThis(_)
        | ExprKind::OuterSuper(_)
        | ExprKind::ClassLit(_)
        | ExprKind::ExternField { .. }
        | ExprKind::MethodHandleConst(_)
        | ExprKind::MethodTypeConst(_) => {}
        ExprKind::Field { obj, .. } => {
            if let Some(o) = obj {
                f(PartMut::Expr(o));
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            f(PartMut::Expr(arr));
            f(PartMut::Expr(idx));
        }
        ExprKind::ArrayLength(a) => f(PartMut::Expr(a)),
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                f(PartMut::Expr(r));
            }
            for a in args {
                f(PartMut::Expr(a));
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                f(PartMut::Expr(o));
            }
            for a in args {
                f(PartMut::Expr(a));
            }
        }
        ExprKind::NewArray { dims, init, .. } => {
            for d in dims {
                f(PartMut::Expr(d));
            }
            if let Some(items) = init {
                for x in items {
                    f(PartMut::Expr(x));
                }
            }
        }
        ExprKind::ArrayLit(items) | ExprKind::CallSite { args: items, .. } => {
            for x in items {
                f(PartMut::Expr(x));
            }
        }
        ExprKind::Unary { e: x, .. }
        | ExprKind::Cast { e: x, .. }
        | ExprKind::InstanceOf { e: x, .. } => f(PartMut::Expr(x)),
        ExprKind::Binary { l, r, .. } => {
            f(PartMut::Expr(l));
            f(PartMut::Expr(r));
        }
        ExprKind::Assign { target, value, .. } => {
            f(PartMut::Expr(target));
            f(PartMut::Expr(value));
        }
        ExprKind::Cond { c, t, e: x } => {
            f(PartMut::Expr(c));
            f(PartMut::Expr(t));
            f(PartMut::Expr(x));
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(b) => f(PartMut::Expr(b)),
            LambdaBody::Block(stmts) => f(PartMut::Stmts(stmts)),
        },
        ExprKind::MethodRef { qualifier, .. } => {
            if let JRefQualifier::Expr(q) = qualifier {
                f(PartMut::Expr(q));
            }
        }
        k => kotlin_parts_mut(k, f),
    }
}

/// The parts of a Kotlin node (`docs/KOTLIN.md` §8) in evaluation order: a [`KBlock`]'s
/// statements, then its value; a `when`'s subject, then each arm's conditions and body,
/// then `else`; a `try` expression's body, catch clauses, then `finally`.
fn kotlin_parts<'a>(k: &'a ExprKind, f: &mut impl FnMut(Part<'a>)) {
    fn block<'a>(b: &'a KBlock, f: &mut dyn FnMut(Part<'a>)) {
        f(Part::Stmts(&b.stmts));
        if let Some(v) = &b.value {
            f(Part::Expr(v));
        }
    }
    match k {
        ExprKind::SafeCall { recv, call } => {
            f(Part::Expr(recv));
            f(Part::Expr(call));
        }
        ExprKind::Elvis { value, default } => {
            f(Part::Expr(value));
            match &**default {
                ElvisDefault::Expr(e) | ElvisDefault::Throw(e) | ElvisDefault::Return(Some(e)) => {
                    f(Part::Expr(e));
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::NotNull(e)
        | ExprKind::SafeCast { e, .. }
        | ExprKind::NotNullCast { e, .. }
        | ExprKind::LocalDelegate(e)
        | ExprKind::Spread(e)
        | ExprKind::ComposeConsume { local: e, .. } => f(Part::Expr(e)),
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(e) = p {
                    f(Part::Expr(e));
                }
            }
        }
        ExprKind::When(w) => {
            if let Some(sub) = &w.subject {
                f(Part::Expr(&sub.e));
            }
            for arm in &w.arms {
                for c in &arm.conds {
                    match c {
                        WhenCond::Value(e) | WhenCond::In { range: e, .. } => f(Part::Expr(e)),
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                block(&arm.body, f);
            }
            if let Some(e) = &w.else_ {
                block(e, f);
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            f(Part::Expr(cond));
            block(then, f);
            block(else_, f);
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            block(body, f);
            for c in catches {
                block(&c.body, f);
            }
            if let Some(fin) = finally {
                f(Part::Stmts(fin));
            }
        }
        ExprKind::Run(b) => block(b, f),
        ExprKind::Range { from, to, step, .. } => {
            f(Part::Expr(from));
            f(Part::Expr(to));
            if let Some(st) = step {
                f(Part::Expr(st));
            }
        }
        ExprKind::In { e, range, .. } => {
            f(Part::Expr(e));
            f(Part::Expr(range));
        }
        ExprKind::KCall(c) => {
            if let Some(r) = &c.recv {
                f(Part::Expr(r));
            }
            for a in &c.args {
                f(Part::Expr(&a.value));
            }
        }
        ExprKind::KLambda(l) => block(&l.body, f),
        ExprKind::CallableRef { recv, .. }
        | ExprKind::PropertyRead { recv, .. }
        | ExprKind::IsInitialized { recv, .. } => {
            if let Some(r) = recv {
                f(Part::Expr(r));
            }
        }
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                f(Part::Expr(k));
            }
            block(calc, f);
        }
        ExprKind::StructEq { l, r, .. } => {
            f(Part::Expr(l));
            f(Part::Expr(r));
        }
        ExprKind::KNew(n) => {
            if let Some(o) = &n.outer {
                f(Part::Expr(o));
            }
            for a in &n.args {
                f(Part::Expr(&a.value));
            }
        }
        _ => {}
    }
}

/// [`kotlin_parts`], mutably.
fn kotlin_parts_mut(k: &mut ExprKind, f: &mut impl FnMut(PartMut<'_>)) {
    fn block(b: &mut KBlock, f: &mut dyn FnMut(PartMut<'_>)) {
        f(PartMut::Stmts(&mut b.stmts));
        if let Some(v) = &mut b.value {
            f(PartMut::Expr(v));
        }
    }
    match k {
        ExprKind::SafeCall { recv, call } => {
            f(PartMut::Expr(recv));
            f(PartMut::Expr(call));
        }
        ExprKind::Elvis { value, default } => {
            f(PartMut::Expr(value));
            match &mut **default {
                ElvisDefault::Expr(e) | ElvisDefault::Throw(e) | ElvisDefault::Return(Some(e)) => {
                    f(PartMut::Expr(e));
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::NotNull(e)
        | ExprKind::SafeCast { e, .. }
        | ExprKind::NotNullCast { e, .. }
        | ExprKind::LocalDelegate(e)
        | ExprKind::Spread(e)
        | ExprKind::ComposeConsume { local: e, .. } => f(PartMut::Expr(e)),
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(e) = p {
                    f(PartMut::Expr(e));
                }
            }
        }
        ExprKind::When(w) => {
            if let Some(sub) = &mut w.subject {
                f(PartMut::Expr(&mut sub.e));
            }
            for arm in &mut w.arms {
                for c in &mut arm.conds {
                    match c {
                        WhenCond::Value(e) | WhenCond::In { range: e, .. } => f(PartMut::Expr(e)),
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                block(&mut arm.body, f);
            }
            if let Some(e) = &mut w.else_ {
                block(e, f);
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            f(PartMut::Expr(cond));
            block(then, f);
            block(else_, f);
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            block(body, f);
            for c in catches {
                block(&mut c.body, f);
            }
            if let Some(fin) = finally {
                f(PartMut::Stmts(fin));
            }
        }
        ExprKind::Run(b) => block(b, f),
        ExprKind::Range { from, to, step, .. } => {
            f(PartMut::Expr(from));
            f(PartMut::Expr(to));
            if let Some(st) = step {
                f(PartMut::Expr(st));
            }
        }
        ExprKind::In { e, range, .. } => {
            f(PartMut::Expr(e));
            f(PartMut::Expr(range));
        }
        ExprKind::KCall(c) => {
            if let Some(r) = &mut c.recv {
                f(PartMut::Expr(r));
            }
            for a in &mut c.args {
                f(PartMut::Expr(&mut a.value));
            }
        }
        ExprKind::KLambda(l) => block(&mut l.body, f),
        ExprKind::CallableRef { recv, .. }
        | ExprKind::PropertyRead { recv, .. }
        | ExprKind::IsInitialized { recv, .. } => {
            if let Some(r) = recv {
                f(PartMut::Expr(r));
            }
        }
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                f(PartMut::Expr(k));
            }
            block(calc, f);
        }
        ExprKind::StructEq { l, r, .. } => {
            f(PartMut::Expr(l));
            f(PartMut::Expr(r));
        }
        ExprKind::KNew(n) => {
            if let Some(o) = &mut n.outer {
                f(PartMut::Expr(o));
            }
            for a in &mut n.args {
                f(PartMut::Expr(&mut a.value));
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------
// Read-only walks

fn walk_stmts<'a, S, E>(stmts: &'a [Stmt], fs: &mut S, fe: &mut E, depth: usize, w: &mut Walked)
where
    S: FnMut(&'a Stmt),
    E: FnMut(&'a Expr),
{
    if depth > WALK_DEPTH {
        w.truncated = true;
        return;
    }
    for s in stmts {
        w.nodes = w.nodes.saturating_add(1);
        fs(s);
        stmt_parts(s, &mut |p| match p {
            Part::Stmts(list) => walk_stmts(list, fs, fe, depth + 1, w),
            Part::Expr(e) => walk_expr(e, fs, fe, depth + 1, w),
        });
    }
}

fn walk_expr<'a, S, E>(e: &'a Expr, fs: &mut S, fe: &mut E, depth: usize, w: &mut Walked)
where
    S: FnMut(&'a Stmt),
    E: FnMut(&'a Expr),
{
    if depth > WALK_DEPTH {
        w.truncated = true;
        return;
    }
    w.nodes = w.nodes.saturating_add(1);
    fe(e);
    expr_parts(e, &mut |p| match p {
        Part::Expr(x) => walk_expr(x, fs, fe, depth + 1, w),
        Part::Stmts(list) => walk_stmts(list, fs, fe, depth + 1, w),
    });
}

/// Calls `f` on every statement of `stmts`, pre-order, nested ones and those of block
/// lambdas included.
pub fn for_each_stmt<'a>(stmts: &'a [Stmt], f: &mut impl FnMut(&'a Stmt)) -> Walked {
    let mut w = Walked::default();
    walk_stmts(stmts, f, &mut |_| {}, 0, &mut w);
    w
}

/// Calls `f` on every expression of `stmts`, pre-order (a parent before its operands),
/// sub-expressions and the expressions of block lambdas included.
pub fn for_each_expr<'a>(stmts: &'a [Stmt], f: &mut impl FnMut(&'a Expr)) -> Walked {
    let mut w = Walked::default();
    walk_stmts(stmts, &mut |_| {}, f, 0, &mut w);
    w
}

/// Calls `f` on `e` and every expression inside it, pre-order, those of block lambdas
/// included.
pub fn for_each_expr_in<'a>(e: &'a Expr, f: &mut impl FnMut(&'a Expr)) -> Walked {
    let mut w = Walked::default();
    walk_expr(e, &mut |_| {}, f, 0, &mut w);
    w
}

/// Calls `on_stmt` and `on_expr` on `e` and every statement and expression inside it (those
/// of block lambdas included), in one pre-order walk.
pub fn for_each_node_in<'a>(
    e: &'a Expr,
    on_stmt: &mut impl FnMut(&'a Stmt),
    on_expr: &mut impl FnMut(&'a Expr),
) -> Walked {
    let mut w = Walked::default();
    walk_expr(e, on_stmt, on_expr, 0, &mut w);
    w
}

/// Calls `on_stmt` and `on_expr` on every statement and expression of `stmts`, in one
/// pre-order walk.
pub fn for_each_node<'a>(
    stmts: &'a [Stmt],
    on_stmt: &mut impl FnMut(&'a Stmt),
    on_expr: &mut impl FnMut(&'a Expr),
) -> Walked {
    let mut w = Walked::default();
    walk_stmts(stmts, on_stmt, on_expr, 0, &mut w);
    w
}

/// The statements of `stmts` (nested ones included) that `pred` accepts, pre-order.
pub fn find_stmts(stmts: &[Stmt], mut pred: impl FnMut(&Stmt) -> bool) -> Found<&Stmt> {
    let mut items = Vec::new();
    let walked = for_each_stmt(stmts, &mut |s| {
        if pred(s) {
            items.push(s);
        }
    });
    Found { items, walked }
}

/// The expressions of `stmts` (sub-expressions included) that `pred` accepts, pre-order.
pub fn find_exprs(stmts: &[Stmt], mut pred: impl FnMut(&Expr) -> bool) -> Found<&Expr> {
    let mut items = Vec::new();
    let walked = for_each_expr(stmts, &mut |e| {
        if pred(e) {
            items.push(e);
        }
    });
    Found { items, walked }
}

/// What a search found, and whether it saw everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found<T> {
    /// The matches, in walk order.
    pub items: Vec<T>,
    /// What the walk saw.
    pub walked: Walked,
}

impl<T> Found<T> {
    /// Whether the walk saw everything and found nothing.
    #[must_use]
    pub fn surely_none(&self) -> bool {
        self.items.is_empty() && !self.walked.truncated
    }
}

fn any_stmt_list(
    stmts: &[Stmt],
    pred: &mut impl FnMut(&Stmt) -> bool,
    depth: usize,
    on_truncated: bool,
) -> bool {
    if depth > WALK_DEPTH {
        return on_truncated;
    }
    for s in stmts {
        if pred(s) {
            return true;
        }
        let mut hit = false;
        stmt_parts(s, &mut |p| {
            if !hit {
                hit = match p {
                    Part::Stmts(list) => any_stmt_list(list, pred, depth + 1, on_truncated),
                    Part::Expr(e) => any_stmt_in_expr(e, pred, depth + 1, on_truncated),
                };
            }
        });
        if hit {
            return true;
        }
    }
    false
}

fn any_stmt_in_expr(
    e: &Expr,
    pred: &mut impl FnMut(&Stmt) -> bool,
    depth: usize,
    on_truncated: bool,
) -> bool {
    if depth > WALK_DEPTH {
        return on_truncated;
    }
    let mut hit = false;
    expr_parts(e, &mut |p| {
        if !hit {
            hit = match p {
                Part::Expr(x) => any_stmt_in_expr(x, pred, depth + 1, on_truncated),
                Part::Stmts(list) => any_stmt_list(list, pred, depth + 1, on_truncated),
            };
        }
    });
    hit
}

fn any_expr_stmts(
    stmts: &[Stmt],
    pred: &mut impl FnMut(&Expr) -> bool,
    depth: usize,
    on_truncated: bool,
) -> bool {
    if depth > WALK_DEPTH {
        return on_truncated;
    }
    for s in stmts {
        let mut hit = false;
        stmt_parts(s, &mut |p| {
            if !hit {
                hit = match p {
                    Part::Stmts(list) => any_expr_stmts(list, pred, depth + 1, on_truncated),
                    Part::Expr(e) => any_expr_in(e, pred, depth + 1, on_truncated),
                };
            }
        });
        if hit {
            return true;
        }
    }
    false
}

fn any_expr_in(
    e: &Expr,
    pred: &mut impl FnMut(&Expr) -> bool,
    depth: usize,
    on_truncated: bool,
) -> bool {
    if depth > WALK_DEPTH {
        return on_truncated;
    }
    if pred(e) {
        return true;
    }
    let mut hit = false;
    expr_parts(e, &mut |p| {
        if !hit {
            hit = match p {
                Part::Expr(x) => any_expr_in(x, pred, depth + 1, on_truncated),
                Part::Stmts(list) => any_expr_stmts(list, pred, depth + 1, on_truncated),
            };
        }
    });
    hit
}

/// Whether some expression of `stmts` satisfies `pred`; short-circuits on the first match,
/// and a truncated walk answers `true` (it might have).
pub fn any_expr(stmts: &[Stmt], mut pred: impl FnMut(&Expr) -> bool) -> bool {
    any_expr_stmts(stmts, &mut pred, 0, true)
}

/// Whether some statement of `stmts` (nested ones and those of block lambdas included)
/// satisfies `pred`; short-circuits on the first match, and a truncated walk answers `true`
/// (it might have).
pub fn any_stmt(stmts: &[Stmt], mut pred: impl FnMut(&Stmt) -> bool) -> bool {
    any_stmt_list(stmts, &mut pred, 0, true)
}

/// Like [`any_expr`], but returns `false` on truncation (matching
/// `!find_exprs(stmts, pred).items.is_empty()` without allocating).
pub(crate) fn has_expr(stmts: &[Stmt], mut pred: impl FnMut(&Expr) -> bool) -> bool {
    any_expr_stmts(stmts, &mut pred, 0, false)
}

/// Like [`any_stmt`], but returns `false` on truncation (matching
/// `!find_stmts(stmts, pred).items.is_empty()` without allocating).
pub(crate) fn has_stmt(stmts: &[Stmt], mut pred: impl FnMut(&Stmt) -> bool) -> bool {
    any_stmt_list(stmts, &mut pred, 0, false)
}

/// The number of statements and expressions in `stmts`, as far as the walk reaches.
#[must_use]
pub fn node_count(stmts: &[Stmt]) -> usize {
    for_each_node(stmts, &mut |_| {}, &mut |_| {}).nodes
}

fn count_and_nesting_stmts(stmts: &[Stmt], depth: usize, nodes: &mut usize, max_level: &mut usize) {
    if depth > WALK_DEPTH {
        return;
    }
    let level = depth + 1;
    for s in stmts {
        *nodes = nodes.saturating_add(1);
        if level > *max_level {
            *max_level = level;
        }
        stmt_parts(s, &mut |p| match p {
            Part::Stmts(list) => count_and_nesting_stmts(list, depth + 1, nodes, max_level),
            Part::Expr(e) => count_and_nesting_expr(e, depth + 1, nodes, max_level),
        });
    }
}

fn count_and_nesting_expr(e: &Expr, depth: usize, nodes: &mut usize, max_level: &mut usize) {
    if depth > WALK_DEPTH {
        return;
    }
    *nodes = nodes.saturating_add(1);
    let level = depth + 1;
    if level > *max_level {
        *max_level = level;
    }
    expr_parts(e, &mut |p| match p {
        Part::Expr(x) => count_and_nesting_expr(x, depth + 1, nodes, max_level),
        Part::Stmts(list) => count_and_nesting_stmts(list, depth + 1, nodes, max_level),
    });
}

/// Computes `(`[`node_count`]`, `[`nesting`]`)` for `stmts` in a single walk.
#[must_use]
pub fn count_and_nesting(stmts: &[Stmt], limit: usize) -> (usize, usize) {
    let mut nodes = 0;
    let mut max_level = 0;
    count_and_nesting_stmts(stmts, 0, &mut nodes, &mut max_level);
    let cap = limit.min(WALK_DEPTH);
    (nodes, max_level.min(cap + 1))
}

fn stmts_nesting(stmts: &[Stmt], limit: usize) -> usize {
    let mut most = 0;
    for s in stmts {
        most = most.max(stmt_nesting(s, limit));
        if most > limit {
            break;
        }
    }
    most
}

fn stmt_nesting(s: &Stmt, limit: usize) -> usize {
    if limit == 0 {
        return 1;
    }
    let mut inner = 0;
    stmt_parts(s, &mut |p| {
        if inner < limit {
            inner = inner.max(match p {
                Part::Stmts(list) => stmts_nesting(list, limit - 1),
                Part::Expr(e) => expr_nesting(e, limit - 1),
            });
        }
    });
    inner + 1
}

fn expr_nesting(e: &Expr, limit: usize) -> usize {
    if limit == 0 {
        return 1;
    }
    let mut inner = 0;
    expr_parts(e, &mut |p| {
        if inner < limit {
            inner = inner.max(match p {
                Part::Expr(x) => expr_nesting(x, limit - 1),
                Part::Stmts(list) => stmts_nesting(list, limit - 1),
            });
        }
    });
    inner + 1
}

/// How many levels statements and expressions nest in `stmts`, counted as
/// [`dexrs_ast::verify()`] counts them against [`dexrs_ast::MAX_DEPTH`] (every statement
/// and every expression is one level; a statement list is none), but at most `limit + 1`:
/// the walk stops descending there, so a result above `limit` means "deeper than `limit`".
#[must_use]
pub fn nesting(stmts: &[Stmt], limit: usize) -> usize {
    stmts_nesting(stmts, limit.min(WALK_DEPTH))
}

/// [`nesting`] of the expression `e` taken as a body of its own (a field initialiser, an
/// enum constant's argument).
#[must_use]
pub fn expr_nesting_of(e: &Expr, limit: usize) -> usize {
    expr_nesting(e, limit.min(WALK_DEPTH))
}

fn level_in(e: &Expr, pred: &mut impl FnMut(&Expr) -> bool, depth: usize) -> Option<usize> {
    if depth > WALK_DEPTH {
        return None;
    }
    if pred(e) {
        return Some(depth);
    }
    let mut found = None;
    expr_parts(e, &mut |p| {
        if found.is_none() {
            if let Part::Expr(x) = p {
                found = level_in(x, pred, depth + 1);
            }
        }
    });
    found
}

/// How many levels below `e` (0 for `e` itself) the first expression `pred` accepts lies, in
/// pre-order, outside lambda block bodies; `None` when none does within [`WALK_DEPTH`].
pub fn level_of(e: &Expr, mut pred: impl FnMut(&Expr) -> bool) -> Option<usize> {
    level_in(e, &mut pred, 0)
}

// ---------------------------------------------------------------------------------------
// Rewrites

/// What a rewrite did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rewritten {
    /// Whether some call of the rewrite function reported a change.
    pub changed: bool,
    /// What the walk saw.
    pub walked: Walked,
}

fn rewrite_list<S, E>(
    stmts: &mut Vec<Stmt>,
    fl: &mut S,
    fe: &mut E,
    depth: usize,
    r: &mut Rewritten,
) where
    S: FnMut(&mut Vec<Stmt>) -> bool,
    E: FnMut(&mut Expr) -> bool,
{
    if depth > WALK_DEPTH {
        r.walked.truncated = true;
        return;
    }
    for s in stmts.iter_mut() {
        rewrite_stmt(s, fl, fe, depth, r);
    }
    r.changed |= fl(stmts);
}

fn rewrite_stmt<S, E>(s: &mut Stmt, fl: &mut S, fe: &mut E, depth: usize, r: &mut Rewritten)
where
    S: FnMut(&mut Vec<Stmt>) -> bool,
    E: FnMut(&mut Expr) -> bool,
{
    if depth > WALK_DEPTH {
        r.walked.truncated = true;
        return;
    }
    r.walked.nodes = r.walked.nodes.saturating_add(1);
    stmt_parts_mut(s, &mut |p| match p {
        PartMut::Stmts(list) => rewrite_list(list, fl, fe, depth + 1, r),
        PartMut::Stmt(inner) => rewrite_stmt(inner, fl, fe, depth + 1, r),
        PartMut::Expr(e) => rewrite_expr(e, fl, fe, depth + 1, r),
    });
}

fn rewrite_expr<S, E>(e: &mut Expr, fl: &mut S, fe: &mut E, depth: usize, r: &mut Rewritten)
where
    S: FnMut(&mut Vec<Stmt>) -> bool,
    E: FnMut(&mut Expr) -> bool,
{
    if depth > WALK_DEPTH {
        r.walked.truncated = true;
        return;
    }
    r.walked.nodes = r.walked.nodes.saturating_add(1);
    expr_parts_mut(e, &mut |p| match p {
        PartMut::Expr(x) => rewrite_expr(x, fl, fe, depth + 1, r),
        PartMut::Stmts(list) => rewrite_list(list, fl, fe, depth + 1, r),
        PartMut::Stmt(s) => rewrite_stmt(s, fl, fe, depth + 1, r),
    });
    r.changed |= fe(e);
}

/// Rewrites every expression of `stmts` bottom-up: `f` sees an expression after its
/// operands were rewritten, and returns whether it changed it. Expressions of block lambdas
/// are included.
pub fn rewrite_exprs(stmts: &mut Vec<Stmt>, mut f: impl FnMut(&mut Expr) -> bool) -> Rewritten {
    let mut r = Rewritten::default();
    rewrite_list(stmts, &mut |_| false, &mut f, 0, &mut r);
    r
}

/// Rewrites `e` and every expression inside it bottom-up, as [`rewrite_exprs`] does.
pub fn rewrite_expr_tree(e: &mut Expr, mut f: impl FnMut(&mut Expr) -> bool) -> Rewritten {
    let mut r = Rewritten::default();
    rewrite_expr(e, &mut |_| false, &mut f, 0, &mut r);
    r
}

/// Rewrites every statement list of `stmts`, innermost first and `stmts` itself last: the
/// place for rewrites that look at consecutive statements (a loop's initialiser before it,
/// an array's stores after its creation). `f` returns whether it changed the list. Lists of
/// block lambdas are included.
pub fn rewrite_stmt_lists(
    stmts: &mut Vec<Stmt>,
    mut f: impl FnMut(&mut Vec<Stmt>) -> bool,
) -> Rewritten {
    let mut r = Rewritten::default();
    rewrite_list(stmts, &mut f, &mut |_| false, 0, &mut r);
    r
}

/// Rewrites every statement list and every expression of `body` in one bottom-up walk.
pub fn rewrite_body(
    body: &mut Body,
    mut on_list: impl FnMut(&mut Vec<Stmt>) -> bool,
    mut on_expr: impl FnMut(&mut Expr) -> bool,
) -> Rewritten {
    let mut r = Rewritten::default();
    rewrite_list(&mut body.stmts, &mut on_list, &mut on_expr, 0, &mut r);
    r
}

// ---------------------------------------------------------------------------------------
// Replacement

/// Replaces `slot` with `new` and returns what was there. When `new` has no provenance it
/// takes the old expression's, so the source map keeps pointing at the instruction the
/// code came from.
pub fn replace_expr(slot: &mut Expr, mut new: Expr) -> Expr {
    if new.prov.is_none() {
        new.prov = slot.prov;
    }
    std::mem::replace(slot, new)
}

/// Takes the expression out of `slot`, leaving a `null` literal of the same type and
/// provenance in its place, to be replaced right after (for rewrites that rebuild an
/// expression around its own operands).
pub fn take_expr(slot: &mut Expr) -> Expr {
    let hole = Expr::new(ExprKind::Lit(Literal::Null), slot.ty.clone(), slot.prov);
    std::mem::replace(slot, hole)
}

/// `new` with `old`'s provenance when it has none of its own.
#[must_use]
pub fn with_prov_of(mut new: Expr, old: &Expr) -> Expr {
    if new.prov.is_none() {
        new.prov = old.prov;
    }
    new
}

// ---------------------------------------------------------------------------------------
// Shapes

/// The local `e` reads, when it is a local.
#[must_use]
pub const fn as_local(e: &Expr) -> Option<LocalId> {
    match e.kind {
        ExprKind::Local(l) => Some(l),
        _ => None,
    }
}

/// The method `e` calls, when it is a call of a method with an id.
#[must_use]
pub fn called_method(e: &Expr) -> Option<dexrs_model::MethodId> {
    match &e.kind {
        ExprKind::Call { target, .. } => target.method(),
        _ => None,
    }
}

/// The receiver and field of a field access.
#[must_use]
pub fn as_field(e: &Expr) -> Option<(Option<&Expr>, FieldId)> {
    match &e.kind {
        ExprKind::Field { obj, field } => Some((obj.as_deref(), *field)),
        _ => None,
    }
}

/// The target and value of a plain assignment statement `target = value;`.
#[must_use]
pub fn as_assignment(s: &Stmt) -> Option<(&Expr, &Expr)> {
    match s {
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => Some((target, value)),
        _ => None,
    }
}

/// `e` without the casts around it.
#[must_use]
pub fn strip_casts(e: &Expr) -> &Expr {
    let mut cur = e;
    let mut n = 0;
    while let ExprKind::Cast { e: inner, .. } = &cur.kind {
        n += 1;
        if n > WALK_DEPTH {
            break;
        }
        cur = inner;
    }
    cur
}

/// Whether `e` has no side effect Java could observe and cannot throw: literals, locals,
/// `this` and its outer forms, class literals, and lambdas and method references whose
/// qualifier is itself pure (creating them has no effect beyond the object).
#[must_use]
pub fn is_pure(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::ClassLit(_)
        | ExprKind::Lambda { .. } => true,
        ExprKind::MethodRef { qualifier, .. } => match qualifier {
            JRefQualifier::Expr(q) => {
                matches!(q.kind, ExprKind::This | ExprKind::OuterThis(_))
            }
            JRefQualifier::Type(_) | JRefQualifier::Super | JRefQualifier::IfaceSuper(_) => true,
        },
        _ => false,
    }
}

/// How a code reads and writes one local.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalUses {
    /// Reads: every occurrence that is not only the target of a plain assignment.
    pub reads: u32,
    /// Writes: plain and compound assignments, increments and decrements, a declaration
    /// with an initialiser, and the variables a for-each loop, a catch clause or a resource
    /// declares.
    pub writes: u32,
    /// Whether a block lambda or an expression lambda reads or writes it (a capture).
    pub in_lambda: bool,
}

/// The uses of every local of `body`, indexed by [`LocalId`], and whether the walk saw
/// everything.
#[must_use]
pub fn local_uses(body: &Body) -> (Vec<LocalUses>, Walked) {
    local_uses_in(&body.stmts, body.locals.len())
}

/// Like [`local_uses`], over a statement slice `stmts` with `local_count` locals.
#[must_use]
pub fn local_uses_in(stmts: &[Stmt], local_count: usize) -> (Vec<LocalUses>, Walked) {
    let mut uses = vec![LocalUses::default(); local_count];
    let mut w = Walked::default();
    count_uses_list(stmts, &mut uses, false, 0, &mut w);
    (uses, w)
}

fn bump(uses: &mut [LocalUses], l: LocalId, read: bool, write: bool, lambda: bool) {
    if let Some(u) = uses.get_mut(l.index()) {
        if read {
            u.reads = u.reads.saturating_add(1);
        }
        if write {
            u.writes = u.writes.saturating_add(1);
        }
        u.in_lambda |= lambda;
    }
}

fn count_uses_list(
    stmts: &[Stmt],
    uses: &mut [LocalUses],
    lambda: bool,
    depth: usize,
    w: &mut Walked,
) {
    if depth > WALK_DEPTH {
        w.truncated = true;
        return;
    }
    for s in stmts {
        w.nodes = w.nodes.saturating_add(1);
        match s {
            Stmt::Declare {
                local,
                init: Some(_),
            } => bump(uses, *local, false, true, lambda),
            Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => {
                bump(uses, *var, false, true, lambda);
            }
            Stmt::Try {
                resources, catches, ..
            } => {
                for r in resources {
                    if r.init.is_some() {
                        bump(uses, r.local, false, true, lambda);
                    } else {
                        bump(uses, r.local, true, false, lambda);
                    }
                }
                for c in catches {
                    bump(uses, c.param, false, true, lambda);
                }
            }
            _ => {}
        }
        stmt_parts(s, &mut |p| match p {
            Part::Stmts(list) => count_uses_list(list, uses, lambda, depth + 1, w),
            Part::Expr(e) => count_uses_expr(e, uses, lambda, depth + 1, w),
        });
    }
}

fn count_uses_expr(e: &Expr, uses: &mut [LocalUses], lambda: bool, depth: usize, w: &mut Walked) {
    if depth > WALK_DEPTH {
        w.truncated = true;
        return;
    }
    w.nodes = w.nodes.saturating_add(1);
    match &e.kind {
        ExprKind::Local(l) => bump(uses, *l, true, false, lambda),
        ExprKind::Assign { target, op, value } => {
            if let ExprKind::Local(l) = target.kind {
                bump(uses, l, op.is_some(), true, lambda);
            } else {
                count_uses_expr(target, uses, lambda, depth + 1, w);
            }
            count_uses_expr(value, uses, lambda, depth + 1, w);
        }
        ExprKind::Unary { op, e: x } if op.is_increment() => {
            if let ExprKind::Local(l) = x.kind {
                bump(uses, l, true, true, lambda);
            } else {
                count_uses_expr(x, uses, lambda, depth + 1, w);
            }
        }
        ExprKind::Lambda { params, body, .. } => {
            for p in params {
                bump(uses, *p, false, true, true);
            }
            match body {
                LambdaBody::Expr(b) => count_uses_expr(b, uses, true, depth + 1, w),
                LambdaBody::Block(stmts) => count_uses_list(stmts, uses, true, depth + 1, w),
            }
        }
        ExprKind::KLambda(kl) => {
            for p in &kl.params {
                bump(uses, p.local, false, true, true);
            }
            count_uses_list(&kl.body.stmts, uses, true, depth + 1, w);
            if let Some(v) = &kl.body.value {
                count_uses_expr(v, uses, true, depth + 1, w);
            }
        }
        ExprKind::When(wx) => {
            if let Some(b) = wx.subject.as_ref().and_then(|s| s.binding) {
                bump(uses, b, false, true, lambda);
            }
            expr_parts(e, &mut |p| match p {
                Part::Expr(x) => count_uses_expr(x, uses, lambda, depth + 1, w),
                Part::Stmts(list) => count_uses_list(list, uses, lambda, depth + 1, w),
            });
        }
        ExprKind::TryExpr { catches, .. } => {
            for c in catches {
                bump(uses, c.param, false, true, lambda);
            }
            expr_parts(e, &mut |p| match p {
                Part::Expr(x) => count_uses_expr(x, uses, lambda, depth + 1, w),
                Part::Stmts(list) => count_uses_list(list, uses, lambda, depth + 1, w),
            });
        }
        _ => expr_parts(e, &mut |p| match p {
            Part::Expr(x) => count_uses_expr(x, uses, lambda, depth + 1, w),
            Part::Stmts(list) => count_uses_list(list, uses, lambda, depth + 1, w),
        }),
    }
}

/// Whether `e` is an increment or decrement of a variable.
#[must_use]
pub const fn is_increment(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Unary {
            op: JUnOp::PreInc | JUnOp::PreDec | JUnOp::PostInc | JUnOp::PostDec,
            ..
        }
    )
}

/// A `null` literal of type `ty`, synthesised.
#[must_use]
pub const fn null_of(ty: JType) -> Expr {
    Expr::synth(ExprKind::Lit(Literal::Null), ty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{JBinOp, LocalDecl};

    fn int_local(i: u32) -> Expr {
        Expr::local(LocalId(i), JType::INT)
    }

    fn add(l: Expr, r: Expr) -> Expr {
        Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(l),
                r: Box::new(r),
            },
            JType::INT,
        )
    }

    fn assign(t: Expr, v: Expr) -> Stmt {
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(t),
                op: None,
                value: Box::new(v),
            },
            JType::INT,
        ))
    }

    #[test]
    fn walks_reach_nested_statements_and_lambda_bodies_in_order() {
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![LocalId(2)],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Return(Some(int_local(2)))]),
                origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            JType::Null,
        );
        let stmts = vec![
            Stmt::If {
                cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
                then: vec![assign(int_local(0), add(int_local(1), int_local(1)))],
                else_: vec![Stmt::Expr(lambda)],
            },
            Stmt::Return(None),
        ];
        let kinds = find_stmts(&stmts, |_| true);
        assert_eq!(kinds.items.len(), 5);
        assert!(!kinds.walked.truncated);
        let locals = find_exprs(&stmts, |e| as_local(e).is_some());
        let ids: Vec<u32> = locals
            .items
            .iter()
            .filter_map(|e| as_local(e))
            .map(|l| l.0)
            .collect();
        assert_eq!(ids, [0, 1, 1, 2]);
        assert!(any_expr(&stmts, |e| matches!(
            e.kind,
            ExprKind::Lambda { .. }
        )));
        assert!(!any_expr(&stmts, |e| matches!(e.kind, ExprKind::This)));
    }

    #[test]
    fn rewrites_are_bottom_up_and_keep_provenance() {
        let prov = dexrs_ast::Provenance {
            method: dexrs_model::MethodId(4),
            at: dexrs_model::CodeUnit(7),
        };
        let mut stmts = vec![Stmt::Return(Some(
            add(int_local(0), int_local(1)).with_prov(Some(prov)),
        ))];
        let mut order = Vec::new();
        let r = rewrite_exprs(&mut stmts, |e| {
            order.push(as_local(e).map(|l| l.0));
            if matches!(e.kind, ExprKind::Binary { .. }) {
                replace_expr(e, int_local(9));
                true
            } else {
                false
            }
        });
        assert!(r.changed);
        assert_eq!(order, [Some(0), Some(1), None]);
        let Stmt::Return(Some(e)) = &stmts[0] else {
            panic!("shape");
        };
        assert_eq!(as_local(e), Some(LocalId(9)));
        assert_eq!(e.prov, Some(prov), "the replacement keeps the provenance");
    }

    #[test]
    fn statement_lists_are_rewritten_innermost_first() {
        let mut stmts = vec![Stmt::Nested(vec![Stmt::Return(None)]), Stmt::Return(None)];
        let mut sizes = Vec::new();
        rewrite_stmt_lists(&mut stmts, |l| {
            sizes.push(l.len());
            false
        });
        assert_eq!(sizes, [1, 2]);
    }

    #[test]
    fn deep_trees_stop_at_the_walk_depth() {
        let mut e = int_local(0);
        for _ in 0..(WALK_DEPTH + 50) {
            e = Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::Neg,
                    e: Box::new(e),
                },
                JType::INT,
            );
        }
        let stmts = vec![Stmt::Expr(e)];
        let found = find_exprs(&stmts, |x| as_local(x).is_some());
        assert!(found.walked.truncated);
        assert!(!found.surely_none());
        assert!(
            any_expr(&stmts, |_| false),
            "a truncated walk might have matched"
        );
        let mut stmts = stmts;
        let r = rewrite_exprs(&mut stmts, |_| false);
        assert!(r.walked.truncated);
        // Dropping a deep tree is the caller's business; take it apart iteratively here.
        let Some(Stmt::Expr(mut cur)) = stmts.pop() else {
            panic!("shape");
        };
        while let ExprKind::Unary { e, .. } = cur.kind {
            cur = *e;
        }
    }

    #[test]
    fn local_uses_count_reads_writes_and_captures() {
        let mut body = Body::new();
        for _ in 0..3 {
            body.add_local(LocalDecl::var(JType::INT));
        }
        body.stmts = vec![
            Stmt::Declare {
                local: LocalId(0),
                init: Some(Expr::lit(Literal::Int(1), JType::INT)),
            },
            assign(int_local(1), int_local(0)),
            Stmt::Expr(Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::PostInc,
                    e: Box::new(int_local(0)),
                },
                JType::INT,
            )),
            Stmt::Expr(Expr::synth(
                ExprKind::Lambda {
                    params: vec![],
                    typed_params: false,
                    body: LambdaBody::Expr(Box::new(int_local(1))),
                    origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
                },
                JType::Null,
            )),
        ];
        let (uses, w) = local_uses(&body);
        assert!(!w.truncated);
        assert_eq!(
            uses[0],
            LocalUses {
                reads: 2,
                writes: 2,
                in_lambda: false
            }
        );
        assert_eq!(
            uses[1],
            LocalUses {
                reads: 1,
                writes: 1,
                in_lambda: true
            }
        );
        assert_eq!(uses[2], LocalUses::default());
    }

    #[test]
    fn local_uses_counts_kotlin_nodes_and_klambda_captures() {
        use dexrs_ast::{
            KBlock, KCatch, KLambda, LambdaOrigin, LambdaParam, WhenExpr, WhenOrigin, WhenSubject,
        };
        let mut body = Body::new();
        for _ in 0..6 {
            body.add_local(LocalDecl::var(JType::INT));
        }
        // LocalId(0): ForIn var
        // LocalId(1): captured inside KLambda
        // LocalId(2): KLambda param
        // LocalId(3): WhenSubject binding
        // LocalId(4): TryExpr catch param
        // LocalId(5): unused
        let kl = Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params: vec![LambdaParam {
                    local: LocalId(2),
                    typed: false,
                    it: false,
                }],
                body: KBlock {
                    stmts: vec![],
                    value: Some(Box::new(add(int_local(1), int_local(2)))),
                },
                suspend: false,
                composable: false,
                receiver: None,
                sam_ctor: None,
                origin: LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            })),
            JType::Null,
        );
        let when_expr = Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: Some(WhenSubject {
                    e: int_local(0),
                    binding: Some(LocalId(3)),
                }),
                arms: vec![],
                else_: Some(KBlock {
                    stmts: vec![],
                    value: Some(Box::new(int_local(3))),
                }),
                origin: WhenOrigin::Chain,
                exhaustive: None,
            })),
            JType::INT,
        );
        let try_expr = Expr::synth(
            ExprKind::TryExpr {
                body: Box::new(KBlock {
                    stmts: vec![],
                    value: Some(Box::new(Expr::lit(Literal::Int(0), JType::INT))),
                }),
                catches: vec![KCatch {
                    ty: JType::INT,
                    param: LocalId(4),
                    body: KBlock {
                        stmts: vec![],
                        value: Some(Box::new(int_local(4))),
                    },
                }],
                finally: None,
            },
            JType::INT,
        );
        body.stmts = vec![Stmt::ForIn {
            var: LocalId(0),
            range: Expr::lit(Literal::Int(1), JType::INT),
            body: vec![Stmt::Expr(kl), Stmt::Expr(when_expr), Stmt::Expr(try_expr)],
            label: None,
        }];
        let (uses, w) = local_uses(&body);
        assert!(!w.truncated);
        assert_eq!(
            uses[0],
            LocalUses {
                reads: 1,
                writes: 1,
                in_lambda: false
            }
        );
        assert_eq!(
            uses[1],
            LocalUses {
                reads: 1,
                writes: 0,
                in_lambda: true
            }
        );
        assert_eq!(
            uses[2],
            LocalUses {
                reads: 1,
                writes: 1,
                in_lambda: true
            }
        );
        assert_eq!(
            uses[3],
            LocalUses {
                reads: 1,
                writes: 1,
                in_lambda: false
            }
        );
        assert_eq!(
            uses[4],
            LocalUses {
                reads: 1,
                writes: 1,
                in_lambda: false
            }
        );
        assert_eq!(uses[5], LocalUses::default());
    }

    #[test]
    fn shape_helpers() {
        let s = assign(int_local(3), int_local(4));
        let (t, v) = as_assignment(&s).expect("assignment");
        assert_eq!(as_local(t), Some(LocalId(3)));
        assert_eq!(as_local(v), Some(LocalId(4)));
        let cast = Expr::synth(
            ExprKind::Cast {
                ty: JType::LONG,
                e: Box::new(int_local(5)),
            },
            JType::LONG,
        );
        assert_eq!(as_local(strip_casts(&cast)), Some(LocalId(5)));
        assert!(!is_pure(&cast));
        assert!(is_pure(&int_local(1)));
        let mut slot = int_local(8);
        let taken = take_expr(&mut slot);
        assert_eq!(as_local(&taken), Some(LocalId(8)));
        assert!(matches!(slot.kind, ExprKind::Lit(Literal::Null)));
        assert!(is_increment(&Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PreDec,
                e: Box::new(int_local(0))
            },
            JType::INT
        )));
        assert_eq!(
            node_count(&[s]),
            4,
            "the statement, the assignment, two locals"
        );
    }

    /// A body `{ int x; if (x != 0) { return <e>; } return 0; }` with `e` a chain of
    /// `depth` nested additions, and the depth `verify` sees.
    fn nested_body(depth: usize) -> Body {
        let mut e = int_local(0);
        for _ in 0..depth {
            e = add(e, int_local(0));
        }
        let cond = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Ne,
                l: Box::new(int_local(0)),
                r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
            },
            JType::BOOLEAN,
        );
        let decl = LocalDecl::var(JType::INT);
        Body {
            stmts: vec![
                Stmt::Declare {
                    local: LocalId(0),
                    init: Some(Expr::lit(Literal::Int(1), JType::INT)),
                },
                Stmt::If {
                    cond,
                    then: vec![Stmt::Return(Some(e))],
                    else_: Vec::new(),
                },
                Stmt::Return(Some(Expr::lit(Literal::Int(0), JType::INT))),
            ],
            locals: vec![decl],
        }
    }

    #[test]
    fn nesting_counts_levels_as_verify_does() {
        // if (1) > return (2) > `depth` additions (3..) > the innermost local.
        for depth in [0, 5, dexrs_ast::MAX_DEPTH - 4, dexrs_ast::MAX_DEPTH - 3] {
            let body = nested_body(depth);
            let n = nesting(&body.stmts, WALK_DEPTH);
            assert_eq!(n, depth + 3, "depth {depth}");
            let too_deep = matches!(
                dexrs_ast::verify(&body, dexrs_ast::MethodKind::Static),
                Err(e) if e.kind == dexrs_ast::BodyErrorKind::TooDeep
            );
            assert_eq!(too_deep, n > dexrs_ast::MAX_DEPTH, "depth {depth}: {n}");
        }
        // The walk stops one past its limit.
        let body = nested_body(50);
        assert_eq!(nesting(&body.stmts, 10), 11);
        assert_eq!(nesting(&body.stmts, 53), 53);
        let Stmt::If { then, .. } = &body.stmts[1] else {
            panic!("shape");
        };
        let Stmt::Return(Some(e)) = &then[0] else {
            panic!("shape");
        };
        assert_eq!(expr_nesting_of(e, WALK_DEPTH), 51);
        assert_eq!(level_of(e, |x| as_local(x).is_some()), Some(50));
        assert_eq!(level_of(e, |x| matches!(x.kind, ExprKind::Lit(_))), None);
    }

    #[test]
    fn any_expr_and_any_stmt_short_circuit_and_respect_walk_depth() {
        let stmts = vec![
            assign(int_local(0), add(int_local(1), int_local(2))),
            Stmt::Return(Some(int_local(3))),
            Stmt::Return(Some(int_local(4))),
        ];
        // Short-circuits on the first matching expression without visiting later ones.
        let mut expr_calls = 0usize;
        assert!(any_expr(&stmts, |e| {
            expr_calls += 1;
            as_local(e) == Some(LocalId(0))
        }));
        assert_eq!(expr_calls, 2, "only the assign and its target local(0)");

        let mut stmt_calls = 0usize;
        assert!(any_stmt(&stmts, |s| {
            stmt_calls += 1;
            matches!(s, Stmt::Return(_))
        }));
        assert_eq!(stmt_calls, 2, "stops at the first Return");

        assert!(!any_stmt(&stmts, |s| matches!(s, Stmt::While { .. })));
        assert!(!any_expr(&stmts, |e| matches!(e.kind, ExprKind::This)));

        // Reaches statements and expressions inside block lambdas.
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![LocalId(2)],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Return(Some(int_local(9)))]),
                origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            JType::Null,
        );
        let with_lambda = vec![Stmt::Expr(lambda)];
        assert!(any_stmt(&with_lambda, |s| matches!(s, Stmt::Return(_))));
        assert!(any_expr(&with_lambda, |e| as_local(e) == Some(LocalId(9))));

        // Truncated deep trees answer `true` for `any_*` and `false` for `has_*`.
        let mut e = int_local(0);
        for _ in 0..(WALK_DEPTH + 20) {
            e = Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::Neg,
                    e: Box::new(e),
                },
                JType::INT,
            );
        }
        let mut deep = vec![Stmt::Expr(e)];
        assert!(any_stmt(&deep, |_| false));
        assert!(any_expr(&deep, |_| false));
        assert!(!has_stmt(&deep, |s| matches!(s, Stmt::Return(_))));
        assert!(!has_expr(&deep, |x| as_local(x).is_some()));
        // Tear down iteratively to avoid recursive Drop stack usage.
        let Some(Stmt::Expr(mut cur)) = deep.pop() else {
            panic!("shape");
        };
        while let ExprKind::Unary { e, .. } = cur.kind {
            cur = *e;
        }
    }

    #[test]
    fn count_and_nesting_matches_separate_walks() {
        let cases: Vec<Vec<Stmt>> = vec![
            vec![],
            vec![Stmt::Return(None)],
            vec![Stmt::Nested(vec![])],
            vec![Stmt::Nested(vec![Stmt::Return(None)])],
            nested_body(0).stmts,
            nested_body(5).stmts,
            nested_body(50).stmts,
            nested_body(dexrs_ast::MAX_DEPTH - 3).stmts,
        ];
        let limits = [
            0,
            1,
            2,
            3,
            10,
            53,
            dexrs_ast::MAX_DEPTH,
            WALK_DEPTH,
            usize::MAX,
        ];
        for stmts in &cases {
            let expected_count = node_count(stmts);
            for &limit in &limits {
                assert_eq!(
                    count_and_nesting(stmts, limit),
                    (expected_count, nesting(stmts, limit)),
                    "mismatch for limit={limit}"
                );
            }
        }
        // Deep trees around WALK_DEPTH: exact match on both count and nesting.
        for extra in [
            WALK_DEPTH - 2,
            WALK_DEPTH - 1,
            WALK_DEPTH,
            WALK_DEPTH + 1,
            WALK_DEPTH + 30,
        ] {
            let mut e = int_local(0);
            for _ in 0..extra {
                e = Expr::synth(
                    ExprKind::Unary {
                        op: JUnOp::Neg,
                        e: Box::new(e),
                    },
                    JType::INT,
                );
            }
            let mut stmts = vec![Stmt::Expr(e)];
            for &limit in &[0, 1, 50, WALK_DEPTH - 1, WALK_DEPTH, WALK_DEPTH + 10] {
                assert_eq!(
                    count_and_nesting(&stmts, limit),
                    (node_count(&stmts), nesting(&stmts, limit)),
                    "deep mismatch for extra={extra}, limit={limit}"
                );
            }
            let Some(Stmt::Expr(mut cur)) = stmts.pop() else {
                panic!("shape");
            };
            while let ExprKind::Unary { e, .. } = cur.kind {
                cur = *e;
            }
        }
    }
}
