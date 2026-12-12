//! Helpers the control-flow tidy passes share: a bounded walk over every statement list of
//! a body with what the passes need to know about each list's place, label and jump queries,
//! the scope check a move of declarations needs, and the negation of a condition.

use std::collections::BTreeMap;

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JType, JUnOp, LabelId, LambdaBody, Literal, LocalDecl, LocalId,
    NameHint, Stmt,
};
use dexrs_model::Symbols;

use crate::walk::{self, PartMut, WALK_DEPTH};

/// Where a statement list sits: what the passes that move statements into or out of it must
/// respect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListKind {
    /// The top-level list of a method body (or of a synthesised method).
    Body,
    /// The block body of a lambda.
    Lambda,
    /// A case group of a `switch`: the scope of a declaration in it runs on into the next
    /// groups (JLS §6.3), so nothing is moved into or out of such a list's top level.
    Case,
    /// A `for` initialiser: declarations only, never rewritten.
    ForInit,
    /// Any other nested list (an `if` arm, a loop body, a block, a `try` part, ...).
    Nested,
}

/// A statement list as the walk hands it to a rewrite.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ListAt {
    /// What the list is.
    pub(crate) kind: ListKind,
    /// The levels of statements and expressions that enclose the list's statements (each
    /// counted as [`dexrs_ast::verify()`] counts nesting): a statement of the list sits at
    /// level `depth + 1`.
    pub(crate) depth: usize,
    /// Whether the list lies in the block body of a lambda (its `return` is the lambda's).
    pub(crate) in_lambda: bool,
}

impl ListAt {
    /// Whether a rewrite that leaves `stmts` in the list keeps the body within
    /// [`dexrs_ast::MAX_DEPTH`], or makes it no deeper than `before` levels.
    pub(crate) fn fits(&self, stmts: &[Stmt], before: usize) -> bool {
        let after = self.depth.saturating_add(walk::nesting(stmts, WALK_DEPTH));
        after <= dexrs_ast::MAX_DEPTH || after <= before
    }

    /// The nesting of the list `stmts` at this place, before a rewrite.
    pub(crate) fn nesting_of(&self, stmts: &[Stmt]) -> usize {
        self.depth.saturating_add(walk::nesting(stmts, WALK_DEPTH))
    }
}

/// Calls `f` on every statement list of `stmts` (the list itself last), innermost first,
/// lists of block lambdas included, with where each list sits. `f` returns whether it
/// changed the list. Returns whether some call changed something and whether the walk
/// stopped at [`WALK_DEPTH`] somewhere (lists past it are not visited).
pub(crate) fn rewrite_lists(
    stmts: &mut Vec<Stmt>,
    kind: ListKind,
    f: &mut impl FnMut(&mut Vec<Stmt>, ListAt) -> bool,
) -> (bool, bool) {
    let mut st = WalkState::default();
    list(
        stmts,
        ListAt {
            kind,
            depth: 0,
            in_lambda: kind == ListKind::Lambda,
        },
        f,
        &mut st,
    );
    (st.changed, st.truncated)
}

#[derive(Default)]
struct WalkState {
    changed: bool,
    truncated: bool,
}

fn list(
    stmts: &mut Vec<Stmt>,
    at: ListAt,
    f: &mut impl FnMut(&mut Vec<Stmt>, ListAt) -> bool,
    st: &mut WalkState,
) {
    if at.depth > WALK_DEPTH {
        st.truncated = true;
        return;
    }
    for s in stmts.iter_mut() {
        stmt(s, at.depth.saturating_add(1), at.in_lambda, f, st);
    }
    st.changed |= f(stmts, at);
}

fn nested(depth: usize, in_lambda: bool, kind: ListKind) -> ListAt {
    ListAt {
        kind,
        depth,
        in_lambda,
    }
}

fn stmt(
    s: &mut Stmt,
    depth: usize,
    in_lambda: bool,
    f: &mut impl FnMut(&mut Vec<Stmt>, ListAt) -> bool,
    st: &mut WalkState,
) {
    if depth > WALK_DEPTH {
        st.truncated = true;
        return;
    }
    let kind_of = |s: &Stmt| match s {
        Stmt::Switch { .. } => ListKind::Case,
        _ => ListKind::Nested,
    };
    let lists_kind = kind_of(s);
    let is_for = matches!(s, Stmt::For { .. });
    // A `for` lists its initialiser first; every other statement's lists are of one kind.
    let mut first_list = true;
    walk::stmt_parts_mut(s, &mut |p| match p {
        PartMut::Stmts(l) => {
            let kind = if is_for && first_list {
                ListKind::ForInit
            } else {
                lists_kind
            };
            first_list = false;
            list(l, nested(depth, in_lambda, kind), f, st);
        }
        PartMut::Stmt(inner) => stmt(inner, depth.saturating_add(1), in_lambda, f, st),
        PartMut::Expr(e) => expr(e, depth.saturating_add(1), in_lambda, f, st),
    });
}

fn expr(
    e: &mut Expr,
    depth: usize,
    in_lambda: bool,
    f: &mut impl FnMut(&mut Vec<Stmt>, ListAt) -> bool,
    st: &mut WalkState,
) {
    if depth > WALK_DEPTH {
        st.truncated = true;
        return;
    }
    let enters_lambda = matches!(e.kind, ExprKind::Lambda { .. } | ExprKind::KLambda(_));
    let is_block_lambda = matches!(
        e.kind,
        ExprKind::Lambda {
            body: LambdaBody::Block(_),
            ..
        } | ExprKind::KLambda(_)
    );
    let child_in_lambda = in_lambda || enters_lambda;
    walk::expr_parts_mut(e, &mut |p| match p {
        PartMut::Expr(x) => expr(x, depth.saturating_add(1), child_in_lambda, f, st),
        PartMut::Stmts(l) => {
            let kind = if is_block_lambda {
                ListKind::Lambda
            } else {
                ListKind::Nested
            };
            list(l, nested(depth, child_in_lambda, kind), f, st);
        }
        PartMut::Stmt(s) => stmt(s, depth.saturating_add(1), child_in_lambda, f, st),
    });
}

// ---------------------------------------------------------------------------------------
// Labels and jumps

/// Whether some statement of `stmts` (nested ones and those of block lambdas included)
/// satisfies `pred`; a walk cut short answers yes. The passes ask it before copying a body,
/// so that a body holding nothing they rewrite costs one read-only walk.
pub(crate) fn any_stmt(stmts: &[Stmt], pred: impl FnMut(&Stmt) -> bool) -> bool {
    walk::any_stmt(stmts, pred)
}

/// Whether `stmts` hold a jump to `label`, `break` or `continue` (a walk cut short answers
/// yes). Short-circuits immediately on the first match.
pub(crate) fn names_label(stmts: &[Stmt], label: LabelId) -> bool {
    fn in_stmts(stmts: &[Stmt], label: LabelId, depth: usize) -> bool {
        if depth > WALK_DEPTH {
            return true;
        }
        for s in stmts {
            if matches!(s, Stmt::Break(Some(l)) | Stmt::Continue(Some(l)) if *l == label) {
                return true;
            }
            let mut hit = false;
            walk::stmt_parts(s, &mut |p| {
                if !hit {
                    hit = match p {
                        walk::Part::Stmts(l) => in_stmts(l, label, depth + 1),
                        walk::Part::Expr(e) => in_expr(e, label, depth + 1),
                    };
                }
            });
            if hit {
                return true;
            }
        }
        false
    }
    fn in_expr(e: &Expr, label: LabelId, depth: usize) -> bool {
        if depth > WALK_DEPTH {
            return true;
        }
        if let ExprKind::Elvis { default, .. } = &e.kind {
            if matches!(
                **default,
                ElvisDefault::Break(Some(l)) | ElvisDefault::Continue(Some(l)) if l == label
            ) {
                return true;
            }
        }
        let mut hit = false;
        walk::expr_parts(e, &mut |p| {
            if !hit {
                hit = match p {
                    walk::Part::Expr(x) => in_expr(x, label, depth + 1),
                    walk::Part::Stmts(l) => in_stmts(l, label, depth + 1),
                };
            }
        });
        hit
    }
    in_stmts(stmts, label, 0)
}

/// What a jump out of a statement list may target, for [`jumps_out`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoopTarget<'a> {
    /// The labels the loop (or switch) carries.
    pub(crate) labels: &'a [LabelId],
    /// Whether it is a loop (a `continue` may target it), not a switch.
    pub(crate) is_loop: bool,
}

/// Whether `stmts`, taken as statements directly inside the loop (or switch) `target`,
/// hold a `break` or `continue` that targets it: an unlabeled one outside every loop (and,
/// for `break`, every switch) nested in `stmts`, or one naming one of its labels. A walk cut
/// short answers yes. Lambda bodies are not searched: no jump crosses them.
pub(crate) fn jumps_out(stmts: &[Stmt], target: LoopTarget<'_>, continues_only: bool) -> bool {
    jumps_at(stmts, target, continues_only, false, false, 0)
}

/// Whether `stmts`, directly inside the loop or switch `target`, hold a `break` that leaves
/// it (an unlabeled one outside nested loops and switches, or one naming its labels); a
/// walk cut short answers yes.
pub(crate) fn breaks_only(stmts: &[Stmt], target: LoopTarget<'_>) -> bool {
    breaks_at(stmts, target.labels, false, 0)
}

fn breaks_at(stmts: &[Stmt], labels: &[LabelId], nested: bool, depth: usize) -> bool {
    if depth > WALK_DEPTH {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Break(None) if !nested => return true,
            Stmt::Break(Some(l)) if labels.contains(l) => return true,
            _ => {}
        }
        let inner = nested || is_loop(s) || matches!(s, Stmt::Switch { .. });
        let mut hit = false;
        walk::stmt_parts(s, &mut |p| match p {
            walk::Part::Stmts(l) => {
                hit = hit || breaks_at(l, labels, inner, depth + 1);
            }
            walk::Part::Expr(e) => {
                hit = hit || breaks_at_expr(e, labels, nested, depth + 1);
            }
        });
        if hit {
            return true;
        }
    }
    false
}

fn breaks_at_expr(e: &Expr, labels: &[LabelId], nested: bool, depth: usize) -> bool {
    if depth > WALK_DEPTH {
        return true;
    }
    if matches!(e.kind, ExprKind::Lambda { .. } | ExprKind::KLambda(_)) {
        return false;
    }
    if let ExprKind::Elvis { default, .. } = &e.kind {
        match **default {
            ElvisDefault::Break(None) if !nested => return true,
            ElvisDefault::Break(Some(l)) if labels.contains(&l) => return true,
            _ => {}
        }
    }
    let mut hit = false;
    walk::expr_parts(e, &mut |p| match p {
        walk::Part::Expr(x) => {
            hit = hit || breaks_at_expr(x, labels, nested, depth + 1);
        }
        walk::Part::Stmts(l) => {
            hit = hit || breaks_at(l, labels, nested, depth + 1);
        }
    });
    hit
}

fn jumps_at(
    stmts: &[Stmt],
    t: LoopTarget<'_>,
    continues_only: bool,
    in_loop: bool,
    in_switch: bool,
    depth: usize,
) -> bool {
    if depth > WALK_DEPTH {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Break(None) if !continues_only && !in_loop && !in_switch => return true,
            Stmt::Continue(None) if t.is_loop && !in_loop => return true,
            Stmt::Break(Some(l)) if !continues_only && t.labels.contains(l) => return true,
            Stmt::Continue(Some(l)) if t.labels.contains(l) => return true,
            _ => {}
        }
        let (lp, sw) = if is_loop(s) {
            (true, in_switch)
        } else if matches!(s, Stmt::Switch { .. }) {
            (in_loop, true)
        } else {
            (in_loop, in_switch)
        };
        let mut hit = false;
        walk::stmt_parts(s, &mut |p| match p {
            walk::Part::Stmts(l) => {
                hit = hit || jumps_at(l, t, continues_only, lp, sw, depth + 1);
            }
            walk::Part::Expr(e) => {
                hit = hit || jumps_at_expr(e, t, continues_only, in_loop, in_switch, depth + 1);
            }
        });
        if hit {
            return true;
        }
    }
    false
}

fn jumps_at_expr(
    e: &Expr,
    t: LoopTarget<'_>,
    continues_only: bool,
    in_loop: bool,
    in_switch: bool,
    depth: usize,
) -> bool {
    if depth > WALK_DEPTH {
        return true;
    }
    if matches!(e.kind, ExprKind::Lambda { .. } | ExprKind::KLambda(_)) {
        return false;
    }
    if let ExprKind::Elvis { default, .. } = &e.kind {
        match **default {
            ElvisDefault::Break(None) if !continues_only && !in_loop && !in_switch => return true,
            ElvisDefault::Continue(None) if t.is_loop && !in_loop => return true,
            ElvisDefault::Break(Some(l)) if !continues_only && t.labels.contains(&l) => {
                return true;
            }
            ElvisDefault::Continue(Some(l)) if t.labels.contains(&l) => return true,
            _ => {}
        }
    }
    let mut hit = false;
    walk::expr_parts(e, &mut |p| match p {
        walk::Part::Expr(x) => {
            hit = hit || jumps_at_expr(x, t, continues_only, in_loop, in_switch, depth + 1);
        }
        walk::Part::Stmts(l) => {
            hit = hit || jumps_at(l, t, continues_only, in_loop, in_switch, depth + 1);
        }
    });
    hit
}

/// Whether `stmts` store into one of `locals` anywhere (a walk cut short answers yes).
pub(crate) fn writes_any(stmts: &[Stmt], locals: &[LocalId]) -> bool {
    if locals.is_empty() {
        return false;
    }
    writes_where(stmts, |l| locals.contains(&l))
}

/// Whether `stmts` store into a local `pred` accepts anywhere (a walk cut short answers
/// yes). The walk is the only work: `pred` is asked once per store.
pub(crate) fn writes_where(stmts: &[Stmt], mut pred: impl FnMut(LocalId) -> bool) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr(stmts, &mut |e| {
        if hit {
            return;
        }
        let target = match &e.kind {
            ExprKind::Assign { target, .. } => Some(&**target),
            ExprKind::Unary { op, e: x } if op.is_increment() => Some(&**x),
            _ => None,
        };
        hit = target.and_then(walk::as_local).is_some_and(&mut pred);
    });
    hit || w.truncated
}

/// Removes the elements at positions `gone` (ascending; repeats and positions past the end
/// count once or not at all) from `v` in one pass: each element from the first removed
/// one on moves once, however many go. Returns how many elements the pass visited.
pub(crate) fn remove_sorted<T>(v: &mut Vec<T>, gone: &[usize]) -> usize {
    let Some(&from) = gone.first() else {
        return 0;
    };
    if from >= v.len() {
        return 0;
    }
    let tail = v.split_off(from);
    let visited = tail.len();
    let mut next = gone.iter().copied().peekable();
    for (i, x) in tail.into_iter().enumerate() {
        let at = from.saturating_add(i);
        let mut removed = false;
        while let Some(&g) = next.peek() {
            if g > at {
                break;
            }
            removed |= g == at;
            next.next();
        }
        if !removed {
            v.push(x);
        }
    }
    visited
}

/// The labels a loop or switch statement carries: its own `label` field.
pub(crate) fn own_label(s: &Stmt) -> Option<LabelId> {
    match s {
        Stmt::While { label, .. }
        | Stmt::DoWhile { label, .. }
        | Stmt::For { label, .. }
        | Stmt::ForEach { label, .. }
        | Stmt::ForIn { label, .. } => *label,
        _ => None,
    }
}

/// Whether `s` is a loop.
pub(crate) const fn is_loop(s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::ForIn { .. }
    )
}

// ---------------------------------------------------------------------------------------
// Declarations and scopes

/// The locals `stmts` declare anywhere (declarations, `for` and for-each variables, catch
/// parameters, resources, lambda parameters); `None` when the walk was cut short.
pub(crate) fn declared_deep(stmts: &[Stmt]) -> Option<Vec<LocalId>> {
    let (out, w) = declared_walk(stmts);
    (!w.truncated).then_some(out)
}

/// [`declared_deep`] with what the walk saw.
fn declared_walk(stmts: &[Stmt]) -> (Vec<LocalId>, walk::Walked) {
    let out = std::cell::RefCell::new(Vec::new());
    let w = walk::for_each_node(
        stmts,
        &mut |s| match s {
            Stmt::Declare { local, .. } => out.borrow_mut().push(*local),
            Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => out.borrow_mut().push(*var),
            Stmt::Try {
                resources, catches, ..
            } => {
                let mut o = out.borrow_mut();
                o.extend(
                    resources
                        .iter()
                        .filter(|r| r.init.is_some())
                        .map(|r| r.local),
                );
                o.extend(catches.iter().map(|c| c.param));
            }
            _ => {}
        },
        &mut |e| match &e.kind {
            ExprKind::Lambda { params, .. } => {
                out.borrow_mut().extend(params.iter().copied());
            }
            ExprKind::KLambda(kl) => {
                out.borrow_mut().extend(kl.params.iter().map(|p| p.local));
            }
            ExprKind::When(wx) => {
                if let Some(b) = wx.subject.as_ref().and_then(|s| s.binding) {
                    out.borrow_mut().push(b);
                }
            }
            ExprKind::TryExpr { catches, .. } => {
                out.borrow_mut().extend(catches.iter().map(|c| c.param));
            }
            _ => {}
        },
    );
    (out.into_inner(), w)
}

/// The text of a local's name hint.
fn hint_text<'a>(d: &'a LocalDecl, symbols: &'a Symbols) -> Option<&'a str> {
    match d.name_hint.as_ref()? {
        NameHint::Dex(s) => symbols.get_string(*s),
        NameHint::User(p)
        | NameHint::Proposed(p)
        | NameHint::Metadata(p)
        | NameHint::DebugMetadata(p)
        | NameHint::Intrinsic(p)
        | NameHint::ToString(p) => Some(p),
    }
}

/// The name the program gave local `l` (debug information, a proposal), if any.
pub(crate) fn hint_of<'a>(
    locals: &'a [LocalDecl],
    symbols: &'a Symbols,
    l: LocalId,
) -> Option<&'a str> {
    hint_text(locals.get(l.index())?, symbols)
}

/// The locals declared in the statements that follow a point of a statement list (anywhere
/// in them, as [`declared_deep`] finds them), kept as counts so that statements can be
/// added and removed one at a time as a pass moves the point along the list: the scope
/// check of a move of declarations ([`may_widen`](Self::may_widen)) then costs no walk of
/// its own, and each statement of the list is walked a bounded number of times however
/// many moves the list sees.
pub(crate) struct DeclaredAfter<'a> {
    locals: &'a [LocalDecl],
    symbols: &'a Symbols,
    /// How many declarations of each local the statements hold.
    ids: BTreeMap<LocalId, u32>,
    /// How many of the declared locals carry each name the program gave.
    names: BTreeMap<&'a str, u32>,
    /// How many of the statements the walk could not see whole.
    cut: u32,
}

impl<'a> DeclaredAfter<'a> {
    /// No statements yet, over the body's local table `locals` and the program's
    /// `symbols` (for names).
    pub(crate) const fn new(locals: &'a [LocalDecl], symbols: &'a Symbols) -> Self {
        Self {
            locals,
            symbols,
            ids: BTreeMap::new(),
            names: BTreeMap::new(),
            cut: 0,
        }
    }

    /// Counts the statements `stmts` in (`add`) or out; `charge` is offered the work of
    /// the walks and answers whether there was fuel for it.
    fn update(&mut self, stmts: &[Stmt], add: bool, charge: impl FnOnce(u64) -> bool) -> bool {
        let mut work = 0u64;
        for s in stmts {
            // One walk per statement, so that removing a statement takes back exactly what
            // adding it counted, a walk cut short included.
            let (declared, w) = declared_walk(std::slice::from_ref(s));
            work = work.saturating_add(w.nodes as u64).saturating_add(1);
            if w.truncated {
                self.cut = step(self.cut, add);
            }
            for l in declared {
                bump(&mut self.ids, l, add);
                if let Some(n) = self
                    .locals
                    .get(l.index())
                    .and_then(|d| hint_text(d, self.symbols))
                {
                    bump(&mut self.names, n, add);
                }
            }
        }
        charge(work)
    }

    /// Counts `stmts` in; `false` when `charge` had no fuel for the walk.
    pub(crate) fn add(&mut self, stmts: &[Stmt], charge: impl FnOnce(u64) -> bool) -> bool {
        self.update(stmts, true, charge)
    }

    /// Counts `stmts` (counted in before) out; `false` when `charge` had no fuel for the
    /// walk.
    pub(crate) fn remove(&mut self, stmts: &[Stmt], charge: impl FnOnce(u64) -> bool) -> bool {
        self.update(stmts, false, charge)
    }

    /// Whether the declarations at the top level of `moved` may take a scope that also
    /// covers the statements counted (those that follow them in the same list once moved):
    /// `moved` declares no local class at its top level, no local it declares there is
    /// declared again in them, and none whose name the program gave (debug information, a
    /// proposal) shares that name with a local they declare, which the printer would
    /// otherwise have to rename. A walk cut short refuses.
    pub(crate) fn may_widen(&self, moved: &[Stmt]) -> bool {
        let mut top = Vec::new();
        for s in moved {
            match s {
                Stmt::Declare { local, .. } => top.push(*local),
                Stmt::LocalClass(_) => return false,
                _ => {}
            }
        }
        if top.is_empty() {
            return true;
        }
        if self.cut > 0 || top.iter().any(|l| self.ids.contains_key(l)) {
            return false;
        }
        !top.iter()
            .filter_map(|l| self.locals.get(l.index()))
            .filter_map(|d| hint_text(d, self.symbols))
            .any(|n| self.names.contains_key(n))
    }
}

/// `n` one up (`add`) or down.
const fn step(n: u32, add: bool) -> u32 {
    if add {
        n.saturating_add(1)
    } else {
        n.saturating_sub(1)
    }
}

/// The count of `key` one up (`add`) or down, dropped at zero.
fn bump<K: Ord>(counts: &mut BTreeMap<K, u32>, key: K, add: bool) {
    let n = counts.get(&key).copied().unwrap_or(0);
    let m = step(n, add);
    if m == 0 {
        counts.remove(&key);
    } else {
        counts.insert(key, m);
    }
}

/// Whether the declarations at the top level of `moved` declare something (a local or a
/// local class), so that a move of them needs the scope check of
/// [`DeclaredAfter::may_widen`].
pub(crate) fn declares_at_top(moved: &[Stmt]) -> bool {
    moved
        .iter()
        .any(|s| matches!(s, Stmt::Declare { .. } | Stmt::LocalClass(_)))
}

/// [`DeclaredAfter`] over the statements still to come of a list that a pass rebuilds from
/// the first statement to the last: the pass takes each statement off a stack of those to
/// come and may push statements back onto it (to be looked at next). The counts are of the
/// stack, made at the first query that needs them and kept up to date from then on, so each
/// statement is walked at most once in and once out.
pub(crate) struct Upcoming<'a> {
    counts: Option<DeclaredAfter<'a>>,
    locals: &'a [LocalDecl],
    symbols: &'a Symbols,
}

impl<'a> Upcoming<'a> {
    /// Nothing counted yet, over the body's local table `locals` and the program's
    /// `symbols` (for names).
    pub(crate) const fn new(locals: &'a [LocalDecl], symbols: &'a Symbols) -> Self {
        Self {
            counts: None,
            locals,
            symbols,
        }
    }

    /// `s` was taken off the stack; `false` when `charge` had no fuel for the walk.
    pub(crate) fn taken(&mut self, s: &Stmt, charge: impl FnOnce(u64) -> bool) -> bool {
        match &mut self.counts {
            Some(d) => d.remove(std::slice::from_ref(s), charge),
            None => true,
        }
    }

    /// `stmts` were pushed onto the stack; `false` when `charge` had no fuel for the walk.
    pub(crate) fn pushed(&mut self, stmts: &[Stmt], charge: impl FnOnce(u64) -> bool) -> bool {
        match &mut self.counts {
            Some(d) => d.add(stmts, charge),
            None => true,
        }
    }

    /// [`DeclaredAfter::may_widen`] for `moved` with the statements of `stack` (the ones to
    /// come, in any order) following them; `false` when `charge` had no fuel for the walk.
    pub(crate) fn may_widen(
        &mut self,
        moved: &[Stmt],
        stack: &[Stmt],
        charge: impl FnOnce(u64) -> bool,
    ) -> bool {
        if !declares_at_top(moved) {
            // Nothing declared, nothing to check.
            return true;
        }
        let mut ok = true;
        if self.counts.is_none() {
            let mut d = DeclaredAfter::new(self.locals, self.symbols);
            ok = d.add(stack, charge);
            self.counts = Some(d);
        }
        ok && self.counts.as_ref().is_some_and(|d| d.may_widen(moved))
    }
}

// ---------------------------------------------------------------------------------------
// Conditions

/// The negation of the condition `c`: the operand of a leading `!`, otherwise `!c`. The
/// expression tidy passes simplify `!(a == b)` and the like further.
pub(crate) fn negate(c: Expr) -> Expr {
    match c.kind {
        ExprKind::Unary { op: JUnOp::Not, e } => *e,
        ExprKind::Lit(Literal::Bool(b)) => {
            Expr::new(ExprKind::Lit(Literal::Bool(!b)), c.ty, c.prov)
        }
        kind => {
            let inner = Expr::new(kind, c.ty, c.prov);
            Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::Not,
                    e: Box::new(inner),
                },
                JType::BOOLEAN,
            )
        }
    }
}

/// The negation of the condition `c`, by De Morgan's laws when every operand of its `&&`
/// or `||` tree negates without a `!` left over: `!(a && b)` as `!a || !b` and `!(a || b)`
/// as `!a && !b` (each evaluates `b` exactly when the original does, and gives the negated
/// value), where an operand negates cleanly when it is a `!x`, a `boolean` literal, an
/// `==` or `!=`, or an integral or `char` comparison (a floating one keeps its `!`, NaN);
/// otherwise [`negate`]. The expression negations pass then writes `!(a < b)` as `a >= b`.
pub(crate) fn negate_cond(c: Expr) -> Expr {
    if de_morgan_clean(&c, 0) {
        de_morgan(c)
    } else {
        negate(c)
    }
}

/// Whether `c` negates without a `!` left over (see [`negate_cond`]).
fn de_morgan_clean(c: &Expr, depth: usize) -> bool {
    use dexrs_ast::JBinOp as B;
    if depth > WALK_DEPTH {
        return false;
    }
    let integral = |e: &Expr| {
        matches!(
            e.ty,
            JType::Prim(
                dexrs_model::Prim::Int
                    | dexrs_model::Prim::Long
                    | dexrs_model::Prim::Short
                    | dexrs_model::Prim::Byte
                    | dexrs_model::Prim::Char
            )
        )
    };
    match &c.kind {
        ExprKind::Unary { op: JUnOp::Not, .. }
        | ExprKind::Lit(Literal::Bool(_))
        | ExprKind::Binary {
            op: B::Eq | B::Ne, ..
        } => true,
        ExprKind::Binary {
            op: B::Lt | B::Le | B::Gt | B::Ge,
            l,
            r,
        } => integral(l) && integral(r),
        ExprKind::Binary {
            op: B::CondAnd | B::CondOr,
            l,
            r,
        } => de_morgan_clean(l, depth + 1) && de_morgan_clean(r, depth + 1),
        _ => false,
    }
}

/// The De Morgan negation of `c`, whose operands [`de_morgan_clean`] accepted.
fn de_morgan(c: Expr) -> Expr {
    use dexrs_ast::JBinOp as B;
    match c.kind {
        ExprKind::Binary {
            op: op @ (B::CondAnd | B::CondOr),
            l,
            r,
        } => {
            let flipped = if op == B::CondAnd {
                B::CondOr
            } else {
                B::CondAnd
            };
            Expr::new(
                ExprKind::Binary {
                    op: flipped,
                    l: Box::new(de_morgan(*l)),
                    r: Box::new(de_morgan(*r)),
                },
                c.ty,
                c.prov,
            )
        }
        kind => negate(Expr::new(kind, c.ty, c.prov)),
    }
}

/// Whether `e` is the literal `true`.
pub(crate) const fn is_true(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Lit(Literal::Bool(true)))
}

/// The value of a `boolean` literal.
pub(crate) const fn bool_lit(e: &Expr) -> Option<bool> {
    match e.kind {
        ExprKind::Lit(Literal::Bool(b)) => Some(b),
        _ => None,
    }
}

/// `a` and `b` are the same expression, provenance aside.
pub(crate) fn same_expr(a: &Expr, b: &Expr) -> bool {
    fn strip(e: &Expr) -> Expr {
        let mut x = e.clone();
        let _ = walk::rewrite_expr_tree(&mut x, |y| {
            y.prov = None;
            false
        });
        x
    }
    a.kind == b.kind && a.ty == b.ty && strip(a) == strip(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brk(l: u32) -> Stmt {
        Stmt::Break(Some(LabelId(l)))
    }

    fn declare(l: u32) -> Stmt {
        Stmt::Declare {
            local: LocalId(l),
            init: None,
        }
    }

    #[test]
    fn declarations_after_a_point_are_counted_in_and_out() {
        let mut locals = vec![LocalDecl::var(JType::INT); 4];
        locals[2].name_hint = Some(NameHint::Proposed("x".into()));
        locals[3].name_hint = Some(NameHint::Proposed("x".into()));
        let symbols = Symbols::new();
        let mut d = DeclaredAfter::new(&locals, &symbols);
        // { int l1; } and int l2 ("x") follow.
        let later = [Stmt::Nested(vec![declare(1)]), declare(2)];
        assert!(d.add(&later, |_| true));
        assert!(!d.may_widen(&[declare(1)]));
        // l3 shares the name "x" with l2.
        assert!(!d.may_widen(&[declare(3)]));
        assert!(d.may_widen(&[declare(0)]));
        // Nothing declared, nothing to check.
        assert!(d.may_widen(&[Stmt::Break(None)]));
        assert!(d.remove(&later[..1], |_| true));
        assert!(d.may_widen(&[declare(1)]));
        assert!(d.remove(&later[1..], |_| true));
        assert!(d.may_widen(&[declare(3)]));
        // A charge that fails is reported.
        assert!(!d.add(&later, |_| false));
        // The stack of statements to come: counted at the first query that needs it.
        let mut up = Upcoming::new(&locals, &symbols);
        let mut stack = vec![declare(2), declare(1)];
        assert!(!up.may_widen(&[declare(1)], &stack, |_| true));
        let taken = stack.pop().unwrap();
        assert!(up.taken(&taken, |_| true));
        assert!(up.may_widen(&[declare(1)], &stack, |_| true));
        assert!(up.pushed(&[declare(1)], |_| true));
        assert!(!up.may_widen(&[declare(1)], &stack, |_| true));
    }

    #[test]
    fn sorted_positions_are_removed_in_one_pass() {
        let mut v: Vec<u32> = (0..10).collect();
        // Repeats count once, positions past the end not at all.
        assert_eq!(remove_sorted(&mut v, &[2, 3, 3, 7, 12]), 8);
        assert_eq!(v, [0, 1, 4, 5, 6, 8, 9]);
        assert_eq!(remove_sorted(&mut v, &[]), 0);
        assert_eq!(remove_sorted(&mut v, &[7]), 0);
        assert_eq!(remove_sorted(&mut v, &[6]), 1);
        assert_eq!(v, [0, 1, 4, 5, 6, 8]);
        assert_eq!(remove_sorted(&mut v, &[0, 1, 2, 3, 4, 5]), 6);
        assert!(v.is_empty());
    }

    #[test]
    fn stores_into_chosen_locals_are_found() {
        let store = |l: u32| {
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::local(LocalId(l), JType::INT)),
                    op: None,
                    value: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                },
                JType::INT,
            ))
        };
        let stmts = [store(1), Stmt::Nested(vec![store(4)])];
        assert!(writes_where(&stmts, |l| l == LocalId(4)));
        assert!(!writes_where(&stmts, |l| l == LocalId(2)));
        assert!(writes_any(&stmts, &[LocalId(1)]));
        assert!(!writes_any(&stmts, &[]));
    }

    #[test]
    fn negation_strips_a_leading_not() {
        let x = Expr::local(LocalId(0), JType::BOOLEAN);
        let n = negate(x.clone());
        assert!(matches!(n.kind, ExprKind::Unary { op: JUnOp::Not, .. }));
        assert_eq!(negate(n), x);
        let t = Expr::lit(Literal::Bool(true), JType::BOOLEAN);
        assert_eq!(bool_lit(&negate(t)), Some(false));
    }

    #[test]
    fn jumps_out_of_a_loop_body() {
        let labels = [LabelId(3)];
        let t = LoopTarget {
            labels: &labels,
            is_loop: true,
        };
        // A plain break targets the loop; one inside a nested loop does not.
        assert!(jumps_out(&[Stmt::Break(None)], t, false));
        assert!(!jumps_out(&[Stmt::Break(None)], t, true));
        let inner = Stmt::While {
            cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
            body: vec![Stmt::Break(None), Stmt::Continue(None)],
            label: None,
        };
        assert!(!jumps_out(std::slice::from_ref(&inner), t, false));
        // A labeled one does, from any depth.
        let deep = Stmt::While {
            cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
            body: vec![brk(3)],
            label: None,
        };
        assert!(jumps_out(std::slice::from_ref(&deep), t, false));
        assert!(!jumps_out(std::slice::from_ref(&deep), t, true));
        // A switch hides an unlabeled break but not an unlabeled continue.
        let sw = Stmt::Switch {
            subject: Expr::local(LocalId(0), JType::INT),
            cases: vec![dexrs_ast::Case {
                labels: vec![],
                is_default: true,
                body: vec![Stmt::Break(None)],
            }],
        };
        assert!(!jumps_out(std::slice::from_ref(&sw), t, false));
        let sw2 = Stmt::Switch {
            subject: Expr::local(LocalId(0), JType::INT),
            cases: vec![dexrs_ast::Case {
                labels: vec![],
                is_default: true,
                body: vec![Stmt::Continue(None)],
            }],
        };
        assert!(jumps_out(std::slice::from_ref(&sw2), t, true));
    }

    #[test]
    fn kotlin_nodes_in_label_jump_decl_and_list_helpers() {
        use dexrs_ast::{
            KBlock, KCatch, KLambda, LambdaOrigin, LambdaParam, WhenExpr, WhenOrigin, WhenSubject,
        };

        let l5 = LabelId(5);
        let elvis_brk = Expr::synth(
            ExprKind::Elvis {
                value: Box::new(Expr::local(LocalId(0), JType::INT)),
                default: Box::new(ElvisDefault::Break(Some(l5))),
            },
            JType::INT,
        );
        let elvis_unlabeled_brk = Expr::synth(
            ExprKind::Elvis {
                value: Box::new(Expr::local(LocalId(0), JType::INT)),
                default: Box::new(ElvisDefault::Break(None)),
            },
            JType::INT,
        );
        let stmts = vec![Stmt::Expr(elvis_brk)];
        assert!(names_label(&stmts, l5));
        let labels = [l5];
        let t = LoopTarget {
            labels: &labels,
            is_loop: true,
        };
        assert!(jumps_out(&stmts, t, false));
        assert!(breaks_only(&stmts, t));

        // Unlabeled break inside ForIn does not escape an enclosing loop, and ForIn is a loop.
        let for_in = Stmt::ForIn {
            var: LocalId(1),
            range: Expr::local(LocalId(0), JType::INT),
            body: vec![Stmt::Expr(elvis_unlabeled_brk)],
            label: Some(l5),
        };
        assert!(is_loop(&for_in));
        assert_eq!(own_label(&for_in), Some(l5));
        assert!(!jumps_out(std::slice::from_ref(&for_in), t, false));
        assert!(!breaks_only(std::slice::from_ref(&for_in), t));

        // declared_deep sees ForIn::var, KLambda::params, WhenSubject::binding, KCatch::param.
        let kl = Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params: vec![LambdaParam {
                    local: LocalId(2),
                    typed: false,
                    it: false,
                }],
                body: KBlock {
                    stmts: vec![Stmt::Break(None)],
                    value: None,
                },
                suspend: false,
                composable: false,
                receiver: None,
                sam_ctor: None,
                origin: LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            })),
            JType::Null,
        );
        let run_expr = Expr::synth(
            ExprKind::Run(Box::new(KBlock {
                stmts: vec![Stmt::Expr(kl)],
                value: None,
            })),
            JType::Null,
        );
        let when_expr = Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: Some(WhenSubject {
                    e: Expr::local(LocalId(0), JType::INT),
                    binding: Some(LocalId(3)),
                }),
                arms: vec![],
                else_: None,
                origin: WhenOrigin::Chain,
                exhaustive: None,
            })),
            JType::INT,
        );
        let try_expr = Expr::synth(
            ExprKind::TryExpr {
                body: Box::new(KBlock {
                    stmts: vec![],
                    value: None,
                }),
                catches: vec![KCatch {
                    ty: JType::INT,
                    param: LocalId(4),
                    body: KBlock {
                        stmts: vec![],
                        value: None,
                    },
                }],
                finally: None,
            },
            JType::INT,
        );
        let mut all = vec![
            for_in,
            Stmt::Expr(run_expr),
            Stmt::Expr(when_expr),
            Stmt::Expr(try_expr),
        ];
        let decls = declared_deep(&all).expect("not truncated");
        assert!(decls.contains(&LocalId(1)));
        assert!(decls.contains(&LocalId(2)));
        assert!(decls.contains(&LocalId(3)));
        assert!(decls.contains(&LocalId(4)));

        // rewrite_lists sets in_lambda=true & ListKind::Lambda only for KLambda, NOT for Run.
        let mut seen = Vec::new();
        let _ = rewrite_lists(&mut all, ListKind::Body, &mut |_l, at| {
            seen.push((at.kind, at.in_lambda));
            false
        });
        assert!(seen.contains(&(ListKind::Lambda, true)));
        // Run's block is Nested with in_lambda = false (not a lambda).
        assert!(seen.iter().any(|&(k, lam)| k == ListKind::Nested && !lam));
    }
}
