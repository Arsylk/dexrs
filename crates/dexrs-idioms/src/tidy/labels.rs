//! The labeled blocks pass (`docs/DECOMPILE.md` §8.1): `L: { .. break L; .. }`, the shape
//! javac's and d8's tail merging leaves, becomes plain `if`/`else` code.
//!
//! # The rewrite
//!
//! A labeled block is rewritten as a whole or not at all. Its statements are processed
//! with the *continuation* of each point: the statements that run after it when it
//! completes normally, before the end of the block. A forward scan of a list finds the
//! statements that hold a `break L`; a bare `break L` ends the list there (what follows it
//! is unreachable). Then, from the last to the first, each of them takes the statements
//! after it, already processed, as its continuation:
//!
//! - an `if` gets the continuation appended to each of its arms that can complete normally
//!   (an `else` is created where it is missing), and each arm is processed the same way, so
//!   a `break L` that ends an arm is simply dropped: (a) of the table is the case where the
//!   continuation lands in one arm only, and (c) the case where it is copied to several;
//!   before that, `if (A) { if (B) { X } }` with no `else` and nothing between, whose `X`
//!   holds the `break L`, becomes `if (A && B) { X }` ((b): `&&` evaluates `B` exactly when
//!   the nested `if` did);
//! - a block is processed inside;
//! - a `try` is processed inside (its body and catch clauses) when it has no continuation,
//!   or when it has neither `finally` nor resources (whose `close()` runs after the body
//!   like a `finally`) and its continuation is *quiet*: it can neither throw nor do
//!   anything but assign locals, with no boxing or unboxing conversion, so no handler can
//!   tell it now runs inside; a `synchronized` statement only without a continuation;
//! - another labeled block, a loop or a `switch` takes the continuation before each of its
//!   own exits (a loop only when it ends by a jump alone, a `switch` only without a
//!   continuation), and its `break L`s become jumps out of it;
//! - anything else refuses the rewrite.
//!
//! Every path then runs the same statements in the same order as before, and no `break L`
//! is left, so the label goes ((d)'s second half) and the block's statements join the
//! enclosing list when the scope check of [`DeclaredAfter::may_widen`] allows it (otherwise
//! the braces stay). A continuation placed more than once is a copied tail: at most
//! [`MAX_TAIL`] statements of at most [`MAX_TAIL_NODES`] nodes with no loop, `try`, `switch`,
//! `synchronized`, label, block, local or anonymous class, lambda or comment, placed at
//! most [`MAX_COPIES`] times. No handler, `finally`, resource `close()` or monitor exit
//! sees a moved statement it could tell from the original.
//!
//! (d)'s first half runs over the whole body first: a labeled `break` or `continue` whose
//! target is the innermost loop or switch at that point (the innermost loop for
//! `continue`) loses its label, and a label no jump names is dropped.
//!
//! # Bounds
//!
//! No walk recurses over the statements of a list: a flat list of thousands of statements
//! holding a `break L` costs a scan and one transformation each. The result may nest no
//! deeper than a body may ([`dexrs_ast::MAX_DEPTH`], counted from the block's place; a
//! deeper one could not be kept): each continuation placed inside a statement nests one
//! level deeper, so such a list is refused once its rewrite would pass that depth, before
//! it is built. The work of one block (its walks and copies) is capped at [`MAX_WORK`] and
//! charged to the fuel, and the freed blocks of a list join it in one rebuild.
//!
//! # Termination
//!
//! Every rewrite removes a label or a label from a jump and adds none, so the number of
//! labels and labeled jumps strictly decreases.
//!
//! [`DeclaredAfter::may_widen`]: crate::tidy::util::DeclaredAfter::may_widen

use std::collections::HashSet;

use dexrs_ast::{ElvisDefault, Expr, ExprKind, JBinOp, JType, LabelId, LocalId, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::util::{
    DeclaredAfter, ListAt, ListKind, declares_at_top, is_loop, names_label, own_label,
    rewrite_lists,
};
use crate::walk::{self, Part, PartMut, WALK_DEPTH};

/// The most statements a continuation copied to several places may have.
pub(crate) const MAX_TAIL: usize = 2;

/// The most statements and expressions a continuation copied to several places may have.
pub(crate) const MAX_TAIL_NODES: usize = 48;

/// The most places one continuation is copied to.
pub(crate) const MAX_COPIES: u32 = 8;

/// The most work units one block's rewrite may spend before it gives up.
const MAX_WORK: u64 = 1 << 20;

/// How many levels `stmts` nest ([`walk::nesting`]).
fn nesting(stmts: &[Stmt]) -> usize {
    walk::nesting(stmts, WALK_DEPTH)
}

/// How many levels the expression `e` nests ([`walk::expr_nesting_of`]).
fn expr_nesting(e: &Expr) -> usize {
    walk::expr_nesting_of(e, WALK_DEPTH)
}

/// `L: { .. break L; .. }` to `if`/`else` code; labeled jumps to the innermost loop or
/// switch unlabeled; unused labels dropped.
pub(crate) struct LabeledBlocks;

impl Pass for LabeledBlocks {
    fn name(&self) -> &'static str {
        "labeled blocks"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| {
                crate::tidy::util::any_stmt(&m.body.stmts, |s| {
                    matches!(
                        s,
                        Stmt::Labeled { .. } | Stmt::Break(Some(_)) | Stmt::Continue(Some(_))
                    ) || crate::tidy::util::own_label(s).is_some()
                })
            },
            |m| {
                crate::tidy::util::any_stmt(&m.body.stmts, |s| {
                    matches!(
                        s,
                        Stmt::Labeled { .. } | Stmt::Break(Some(_)) | Stmt::Continue(Some(_))
                    ) || crate::tidy::util::own_label(s).is_some()
                })
            },
            tidy_body,
        )
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}

/// The pass over one body.
fn tidy_body(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let mut changed = unlabel_jumps(stmts);
    let (c, _) = rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
        if cx.out_of_fuel() {
            return false;
        }
        list_labels(cx, list, at)
    });
    changed |= c;
    changed
}

// ---------------------------------------------------------------------------------------
// (d): jumps to the innermost loop or switch

/// A statement a `break` (and, for a loop, a `continue`) may leave, with its labels; or a
/// lambda body, which no jump crosses.
#[derive(Clone, Debug)]
enum Frame {
    Target { labels: Vec<LabelId>, is_loop: bool },
    Barrier,
}

/// Drops the label of every labeled `break` or `continue` whose target is the innermost
/// loop or switch (for `continue`, loop) at its place. Returns whether it changed something.
pub(crate) fn unlabel_jumps(stmts: &mut [Stmt]) -> bool {
    let mut frames = Vec::new();
    let mut changed = false;
    unlabel_list(stmts, &mut frames, &[], &mut changed, 0);
    changed
}

fn unlabel_list(
    stmts: &mut [Stmt],
    frames: &mut Vec<Frame>,
    pending: &[LabelId],
    changed: &mut bool,
    depth: usize,
) {
    if depth > WALK_DEPTH {
        return;
    }
    for s in stmts {
        unlabel_stmt(s, frames, pending, changed, depth + 1);
    }
}

fn unlabel_stmt(
    s: &mut Stmt,
    frames: &mut Vec<Frame>,
    pending: &[LabelId],
    changed: &mut bool,
    depth: usize,
) {
    if depth > WALK_DEPTH {
        return;
    }
    match s {
        Stmt::Break(Some(l)) => {
            let innermost = frames
                .iter()
                .rev()
                .map(|f| match f {
                    Frame::Target { labels, .. } => Some(labels),
                    Frame::Barrier => None,
                })
                .next();
            if let Some(Some(labels)) = innermost {
                if labels.contains(l) {
                    *s = Stmt::Break(None);
                    *changed = true;
                }
            }
            return;
        }
        Stmt::Continue(Some(l)) => {
            let innermost = frames.iter().rev().find_map(|f| match f {
                Frame::Target {
                    labels,
                    is_loop: true,
                } => Some(Some(labels)),
                Frame::Target { is_loop: false, .. } => None,
                Frame::Barrier => Some(None),
            });
            if let Some(Some(labels)) = innermost {
                if labels.contains(l) {
                    *s = Stmt::Continue(None);
                    *changed = true;
                }
            }
            return;
        }
        Stmt::Labeled { label, stmt } => {
            let mut p = pending.to_vec();
            p.push(*label);
            unlabel_stmt(stmt, frames, &p, changed, depth + 1);
            return;
        }
        _ => {}
    }
    let frame = if is_loop(s) {
        let mut labels = pending.to_vec();
        labels.extend(own_label(s));
        Some(Frame::Target {
            labels,
            is_loop: true,
        })
    } else if matches!(s, Stmt::Switch { .. }) {
        Some(Frame::Target {
            labels: pending.to_vec(),
            is_loop: false,
        })
    } else {
        None
    };
    let pushed = frame.is_some();
    if let Some(f) = frame {
        frames.push(f);
    }
    walk::stmt_parts_mut(s, &mut |p| match p {
        PartMut::Stmts(list) => unlabel_list(list, frames, &[], changed, depth),
        PartMut::Stmt(inner) => unlabel_stmt(inner, frames, &[], changed, depth + 1),
        PartMut::Expr(e) => unlabel_expr(e, frames, changed, depth + 1),
    });
    if pushed {
        frames.pop();
    }
}

/// Expressions inside a statement: lambdas act as jump barriers, while Kotlin block expressions
/// (`when`, `if`, `try`, `run`, `remember`) and `elvis` jumps share the enclosing frames.
fn unlabel_expr(e: &mut Expr, frames: &mut Vec<Frame>, changed: &mut bool, depth: usize) {
    if depth > WALK_DEPTH {
        return;
    }
    if let ExprKind::Elvis { default, .. } = &mut e.kind {
        match &mut **default {
            ElvisDefault::Break(Some(l)) => {
                let innermost = frames
                    .iter()
                    .rev()
                    .map(|f| match f {
                        Frame::Target { labels, .. } => Some(labels),
                        Frame::Barrier => None,
                    })
                    .next();
                if let Some(Some(labels)) = innermost {
                    if labels.contains(l) {
                        **default = ElvisDefault::Break(None);
                        *changed = true;
                    }
                }
            }
            ElvisDefault::Continue(Some(l)) => {
                let innermost = frames.iter().rev().find_map(|f| match f {
                    Frame::Target {
                        labels,
                        is_loop: true,
                    } => Some(Some(labels)),
                    Frame::Target { is_loop: false, .. } => None,
                    Frame::Barrier => Some(None),
                });
                if let Some(Some(labels)) = innermost {
                    if labels.contains(l) {
                        **default = ElvisDefault::Continue(None);
                        *changed = true;
                    }
                }
            }
            _ => {}
        }
    }
    let is_lambda = matches!(e.kind, ExprKind::Lambda { .. } | ExprKind::KLambda(_));
    if is_lambda {
        frames.push(Frame::Barrier);
    }
    walk::expr_parts_mut(e, &mut |p| match p {
        PartMut::Expr(x) => unlabel_expr(x, frames, changed, depth + 1),
        PartMut::Stmts(list) => unlabel_list(list, frames, &[], changed, depth),
        PartMut::Stmt(s) => unlabel_stmt(s, frames, &[], changed, depth + 1),
    });
    if is_lambda {
        frames.pop();
    }
}

// ---------------------------------------------------------------------------------------
// Per list: unused labels, labeled blocks

/// The labels of one statement list: drops unused labels, rewrites labeled blocks, and
/// joins the blocks whose labels went into the list.
fn list_labels(cx: &mut Cx<'_>, list: &mut Vec<Stmt>, at: ListAt) -> bool {
    let mut changed = false;
    // The blocks whose labels this call removed, to be joined into the list.
    let mut freed: Vec<usize> = Vec::new();
    for k in 0..list.len() {
        // A statement may carry several labels (`a: b: { .. }`): peel them one by one.
        for _ in 0..8 {
            let Some(s) = list.get_mut(k) else { break };
            match drop_unused_label(s) {
                Dropped::Nothing => {}
                Dropped::Label => {
                    changed = true;
                    continue;
                }
                Dropped::Block => {
                    changed = true;
                    freed.push(k);
                    break;
                }
            }
            let (before, new) = {
                let Some(s @ Stmt::Labeled { label, stmt }) = list.get(k) else {
                    break;
                };
                if is_loop(stmt) || matches!(**stmt, Stmt::Switch { .. } | Stmt::Labeled { .. }) {
                    break;
                }
                let before = at.nesting_of(std::slice::from_ref(s));
                let ret = if at.in_lambda {
                    None
                } else {
                    cx.ret_type().cloned()
                };
                // The most levels the rewritten statements may nest: no more than the check
                // below keeps once they are a block of this list.
                let room = dexrs_ast::MAX_DEPTH
                    .max(before)
                    .saturating_sub(at.depth.saturating_add(1));
                let Some(new) = eliminate(cx, *label, stmt, ret, room)
                    .or_else(|| exit_tail_into_loop(cx, *label, stmt))
                else {
                    break;
                };
                (before, new)
            };
            let block = Stmt::Nested(new);
            if !at.fits(std::slice::from_ref(&block), before) {
                break;
            }
            if let Some(slot) = list.get_mut(k) {
                *slot = block;
                changed = true;
                freed.push(k);
            }
            break;
        }
    }
    if !freed.is_empty() && !matches!(at.kind, ListKind::Case | ListKind::ForInit) {
        changed |= join_blocks(cx, list, &freed);
    }
    changed
}

/// What [`drop_unused_label`] did.
enum Dropped {
    Nothing,
    /// A label went; the statement may carry another.
    Label,
    /// A labeled block lost its label and is now a plain block.
    Block,
}

/// Drops the label of `s` when no jump names it: a loop's own label, or the label of a
/// labeled statement (a loop, a switch or a block).
fn drop_unused_label(s: &mut Stmt) -> Dropped {
    if let Some(l) = own_label(s) {
        let used = match &*s {
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. } => names_label(body, l),
            Stmt::For { init, body, .. } => names_label(init, l) || names_label(body, l),
            _ => true,
        };
        if !used {
            match s {
                Stmt::While { label, .. }
                | Stmt::DoWhile { label, .. }
                | Stmt::For { label, .. }
                | Stmt::ForEach { label, .. }
                | Stmt::ForIn { label, .. } => *label = None,
                _ => {}
            }
            return Dropped::Label;
        }
    }
    let Stmt::Labeled { label, stmt } = s else {
        return Dropped::Nothing;
    };
    if names_label(std::slice::from_ref(&**stmt), *label) {
        return Dropped::Nothing;
    }
    let inner = std::mem::replace(&mut **stmt, Stmt::Nested(Vec::new()));
    let block = matches!(inner, Stmt::Nested(_));
    *s = inner;
    if block {
        Dropped::Block
    } else {
        Dropped::Label
    }
}

/// Splices into `list` the plain blocks at the positions `freed` (ascending) whose
/// declarations may take the wider scope; returns whether it spliced one. The blocks are
/// decided from the last to the first, with the locals declared after each counted as the
/// decisions move up the list (a block declares the same locals joined or not, so the
/// decisions do not depend on each other's outcome), and the list is then rebuilt once:
/// each statement is walked and moved a bounded number of times however many blocks join.
fn join_blocks(cx: &Cx<'_>, list: &mut Vec<Stmt>, freed: &[usize]) -> bool {
    let mut later = DeclaredAfter::new(&cx.locals, cx.symbols());
    // `later` counts `list[counted..]`.
    let mut counted = list.len();
    let mut joins = Vec::new();
    for &k in freed.iter().rev() {
        let Some(Stmt::Nested(inner)) = list.get(k) else {
            continue;
        };
        let ok = if declares_at_top(inner) {
            let from = k.saturating_add(1).min(counted);
            let fresh = list.get(from..counted).unwrap_or(&[]);
            let charged = later.add(fresh, |n| cx.charge(n));
            counted = from;
            charged && later.may_widen(inner)
        } else {
            true
        };
        if ok {
            joins.push(k);
        }
    }
    if joins.is_empty() {
        return false;
    }
    // `joins` runs from the last block to the first.
    let old = std::mem::take(list);
    list.reserve(old.len());
    for (i, s) in old.into_iter().enumerate() {
        match s {
            Stmt::Nested(inner) if joins.last() == Some(&i) => {
                joins.pop();
                list.extend(inner);
            }
            other => list.push(other),
        }
    }
    true
}

// ---------------------------------------------------------------------------------------
// (a), (b), (c): the block rewrite

/// A continuation: statements to run after a point completes normally, before the end of
/// the block, and how many places received a copy.
struct Cont {
    stmts: Vec<Stmt>,
    /// How many levels the statements nest ([`walk::nesting`]).
    nesting: usize,
    placed: u32,
    /// Whether the statements may be copied to several places ([`copyable`]).
    copyable: bool,
}

impl Cont {
    fn new(stmts: Vec<Stmt>, nesting: usize) -> Self {
        let copyable = copyable(&stmts);
        Self {
            stmts,
            nesting,
            placed: 0,
            copyable,
        }
    }

    /// How many more places may receive a copy: one in all for a continuation that may not
    /// be copied, [`MAX_COPIES`] for one that may.
    fn room(&self) -> u32 {
        let most = if self.copyable { MAX_COPIES } else { 1 };
        most.saturating_sub(self.placed)
    }
}

/// One block's rewrite.
struct Elim<'a> {
    /// The body's local table and the program's symbols, for names.
    locals: &'a [dexrs_ast::LocalDecl],
    symbols: &'a dexrs_model::Symbols,
    /// The result type a `return` of the block's code converts to; `None` when unknown (a
    /// lambda's body).
    ret: Option<JType>,
    label: LabelId,
    /// The most levels the block's rewritten statements may nest (a deeper result could not
    /// be kept): the rewrite is refused as soon as it would pass it, before it is built.
    limit: usize,
    conts: Vec<Cont>,
    work: u64,
    /// The locals declared `final`: a continuation that stores into one is not copied into
    /// a loop.
    finals: Vec<LocalId>,
    /// Whether the original block contained any expression-level `ElvisDefault::Break` for
    /// `self.label` (false for all Java code and nearly all Kotlin code, letting `breaks`
    /// skip walking expressions and leaf statements).
    has_expr_break: bool,
}

impl Elim<'_> {
    /// Whether `s` holds a `break` of the block, counting the work.
    fn breaks(&mut self, s: &Stmt) -> Option<bool> {
        if !self.has_expr_break {
            // Fast path: no expression in this block (not even a block lambda or Kotlin block
            // expression) contains `break self.label`, so only statement trees can hold one.
            fn stmt_only_breaks(
                s: &Stmt,
                label: LabelId,
                nodes: &mut u64,
                depth: usize,
            ) -> Option<bool> {
                if depth > WALK_DEPTH {
                    return None;
                }
                *nodes = nodes.saturating_add(1);
                match s {
                    Stmt::Break(Some(l)) => Some(*l == label),
                    Stmt::Break(None)
                    | Stmt::Continue(_)
                    | Stmt::Expr(_)
                    | Stmt::Declare { .. }
                    | Stmt::Return(_)
                    | Stmt::Throw(_)
                    | Stmt::Assert { .. }
                    | Stmt::Monitor { .. }
                    | Stmt::CtorCall { .. }
                    | Stmt::LocalClass(_)
                    | Stmt::Comment(_) => Some(false),
                    Stmt::Labeled { stmt, .. } => stmt_only_breaks(stmt, label, nodes, depth + 1),
                    Stmt::Nested(xs)
                    | Stmt::While { body: xs, .. }
                    | Stmt::DoWhile { body: xs, .. }
                    | Stmt::ForEach { body: xs, .. }
                    | Stmt::ForIn { body: xs, .. }
                    | Stmt::Synchronized { body: xs, .. }
                    | Stmt::ComposeKey { body: xs, .. } => {
                        for x in xs {
                            if stmt_only_breaks(x, label, nodes, depth + 1)? {
                                return Some(true);
                            }
                        }
                        Some(false)
                    }
                    Stmt::If { then, else_, .. } => {
                        for x in then.iter().chain(else_) {
                            if stmt_only_breaks(x, label, nodes, depth + 1)? {
                                return Some(true);
                            }
                        }
                        Some(false)
                    }
                    Stmt::For { init, body, .. } => {
                        for x in init.iter().chain(body) {
                            if stmt_only_breaks(x, label, nodes, depth + 1)? {
                                return Some(true);
                            }
                        }
                        Some(false)
                    }
                    Stmt::Switch { cases, .. } => {
                        for c in cases {
                            for x in &c.body {
                                if stmt_only_breaks(x, label, nodes, depth + 1)? {
                                    return Some(true);
                                }
                            }
                        }
                        Some(false)
                    }
                    Stmt::Try {
                        body,
                        catches,
                        finally,
                        ..
                    } => {
                        for x in body {
                            if stmt_only_breaks(x, label, nodes, depth + 1)? {
                                return Some(true);
                            }
                        }
                        for c in catches {
                            for x in &c.body {
                                if stmt_only_breaks(x, label, nodes, depth + 1)? {
                                    return Some(true);
                                }
                            }
                        }
                        if let Some(f) = finally {
                            for x in f {
                                if stmt_only_breaks(x, label, nodes, depth + 1)? {
                                    return Some(true);
                                }
                            }
                        }
                        Some(false)
                    }
                }
            }
            let mut nodes = 0u64;
            let hit = stmt_only_breaks(s, self.label, &mut nodes, 0)?;
            self.work = self.work.saturating_add(nodes.saturating_add(1));
            if self.work > MAX_WORK {
                return None;
            }
            return Some(hit);
        }
        let hit = std::cell::Cell::new(false);
        let label = self.label;
        let w = walk::for_each_node(
            std::slice::from_ref(s),
            &mut |x| {
                if matches!(x, Stmt::Break(Some(l)) if *l == label) {
                    hit.set(true);
                }
            },
            &mut |e| {
                if let ExprKind::Elvis { default, .. } = &e.kind {
                    if matches!(**default, ElvisDefault::Break(Some(l)) if l == label) {
                        hit.set(true);
                    }
                }
            },
        );
        self.work = self.work.saturating_add(w.nodes as u64 + 1);
        if w.truncated || self.work > MAX_WORK {
            return None;
        }
        Some(hit.get())
    }

    /// Whether expression `e` holds a `break` of the block (e.g. via `ElvisDefault::Break`).
    fn expr_breaks(&mut self, e: &Expr) -> Option<bool> {
        if !self.has_expr_break {
            self.work = self.work.saturating_add(1);
            return (self.work <= MAX_WORK).then_some(false);
        }
        let mut hit = false;
        let label = self.label;
        let w = walk::for_each_expr_in(e, &mut |x| {
            if let ExprKind::Elvis { default, .. } = &x.kind {
                if matches!(**default, ElvisDefault::Break(Some(l)) if l == label) {
                    hit = true;
                }
            }
        });
        self.work = self.work.saturating_add(w.nodes as u64 + 1);
        if w.truncated || self.work > MAX_WORK {
            return None;
        }
        Some(hit)
    }

    /// `stmts` with continuation `cont`, without any `break` of the block, and how many
    /// levels the result nests; `None` refuses. The statements of `stmts` lie `base` levels
    /// below the block's own: the result may reach at most [`limit`](Self::limit) levels
    /// below it, which also bounds the recursion (one level of it per level of the result).
    ///
    /// The list is processed without recursing over its statements: a forward scan finds
    /// the statements holding a `break` of the block (up to a bare `break` of it, which
    /// ends the list), then each of them, from the last to the first, takes the statements
    /// after it (already processed) as its continuation.
    fn process(
        &mut self,
        mut stmts: Vec<Stmt>,
        cont: Option<usize>,
        base: usize,
    ) -> Option<(Vec<Stmt>, usize)> {
        if base > self.limit {
            return None;
        }
        let mut holders = Vec::new();
        let mut ends_at = None;
        for (at, stmt) in stmts.iter().enumerate() {
            if self.breaks(stmt)? {
                if matches!(stmt, Stmt::Break(Some(l)) if *l == self.label) {
                    ends_at = Some(at);
                    break;
                }
                holders.push(at);
            }
        }
        if let Some(at) = ends_at {
            // The block ends here: what follows the break is unreachable.
            stmts.truncate(at);
        }
        // The statements after the last holder, then the continuation when they can
        // complete normally (not after a bare `break`).
        let mut rest = stmts.split_off(holders.last().map_or(0, |&h| h.saturating_add(1)));
        let mut deep = nesting(&rest);
        if let (Some(cont), None) = (cont, ends_at) {
            if dexrs_ast::can_complete_normally(&rest) {
                // Refused as soon as a copy would exceed the limits, before it is made:
                // copies of copies would otherwise grow without bound.
                let copy = self.conts.get_mut(cont)?;
                if copy.room() == 0 {
                    return None;
                }
                copy.placed = copy.placed.saturating_add(1);
                let size = walk::node_count(&copy.stmts) as u64;
                deep = deep.max(copy.nesting);
                rest.extend(copy.stmts.iter().cloned());
                self.work = self.work.saturating_add(size);
                if self.work > MAX_WORK {
                    return None;
                }
            }
        }
        if base.saturating_add(deep) > self.limit {
            return None;
        }
        for i in (0..holders.len()).rev() {
            // `stmts` ends with holder `i`.
            let stmt = stmts.pop()?;
            let k = if rest.is_empty() {
                None
            } else {
                self.conts.push(Cont::new(rest, deep));
                Some(self.conts.len() - 1)
            };
            let (done, d) = self.transform(stmt, k, base)?;
            let from = match i.checked_sub(1) {
                Some(p) => holders.get(p)?.saturating_add(1),
                None => 0,
            };
            rest = stmts.split_off(from);
            deep = nesting(&rest).max(d);
            rest.extend(done);
            if base.saturating_add(deep) > self.limit {
                return None;
            }
        }
        Some((rest, deep))
    }

    /// The statement `s`, which holds a `break` of the block, with continuation `k`, as it
    /// lies `base` levels below the block's statements; with how many levels it nests.
    fn transform(&mut self, s: Stmt, k: Option<usize>, base: usize) -> Option<(Vec<Stmt>, usize)> {
        let inner = base.saturating_add(1);
        match s {
            Stmt::If { cond, then, else_ } => {
                if self.expr_breaks(&cond)? {
                    return None;
                }
                let (cond, then) = self.merge_nested(cond, then, &else_);
                let (then, then_deep) = self.process(then, k, inner)?;
                let (else_, else_deep) = self.process(else_, k, inner)?;
                let deep = expr_nesting(&cond).max(then_deep).max(else_deep);
                Some((vec![Stmt::If { cond, then, else_ }], deep.saturating_add(1)))
            }
            Stmt::Nested(ys) => {
                let (ys, d) = self.process(ys, k, inner)?;
                Some((vec![Stmt::Nested(ys)], d.saturating_add(1)))
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                // A `break` out of the body or a catch clause leaves for the continuation
                // exactly as falling off the end does. Without a continuation nothing moves
                // across the statement's boundaries. With one, it moves into the body and
                // the clauses only when it can neither throw nor do anything but assign
                // locals (no handler can then tell it ran inside), and only without a
                // `finally` and without resources, whose implicit `close()` runs after the
                // body like a `finally` (the continuation would now precede either, and a
                // clause entered from a failed `close()` would run it a second time). A
                // `break` in the `finally` discards what is pending (an exception, a
                // return): kept.
                if finally
                    .as_deref()
                    .is_some_and(|f| names_label(f, self.label))
                {
                    return None;
                }
                let body_reaches_k = dexrs_ast::can_complete_normally(&body);
                if let Some(k) = k {
                    if finally.is_some() || !resources.is_empty() {
                        return None;
                    }
                    let c = self.conts.get(k)?;
                    // The checks walk the continuation once more.
                    let size = walk::node_count(&c.stmts) as u64;
                    self.work = self.work.saturating_add(size);
                    if self.work > MAX_WORK {
                        return None;
                    }
                    // A store into a `final` local in both the body and a clause is a second
                    // assignment to javac (JLS §16.2.15).
                    if crate::tidy::util::writes_any(&c.stmts, &self.finals) {
                        return None;
                    }
                    // When the `try` body can fall through into `k`, `k` moves under the
                    // `try`'s handlers and must be quiet. When `!body_reaches_k`, `body`
                    // never runs `k` and `k` moves only into `catch` clauses that can
                    // complete normally: a non-quiet `k` is allowed only when at most one
                    // catch clause can complete normally (moved without duplication).
                    let quiet = quiet_stmts(&c.stmts, self.ret.as_ref(), self.locals);
                    if !quiet {
                        if body_reaches_k {
                            return None;
                        }
                        let falling_catches = catches
                            .iter()
                            .filter(|cl| dexrs_ast::can_complete_normally(&cl.body))
                            .count();
                        if falling_catches > 1 {
                            return None;
                        }
                    }
                }
                let body_k = if body_reaches_k { k } else { None };
                let (body, mut deep) = self.process(body, body_k, inner)?;
                let mut out = Vec::with_capacity(catches.len());
                for mut clause in catches {
                    let (handler, handler_deep) = self.process(clause.body, k, inner)?;
                    clause.body = handler;
                    deep = deep.max(handler_deep);
                    out.push(clause);
                }
                for r in &resources {
                    if let Some(e) = &r.init {
                        deep = deep.max(expr_nesting(e));
                    }
                }
                if let Some(f) = &finally {
                    deep = deep.max(nesting(f));
                }
                Some((
                    vec![Stmt::Try {
                        resources,
                        body,
                        catches: out,
                        finally,
                    }],
                    deep.saturating_add(1),
                ))
            }
            Stmt::Synchronized { lock, body } => {
                // As for a `try`: leaving the body by `break` or by its end exits the monitor
                // the same way.
                if k.is_some() || self.expr_breaks(&lock)? {
                    return None;
                }
                let (body, d) = self.process(body, None, inner)?;
                let d = d.max(expr_nesting(&lock));
                Some((vec![Stmt::Synchronized { lock, body }], d.saturating_add(1)))
            }
            other => {
                let t = self.exit_target(other, k)?;
                let d = nesting(std::slice::from_ref(&t));
                Some((vec![t], d))
            }
        }
    }

    /// A labeled block, loop or switch `t` holding a `break` of the block, with
    /// continuation `k` (the statements after `t`, before the block's end): the
    /// continuation moves before every jump that leaves `t` for it (and to the end of a
    /// block's body, when that can complete normally), after which `t`'s end is the block's
    /// end and every `break` of the block becomes a jump out of `t`. A loop or switch that
    /// can end otherwise than by such a jump (a loop's condition, a switch's last group)
    /// takes no continuation. The jumps that take the continuation lie in `if` arms, blocks,
    /// labeled statements, loops, `switch` cases and the catch clauses of a `try` without
    /// `finally`: never in a `try` body, a `finally` or a `synchronized` body, where the
    /// moved code would run before the `finally` or the monitor exit, or under a handler.
    fn exit_target(&mut self, t: Stmt, k: Option<usize>) -> Option<Stmt> {
        // The statement under its labels.
        let mut labels = Vec::new();
        let mut cur = &t;
        for _ in 0..8 {
            match cur {
                Stmt::Labeled { label, stmt } => {
                    labels.push(*label);
                    cur = stmt;
                }
                _ => break,
            }
        }
        labels.extend(own_label(cur));
        let is_block = matches!(cur, Stmt::Nested(_));
        let is_switch = matches!(cur, Stmt::Switch { .. });
        if !is_block && !is_switch && !is_loop(cur) {
            return None;
        }
        if is_block && labels.is_empty() {
            return None;
        }
        let mut t = t;
        if let Some(k) = k {
            let r = self.conts.get(k)?.stmts.clone();
            // The copy just made, and each one placed below.
            let size = walk::node_count(&r) as u64;
            self.work = self.work.saturating_add(size);
            if self.work > MAX_WORK {
                return None;
            }
            // The continuation must mean the same inside `t`. A declaration's scope ends
            // with the copy as it ended with the block, so it only must not take a name a
            // local of `t` already has from the program; a local class is never copied.
            if r.iter().any(|s| matches!(s, Stmt::LocalClass(_))) || !self.decls_fit(&r, &t) {
                return None;
            }
            // Inside a loop or switch of `t` (or `t` itself a loop), an unlabeled jump of
            // the continuation would leave something else, and a store into a `final`
            // local would be repeated.
            let free_jumps = crate::tidy::util::jumps_out(
                &r,
                crate::tidy::util::LoopTarget {
                    labels: &[],
                    is_loop: true,
                },
                false,
            );
            let finals = crate::tidy::util::writes_any(&r, &self.finals);
            let room = self.conts.get(k)?.room();
            let inner = inner_mut(&mut t)?;
            let mut sites = 0u32;
            let mut in_loop = !is_block;
            if is_block {
                let Stmt::Nested(ys) = inner else { return None };
                insert_at_exits(
                    ys,
                    &labels,
                    false,
                    &r,
                    &mut sites,
                    room,
                    &mut in_loop,
                    false,
                    0,
                )?;
                if dexrs_ast::can_complete_normally(ys) {
                    ys.extend(r.iter().cloned());
                    sites = sites.saturating_add(1);
                }
                if sites > room {
                    return None;
                }
            } else if is_switch {
                // R2-10: a `switch` with a `default` arm cannot skip all cases; copy `r`
                // before every `break` leaving the switch and at the end of the last case
                // group when it can complete normally. To avoid duplicating computations
                // across switch arms, allow multi-site placement only for pure control-flow
                // exits (`return;`, `return x/lit;`, `break`, `continue`).
                let Stmt::Switch { cases, .. } = inner else {
                    return None;
                };
                if !cases.iter().any(|c| c.labels.is_empty()) {
                    return None;
                }
                for c in cases.iter_mut() {
                    insert_at_exits(
                        &mut c.body,
                        &labels,
                        true,
                        &r,
                        &mut sites,
                        room,
                        &mut in_loop,
                        true,
                        0,
                    )?;
                }
                if let Some(last) = cases.last_mut() {
                    if dexrs_ast::can_complete_normally(&last.body) {
                        last.body.extend(r.iter().cloned());
                        sites = sites.saturating_add(1);
                    }
                }
                let pure_exit = matches!(
                    r.as_slice(),
                    [Stmt::Return(None) | Stmt::Break(_) | Stmt::Continue(_)]
                ) || matches!(
                    r.as_slice(),
                    [Stmt::Return(Some(e))]
                        if matches!(e.kind, ExprKind::Local(_) | ExprKind::Lit(_))
                            && quiet_stmts(&r, self.ret.as_ref(), self.locals)
                );
                if sites > room || (sites > 1 && !pure_exit) {
                    return None;
                }
            } else {
                if !infinite(inner) {
                    return None;
                }
                let mut ok = Some(());
                walk::stmt_parts_mut(inner, &mut |p| {
                    if let PartMut::Stmts(l) = p {
                        if ok.is_some() {
                            ok = insert_at_exits(
                                l,
                                &labels,
                                true,
                                &r,
                                &mut sites,
                                room,
                                &mut in_loop,
                                true,
                                0,
                            );
                        }
                    }
                });
                ok?;
                if sites > room {
                    return None;
                }
            }
            if in_loop && (free_jumps || finals) {
                return None;
            }
            self.work = self
                .work
                .saturating_add(size.saturating_mul(u64::from(sites)));
            if self.work > MAX_WORK {
                return None;
            }
            let c = self.conts.get_mut(k)?;
            c.placed = c.placed.saturating_add(sites);
        }
        // Every `break` of the block now leaves `t` instead.
        let inner = inner_mut(&mut t)?;
        let to = labels.first().copied();
        let label = self.label;
        let ok = if let Some(m) = to {
            retarget_all(inner, label, m);
            true
        } else {
            let mut ok = true;
            walk::stmt_parts_mut(inner, &mut |p| {
                if let PartMut::Stmts(l) = p {
                    ok &= retarget_innermost(l, label, 0);
                }
            });
            ok
        };
        if !ok {
            return None;
        }
        Some(t)
    }

    /// Whether the locals `r` declares at its top level may be declared again inside `t`: none
    /// whose name the program gave shares it with a local `t` declares.
    fn decls_fit(&self, r: &[Stmt], t: &Stmt) -> bool {
        let names: Vec<&str> = r
            .iter()
            .filter_map(|s| match s {
                Stmt::Declare { local, .. } => {
                    crate::tidy::util::hint_of(self.locals, self.symbols, *local)
                }
                _ => None,
            })
            .collect();
        if names.is_empty() {
            return true;
        }
        let Some(inside) = crate::tidy::util::declared_deep(std::slice::from_ref(t)) else {
            return false;
        };
        !inside.iter().any(|l| {
            crate::tidy::util::hint_of(self.locals, self.symbols, *l)
                .is_some_and(|n| names.contains(&n))
        })
    }

    /// (b): `if (A) { if (B) { X } }` with no `else` on either and nothing between, `X`
    /// holding a `break` of the block, as `if (A && B) { X }`; repeated down a chain.
    fn merge_nested(
        &mut self,
        mut cond: Expr,
        mut then: Vec<Stmt>,
        else_: &[Stmt],
    ) -> (Expr, Vec<Stmt>) {
        if !else_.is_empty() {
            return (cond, then);
        }
        for _ in 0..WALK_DEPTH {
            let [
                Stmt::If {
                    then: inner,
                    else_: inner_else,
                    ..
                },
            ] = then.as_slice()
            else {
                break;
            };
            if !inner_else.is_empty() || !inner.iter().any(|s| self.breaks_cheap(s)) {
                break;
            }
            let Some(Stmt::If {
                cond: c2, then: t2, ..
            }) = then.pop()
            else {
                break;
            };
            cond = Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::CondAnd,
                    l: Box::new(cond),
                    r: Box::new(c2),
                },
                JType::BOOLEAN,
            );
            then = t2;
        }
        (cond, then)
    }

    /// [`breaks`](Self::breaks) without refusing: a walk cut short answers no (the merge is
    /// only an improvement).
    fn breaks_cheap(&mut self, s: &Stmt) -> bool {
        self.breaks(s).unwrap_or(false)
    }

    /// Whether every continuation copied to several places may be copied.
    fn copies_allowed(&self) -> bool {
        self.conts
            .iter()
            .all(|c| c.placed <= 1 || (c.placed <= MAX_COPIES && copyable(&c.stmts)))
    }
}

/// R2-3 (`docs/DECOMPILE.md` §8.1, *labeled blocks* case (e)): for `L: { P; LOOP; T }` where
/// every `break L` lies in `LOOP` (`while (c)` or `do { .. } while (c)` with no unlabeled
/// `break` or `continue` targeting it), `T` cannot complete normally and is copyable, rewrites
/// `LOOP; T` to `while (true) { .. if (¬c) { T } .. }` and retargets `break L` to `break`.
fn exit_tail_into_loop(cx: &mut Cx<'_>, label: LabelId, stmt: &Stmt) -> Option<Vec<Stmt>> {
    let Stmt::Nested(ys) = stmt else {
        return None;
    };
    let loop_idx = ys.iter().position(|s| {
        matches!(s, Stmt::DoWhile { .. } | Stmt::While { .. })
            && names_label(std::slice::from_ref(s), label)
    })?;
    if loop_idx + 1 >= ys.len() {
        return None;
    }
    let prefix = ys.get(..loop_idx)?;
    let tail = ys.get(loop_idx + 1..)?;
    if names_label(prefix, label) || names_label(tail, label) {
        return None;
    }
    if dexrs_ast::can_complete_normally(tail) || !copyable(tail) {
        return None;
    }
    if tail.iter().any(|s| matches!(s, Stmt::LocalClass(_))) {
        return None;
    }
    let finals: Vec<LocalId> = cx
        .locals
        .iter()
        .enumerate()
        .filter(|(_, d)| d.is_final)
        .filter_map(|(i, _)| LocalId::from_index(i))
        .collect();
    if crate::tidy::util::writes_any(tail, &finals) {
        return None;
    }
    let lp = ys.get(loop_idx)?;
    let (is_do, cond, body) = match lp {
        Stmt::DoWhile {
            label: None,
            body,
            cond,
        } => (true, cond, body),
        Stmt::While {
            label: None,
            cond,
            body,
        } => (false, cond, body),
        _ => return None,
    };
    // Refuse if `body` already has an unlabeled `break` or `continue` targeting this loop
    // (a `break` would jump to `tail`, and a `continue` in `do-while` tests `cond`).
    if crate::tidy::util::jumps_out(
        body,
        crate::tidy::util::LoopTarget {
            labels: &[],
            is_loop: true,
        },
        false,
    ) {
        return None;
    }
    // Check that `tail` declares no local sharing a program-given name with `body`.
    let tail_names: Vec<&str> = tail
        .iter()
        .filter_map(|s| match s {
            Stmt::Declare { local, .. } => {
                crate::tidy::util::hint_of(&cx.locals, cx.symbols(), *local)
            }
            _ => None,
        })
        .collect();
    if !tail_names.is_empty() {
        let inside = crate::tidy::util::declared_deep(body)?;
        if inside.iter().any(|l| {
            crate::tidy::util::hint_of(&cx.locals, cx.symbols(), *l)
                .is_some_and(|n| tail_names.contains(&n))
        }) {
            return None;
        }
    }
    let mut new_body = body.clone();
    if !retarget_innermost(&mut new_body, label, 0) {
        return None;
    }
    let exit_if = Stmt::If {
        cond: crate::tidy::util::negate_cond(cond.clone()),
        then: tail.to_vec(),
        else_: Vec::new(),
    };
    if is_do {
        new_body.push(exit_if);
    } else {
        new_body.insert(0, exit_if);
    }
    let new_loop = Stmt::While {
        label: None,
        cond: Expr::lit(dexrs_ast::Literal::Bool(true), JType::BOOLEAN),
        body: new_body,
    };
    let mut out = prefix.to_vec();
    out.push(new_loop);
    let cost = walk::node_count(&out) as u64 + 1;
    if !cx.charge(cost) {
        return None;
    }
    Some(out)
}

/// Whether `stmts` may be copied to several places as a tail: at most [`MAX_TAIL`]
/// statements of at most [`MAX_TAIL_NODES`] nodes, with no loop, `try`, `switch`,
/// `synchronized`, label, block, local or anonymous class, lambda, comment or raw node.
pub(crate) fn copyable(stmts: &[Stmt]) -> bool {
    if stmts.len() > MAX_TAIL {
        return false;
    }
    let ok_stmts = std::cell::Cell::new(true);
    let ok_exprs = std::cell::Cell::new(true);
    let w = walk::for_each_node(
        stmts,
        &mut |s| {
            let fine = matches!(
                s,
                Stmt::Expr(_)
                    | Stmt::Declare { .. }
                    | Stmt::If { .. }
                    | Stmt::Return(_)
                    | Stmt::Throw(_)
                    | Stmt::Break(_)
                    | Stmt::Continue(_)
                    | Stmt::Assert { .. }
            );
            ok_stmts.set(ok_stmts.get() && fine);
        },
        &mut |e| {
            let fine = !matches!(
                e.kind,
                ExprKind::Lambda { .. }
                    | ExprKind::KLambda(_)
                    | ExprKind::When(_)
                    | ExprKind::IfExpr { .. }
                    | ExprKind::TryExpr { .. }
                    | ExprKind::Run(_)
                    | ExprKind::Remember { .. }
                    | ExprKind::Elvis { .. }
                    | ExprKind::New { body: Some(_), .. }
                    | ExprKind::CallSite { .. }
                    | ExprKind::MethodHandleConst(_)
                    | ExprKind::MethodTypeConst(_)
            );
            ok_exprs.set(ok_exprs.get() && fine);
        },
    );
    ok_stmts.get() && ok_exprs.get() && !w.truncated && w.nodes <= MAX_TAIL_NODES
}

/// Raw address of an AST node while the tree is borrowed read-only (never iterated; used
/// only for O(1) membership lookups in [`BreakIndex`]).
#[inline]
fn node_addr<T>(x: &T) -> usize {
    std::ptr::from_ref(x).addr()
}

/// One-pass bottom-up index of every statement and expression inside a labeled block that
/// contains `break label` (or an `ElvisDefault::Break(Some(label))`).
struct BreakIndex {
    label: LabelId,
    stmts: HashSet<usize>,
    exprs: HashSet<usize>,
    nodes: usize,
    truncated: bool,
}

impl BreakIndex {
    fn build(body: &[Stmt], label: LabelId) -> Self {
        let mut ix = Self {
            label,
            stmts: HashSet::new(),
            exprs: HashSet::new(),
            nodes: 0,
            truncated: false,
        };
        ix.visit_stmts(body, 0);
        ix
    }

    fn visit_stmts(&mut self, stmts: &[Stmt], depth: usize) -> bool {
        if depth > WALK_DEPTH {
            self.truncated = true;
            return false;
        }
        let mut any = false;
        for s in stmts {
            any |= self.visit_stmt(s, depth);
        }
        any
    }

    fn visit_stmt(&mut self, s: &Stmt, depth: usize) -> bool {
        self.nodes = self.nodes.saturating_add(1);
        let mut hit = matches!(s, Stmt::Break(Some(l)) if *l == self.label);
        walk::stmt_parts(s, &mut |p| match p {
            Part::Stmts(l) => hit |= self.visit_stmts(l, depth + 1),
            Part::Expr(e) => hit |= self.visit_expr(e, depth + 1),
        });
        if hit {
            self.stmts.insert(node_addr(s));
        }
        hit
    }

    fn visit_expr(&mut self, e: &Expr, depth: usize) -> bool {
        if depth > WALK_DEPTH {
            self.truncated = true;
            return false;
        }
        self.nodes = self.nodes.saturating_add(1);
        let mut hit = matches!(
            &e.kind,
            ExprKind::Elvis { default, .. }
                if matches!(**default, ElvisDefault::Break(Some(l)) if l == self.label)
        );
        walk::expr_parts(e, &mut |p| match p {
            Part::Expr(x) => hit |= self.visit_expr(x, depth + 1),
            Part::Stmts(l) => hit |= self.visit_stmts(l, depth + 1),
        });
        if hit {
            self.exprs.insert(node_addr(e));
        }
        hit
    }

    #[inline]
    fn stmt_breaks(&self, s: &Stmt) -> bool {
        self.stmts.contains(&node_addr(s))
    }

    #[inline]
    fn expr_breaks(&self, e: &Expr) -> bool {
        self.exprs.contains(&node_addr(e))
    }
}

/// Zero-clone read-only summary of a continuation during [`precheck_list`].
struct PreCont {
    quiet: bool,
    pure_exit: bool,
    room: u32,
    placed: u32,
}

impl PreCont {
    fn remaining(&self) -> u32 {
        self.room.saturating_sub(self.placed)
    }
}

/// Whether `r` is a pure control-flow exit allowed at multiple `switch` exit sites (exact
/// mirror of `Elim::exit_target`).
fn is_pure_exit(r: &[Stmt], ret: Option<&JType>, locals: &[dexrs_ast::LocalDecl]) -> bool {
    matches!(r, [Stmt::Return(None) | Stmt::Break(_) | Stmt::Continue(_)])
        || matches!(
            r,
            [Stmt::Return(Some(e))]
                if matches!(e.kind, ExprKind::Local(_) | ExprKind::Lit(_))
                    && quiet_stmts(r, ret, locals)
        )
}

/// Read-only mirror of [`insert_at_exits`]: counts exit sites in `stmts` and returns `None`
/// whenever [`insert_at_exits`] is guaranteed to refuse (exit inside `try` body / `finally` /
/// `synchronized`, or `sites > room`).
fn count_exit_sites(
    stmts: &[Stmt],
    labels: &[LabelId],
    unlabeled: bool,
    sites: &mut u32,
    room: u32,
    depth: usize,
) -> Option<()> {
    if depth > WALK_DEPTH {
        return None;
    }
    let is_exit = |s: &Stmt| match s {
        Stmt::Break(Some(l)) => labels.contains(l),
        Stmt::Break(None) => unlabeled,
        _ => false,
    };
    let exits_in = |l: &[Stmt], unl: bool| {
        labels.iter().any(|x| names_label(l, *x))
            || (unl
                && crate::tidy::util::jumps_out(
                    l,
                    crate::tidy::util::LoopTarget {
                        labels: &[],
                        is_loop: false,
                    },
                    false,
                ))
    };
    for s in stmts {
        if is_exit(s) {
            if *sites >= room {
                return None;
            }
            *sites = sites.saturating_add(1);
            continue;
        }
        match s {
            Stmt::If { then, else_, .. } => {
                count_exit_sites(then, labels, unlabeled, sites, room, depth + 1)?;
                count_exit_sites(else_, labels, unlabeled, sites, room, depth + 1)?;
            }
            Stmt::Nested(body) => {
                count_exit_sites(body, labels, unlabeled, sites, room, depth + 1)?;
            }
            Stmt::Labeled { stmt, .. } => {
                count_exit_sites(
                    std::slice::from_ref(stmt),
                    labels,
                    unlabeled,
                    sites,
                    room,
                    depth + 1,
                )?;
            }
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. }
            | Stmt::For { body, .. } => {
                count_exit_sites(body, labels, false, sites, room, depth + 1)?;
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    count_exit_sites(&c.body, labels, false, sites, room, depth + 1)?;
                }
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                if exits_in(body, unlabeled) {
                    return None;
                }
                if let Some(f) = finally {
                    if exits_in(f, unlabeled)
                        || catches.iter().any(|c| exits_in(&c.body, unlabeled))
                    {
                        return None;
                    }
                } else {
                    for c in catches {
                        count_exit_sites(&c.body, labels, unlabeled, sites, room, depth + 1)?;
                    }
                }
            }
            Stmt::Synchronized { body, .. } if exits_in(body, unlabeled) => {
                return None;
            }
            _ => {}
        }
    }
    Some(())
}

/// Conservative zero-clone pre-check mirroring [`Elim::process`] / [`Elim::transform`] /
/// [`Elim::exit_target`]: returns `false` only when [`Elim`] is guaranteed to refuse the block,
/// avoiding deep AST clones and repeated subtree walks for un-eliminatable blocks.
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors Elim::process state without allocating or cloning"
)]
fn precheck_list(
    ix: &BreakIndex,
    stmts: &[Stmt],
    cont: Option<usize>,
    conts: &mut Vec<PreCont>,
    ret: Option<&JType>,
    locals: &[dexrs_ast::LocalDecl],
    base: usize,
    limit: usize,
) -> bool {
    if base > limit {
        return false;
    }
    let mut holders: Vec<usize> = Vec::new();
    let mut ends_at = None;
    for (at, s) in stmts.iter().enumerate() {
        if ix.stmt_breaks(s) {
            if matches!(s, Stmt::Break(Some(l)) if *l == ix.label) {
                ends_at = Some(at);
                break;
            }
            holders.push(at);
        }
    }
    let end = ends_at.unwrap_or(stmts.len());
    let after_last_start = holders.last().map_or(0, |&h| h.saturating_add(1));
    let after_last = stmts.get(after_last_start..end).unwrap_or(&[]);
    let tail_completes = dexrs_ast::can_complete_normally(after_last);
    let mut merged_cont = false;
    if let (Some(cid), None) = (cont, ends_at) {
        if tail_completes {
            let Some(c) = conts.get_mut(cid) else {
                return false;
            };
            if c.remaining() == 0 {
                return false;
            }
            c.placed = c.placed.saturating_add(1);
            merged_cont = true;
        }
    }
    if holders.is_empty() {
        return true;
    }

    let mut rest_nonempty = !after_last.is_empty() || merged_cont;
    let (mut rest_quiet, mut rest_pure_exit, mut rest_copyable) = if !rest_nonempty {
        (true, false, true)
    } else if !merged_cont {
        (
            quiet_stmts(after_last, ret, locals),
            is_pure_exit(after_last, ret, locals),
            copyable(after_last),
        )
    } else {
        let outer_quiet = cont.and_then(|cid| conts.get(cid)).is_some_and(|c| c.quiet);
        let outer_pure = cont
            .and_then(|cid| conts.get(cid))
            .is_some_and(|c| c.pure_exit);
        let outer_copyable = cont
            .and_then(|cid| conts.get(cid))
            .is_some_and(|c| c.room > 1);
        (
            quiet_stmts(after_last, ret, locals) && outer_quiet,
            after_last.is_empty() && outer_pure,
            // Conservative: if `after_last` + outer could still fit `MAX_TAIL`, allow `MAX_COPIES`
            // only if both parts are copyable; otherwise `room = 1` is exact.
            copyable(after_last) && outer_copyable,
        )
    };

    for &h_idx in holders.iter().rev() {
        let Some(stmt) = stmts.get(h_idx) else {
            return false;
        };
        let k = if rest_nonempty {
            conts.push(PreCont {
                quiet: rest_quiet,
                pure_exit: rest_pure_exit,
                room: if rest_copyable { MAX_COPIES } else { 1 },
                placed: 0,
            });
            Some(conts.len() - 1)
        } else {
            None
        };
        if !precheck_stmt(ix, stmt, k, conts, ret, locals, base, limit) {
            return false;
        }
        // Every transformed holder produces a non-empty compound statement (never `quiet_stmts`,
        // never `pure_exit`), and `If` is the only compound statement that `copyable()` can
        // accept; for any non-`If` holder `copyable` is guaranteed false (`room = 1`).
        rest_nonempty = true;
        rest_quiet = false;
        rest_pure_exit = false;
        rest_copyable = matches!(stmt, Stmt::If { .. });
    }
    true
}

#[allow(
    clippy::too_many_arguments,
    reason = "mirrors Elim::transform state without allocating or cloning"
)]
fn precheck_stmt(
    ix: &BreakIndex,
    s: &Stmt,
    k: Option<usize>,
    conts: &mut Vec<PreCont>,
    ret: Option<&JType>,
    locals: &[dexrs_ast::LocalDecl],
    base: usize,
    limit: usize,
) -> bool {
    let inner = base.saturating_add(1);
    match s {
        Stmt::If { cond, then, else_ } => {
            if ix.expr_breaks(cond) {
                return false;
            }
            // Mirror `merge_nested` (read-only) so `inner` depth matches `Elim::transform`.
            let mut cur_then = then.as_slice();
            if else_.is_empty() {
                for _ in 0..WALK_DEPTH {
                    let [
                        Stmt::If {
                            then: sub_then,
                            else_: sub_else,
                            ..
                        },
                    ] = cur_then
                    else {
                        break;
                    };
                    if !sub_else.is_empty() || !sub_then.iter().any(|x| ix.stmt_breaks(x)) {
                        break;
                    }
                    cur_then = sub_then.as_slice();
                }
            }
            precheck_list(ix, cur_then, k, conts, ret, locals, inner, limit)
                && precheck_list(ix, else_, k, conts, ret, locals, inner, limit)
        }
        Stmt::Nested(ys) => precheck_list(ix, ys, k, conts, ret, locals, inner, limit),
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            if finally
                .as_deref()
                .is_some_and(|f| f.iter().any(|st| ix.stmt_breaks(st)))
            {
                return false;
            }
            let body_reaches_k = dexrs_ast::can_complete_normally(body);
            if let Some(cid) = k {
                if finally.is_some() || !resources.is_empty() {
                    return false;
                }
                let quiet = conts.get(cid).is_some_and(|c| c.quiet);
                if !quiet {
                    if body_reaches_k {
                        return false;
                    }
                    let falling_catches = catches
                        .iter()
                        .filter(|cl| dexrs_ast::can_complete_normally(&cl.body))
                        .count();
                    if falling_catches > 1 {
                        return false;
                    }
                }
            }
            let body_k = if body_reaches_k { k } else { None };
            if !precheck_list(ix, body, body_k, conts, ret, locals, inner, limit) {
                return false;
            }
            for cl in catches {
                if !precheck_list(ix, &cl.body, k, conts, ret, locals, inner, limit) {
                    return false;
                }
            }
            true
        }
        Stmt::Synchronized { lock, body } => {
            if k.is_some() || ix.expr_breaks(lock) {
                return false;
            }
            precheck_list(ix, body, None, conts, ret, locals, inner, limit)
        }
        other => {
            let mut labels = Vec::new();
            let mut cur = other;
            for _ in 0..8 {
                match cur {
                    Stmt::Labeled { label, stmt } => {
                        labels.push(*label);
                        cur = stmt;
                    }
                    _ => break,
                }
            }
            labels.extend(own_label(cur));
            let is_block = matches!(cur, Stmt::Nested(_));
            let is_switch = matches!(cur, Stmt::Switch { .. });
            if !is_block && !is_switch && !is_loop(cur) {
                return false;
            }
            if is_block && labels.is_empty() {
                return false;
            }
            if let Some(cid) = k {
                let Some((room, pure_exit)) = conts.get(cid).map(|c| (c.remaining(), c.pure_exit))
                else {
                    return false;
                };
                let mut sites = 0u32;
                if is_block {
                    let Stmt::Nested(ys) = cur else {
                        return false;
                    };
                    if count_exit_sites(ys, &labels, false, &mut sites, room, 0).is_none() {
                        return false;
                    }
                    if dexrs_ast::can_complete_normally(ys) {
                        sites = sites.saturating_add(1);
                    }
                    if sites > room {
                        return false;
                    }
                } else if is_switch {
                    let Stmt::Switch { cases, .. } = cur else {
                        return false;
                    };
                    if !cases.iter().any(|c| c.labels.is_empty()) {
                        return false;
                    }
                    for c in cases {
                        if count_exit_sites(&c.body, &labels, true, &mut sites, room, 0).is_none() {
                            return false;
                        }
                    }
                    if let Some(last) = cases.last() {
                        if dexrs_ast::can_complete_normally(&last.body) {
                            sites = sites.saturating_add(1);
                        }
                    }
                    if sites > room || (sites > 1 && !pure_exit) {
                        return false;
                    }
                } else {
                    if !infinite(cur) {
                        return false;
                    }
                    let mut ok = true;
                    walk::stmt_parts(cur, &mut |p| {
                        if ok {
                            if let Part::Stmts(l) = p {
                                ok = count_exit_sites(l, &labels, true, &mut sites, room, 0)
                                    .is_some();
                            }
                        }
                    });
                    if !ok || sites > room {
                        return false;
                    }
                }
                if let Some(c) = conts.get_mut(cid) {
                    c.placed = c.placed.saturating_add(sites);
                }
            }
            true
        }
    }
}

/// The statements of labeled statement `stmt` (labeled `label`) rewritten without any
/// `break label`, nesting at most `limit` levels, or `None` when the rewrite is refused.
fn eliminate(
    cx: &Cx<'_>,
    label: LabelId,
    stmt: &Stmt,
    ret: Option<JType>,
    limit: usize,
) -> Option<Vec<Stmt>> {
    let body_slice: &[Stmt] = match stmt {
        Stmt::Nested(b) => b.as_slice(),
        other => std::slice::from_ref(other),
    };
    let ix = BreakIndex::build(body_slice, label);
    let size = ix.nodes as u64;
    if !cx.charge(size.saturating_add(1)) {
        return None;
    }
    let mut pre_conts = Vec::new();
    if !ix.truncated
        && !precheck_list(
            &ix,
            body_slice,
            None,
            &mut pre_conts,
            ret.as_ref(),
            &cx.locals,
            0,
            limit,
        )
    {
        return None;
    }
    let body = body_slice.to_vec();
    let finals = cx
        .locals
        .iter()
        .enumerate()
        .filter(|(_, d)| d.is_final)
        .filter_map(|(i, _)| LocalId::from_index(i))
        .collect();
    let mut e = Elim {
        locals: &cx.locals,
        symbols: cx.symbols(),
        ret,
        label,
        limit,
        conts: Vec::new(),
        work: 0,
        finals,
        has_expr_break: ix.truncated || !ix.exprs.is_empty(),
    };
    let out = e.process(body, None, 0);
    // The work beyond the one copy charged above.
    if !cx.charge(e.work) {
        return None;
    }
    let (out, _) = out?;
    if !e.copies_allowed() || names_label(&out, label) {
        return None;
    }
    Some(out)
}

/// Whether `stmts` can neither throw nor have an effect but the assignment of locals:
/// declarations and plain or compound assignments of locals of [`quiet`] values without a
/// boxing or unboxing conversion (a declaration's initialiser is checked against the type
/// the body's local table `locals` declares: `int v = boxed;` unboxes, which throws on
/// `null`), and `return` of such a value when the code's result type `ret` is known and
/// needs no conversion either.
pub(crate) fn quiet_stmts(
    stmts: &[Stmt],
    ret: Option<&JType>,
    locals: &[dexrs_ast::LocalDecl],
) -> bool {
    let prim = |t: &JType| matches!(t, JType::Prim(_));
    stmts.iter().all(|s| match s {
        Stmt::Declare { local, init } => init.as_ref().is_none_or(|e| {
            locals
                .get(local.index())
                .is_some_and(|d| prim(&d.ty) == prim(&e.ty))
                && quiet(e, 0)
        }),
        Stmt::Return(None) | Stmt::Break(Some(_)) | Stmt::Continue(Some(_)) => true,
        Stmt::Return(Some(v)) => ret.is_some_and(|t| prim(t) == prim(&v.ty)) && quiet(v, 0),
        Stmt::Expr(Expr {
            kind: ExprKind::Assign { target, op, value },
            ..
        }) => {
            matches!(target.kind, ExprKind::Local(_))
                && prim(&target.ty) == prim(&value.ty)
                && op.is_none_or(|o| prim(&target.ty) && quiet_op(o, &target.ty))
                && quiet(value, 0)
        }
        _ => false,
    })
}

/// Whether binary operator `op` over operands of type `ty` cannot throw: any operator on
/// primitive operands but integral division and remainder (a `String` `+` calls
/// `toString`).
fn quiet_op(op: JBinOp, ty: &JType) -> bool {
    let JType::Prim(p) = ty else { return false };
    let floating = matches!(p, dexrs_model::Prim::Float | dexrs_model::Prim::Double);
    floating || !matches!(op, JBinOp::Div | JBinOp::Rem)
}

/// Whether evaluating `e` can neither throw nor have an effect: literals, locals, `this`,
/// operators on primitive operands (integral division and remainder excepted), conditional
/// expressions over a primitive `boolean` condition whose arms are primitive exactly when
/// the conditional is (no arm unboxes or boxes), primitive casts of primitive operands and
/// `instanceof` of such.
pub(crate) fn quiet(e: &Expr, depth: usize) -> bool {
    if depth > WALK_DEPTH {
        return false;
    }
    let prim = |x: &Expr| matches!(x.ty, JType::Prim(_));
    match &e.kind {
        ExprKind::Lit(_) | ExprKind::Local(_) | ExprKind::This => true,
        ExprKind::Unary { op, e: x } => !op.is_increment() && prim(x) && quiet(x, depth + 1),
        ExprKind::Binary { op, l, r } => {
            prim(l)
                && prim(r)
                && quiet_op(*op, &l.ty)
                && quiet_op(*op, &r.ty)
                && quiet(l, depth + 1)
                && quiet(r, depth + 1)
        }
        ExprKind::Cond { c, t, e: f } => {
            c.ty == JType::BOOLEAN
                && prim(t) == prim(e)
                && prim(f) == prim(e)
                && quiet(c, depth + 1)
                && quiet(t, depth + 1)
                && quiet(f, depth + 1)
        }
        ExprKind::Cast {
            ty: JType::Prim(_),
            e: x,
        } => prim(x) && quiet(x, depth + 1),
        ExprKind::InstanceOf { e: x, .. } => quiet(x, depth + 1),
        _ => false,
    }
}

/// The statement under the labels of `t`, mutably.
fn inner_mut(t: &mut Stmt) -> Option<&mut Stmt> {
    let mut cur = t;
    for _ in 0..8 {
        if let Stmt::Labeled { stmt, .. } = cur {
            cur = stmt;
        } else {
            return Some(cur);
        }
    }
    None
}

/// Whether loop `s` ends only by a jump: `while (true)`, `do .. while (true)`, `for (..;;..)`.
fn infinite(s: &Stmt) -> bool {
    match s {
        Stmt::While { cond, .. } | Stmt::DoWhile { cond, .. } => crate::tidy::util::is_true(cond),
        Stmt::For { cond, .. } => cond.as_ref().is_none_or(crate::tidy::util::is_true),
        _ => false,
    }
}

/// Puts a copy of `r` before every jump in `stmts` that leaves the target labeled `labels`
/// (and, when `unlabeled`, every unlabeled `break` at this level, the target being a loop),
/// counting them in `sites`. `None` when such a jump lies in a `try` body, a `finally` or a
/// `synchronized` body.
#[allow(clippy::too_many_arguments, reason = "one recursive walk's state")]
fn insert_at_exits(
    stmts: &mut Vec<Stmt>,
    labels: &[LabelId],
    unlabeled: bool,
    r: &[Stmt],
    sites: &mut u32,
    room: u32,
    nested_site: &mut bool,
    in_loop: bool,
    depth: usize,
) -> Option<()> {
    if depth > WALK_DEPTH {
        return None;
    }
    let is_exit = |s: &Stmt| match s {
        Stmt::Break(Some(l)) => labels.contains(l),
        Stmt::Break(None) => unlabeled,
        _ => false,
    };
    // Whether a list holds a jump that leaves the target: a `break` naming it, or an
    // unlabeled one at this level when the target is the loop.
    let exits_in = |l: &[Stmt], unl: bool| {
        labels.iter().any(|x| names_label(l, *x))
            || (unl
                && crate::tidy::util::jumps_out(
                    l,
                    crate::tidy::util::LoopTarget {
                        labels: &[],
                        is_loop: false,
                    },
                    false,
                ))
    };
    let mut i = 0;
    while i < stmts.len() {
        if stmts.get(i).is_some_and(is_exit) {
            // No copy is made past the continuation's room.
            if *sites >= room {
                return None;
            }
            *nested_site |= in_loop;
            let n = r.len();
            if dexrs_ast::can_complete_normally(r) {
                stmts.splice(i..i, r.iter().cloned());
                *sites = sites.saturating_add(1);
                i += n + 1;
            } else {
                stmts.splice(i..=i, r.iter().cloned());
                *sites = sites.saturating_add(1);
                i += n;
            }
            continue;
        }
        let Some(s) = stmts.get_mut(i) else { break };
        match s {
            Stmt::If { then, else_, .. } => {
                insert_at_exits(
                    then,
                    labels,
                    unlabeled,
                    r,
                    sites,
                    room,
                    nested_site,
                    in_loop,
                    depth + 1,
                )?;
                insert_at_exits(
                    else_,
                    labels,
                    unlabeled,
                    r,
                    sites,
                    room,
                    nested_site,
                    in_loop,
                    depth + 1,
                )?;
            }
            Stmt::Nested(body) => {
                insert_at_exits(
                    body,
                    labels,
                    unlabeled,
                    r,
                    sites,
                    room,
                    nested_site,
                    in_loop,
                    depth + 1,
                )?;
            }
            Stmt::Labeled { stmt, .. } => {
                let mut one = vec![std::mem::replace(&mut **stmt, Stmt::Nested(Vec::new()))];
                let res = insert_at_exits(
                    &mut one,
                    labels,
                    unlabeled,
                    r,
                    sites,
                    room,
                    nested_site,
                    in_loop,
                    depth + 1,
                );
                if let Some(x) = one.pop() {
                    **stmt = x;
                }
                res?;
            }
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. }
            | Stmt::For { body, .. } => {
                insert_at_exits(
                    body,
                    labels,
                    false,
                    r,
                    sites,
                    room,
                    nested_site,
                    true,
                    depth + 1,
                )?;
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    insert_at_exits(
                        &mut c.body,
                        labels,
                        false,
                        r,
                        sites,
                        room,
                        nested_site,
                        true,
                        depth + 1,
                    )?;
                }
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                if exits_in(body, unlabeled) {
                    return None;
                }
                if let Some(f) = finally {
                    if exits_in(f, unlabeled)
                        || catches.iter().any(|c| exits_in(&c.body, unlabeled))
                    {
                        return None;
                    }
                } else {
                    for c in catches {
                        insert_at_exits(
                            &mut c.body,
                            labels,
                            unlabeled,
                            r,
                            sites,
                            room,
                            nested_site,
                            in_loop,
                            depth + 1,
                        )?;
                    }
                }
            }
            Stmt::Synchronized { body, .. } if exits_in(body, unlabeled) => return None,
            _ => {}
        }
        i += 1;
    }
    Some(())
}

/// Replaces every `break from` in `s` by `break to`.
fn retarget_all(s: &mut Stmt, from: LabelId, to: LabelId) {
    let mut one = vec![std::mem::replace(s, Stmt::Nested(Vec::new()))];
    let _ = walk::rewrite_stmt_lists(&mut one, |l| {
        let mut c = false;
        for x in l.iter_mut() {
            if matches!(x, Stmt::Break(Some(l)) if *l == from) {
                *x = Stmt::Break(Some(to));
                c = true;
            }
        }
        c
    });
    let _ = walk::rewrite_exprs(&mut one, |e| {
        if let ExprKind::Elvis { default, .. } = &mut e.kind {
            if matches!(**default, ElvisDefault::Break(Some(l)) if l == from) {
                **default = ElvisDefault::Break(Some(to));
                return true;
            }
        }
        false
    });
    if let Some(x) = one.pop() {
        *s = x;
    }
}

/// Replaces every `break from` directly in the loop or switch body `stmts` (outside nested
/// loops and switches) by `break`; `false` when one lies deeper.
fn retarget_innermost(stmts: &mut [Stmt], from: LabelId, depth: usize) -> bool {
    if depth > WALK_DEPTH {
        return false;
    }
    for s in stmts.iter_mut() {
        if matches!(s, Stmt::Break(Some(l)) if *l == from) {
            *s = Stmt::Break(None);
            continue;
        }
        if is_loop(s) || matches!(s, Stmt::Switch { .. }) {
            if names_label(std::slice::from_ref(s), from) {
                return false;
            }
            continue;
        }
        let mut ok = true;
        walk::stmt_parts_mut(s, &mut |p| match p {
            PartMut::Stmts(l) => ok &= retarget_innermost(l, from, depth + 1),
            PartMut::Stmt(inner) => {
                ok &= retarget_innermost(std::slice::from_mut(inner), from, depth + 1);
            }
            PartMut::Expr(e) => {
                let mut found = false;
                let w = walk::for_each_expr_in(e, &mut |x| {
                    if let ExprKind::Elvis { default, .. } = &x.kind {
                        if matches!(**default, ElvisDefault::Break(Some(l)) if l == from) {
                            found = true;
                        }
                    }
                });
                if found || w.truncated {
                    ok = false;
                }
            }
        });
        if !ok {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::Literal;

    fn b(i: u32) -> Expr {
        Expr::local(LocalId(i), JType::BOOLEAN)
    }

    fn call(i: i32) -> Stmt {
        Stmt::Expr(Expr::lit(Literal::Int(i), JType::INT))
    }

    fn brk(l: u32) -> Stmt {
        Stmt::Break(Some(LabelId(l)))
    }

    fn if_(c: Expr, then: Vec<Stmt>, else_: Vec<Stmt>) -> Stmt {
        Stmt::If {
            cond: c,
            then,
            else_,
        }
    }

    fn run(body: Vec<Stmt>) -> Option<Vec<Stmt>> {
        let symbols = dexrs_model::Symbols::new();
        let mut e = Elim {
            locals: &[],
            symbols: &symbols,
            ret: None,
            label: LabelId(0),
            limit: dexrs_ast::MAX_DEPTH,
            conts: Vec::new(),
            work: 0,
            finals: Vec::new(),
            has_expr_break: true,
        };
        let (out, _) = e.process(body, None, 0)?;
        (e.copies_allowed() && !names_label(&out, LabelId(0))).then_some(out)
    }

    #[test]
    fn a_break_ending_a_then_branch_takes_the_rest_into_the_else() {
        // L: { if (a) { 1; break L; } 2; }  ->  if (a) { 1; } else { 2; }
        let out = run(vec![if_(b(0), vec![call(1), brk(0)], vec![]), call(2)]).unwrap();
        assert_eq!(out, vec![if_(b(0), vec![call(1)], vec![call(2)])]);
    }

    #[test]
    fn nested_ifs_merge_before_the_rest_moves() {
        // L: { if (a) { if (c) { 1; break L; } } 2; }  ->  if (a && c) { 1; } else { 2; }
        let out = run(vec![
            if_(b(0), vec![if_(b(1), vec![call(1), brk(0)], vec![])], vec![]),
            call(2),
        ])
        .unwrap();
        let [Stmt::If { cond, then, else_ }] = out.as_slice() else {
            panic!("{out:?}");
        };
        assert!(matches!(
            cond.kind,
            ExprKind::Binary {
                op: JBinOp::CondAnd,
                ..
            }
        ));
        assert_eq!(then, &vec![call(1)]);
        assert_eq!(else_, &vec![call(2)]);
    }

    #[test]
    fn a_short_tail_is_copied_to_every_fall_through() {
        // L: { if (a) { 0; if (c) { 1; break L; } } 2; }
        //   -> if (a) { 0; if (c) { 1; } else { 2; } } else { 2; }
        let out = run(vec![
            if_(
                b(0),
                vec![call(0), if_(b(1), vec![call(1), brk(0)], vec![])],
                vec![],
            ),
            call(2),
        ])
        .unwrap();
        assert_eq!(
            out,
            vec![if_(
                b(0),
                vec![call(0), if_(b(1), vec![call(1)], vec![call(2)])],
                vec![call(2)]
            )]
        );
    }

    #[test]
    fn a_long_tail_is_not_copied() {
        let out = run(vec![
            if_(
                b(0),
                vec![call(0), if_(b(1), vec![call(1), brk(0)], vec![])],
                vec![],
            ),
            call(2),
            call(3),
            call(4),
        ]);
        assert!(out.is_none());
    }

    #[test]
    fn a_break_inside_a_loop_or_try_refuses() {
        let lp = Stmt::While {
            cond: b(0),
            body: vec![brk(0)],
            label: None,
        };
        assert!(run(vec![lp, call(1)]).is_none());
        let tr = Stmt::Try {
            resources: vec![],
            body: vec![if_(b(0), vec![brk(0)], vec![])],
            catches: vec![],
            finally: Some(vec![call(9)]),
        };
        assert!(run(vec![tr, call(1)]).is_none());
    }

    #[test]
    fn holders_take_what_follows_them_from_the_last_to_the_first() {
        // L: { 0; if (a) { 1; break L; } 2; if (c) { 3; break L; } 4; }
        //   -> 0; if (a) { 1; } else { 2; if (c) { 3; } else { 4; } }
        let out = run(vec![
            call(0),
            if_(b(0), vec![call(1), brk(0)], vec![]),
            call(2),
            if_(b(1), vec![call(3), brk(0)], vec![]),
            call(4),
        ])
        .unwrap();
        assert_eq!(
            out,
            vec![
                call(0),
                if_(
                    b(0),
                    vec![call(1)],
                    vec![call(2), if_(b(1), vec![call(3)], vec![call(4)])]
                )
            ]
        );
        // A bare `break L` ends the list: what follows is dropped, and the holders before it
        // take only what lies between.
        let out = run(vec![
            if_(b(0), vec![call(1), brk(0)], vec![]),
            call(2),
            brk(0),
            call(9),
        ])
        .unwrap();
        assert_eq!(out, vec![if_(b(0), vec![call(1)], vec![call(2)])]);
    }

    #[test]
    fn a_flat_list_of_thousands_of_holders_is_refused_without_recursing() {
        // L: { if (a) { k; break L; } (x 5,000) -1; }: each `if` would nest the rest one
        // level deeper, past what a body may nest. Run on a 2 MiB stack, a rayon worker's:
        // the list is not recursed over (one frame per statement overflowed it).
        let worker = std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            let mut body: Vec<Stmt> = (0..5_000)
                .map(|k| if_(b(0), vec![call(k), brk(0)], vec![]))
                .collect();
            body.push(call(-1));
            let refused = run(body).is_none();
            // Up to the bound, the same chain is rewritten.
            let mut short: Vec<Stmt> = (0..50)
                .map(|k| if_(b(0), vec![call(k), brk(0)], vec![]))
                .collect();
            short.push(call(-1));
            let out = run(short);
            (refused, out.map(|o| walk::nesting(&o, WALK_DEPTH)))
        });
        let (refused, short) = worker.unwrap().join().unwrap();
        assert!(refused);
        assert!(
            short.is_some_and(|n| n > 50 && n <= dexrs_ast::MAX_DEPTH),
            "{short:?}"
        );
    }

    #[test]
    fn a_tail_that_cannot_be_reached_is_not_appended() {
        // L: { if (a) { return; } else { 1; break L; } }
        let out = run(vec![if_(
            b(0),
            vec![Stmt::Return(None)],
            vec![call(1), brk(0)],
        )])
        .unwrap();
        assert_eq!(
            out,
            vec![if_(b(0), vec![Stmt::Return(None)], vec![call(1)])]
        );
    }

    #[test]
    fn jumps_to_the_innermost_loop_lose_their_label() {
        let mut body = vec![Stmt::While {
            cond: b(0),
            body: vec![
                if_(b(1), vec![Stmt::Break(Some(LabelId(5)))], vec![]),
                Stmt::Continue(Some(LabelId(5))),
                Stmt::Switch {
                    subject: Expr::local(LocalId(2), JType::INT),
                    cases: vec![dexrs_ast::Case {
                        labels: vec![],
                        is_default: true,
                        body: vec![
                            Stmt::Break(Some(LabelId(5))),
                            Stmt::Continue(Some(LabelId(5))),
                        ],
                    }],
                },
            ],
            label: Some(LabelId(5)),
        }];
        assert!(unlabel_jumps(&mut body));
        let Stmt::While { body: inner, .. } = &body[0] else {
            panic!()
        };
        assert_eq!(inner[1], Stmt::Continue(None));
        let Stmt::Switch { cases, .. } = &inner[2] else {
            panic!()
        };
        // The break inside the switch leaves the loop: its label stays; the continue's
        // innermost loop is the loop.
        assert_eq!(
            cases[0].body,
            vec![Stmt::Break(Some(LabelId(5))), Stmt::Continue(None)]
        );
        let mut s = body.remove(0);
        // The label is still used by the break in the switch.
        assert!(matches!(drop_unused_label(&mut s), Dropped::Nothing));
    }

    #[test]
    fn elvis_break_preserves_label_and_for_in_drops_unused_label() {
        let l7 = LabelId(7);
        let mut while_with_elvis = Stmt::While {
            cond: b(0),
            body: vec![Stmt::Expr(Expr::synth(
                ExprKind::Elvis {
                    value: Box::new(Expr::local(LocalId(0), JType::INT)),
                    default: Box::new(ElvisDefault::Break(Some(l7))),
                },
                JType::INT,
            ))],
            label: Some(l7),
        };
        // L@ while (...) { a ?: break@L } must NOT drop L while break@L still names it.
        assert!(matches!(
            drop_unused_label(&mut while_with_elvis),
            Dropped::Nothing
        ));

        let mut for_in_unused = Stmt::ForIn {
            var: LocalId(1),
            range: Expr::local(LocalId(0), JType::INT),
            body: vec![call(1)],
            label: Some(l7),
        };
        assert!(matches!(
            drop_unused_label(&mut for_in_unused),
            Dropped::Label
        ));
        assert!(matches!(for_in_unused, Stmt::ForIn { label: None, .. }));
    }
}
