//! The constant locals pass (`docs/DECOMPILE.md` §8.1): a local assigned exactly once, from a
//! literal, whose every read sees that assignment, is replaced by the literal at each read
//! and its declaration removed. `boolean bool1 = true; this.a = bool1; this.b = bool1;`
//! becomes `this.a = true; this.b = true;`.
//!
//! # Conditions
//!
//! - The local is a variable of this code (not a parameter or a capture) whose name dex-rs
//!   generates (no hint, or one a name provider proposed); a name from debug info is the
//!   programmer's and stays.
//! - Its one write is a statement of some statement list, `T x = lit;` or `x = lit;` (with
//!   its declaration elsewhere), and every read lies in the statements after it in that
//!   list: each read then sees that assignment, and none lies before it on any path
//!   (definite assignment). No local or anonymous class declared in the body captures it,
//!   and no `try (x)` names it.
//! - The literal (a primitive, `String` or class literal, or `null`) keeps the local's type
//!   at every read: it is converted as the declaration's assignment converts it (`5L` for a
//!   `long`, `(byte) 5`, `(char) 65`, a `float` rounded as Java rounds it), and a `String`
//!   or class literal is inlined only into a local of exactly its type. With the same type
//!   at every read, overload resolution and typing choose what they chose. `null` has the
//!   null type instead: it is inlined bare only where the slot's type is a reference type
//!   and nothing resolves against it (a declaration's or an assignment's value, a method's
//!   `return`, an operand of `==` or `!=` against a reference), and as `(T) null`, `T` the
//!   local's type, everywhere else (arguments, receivers, conditional branches).
//! - A literal is a constant expression and a non-`final` local is not (JLS §15.29). Where
//!   that changes the meaning the local stays: a branch of a conditional expression that
//!   reads the local and would become a constant expression of type `int` (the local
//!   itself, `c + 1` over a `char` local, a nested `z ? 1 : 0` over a `boolean` one), or of
//!   a type the rules cannot decide, while the other branch is a `byte`, `short` or `char`
//!   (or a box of one), or unknown (JLS §15.25 would retype the conditional); a `String`
//!   concatenation whose operands would all be constants (javac folds and interns it, so
//!   `==` on the result would change); a `while`, `do` or `for` condition that would become
//!   a constant (JLS §14.22: `while (false)` makes its body unreachable, and `while (true)`
//!   or `do { .. } while (true)` without a `break` the statement after it, a compile error);
//!   an `if` condition inside a loop that would become a constant, since the loop conditions
//!   pass may make it the loop's condition (`while (true) { if (c) break; .. }` becomes
//!   `while (!c) { .. }`; the `if` need not lead the body yet, as a declaration before it
//!   may be one this pass removes).
//!
//! Each rewrite removes a declaration and turns reads into literals, so the pass terminates.
//! The table entry of the removed local stays (ids are not renumbered); nothing names it.

use std::collections::BTreeSet;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, JBinOp, JType, LambdaBody, Literal, LocalDecl, LocalId, LocalRole,
    MemberAst, NameHint, Stmt, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::{ClassId, Prim};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::expr::util::{cast, mentions};
use crate::facts::UnitFacts;
use crate::typing::same_type;
use crate::walk::{self, LocalUses, Part, PartMut};

/// Locals assigned once from a literal, inlined at their reads.
pub(crate) struct ConstantLocals;

/// The local and literal of a write `T x = lit;` or `x = lit;`.
fn literal_write(s: &Stmt) -> Option<(LocalId, &Expr)> {
    let (l, v) = match s {
        Stmt::Declare {
            local,
            init: Some(v),
        } => (*local, v),
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => (walk::as_local(target)?, &**value),
        _ => return None,
    };
    matches!(v.kind, ExprKind::Lit(_) | ExprKind::ClassLit(_)).then_some((l, v))
}

/// Whether the name of `d` is one dex-rs makes (no hint, or a provider's proposal), not the
/// program's.
fn generated_name(d: &LocalDecl) -> bool {
    !matches!(d.name_hint, Some(NameHint::Dex(_)))
}

/// The value of an integral constant of the `int` family or `long`.
const fn integral_value(l: &Literal) -> Option<i64> {
    Some(match *l {
        Literal::Byte(v) => v as i64,
        Literal::Short(v) => v as i64,
        Literal::Char(v) => v as i64,
        Literal::Int(v) => v as i64,
        Literal::Long(v) => v,
        _ => return None,
    })
}

/// Literal `l` converted to primitive `p` as the assignment `p x = l;` converts it (JLS
/// §5.2: identity, widening, or the narrowing of an `int`-family constant to `byte`,
/// `short` or `char` when it is representable); `None` when that assignment is not one.
#[allow(
    clippy::cast_precision_loss,
    reason = "Java's widening of an integral constant to float or double rounds to nearest, as `as` does"
)]
fn convert_prim(l: &Literal, p: Prim) -> Option<Literal> {
    let int_family = !matches!(l, Literal::Long(_)) && integral_value(l).is_some();
    let v = integral_value(l);
    Some(match p {
        Prim::Boolean => match l {
            Literal::Bool(b) => Literal::Bool(*b),
            _ => return None,
        },
        Prim::Byte if int_family => Literal::Byte(i8::try_from(v?).ok()?),
        Prim::Short if int_family => Literal::Short(i16::try_from(v?).ok()?),
        Prim::Char if int_family => Literal::Char(u16::try_from(v?).ok()?),
        Prim::Int if int_family => Literal::Int(i32::try_from(v?).ok()?),
        Prim::Long => Literal::Long(v?),
        Prim::Float => match l {
            Literal::Float(bits) => Literal::Float(*bits),
            _ => Literal::float(v? as f32),
        },
        Prim::Double => match l {
            Literal::Double(bits) => Literal::Double(*bits),
            Literal::Float(bits) => Literal::double(f64::from(f32::from_bits(*bits))),
            _ => Literal::double(v? as f64),
        },
        _ => return None,
    })
}

/// What a read of the local becomes.
#[derive(Clone, Debug)]
enum Value {
    /// A literal (or class literal) of exactly the local's type.
    Exact(Expr),
    /// `null`: bare where the slot allows it, else `(T) null`.
    Null(JType),
}

/// How a read's position constrains its replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// Anywhere: a `null` prints cast to the local's type.
    Plain,
    /// A slot of reference type where nothing resolves against the value: `null` bare.
    NullOk,
    /// An operand of a `String` concatenation (not its root).
    InConcat,
}

/// One inlining: the local, its value and the code's local table.
struct Subst<'c, 'a> {
    cx: &'c Cx<'a>,
    local: LocalId,
    value: Value,
}

/// Why an inlining is refused.
#[derive(Clone, Copy, Debug)]
struct Refused;

impl Subst<'_, '_> {
    /// The expression that replaces a read in `slot`.
    fn replacement(&self, slot: Slot) -> Expr {
        match &self.value {
            Value::Exact(e) => e.clone(),
            Value::Null(t) => {
                let null = walk::null_of(t.clone());
                if slot == Slot::NullOk {
                    null
                } else {
                    cast(t.clone(), null)
                }
            }
        }
    }

    /// Whether `e` (with the local read as its literal) may be a constant expression: built
    /// of non-null literals, the local, `final` locals, static fields (constant variables
    /// perhaps), and operators and primitive or `String` casts over those (JLS §15.29).
    fn maybe_constant(&self, e: &Expr, depth: usize) -> bool {
        if depth > walk::WALK_DEPTH {
            return true;
        }
        let d = depth + 1;
        match &e.kind {
            ExprKind::Lit(l) => *l != Literal::Null,
            ExprKind::Local(x) => {
                *x == self.local || self.cx.locals.get(x.index()).is_some_and(|l| l.is_final)
            }
            ExprKind::Field { obj, .. } => obj.is_none(),
            ExprKind::ExternField { .. } => true,
            ExprKind::Unary { op, e: x } => !op.is_increment() && self.maybe_constant(x, d),
            ExprKind::Binary { l, r, .. } => self.maybe_constant(l, d) && self.maybe_constant(r, d),
            ExprKind::Cond { c, t, e: f } => {
                self.maybe_constant(c, d) && self.maybe_constant(t, d) && self.maybe_constant(f, d)
            }
            ExprKind::Cast { ty, e: x } => {
                (ty.is_primitive() || self.cx.is_string(ty)) && self.maybe_constant(x, d)
            }
            _ => false,
        }
    }

    /// Whether a branch of a conditional expression whose other branch is `other` may take
    /// an `int` constant without the conditional changing type (JLS §15.25).
    fn int_branch_ok(&self, other: &Expr) -> bool {
        let t = self.cx.typed(other);
        t.sure
            && !matches!(
                self.cx.unboxed(&t.ty),
                Some(Prim::Byte | Prim::Short | Prim::Char)
            )
    }

    /// Whether `branch`, a branch of a conditional expression whose other branch is
    /// `other`, would make the conditional change type once the local reads as its literal:
    /// it reads the local, may then be a constant expression of type `int` (whatever the
    /// local's type: `c + 1` over a `char`, `z ? 1 : 0` over a `boolean`, a nested
    /// conditional), and `other` is a `byte`, `short` or `char`, a box of one, or of a type
    /// the rules cannot decide (JLS §15.25 types the conditional by the narrower type).
    fn retypes_cond(&self, branch: &Expr, other: &Expr, depth: usize) -> bool {
        if !mentions(branch, self.local) || !self.maybe_constant(branch, depth) {
            return false;
        }
        let t = self.cx.typed(branch);
        (!t.sure || t.ty == JType::INT) && !self.int_branch_ok(other)
    }

    /// Whether statement `s` (inside a loop when `in_loop`) has a condition that reads the
    /// local and would become a constant expression, where that is a compile error or may
    /// become one (JLS §14.22): a `while`, `do` or `for` condition (`while (false)` makes the
    /// body unreachable, `do { .. } while (true)` without a `break` the statement after it),
    /// or an `if` condition inside a loop, which the loop conditions pass may make the
    /// loop's condition (`while (true) { if (c) break; .. }` becomes `while (!c) { .. }`).
    fn constant_condition(&self, s: &Stmt, in_loop: bool, depth: usize) -> bool {
        let cond = match s {
            Stmt::While { cond, .. }
            | Stmt::DoWhile { cond, .. }
            | Stmt::For {
                cond: Some(cond), ..
            } => cond,
            Stmt::If { cond, .. } if in_loop => cond,
            _ => return false,
        };
        mentions(cond, self.local) && self.maybe_constant(cond, depth)
    }

    /// Whether the slot of a value assigned to a variable of type `t` takes a bare `null`.
    fn null_ok_for(t: Option<&JType>) -> Slot {
        if t.is_some_and(JType::is_reference) {
            Slot::NullOk
        } else {
            Slot::Plain
        }
    }

    /// Replaces the reads in `e`, which sits in `slot`.
    fn expr(&self, e: &mut Expr, slot: Slot, depth: usize) -> Result<(), Refused> {
        if depth > walk::WALK_DEPTH {
            return Err(Refused);
        }
        if walk::as_local(e) == Some(self.local) {
            walk::replace_expr(e, self.replacement(slot));
            return Ok(());
        }
        if !mentions(e, self.local) {
            return Ok(());
        }
        let d = depth + 1;
        // A concatenation (or a sum whose type the rules cannot decide, treated as one):
        // its root must keep an operand that is not a constant.
        let concat = matches!(
            e.kind,
            ExprKind::Binary {
                op: JBinOp::Add,
                ..
            }
        ) && {
            let t = self.cx.typed(e);
            !t.sure || self.cx.is_string(&t.ty)
        };
        if concat && slot != Slot::InConcat && self.maybe_constant(e, d) {
            return Err(Refused);
        }
        match &mut e.kind {
            ExprKind::Cond { c, t, e: f } => {
                if self.retypes_cond(t, f, d) || self.retypes_cond(f, t, d) {
                    return Err(Refused);
                }
                self.expr(c, Slot::Plain, d)?;
                self.expr(t, Slot::Plain, d)?;
                self.expr(f, Slot::Plain, d)
            }
            ExprKind::Binary {
                op: JBinOp::Eq | JBinOp::Ne,
                l,
                r,
            } => {
                let ls = Self::null_ok_for(self.cx.sure_type(r).as_ref());
                let rs = Self::null_ok_for(self.cx.sure_type(l).as_ref());
                self.expr(l, ls, d)?;
                self.expr(r, rs, d)
            }
            ExprKind::Binary {
                op: JBinOp::Add,
                l,
                r,
            } => {
                let inner = if concat { Slot::InConcat } else { Slot::Plain };
                self.expr(l, inner, d)?;
                self.expr(r, inner, d)
            }
            ExprKind::Assign { target, op, value } => {
                let vs = if op.is_none() {
                    Self::null_ok_for(self.cx.sure_type(target).as_ref())
                } else {
                    Slot::Plain
                };
                self.expr(target, Slot::Plain, d)?;
                self.expr(value, vs, d)
            }
            ExprKind::Lambda {
                body: LambdaBody::Block(stmts),
                ..
            } => self.stmts(stmts, true, false, d),
            ExprKind::KLambda(kl) => {
                self.stmts(&mut kl.body.stmts, true, false, d)?;
                if let Some(v) = &mut kl.body.value {
                    self.expr(v, Slot::Plain, d)?;
                }
                Ok(())
            }
            _ => {
                let mut r = Ok(());
                walk::expr_parts_mut(e, &mut |p| {
                    if r.is_err() {
                        return;
                    }
                    r = match p {
                        PartMut::Expr(x) => self.expr(x, Slot::Plain, d),
                        PartMut::Stmts(inner) => self.stmts(inner, true, true, d),
                        PartMut::Stmt(inner) => {
                            self.stmts(std::slice::from_mut(inner), true, true, d)
                        }
                    };
                });
                r
            }
        }
    }

    /// Replaces the reads in the statements of `list`; `in_lambda` when they belong to a
    /// lambda's block body (whose `return` is the lambda's), `in_loop` when they lie inside
    /// a loop of that code.
    fn stmts(
        &self,
        list: &mut [Stmt],
        in_lambda: bool,
        in_loop: bool,
        depth: usize,
    ) -> Result<(), Refused> {
        if depth > walk::WALK_DEPTH {
            return Err(Refused);
        }
        let d = depth + 1;
        for s in list.iter_mut() {
            if self.constant_condition(s, in_loop, d) {
                return Err(Refused);
            }
            let inner_loop = in_loop || is_loop(s);
            match s {
                Stmt::Declare {
                    local,
                    init: Some(e),
                } => {
                    let slot = Self::null_ok_for(self.cx.local_type(*local));
                    self.expr(e, slot, d)?;
                }
                Stmt::Return(Some(e)) => {
                    let slot = if in_lambda {
                        Slot::Plain
                    } else {
                        Self::null_ok_for(self.cx.ret_type())
                    };
                    self.expr(e, slot, d)?;
                }
                Stmt::Try { resources, .. }
                    if resources
                        .iter()
                        .any(|r| r.init.is_none() && r.local == self.local) =>
                {
                    return Err(Refused);
                }
                _ => {}
            }
            if matches!(s, Stmt::Declare { .. } | Stmt::Return(_)) {
                continue;
            }
            let mut r = Ok(());
            walk::stmt_parts_mut(s, &mut |p| {
                if r.is_err() {
                    return;
                }
                r = match p {
                    PartMut::Expr(e) => self.expr(e, Slot::Plain, d),
                    PartMut::Stmts(inner) => self.stmts(inner, in_lambda, inner_loop, d),
                    PartMut::Stmt(inner) => {
                        self.stmts(std::slice::from_mut(inner), in_lambda, inner_loop, d)
                    }
                };
            });
            r?;
        }
        Ok(())
    }
}

/// Whether a local or anonymous class `id` of the unit captures local `l` of the code it is
/// declared in.
fn captures(class: &ClassAst, l: LocalId) -> bool {
    let hit = |locals: &[LocalDecl]| {
        locals
            .iter()
            .any(|d| matches!(d.role, LocalRole::Captured(x) if x == l))
    };
    class.members.iter().any(|m| match m {
        MemberAst::Method(x) => hit(&x.body.locals),
        MemberAst::Synth(x) => hit(&x.body.locals),
        MemberAst::Field(x) => hit(&x.locals),
        MemberAst::Class(_) => false,
    }) || class.enum_constants.iter().any(|k| hit(&k.locals))
        || class
            .named_enum_constants
            .iter()
            .any(|(_, k)| hit(&k.locals))
}

/// The local and anonymous classes `stmts` declares, and whether the walk saw everything.
fn declared_classes(stmts: &[Stmt]) -> (BTreeSet<ClassId>, bool) {
    let out = std::cell::RefCell::new(BTreeSet::new());
    let w = walk::for_each_node(
        stmts,
        &mut |s| {
            if let Stmt::LocalClass(c) = s {
                out.borrow_mut().insert(*c);
            }
        },
        &mut |e| {
            if let ExprKind::New { body: Some(c), .. } = &e.kind {
                out.borrow_mut().insert(*c);
            }
        },
    );
    (out.into_inner(), !w.truncated)
}

/// The uses of every local of the code whose statements are `stmts` and whose table is the
/// context's, and whether the walk saw everything.
fn uses_of(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>) -> (Vec<LocalUses>, bool) {
    let body = dexrs_ast::Body {
        stmts: std::mem::take(stmts),
        locals: std::mem::take(&mut cx.locals),
    };
    let (uses, w) = walk::local_uses(&body);
    *stmts = body.stmts;
    cx.locals = body.locals;
    (uses, !w.truncated)
}

/// What a read of `l` becomes, from its write's literal `lit` and its declared type; `None`
/// when the literal cannot keep the local's type.
fn value_of(cx: &Cx<'_>, l: LocalId, lit: &Expr) -> Option<Value> {
    let ty = cx.local_type(l)?.clone();
    match (&lit.kind, &ty) {
        (ExprKind::Lit(Literal::Null), t) if t.is_reference() => Some(Value::Null(ty)),
        (ExprKind::Lit(v), JType::Prim(p)) => {
            let c = convert_prim(v, *p)?;
            Some(Value::Exact(Expr::lit(c, ty)))
        }
        (ExprKind::Lit(Literal::Str(_)) | ExprKind::ClassLit(_), t) => {
            let typed = cx.typed(lit);
            (typed.sure && same_type(&typed.ty, t))
                .then(|| Value::Exact(Expr::new(lit.kind.clone(), typed.ty, None)))
        }
        _ => None,
    }
}

/// The locals the pass may inline in this code: generated-name variables written once, not
/// captured by a class the code declares.
fn candidates(cx: &Cx<'_>, stmts: &[Stmt], uses: &[LocalUses]) -> BTreeSet<LocalId> {
    let mut out: BTreeSet<LocalId> = BTreeSet::new();
    for (i, d) in cx.locals.iter().enumerate() {
        let Some(u) = uses.get(i) else {
            continue;
        };
        if d.role == LocalRole::Var && generated_name(d) && u.writes == 1 {
            if let Some(l) = LocalId::from_index(i) {
                out.insert(l);
            }
        }
    }
    if out.is_empty() {
        return out;
    }
    let (classes, complete) = declared_classes(stmts);
    if !complete {
        return BTreeSet::new();
    }
    for c in classes {
        if let Some(class) = cx.unit.class(c) {
            out.retain(|l| !captures(class, *l));
        }
    }
    out
}

/// Whether `s` is a loop statement.
const fn is_loop(s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::ForIn { .. }
    )
}

/// The locals whose literal write ([`literal_write`]) lies inside a loop of the code whose
/// statements are `stmts` (a block lambda's body is its own code, inside no loop of it);
/// `None` when the walk was cut short.
fn written_in_loops(stmts: &[Stmt]) -> Option<BTreeSet<LocalId>> {
    let mut out = BTreeSet::new();
    loop_writes_list(stmts, false, 0, &mut out).then_some(out)
}

/// [`written_in_loops`] over `stmts`, which lie inside a loop when `in_loop`; whether the
/// walk saw everything.
fn loop_writes_list(
    stmts: &[Stmt],
    in_loop: bool,
    depth: usize,
    out: &mut BTreeSet<LocalId>,
) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    let mut complete = true;
    for s in stmts {
        if in_loop {
            if let Some((l, _)) = literal_write(s) {
                out.insert(l);
            }
        }
        let inner = in_loop || is_loop(s);
        walk::stmt_parts(s, &mut |p| {
            complete &= match p {
                Part::Stmts(list) => loop_writes_list(list, inner, depth + 1, out),
                Part::Expr(e) => loop_writes_expr(e, in_loop, depth + 1, out),
            };
        });
    }
    complete
}

/// [`written_in_loops`] over `e` (lambdas start a fresh scope; Kotlin block expressions keep
/// `in_loop`); whether the walk saw everything.
fn loop_writes_expr(e: &Expr, in_loop: bool, depth: usize, out: &mut BTreeSet<LocalId>) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    let inner_loop = if matches!(e.kind, ExprKind::Lambda { .. } | ExprKind::KLambda(_)) {
        false
    } else {
        in_loop
    };
    let mut complete = true;
    walk::expr_parts(e, &mut |p| {
        complete &= match p {
            Part::Expr(x) => loop_writes_expr(x, inner_loop, depth + 1, out),
            Part::Stmts(list) => loop_writes_list(list, inner_loop, depth + 1, out),
        };
    });
    complete
}

/// Inlines the candidates whose write is a statement of `list`; returns the locals inlined.
/// `looped` are the locals whose write lies inside a loop.
fn inline_in_list(
    cx: &Cx<'_>,
    list: &mut Vec<Stmt>,
    cands: &BTreeSet<LocalId>,
    looped: &BTreeSet<LocalId>,
    uses: &[LocalUses],
    done: &mut BTreeSet<LocalId>,
) -> bool {
    let mut changed = false;
    let mut k = 0;
    while k < list.len() {
        let Some((l, lit)) = list.get(k).and_then(literal_write) else {
            k += 1;
            continue;
        };
        if !cands.contains(&l) || done.contains(&l) {
            k += 1;
            continue;
        }
        let Some(value) = value_of(cx, l, lit) else {
            k += 1;
            continue;
        };
        let reads = uses.get(l.index()).map_or(0, |u| u.reads);
        let tail = list.get(k + 1..).unwrap_or(&[]);
        // Every read lies after the write, in this list.
        let mut seen: u32 = 0;
        let w = walk::for_each_expr(tail, &mut |x| {
            if walk::as_local(x) == Some(l) {
                seen = seen.saturating_add(1);
            }
        });
        if !cx.charge(w.nodes as u64) || w.truncated || seen != reads {
            k += 1;
            continue;
        }
        let s = Subst {
            cx,
            local: l,
            value,
        };
        let mut rewritten: Vec<Stmt> = tail.to_vec();
        if s.stmts(&mut rewritten, false, looped.contains(&l), 0)
            .is_err()
        {
            k += 1;
            continue;
        }
        list.truncate(k);
        list.extend(rewritten);
        done.insert(l);
        changed = true;
        // The statement now at `k` is the one after the write.
    }
    changed
}

/// Removes the declarations without initialiser of `locals` (whose write was an assignment
/// that the inlining removed).
fn drop_declarations(stmts: &mut Vec<Stmt>, locals: &BTreeSet<LocalId>) -> bool {
    walk::rewrite_stmt_lists(stmts, |list| {
        let before = list.len();
        list.retain(
            |s| !matches!(s, Stmt::Declare { local, init: None } if locals.contains(local)),
        );
        list.len() != before
    })
    .changed
}

/// Whether `stmts` holds a statement writing a literal into a local.
fn has_candidate(stmts: &[Stmt]) -> bool {
    !walk::find_stmts(stmts, |s| literal_write(s).is_some())
        .items
        .is_empty()
}

impl Pass for ConstantLocals {
    fn name(&self) -> &'static str {
        "constant locals"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
            |s| crate::expr::rewrites_synth(s) && has_candidate(&s.body.stmts),
            |cx, stmts| {
                let (uses, complete) = uses_of(cx, stmts);
                if !complete {
                    return false;
                }
                let cx: &Cx<'_> = cx;
                let cands = candidates(cx, stmts, &uses);
                if cands.is_empty() {
                    return false;
                }
                let Some(looped) = written_in_loops(stmts) else {
                    return false;
                };
                let mut done: BTreeSet<LocalId> = BTreeSet::new();
                let r = walk::rewrite_stmt_lists(stmts, |list| {
                    inline_in_list(cx, list, &cands, &looped, &uses, &mut done)
                });
                if done.is_empty() {
                    return false;
                }
                drop_declarations(stmts, &done);
                r.changed
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::convert_prim;
    use dexrs_ast::Literal;
    use dexrs_model::Prim;

    #[test]
    fn literals_convert_as_assignment_converts() {
        assert_eq!(
            convert_prim(&Literal::Int(5), Prim::Long),
            Some(Literal::Long(5))
        );
        assert_eq!(
            convert_prim(&Literal::Int(5), Prim::Byte),
            Some(Literal::Byte(5))
        );
        assert_eq!(convert_prim(&Literal::Int(300), Prim::Byte), None);
        assert_eq!(
            convert_prim(&Literal::Int(65), Prim::Char),
            Some(Literal::Char(65))
        );
        assert_eq!(convert_prim(&Literal::Int(-1), Prim::Char), None);
        // No narrowing from `long` in an assignment.
        assert_eq!(convert_prim(&Literal::Long(5), Prim::Int), None);
        // Java rounds `int` to `float` to the nearest value, as Rust does.
        assert_eq!(
            convert_prim(&Literal::Int(16_777_217), Prim::Float),
            Some(Literal::float(16_777_216.0))
        );
        assert_eq!(
            convert_prim(&Literal::float(0.1), Prim::Double),
            Some(Literal::double(f64::from(0.1f32)))
        );
        assert_eq!(convert_prim(&Literal::Int(1), Prim::Boolean), None);
        assert_eq!(
            convert_prim(&Literal::Bool(true), Prim::Boolean),
            Some(Literal::Bool(true))
        );
    }

    #[test]
    fn written_in_loops_sees_for_in_and_kotlin_blocks() {
        use super::{Expr, ExprKind, JType, LocalId, Stmt, written_in_loops};
        use dexrs_ast::KBlock;

        let assign_x = Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::local(LocalId(0), JType::INT)),
                op: None,
                value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
            },
            JType::INT,
        ));
        let assign_y = Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::local(LocalId(1), JType::INT)),
                op: None,
                value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
            },
            JType::INT,
        ));
        let stmts = vec![Stmt::ForIn {
            var: LocalId(2),
            range: Expr::lit(Literal::Int(10), JType::INT),
            body: vec![
                assign_x,
                Stmt::Expr(Expr::synth(
                    ExprKind::Run(Box::new(KBlock {
                        stmts: vec![assign_y],
                        value: None,
                    })),
                    JType::VOID,
                )),
            ],
            label: None,
        }];
        let looped = written_in_loops(&stmts).expect("complete");
        assert!(looped.contains(&LocalId(0)));
        assert!(looped.contains(&LocalId(1)));
    }
}
