//! The obfuscated samples of `docs/DEOBF.md` §13.1 that no fixture reproduces, read from
//! outside the repository (`DEXRS_DEOBF_SAMPLES`, `docs/TESTING.md`; `scripts/check.sh --apk`
//! sets it): env-gated, `#[ignore]`, run by `cargo test --release -- --ignored apk`. Plugin run
//! P4's acceptance (`docs/ROADMAP.md`, "4b is built in two plugin runs"):
//!
//! - `com.mistral.jon.classes.dex`, with the JVM helper: the package `com/mistral/jon` keeps at
//!   most 1,000 `^` operators in the exported Java (comments and the contents of literals
//!   excluded; 57,994 without the plugin), and every call of its decryptor `z.bdh.a([B)` whose
//!   argument is constant folds, apart from calls listed with the refusal reasons of their
//!   methods;
//! - `CrackMe_OLLVM.apk`: every call of `d.d.a.b.a(String)` with a constant argument folds,
//!   apart from calls so listed;
//! - `gemalto.heavy-obfuscate6.dex`: no panic, and the tier rule of the real applications (the
//!   methods at tier 1 or 2 with the plugin number at least those without it, less 0.5% of the
//!   methods with code; every method that drops is listed with its reason), with the counts.
//!
//! Every sample is exported three times by the `dexrs` binary, as users run it: without the
//! plugin, with `string-decrypt` (and the helper when a JDK is present), and with
//! `trust-statics=false`; the numbers of all three are printed.
//!
//! The decryptor's calls are read from the program, not from the printed Java, through an
//! in-process plan with the same options and helper as the binary's run (whose export must
//! equal the binary's, file for file):
//!
//! - its call sites are those of the bytecode (`Program::xrefs_to_method`), and a call is
//!   *left* when the IR the export prints for the calling method (`dexrs_decompile::ir_of`: the
//!   stage's cleaned IR where it cleaned the method, else the lift) still holds the invoke at
//!   that code unit (the stage keeps the code unit of every instruction it keeps);
//! - its argument is *constant* when, in the lift (the program without the stage), the value
//!   is built only from constants and reads of static fields (the key tables of §4.6), through
//!   arithmetic, conversions, casts, array lengths and element reads, and arrays the method
//!   makes itself, stored into a static field (a key table) or not, whose every element store
//!   that can reach the call runs before it on every path to it, and which nothing else
//!   receives (no call, instance field, other array, phi, return or throw); a merge that only
//!   ever carries one value is that value. A parameter, an instance field, a call's result or
//!   a merge of different values makes it another argument, and the listing says which;
//! - a left call with a constant argument must be in a method for which the stage recorded a
//!   refusal (`MethodDeobf::refusals` without the assumption counters `assumes-*`, which are no
//!   refusals: `dexrs_deobf::FRAMEWORK_INIT_KEY`, `dexrs_deobf::TRUST_READ_KEYS`) or which it
//!   refused outright, keyed by the method itself; one whose value a fold record has the call
//!   as root for (folded, the invoke kept) needs none. Every left call is listed with its
//!   method's reasons, whatever its argument, and so are the `^` operators of every unit that
//!   holds one.
//!
//! `min-sdk`: `CrackMe_OLLVM.apk` declares `minSdkVersion` 21 (`aapt dump badging`, build-tools
//! 37.0.0); the two DEX files come without a manifest and run at 21, the level the research
//! runs of `.orchestration/plugins/research-P4-trust.md` used.

#![cfg(feature = "string-decrypt")]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "test output and failures are the test's"
)]

mod deobf_common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use deobf_common::{CliExport, Scratch, oracle};
use dexrs_decompile::{DecompileOptions, ExportReport, Hooks, StageRun};
use dexrs_model::{MethodId, Program};
use dexrs_plugin::{FoldRoot, MethodDeobf, MethodOutcome};
use dexrs_testkit::{JdkHelperBuild, JsonValue};

/// The `^` limit of `com/mistral/jon` with the helper (the plugin leaves 5).
const MISTRAL_XOR_LIMIT: usize = 1_000;

/// The most values the walk of one argument visits before it calls the argument another
/// one.
const MAX_SLICE: usize = 100_000;

/// One decryptor of a sample.
struct Decryptor {
    /// Its descriptor, `Lz/bdh;->a([B)Ljava/lang/String;`.
    method: &'static str,
    /// The argument whose constancy decides whether a left call needs a refusal reason.
    arg: usize,
}

impl Decryptor {
    /// The class's binary name, dotted (`z.bdh`).
    fn class(&self) -> String {
        let desc = self.method.split_once("->").map_or("", |(c, _)| c);
        desc.trim_start_matches('L')
            .trim_end_matches(';')
            .replace('/', ".")
    }

    /// The method's name.
    fn name(&self) -> &str {
        self.method
            .split_once("->")
            .and_then(|(_, r)| r.split_once('('))
            .map_or("", |(n, _)| n)
    }
}

/// What a call's argument is built from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    /// Constants only.
    Literal,
    /// Constants and reads of static fields: a key table's elements (`docs/DEOBF.md` §4.6).
    Table,
    /// Anything else: a parameter, an instance field, a call's result, a merge.
    Other,
}

impl Shape {
    /// Whether the argument is constant (literal or table-built).
    fn constant(self) -> bool {
        self != Self::Other
    }

    fn name(self) -> &'static str {
        match self {
            Self::Literal => "literal",
            Self::Table => "built from static reads",
            Self::Other => "other",
        }
    }
}

/// One call of a decryptor in a method's IR.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Call {
    /// The calling method.
    method: MethodId,
    /// The invoke's code unit.
    at: u32,
    /// What the argument is built from in that IR.
    shape: Shape,
    /// For another argument, what made it one (`parameter`, `phi`, `invoke`, `array escapes
    /// to sput`, ...); empty otherwise.
    because: String,
}

/// The immediate dominator of each node of the graph whose successor lists are `succs`
/// (Cooper, Harvey and Kennedy's iteration over the reverse postorder): `None` for `entry` and
/// for the nodes it does not reach.
fn immediate_dominators(succs: &[Vec<usize>], entry: usize) -> Vec<Option<usize>> {
    let n = succs.len();
    let mut idom = vec![None; n];
    if entry >= n {
        return idom;
    }
    let mut post = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    seen[entry] = true;
    let mut stack = vec![(entry, 0usize)];
    while let Some(top) = stack.last_mut() {
        let (b, k) = *top;
        if let Some(&s) = succs[b].get(k) {
            top.1 += 1;
            if s < n && !seen[s] {
                seen[s] = true;
                stack.push((s, 0));
            }
        } else {
            post.push(b);
            stack.pop();
        }
    }
    let mut rpo = vec![usize::MAX; n];
    for (i, &b) in post.iter().rev().enumerate() {
        rpo[b] = i;
    }
    let mut preds = vec![Vec::new(); n];
    for &b in &post {
        for &s in &succs[b] {
            if s < n {
                preds[s].push(b);
            }
        }
    }
    idom[entry] = Some(entry);
    let intersect = |idom: &[Option<usize>], mut a: usize, mut b: usize| {
        // Each step moves to a node earlier in the reverse postorder: at most n of them.
        for _ in 0..=2 * n {
            if a == b {
                break;
            }
            while rpo[a] > rpo[b] {
                a = idom[a].unwrap_or(entry);
            }
            while rpo[b] > rpo[a] {
                b = idom[b].unwrap_or(entry);
            }
        }
        a
    };
    // The iteration settles within n + 1 rounds on any graph.
    for _ in 0..=n {
        let mut changed = false;
        for &b in post.iter().rev() {
            if b == entry {
                continue;
            }
            let mut new = None;
            for &p in &preds[b] {
                if idom[p].is_some() {
                    new = Some(new.map_or(p, |q| intersect(&idom, p, q)));
                }
            }
            if new.is_some() && idom[b] != new {
                idom[b] = new;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    idom[entry] = None;
    idom
}

/// Whether node `to` is reachable from node `from` over at least one edge of the graph
/// whose successor lists are `succs`.
fn reaches(succs: &[Vec<usize>], from: usize, to: usize) -> bool {
    let mut seen = vec![false; succs.len()];
    let mut work: Vec<usize> = succs.get(from).cloned().unwrap_or_default();
    while let Some(x) = work.pop() {
        if x == to {
            return true;
        }
        if let Some(s) = seen.get_mut(x).filter(|s| !**s) {
            *s = true;
            work.extend(succs[x].iter().copied());
        }
    }
    false
}

/// Whether node `a` dominates node `b` under `idom` ([`immediate_dominators`]).
fn dominates(idom: &[Option<usize>], a: usize, b: usize) -> bool {
    let mut x = b;
    for _ in 0..=idom.len() {
        if x == a {
            return true;
        }
        match idom.get(x).copied().flatten() {
            Some(p) => x = p,
            None => return false,
        }
    }
    false
}

/// The calls of `d` that the IRs of the program hold (`dexrs_decompile::ir_of` with `stage`:
/// what the export prints with it, the lift without), found at the code units of its call
/// sites in the bytecode, each with what its argument is built from (the module's
/// documentation); and the methods with a call site whose IR could not be had, with why.
/// Panics when the program has no such method.
fn decryptor_calls(
    program: &Program<'_>,
    stage: Option<&StageRun>,
    opts: &DecompileOptions,
    hooks: &Hooks<'_>,
    d: &Decryptor,
) -> (Vec<Call>, Vec<(MethodId, String)>) {
    let s = program.symbols();
    let target = s
        .lookup_method_desc(d.method)
        .unwrap_or_else(|| panic!("the program names no {}", d.method));
    let mut sites: BTreeMap<MethodId, BTreeSet<u32>> = BTreeMap::new();
    for site in program.xrefs_to_method(target) {
        sites.entry(site.method).or_default().insert(site.at.0);
    }
    let mut calls = Vec::new();
    let mut unavailable = Vec::new();
    for (m, ats) in sites {
        let ir = match dexrs_decompile::ir_of(program, stage, opts, hooks, m) {
            Ok(Ok(ir)) => ir,
            Ok(Err(e)) => {
                unavailable.push((m, e.reason().to_owned()));
                continue;
            }
            Err(e) => panic!("{}: the JVM helper failed: {e}", s.method_descriptor(m)),
        };
        // Each instruction's block and place in it, the instructions that read each value,
        // the values a terminator reads, and the blocks' dominators.
        let mut place = BTreeMap::new();
        let mut readers = BTreeMap::new();
        let mut term_reads = BTreeSet::new();
        let mut succs = Vec::new();
        let mut invokes = Vec::new();
        for b in ir.block_ids() {
            for (k, (i, inst)) in ir.insts_of(b).enumerate() {
                place.insert(i, (b.index(), k));
                for v in ir.uses_of(inst) {
                    readers.entry(v).or_insert_with(Vec::new).push(i);
                }
                if inst.op.name() == "invoke" && ats.contains(&inst.at.0) {
                    invokes.push((i, inst.at.0));
                }
            }
            let block = ir.block(b);
            term_reads.extend(block.iter().flat_map(|x| x.term.uses()).flatten());
            succs.push(
                block
                    .iter()
                    .flat_map(|x| x.succs.iter().map(|e| e.block.index()))
                    .collect::<Vec<usize>>(),
            );
        }
        let idom = immediate_dominators(&succs, ir.entry.index());
        // Whether a store at `a` decides an element of the array the call at `b` receives:
        // `Some(true)` when it runs before `b` on every path to it, `Some(false)` when no
        // path leads from it to `b`, `None` when only some do.
        let decides = |(ba, ka): (usize, usize), (bb, kb): (usize, usize)| {
            if (ba == bb && ka < kb) || (ba != bb && dominates(&idom, ba, bb)) {
                Some(true)
            } else if reaches(&succs, ba, bb) {
                None
            } else {
                Some(false)
            }
        };
        for (call, at) in invokes {
            let Some(&call_place) = place.get(&call) else {
                continue;
            };
            let args = ir
                .inst(call)
                .and_then(|x| x.op.list())
                .map_or(&[][..], |o| ir.operands_of(o));
            let Some(&arg) = args.get(d.arg) else {
                calls.push(Call {
                    method: m,
                    at,
                    shape: Shape::Other,
                    because: "no such argument".to_owned(),
                });
                continue;
            };
            let mut shape = Shape::Literal;
            let mut because = String::new();
            let mut work = vec![arg];
            let mut seen = BTreeSet::new();
            'walk: while let Some(v) = work.pop() {
                if !seen.insert(v) {
                    continue;
                }
                let def = ir.value(v).and_then(|x| x.def.inst());
                let Some(inst) = def.and_then(|i| ir.inst(i)) else {
                    shape = Shape::Other;
                    "parameter".clone_into(&mut because);
                    break;
                };
                if seen.len() > MAX_SLICE {
                    shape = Shape::Other;
                    "too many values".clone_into(&mut because);
                    break;
                }
                match inst.op.name() {
                    "const" => {}
                    "sget" => shape = shape.max(Shape::Table),
                    // A merge that only ever carries one value (a register a loop or a
                    // handler keeps) is that value; any other merge depends on the path.
                    "phi" => {
                        let mut leaves = BTreeSet::new();
                        let mut phis = vec![inst];
                        let mut met = BTreeSet::from([v]);
                        while let Some(phi) = phis.pop() {
                            for a in ir.uses_of(phi) {
                                let def = ir.value(a).and_then(|x| x.def.inst());
                                match def.and_then(|i| ir.inst(i)) {
                                    Some(x) if x.op.is_phi() => {
                                        if met.insert(a) {
                                            phis.push(x);
                                        }
                                    }
                                    _ => {
                                        leaves.insert(a);
                                    }
                                }
                            }
                            if leaves.len() > 1 || met.len() > MAX_SLICE {
                                break;
                            }
                        }
                        if leaves.len() == 1 {
                            work.extend(leaves);
                        } else {
                            shape = Shape::Other;
                            "a merge of different values".clone_into(&mut because);
                            break;
                        }
                    }
                    "unary" | "binary" | "compare" | "check-cast" | "instance-of"
                    | "array-length" | "aget" => {
                        work.extend(inst.op.fixed_uses().into_iter().flatten());
                    }
                    "new-array" | "filled-new-array" => {
                        work.extend(ir.uses_of(inst));
                        if term_reads.contains(&v) {
                            shape = Shape::Other;
                            "the array is returned or thrown".clone_into(&mut because);
                            break;
                        }
                        for &r in readers.get(&v).map_or(&[][..], Vec::as_slice) {
                            if r == call {
                                continue;
                            }
                            let (Some(reader), Some(&p)) = (ir.inst(r), place.get(&r)) else {
                                shape = Shape::Other;
                                "an unplaced reader".clone_into(&mut because);
                                break 'walk;
                            };
                            let [array, index, value] = reader.op.fixed_uses();
                            match reader.op.name() {
                                "aget" | "array-length" => {}
                                // The array is a static table from here on (d8 reads the
                                // table it has just stored from the register).
                                "sput" => shape = shape.max(Shape::Table),
                                "aput"
                                    if array == Some(v) && index != Some(v) && value != Some(v) =>
                                {
                                    match decides(p, call_place) {
                                        Some(true) => {
                                            work.extend([index, value].into_iter().flatten());
                                        }
                                        Some(false) => {}
                                        None => {
                                            shape = Shape::Other;
                                            "an element store on some paths only"
                                                .clone_into(&mut because);
                                            break 'walk;
                                        }
                                    }
                                }
                                "fill-array-data" if decides(p, call_place).is_some() => {}
                                other => {
                                    shape = Shape::Other;
                                    because = format!("the array escapes to {other}");
                                    break 'walk;
                                }
                            }
                        }
                    }
                    other => {
                        shape = Shape::Other;
                        other.clone_into(&mut because);
                        break;
                    }
                }
            }
            calls.push(Call {
                method: m,
                at,
                shape,
                because,
            });
        }
    }
    calls.sort_unstable();
    (calls, unavailable)
}

/// What the stage recorded for one method: its outcome, its refusals by reason, and the
/// assumption counters its record keeps beside them (`assumes-*`, no refusals: the report
/// moves them to its assumptions' section, `docs/DEOBF.md` §12.3).
#[derive(Default)]
struct Why {
    outcome: Option<MethodOutcome>,
    refusals: BTreeMap<&'static str, u32>,
    assumptions: BTreeMap<&'static str, u32>,
}

impl Why {
    fn of(outcome: Option<MethodOutcome>, record: Option<&MethodDeobf>) -> Self {
        let mut why = Self {
            outcome,
            ..Self::default()
        };
        for (&k, &n) in record.map(|r| &r.refusals).into_iter().flatten() {
            let assumption = k == dexrs_deobf::FRAMEWORK_INIT_KEY
                || dexrs_deobf::TRUST_READ_KEYS.contains(&k)
                || k.starts_with("assumes-");
            if assumption {
                why.assumptions.insert(k, n);
            } else {
                why.refusals.insert(k, n);
            }
        }
        why
    }

    /// Whether the stage recorded a refusal for the method, or refused it outright.
    fn refused(&self) -> bool {
        !self.refusals.is_empty() || matches!(self.outcome, Some(MethodOutcome::Refused(_)))
    }

    fn text(&self) -> String {
        let list = |m: &BTreeMap<&str, u32>| {
            m.iter()
                .map(|(k, n)| format!("{k} x{n}"))
                .collect::<Vec<String>>()
                .join(", ")
        };
        format!(
            "outcome {}, refusals [{}], assumptions [{}]",
            self.outcome
                .map_or("none (the stage did not run)", MethodOutcome::name),
            list(&self.refusals),
            list(&self.assumptions)
        )
    }
}

/// The decryptor's calls in one export, read from the in-process plan.
#[derive(Default)]
struct Analysis {
    /// The call sites in the bytecode.
    sites: usize,
    /// The calls in the lift.
    lifted: Vec<Call>,
    /// The calls the IRs the export prints still hold.
    left: Vec<Call>,
    /// The calling methods whose lift, or whose printed IR, could not be had, with why.
    unavailable: Vec<(MethodId, &'static str, String)>,
    /// The calling methods' descriptors.
    names: BTreeMap<MethodId, String>,
    /// The calling methods' units.
    units: BTreeMap<MethodId, String>,
    /// What the stage recorded for the calling methods.
    reasons: BTreeMap<MethodId, Why>,
    /// The sites a fold record has the decryptor call as root at.
    folded: BTreeSet<(MethodId, u32)>,
}

impl Analysis {
    /// The calls of `d` in the plan's program, `report` being the plan's export.
    fn of(
        program: &Program<'_>,
        plan: &dexrs_idioms::Plan,
        opts: &DecompileOptions,
        hooks: &Hooks<'_>,
        report: &ExportReport,
        d: &Decryptor,
    ) -> Self {
        let run = StageRun::of(plan).expect("the plan has the stage");
        let s = program.symbols();
        let target = s
            .lookup_method_desc(d.method)
            .unwrap_or_else(|| panic!("the program names no {}", d.method));
        let (lifted, lift_failed) = decryptor_calls(program, None, opts, hooks, d);
        let (left, failed) = decryptor_calls(program, Some(run), opts, hooks, d);
        let mut a = Self {
            sites: program.xrefs_to_method(target).len(),
            lifted,
            left,
            ..Self::default()
        };
        a.unavailable
            .extend(lift_failed.into_iter().map(|(m, why)| (m, "the lift", why)));
        a.unavailable.extend(
            failed
                .into_iter()
                .map(|(m, why)| (m, "the printed IR", why)),
        );
        let methods: BTreeSet<MethodId> = program
            .xrefs_to_method(target)
            .iter()
            .map(|x| x.method)
            .collect();
        for &m in &methods {
            a.names.insert(m, s.method_descriptor(m));
            a.reasons.insert(m, Why::of(run.outcome(m), run.record(m)));
        }
        for unit in &report.units {
            for m in &unit.methods {
                if methods.contains(&m.method) {
                    a.units.insert(m.method, unit.path.clone());
                }
            }
        }
        let (class, name) = d.method.split_once("->").unwrap_or_default();
        for (m, record) in dexrs_decompile::stage_records(plan) {
            for f in &record.folds {
                if let FoldRoot::Call {
                    class: c,
                    name: n,
                    descriptor,
                    ..
                } = &f.root
                {
                    if &**c == class && format!("{n}{descriptor}") == name {
                        a.folded.insert((m, f.at.0));
                    }
                }
            }
        }
        a
    }

    /// The call at `c`'s site in the lift (the program's own), else `c`.
    fn original<'a>(&'a self, c: &'a Call) -> &'a Call {
        self.lifted
            .iter()
            .find(|l| (l.method, l.at) == (c.method, c.at))
            .unwrap_or(c)
    }

    /// The shape of the argument of the call at `c`'s site in the lift, else in the printed
    /// IR.
    fn original_shape(&self, c: &Call) -> Shape {
        self.original(c).shape
    }

    /// Prints the calls and checks the left ones: every left call with a constant argument
    /// whose value no fold has as root must be in a method the stage recorded a refusal for or
    /// refused. Returns the failures.
    fn check(&self, label: &str) -> Vec<String> {
        let mut failures = Vec::new();
        let by_shape = |calls: &[Call], shape: &dyn Fn(&Call) -> Shape| {
            [Shape::Literal, Shape::Table, Shape::Other].map(|k| {
                let n = calls.iter().filter(|c| shape(c) == k).count();
                format!("{n} {}", k.name())
            })
        };
        println!(
            "{label}: {} call sites in the bytecode; the lift holds {} calls: {}",
            self.sites,
            self.lifted.len(),
            by_shape(&self.lifted, &|c| c.shape).join(", ")
        );
        let mut others: BTreeMap<&str, usize> = BTreeMap::new();
        for c in self.lifted.iter().filter(|c| c.shape == Shape::Other) {
            *others.entry(c.because.as_str()).or_default() += 1;
        }
        println!("{label}: what makes the lift's other arguments other: {others:?}");
        let folded_kept = self
            .left
            .iter()
            .filter(|c| self.folded.contains(&(c.method, c.at)))
            .count();
        println!(
            "{label}: {} folds have the decryptor call as root; the IRs the export prints hold {} calls (arguments as the lift builds them: {}), {folded_kept} of them folded with the call kept",
            self.folded.len(),
            self.left.len(),
            by_shape(&self.left, &|c| self.original_shape(c)).join(", ")
        );
        if self.sites == 0 {
            failures.push(format!(
                "{label}: the bytecode has no call of the decryptor"
            ));
        }
        for (m, what, why) in &self.unavailable {
            let name = self.names.get(m).map_or("?", String::as_str);
            println!("{label}: no IR ({what}) for {name}: {why}");
            if *what == "the printed IR" && self.lifted.iter().any(|c| c.method == *m) {
                failures.push(format!(
                    "{label}: {name}: the IR the export prints could not be had although the method lifts: {why}"
                ));
            }
        }
        for c in &self.left {
            let shape = self.original_shape(c);
            let because = &self.original(c).because;
            let folded = self.folded.contains(&(c.method, c.at));
            let empty = Why::default();
            let why = self.reasons.get(&c.method).unwrap_or(&empty);
            let name = self.names.get(&c.method).map_or("?", String::as_str);
            let unit = self.units.get(&c.method).map_or("?", String::as_str);
            println!(
                "{label}: left: {name} at {:#06x} ({unit}), argument {}{}{}: {}",
                c.at,
                shape.name(),
                if because.is_empty() {
                    String::new()
                } else {
                    format!(" ({because})")
                },
                if folded { ", value folded" } else { "" },
                why.text()
            );
            if shape.constant() && !folded && !why.refused() {
                failures.push(format!(
                    "{label}: {name} at {:#06x} ({unit}): a call with a constant argument ({}) left without a refusal reason ({})",
                    c.at,
                    shape.name(),
                    why.text()
                ));
            }
        }
        failures
    }

    /// The units holding a left call.
    fn left_units(&self) -> BTreeSet<&str> {
        self.left
            .iter()
            .filter_map(|c| self.units.get(&c.method).map(String::as_str))
            .collect()
    }
}

/// One sample's three exports and the in-process plan's analysis of its decryptor.
struct Run {
    none: CliExport,
    on: CliExport,
    strict: CliExport,
    calls: Option<Analysis>,
}

/// Exports `input` three times with the binary and, given a decryptor, plans it in process
/// with the plugin (the same options and helper as the binary's run) for its calls.
fn run_sample(
    input: &Path,
    out: &Path,
    min_sdk: u32,
    tool: Option<&JdkHelperBuild>,
    decryptor: Option<&Decryptor>,
) -> Run {
    let cache = out.join("cache");
    let java = tool.map(|t| t.jdk().java.clone());
    let base = vec![format!("string-decrypt.min-sdk={min_sdk}")];
    let mut strict_settings = base.clone();
    strict_settings.push("string-decrypt.trust-statics=false".to_owned());
    let none = deobf_common::cli_export(input, &out.join("none"), None, None, None, &cache);
    let on = deobf_common::cli_export(
        input,
        &out.join("on"),
        None,
        Some(&base),
        java.as_deref(),
        &cache,
    );
    let strict = deobf_common::cli_export(
        input,
        &out.join("strict"),
        None,
        Some(&strict_settings),
        java.as_deref(),
        &cache,
    );
    for e in [&on, &strict] {
        assert_eq!(
            e.has_helper(),
            tool.is_some(),
            "{}: helper {}",
            input.display(),
            e.helper()
        );
        let defects = deobf_common::stage_defects(&e.report);
        assert!(defects.is_empty(), "{}: {defects:?}", input.display());
    }
    let calls = decryptor.map(|d| {
        let plugins = deobf_common::resolve(&base);
        let helper = tool.map(|t| deobf_common::helper(t, &plugins));
        let jdk = helper.as_ref().map(|h| h as &dyn dexrs_plugin::JdkOracle);
        let lib = out.join("lib");
        let calls =
            deobf_common::with_plan(input, None, &plugins, jdk, |program, plan, opts, hooks| {
                let _ = std::fs::remove_dir_all(&lib);
                std::fs::create_dir_all(&lib).unwrap();
                let report = dexrs_decompile::export(program, plan, &lib, opts, hooks);
                assert!(report.errors.is_empty(), "{:?}", report.errors);
                Analysis::of(program, plan, opts, hooks, &report, d)
            });
        // The in-process export is the binary's.
        let (a, b) = (
            deobf_common::java_texts(&on.dir),
            deobf_common::java_texts(&lib),
        );
        let differ = a
            .keys()
            .chain(b.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|k| a.get(*k) != b.get(*k))
            .count();
        assert_eq!(
            differ,
            0,
            "{}: the in-process export differs from the binary's in {differ} files",
            input.display()
        );
        calls
    });
    Run {
        none,
        on,
        strict,
        calls,
    }
}

/// The tier rule of the real applications on `run`'s exports with the plugin against the one
/// without: (holds, the drops listed with their reasons, the summary line).
fn tier_rule(label: &str, without: &CliExport, with: &CliExport) -> (bool, Vec<String>, String) {
    let code = oracle::num(&without.report, &["methods", "with_code"]);
    let (a, b) = (without.tier12(), with.tier12());
    let floor = a.saturating_sub(code / 200);
    let (fa, fb) = (without.fallbacks(), with.fallbacks());
    let drops: Vec<String> = fb
        .iter()
        .filter(|(m, _)| !fa.contains_key(*m))
        .map(|(m, why)| format!("{m}: {why}"))
        .collect();
    let line = format!(
        "{label}: {code} methods with code; tier 1 or 2 without the plugin {a}, with it {b} (floor {floor}); {} methods drop below tier 2",
        drops.len()
    );
    (b >= floor, drops, line)
}

/// The stage section's counts worth printing: folds, refusals, outcomes and the trust-statics
/// counts.
fn stage_counts(e: &CliExport) -> String {
    let s = e.report.get("stage");
    let get = |k: &str| {
        s.and_then(|s| s.get(k))
            .map(JsonValue::to_json)
            .unwrap_or_default()
    };
    format!(
        "outcomes {} folds {} refusals {} assumptions {}",
        get("outcomes"),
        get("folds"),
        get("refusals"),
        get("assumptions")
    )
}

fn sample(test: &str, file: &str) -> Option<(PathBuf, Option<&'static JdkHelperBuild>)> {
    let dir = deobf_common::samples(test)?;
    let path = dir.join(file);
    if !path.is_file() {
        eprintln!("skipping {test}: {} is missing", path.display());
        return None;
    }
    let tool = dexrs_testkit::jdkhelper().ok();
    if tool.is_none() {
        println!("{test}: no JDK 17 or newer: the runs have no JVM helper");
    }
    Some((path, tool))
}

/// The simple name a class prints under in an export: the name of the file whose
/// `/* renamed from: <binary> */` comment names it, else its own simple name.
fn printed_name(dir: &Path, class: &str) -> String {
    let (package, simple) = class.rsplit_once('.').unwrap_or(("", class));
    let pdir = dir.join(package.replace('.', "/"));
    let marker = format!("/* renamed from: {class} */");
    for (rel, path) in oracle::java_units(&pdir) {
        if rel.contains('/') {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        if text.contains(&marker) {
            return rel.trim_end_matches(".java").to_owned();
        }
    }
    simple.to_owned()
}

/// How many times the export `dir` prints a call of `d` qualified by its class's name
/// (comments and literals excluded): a count for the reader, not a check.
fn printed_calls(dir: &Path, d: &Decryptor) -> usize {
    let needle = format!("{}.{}(", printed_name(dir, &d.class()), d.name());
    oracle::java_units(dir)
        .values()
        .map(|p| {
            let code = deobf_common::code_only(&std::fs::read_to_string(p).unwrap());
            code.match_indices(&needle)
                .filter(|(i, _)| {
                    !code[..*i]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$')
                })
                .count()
        })
        .sum()
}

/// Prints and checks the decryptor calls of `run` (the module's documentation); prints the
/// `^` operators of every unit that holds a left call.
fn check_calls(label: &str, run: &Run, d: &Decryptor) -> Vec<String> {
    for (side, e) in [
        ("without the plugin", &run.none),
        ("with it", &run.on),
        ("trust-statics=false", &run.strict),
    ] {
        println!(
            "{label} {side}: {} calls of {} printed qualified",
            printed_calls(&e.dir, d),
            d.method
        );
    }
    let Some(a) = &run.calls else {
        return vec![format!("{label}: no in-process analysis of {}", d.method)];
    };
    let failures = a.check(&format!("{label} with it"));
    let mut xor: Vec<(usize, &str)> = a
        .left_units()
        .into_iter()
        .map(|u| (deobf_common::xor_count(&run.on.dir, u), u))
        .collect();
    xor.sort_unstable_by(|x, y| y.cmp(x));
    println!(
        "{label} with it: {} ^ in the {} units holding a left call: {xor:?}",
        xor.iter().map(|(n, _)| n).sum::<usize>(),
        xor.len()
    );
    failures
}

#[test]
#[ignore = "reads DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
fn apk_deobf_mistral() {
    let test = "apk_deobf_mistral";
    let Some((path, tool)) = sample(test, "com.mistral.jon.classes.dex") else {
        return;
    };
    let Some(tool) = tool else {
        println!("skipping {test}: the acceptance runs with the JVM helper, which needs a JDK");
        return;
    };
    let d = Decryptor {
        method: "Lz/bdh;->a([B)Ljava/lang/String;",
        arg: 0,
    };
    let out = Scratch::new(test);
    let run = run_sample(&path, &out, 21, Some(tool), Some(&d));
    let xor: Vec<(&str, usize)> = [
        ("without the plugin", &run.none),
        ("with it", &run.on),
        ("trust-statics=false", &run.strict),
    ]
    .iter()
    .map(|(s, e)| (*s, deobf_common::xor_count(&e.dir, "com/mistral/jon/")))
    .collect();
    for (s, e) in [("with it", &run.on), ("trust-statics=false", &run.strict)] {
        println!("{test} {s}: {} ({:.1} s)", stage_counts(e), e.seconds);
    }
    println!("{test} without the plugin: {:.1} s", run.none.seconds);
    println!("{test}: ^ in com/mistral/jon: {xor:?} (limit {MISTRAL_XOR_LIMIT} with the plugin)");
    let (holds, drops, line) = tier_rule(test, &run.none, &run.on);
    println!("{line} (rule {})", if holds { "holds" } else { "fails" });
    for d in &drops {
        println!("{test}: drop {d}");
    }
    let mut failures = check_calls(test, &run, &d);
    if xor[1].1 > MISTRAL_XOR_LIMIT {
        failures.push(format!(
            "{test}: {} ^ operators left in com/mistral/jon, more than {MISTRAL_XOR_LIMIT}",
            xor[1].1
        ));
    }
    for f in &failures {
        println!("FAILED {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}

#[test]
#[ignore = "reads DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
fn apk_deobf_ollvm() {
    let test = "apk_deobf_ollvm";
    let Some((path, tool)) = sample(test, "CrackMe_OLLVM.apk") else {
        return;
    };
    let d = Decryptor {
        method: "Ld/d/a/b;->a(Ljava/lang/String;)Ljava/lang/String;",
        arg: 0,
    };
    let out = Scratch::new(test);
    let run = run_sample(&path, &out, 21, tool, Some(&d));
    for (s, e) in [("with it", &run.on), ("trust-statics=false", &run.strict)] {
        println!("{test} {s}: {} ({:.1} s)", stage_counts(e), e.seconds);
    }
    println!("{test} without the plugin: {:.1} s", run.none.seconds);
    let (holds, drops, line) = tier_rule(test, &run.none, &run.on);
    println!("{line} (rule {})", if holds { "holds" } else { "fails" });
    for d in &drops {
        println!("{test}: drop {d}");
    }
    let failures = check_calls(test, &run, &d);
    for f in &failures {
        println!("FAILED {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}

#[test]
#[ignore = "reads DEXRS_DEOBF_SAMPLES; run by scripts/check.sh --apk"]
fn apk_deobf_gemalto() {
    let test = "apk_deobf_gemalto";
    let Some((path, tool)) = sample(test, "gemalto.heavy-obfuscate6.dex") else {
        return;
    };
    let out = Scratch::new(test);
    let run = run_sample(&path, &out, 21, tool, None);
    for (s, e) in [("with it", &run.on), ("trust-statics=false", &run.strict)] {
        println!("{test} {s}: {} ({:.1} s)", stage_counts(e), e.seconds);
        let (holds, drops, line) = tier_rule(&format!("{test} {s}"), &run.none, e);
        println!("{line} (rule {})", if holds { "holds" } else { "fails" });
        for d in &drops {
            println!("{test} {s}: drop {d}");
        }
        assert!(holds, "{line}");
    }
    println!("{test} without the plugin: {:.1} s", run.none.seconds);
}

/// The calls of `method` in the lift of the fixture `dex`, as (calling method, shape).
fn lifted_calls(dex: &Path, method: &'static str, arg: usize) -> Vec<(String, Shape)> {
    let d = Decryptor { method, arg };
    let mut out = None;
    dexrs::commands::with_program(dex, &dexrs::commands::FrameworkChoice::Embedded, |p| {
        let opts = DecompileOptions::default();
        let (calls, unavailable) = decryptor_calls(p, None, &opts, &Hooks::none(), &d);
        assert!(unavailable.is_empty(), "{unavailable:?}");
        let s = p.symbols();
        out = Some(
            calls
                .iter()
                .map(|c| (s.method_descriptor(c.method), c.shape))
                .collect(),
        );
        Ok(())
    })
    .unwrap();
    out.unwrap()
}

#[test]
fn decryptor_arguments_are_classified_from_the_program() {
    use dexrs_testkit::{DeobfSet, DeobfVariant};
    // The com.mistral.jon shape (trust set, mj): `Dec.a(new byte[]{(byte) ((int) a[0] ^ ..),
    // ..})` from each static initialiser, element by element from the class's own key table,
    // which the printed Java of the stage-off export shows as a computed initialiser. The d8
    // debug variant reads the table again for every element; d8 --release and R8 forward the
    // constants the initialiser has just stored, so the bytes are built from literals there.
    for (v, shape) in [
        (DeobfVariant::Debug, Shape::Table),
        (DeobfVariant::Release, Shape::Literal),
        (DeobfVariant::R8, Shape::Literal),
    ] {
        let dex = DeobfSet::new("trust").dex(v);
        assert_eq!(
            lifted_calls(&dex, "Lmj/Dec;->a([B)Ljava/lang/String;", 0),
            [
                ("Lmj/Screen;-><clinit>()V".to_owned(), shape),
                ("Lmj/Upload;-><clinit>()V".to_owned(), shape),
            ],
            "{}",
            dex.display()
        );
    }
    let crypto = DeobfSet::new("crypto").dex(DeobfVariant::Debug);
    let calls = lifted_calls(
        &crypto,
        "Lcrypto/fixture/Dec;->a(Ljava/lang/String;)Ljava/lang/String;",
        0,
    );
    assert!(!calls.is_empty());
    assert!(calls.iter().all(|(_, s)| *s == Shape::Literal), "{calls:?}");
    // StringFog: two arrays of literals; the implementation's call takes the parameters.
    let fog = DeobfSet::new("stringfog").dex(DeobfVariant::Debug);
    for arg in [0, 1] {
        let calls = lifted_calls(
            &fog,
            "Lcom/yausername/youtubedl_android/StringFog;->decrypt([B[B)Ljava/lang/String;",
            arg,
        );
        assert!(!calls.is_empty());
        assert!(calls.iter().all(|(_, s)| *s == Shape::Literal), "{calls:?}");
    }
    // The implementation's call: from the facade with its parameters, from `viaImpl` with
    // literals (the receiver is argument 0 of a virtual call).
    let mut calls = lifted_calls(
        &fog,
        "Lcom/github/megatronking/stringfog/xor/StringFogImpl;->decrypt([B[B)Ljava/lang/String;",
        1,
    );
    calls.sort();
    assert_eq!(
        calls,
        [
            (
                "Lcom/yausername/youtubedl_android/StringFog;->decrypt([B[B)Ljava/lang/String;"
                    .to_owned(),
                Shape::Other
            ),
            (
                "Lsf/fixture/Use;->viaImpl()Ljava/lang/String;".to_owned(),
                Shape::Literal
            ),
        ]
    );
}

#[test]
fn left_calls_of_the_trust_set_are_judged_by_their_methods_refusals() {
    // Without the JVM helper the stage cannot run Dec.a's Cipher: both static initialisers'
    // calls are left, their arguments built from the key tables, and the stage must say why.
    let dex = dexrs_testkit::DeobfSet::new("trust").dex(dexrs_testkit::DeobfVariant::Debug);
    let d = Decryptor {
        method: "Lmj/Dec;->a([B)Ljava/lang/String;",
        arg: 0,
    };
    let plugins = deobf_common::resolve(&["string-decrypt.min-sdk=21".to_owned()]);
    let scratch = Scratch::new("deobf-samples-trust");
    let a = deobf_common::with_plan(&dex, None, &plugins, None, |program, plan, opts, hooks| {
        let report = dexrs_decompile::export(program, plan, &scratch, opts, hooks);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        Analysis::of(program, plan, opts, hooks, &report, &d)
    });
    assert_eq!(a.sites, 2);
    assert_eq!(a.left.len(), 2, "{:?}", a.left);
    for c in &a.left {
        assert_eq!(a.original_shape(c), Shape::Table);
        let why = &a.reasons[&c.method];
        assert!(why.refused(), "{}", why.text());
    }
    assert_eq!(
        a.left_units(),
        BTreeSet::from(["mj/Screen.java", "mj/Upload.java"])
    );
    assert!(a.check("trust").is_empty());
    // Had the stage recorded nothing for a method, its left call would fail the check.
    let mut silent = Analysis {
        reasons: BTreeMap::new(),
        ..a
    };
    assert_eq!(silent.check("trust").len(), 2);
    // Nor do the assumption counters stand in for a refusal.
    let mut record = MethodDeobf::default();
    record.refuse(dexrs_deobf::FRAMEWORK_INIT_KEY);
    for k in dexrs_deobf::TRUST_READ_KEYS {
        record.refuse(k);
    }
    for c in &silent.left.clone() {
        silent.reasons.insert(
            c.method,
            Why::of(Some(MethodOutcome::Cleaned), Some(&record)),
        );
    }
    assert_eq!(silent.check("trust").len(), 2);
}

#[test]
fn only_refusals_and_refused_outcomes_explain_a_left_call() {
    let mut record = MethodDeobf::default();
    record.refuse(dexrs_deobf::FRAMEWORK_INIT_KEY);
    for k in dexrs_deobf::TRUST_READ_KEYS {
        record.refuse(k);
    }
    let why = Why::of(Some(MethodOutcome::Cleaned), Some(&record));
    assert!(!why.refused(), "{}", why.text());
    assert_eq!(why.assumptions.len(), 4);
    assert!(!Why::of(None, None).refused());
    assert!(Why::of(Some(MethodOutcome::Refused("budget")), None).refused());
    record.refuse("mutable");
    let why = Why::of(Some(MethodOutcome::Unchanged), Some(&record));
    assert!(why.refused());
    assert_eq!(
        why.text(),
        "outcome unchanged, refusals [mutable x1], assumptions [assumes-framework-init x1, assumes-trust-statics-a x1, assumes-trust-statics-b x1, assumes-trust-statics-c x1]"
    );
}

#[test]
fn dominators_and_reachability_of_a_diamond_a_loop_and_an_unreachable_node() {
    // 0 -> 1, 2; 1 -> 3; 2 -> 3; 3 -> 4, 1 (a loop back to 1); 5 unreachable.
    let succs = vec![vec![1, 2], vec![3], vec![3], vec![4, 1], vec![], vec![4]];
    let idom = immediate_dominators(&succs, 0);
    assert_eq!(idom, [None, Some(0), Some(0), Some(0), Some(3), None]);
    assert!(dominates(&idom, 0, 4));
    assert!(dominates(&idom, 3, 4));
    assert!(!dominates(&idom, 1, 3));
    assert!(!dominates(&idom, 2, 3));
    assert!(!dominates(&idom, 0, 5));
    assert!(dominates(&idom, 5, 5));
    assert_eq!(immediate_dominators(&succs, 9), [None; 6]);
    // Reachability over at least one edge: 1 is on the loop, 0 and 4 are not.
    assert!(reaches(&succs, 3, 1) && reaches(&succs, 1, 1) && reaches(&succs, 5, 4));
    assert!(!reaches(&succs, 0, 0) && !reaches(&succs, 4, 4) && !reaches(&succs, 4, 0));
    assert!(!reaches(&succs, 9, 0));
}

/// Hand-written shapes of a decryptor's argument (`Lq/S;->d([B)`), one method each, named
/// after what the argument is.
const SHAPES_SMALI: &str = r#"
.class public final Lq/S;
.super Ljava/lang/Object;

.field static T:[J
.field static K:[B
.field f:[B

.method public static d([B)Ljava/lang/String;
    .registers 2
    const-string v0, "x"
    return-object v0
.end method

.method public static sink([B)V
    .registers 1
    return-void
.end method

.method public static literal()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x2
    new-array v0, v0, [B
    const/4 v1, 0x0
    const/4 v2, 0x7
    aput-byte v2, v0, v1
    const/4 v1, 0x1
    aput-byte v2, v0, v1
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static table()Ljava/lang/String;
    .registers 5
    const/4 v0, 0x1
    new-array v0, v0, [B
    sget-object v1, Lq/S;->T:[J
    const/4 v2, 0x0
    aget-wide v3, v1, v2
    long-to-int v3, v3
    xor-int/lit8 v3, v3, 0x5
    int-to-byte v3, v3
    aput-byte v3, v0, v2
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static field()Ljava/lang/String;
    .registers 1
    sget-object v0, Lq/S;->K:[B
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static dominating(Z)Ljava/lang/String;
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [B
    const/4 v1, 0x0
    aput-byte v1, v0, v1
    if-eqz p0, :a
    const/4 v2, 0x1
    goto :b
    :a
    const/4 v2, 0x2
    :b
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static escapes()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x1
    new-array v0, v0, [B
    const/4 v1, 0x0
    aput-byte v1, v0, v1
    invoke-static {v0}, Lq/S;->sink([B)V
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static stored()Ljava/lang/String;
    .registers 1
    const/4 v0, 0x1
    new-array v0, v0, [B
    sput-object v0, Lq/S;->K:[B
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static ownTable()Ljava/lang/String;
    .registers 6
    const/4 v0, 0x1
    new-array v0, v0, [J
    sput-object v0, Lq/S;->T:[J
    const-wide/16 v1, 0x7
    const/4 v3, 0x0
    aput-wide v1, v0, v3
    const/4 v4, 0x1
    new-array v4, v4, [B
    aget-wide v1, v0, v3
    long-to-int v1, v1
    int-to-byte v1, v1
    aput-byte v1, v4, v3
    invoke-static {v4}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static later()Ljava/lang/String;
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [B
    const/4 v1, 0x0
    aput-byte v1, v0, v1
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v2
    const/4 v3, 0x5
    aput-byte v3, v0, v1
    return-object v2
.end method

.method public static looped(I)Ljava/lang/String;
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [B
    const/4 v1, 0x0
    :top
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v2
    aput-byte v1, v0, v1
    if-nez p0, :top
    return-object v2
.end method

.method public static carried(I)Ljava/lang/String;
    .registers 4
    const/4 v0, 0x0
    new-array v0, v0, [B
    :top
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v1
    add-int/lit8 p0, p0, -0x1
    if-nez p0, :top
    return-object v1
.end method

.method public instanceStored()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x1
    new-array v0, v0, [B
    iput-object v0, p0, Lq/S;->f:[B
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static conditional(Z)Ljava/lang/String;
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [B
    if-eqz p0, :skip
    const/4 v1, 0x0
    const/4 v2, 0x3
    aput-byte v2, v0, v1
    :skip
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static merged(Z)Ljava/lang/String;
    .registers 2
    const/4 v0, 0x0
    new-array v0, v0, [B
    if-eqz p0, :go
    const/4 v0, 0x1
    new-array v0, v0, [B
    :go
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public instance()Ljava/lang/String;
    .registers 2
    iget-object v0, p0, Lq/S;->f:[B
    invoke-static {v0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static parameter([B)Ljava/lang/String;
    .registers 1
    invoke-static {p0}, Lq/S;->d([B)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method
"#;

#[test]
fn hand_written_argument_shapes_are_classified() {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(
        || PathBuf::from("/opt/github/jadx/jadx-cli/build/install/jadx/lib"),
        PathBuf::from,
    );
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
        return;
    }
    let Ok(jdk) = dexrs_testkit::jdk() else {
        eprintln!("skipped: no JDK");
        return;
    };
    let dir = Scratch::new("deobf-samples-shapes");
    std::fs::write(dir.join("S.smali"), SHAPES_SMALI).unwrap();
    let dex = dir.join("shapes.dex");
    let ran = deobf_common::run_bounded(
        std::process::Command::new(&jdk.java)
            .arg("-cp")
            .arg(format!("{}/*", lib.display()))
            .arg("com.android.tools.smali.smali.Main")
            .args(["a", "--api", "26", "-o"])
            .arg(&dex)
            .arg(dir.join("S.smali")),
        std::time::Duration::from_secs(300),
        &dir.join("smali"),
    )
    .unwrap();
    assert!(ran.status.success(), "{}{}", ran.stdout, ran.stderr);
    let mut calls = lifted_calls(&dex, "Lq/S;->d([B)Ljava/lang/String;", 0);
    calls.sort();
    let shape = |name: &str| {
        calls
            .iter()
            .find(|(m, _)| m.starts_with(&format!("Lq/S;->{name}(")))
            .map(|(_, s)| *s)
    };
    let expected = [
        ("literal", Shape::Literal),
        ("dominating", Shape::Literal),
        ("table", Shape::Table),
        ("field", Shape::Table),
        ("stored", Shape::Table),
        ("ownTable", Shape::Table),
        ("later", Shape::Literal),
        ("carried", Shape::Literal),
        ("escapes", Shape::Other),
        ("instanceStored", Shape::Other),
        ("looped", Shape::Other),
        ("conditional", Shape::Other),
        ("merged", Shape::Other),
        ("instance", Shape::Other),
        ("parameter", Shape::Other),
    ];
    assert_eq!(calls.len(), expected.len(), "{calls:?}");
    for (name, s) in expected {
        assert_eq!(shape(name), Some(s), "{name}: {calls:?}");
    }
}
