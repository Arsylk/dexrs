//! The string switch pass: `switch (s.hashCode())` with `equals` tests assigning an index,
//! then `switch (index)`, is `switch (s)` (`docs/DECOMPILE.md` §8, JLS §14.11).
//!
//! The pass does not match the first switch's syntax; it runs it. A small interpreter
//! executes the statements before `switch (index)` (the hash switch, possibly inside a
//! labeled block, its `if (s.equals("..."))` tests, the index assignments and the breaks)
//! for each string literal the tests name, with `s.hashCode()` as that literal's hash and
//! `s.equals(l)` as equality, and once for every case and for no case with every test
//! false. The rewrite is right when each literal gets an index and every other string the
//! same default index: then `switch (s)` routes each literal to the case group of its index
//! and everything else where the default index went. Both switches lie in one statement
//! list, the index variable is used nowhere else, `s` is a local, and a leading
//! `s.getClass()`, `s.hashCode()` or `Objects.requireNonNull(s)` (the null check d8 and R8
//! leave) is dropped: like the
//! original's `s.hashCode()`, `switch (s)` throws on a null `s`.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Case, CaseLabel, Expr, ExprKind, JString, LabelId, Literal, LocalId, Stmt, UnitAst,
};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::for_each::uses_of;
use crate::expr::util::{as_call, int_literal, method_is, type_desc};
use crate::facts::UnitFacts;
use crate::walk::{self, LocalUses};

/// Hash switches over strings to `switch (s)`.
pub(crate) struct StringSwitch;

const STRING: &str = "Ljava/lang/String;";

/// Java's `String.hashCode()` of UTF-16 units.
pub(crate) fn java_hash(units: &[u16]) -> i32 {
    units
        .iter()
        .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// The string the run takes for `s`: a literal, or a string equal to none of them whose
/// hash is the given key (`None`: a key no case has).
#[derive(Clone, Copy, Debug)]
enum Subject<'a> {
    Literal(&'a JString),
    Other(Option<i32>),
}

/// How a run left a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Out {
    Normal,
    Break(Option<LabelId>),
}

/// The case positions of a switch's labels, indexed once: the first case holding each
/// integer key, and the default case.
#[derive(Debug, Default)]
struct Labels {
    at: BTreeMap<i32, usize>,
    default: Option<usize>,
}

impl Labels {
    fn new(cases: &[Case]) -> Self {
        let mut at = BTreeMap::new();
        for (i, c) in cases.iter().enumerate() {
            for l in &c.labels {
                if let CaseLabel::Lit(Literal::Int(v)) = l {
                    at.entry(*v).or_insert(i);
                }
            }
        }
        Self {
            at,
            default: cases.iter().position(|c| c.is_default),
        }
    }

    /// The case `key` enters (the default case for a key no case has).
    fn start(&self, key: Option<i32>) -> Option<usize> {
        key.and_then(|k| self.at.get(&k).copied()).or(self.default)
    }
}

/// The interpreter of the hash region.
struct Run<'c, 'a> {
    cx: &'c Cx<'a>,
    s: LocalId,
    index: LocalId,
    /// The current value of the index.
    value: Option<i32>,
    /// Statements executed, bounded.
    steps: usize,
    /// The hash switch the region holds (compared by address, never read through) and its
    /// labels, indexed once for every run.
    hash: (*const Case, Labels),
}

impl Run<'_, '_> {
    /// The literal of `s.equals("..")`, when `e` is that test on the subject.
    fn equals_test<'e>(&self, e: &'e Expr) -> Option<&'e JString> {
        let (m, Some(recv), [arg]) = as_call(e)? else {
            return None;
        };
        let symbols = self.cx.symbols();
        if walk::as_local(recv) != Some(self.s)
            || type_desc(symbols, symbols.get_method(m)?.class)? != STRING
            || !method_is(symbols, m, "equals", &["Ljava/lang/Object;"], "Z")
        {
            return None;
        }
        match &arg.kind {
            ExprKind::Lit(Literal::Str(j)) => Some(j),
            _ => None,
        }
    }

    /// The truth of condition `c` for the subject.
    fn cond(&self, c: &Expr, subject: Subject<'_>, depth: usize) -> Option<bool> {
        if depth > 16 {
            return None;
        }
        if let ExprKind::Unary {
            op: dexrs_ast::JUnOp::Not,
            e,
        } = &c.kind
        {
            return self.cond(e, subject, depth + 1).map(|b| !b);
        }
        let lit = self.equals_test(c)?;
        Some(match subject {
            Subject::Literal(x) => x == lit,
            Subject::Other(_) => false,
        })
    }

    /// Whether `e` is `s.getClass()`, `s.hashCode()` or `Objects.requireNonNull(s)`.
    fn null_check(&self, e: &Expr) -> bool {
        let Some((m, recv, args)) = as_call(e) else {
            return false;
        };
        let symbols = self.cx.symbols();
        match (recv, args) {
            (Some(r), []) => {
                walk::as_local(r) == Some(self.s)
                    && (method_is(symbols, m, "getClass", &[], "Ljava/lang/Class;")
                        || self.is_hash(e))
            }
            (None, [a]) => {
                walk::as_local(a) == Some(self.s)
                    && symbols
                        .get_method(m)
                        .and_then(|x| type_desc(symbols, x.class))
                        == Some("Ljava/util/Objects;")
                    && method_is(
                        symbols,
                        m,
                        "requireNonNull",
                        &["Ljava/lang/Object;"],
                        "Ljava/lang/Object;",
                    )
            }
            _ => false,
        }
    }

    /// The hash switch's subject check: `s.hashCode()`.
    fn is_hash(&self, e: &Expr) -> bool {
        let Some((m, Some(r), [])) = as_call(e) else {
            return false;
        };
        let symbols = self.cx.symbols();
        walk::as_local(r) == Some(self.s)
            && symbols
                .get_method(m)
                .and_then(|x| type_desc(symbols, x.class))
                == Some(STRING)
            && method_is(symbols, m, "hashCode", &[], "I")
    }

    fn list(&mut self, stmts: &[Stmt], subject: Subject<'_>, depth: usize) -> Option<Out> {
        for s in stmts {
            match self.stmt(s, subject, depth)? {
                Out::Normal => {}
                other @ Out::Break(_) => return Some(other),
            }
        }
        Some(Out::Normal)
    }

    fn stmt(&mut self, s: &Stmt, subject: Subject<'_>, depth: usize) -> Option<Out> {
        self.steps += 1;
        if depth > 32 || self.steps > 100_000 {
            return None;
        }
        let d = depth + 1;
        match s {
            // A declaration without initialiser does nothing (the caller keeps those of
            // other variables).
            Stmt::Declare { init: None, .. } => Some(Out::Normal),
            Stmt::Declare {
                local,
                init: Some(v),
            } if *local == self.index => {
                self.value = Some(int_literal(v)?);
                Some(Out::Normal)
            }
            Stmt::Expr(e) if self.null_check(e) => Some(Out::Normal),
            Stmt::Expr(Expr {
                kind:
                    ExprKind::Assign {
                        target,
                        op: None,
                        value,
                    },
                ..
            }) if walk::as_local(target) == Some(self.index) => {
                self.value = Some(int_literal(value)?);
                Some(Out::Normal)
            }
            Stmt::If { cond, then, else_ } => {
                if self.cond(cond, subject, 0)? {
                    self.list(then, subject, d)
                } else {
                    self.list(else_, subject, d)
                }
            }
            Stmt::Nested(list) => self.list(list, subject, d),
            Stmt::Labeled { label, stmt } => match self.stmt(stmt, subject, d)? {
                Out::Break(Some(l)) if l == *label => Some(Out::Normal),
                other => Some(other),
            },
            Stmt::Break(l) => Some(Out::Break(*l)),
            Stmt::Switch {
                subject: sub,
                cases,
            } if self.is_hash(sub) => {
                let key = match subject {
                    Subject::Literal(x) => Some(java_hash(x.units())),
                    Subject::Other(k) => k,
                };
                let start = if std::ptr::eq(cases.as_ptr(), self.hash.0) {
                    self.hash.1.start(key)
                } else {
                    // Another hash switch than the one indexed: scan it, counting the scan.
                    self.steps = self.steps.saturating_add(cases.len());
                    Labels::new(cases).start(key)
                };
                let Some(start) = start else {
                    return Some(Out::Normal);
                };
                for c in cases.iter().skip(start) {
                    match self.list(&c.body, subject, d)? {
                        Out::Normal => {}
                        Out::Break(None) => return Some(Out::Normal),
                        other @ Out::Break(_) => return Some(other),
                    }
                }
                Some(Out::Normal)
            }
            _ => None,
        }
    }

    /// The index the region `stmts` leaves for the subject.
    fn index_for(&mut self, stmts: &[Stmt], subject: Subject<'_>) -> Option<i32> {
        self.value = None;
        match self.list(stmts, subject, 0)? {
            Out::Normal => self.value,
            Out::Break(_) => None,
        }
    }
}

/// What [`find_hash`] finds: the subject, the hash switch's case keys and its cases, and
/// the literals the `equals` tests name, each once, in first-seen order.
type Hash<'r> = (LocalId, Vec<i32>, &'r [Case], Vec<JString>);

/// The hash switch in `region` (directly or in leading labeled blocks), with its subject.
fn find_hash<'r>(cx: &Cx<'_>, region: &'r [Stmt]) -> Option<Hash<'r>> {
    let found = walk::find_stmts(
        region,
        |s| matches!(s, Stmt::Switch { subject, .. } if as_call(subject).is_some_and(|(_, r, a)| a.is_empty() && r.is_some_and(|r| walk::as_local(r).is_some()))),
    );
    let [Stmt::Switch { subject, cases }] = found.items.as_slice() else {
        return None;
    };
    let (_, Some(r), _) = as_call(subject)? else {
        return None;
    };
    let s = walk::as_local(r)?;
    let symbols = cx.symbols();
    let mut keys = Vec::new();
    for c in cases {
        for l in &c.labels {
            match l {
                CaseLabel::Lit(Literal::Int(v)) => keys.push(*v),
                _ => return None,
            }
        }
    }
    // Every string literal an `equals` test on the subject names.
    let mut lits: Vec<JString> = Vec::new();
    let mut seen: BTreeSet<JString> = BTreeSet::new();
    walk::for_each_expr(region, &mut |e| {
        if let Some((
            m,
            Some(r),
            [
                Expr {
                    kind: ExprKind::Lit(Literal::Str(j)),
                    ..
                },
            ],
        )) = as_call(e)
        {
            if walk::as_local(r) == Some(s)
                && method_is(symbols, m, "equals", &["Ljava/lang/Object;"], "Z")
                && seen.insert(j.clone())
            {
                lits.push(j.clone());
            }
        }
    });
    Some((s, keys, cases, lits))
}

/// The index each subject leaves in `region`: the default index (every case key, and no
/// key, with every test false, must agree) and one per literal; `None` when the run cannot
/// tell. The steps it takes accumulate in `run`.
fn interpret(
    run: &mut Run<'_, '_>,
    region: &[Stmt],
    keys: &[i32],
    lits: &[JString],
) -> Option<(i32, Vec<(JString, i32)>)> {
    let default = run.index_for(region, Subject::Other(None))?;
    for k in keys {
        if run.index_for(region, Subject::Other(Some(*k))) != Some(default) {
            return None;
        }
    }
    let mut mapping: Vec<(JString, i32)> = Vec::with_capacity(lits.len());
    for l in lits {
        mapping.push((l.clone(), run.index_for(region, Subject::Literal(l))?));
    }
    Some((default, mapping))
}

/// The number of assignments (and initialised declarations) of `l` in `stmts`.
fn assignments(stmts: &[Stmt], l: LocalId) -> usize {
    let n = std::cell::Cell::new(0usize);
    walk::for_each_node(
        stmts,
        &mut |s| {
            if matches!(s, Stmt::Declare { local, init: Some(_) } if *local == l) {
                n.set(n.get() + 1);
            }
        },
        &mut |e| {
            if matches!(&e.kind, ExprKind::Assign { target, .. } if walk::as_local(target) == Some(l))
            {
                n.set(n.get() + 1);
            }
        },
    );
    n.get()
}

/// Tries the rewrite with `stmts[k]` as the index switch; returns the new index of the
/// switch.
fn convert(cx: &Cx<'_>, stmts: &mut Vec<Stmt>, k: usize, uses: &[LocalUses]) -> Option<usize> {
    let Some(Stmt::Switch {
        subject,
        cases: index_cases,
    }) = stmts.get(k)
    else {
        return None;
    };
    let index = walk::as_local(subject)?;
    let u = uses.get(index.index())?;
    if u.reads != 1 || u.in_lambda {
        return None;
    }
    for j in (k.saturating_sub(3)..k).rev() {
        let region = stmts.get(j..k)?;
        // Finding the hash switch walks the region.
        if !cx.charge(walk::node_count(region) as u64 + 1) {
            return None;
        }
        let Some((s, keys, hash_cases, lits)) = find_hash(cx, region) else {
            continue;
        };
        if s == index || assignments(region, index) != u.writes as usize {
            continue;
        }
        let mut run = Run {
            cx,
            s,
            index,
            value: None,
            steps: 0,
            hash: (hash_cases.as_ptr(), Labels::new(hash_cases)),
        };
        // The interpreter's steps and the label index are charged whatever the outcome.
        let found = interpret(&mut run, region, &keys, &lits);
        let work = run
            .steps
            .saturating_add(hash_cases.len())
            .saturating_add(lits.len());
        if !cx.charge(work as u64) {
            return None;
        }
        let Some((default, mapping)) = found else {
            continue;
        };
        let new_cases = route(index_cases, &mapping, default)?;
        // Declarations of other variables between the two switches stay, before the new
        // one; one nested in the hash region would lose its scope, so none may be.
        let kept: Vec<Stmt> = region
            .iter()
            .filter(|s| matches!(s, Stmt::Declare { local, init: None } if *local != index))
            .cloned()
            .collect();
        let nested_decl = region.iter().any(|s| {
            !matches!(s, Stmt::Declare { .. })
                && walk::any_stmt(
                    std::slice::from_ref(s),
                    |x| matches!(x, Stmt::Declare { local, .. } if *local != index),
                )
        });
        if nested_decl {
            continue;
        }
        let subject = Expr::local(s, cx.local_type(s)?.clone());
        let prov = match stmts.get(k) {
            Some(Stmt::Switch { subject, .. }) => subject.prov,
            _ => None,
        };
        let n_kept = kept.len();
        let mut replacement = kept;
        replacement.push(Stmt::Switch {
            subject: subject.with_prov(prov),
            cases: new_cases,
        });
        stmts.splice(j..=k, replacement);
        let j = j + n_kept;
        // The index's declaration without initialiser, now dead, goes too.
        let dead = stmts
            .get(..j)
            .unwrap_or_default()
            .iter()
            .position(|s| matches!(s, Stmt::Declare { local, init: None } if *local == index));
        if let Some(d) = dead {
            stmts.remove(d);
            return Some(j - 1);
        }
        return Some(j);
    }
    None
}

/// The case groups of `switch (s)`: the index switch's groups with each literal routed to
/// the group of its index (or the default group), and the default label on the group the
/// default index reaches.
fn route(cases: &[Case], mapping: &[(JString, i32)], default: i32) -> Option<Vec<Case>> {
    let labels = Labels::new(cases);
    let group_of = |v: i32| -> Option<usize> { labels.start(Some(v)) };
    let mut out: Vec<Case> = cases
        .iter()
        .map(|c| Case {
            labels: Vec::new(),
            is_default: false,
            body: c.body.clone(),
        })
        .collect();
    let mut nowhere: Vec<JString> = Vec::new();
    for (l, v) in mapping {
        match group_of(*v) {
            Some(g) => out
                .get_mut(g)?
                .labels
                .push(CaseLabel::Lit(Literal::Str(l.clone()))),
            None => nowhere.push(l.clone()),
        }
    }
    let default_group = group_of(default);
    match default_group {
        Some(g) => out.get_mut(g)?.is_default = true,
        None => {
            // The other strings leave the switch; literals that also leave it need no case.
            nowhere.clear();
        }
    }
    if !nowhere.is_empty() {
        out.push(Case {
            labels: nowhere
                .into_iter()
                .map(|l| CaseLabel::Lit(Literal::Str(l)))
                .collect(),
            is_default: false,
            body: vec![Stmt::Break(None)],
        });
    }
    // A group no literal reaches must be unreachable, or Java cannot label it.
    let mut kept = Vec::with_capacity(out.len());
    let mut prev_completes = false;
    for c in out {
        let completes = dexrs_ast::can_complete_normally(&c.body);
        if c.labels.is_empty() && !c.is_default {
            if prev_completes {
                return None;
            }
            prev_completes = false;
            continue;
        }
        prev_completes = completes;
        kept.push(c);
    }
    Some(kept)
}

impl Pass for StringSwitch {
    fn name(&self) -> &'static str {
        "string switch"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                let mut switches = 0usize;
                walk::any_stmt(&m.body.stmts, |s| {
                    if matches!(s, Stmt::Switch { .. }) {
                        switches += 1;
                        switches >= 2
                    } else {
                        false
                    }
                })
            },
            |cx, stmts| {
                let (uses, complete) = uses_of(cx, stmts);
                if !complete {
                    return false;
                }
                let cx: &Cx<'_> = cx;
                walk::rewrite_stmt_lists(stmts, |list| {
                    let mut changed = false;
                    let mut k = 0;
                    while k < list.len() {
                        k = match convert(cx, list, k, &uses) {
                            Some(at) => {
                                changed = true;
                                at + 1
                            }
                            None => k + 1,
                        };
                    }
                    changed
                })
                .changed
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::java_hash;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn hashes_are_javas() {
        assert_eq!(java_hash(&units("")), 0);
        assert_eq!(java_hash(&units("Aa")), 2112);
        assert_eq!(java_hash(&units("BB")), 2112);
        assert_eq!(java_hash(&units("one")), 110_182);
        assert_eq!(java_hash(&units("three")), 110_339_486);
        // Wrapping arithmetic, surrogate pairs as two units.
        assert_eq!(java_hash(&units("\u{1F600}")), 1_772_899);
        assert_eq!(java_hash(&units("a\u{0}b")), 93_315);
    }
}
