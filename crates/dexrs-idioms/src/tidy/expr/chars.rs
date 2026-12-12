//! The char literals pass (`docs/DECOMPILE.md` §8.1, readability run R1): an `int` literal
//! whose value is a `char` (0 to 65,535) becomes the `char` literal of that value where a
//! `char` operand or slot meets it, so that `str.charAt(0) == 66` prints as
//! `str.charAt(0) == 'B'` and `arr[i] ^= 116` over a `char[]` as `arr[i] ^= 't'`. The printer
//! spells a `char` literal (`docs/DECOMPILE.md` §7, "Literals"): printable characters as
//! themselves, `'\n'`, `'\r'`, `'\''`, `'\\'`, `'\b'`, `'\t'`, `'\f'` by name, every other
//! value as `'\uXXXX'`, a lone surrogate included. A `char` literal takes precedence over the
//! hex forms of §8.1 in these contexts (the printer's hex rule applies to `int` and `long`
//! literals only); everywhere else the literal stays as it is.
//!
//! # The contexts and why each rewrite is exact
//!
//! A `char` literal and an `int` literal of the same value in `0 ..= 0xFFFF` are both
//! constant expressions (JLS §15.29); the rewrite changes only the literal's type, from `int`
//! to `char`, never a value, an evaluation or an exception. Each context below is one where
//! that type change is invisible:
//!
//! - **(a) Comparisons** `==`, `!=`, `<`, `<=`, `>`, `>=` with an operand whose type is
//!   `char`: binary numeric promotion (JLS §5.6.2, §15.20.1, §15.21.1) widens both operands to
//!   `int` either way, and `(int) 'B'` is 66, so the comparison compares the same two ints.
//!   Its type is `boolean` both times.
//! - **(b) Bitwise operands** of `&`, `^` and `|` beside a `char` operand: the same binary
//!   numeric promotion to `int` (JLS §15.22.1); `char & char` is an `int` as `char & int` is,
//!   so the result has the same type and value. Arithmetic (`c + 1`, `c - 48`), shifts and
//!   string concatenation are not contexts: `"" + 'B'` is `"B"`, not `"66"`.
//! - **(c) Case labels** of a `switch` whose subject has type `char`: a label is a constant
//!   assignable to the subject's type (JLS §14.11), compared by value; a label of value 66
//!   and the label `'B'` select the same case. A label outside `0 ..= 0xFFFF` would not
//!   compile against a `char` subject; when one is there, no label changes.
//! - **(d) Assignments** `=`, `^=`, `&=`, `|=` to a `char` variable (a local, a field, an
//!   array element), a local's initialiser and a field's initialiser: `=` is an assignment
//!   context, where an `int` constant representable in `char` narrows to it (JLS §5.2), so
//!   the variable receives the same `char`; the compound forms are `x = (char) (x op v)`
//!   (JLS §15.26.2), where the promotion of (b) makes `x op 66` and `x op 'B'` the same
//!   `int`. Other compound operators are arithmetic or shifts and stay. Also the elements of
//!   a `char[]` initialiser (`new char[]{66}`), an assignment context per element
//!   (JLS §10.6).
//! - **(e) Returns, conditional arms and arguments.** A `return` in a method (or a
//!   synthesised helper) whose result is `char`: an assignment context (JLS §14.17). A
//!   `return` inside a lambda returns the lambda's function type and is left alone. An arm
//!   of a conditional `c ? x : y` whose other arm has type `char`: with an `int` constant
//!   representable in `char`, the conditional's type is `char` (JLS §15.25, table 15.25-A),
//!   and with two `char` arms it is `char` too, so its type and every value stay. A
//!   conditional of two `int` literals has type `int`, which a `char` arm would change: it
//!   stays. An argument of a call or creation whose parameter is `char`: an invocation
//!   context does not narrow constants (JLS §5.3), so the literal's type takes part in
//!   overload resolution; the argument changes only when the method has no other overload of
//!   that arity (nor a variable-arity one), or when the call still resolves to the same
//!   method with the changed argument types (`overload::resolves_to`: a complete overload set,
//!   every argument typed). A call of `foo(int)` beside `foo(char)` has an `int` parameter
//!   and is no context.
//!
//! The `char` type of the other operand, the target, the subject, the other arm and the
//! parameter is the type the rules of [`java_type`](crate::java_type) decide for the code as
//! printed; an operand whose type they cannot decide, or that is a box (`Character`), is no
//! context. Each rewrite turns one `int` literal into a `char` literal and none turns one
//! back, so the pass terminates.
//!
//! # How a body is rewritten
//!
//! In two steps. The decisions first: one bottom-up walk reads the body as the pass found
//! it, inside [`Cx::with_shared_types`], and picks the literals (and switches) to change;
//! its typing queries share their types, so each node is typed once however deep the
//! code nests (a chain of conditionals, a receiver chain of calls with small `int`
//! arguments), and a call is typed at all only when its method declares a `char`
//! parameter where an `int` literal of a `char` value stands. Then the picks are written.
//! Deciding on the unchanged body decides what deciding on the partly rewritten one
//! would: every rewrite above leaves the type of every node but the literal itself as it
//! was (a comparison, a bitwise operator, an assignment, a conditional beside a `char` arm
//! and a call that resolves to the same method have the same type with either literal),
//! and a literal is looked at only by its parent, whose decision about it is the only one.

use std::collections::BTreeSet;

use dexrs_ast::{CaseLabel, Expr, ExprKind, JType, Literal, Stmt, UnitAst};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{InvokeKind, MethodId, Prim};
use dexrs_types::Type;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::overload::{arg_types, has_rival, resolves_to, searched_class};
use crate::facts::UnitFacts;
use crate::walk::{self, Part, PartMut, WALK_DEPTH};

/// `int` literals that meet a `char` operand or slot, to `char` literals.
pub(crate) struct CharLiterals;

/// The value of `e` when it is an `int` literal that is also a `char` value.
fn char_value(e: &Expr) -> Option<u16> {
    match e.kind {
        ExprKind::Lit(Literal::Int(v)) => u16::try_from(v).ok(),
        _ => None,
    }
}

/// Makes `e`, an `int` literal of value `c`, the `char` literal of that value (provenance
/// kept).
fn to_char(e: &mut Expr, c: u16) {
    e.kind = ExprKind::Lit(Literal::Char(c));
    e.ty = JType::CHAR;
}

/// Whether `e`'s kind can have type `char` at all: an operator other than an assignment, an
/// increment or a conditional promotes to `int` or yields a `boolean` (JLS §5.6), and a
/// creation, a length or a non-`char` literal has its own type. A cheap filter in front of
/// the typing query.
const fn may_be_char(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Lit(l) => matches!(l, Literal::Char(_)),
        ExprKind::Unary { op, .. } => op.is_increment(),
        ExprKind::Local(_)
        | ExprKind::Field { .. }
        | ExprKind::ArrayIndex { .. }
        | ExprKind::Call { .. }
        | ExprKind::SynthCall { .. }
        | ExprKind::ExternCall { .. }
        | ExprKind::ExternField { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Cond { .. }
        | ExprKind::Cast { .. } => true,
        // All other Java expressions (operators, creations, literals, lambdas, raw nodes) and
        // Kotlin nodes (`docs/KOTLIN.md` §8) cannot yield a `char` or are left alone.
        _ => false,
    }
}

/// Whether the rules decide that `e` has the primitive type `char` (not its box).
fn is_char(cx: &Cx<'_>, e: &Expr) -> bool {
    may_be_char(e) && matches!(cx.sure_type(e), Some(JType::Prim(Prim::Char)))
}

/// Whether `t` is the primitive type `char`.
const fn is_char_type(t: &JType) -> bool {
    matches!(t, JType::Prim(Prim::Char))
}

/// The literals and switches the decisions over one body picked, by node address in the
/// tree as the decisions read it: the `int` literals that become `char` literals, and the
/// switches whose `int` labels do. The tree is not changed while the decisions run, so an
/// address names one node until [`Apply`] writes the picks.
#[derive(Default)]
struct Picks {
    lits: BTreeSet<usize>,
    switches: BTreeSet<usize>,
}

impl Picks {
    fn lit(&mut self, e: &Expr) {
        self.lits.insert(addr(e));
    }

    fn is_empty(&self) -> bool {
        self.lits.is_empty() && self.switches.is_empty()
    }
}

/// The address of node `x`, its name while the tree is borrowed unchanged.
fn addr<T>(x: &T) -> usize {
    std::ptr::from_ref(x).addr()
}

/// The decisions about `e` itself: contexts (a), (b), (d), the conditional arms and the
/// arguments of (e), and the `char[]` initialisers of (d).
fn decide_expr(cx: &Cx<'_>, e: &Expr, picks: &mut Picks) {
    if matches!(
        e.kind,
        ExprKind::Call { .. } | ExprKind::New { ctor: Some(_), .. }
    ) {
        decide_args(cx, e, picks);
        return;
    }
    match &e.kind {
        ExprKind::Binary { op, l, r } if op.is_comparison() || op.is_bitwise() => {
            beside_char(cx, l, r, picks);
        }
        ExprKind::Assign { target, op, value } if op.is_none_or(dexrs_ast::JBinOp::is_bitwise) => {
            if char_value(value).is_some() && is_char(cx, target) {
                picks.lit(value);
            }
        }
        // The other arm's type is decided once for the whole walk (the typing queries share
        // their types), so a chain of nested conditionals types each arm once.
        ExprKind::Cond { t, e: f, .. } => beside_char(cx, t, f, picks),
        ExprKind::NewArray {
            ty: JType::Array(elem),
            init: Some(elems),
            ..
        } if is_char_type(elem) => char_elems(elems, picks),
        ExprKind::ArrayLit(elems) => {
            if matches!(&e.ty, JType::Array(elem) if is_char_type(elem)) {
                char_elems(elems, picks);
            }
        }
        _ => {}
    }
}

/// Of two operands (or arms), picks the first that is an `int` literal of a `char` value
/// beside one of type `char`.
fn beside_char(cx: &Cx<'_>, a: &Expr, b: &Expr, picks: &mut Picks) {
    if char_value(a).is_some() && is_char(cx, b) {
        picks.lit(a);
    } else if char_value(b).is_some() && is_char(cx, a) {
        picks.lit(b);
    }
}

/// Picks the `int` literals of `char` values among the elements of a `char[]` initialiser.
fn char_elems(elems: &[Expr], picks: &mut Picks) {
    for x in elems {
        if char_value(x).is_some() {
            picks.lit(x);
        }
    }
}

/// The method a call or creation `e` invokes, how, its receiver, explicit type arguments
/// and arguments.
type CallParts<'e> = (
    MethodId,
    InvokeKind,
    Option<&'e Expr>,
    &'e [JType],
    &'e [Expr],
);

/// The parts of call or creation `e`; `None` for a signature-polymorphic call, a call site
/// and a creation whose constructor is unknown.
fn call_parts(e: &Expr) -> Option<CallParts<'_>> {
    match &e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            type_args,
            args,
        } => Some((*m, *kind, recv.as_deref(), type_args.as_slice(), args)),
        ExprKind::New {
            ctor: Some(c),
            args,
            ..
        } => Some((*c, InvokeKind::Direct, None, &[], args)),
        _ => None,
    }
}

/// Whether the declared parameters of `m` (no typing of the receiver or the arguments)
/// leave a position where an `int` literal of a `char` value meets a `char` parameter: a
/// method of fixed arity `args.len()` with such a position. The parameter types of
/// [`params_of`](crate::typing::Typer::params_of) are these, with type variables
/// substituted (never into a primitive), so a call this answers `false` for is no context.
fn declares_char_slot(cx: &Cx<'_>, m: MethodId, kind: InvokeKind, args: &[Expr]) -> bool {
    if !args.iter().any(|a| char_value(a).is_some()) {
        return false;
    }
    let s = cx.symbols();
    if let Some(proto) = s.get_method(m).and_then(|ms| s.get_proto(ms.proto)) {
        let has_char_match = if proto.params.len() == args.len() {
            args.iter()
                .zip(&proto.params)
                .any(|(a, &p)| char_value(a).is_some() && s.type_desc(p) == "C")
        } else {
            proto.params.iter().any(|&p| s.type_desc(p) == "C")
        };
        if !has_char_match {
            return false;
        }
    }
    let Some(sig) = cx.with_typer(|t| t.method_sig(m, kind)) else {
        return false;
    };
    !sig.varargs
        && sig.params.len() == args.len()
        && args
            .iter()
            .zip(&sig.params)
            .any(|(a, p)| char_value(a).is_some() && matches!(p, Type::Prim(Prim::Char)))
}

/// The decisions about the arguments of (e): the `int` literal arguments in `char`
/// parameters of call or creation `e` become `char` literals, all of them or none, when no
/// other overload could take the call or it still resolves to the same method.
fn decide_args(cx: &Cx<'_>, e: &Expr, picks: &mut Picks) {
    let Some((m, kind, recv, type_args, args)) = call_parts(e) else {
        return;
    };
    if !declares_char_slot(cx, m, kind, args) {
        return;
    }
    let Some((params, varargs)) = cx.with_typer(|t| {
        let r = recv.map(|r| t.call_receiver(r, m));
        t.params_of(m, kind, r.as_ref(), type_args, args)
    }) else {
        return;
    };
    if varargs || params.len() != args.len() {
        return;
    }
    let chosen: Vec<bool> = args
        .iter()
        .zip(&params)
        .map(|(a, p)| char_value(a).is_some() && p.sure && is_char_type(&p.ty))
        .collect();
    if !chosen.contains(&true) {
        return;
    }
    let searched = searched_class(cx, e);
    let keeps_method = match has_rival(cx, m, searched, args.len()) {
        Some(false) => true,
        Some(true) => {
            // The argument types after the rewrite: a chosen literal is a `char` constant,
            // every other argument keeps its type.
            let mut types = arg_types(cx, args);
            for (t, c) in types.iter_mut().zip(&chosen) {
                if *c {
                    *t = (JType::CHAR, true);
                }
            }
            resolves_to(cx, m, searched, &types)
        }
        None => false,
    };
    if keeps_method {
        for (a, c) in args.iter().zip(&chosen) {
            if *c {
                picks.lit(a);
            }
        }
    }
}

/// The decisions about statement `s` itself: the declarations of (d), the case labels of
/// (c) and, with `ret` the result type of the enclosing method (`None` inside a lambda),
/// the returns of (e).
fn decide_stmt(cx: &Cx<'_>, s: &Stmt, ret: Option<&JType>, picks: &mut Picks) {
    match s {
        Stmt::Declare {
            local,
            init: Some(init),
        } => {
            if char_value(init).is_some() && cx.local_type(*local).is_some_and(is_char_type) {
                picks.lit(init);
            }
        }
        Stmt::Return(Some(v)) => {
            if char_value(v).is_some() && ret.is_some_and(is_char_type) {
                picks.lit(v);
            }
        }
        Stmt::Switch { subject, cases } => {
            let labels = || cases.iter().flat_map(|c| c.labels.iter());
            let ints = labels().any(|l| matches!(l, CaseLabel::Lit(Literal::Int(_))));
            let fit = labels().all(|l| match l {
                CaseLabel::Lit(Literal::Int(v)) => u16::try_from(*v).is_ok(),
                _ => true,
            });
            if ints && fit && is_char(cx, subject) {
                picks.switches.insert(addr(s));
            }
        }
        _ => {}
    }
}

/// The decisions over one body (or initialiser), read-only and bottom-up, with the
/// statement decisions, which need the enclosing method's result type, beside the
/// expression ones. It runs inside [`Cx::with_shared_types`]: every typing query of the
/// walk starts from the types the earlier ones decided, so that the walk types each node
/// once however deep the code nests, and the deeper nodes are typed first.
struct Decide<'c, 'a> {
    cx: &'c Cx<'a>,
    picks: Picks,
}

impl Decide<'_, '_> {
    fn list(&mut self, stmts: &[Stmt], ret: Option<&JType>, depth: usize) {
        if depth > WALK_DEPTH {
            return;
        }
        for s in stmts {
            self.stmt(s, ret, depth);
        }
    }

    fn stmt(&mut self, s: &Stmt, ret: Option<&JType>, depth: usize) {
        if depth > WALK_DEPTH {
            return;
        }
        walk::stmt_parts(s, &mut |p| match p {
            Part::Stmts(list) => self.list(list, ret, depth + 1),
            Part::Expr(e) => self.expr(e, depth + 1),
        });
        decide_stmt(self.cx, s, ret, &mut self.picks);
    }

    fn expr(&mut self, e: &Expr, depth: usize) {
        if depth > WALK_DEPTH {
            return;
        }
        // A block lambda's statements return the lambda's function type, not the method's.
        walk::expr_parts(e, &mut |p| match p {
            Part::Expr(x) => self.expr(x, depth + 1),
            Part::Stmts(list) => self.list(list, None, depth + 1),
        });
        decide_expr(self.cx, e, &mut self.picks);
    }
}

/// Writes the picks of [`Decide`] into the tree it read, which is unchanged since: the
/// same walk, reaching the same nodes; how many literals and switches changed.
struct Apply<'p> {
    picks: &'p Picks,
    applied: usize,
}

impl Apply<'_> {
    fn list(&mut self, stmts: &mut [Stmt], depth: usize) {
        if depth > WALK_DEPTH {
            return;
        }
        for s in stmts {
            self.stmt(s, depth);
        }
    }

    fn stmt(&mut self, s: &mut Stmt, depth: usize) {
        if depth > WALK_DEPTH {
            return;
        }
        let picked = self.picks.switches.contains(&addr(s));
        walk::stmt_parts_mut(s, &mut |p| match p {
            PartMut::Stmts(list) => self.list(list, depth + 1),
            PartMut::Stmt(inner) => self.stmt(inner, depth + 1),
            PartMut::Expr(e) => self.expr(e, depth + 1),
        });
        if let (true, Stmt::Switch { cases, .. }) = (picked, s) {
            let mut any = false;
            for l in cases.iter_mut().flat_map(|c| c.labels.iter_mut()) {
                if let CaseLabel::Lit(lit) = l {
                    if let Literal::Int(v) = *lit {
                        if let Ok(c) = u16::try_from(v) {
                            *lit = Literal::Char(c);
                            any = true;
                        }
                    }
                }
            }
            self.applied += usize::from(any);
        }
    }

    fn expr(&mut self, e: &mut Expr, depth: usize) {
        if depth > WALK_DEPTH {
            return;
        }
        if self.picks.lits.contains(&addr(e)) {
            if let Some(c) = char_value(e) {
                to_char(e, c);
                self.applied += 1;
            }
            // A literal has no parts.
            return;
        }
        walk::expr_parts_mut(e, &mut |p| match p {
            PartMut::Expr(x) => self.expr(x, depth + 1),
            PartMut::Stmts(list) => self.list(list, depth + 1),
            PartMut::Stmt(s) => self.stmt(s, depth + 1),
        });
    }
}

/// Whether `e` has a shape the expression rewrites look at, without typing.
fn expr_shape(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Binary { op, l, r } if op.is_comparison() || op.is_bitwise() => {
            char_value(l).is_some() || char_value(r).is_some()
        }
        ExprKind::Assign { op, value, .. } if op.is_none_or(dexrs_ast::JBinOp::is_bitwise) => {
            char_value(value).is_some()
        }
        ExprKind::Cond { t, e: f, .. } => char_value(t).is_some() || char_value(f).is_some(),
        ExprKind::Call { args, .. } | ExprKind::New { args, .. } => {
            args.iter().any(|a| char_value(a).is_some())
        }
        ExprKind::NewArray {
            ty: JType::Array(elem),
            init: Some(elems),
            ..
        } => is_char_type(elem) && elems.iter().any(|x| char_value(x).is_some()),
        ExprKind::ArrayLit(elems) => {
            matches!(&e.ty, JType::Array(elem) if is_char_type(elem))
                && elems.iter().any(|x| char_value(x).is_some())
        }
        _ => false,
    }
}

/// Whether `s` has a shape the statement rewrites look at, without typing.
fn stmt_shape(s: &Stmt) -> bool {
    match s {
        Stmt::Declare { init: Some(v), .. } | Stmt::Return(Some(v)) => char_value(v).is_some(),
        Stmt::Switch { cases, .. } => cases
            .iter()
            .flat_map(|c| c.labels.iter())
            .any(|l| matches!(l, CaseLabel::Lit(Literal::Int(_)))),
        _ => false,
    }
}

/// Whether `stmts` holds a statement or expression of a shape the pass looks at; a
/// truncated walk answers `true`.
fn has_candidate(stmts: &[Stmt]) -> bool {
    let hit = std::cell::Cell::new(false);
    let w = walk::for_each_node(
        stmts,
        &mut |s| hit.set(hit.get() || stmt_shape(s)),
        &mut |e| hit.set(hit.get() || expr_shape(e)),
    );
    hit.get() || w.truncated
}

/// Whether `e` holds an expression of a shape the pass looks at, or a statement of a block
/// lambda in it of such a shape.
fn init_has_candidate(e: &Expr) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr_in(e, &mut |x| {
        hit = hit
            || expr_shape(x)
            || matches!(&x.kind, ExprKind::Lambda { body: dexrs_ast::LambdaBody::Block(b), .. }
                if has_candidate(b));
    });
    hit || w.truncated
}

impl Pass for CharLiterals {
    fn name(&self) -> &'static str {
        "char literals"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let a = rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
            |s| crate::expr::rewrites_synth(s) && has_candidate(&s.body.stmts),
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                let read: &[Stmt] = stmts;
                let picks = cx.with_shared_types(|| {
                    let mut d = Decide {
                        cx,
                        picks: Picks::default(),
                    };
                    d.list(read, cx.ret_type(), 0);
                    d.picks
                });
                if picks.is_empty() {
                    return false;
                }
                let mut w = Apply {
                    picks: &picks,
                    applied: 0,
                };
                w.list(stmts, 0);
                w.applied > 0
            },
        );
        let b = rewrite_inits(unit, facts, fuel, |cx, e, target| {
            let cx: &Cx<'_> = cx;
            if !init_has_candidate(e) && char_value(e).is_none() {
                return false;
            }
            let read: &Expr = e;
            let picks = cx.with_shared_types(|| {
                let mut d = Decide {
                    cx,
                    picks: Picks::default(),
                };
                d.expr(read, 0);
                // A field's initialiser is an assignment context (d); an enum constant's
                // argument is an invocation one, which `target` does not resolve: it stays.
                if matches!(cx.owner, crate::expr::cx::Owner::Field(_))
                    && target.is_some_and(is_char_type)
                    && char_value(read).is_some()
                {
                    d.picks.lit(read);
                }
                d.picks
            });
            if picks.is_empty() {
                return false;
            }
            let mut w = Apply {
                picks: &picks,
                applied: 0,
            };
            w.expr(e, 0);
            w.applied > 0
        });
        a | b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::JUnOp;

    fn int(v: i32) -> Expr {
        Expr::lit(Literal::Int(v), JType::INT)
    }

    #[test]
    fn only_int_literals_of_char_values_are_candidates() {
        assert_eq!(char_value(&int(0)), Some(0));
        assert_eq!(char_value(&int(66)), Some(66));
        assert_eq!(char_value(&int(0xFFFF)), Some(0xFFFF));
        assert_eq!(char_value(&int(-1)), None);
        assert_eq!(char_value(&int(0x1_0000)), None);
        assert_eq!(char_value(&Expr::lit(Literal::Long(66), JType::LONG)), None);
        assert_eq!(char_value(&Expr::lit(Literal::Char(66), JType::CHAR)), None);
    }

    #[test]
    fn the_rewrite_changes_the_literal_and_its_type_only() {
        let mut e = int(116);
        to_char(&mut e, 116);
        assert_eq!(e.kind, ExprKind::Lit(Literal::Char(116)));
        assert_eq!(e.ty, JType::CHAR);
    }

    #[test]
    fn promoting_operators_never_have_type_char() {
        let x = Expr::local(dexrs_ast::LocalId(0), JType::CHAR);
        let bin = Expr::synth(
            ExprKind::Binary {
                op: dexrs_ast::JBinOp::Add,
                l: Box::new(x.clone()),
                r: Box::new(int(1)),
            },
            JType::INT,
        );
        assert!(!may_be_char(&bin));
        let neg = Expr::synth(
            ExprKind::Unary {
                op: JUnOp::Neg,
                e: Box::new(x.clone()),
            },
            JType::INT,
        );
        assert!(!may_be_char(&neg));
        let inc = Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(x.clone()),
            },
            JType::CHAR,
        );
        assert!(may_be_char(&inc), "`c++` has type char");
        assert!(may_be_char(&x));
        assert!(!may_be_char(&int(66)));
        assert!(may_be_char(&Expr::lit(Literal::Char(66), JType::CHAR)));
    }

    #[test]
    fn shapes_need_an_int_literal_of_a_char_value() {
        let x = Expr::local(dexrs_ast::LocalId(0), JType::CHAR);
        let cmp = |r: Expr| {
            Expr::synth(
                ExprKind::Binary {
                    op: dexrs_ast::JBinOp::Eq,
                    l: Box::new(x.clone()),
                    r: Box::new(r),
                },
                JType::BOOLEAN,
            )
        };
        assert!(expr_shape(&cmp(int(66))));
        assert!(!expr_shape(&cmp(int(-1))));
        let add = Expr::synth(
            ExprKind::Binary {
                op: dexrs_ast::JBinOp::Add,
                l: Box::new(x.clone()),
                r: Box::new(int(1)),
            },
            JType::INT,
        );
        assert!(!expr_shape(&add), "arithmetic stays numeric");
        let plus_eq = Expr::synth(
            ExprKind::Assign {
                target: Box::new(x.clone()),
                op: Some(dexrs_ast::JBinOp::Add),
                value: Box::new(int(1)),
            },
            JType::CHAR,
        );
        assert!(!expr_shape(&plus_eq), "`+=` stays numeric");
        let xor_eq = Expr::synth(
            ExprKind::Assign {
                target: Box::new(x),
                op: Some(dexrs_ast::JBinOp::Xor),
                value: Box::new(int(116)),
            },
            JType::CHAR,
        );
        assert!(expr_shape(&xor_eq));
    }
}
