//! Shapes and builders the expression passes share: member identification by descriptor,
//! expression builders, purity and evaluation order, logical negation, and the inlining
//! of a single-use temporary into the statement after it.

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, LambdaBody, Literal, LocalId, Stmt};
use dexrs_ir::InvokeTarget;
use dexrs_model::{FieldId, MethodId, Prim, Symbols, TypeId};

use crate::expr::cx::Cx;
use crate::walk::{self, LocalUses};

// ---------------------------------------------------------------------------------------
// Members

/// The name of method `m`.
pub(crate) fn method_name(symbols: &Symbols, m: MethodId) -> Option<&str> {
    symbols.get_string(symbols.get_method(m)?.name)
}

/// Whether method `m` has name `name`, parameter descriptors `params` and return
/// descriptor `ret`.
pub(crate) fn method_is(
    symbols: &Symbols,
    m: MethodId,
    name: &str,
    params: &[&str],
    ret: &str,
) -> bool {
    let Some(sym) = symbols.get_method(m) else {
        return false;
    };
    if symbols.get_string(sym.name) != Some(name) {
        return false;
    }
    let Some(proto) = symbols.get_proto(sym.proto) else {
        return false;
    };
    proto.params.len() == params.len()
        && symbols
            .get_type_string(proto.ret)
            .and_then(|s| symbols.get_string(s))
            == Some(ret)
        && proto.params.iter().zip(params).all(|(p, want)| {
            symbols
                .get_type_string(*p)
                .and_then(|s| symbols.get_string(s))
                == Some(*want)
        })
}

/// The descriptor of type `t`.
pub(crate) fn type_desc(symbols: &Symbols, t: TypeId) -> Option<&str> {
    symbols
        .get_type_string(t)
        .and_then(|s| symbols.get_string(s))
}

/// The name of field `f`.
pub(crate) fn field_name(symbols: &Symbols, f: FieldId) -> Option<&str> {
    symbols.get_string(symbols.get_field(f)?.name)
}

/// The method a call expression invokes, with its receiver and arguments.
pub(crate) fn as_call(e: &Expr) -> Option<(MethodId, Option<&Expr>, &[Expr])> {
    match &e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            args,
            ..
        } => Some((*m, recv.as_deref(), args.as_slice())),
        _ => None,
    }
}

/// The primitive whose box class has descriptor `desc`.
pub(crate) fn prim_of_box(desc: &str) -> Option<Prim> {
    Some(match desc {
        "Ljava/lang/Boolean;" => Prim::Boolean,
        "Ljava/lang/Byte;" => Prim::Byte,
        "Ljava/lang/Character;" => Prim::Char,
        "Ljava/lang/Short;" => Prim::Short,
        "Ljava/lang/Integer;" => Prim::Int,
        "Ljava/lang/Long;" => Prim::Long,
        "Ljava/lang/Float;" => Prim::Float,
        "Ljava/lang/Double;" => Prim::Double,
        _ => return None,
    })
}

/// The descriptor of primitive `p`.
pub(crate) const fn prim_desc(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "Z",
        Prim::Byte => "B",
        Prim::Char => "C",
        Prim::Short => "S",
        Prim::Int => "I",
        Prim::Long => "J",
        Prim::Float => "F",
        Prim::Double => "D",
        Prim::Void => "V",
    }
}

/// The Java name of primitive `p` (`int`), as the unboxing methods spell it.
pub(crate) const fn prim_name(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "boolean",
        Prim::Byte => "byte",
        Prim::Char => "char",
        Prim::Short => "short",
        Prim::Int => "int",
        Prim::Long => "long",
        Prim::Float => "float",
        Prim::Double => "double",
        Prim::Void => "void",
    }
}

// ---------------------------------------------------------------------------------------
// Builders

/// `(ty) e`, synthesised.
pub(crate) fn cast(ty: JType, e: Expr) -> Expr {
    Expr::synth(
        ExprKind::Cast {
            ty: ty.clone(),
            e: Box::new(e),
        },
        ty,
    )
}

/// `l op r` of type `ty`.
pub(crate) fn binary(op: JBinOp, l: Expr, r: Expr, ty: JType) -> Expr {
    Expr::synth(
        ExprKind::Binary {
            op,
            l: Box::new(l),
            r: Box::new(r),
        },
        ty,
    )
}

/// The default value of a variable of type `ty` (JLS §4.12.5), as a literal.
pub(crate) fn default_value(ty: &JType) -> Expr {
    let lit = match ty {
        JType::Prim(Prim::Boolean) => Literal::Bool(false),
        JType::Prim(Prim::Byte) => Literal::Byte(0),
        JType::Prim(Prim::Short) => Literal::Short(0),
        JType::Prim(Prim::Char) => Literal::Char(0),
        JType::Prim(Prim::Int) => Literal::Int(0),
        JType::Prim(Prim::Long) => Literal::Long(0),
        JType::Prim(Prim::Float) => Literal::float(0.0),
        JType::Prim(Prim::Double) => Literal::double(0.0),
        _ => Literal::Null,
    };
    Expr::lit(lit, ty.clone())
}

/// The value of an integral literal (`int`, `short`, `byte`, `char`).
pub(crate) const fn int_literal(e: &Expr) -> Option<i32> {
    match e.kind {
        ExprKind::Lit(Literal::Int(v)) => Some(v),
        ExprKind::Lit(Literal::Short(v)) => Some(v as i32),
        ExprKind::Lit(Literal::Byte(v)) => Some(v as i32),
        ExprKind::Lit(Literal::Char(v)) => Some(v as i32),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------
// Purity and evaluation order

/// Whether evaluating `e` has no effect and cannot throw: literals, locals, `this`, class
/// literals, lambdas, and operators over such operands that cannot throw (no integral
/// division or remainder, no string conversion of an object, no cast). `string` is
/// `java.lang.String`, whose conversion has no effect.
pub(crate) fn is_pure(e: &Expr, string: Option<TypeId>) -> bool {
    pure_at(e, string, 0)
}

/// Whether the string conversion of a value of carried type `t` runs no code of the
/// program: a primitive, `String`, or the null type.
fn plain_conversion(t: &JType, string: Option<TypeId>) -> bool {
    match t {
        JType::Prim(_) | JType::Null => true,
        JType::Class { ty, .. } => Some(*ty) == string,
        _ => false,
    }
}

fn pure_at(e: &Expr, string: Option<TypeId>, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    let d = depth + 1;
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::ClassLit(_)
        | ExprKind::Lambda { .. } => true,
        ExprKind::Unary { op, e: x } => !op.is_increment() && pure_at(x, string, d),
        ExprKind::InstanceOf { e: x, .. } => pure_at(x, string, d),
        ExprKind::Binary { l, r, .. } => {
            own_pure(e, string) && pure_at(l, string, d) && pure_at(r, string, d)
        }
        ExprKind::Cond { c, t, e: x } => {
            pure_at(c, string, d) && pure_at(t, string, d) && pure_at(x, string, d)
        }
        _ => false,
    }
}

/// How a walk in evaluation order met a read of a local.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flow {
    /// The read is evaluated before anything with an effect.
    First,
    /// Something with an effect (or a conditional or deferred part) comes first.
    Blocked,
    /// The walk did not meet the read.
    Absent,
}

/// Whether the first read of `l` in `e`'s evaluation order comes before every effect,
/// unconditionally (not in the right operand of `&&`, `||`, a branch of `?:` or a lambda).
/// `string` is `java.lang.String`.
pub(crate) fn first_read(e: &Expr, l: LocalId, string: Option<TypeId>) -> Flow {
    flow_at(e, l, string, 0)
}

#[allow(
    clippy::many_single_char_names,
    reason = "e for the expression, l for the local, d for the depth, a and b for operands"
)]
fn flow_at(e: &Expr, l: LocalId, string: Option<TypeId>, depth: usize) -> Flow {
    if depth > walk::WALK_DEPTH {
        return Flow::Blocked;
    }
    let d = depth + 1;
    let seq = |parts: &[&Expr]| -> Flow {
        for p in parts {
            match flow_at(p, l, string, d) {
                Flow::Absent => {}
                other => return other,
            }
        }
        Flow::Absent
    };
    let after = |f: Flow| -> Flow {
        match f {
            Flow::Absent if !own_pure(e, string) => Flow::Blocked,
            other => other,
        }
    };
    match &e.kind {
        ExprKind::Local(x) => {
            if *x == l {
                Flow::First
            } else {
                Flow::Absent
            }
        }
        ExprKind::Lit(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::ClassLit(_)
        | ExprKind::Super
        | ExprKind::OuterSuper(_) => Flow::Absent,
        ExprKind::Lambda { body, .. } => {
            let inside = match body {
                LambdaBody::Expr(b) => walk::any_expr(&[Stmt::Expr((**b).clone())], |x| {
                    walk::as_local(x) == Some(l)
                }),
                LambdaBody::Block(stmts) => walk::any_expr(stmts, |x| walk::as_local(x) == Some(l)),
            };
            if inside { Flow::Blocked } else { Flow::Absent }
        }
        ExprKind::Binary {
            op: JBinOp::CondAnd | JBinOp::CondOr,
            l: a,
            r: b,
        } => match flow_at(a, l, string, d) {
            Flow::Absent => {
                if mentions(b, l) {
                    Flow::Blocked
                } else {
                    after(Flow::Absent)
                }
            }
            other => other,
        },
        ExprKind::Cond { c, t, e: f } => match flow_at(c, l, string, d) {
            Flow::Absent => {
                if mentions(t, l) || mentions(f, l) {
                    Flow::Blocked
                } else {
                    after(Flow::Absent)
                }
            }
            other => other,
        },
        ExprKind::Assign { target, op, value } => {
            let tf = match &target.kind {
                ExprKind::Local(x) if op.is_none() => {
                    if *x == l {
                        return Flow::Blocked;
                    }
                    Flow::Absent
                }
                ExprKind::Local(x) => {
                    if *x == l {
                        return Flow::Blocked;
                    }
                    Flow::Absent
                }
                ExprKind::Field { obj, .. } => match obj {
                    Some(o) => flow_at(o, l, string, d),
                    // A static field read (compound) may initialise its class.
                    None if op.is_some() => Flow::Blocked,
                    None => Flow::Absent,
                },
                ExprKind::ArrayIndex { arr, idx } => seq(&[arr, idx]),
                _ => flow_at(target, l, string, d),
            };
            match tf {
                Flow::Absent => after(flow_at(value, l, string, d)),
                other => other,
            }
        }
        _ => {
            let mut parts: Vec<&Expr> = Vec::new();
            walk::expr_parts(e, &mut |p| {
                if let walk::Part::Expr(x) = p {
                    parts.push(x);
                }
            });
            after(seq(&parts))
        }
    }
}

/// Whether evaluating `e` itself, after its operands, has no effect and cannot throw.
fn own_pure(e: &Expr, string: Option<TypeId>) -> bool {
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::ClassLit(_)
        | ExprKind::Lambda { .. }
        | ExprKind::InstanceOf { .. }
        | ExprKind::Cond { .. } => true,
        ExprKind::Unary { op, .. } => !op.is_increment(),
        ExprKind::Binary { op, l, r } => {
            let divides = matches!(op, JBinOp::Div | JBinOp::Rem)
                && !matches!(e.ty, JType::Prim(Prim::Float | Prim::Double));
            // A string concatenation runs `toString()` of an object operand.
            let converts = *op == JBinOp::Add
                && e.ty.is_reference()
                && [l, r].iter().any(|x| !plain_conversion(&x.ty, string));
            !divides && !converts
        }
        _ => false,
    }
}

/// Whether `e` mentions local `l` anywhere (a truncated walk answers yes).
pub(crate) fn mentions(e: &Expr, l: LocalId) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr_in(e, &mut |x| hit |= walk::as_local(x) == Some(l));
    hit || w.truncated
}

/// Whether statement list `stmts` mentions local `l` (a truncated walk answers yes).
pub(crate) fn mentions_in(stmts: &[Stmt], l: LocalId) -> bool {
    walk::any_expr(stmts, |x| walk::as_local(x) == Some(l))
}

/// The expression of `s` evaluated first, unconditionally and exactly once, when `s` is a
/// statement a temporary may be inlined into: an expression statement, a declaration's
/// initialiser, a `return`, a `throw`, an `if` condition or a `switch` subject.
pub(crate) fn head_expr(s: &Stmt) -> Option<&Expr> {
    match s {
        Stmt::Expr(e)
        | Stmt::Throw(e)
        | Stmt::Declare { init: Some(e), .. }
        | Stmt::Return(Some(e)) => Some(e),
        Stmt::If { cond, .. } => Some(cond),
        Stmt::Switch { subject, .. } => Some(subject),
        _ => None,
    }
}

/// [`head_expr`], mutably.
pub(crate) fn head_expr_mut(s: &mut Stmt) -> Option<&mut Expr> {
    match s {
        Stmt::Expr(e)
        | Stmt::Throw(e)
        | Stmt::Declare { init: Some(e), .. }
        | Stmt::Return(Some(e)) => Some(e),
        Stmt::If { cond, .. } => Some(cond),
        Stmt::Switch { subject, .. } => Some(subject),
        _ => None,
    }
}

/// Replaces the read of local `l` in `e` with `with` when there is exactly one; returns
/// whether it did. `e` is left unchanged when the walk cannot see all of it (deeper than
/// [`walk::WALK_DEPTH`]) or `l` is read other than once: the reads are counted before
/// anything is replaced.
pub(crate) fn substitute(e: &mut Expr, l: LocalId, with: Expr) -> bool {
    let mut reads = 0usize;
    let seen = walk::for_each_expr_in(e, &mut |x| {
        if walk::as_local(x) == Some(l) {
            reads += 1;
        }
    });
    if seen.truncated || reads != 1 {
        return false;
    }
    let mut with = Some(with);
    let r = walk::rewrite_expr_tree(e, |x| {
        if walk::as_local(x) == Some(l) {
            if let Some(w) = with.take() {
                walk::replace_expr(x, w);
                return true;
            }
        }
        false
    });
    r.changed
}

/// Inlines the temporary that statement `k` of `stmts` declares into statement `k + 1`,
/// when the temporary has no source name, is read once there, nowhere else, and before
/// anything with an effect in that statement, and its initialiser has exactly the
/// temporary's type (so no assignment conversion is lost). `uses` are the uses of the
/// body's locals. Returns whether it inlined.
pub(crate) fn inline_temp(
    cx: &Cx<'_>,
    stmts: &mut Vec<Stmt>,
    k: usize,
    uses: &[LocalUses],
) -> bool {
    let Some(Stmt::Declare {
        local: l,
        init: Some(init),
    }) = stmts.get(k)
    else {
        return false;
    };
    let l = *l;
    let Some(u) = uses.get(l.index()) else {
        return false;
    };
    if u.reads != 1 || u.writes != 1 || u.in_lambda {
        return false;
    }
    // A variable the source named (debug info) stays.
    if cx
        .locals
        .get(l.index())
        .is_none_or(|d| d.name_hint.is_some())
    {
        return false;
    }
    let Some(next) = stmts.get(k + 1) else {
        return false;
    };
    let Some(head) = head_expr(next) else {
        return false;
    };
    if first_read(head, l, cx.facts.plan.known().string) != Flow::First {
        return false;
    }
    // The temporary's declared type must be exactly the initialiser's.
    let Some(declared) = cx.local_type(l) else {
        return false;
    };
    let typed = cx.typed(init);
    if !typed.sure || !crate::typing::same_type(&typed.ty, declared) {
        return false;
    }
    // The initialiser goes where the read is: the statement nests no deeper than the body
    // did, its head one level below, the read `at` levels below the head.
    let Some(at) = walk::level_of(head, |x| walk::as_local(x) == Some(l)) else {
        return false;
    };
    let grows = walk::expr_nesting_of(init, walk::WALK_DEPTH);
    if cx.body_depth.saturating_add(at).saturating_add(grows) > dexrs_ast::MAX_DEPTH {
        return false;
    }
    let init = init.clone();
    let Some(head) = stmts.get_mut(k + 1).and_then(head_expr_mut) else {
        return false;
    };
    if !substitute(head, l, init) {
        return false;
    }
    stmts.remove(k);
    true
}

// ---------------------------------------------------------------------------------------
// Statement lists with their context

/// Calls `f` on every statement list of `stmts`, innermost first and `stmts` last, with
/// whether the list belongs to a lambda's block body (where `return` is the lambda's, not
/// the method's). Returns whether some call reported a change and whether the walk saw
/// everything.
pub(crate) fn rewrite_lists_in_context(
    stmts: &mut Vec<Stmt>,
    f: &mut impl FnMut(&mut Vec<Stmt>, bool) -> bool,
) -> (bool, bool) {
    let mut changed = false;
    let mut complete = true;
    visit_list(stmts, false, f, 0, &mut changed, &mut complete);
    (changed, complete)
}

fn visit_list(
    list: &mut Vec<Stmt>,
    in_lambda: bool,
    f: &mut impl FnMut(&mut Vec<Stmt>, bool) -> bool,
    depth: usize,
    changed: &mut bool,
    complete: &mut bool,
) {
    if depth > walk::WALK_DEPTH {
        *complete = false;
        return;
    }
    for s in list.iter_mut() {
        visit_stmt(s, in_lambda, f, depth + 1, changed, complete);
    }
    *changed |= f(list, in_lambda);
}

fn visit_stmt(
    s: &mut Stmt,
    in_lambda: bool,
    f: &mut impl FnMut(&mut Vec<Stmt>, bool) -> bool,
    depth: usize,
    changed: &mut bool,
    complete: &mut bool,
) {
    if depth > walk::WALK_DEPTH {
        *complete = false;
        return;
    }
    walk::stmt_parts_mut(s, &mut |p| match p {
        walk::PartMut::Stmts(list) => visit_list(list, in_lambda, f, depth + 1, changed, complete),
        walk::PartMut::Stmt(inner) => visit_stmt(inner, in_lambda, f, depth + 1, changed, complete),
        walk::PartMut::Expr(e) => visit_lambdas(e, f, depth + 1, changed, complete),
    });
}

fn visit_lambdas(
    e: &mut Expr,
    f: &mut impl FnMut(&mut Vec<Stmt>, bool) -> bool,
    depth: usize,
    changed: &mut bool,
    complete: &mut bool,
) {
    if depth > walk::WALK_DEPTH {
        *complete = false;
        return;
    }
    walk::expr_parts_mut(e, &mut |p| match p {
        walk::PartMut::Stmts(list) => visit_list(list, true, f, depth + 1, changed, complete),
        walk::PartMut::Expr(x) => visit_lambdas(x, f, depth + 1, changed, complete),
        walk::PartMut::Stmt(s) => visit_stmt(s, true, f, depth + 1, changed, complete),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_model::{MethodId, TypeId};

    fn l(i: u32) -> Expr {
        Expr::local(LocalId(i), JType::INT)
    }

    fn call(args: Vec<Expr>) -> Expr {
        Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(MethodId(0)),
                kind: dexrs_model::InvokeKind::Static,
                type_args: Vec::new(),
                args,
            },
            JType::INT,
        )
    }

    #[test]
    fn substitute_changes_nothing_unless_it_sees_exactly_one_read() {
        // f(t, <a chain deeper than the walk>): the read is found, but the walk cannot
        // prove it is the only one, so nothing is replaced (before, the read was replaced
        // and the caller told nothing happened, keeping the declaration too).
        let mut deep = l(1);
        for _ in 0..(walk::WALK_DEPTH + 10) {
            deep = call(vec![deep]);
        }
        let mut e = call(vec![l(9), deep]);
        assert!(!substitute(&mut e, LocalId(9), l(7)));
        assert!(walk::level_of(&e, |x| walk::as_local(x) == Some(LocalId(9))).is_some());
        assert!(walk::level_of(&e, |x| walk::as_local(x) == Some(LocalId(7))).is_none());
        // Two reads: nothing replaced either.
        let mut e = call(vec![l(9), l(9)]);
        assert!(!substitute(&mut e, LocalId(9), l(7)));
        // One read: replaced.
        let mut e = call(vec![l(9), l(1)]);
        assert!(substitute(&mut e, LocalId(9), l(7)));
        assert_eq!(
            walk::level_of(&e, |x| walk::as_local(x) == Some(LocalId(7))),
            Some(1)
        );
    }

    #[test]
    fn first_reads_come_before_every_effect() {
        let t = LocalId(9);
        // f(t, x): t is evaluated first.
        assert_eq!(first_read(&call(vec![l(9), l(1)]), t, None), Flow::First);
        // f(g(), t): g() runs before t is read.
        assert_eq!(
            first_read(&call(vec![call(vec![]), l(9)]), t, None),
            Flow::Blocked
        );
        // a && t: t is read only sometimes.
        let and = binary(JBinOp::CondAnd, l(1), l(9), JType::BOOLEAN);
        assert_eq!(first_read(&and, t, None), Flow::Blocked);
        // x / y + t: an integer division may throw first.
        let div = binary(JBinOp::Div, l(1), l(2), JType::INT);
        let sum = binary(JBinOp::Add, div, l(9), JType::INT);
        assert_eq!(first_read(&sum, t, None), Flow::Blocked);
        // x + y + t: no effect before.
        let sum = binary(
            JBinOp::Add,
            binary(JBinOp::Add, l(1), l(2), JType::INT),
            l(9),
            JType::INT,
        );
        assert_eq!(first_read(&sum, t, None), Flow::First);
        assert_eq!(first_read(&l(1), t, None), Flow::Absent);
    }

    #[test]
    fn purity_knows_string_conversions() {
        let string = TypeId(7);
        let s = |i: u32| Expr::local(LocalId(i), JType::class(string));
        let o = Expr::local(LocalId(3), JType::class(TypeId(8)));
        let concat = |a: Expr, b: Expr| binary(JBinOp::Add, a, b, JType::class(string));
        assert!(is_pure(&concat(s(1), l(2)), Some(string)));
        assert!(
            !is_pure(&concat(s(1), o), Some(string)),
            "an object's toString()"
        );
        assert!(!is_pure(&binary(JBinOp::Rem, l(1), l(2), JType::INT), None));
        assert!(is_pure(
            &binary(JBinOp::Div, l(1), l(2), JType::DOUBLE),
            None
        ));
        assert!(!is_pure(&call(vec![]), None));
    }
}
