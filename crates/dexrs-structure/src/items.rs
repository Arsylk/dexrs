//! The region tree: structured control flow over the lifted blocks, before expressions.
//!
//! Items name IR blocks and edges; a block may be named more than once (tail
//! duplication), and an edge-copy item holds the phi assignments of one CFG edge. The
//! tree is printable ([`dump`]) at every step.

use std::collections::HashMap;
use std::fmt::Write as _;

use dexrs_ir::{BlockId, InstId, ValueId};
use dexrs_model::TypeId;

use crate::cx::IrEdge;

/// A label of a loop, a labeled block or a switch.
pub(crate) type Label = u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    /// The instructions of a block (no phis, no `Exception`).
    Block(BlockId),
    /// The phi copies of the catch edges of a block, at its start.
    EntryCopies(BlockId),
    /// The phi copies of one normal edge.
    Copies(IrEdge),
    If {
        cond: Cond,
        then: Vec<Item>,
        else_: Vec<Item>,
    },
    Switch {
        block: BlockId,
        label: Label,
        cases: Vec<SCase>,
    },
    /// `while (true)`; exits are breaks.
    Loop {
        label: Label,
        body: Vec<Item>,
    },
    /// `label: { .. }`.
    Labeled {
        label: Label,
        body: Vec<Item>,
    },
    Try {
        body: Vec<Item>,
        clauses: Vec<SClause>,
        /// The `finally` block.
        finally: Option<Vec<Item>>,
        /// When this `try` wraps a `synchronized` statement whose lock may be `null`
        /// (a monitor handler with code after the release), check `lock == null` before
        /// entering `try` so `NullPointerException` escapes as `monitor-enter` did.
        null_guard: Option<(InstId, ValueId)>,
    },
    Sync {
        enter: InstId,
        lock: ValueId,
        body: Vec<Item>,
    },
    Break(Label),
    Continue(Label),
    /// The `Return` terminator of a block.
    Return(BlockId),
    /// The `Throw` terminator of a block.
    Throw(BlockId),
}

/// A branch condition over `If` terminators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cond {
    /// The `If` of `block`, negated when `negate`. When `absorbed`, the block's
    /// instructions are evaluated inside the condition (`a && b` recovered from a
    /// short-circuit diamond).
    Term {
        block: BlockId,
        negate: bool,
        absorbed: bool,
    },
    And(Box<Cond>, Box<Cond>),
    Not(Box<Cond>),
}

impl Cond {
    pub fn not(self) -> Self {
        match self {
            Self::Not(c) => *c,
            Self::Term {
                block,
                negate,
                absorbed,
            } => Self::Term {
                block,
                negate: !negate,
                absorbed,
            },
            c @ Self::And(..) => Self::Not(Box::new(c)),
        }
    }

    /// The blocks whose `If` the condition reads, left to right.
    pub fn blocks(&self, out: &mut Vec<(BlockId, bool)>) {
        let mut stack = vec![self];
        while let Some(c) = stack.pop() {
            match c {
                Self::Term {
                    block, absorbed, ..
                } => out.push((*block, *absorbed)),
                Self::And(a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
                Self::Not(a) => stack.push(a),
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SCase {
    pub keys: Vec<i32>,
    pub is_default: bool,
    pub body: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SClause {
    pub types: Vec<Option<TypeId>>,
    pub handler: BlockId,
    pub body: Vec<Item>,
}

/// How many breaks and continues name each label.
pub(crate) type Uses = HashMap<Label, u32>;

pub(crate) fn count_uses(items: &[Item], uses: &mut Uses) {
    let mut stack: Vec<&[Item]> = vec![items];
    while let Some(list) = stack.pop() {
        for it in list {
            match it {
                Item::Break(l) | Item::Continue(l) => *uses.entry(*l).or_default() += 1,
                _ => {}
            }
            children(it, &mut stack);
        }
    }
}

fn children<'a>(it: &'a Item, stack: &mut Vec<&'a [Item]>) {
    match it {
        Item::If { then, else_, .. } => {
            stack.push(then);
            stack.push(else_);
        }
        Item::Switch { cases, .. } => stack.extend(cases.iter().map(|c| c.body.as_slice())),
        Item::Loop { body, .. } | Item::Labeled { body, .. } | Item::Sync { body, .. } => {
            stack.push(body);
        }
        Item::Try {
            body,
            clauses,
            finally,
            ..
        } => {
            stack.push(body);
            stack.extend(clauses.iter().map(|c| c.body.as_slice()));
            if let Some(f) = finally {
                stack.push(f);
            }
        }
        _ => {}
    }
}

fn children_mut<'a>(it: &'a mut Item, stack: &mut Vec<&'a mut Vec<Item>>) {
    match it {
        Item::If { then, else_, .. } => {
            stack.push(then);
            stack.push(else_);
        }
        Item::Switch { cases, .. } => stack.extend(cases.iter_mut().map(|c| &mut c.body)),
        Item::Loop { body, .. } | Item::Labeled { body, .. } | Item::Sync { body, .. } => {
            stack.push(body);
        }
        Item::Try {
            body,
            clauses,
            finally,
            ..
        } => {
            stack.push(body);
            stack.extend(clauses.iter_mut().map(|c| &mut c.body));
            if let Some(f) = finally {
                stack.push(f);
            }
        }
        _ => {}
    }
}

/// The blocks whose code an item list holds (its statements, conditions and edges).
pub(crate) fn blocks_in(items: &[Item], out: &mut std::collections::BTreeSet<BlockId>) {
    let mut stack: Vec<&[Item]> = vec![items];
    while let Some(list) = stack.pop() {
        for it in list {
            match it {
                Item::Block(b) | Item::EntryCopies(b) | Item::Return(b) | Item::Throw(b) => {
                    out.insert(*b);
                }
                Item::Copies(e) => {
                    out.insert(e.from);
                }
                Item::Switch { block, .. } => {
                    out.insert(*block);
                }
                Item::If { cond, .. } => {
                    let mut bs = Vec::new();
                    cond.blocks(&mut bs);
                    out.extend(bs.into_iter().map(|(b, _)| b));
                }
                _ => {}
            }
            children(it, &mut stack);
        }
    }
}

/// The catch clauses of the tree: handler block and the blocks the clause holds.
pub(crate) fn clauses(items: &[Item]) -> Vec<(BlockId, std::collections::BTreeSet<BlockId>)> {
    let mut out = Vec::new();
    let mut stack: Vec<&[Item]> = vec![items];
    while let Some(list) = stack.pop() {
        for it in list {
            if let Item::Try { clauses, .. } = it {
                for c in clauses {
                    let mut bs = std::collections::BTreeSet::new();
                    blocks_in(&c.body, &mut bs);
                    out.push((c.handler, bs));
                }
            }
            children(it, &mut stack);
        }
    }
    out
}

/// The highest label the tree uses.
pub(crate) fn max_label(items: &[Item]) -> Option<Label> {
    let mut max = None;
    let mut stack: Vec<&[Item]> = vec![items];
    while let Some(list) = stack.pop() {
        for it in list {
            let l = match it {
                Item::Loop { label, .. }
                | Item::Labeled { label, .. }
                | Item::Switch { label, .. }
                | Item::Break(label)
                | Item::Continue(label) => Some(*label),
                _ => None,
            };
            if let Some(l) = l {
                max = Some(max.map_or(l, |m: Label| m.max(l)));
            }
            children(it, &mut stack);
        }
    }
    max
}

/// The deepest nesting of item lists.
pub(crate) fn depth(items: &[Item]) -> usize {
    let mut max = 0;
    let mut stack: Vec<(&[Item], usize)> = vec![(items, 1)];
    while let Some((list, d)) = stack.pop() {
        max = max.max(d);
        for it in list {
            let mut kids = Vec::new();
            children(it, &mut kids);
            stack.extend(kids.into_iter().map(|k| (k, d + 1)));
        }
    }
    max
}

/// Removes the jumps that only lead where control goes anyway: a `break l` at the end of
/// `l`'s block, a `continue l` at the end of loop `l`'s body; retargets a `break l` to an
/// enclosing loop or switch that ends `l`'s block; and dissolves labeled blocks no jump
/// names any more. Returns the work done, for the budget.
pub(crate) fn simplify(
    items: &mut Vec<Item>,
    uses: &mut Uses,
    empty: &dyn Fn(&Item) -> bool,
) -> u64 {
    let mut work = 0;
    let mut s = Simplify {
        uses,
        empty,
        work: 0,
    };
    s.list(items);
    work += s.work;
    work
}

struct Simplify<'u, 'e> {
    uses: &'u mut Uses,
    /// Whether a block or an edge's copies print no statement: such an item does not
    /// count as the tail of a list.
    empty: &'e dyn Fn(&Item) -> bool,
    work: u64,
}

/// The index of the last item that prints something.
fn tail_index(list: &[Item], empty: &dyn Fn(&Item) -> bool) -> Option<usize> {
    list.iter()
        .rposition(|it| !(matches!(it, Item::Block(_) | Item::Copies(_)) && empty(it)))
}

impl Simplify<'_, '_> {
    fn list(&mut self, list: &mut Vec<Item>) {
        simplify_list(list, self);
    }
}

fn simplify_list(list: &mut Vec<Item>, s: &mut Simplify<'_, '_>) {
    let uses = &mut *s.uses;
    let _ = uses;
    simplify_items(list, s);
}

fn simplify_items(list: &mut Vec<Item>, s: &mut Simplify<'_, '_>) {
    s.work += list.len() as u64 + 1;
    for it in list.iter_mut() {
        match it {
            Item::If { then, else_, .. } => {
                simplify_items(then, s);
                simplify_items(else_, s);
            }
            Item::Switch { cases, .. } => {
                for c in cases {
                    simplify_items(&mut c.body, s);
                }
            }
            Item::Loop { label, body } => {
                simplify_items(body, s);
                strip_tail(body, *label, true, s);
            }
            Item::Labeled { label, body } => {
                simplify_items(body, s);
                strip_tail(body, *label, false, s);
                retarget_tail(body, *label, s);
            }
            Item::Try {
                body,
                clauses,
                finally,
                ..
            } => {
                simplify_items(body, s);
                for c in clauses {
                    simplify_items(&mut c.body, s);
                }
                if let Some(f) = finally {
                    simplify_items(f, s);
                }
            }
            Item::Sync { body, .. } => simplify_items(body, s),
            _ => {}
        }
    }
    // Dissolve labeled blocks nothing names.
    let unused = |label: &Label, uses: &Uses| uses.get(label).copied().unwrap_or(0) == 0;
    if list
        .iter()
        .any(|it| matches!(it, Item::Labeled { label, .. } if unused(label, s.uses)))
    {
        let old = std::mem::take(list);
        for it in old {
            match it {
                Item::Labeled { label, body } if unused(&label, s.uses) => list.extend(body),
                other => list.push(other),
            }
        }
    }
}

/// Removes `break l` (or `continue l` when `cont`) in tail position of `list`.
fn strip_tail(list: &mut Vec<Item>, l: Label, cont: bool, s: &mut Simplify<'_, '_>) {
    s.work += 1;
    let Some(k) = tail_index(list, s.empty) else {
        return;
    };
    let is_jump = match list.get(k) {
        Some(Item::Break(x)) => !cont && *x == l,
        Some(Item::Continue(x)) => cont && *x == l,
        _ => false,
    };
    if is_jump {
        list.remove(k);
        if let Some(n) = s.uses.get_mut(&l) {
            *n = n.saturating_sub(1);
        }
        strip_tail(list, l, cont, s);
        return;
    }
    match list.get_mut(k) {
        Some(Item::If { then, else_, .. }) => {
            strip_tail(then, l, cont, s);
            strip_tail(else_, l, cont, s);
        }
        Some(Item::Try { body, clauses, .. }) => {
            // A jump that ends the try body or a clause still runs the finally block,
            // which falls out of the statement: the same as the jump's target here.
            strip_tail(body, l, cont, s);
            for c in clauses {
                strip_tail(&mut c.body, l, cont, s);
            }
        }
        Some(Item::Sync { body, .. } | Item::Labeled { body, .. }) => {
            strip_tail(body, l, cont, s);
        }
        Some(Item::Switch { cases, .. }) => {
            if let Some(c) = cases.last_mut() {
                strip_tail(&mut c.body, l, cont, s);
            }
        }
        _ => {}
    }
}

/// For every loop or switch in tail position of `list`, a `break l` inside it becomes a
/// break of that loop or switch: leaving it reaches the end of `l`'s block anyway.
fn retarget_tail(list: &mut [Item], l: Label, s: &mut Simplify<'_, '_>) {
    s.work += 1;
    let Some(k) = tail_index(list, s.empty) else {
        return;
    };
    match list.get_mut(k) {
        Some(Item::Loop { label, body }) => {
            let n = replace_breaks(body, l, *label, &mut s.work);
            move_uses(s.uses, l, *label, n);
        }
        Some(Item::Switch { label, cases, .. }) => {
            let mut n = 0;
            for c in cases.iter_mut() {
                n += replace_breaks(&mut c.body, l, *label, &mut s.work);
            }
            move_uses(s.uses, l, *label, n);
        }
        Some(Item::If { then, else_, .. }) => {
            retarget_tail(then, l, s);
            retarget_tail(else_, l, s);
        }
        Some(Item::Try { body, clauses, .. }) => {
            retarget_tail(body, l, s);
            for c in clauses {
                retarget_tail(&mut c.body, l, s);
            }
        }
        Some(Item::Sync { body, .. } | Item::Labeled { body, .. }) => {
            retarget_tail(body, l, s);
        }
        _ => {}
    }
}

fn move_uses(uses: &mut Uses, from: Label, to: Label, n: u32) {
    if n == 0 {
        return;
    }
    if let Some(x) = uses.get_mut(&from) {
        *x = x.saturating_sub(n);
    }
    *uses.entry(to).or_default() += n;
}

fn replace_breaks(list: &mut Vec<Item>, from: Label, to: Label, work: &mut u64) -> u32 {
    let mut n = 0;
    let mut stack: Vec<&mut Vec<Item>> = vec![list];
    while let Some(list) = stack.pop() {
        for it in list.iter_mut() {
            *work += 1;
            if let Item::Break(x) = it {
                if *x == from {
                    *x = to;
                    n += 1;
                }
            }
            children_mut(it, &mut stack);
        }
    }
    n
}

/// The tree as text, one item per line, for debugging and tests, with the number of
/// lines written. The walk is iterative; past 32 levels a line shows its depth instead
/// of indenting further, so the text stays linear in the tree's size.
pub(crate) fn dump(items: &[Item]) -> (String, u64) {
    /// What remains to print: a list from an index at an indentation, or a line.
    enum Task<'a> {
        List(&'a [Item], usize),
        Line(String, usize),
    }
    let mut out = String::new();
    let mut lines = 0u64;
    let mut stack: Vec<Task<'_>> = vec![Task::List(items, 0)];
    while let Some(task) = stack.pop() {
        let (list, ind) = match task {
            Task::Line(text, ind) => {
                pad(&mut out, ind);
                out.push_str(&text);
                out.push('\n');
                lines += 1;
                continue;
            }
            Task::List(list, ind) => (list, ind),
        };
        let Some((it, rest)) = list.split_first() else {
            continue;
        };
        // The rest of the list after this item, then the item's closing and children.
        stack.push(Task::List(rest, ind));
        let line = |text: String| Task::Line(text, ind);
        let open = match it {
            Item::Block(b) => format!("{b}"),
            Item::EntryCopies(b) => format!("catch-copies {b}"),
            Item::Copies(e) => format!("copies {}#{}", e.from, e.idx),
            Item::Break(l) => format!("break L{l}"),
            Item::Continue(l) => format!("continue L{l}"),
            Item::Return(b) => format!("return {b}"),
            Item::Throw(b) => format!("throw {b}"),
            Item::If { cond, then, else_ } => {
                stack.push(line("}".to_owned()));
                if !else_.is_empty() {
                    stack.push(Task::List(else_, ind + 1));
                    stack.push(line("} else {".to_owned()));
                }
                stack.push(Task::List(then, ind + 1));
                format!("if {} {{", cond_text(cond))
            }
            Item::Switch {
                block,
                label,
                cases,
            } => {
                stack.push(line("}".to_owned()));
                for c in cases.iter().rev() {
                    stack.push(Task::List(&c.body, ind + 1));
                    stack.push(line(format!(
                        "case {:?}{}:",
                        c.keys,
                        if c.is_default { " default" } else { "" }
                    )));
                }
                format!("L{label}: switch {block} {{")
            }
            Item::Loop { label, body } => {
                stack.push(line("}".to_owned()));
                stack.push(Task::List(body, ind + 1));
                format!("L{label}: loop {{")
            }
            Item::Labeled { label, body } => {
                stack.push(line("}".to_owned()));
                stack.push(Task::List(body, ind + 1));
                format!("L{label}: {{")
            }
            Item::Try {
                body,
                clauses,
                finally,
                ..
            } => {
                stack.push(line("}".to_owned()));
                if let Some(f) = finally {
                    stack.push(Task::List(f, ind + 1));
                    stack.push(line("} finally {".to_owned()));
                }
                for c in clauses.iter().rev() {
                    stack.push(Task::List(&c.body, ind + 1));
                    stack.push(line(format!("}} catch {:?} {} {{", c.types, c.handler)));
                }
                stack.push(Task::List(body, ind + 1));
                "try {".to_owned()
            }
            Item::Sync { lock, body, .. } => {
                stack.push(line("}".to_owned()));
                stack.push(Task::List(body, ind + 1));
                format!("synchronized {lock} {{")
            }
        };
        stack.push(line(open));
    }
    (out, lines)
}

/// The indentation of a line at depth `ind`.
fn pad(out: &mut String, ind: usize) {
    const MAX_INDENT: usize = 32;
    if ind > MAX_INDENT {
        let _ = write!(out, "[{ind}]");
        out.push_str(&"  ".repeat(MAX_INDENT));
    } else {
        out.push_str(&"  ".repeat(ind));
    }
}

fn cond_text(c: &Cond) -> String {
    match c {
        Cond::Term {
            block,
            negate,
            absorbed,
        } => format!(
            "{}{block}{}",
            if *negate { "!" } else { "" },
            if *absorbed { "*" } else { "" }
        ),
        Cond::And(a, b) => format!("({} && {})", cond_text(a), cond_text(b)),
        Cond::Not(a) => format!("!({})", cond_text(a)),
    }
}
