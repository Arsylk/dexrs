//! The dead checked catches pass (`docs/DECOMPILE.md` §8.1): a catch clause for a checked
//! exception class that no statement of its try body can throw goes, with its handler and
//! the `if (false) { throw (X) null; }` statement legalise would add for it.
//!
//! dexrs prints a catch whose try body cannot throw the caught checked type with such a
//! statement so that javac accepts it (legalise's catch clause): obfuscators cover every
//! instruction with a handler of a checked class (the `InvocationTargetException` of `AliCrackme_1`
//! around array stores and arithmetic), which prints as one guarded `try` per instruction.
//!
//! # What may throw the caught type
//!
//! The caught type `C` must be a checked exception class, decided on the program's and the
//! class set's hierarchy ([`checked_class`]): its superclass chain is known up to
//! `java.lang.Throwable`, holds neither `RuntimeException` nor `Error`, and `C` is no
//! superclass of either (`Throwable`, `Exception`). No instance of an unchecked class can then
//! be an instance of `C` (classes form a tree). The try body may throw an instance of `C`
//! ([`Throws::may_throw`]) when it holds:
//!
//! - an invocation of a method or constructor (a call can throw any `Throwable` at run time,
//!   whatever it declares: Kotlin, sneaky throws, another library version), a lambda or
//!   method reference (which may run a constructor), a raw node, an explicit constructor
//!   call;
//! - an implicit invocation: a string concatenation (or `+=`) with an operand whose type is
//!   not primitive, `String`, a box, an array or `null` (its `toString()` runs), a for-each
//!   over anything but an array (`iterator()`), a `try` with resources (`close()`), an
//!   `assert` whose message is not primitive or a `String` (`AssertionError(Object)` calls
//!   its `toString()`);
//! - a `throw` whose operand may be an instance of `C`: its decided type is a class related
//!   to `C` (a subclass or a superclass), or not decided. `throw null` throws a
//!   `NullPointerException`, and so does `throw (T) null`, but javac counts the second as
//!   throwing `T`, the operand's static type (JLS §11.2.2): without the clause it would be an
//!   unreported checked exception, so it counts as a throw of `T` like any other. Legalise's
//!   `if (false) { throw (T) null; }` at the top of the try body, for a `T` of one of the
//!   statement's own checked clauses, is the exception: it goes with its clause, and while
//!   its clause stays it is that clause's;
//! - anything the walk could not see whole.
//!
//! Every other statement throws only unchecked exceptions: field and array accesses,
//! arithmetic, casts, array creation, monitors, and class initialisation, which wraps what a
//! static initialiser throws in `ExceptionInInitializerError`. Unboxing calls the `final`
//! methods of the box classes, which throw nothing checked.
//!
//! # The rewrite
//!
//! A clause whose types are all such dead types goes: an exception that reaches the try
//! statement is not an instance of them, so the first clause that catches it is the same
//! without them; and nothing the body throws in javac's eyes was caught by them, so the
//! code still compiles. When no clause and no `finally` remain the try statement becomes its
//! body: spliced into the enclosing list when its top-level declarations may take the rest
//! of the list as their scope ([`Upcoming`]), a block otherwise (and always in a `switch`
//! case group, whose declarations' scope runs on into the next groups). A spliced body may
//! then end the life of a declaration the structurer put before the try only to share it
//! with code after it: the declarations directly before the try ([`join_declarations`])
//! move to their first assignment when that is a statement of the body. The try's own
//! statements are not moved or copied, so the evaluation order stays; removing a handler
//! only removes paths no execution takes. Each rewrite removes a catch clause.
//!
//! [`Upcoming`]: crate::tidy::util::Upcoming

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{CatchClause, Expr, ExprKind, JBinOp, JType, Literal, LocalId, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{ChainEnd, Program, TypeId};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::util::{
    ListAt, ListKind, Upcoming, declares_at_top, remove_sorted, rewrite_lists,
};
use crate::walk::{self, Part, WALK_DEPTH};

/// The longest superclass chain the hierarchy queries follow.
const MAX_CHAIN: usize = 64;

/// A catch clause for a checked class its try body cannot throw, removed.
pub(crate) struct DeadCatches;

impl Pass for DeadCatches {
    fn name(&self) -> &'static str {
        "dead checked catches"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_try(&m.body.stmts),
            |s| has_try(&s.body.stmts),
            |cx, stmts| {
                let opaque = opaque_locals(stmts);
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    tidy_list(cx, list, at, opaque)
                })
                .0
            },
        )
    }
}

/// Whether `stmts` hold a try statement with a catch clause and no resources.
fn has_try(stmts: &[Stmt]) -> bool {
    crate::tidy::util::any_stmt(
        stmts,
        |s| matches!(s, Stmt::Try { resources, catches, .. } if resources.is_empty() && !catches.is_empty()),
    )
}

/// Whether the uses of the body's locals cannot all be seen: a local or anonymous class
/// (whose methods read the locals they capture through their own tables, which the walks do
/// not reach) or a walk cut short. Declarations then never move to a narrower scope.
pub(crate) fn opaque_locals(stmts: &[Stmt]) -> bool {
    let hit = std::cell::Cell::new(false);
    let w = walk::for_each_node(
        stmts,
        &mut |s| hit.set(hit.get() || matches!(s, Stmt::LocalClass(_))),
        &mut |e| hit.set(hit.get() || matches!(e.kind, ExprKind::New { body: Some(_), .. })),
    );
    hit.get() || w.truncated
}

// ---------------------------------------------------------------------------------------
// The hierarchy

/// `ty` followed by its superclasses up to the root, `None` when the chain is not known to
/// the end (a type neither the program nor the class set defines, a cycle, or a chain longer
/// than [`MAX_CHAIN`]).
pub(crate) fn chain(program: &Program<'_>, ty: TypeId) -> Option<Vec<TypeId>> {
    let mut out = vec![ty];
    let mut it = program.superclass_chain(ty);
    for t in it.by_ref() {
        if out.len() >= MAX_CHAIN {
            return None;
        }
        out.push(t);
    }
    (it.end() == Some(ChainEnd::Root)).then_some(out)
}

/// Whether `ty` is a checked exception class: a subclass of `java.lang.Throwable` whose
/// superclass chain, known to the root, holds neither `java.lang.RuntimeException` nor
/// `java.lang.Error`, and that is no superclass of either (`Throwable`, `Exception`). No
/// instance of an unchecked class is then an instance of `ty`. `false` whenever the
/// hierarchy does not decide it.
pub(crate) fn checked_class(cx: &Cx<'_>, ty: TypeId) -> bool {
    let program = cx.program();
    let known = cx.facts.plan.known();
    let throwable = program.throwable_type();
    let (Some(runtime), Some(error)) = (known.runtime_exception, known.error) else {
        return false;
    };
    let Some(own) = chain(program, ty) else {
        return false;
    };
    if ty == throwable || !own.contains(&throwable) {
        return false;
    }
    if own.contains(&runtime) || own.contains(&error) {
        return false;
    }
    // `ty` must not be a superclass of an unchecked root (`Exception`, `Throwable`).
    [runtime, error]
        .into_iter()
        .all(|u| chain(program, u).is_some_and(|c| !c.contains(&ty) && c.contains(&throwable)))
}

/// Whether an instance of the class `t` may be an instance of the class `c`: one is a
/// subclass of the other, or the hierarchy does not decide it.
fn related(program: &Program<'_>, t: TypeId, c: TypeId) -> bool {
    let throwable = program.throwable_type();
    let (Some(tc), Some(cc)) = (chain(program, t), chain(program, c)) else {
        return true;
    };
    // `t` must be a class: only a subclass of `Throwable` is decided here (an interface's
    // chain is `Object`'s).
    if !tc.contains(&throwable) {
        return true;
    }
    tc.contains(&c) || cc.contains(&t)
}

// ---------------------------------------------------------------------------------------
// The classifier

/// Whether code may throw an instance of one of a set of checked exception classes.
pub(crate) struct Throws<'c, 'a> {
    cx: &'c Cx<'a>,
    caught: &'c [TypeId],
    /// The statements and expressions looked at, charged to the fuel by the caller.
    pub(crate) work: u64,
}

impl<'c, 'a> Throws<'c, 'a> {
    /// The classifier for the classes `caught`, each a checked exception class
    /// ([`checked_class`]).
    pub(crate) const fn new(cx: &'c Cx<'a>, caught: &'c [TypeId]) -> Self {
        Self {
            cx,
            caught,
            work: 0,
        }
    }

    /// Whether some statement of `stmts` may throw an instance of one of the caught
    /// classes; `true` whenever that is not decided.
    pub(crate) fn may_throw(&mut self, stmts: &[Stmt]) -> bool {
        self.list(stmts, 0)
    }

    fn list(&mut self, stmts: &[Stmt], depth: usize) -> bool {
        if depth > WALK_DEPTH {
            return true;
        }
        stmts.iter().any(|s| self.stmt(s, depth))
    }

    fn stmt(&mut self, s: &Stmt, depth: usize) -> bool {
        self.work = self.work.saturating_add(1);
        if depth > WALK_DEPTH {
            return true;
        }
        match s {
            Stmt::CtorCall { .. } => return true,
            Stmt::Try { resources, .. } if !resources.is_empty() => return true,
            Stmt::ForEach { iter, .. } => {
                let t = self.cx.typed(iter);
                if !(t.sure && matches!(t.ty, JType::Array(_))) {
                    return true;
                }
            }
            Stmt::Assert {
                message: Some(m), ..
            } => {
                let t = self.cx.typed(m);
                if !(t.sure && (t.ty.is_primitive() || self.cx.is_string(&t.ty))) {
                    return true;
                }
            }
            Stmt::Throw(e) if self.throw_may_match(e) => return true,
            _ => {}
        }
        let mut hit = false;
        walk::stmt_parts(s, &mut |p| {
            if hit {
                return;
            }
            hit = match p {
                Part::Stmts(list) => self.list(list, depth + 1),
                Part::Expr(e) => self.expr(e, depth + 1),
            };
        });
        hit
    }

    /// Whether some statement of `stmts` but those `skip` accepts at their top level may
    /// throw an instance of one of the caught classes; `true` whenever that is not decided.
    pub(crate) fn may_throw_except(
        &mut self,
        stmts: &[Stmt],
        skip: impl Fn(&Stmt) -> bool,
    ) -> bool {
        stmts.iter().filter(|s| !skip(s)).any(|s| self.stmt(s, 0))
    }

    /// Whether the value a `throw` throws may be an instance of a caught class, at run time
    /// or in javac's eyes.
    fn throw_may_match(&mut self, e: &Expr) -> bool {
        if matches!(e.kind, ExprKind::Lit(Literal::Null)) {
            // `throw null` throws a `NullPointerException`, and the null type is no checked
            // exception class. `throw (T) null` throws one too, but javac counts it as a
            // throw of `T` (JLS §11.2.2): its cast decides below.
            return false;
        }
        let t = self.cx.typed(e);
        if !t.sure {
            return true;
        }
        let Some(ty) = (match &t.ty {
            JType::Class { ty, .. } => Some(*ty),
            _ => None,
        }) else {
            return true;
        };
        let program = self.cx.program();
        self.caught.iter().any(|c| related(program, ty, *c))
    }

    fn expr(&mut self, e: &Expr, depth: usize) -> bool {
        self.work = self.work.saturating_add(1);
        if depth > WALK_DEPTH {
            return true;
        }
        match &e.kind {
            ExprKind::Call { .. }
            | ExprKind::SynthCall { .. }
            | ExprKind::ExternCall { .. }
            | ExprKind::New { .. }
            | ExprKind::CallSite { .. }
            | ExprKind::Lambda { .. }
            | ExprKind::MethodRef { .. }
            | ExprKind::MethodHandleConst(_)
            | ExprKind::MethodTypeConst(_)
            | ExprKind::KCall(_)
            | ExprKind::KLambda(_)
            | ExprKind::CallableRef { .. }
            | ExprKind::PropertyRead { .. }
            | ExprKind::SafeCall { .. }
            | ExprKind::StringTemplate(_) => return true,
            ExprKind::Binary {
                op: JBinOp::Add,
                l,
                r,
            } if self.concat_may_call(e, &[l, r]) => return true,
            ExprKind::Assign {
                target,
                op: Some(JBinOp::Add),
                value,
            } if self.concat_may_call(target, &[value]) => return true,
            _ => {}
        }
        let mut hit = false;
        walk::expr_parts(e, &mut |p| {
            if hit {
                return;
            }
            hit = match p {
                Part::Expr(x) => self.expr(x, depth + 1),
                Part::Stmts(list) => self.list(list, depth + 1),
            };
        });
        hit
    }

    /// Whether `whole` (a `+`, or the target of a `+=`) is a string concatenation one of
    /// whose `operands` may run a `toString()`; `true` when the types do not decide it.
    fn concat_may_call(&self, whole: &Expr, operands: &[&Expr]) -> bool {
        let t = self.cx.typed(whole);
        if !t.sure {
            return true;
        }
        if !self.cx.is_string(&t.ty) {
            // A numeric `+` (`java_type` decided it): no call.
            return t.ty.is_reference() && self.cx.unboxed(&t.ty).is_none();
        }
        operands.iter().any(|o| {
            let ot = self.cx.typed(o);
            !(ot.sure && self.prints_without_call(&ot.ty))
        })
    }

    /// Whether a value of type `t` converts to a string without running program code:
    /// primitives, `String`, the boxes (final classes of the platform), arrays (whose
    /// `toString()` is `Object`'s) and `null`.
    fn prints_without_call(&self, t: &JType) -> bool {
        match t {
            JType::Prim(_) | JType::Array(_) | JType::Null => true,
            JType::Class { ty, .. } => {
                self.cx.is_string(t) || self.cx.facts.plan.known().unbox(*ty).is_some()
            }
            _ => false,
        }
    }
}

/// The classes of the catch clause `c` when each is a checked exception class.
fn checked_types(cx: &Cx<'_>, c: &CatchClause) -> Option<Vec<TypeId>> {
    let mut out = Vec::with_capacity(c.types.len());
    for t in &c.types {
        let JType::Class { ty, .. } = t else {
            return None;
        };
        if !checked_class(cx, *ty) {
            return None;
        }
        out.push(*ty);
    }
    (!out.is_empty()).then_some(out)
}

/// The classes of every clause of `catches` when each is a checked exception class.
pub(crate) fn all_checked(cx: &Cx<'_>, catches: &[CatchClause]) -> Option<Vec<TypeId>> {
    let mut out = Vec::new();
    for c in catches {
        out.extend(checked_types(cx, c)?);
    }
    Some(out)
}

/// Whether statement `s` is the `if (false) { throw (T) null; }` legalise adds for a catch
/// of one of `types`.
fn is_marker_of(s: &Stmt, types: &[TypeId]) -> bool {
    let Stmt::If { cond, then, else_ } = s else {
        return false;
    };
    if !matches!(cond.kind, ExprKind::Lit(Literal::Bool(false))) || !else_.is_empty() {
        return false;
    }
    let [Stmt::Throw(thrown)] = then.as_slice() else {
        return false;
    };
    let ExprKind::Cast { ty, e } = &thrown.kind else {
        return false;
    };
    matches!(e.kind, ExprKind::Lit(Literal::Null))
        && ty.class_id().is_some_and(|c| types.contains(&c))
}

// ---------------------------------------------------------------------------------------
// The rewrite

/// What happened to a try statement.
enum Outcome {
    /// Nothing was removed: the statement, unchanged.
    Kept(Stmt),
    /// Some clauses went; the statement remains (other clauses or a `finally`).
    Reduced(Stmt),
    /// Every clause went and there is no `finally`: the body.
    Body(Vec<Stmt>),
}

/// Removes the dead clauses of try statement `s`.
fn reduce(cx: &Cx<'_>, s: Stmt) -> Outcome {
    let Stmt::Try {
        resources,
        mut body,
        catches,
        finally,
    } = s
    else {
        return Outcome::Kept(s);
    };
    let restore = |body, catches, finally| {
        Outcome::Kept(Stmt::Try {
            resources: Vec::new(),
            body,
            catches,
            finally,
        })
    };
    if !resources.is_empty() || catches.is_empty() {
        return Outcome::Kept(Stmt::Try {
            resources,
            body,
            catches,
            finally,
        });
    }
    // The clauses whose classes are all checked, and the classes of each.
    let candidates: Vec<Option<Vec<TypeId>>> =
        catches.iter().map(|c| checked_types(cx, c)).collect();
    if candidates.iter().all(Option::is_none) {
        return restore(body, catches, finally);
    }
    // The body without the markers legalise may have added for the candidates: javac counts
    // each as a throw of its class, but it goes with its clause, and while that clause stays
    // it catches it (an earlier clause of a superclass would make the clause unreachable,
    // which javac rejects), whatever other clause goes.
    let marked: Vec<TypeId> = candidates.iter().flatten().flatten().copied().collect();
    let mut dead = vec![false; catches.len()];
    let mut removed: Vec<TypeId> = Vec::new();
    for (i, types) in candidates.iter().enumerate() {
        let Some(types) = types else {
            continue;
        };
        let mut throws = Throws::new(cx, types);
        let may = throws.may_throw_except(&body, |s| is_marker_of(s, &marked));
        if !cx.charge(throws.work.saturating_add(1)) || cx.out_of_fuel() {
            return restore(body, catches, finally);
        }
        if !may {
            if let Some(d) = dead.get_mut(i) {
                *d = true;
            }
            removed.extend(types.iter().copied());
        }
    }
    if removed.is_empty() {
        return restore(body, catches, finally);
    }
    body.retain(|s| !is_marker_of(s, &removed));
    let kept: Vec<CatchClause> = catches
        .into_iter()
        .zip(dead)
        .filter_map(|(c, d)| (!d).then_some(c))
        .collect();
    if kept.is_empty() && finally.is_none() {
        return Outcome::Body(body);
    }
    Outcome::Reduced(Stmt::Try {
        resources: Vec::new(),
        body,
        catches: kept,
        finally,
    })
}

/// Removes the dead clauses of every try statement of one list (and of a labeled try in
/// it), splicing the bodies of the try statements left without clauses.
fn tidy_list(cx: &Cx<'_>, list: &mut Vec<Stmt>, at: ListAt, opaque: bool) -> bool {
    if at.kind == ListKind::ForInit || cx.out_of_fuel() {
        return false;
    }
    if !list.iter().any(|s| {
        matches!(s, Stmt::Try { .. })
            || matches!(s, Stmt::Labeled { stmt, .. } if matches!(**stmt, Stmt::Try { .. }))
    }) {
        return false;
    }
    let mut changed = false;
    let mut upcoming = Upcoming::new(&cx.locals, cx.symbols());
    // The statements to come, the next one last.
    let mut stack = std::mem::take(list);
    stack.reverse();
    let mut out: Vec<Stmt> = Vec::with_capacity(stack.len());
    while let Some(s) = stack.pop() {
        upcoming.taken(&s, |n| cx.charge(n));
        match s {
            Stmt::Try { .. } => match reduce(cx, s) {
                Outcome::Kept(s) => out.push(s),
                Outcome::Reduced(s) => {
                    out.push(s);
                    changed = true;
                }
                Outcome::Body(body) => {
                    changed = true;
                    let splice = if at.kind == ListKind::Case {
                        !declares_at_top(&body)
                    } else {
                        upcoming.may_widen(&body, &stack, |n| cx.charge(n))
                    };
                    if splice {
                        let start = out.len();
                        out.extend(body);
                        if !opaque {
                            join_declarations(cx, &mut out, start);
                        }
                    } else {
                        out.push(Stmt::Nested(body));
                    }
                }
            },
            Stmt::Labeled { label, stmt } if matches!(*stmt, Stmt::Try { .. }) => {
                match reduce(cx, *stmt) {
                    Outcome::Kept(s) => out.push(Stmt::Labeled {
                        label,
                        stmt: Box::new(s),
                    }),
                    Outcome::Reduced(s) => {
                        out.push(Stmt::Labeled {
                            label,
                            stmt: Box::new(s),
                        });
                        changed = true;
                    }
                    Outcome::Body(body) => {
                        out.push(Stmt::Labeled {
                            label,
                            stmt: Box::new(Stmt::Nested(body)),
                        });
                        changed = true;
                    }
                }
            }
            other => out.push(other),
        }
        if cx.out_of_fuel() {
            break;
        }
    }
    out.extend(stack.into_iter().rev());
    *list = out;
    changed
}

// ---------------------------------------------------------------------------------------
// Declarations

/// Whether `e` is a literal (a constant whose evaluation has no effect and cannot throw).
pub(crate) const fn is_literal(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Lit(_))
}

/// The local a declaration that may join a later assignment declares: `T x;` or
/// `T x = <literal>;` (a `final` one only without initialiser, which its one assignment then
/// initialises).
pub(crate) fn joinable_declaration(s: &Stmt, locals: &[dexrs_ast::LocalDecl]) -> Option<LocalId> {
    let Stmt::Declare { local, init } = s else {
        return None;
    };
    let decl = locals.get(local.index())?;
    if decl.role != dexrs_ast::LocalRole::Var {
        return None;
    }
    match init {
        None => Some(*local),
        Some(e) if is_literal(e) && !decl.is_final => Some(*local),
        Some(_) => None,
    }
}

/// Calls `f` on every local `stmts` name (each read, write and declaration, catch variables,
/// resources, for-each variables and lambda parameters included, block lambdas included),
/// and returns what the walk saw.
pub(crate) fn names_in(stmts: &[Stmt], mut f: impl FnMut(LocalId)) -> walk::Walked {
    let f = std::cell::RefCell::new(&mut f);
    walk::for_each_node(
        stmts,
        &mut |x| match x {
            Stmt::Declare { local, .. } => (f.borrow_mut())(*local),
            Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => (f.borrow_mut())(*var),
            Stmt::Try {
                resources, catches, ..
            } => {
                for r in resources {
                    (f.borrow_mut())(r.local);
                }
                for c in catches {
                    (f.borrow_mut())(c.param);
                }
            }
            _ => {}
        },
        &mut |e| match &e.kind {
            ExprKind::Local(l) => (f.borrow_mut())(*l),
            ExprKind::Lambda { params, .. } => {
                for p in params {
                    (f.borrow_mut())(*p);
                }
            }
            ExprKind::KLambda(kl) => {
                for p in &kl.params {
                    (f.borrow_mut())(p.local);
                }
            }
            ExprKind::When(wx) => {
                if let Some(b) = wx.subject.as_ref().and_then(|s| s.binding) {
                    (f.borrow_mut())(b);
                }
            }
            ExprKind::TryExpr { catches, .. } => {
                for c in catches {
                    (f.borrow_mut())(c.param);
                }
            }
            _ => {}
        },
    )
}

/// The value of `s` when it is the plain assignment `x = e;` of local `x` whose value does
/// not name `x`.
pub(crate) fn assignment_of(s: &Stmt, x: LocalId) -> Option<&Expr> {
    let (target, value) = walk::as_assignment(s)?;
    if walk::as_local(target) != Some(x) {
        return None;
    }
    let mut names = false;
    let w = walk::for_each_expr_in(value, &mut |e| {
        names |= matches!(e.kind, ExprKind::Local(l) if l == x);
        match &e.kind {
            ExprKind::Lambda { params, .. } => names |= params.contains(&x),
            ExprKind::KLambda(kl) => names |= kl.params.iter().any(|p| p.local == x),
            ExprKind::When(wx) => {
                names |= wx.subject.as_ref().and_then(|s| s.binding) == Some(x);
            }
            ExprKind::TryExpr { catches, .. } => names |= catches.iter().any(|c| c.param == x),
            _ => {}
        }
    });
    (!names && !w.truncated).then_some(value)
}

/// The declarations directly before position `start` of `out` (a run of `T x;` and
/// `T x = <literal>;` statements) move to their local's first assignment, when that is a
/// plain assignment at the top level of `out[start..]` and no statement before it there
/// names the local: `byte[] arr = null; arr = new byte[24];` becomes
/// `byte[] arr = new byte[24];`. The literal is then never read (every read follows the
/// assignment), and the declaration's scope still covers every use. Returns whether one
/// moved.
pub(crate) fn join_declarations(cx: &Cx<'_>, out: &mut Vec<Stmt>, start: usize) -> bool {
    // The candidates: the declarations right before `start`, nearest last.
    let start = start.min(out.len());
    let mut first = start;
    while first > 0 {
        match out.get(first - 1) {
            Some(s) if joinable_declaration(s, &cx.locals).is_some() => first -= 1,
            _ => break,
        }
    }
    let Some(decls) = out.get(first..start).filter(|d| !d.is_empty()) else {
        return false;
    };
    let wanted: BTreeSet<LocalId> = decls
        .iter()
        .filter_map(|s| joinable_declaration(s, &cx.locals))
        .collect();
    // The first statement of `out[start..]` naming each candidate; the declarations looked
    // at count as work too.
    let mut first_ref: BTreeMap<LocalId, usize> = BTreeMap::new();
    let mut work = decls.len() as u64;
    for (i, s) in out.iter().enumerate().skip(start) {
        if first_ref.len() == wanted.len() {
            break;
        }
        let w = names_in(std::slice::from_ref(s), |l| {
            if wanted.contains(&l) {
                first_ref.entry(l).or_insert(i);
            }
        });
        work = work.saturating_add(w.nodes as u64);
        if w.truncated {
            // What the statement names is not known: no candidate goes past it.
            for l in &wanted {
                first_ref.entry(*l).or_insert(usize::MAX);
            }
        }
    }
    if !cx.charge(work.saturating_add(1)) {
        return false;
    }
    let mut moved: Vec<usize> = Vec::new();
    for (k, s) in out.iter().enumerate().take(start).skip(first) {
        let Some(x) = joinable_declaration(s, &cx.locals) else {
            continue;
        };
        let Some(&i) = first_ref.get(&x) else {
            continue;
        };
        if i == usize::MAX || out.get(i).and_then(|t| assignment_of(t, x)).is_none() {
            continue;
        }
        moved.push(k);
    }
    if moved.is_empty() {
        return false;
    }
    for &d in &moved {
        let Some(x) = out.get(d).and_then(|s| joinable_declaration(s, &cx.locals)) else {
            continue;
        };
        let Some(&i) = first_ref.get(&x) else {
            continue;
        };
        if let Some(slot) = out.get_mut(i) {
            if let Some(value) = assignment_of(slot, x).cloned() {
                *slot = Stmt::Declare {
                    local: x,
                    init: Some(value),
                };
            }
        }
    }
    // Remove the moved declarations (ascending positions) in one pass: each statement from
    // the first of them on moves once, however many go.
    let visited = remove_sorted(out, &moved);
    let _ = cx.charge(visited as u64);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{JType, LocalDecl};

    fn x(i: u32) -> Expr {
        Expr::local(LocalId(i), JType::INT)
    }

    fn set(t: u32, v: Expr) -> Stmt {
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(x(t)),
                op: None,
                value: Box::new(v),
            },
            JType::INT,
        ))
    }

    #[test]
    fn declarations_and_assignments_are_recognised() {
        let locals = vec![LocalDecl::var(JType::INT); 3];
        let d = Stmt::Declare {
            local: LocalId(0),
            init: Some(Expr::lit(Literal::Int(0), JType::INT)),
        };
        assert_eq!(joinable_declaration(&d, &locals), Some(LocalId(0)));
        let computed = Stmt::Declare {
            local: LocalId(0),
            init: Some(x(1)),
        };
        assert_eq!(joinable_declaration(&computed, &locals), None);
        let mut finals = locals.clone();
        finals[0].is_final = true;
        assert_eq!(joinable_declaration(&d, &finals), None);
        let bare = Stmt::Declare {
            local: LocalId(0),
            init: None,
        };
        assert_eq!(joinable_declaration(&bare, &finals), Some(LocalId(0)));
        assert!(assignment_of(&set(0, x(1)), LocalId(0)).is_some());
        // `x = x + 1` reads the old value: not an initialiser.
        let inc = set(
            0,
            Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::Add,
                    l: Box::new(x(0)),
                    r: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                },
                JType::INT,
            ),
        );
        assert!(assignment_of(&inc, LocalId(0)).is_none());
        assert!(assignment_of(&set(1, x(2)), LocalId(0)).is_none());
    }

    #[test]
    fn markers_of_removed_types_only() {
        let t = TypeId(7);
        let marker = Stmt::If {
            cond: Expr::lit(Literal::Bool(false), JType::BOOLEAN),
            then: vec![Stmt::Throw(Expr::synth(
                ExprKind::Cast {
                    ty: JType::class(t),
                    e: Box::new(Expr::lit(Literal::Null, JType::Null)),
                },
                JType::class(t),
            ))],
            else_: Vec::new(),
        };
        assert!(is_marker_of(&marker, &[t]));
        assert!(!is_marker_of(&marker, &[TypeId(8)]));
        assert!(!is_marker_of(&Stmt::Return(None), &[t]));
    }
}
