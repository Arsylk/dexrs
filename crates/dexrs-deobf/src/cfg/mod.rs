//! Control-flow deobfuscation (`cfg-deobf`) IR stage and plugin (`docs/VM.md` §5).
//!
//! Provides two fuel-bounded, deterministic, verifier-gated passes over [`MethodIr`]:
//! 1. **Opaque predicate & constant-branch folding** (`opaque`): proves constant and
//!    two's-complement-sound algebraic tautologies/contradictions on `If` and `Switch`
//!    terminators, rewrites them to unconditional `Goto`s, and prunes unreachable blocks and
//!    dead strictly-pure feeder instructions.
//! 2. **Switch-dispatcher state-machine unflattening** (`unflatten`): detects OLLVM /
//!    `DexGuard` / `BlackObfuscator` flattened dispatcher loops, rewires constant and
//!    conditional/bridge state transitions directly to target blocks, reconstructs minimal SSA
//!    for carried variables, and contracts dead dispatcher blocks.
//!
//! Every candidate IR is verified with [`dexrs_ir::verify`] (and [`dexrs_ir::verify_with`]
//! when symbol tables are available); any failure fails closed and preserves the last valid
//! IR.
//!
//! Can run standalone (`--plugins cfg-deobf`) or composed with `string-decrypt`
//! (`--plugins string-decrypt,cfg-deobf`), respecting [`HookSet`]'s single-[`IrStage`]
//! contract.

mod junk_fields;
pub(crate) mod opaque;
mod unflatten;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_ir::{
    BinOp, BlockId, ConstValue, Def, EdgeKind, Fuel, FuelExhausted, InstId, IrBuilder, MethodIr,
    NumKind, Op, Operands, SwitchId, Terminator, TypeHint, ValueId,
};
use dexrs_model::{ClassId, MethodId, Program, Symbols, TypeId};
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    ClassScan, FoldKind, FoldRecord, HookSet, IrStage, MethodDeobf, MethodOutcome, OptionKind,
    OptionSpec, Plugin, PluginOptions, PluginValue, StageCx, StageFacts, StageMethod, StageOutcome,
    StageReport,
};
use dexrs_vm::EvalFacts;

/// The `cfg-deobf` plugin id (`--plugins cfg-deobf`, `-P cfg-deobf.<option>=<value>`).
pub const CFG_ID: &str = "cfg-deobf";

/// The `cfg-deobf` plugin version.
pub const CFG_VERSION: &str = "0.1.0";

/// Default per-method fuel budget cap for `cfg-deobf`.
pub const DEFAULT_CFG_MAX_FUEL: i64 = 500_000;

/// Maximum combined `opaque -> unflatten` fixpoint rounds per method.
const MAX_CFG_ROUNDS: usize = 4;

/// Option schema for the `cfg-deobf` plugin.
pub static CFG_OPTIONS: [OptionSpec; 3] = [
    OptionSpec {
        name: "opaque-predicates",
        kind: OptionKind::Bool,
        default: PluginValue::Bool(true),
        doc: "fold constant and algebraically tautological branches",
    },
    OptionSpec {
        name: "unflatten",
        kind: OptionKind::Bool,
        default: PluginValue::Bool(true),
        doc: "unflatten switch-dispatcher control-flow state machines",
    },
    OptionSpec {
        name: "max-fuel",
        kind: OptionKind::Int {
            min: 0,
            max: i32::MAX as i64,
        },
        default: PluginValue::Int(DEFAULT_CFG_MAX_FUEL),
        doc: "maximum fuel spent per method in cfg-deobf",
    },
];

/// Typed options for [`clean_cfg`] and [`CfgDeobf`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CfgDeobfOptions {
    /// Fold constant and algebraically tautological `If` / `Switch` branches.
    pub opaque_predicates: bool,
    /// Unflatten switch-dispatcher state machines.
    pub unflatten: bool,
    /// Maximum fuel budget per method for CFG deobfuscation.
    pub max_fuel: u64,
}

impl Default for CfgDeobfOptions {
    fn default() -> Self {
        Self {
            opaque_predicates: true,
            unflatten: true,
            max_fuel: DEFAULT_CFG_MAX_FUEL as u64,
        }
    }
}

impl CfgDeobfOptions {
    /// Reads typed options from resolved [`PluginOptions`], falling back to defaults when
    /// unset.
    #[must_use]
    pub fn from_plugin(opts: &PluginOptions) -> Self {
        let def = Self::default();
        Self {
            opaque_predicates: opts
                .bool(CFG_ID, "opaque-predicates")
                .unwrap_or(def.opaque_predicates),
            unflatten: opts.bool(CFG_ID, "unflatten").unwrap_or(def.unflatten),
            max_fuel: opts
                .int(CFG_ID, "max-fuel")
                .and_then(|n| u64::try_from(n).ok())
                .unwrap_or(def.max_fuel),
        }
    }
}

/// Counts of control-flow deobfuscation rewrites applied to one method.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CfgStats {
    /// Number of opaque or constant branches folded into unconditional `Goto`s.
    pub opaque_branches_folded: u32,
    /// Number of unreachable blocks pruned.
    pub blocks_pruned: u32,
    /// Number of switch-dispatcher loops unflattened.
    pub dispatchers_unflattened: u32,
    /// Number of constant/bridge state transitions rewired.
    pub transitions_rewired: u32,
    /// Number of dead-only junk field writes and feeder instructions removed.
    pub junk_insts_removed: u32,
}

impl CfgStats {
    /// Whether any CFG rewrite took place.
    #[must_use]
    pub const fn changed(self) -> bool {
        self.opaque_branches_folded > 0
            || self.dispatchers_unflattened > 0
            || self.junk_insts_removed > 0
    }
}

/// Outcome of running [`clean_cfg`] on one method's IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CfgOutcome {
    /// Cleaned IR if any pass made a verified change; `None` when unchanged or refused.
    pub ir: Option<MethodIr>,
    /// Rewrite counts.
    pub stats: CfgStats,
    /// Fold records for folded branches and unflattened dispatchers.
    pub folds: Vec<FoldRecord>,
    /// Whether fuel ran out before completing all passes.
    pub fuel_exhausted: bool,
}

/// The `cfg-deobf` plugin and standalone [`IrStage`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CfgDeobf;

/// The `cfg-deobf` plugin singleton for registries.
pub static CFG_PLUGIN: CfgDeobf = CfgDeobf;

impl Plugin for CfgDeobf {
    fn id(&self) -> &'static str {
        CFG_ID
    }

    fn version(&self) -> &'static str {
        CFG_VERSION
    }

    fn options(&self) -> &'static [OptionSpec] {
        &CFG_OPTIONS
    }

    /// Offers `self` as the run's IR stage unless `string-decrypt` is also enabled, in which
    /// case `StringDecrypt` runs the composed `cfg-deobf + string-decrypt + cfg-deobf` stage.
    fn hooks<'h>(&'h self, opts: &PluginOptions, hooks: &mut HookSet<'h>) {
        if !opts.is_enabled(crate::ID) {
            hooks.stage(self);
        }
    }
}

impl IrStage for CfgDeobf {
    fn scan(
        &self,
        program: &Program<'_>,
        class: ClassId,
        cx: &StageCx<'_>,
        fuel: &mut Fuel,
    ) -> ClassScan {
        crate::scan::scan_class(program, class, cx, fuel)
    }

    fn merge(
        &self,
        program: &Program<'_>,
        scans: Vec<ClassScan>,
        cx: &StageCx<'_>,
        fuel: &mut Fuel,
    ) -> Box<dyn StageFacts> {
        Box::new(crate::scan::merge_scans(program, scans, cx, fuel))
    }

    fn clean(
        &self,
        program: &Program<'_>,
        facts: &dyn StageFacts,
        ir: &MethodIr,
        cx: &StageCx<'_>,
        fuel: &mut Fuel,
    ) -> StageOutcome {
        let opts = CfgDeobfOptions::from_plugin(cx.opts);
        let facts = facts.as_any().downcast_ref::<EvalFacts>();
        let out = clean_method_with_lift(program, facts, ir, &opts, Some(cx.lift), fuel);
        let mut record = MethodDeobf::default();
        if let Some(cleaned) = out.ir {
            record.folds = out.folds;
            if out.fuel_exhausted {
                record.refuse("budget-share");
            }
            StageOutcome::Cleaned {
                ir: cleaned,
                record,
            }
        } else if out.fuel_exhausted {
            record.refuse("budget");
            StageOutcome::Refused {
                reason: "budget",
                record,
            }
        } else {
            StageOutcome::Unchanged { record }
        }
    }

    fn notes(&self, record: &MethodDeobf, _opts: &PluginOptions) -> Vec<Box<str>> {
        let count = record
            .folds
            .iter()
            .filter(|f| f.kind == FoldKind::Branch)
            .count();
        if count == 0 {
            return Vec::new();
        }
        vec![format!("dex-rs cfg-deobf: {count} cfg rewrites").into_boxed_str()]
    }

    fn report(
        &self,
        program: &Program<'_>,
        _facts: &dyn StageFacts,
        methods: &[(MethodId, StageMethod<'_>)],
        _cx: &StageCx<'_>,
    ) -> StageReport {
        let s = program.symbols();
        let n = |x: u64| JsonValue::int(i64::try_from(x).unwrap_or(i64::MAX));
        let mut outcomes: BTreeMap<&str, u64> = BTreeMap::new();
        let mut refusals: BTreeMap<&str, u64> = BTreeMap::new();
        let mut total_branches: u64 = 0;
        let mut listed = Vec::new();
        for (m, sm) in methods {
            *outcomes.entry(sm.outcome.name()).or_default() += 1;
            let branches = sm
                .record
                .folds
                .iter()
                .filter(|f| f.kind == FoldKind::Branch)
                .count() as u64;
            total_branches = total_branches.saturating_add(branches);
            let mut method_refusals: u64 = 0;
            for (&reason, &k) in &sm.record.refusals {
                *refusals.entry(reason).or_default() += u64::from(k);
                method_refusals = method_refusals.saturating_add(u64::from(k));
            }
            if sm.outcome == MethodOutcome::Unchanged {
                continue;
            }
            listed.push(JsonValue::object([
                ("method", JsonValue::str(&s.method_descriptor(*m))),
                ("outcome", JsonValue::str(sm.outcome.name())),
                ("branches", n(branches)),
                ("refusals", n(method_refusals)),
            ]));
        }
        let mut report = StageReport::new();
        report.set("branches", n(total_branches));
        report.set(
            "outcomes",
            JsonValue::object(outcomes.iter().map(|(k, v)| (*k, n(*v)))),
        );
        report.set(
            "refusals",
            JsonValue::object(refusals.iter().map(|(k, v)| (*k, n(*v)))),
        );
        report.set("methods", JsonValue::Array(listed));
        report
    }
}

/// Runs CFG deobfuscation (`opaque-predicates` + `unflatten`) on one method's IR without a
/// [`Program`] symbol table (validated via [`dexrs_ir::verify`]).
pub fn clean_cfg(ir: &MethodIr, opts: &CfgDeobfOptions, fuel: &mut Fuel) -> CfgOutcome {
    run_cfg_passes(ir, None, None, None, None, None, opts, fuel)
}

/// Runs CFG deobfuscation on one method's IR with full [`Program`] symbol verification
/// ([`dexrs_ir::verify_with`]), optional whole-program [`EvalFacts`], and catch-all
/// `Throwable` type hint support.
pub(crate) fn clean_method(
    program: &Program<'_>,
    facts: Option<&EvalFacts>,
    ir: &MethodIr,
    opts: &CfgDeobfOptions,
    fuel: &mut Fuel,
) -> CfgOutcome {
    clean_method_with_lift(program, facts, ir, opts, None, fuel)
}

/// Runs CFG deobfuscation on one method's IR with an optional method lifter for intra-class
/// dead-only junk instance field-write slicing.
pub(crate) fn clean_method_with_lift(
    program: &Program<'_>,
    facts: Option<&EvalFacts>,
    ir: &MethodIr,
    opts: &CfgDeobfOptions,
    lift: Option<junk_fields::MethodLifter<'_>>,
    fuel: &mut Fuel,
) -> CfgOutcome {
    run_cfg_passes(
        ir,
        Some(program.symbols()),
        Some(program.throwable_type()),
        facts,
        Some(program),
        lift,
        opts,
        fuel,
    )
}

/// Core fixpoint driver shared by [`clean_cfg`] and [`clean_method`].
#[allow(
    clippy::too_many_arguments,
    reason = "optional whole-program facts/program context plus verifier symbols"
)]
fn run_cfg_passes(
    ir: &MethodIr,
    symbols: Option<&Symbols>,
    throwable: Option<TypeId>,
    facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    lift: Option<junk_fields::MethodLifter<'_>>,
    opts: &CfgDeobfOptions,
    fuel: &mut Fuel,
) -> CfgOutcome {
    if !opts.opaque_predicates && !opts.unflatten {
        return CfgOutcome {
            ir: None,
            stats: CfgStats::default(),
            folds: Vec::new(),
            fuel_exhausted: false,
        };
    }

    let cap = opts.max_fuel.min(fuel.remaining());
    let mut share = Fuel::new(cap);

    let mut current: Option<MethodIr> = None;
    let mut stats = CfgStats::default();
    let mut folds: Vec<FoldRecord> = Vec::new();
    let mut fuel_exhausted = false;

    for _round in 0..MAX_CFG_ROUNDS {
        let mut round_changed = false;

        if opts.opaque_predicates {
            let src = current.as_ref().unwrap_or(ir);
            let op = opaque::fold_opaque(
                src, symbols, throwable, facts, program, src.method, &mut share,
            );
            stats.opaque_branches_folded = stats
                .opaque_branches_folded
                .saturating_add(op.branches_folded);
            stats.blocks_pruned = stats.blocks_pruned.saturating_add(op.blocks_pruned);
            folds.extend(op.folds);
            if let Some(next_ir) = op.ir {
                current = Some(next_ir);
                round_changed = true;
            }
            if op.fuel_exhausted {
                fuel_exhausted = true;
                break;
            }
        }

        if opts.unflatten {
            let src = current.as_ref().unwrap_or(ir);
            let uf = unflatten::unflatten_dispatchers(
                src, symbols, throwable, facts, program, &mut share,
            );
            stats.dispatchers_unflattened = stats
                .dispatchers_unflattened
                .saturating_add(uf.dispatchers_unflattened);
            stats.transitions_rewired = stats
                .transitions_rewired
                .saturating_add(uf.transitions_rewired);
            stats.blocks_pruned = stats.blocks_pruned.saturating_add(uf.blocks_pruned);
            folds.extend(uf.folds);
            if let Some(next_ir) = uf.ir {
                current = Some(next_ir);
                round_changed = true;
            }
            if uf.fuel_exhausted {
                fuel_exhausted = true;
                break;
            }
        }

        if !round_changed {
            break;
        }
    }

    // After opaque branches and flattened dispatchers settle, slice provably dead-only junk
    // field writes (whole-program junk/parity statics and intra-class dead instance field
    // arithmetic) along with their dead pure feeder instructions.
    if opts.opaque_predicates && !fuel_exhausted {
        let src = current.as_ref().unwrap_or(ir);
        let js =
            junk_fields::slice_dead_junk_fields(src, symbols, facts, program, lift, &mut share);
        stats.junk_insts_removed = stats.junk_insts_removed.saturating_add(js.insts_removed);
        folds.extend(js.folds);
        if let Some(next_ir) = js.ir {
            current = Some(next_ir);
        }
        if js.fuel_exhausted {
            fuel_exhausted = true;
        }
    }

    let spent = cap.saturating_sub(share.remaining());
    let _ = fuel.consume(spent);

    sort_folds(&mut folds);

    CfgOutcome {
        ir: current,
        stats,
        folds,
        fuel_exhausted,
    }
}

/// Deterministic ordered key for `(BlockId, EdgeKind)` (since `EdgeKind` does not derive `Ord`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EdgeKey {
    pub block: BlockId,
    tag: u8,
    arg: i64,
}

impl EdgeKey {
    pub(crate) const fn new(block: BlockId, edge: EdgeKind) -> Self {
        let (tag, arg) = match edge {
            EdgeKind::Fallthrough => (0, 0),
            EdgeKind::Jump => (1, 0),
            EdgeKind::IfTrue => (2, 0),
            EdgeKind::IfFalse => (3, 0),
            EdgeKind::Switch(k) => (4, k as i64),
            EdgeKind::SwitchDefault => (5, 0),
            EdgeKind::Catch(Some(t)) => (6, t.0 as i64),
            EdgeKind::Catch(None) => (7, 0),
        };
        Self { block, tag, arg }
    }
}

/// Deterministically sorts fold records by `(at, kind, assumption)`.
pub(crate) fn sort_folds(folds: &mut [FoldRecord]) {
    folds.sort_by(|a, b| {
        a.at.cmp(&b.at)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.assumption.as_deref().cmp(&b.assumption.as_deref()))
    });
}

/// Maximum Cooper-Harvey-Kennedy iterative dominator rounds before failing closed.
const MAX_DOM_ROUNDS: usize = 256;

/// Sentinel for unreachable / uncomputed RPO indices.
const RPO_NONE: usize = usize::MAX;

/// Immediate dominators over the normal-edge CFG reachable from `ir.entry`
/// (normal edges only: `Goto`, `If`, `Switch`; excludes `Catch` edges to match
/// `dexrs-structure`).
pub(crate) struct NormalDom {
    /// Reachable blocks in reverse postorder (`rpo[0] == ir.entry`).
    rpo: Vec<BlockId>,
    /// Map from `BlockId::index()` to index in `rpo`, or [`RPO_NONE`] if unreachable.
    rpo_num: Vec<usize>,
    /// Immediate dominator in RPO coordinates (`idom[0] == 0`, `idom[v] < v` for `v > 0`).
    idom: Vec<usize>,
}

impl NormalDom {
    /// Computes normal-CFG immediate dominators from `ir.entry` via iterative DFS RPO and
    /// Cooper-Harvey-Kennedy iterative dominators.
    ///
    /// Returns `Ok(None)` if `ir.entry` is out of bounds or dominators fail to converge
    /// within [`MAX_DOM_ROUNDS`], and `Err(FuelExhausted)` if `fuel` runs out.
    pub(crate) fn compute(ir: &MethodIr, fuel: &mut Fuel) -> Result<Option<Self>, FuelExhausted> {
        let n = ir.blocks.len();
        fuel.consume(n as u64 + 1)?;
        if ir.entry.index() >= n {
            return Ok(None);
        }

        // 1. Iterative DFS postorder over normal edges (`Goto`, `If`, `Switch`).
        let mut seen = vec![false; n];
        let mut post: Vec<BlockId> = Vec::with_capacity(n);
        if let Some(slot) = seen.get_mut(ir.entry.index()) {
            *slot = true;
        } else {
            return Ok(None);
        }
        let mut stack: Vec<(BlockId, usize)> = vec![(ir.entry, 0)];
        while let Some(&mut (b, ref mut next)) = stack.last_mut() {
            let succ = ir.block(b).and_then(|blk| blk.succs.get(*next)).copied();
            if let Some(s) = succ {
                *next += 1;
                if s.edge.is_catch() {
                    continue;
                }
                fuel.consume(1)?;
                if let Some(flag) = seen.get_mut(s.block.index()) {
                    if !*flag {
                        *flag = true;
                        stack.push((s.block, 0));
                    }
                }
            } else {
                post.push(b);
                stack.pop();
            }
        }
        post.reverse();
        let m = post.len();
        if m == 0 {
            return Ok(None);
        }

        let mut rpo_num = vec![RPO_NONE; n];
        for (idx, &b) in post.iter().enumerate() {
            if let Some(slot) = rpo_num.get_mut(b.index()) {
                *slot = idx;
            }
        }

        // 2. Normal-CFG predecessors in RPO coordinates.
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); m];
        for (u_rpo, &u_blk) in post.iter().enumerate() {
            let Some(blk) = ir.block(u_blk) else {
                continue;
            };
            for s in &blk.succs {
                if s.edge.is_catch() {
                    continue;
                }
                fuel.consume(1)?;
                let v_rpo = rpo_num.get(s.block.index()).copied().unwrap_or(RPO_NONE);
                if v_rpo != RPO_NONE {
                    if let Some(ps) = preds.get_mut(v_rpo) {
                        ps.push(u_rpo);
                    }
                }
            }
        }

        // 3. Cooper-Harvey-Kennedy iterative dominators (zero recursion, fuel-bounded).
        let mut idom = vec![RPO_NONE; m];
        if let Some(slot) = idom.get_mut(0) {
            *slot = 0;
        }
        let max_steps = m.saturating_mul(2).saturating_add(4);
        let mut converged = false;
        for _round in 0..MAX_DOM_ROUNDS {
            let mut changed = false;
            for v in 1..m {
                fuel.consume(1)?;
                let mut new_idom = RPO_NONE;
                if let Some(ps) = preds.get(v) {
                    for &p in ps {
                        fuel.consume(1)?;
                        if idom.get(p).copied().unwrap_or(RPO_NONE) == RPO_NONE {
                            continue;
                        }
                        new_idom = if new_idom == RPO_NONE {
                            p
                        } else {
                            let mut f1 = p;
                            let mut f2 = new_idom;
                            let mut steps = 0usize;
                            while f1 != f2 {
                                steps += 1;
                                if steps > max_steps {
                                    return Ok(None);
                                }
                                while f1 > f2 {
                                    f1 = idom.get(f1).copied().unwrap_or(0);
                                }
                                while f2 > f1 {
                                    f2 = idom.get(f2).copied().unwrap_or(0);
                                }
                            }
                            f1
                        };
                    }
                }
                if new_idom != RPO_NONE && idom.get(v).copied() != Some(new_idom) {
                    if let Some(slot) = idom.get_mut(v) {
                        *slot = new_idom;
                    }
                    changed = true;
                }
            }
            if !changed {
                converged = true;
                break;
            }
        }
        if !converged {
            return Ok(None);
        }

        Ok(Some(Self {
            rpo: post,
            rpo_num,
            idom,
        }))
    }

    /// Whether RPO node `a` dominates RPO node `b`.
    pub(crate) fn dominates_rpo(&self, a: usize, mut b: usize) -> bool {
        while b > a {
            let next = self.idom.get(b).copied().unwrap_or(RPO_NONE);
            if next >= b {
                return false;
            }
            b = next;
        }
        b == a
    }

    /// Whether block `a` dominates block `b` in the normal-edge CFG from `ir.entry`.
    pub(crate) fn dominates(&self, a: BlockId, b: BlockId) -> bool {
        let Some(&a_rpo) = self.rpo_num.get(a.index()).filter(|&&x| x != RPO_NONE) else {
            return false;
        };
        let Some(&b_rpo) = self.rpo_num.get(b.index()).filter(|&&x| x != RPO_NONE) else {
            return false;
        };
        self.dominates_rpo(a_rpo, b_rpo)
    }
}

/// Checks whether the normal-edge CFG reachable from `ir.entry` is reducible using the
/// exact Hecht-Ullman criterion: remove every retreating normal edge `u -> v` where `v`
/// dominates `u`, then verify that the remaining normal edges form a DAG via Kahn's
/// topological sort.
///
/// # Errors
///
/// Returns [`FuelExhausted`] if `fuel` runs out.
pub fn is_reducible(ir: &MethodIr, fuel: &mut Fuel) -> Result<bool, FuelExhausted> {
    let Some(dom) = NormalDom::compute(ir, fuel)? else {
        return Ok(false);
    };
    let m = dom.rpo.len();
    let mut fwd_succs: Vec<Vec<usize>> = vec![Vec::new(); m];
    let mut in_deg: Vec<usize> = vec![0; m];

    for (u_rpo, &u_blk) in dom.rpo.iter().enumerate() {
        let Some(blk) = ir.block(u_blk) else {
            continue;
        };
        for s in &blk.succs {
            if s.edge.is_catch() {
                continue;
            }
            fuel.consume(1)?;
            let v_rpo = dom
                .rpo_num
                .get(s.block.index())
                .copied()
                .unwrap_or(RPO_NONE);
            if v_rpo == RPO_NONE {
                continue;
            }
            // Drop back-edges (`v` dominates `u`).
            if dom.dominates_rpo(v_rpo, u_rpo) {
                continue;
            }
            if let Some(list) = fwd_succs.get_mut(u_rpo) {
                list.push(v_rpo);
            }
            if let Some(deg) = in_deg.get_mut(v_rpo) {
                *deg = deg.saturating_add(1);
            }
        }
    }

    // Kahn's topological sort over remaining forward edges.
    let mut queue: VecDeque<usize> = VecDeque::new();
    for (v, &deg) in in_deg.iter().enumerate() {
        if deg == 0 {
            queue.push_back(v);
        }
    }
    let mut visited = 0usize;
    while let Some(u) = queue.pop_front() {
        fuel.consume(1)?;
        visited += 1;
        if let Some(succs) = fwd_succs.get(u) {
            for &v in succs {
                if let Some(deg) = in_deg.get_mut(v) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(v);
                    }
                }
            }
        }
    }
    Ok(visited == m)
}

/// Verifies `candidate` with `verify_with` when symbols are available, else `verify`.
pub(crate) fn verify_candidate(candidate: &MethodIr, symbols: Option<&Symbols>) -> bool {
    match symbols {
        Some(s) => dexrs_ir::verify_with(candidate, s).is_ok(),
        None => dexrs_ir::verify(candidate).is_ok(),
    }
}

/// Computes updated `TypeHint`s for `Op::Exception` instructions in reachable handler blocks
/// whose incoming catch edges narrowed when unreachable blocks were pruned.
pub(crate) fn exception_hints_for_reachable(
    ir: &MethodIr,
    reachable: &[bool],
    throwable: Option<TypeId>,
) -> BTreeMap<InstId, TypeHint> {
    let mut out = BTreeMap::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        if !reachable.get(bi).copied().unwrap_or(false) {
            continue;
        }
        let Some(&exc) = blk
            .insts
            .iter()
            .find(|&&i| ir.inst(i).is_some_and(|x| x.op.is_exception()))
        else {
            continue;
        };
        let all: Vec<Option<TypeId>> = blk
            .preds
            .iter()
            .filter_map(|p| match p.edge {
                EdgeKind::Catch(t) => Some(t),
                _ => None,
            })
            .collect();
        let remaining: Vec<Option<TypeId>> = blk
            .preds
            .iter()
            .filter(|p| reachable.get(p.block.index()).copied().unwrap_or(false))
            .filter_map(|p| match p.edge {
                EdgeKind::Catch(t) => Some(t),
                _ => None,
            })
            .collect();
        if remaining.len() == all.len() || remaining.is_empty() {
            continue;
        }
        let first = remaining.first().copied().flatten();
        let single = remaining.iter().all(|t| *t == first);
        let hint = match (single, first) {
            (false, _) => Some(TypeHint::Ref),
            (true, Some(t)) => Some(TypeHint::Exact(t)),
            (true, None) => throwable.map(TypeHint::Exact),
        };
        if let Some(h) = hint {
            out.insert(exc, h);
        }
    }
    out
}

/// Collapses trivial phis (`phi(x, x, ..., self) -> x`) to a fixpoint inside `b`.
pub(crate) fn collapse_trivial_phis(
    b: &mut IrBuilder,
    phis: &[InstId],
    fuel: &mut Fuel,
) -> Result<(), ()> {
    let mut forwarded = true;
    let mut rounds = 0usize;
    let mut done: BTreeSet<InstId> = BTreeSet::new();
    while forwarded && rounds < 64 {
        forwarded = false;
        rounds += 1;
        for &id in phis {
            fuel.consume(1).map_err(|_| ())?;
            if done.contains(&id) || b.is_removed(id) {
                continue;
            }
            let Some(Op::Phi { dst, .. }) = b.inst(id).map(|x| x.op) else {
                continue;
            };
            let args: Vec<ValueId> = b.phi_args(id).unwrap_or(&[]).to_vec();
            fuel.consume(args.len() as u64).map_err(|_| ())?;
            let me = b.resolve(dst);
            let mut only: Option<ValueId> = None;
            let mut trivial = true;
            for a in args {
                let a = b.resolve(a);
                if a == me {
                    continue;
                }
                match only {
                    None => only = Some(a),
                    Some(o) if o == a => {}
                    Some(_) => {
                        trivial = false;
                        break;
                    }
                }
            }
            if let (true, Some(o)) = (trivial, only) {
                b.replace_phi(id, o);
                done.insert(id);
                forwarded = true;
            }
        }
    }
    Ok(())
}

/// Whether `op` is strictly pure AND guaranteed never to throw an exception for any input.
///
/// Side-effecting calls (`Invoke`), field/array/monitor accesses, allocations, casts,
/// `const-class`, and `div`/`rem` by a non-constant-nonzero divisor ALWAYS return `false`.
pub(crate) fn is_strictly_pure_non_throwing(ir: &MethodIr, op: &Op) -> bool {
    match *op {
        Op::Const {
            value: ConstValue::I32(_) | ConstValue::I64(_),
            ..
        }
        | Op::Unary { .. }
        | Op::Compare { .. }
        | Op::Phi { .. } => true,
        Op::Binary { op, kind, rhs, .. } => {
            if !matches!(op, BinOp::Div | BinOp::Rem)
                || matches!(kind, NumKind::Float | NumKind::Double)
            {
                return true;
            }
            // Integer div/rem never throws only when divisor is a provably non-zero constant
            // (including a trivial loop-carried phi whose every non-self operand is a non-zero
            // constant, e.g. DexGuard's `int d = 2; while (...) { ... % d; d = 2; }`).
            let is_nonzero_const = |v: ValueId| -> bool {
                let Some(Def::Inst(di)) = ir.value(v).map(|val| val.def) else {
                    return false;
                };
                match ir.inst(di).map(|x| x.op) {
                    Some(Op::Const {
                        value: ConstValue::I32(k),
                        ..
                    }) => matches!(kind, NumKind::Int) && k != 0,
                    Some(Op::Const {
                        value: ConstValue::I64(k),
                        ..
                    }) => matches!(kind, NumKind::Long) && k != 0,
                    _ => false,
                }
            };
            if is_nonzero_const(rhs) {
                return true;
            }
            if let Some(Def::Inst(di)) = ir.value(rhs).map(|val| val.def) {
                if let Some(Op::Phi { dst, args }) = ir.inst(di).map(|x| x.op) {
                    let ops = ir.operands_of(args);
                    let mut saw_other = false;
                    let mut all_nz = true;
                    for &a in ops {
                        if a == dst {
                            continue;
                        }
                        saw_other = true;
                        if !is_nonzero_const(a) {
                            all_nz = false;
                            break;
                        }
                    }
                    return saw_other && all_nz;
                }
            }
            false
        }
        _ => false,
    }
}

/// Removes dead strictly-pure non-throwing instructions (including dead phi cycles) via
/// backward liveness from side-effecting instructions and terminators.
///
/// Returns `Ok(None)` if nothing was pruned or if pruning would break `dexrs_ir::verify`
/// (e.g., emptying a block sharing a `start` code unit).
pub(crate) fn prune_dead_pure(ir: &MethodIr, fuel: &mut Fuel) -> Result<Option<MethodIr>, ()> {
    let n_insts = ir.insts.len();
    fuel.consume((n_insts + ir.blocks.len()) as u64)
        .map_err(|_| ())?;

    let mut live = vec![false; n_insts];
    let mut stack: Vec<InstId> = Vec::new();
    let mark = |i: InstId, live: &mut [bool], stack: &mut Vec<InstId>| {
        if let Some(slot) = live.get_mut(i.index()) {
            if !*slot {
                *slot = true;
                stack.push(i);
            }
        }
    };

    // Roots: every non-pure/potentially-throwing instruction, plus defs of terminator uses.
    for (idx, inst) in ir.insts.iter().enumerate() {
        if !is_strictly_pure_non_throwing(ir, &inst.op) {
            mark(InstId(idx as u32), &mut live, &mut stack);
        }
    }
    for blk in &ir.blocks {
        for u in blk.term.uses().into_iter().flatten() {
            if let Some(def_inst) = ir.value(u).and_then(|v| v.def.inst()) {
                mark(def_inst, &mut live, &mut stack);
            }
        }
    }

    // Propagate backward through operands.
    while let Some(i) = stack.pop() {
        fuel.consume(1).map_err(|_| ())?;
        let Some(inst) = ir.inst(i) else {
            continue;
        };
        for u in ir.uses_of(inst) {
            if let Some(def_inst) = ir.value(u).and_then(|v| v.def.inst()) {
                mark(def_inst, &mut live, &mut stack);
            }
        }
    }

    if live.iter().all(|&l| l) {
        return Ok(None);
    }

    rebuild_live_insts(ir, &live, fuel)
}

/// Rebuilds `ir` keeping only instructions marked `true` in `live` (blocks and edges are
/// untouched), returning `Ok(None)` if verification fails.
pub(crate) fn rebuild_live_insts(
    ir: &MethodIr,
    live: &[bool],
    fuel: &mut Fuel,
) -> Result<Option<MethodIr>, ()> {
    fuel.consume(
        (ir.blocks.len() + ir.insts.len() + ir.values.len() + ir.switch_tables.len()) as u64,
    )
    .map_err(|_| ())?;

    // Rebuild `ir` keeping only live instructions (blocks and edges are untouched).
    let mut b = IrBuilder::new(ir.method, ir.meta.clone());
    for d in &ir.array_data {
        b.add_array_data(d.clone());
    }
    for t in &ir.texts {
        b.add_text(t.clone());
    }
    for e in &ir.externs {
        b.add_extern(e.clone());
    }
    for ef in &ir.extern_fields {
        b.add_extern_field(ef.clone());
    }
    for table in &ir.switch_tables {
        b.add_switch_table(table.clone());
    }
    for blk in &ir.blocks {
        b.new_block(blk.start);
    }
    b.set_entry(ir.entry);

    let mut vmap: Vec<Option<ValueId>> = vec![None; ir.values.len()];
    for &p in &ir.params {
        let hint = ir.value(p).map_or(TypeHint::Ref, |v| v.hint);
        if let Some(slot) = vmap.get_mut(p.index()) {
            *slot = Some(b.new_param(hint));
        }
    }
    for (vi, value) in ir.values.iter().enumerate() {
        let Some(def_inst) = value.def.inst() else {
            continue;
        };
        if !live.get(def_inst.index()).copied().unwrap_or(false) {
            continue;
        }
        if let Some(slot) = vmap.get_mut(vi) {
            *slot = Some(b.new_value(value.hint));
        }
    }
    let val_of = |v: ValueId| vmap.get(v.index()).copied().flatten();
    let id_block = |blk_id: BlockId| Some(blk_id);
    let tables_id: BTreeMap<SwitchId, SwitchId> = (0..ir.switch_tables.len())
        .map(|k| (SwitchId(k as u32), SwitchId(k as u32)))
        .collect();
    let mut phis: Vec<(InstId, InstId)> = Vec::new();

    for (bi, blk) in ir.blocks.iter().enumerate() {
        let nb = BlockId(bi as u32);
        for &i in &blk.insts {
            if !live.get(i.index()).copied().unwrap_or(false) {
                continue;
            }
            let Some(inst) = ir.inst(i) else {
                return Ok(None);
            };
            let mut op = inst.op;
            let list: Vec<ValueId> = op
                .list()
                .map(|ops| ir.operands_of(ops).to_vec())
                .unwrap_or_default();
            if remap_op(&mut op, |u, _| val_of(u)).is_none() {
                return Ok(None);
            }
            if let Op::Phi { dst, .. } = op {
                let nid = b.push_inst(
                    nb,
                    Op::Phi {
                        dst,
                        args: Operands::EMPTY,
                    },
                    inst.at,
                );
                phis.push((nid, i));
            } else {
                if op.list().is_some() {
                    let Some(mapped) = list.iter().map(|&u| val_of(u)).collect::<Option<Vec<_>>>()
                    else {
                        return Ok(None);
                    };
                    let ops = b.operands(&mapped);
                    set_list(&mut op, ops);
                }
                b.push_inst(nb, op, inst.at);
            }
        }
        let mut term = blk.term;
        if map_term(&mut term, val_of, &id_block, &tables_id).is_none() {
            return Ok(None);
        }
        b.set_term(nb, term, blk.term_at);
        for c in &blk.catches {
            b.add_catch(nb, c.ty, c.handler);
        }
    }

    for &(nid, old_i) in &phis {
        let Some(Op::Phi { args, .. }) = ir.inst(old_i).map(|x| x.op) else {
            continue;
        };
        let old_args = ir.operands_of(args);
        fuel.consume(old_args.len() as u64 + 1).map_err(|_| ())?;
        let Some(mapped) = old_args
            .iter()
            .map(|&u| val_of(u))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        b.set_phi_args(nid, &mapped);
    }

    for lb in &ir.local_bindings {
        if let Some(nv) = val_of(lb.value) {
            b.bind_local(lb.local, nv, lb.at);
        }
    }
    b.set_locals_ended(ir.locals_ended);
    let Ok(built) = b.finish() else {
        return Ok(None);
    };
    if dexrs_ir::verify(&built).is_ok() {
        Ok(Some(built))
    } else {
        Ok(None)
    }
}

/// Rewrites destination (`is_dst == true`) and fixed operands (`is_dst == false`) of `op`.
pub(crate) fn remap_op(
    op: &mut Op,
    mut f: impl FnMut(ValueId, bool) -> Option<ValueId>,
) -> Option<()> {
    let mut d = |v: &mut ValueId| -> Option<()> {
        *v = f(*v, true)?;
        Some(())
    };
    match op {
        Op::Const { dst, .. }
        | Op::Phi { dst, .. }
        | Op::Exception { dst }
        | Op::NewInstance { dst, .. }
        | Op::StaticGet { dst, .. }
        | Op::Unary { dst, .. }
        | Op::Binary { dst, .. }
        | Op::Compare { dst, .. }
        | Op::InstanceOf { dst, .. }
        | Op::CheckCast { dst, .. }
        | Op::ArrayLength { dst, .. }
        | Op::NewArray { dst, .. }
        | Op::ArrayGet { dst, .. }
        | Op::InstanceGet { dst, .. } => d(dst)?,
        Op::FilledNewArray { dst, .. } | Op::Invoke { dst, .. } => {
            if let Some(x) = dst {
                *x = f(*x, true)?;
            }
        }
        Op::FillArrayData { .. }
        | Op::ArrayPut { .. }
        | Op::InstancePut { .. }
        | Op::StaticPut { .. }
        | Op::MonitorEnter { .. }
        | Op::MonitorExit { .. } => {}
    }
    let mut u = |v: &mut ValueId| -> Option<()> {
        *v = f(*v, false)?;
        Some(())
    };
    match op {
        Op::Unary { src, .. } => u(src)?,
        Op::Binary { lhs, rhs, .. } | Op::Compare { lhs, rhs, .. } => {
            u(lhs)?;
            u(rhs)?;
        }
        Op::InstanceOf { obj, .. }
        | Op::CheckCast { obj, .. }
        | Op::InstanceGet { obj, .. }
        | Op::MonitorEnter { obj }
        | Op::MonitorExit { obj } => u(obj)?,
        Op::ArrayLength { array, .. } | Op::FillArrayData { array, .. } => u(array)?,
        Op::NewArray { len, .. } => u(len)?,
        Op::ArrayGet { array, index, .. } => {
            u(array)?;
            u(index)?;
        }
        Op::ArrayPut {
            array,
            index,
            value,
            ..
        } => {
            u(array)?;
            u(index)?;
            u(value)?;
        }
        Op::InstancePut { obj, value, .. } => {
            u(obj)?;
            u(value)?;
        }
        Op::StaticPut { value, .. } => u(value)?,
        Op::Const { .. }
        | Op::Phi { .. }
        | Op::Exception { .. }
        | Op::NewInstance { .. }
        | Op::FilledNewArray { .. }
        | Op::StaticGet { .. }
        | Op::Invoke { .. } => {}
    }
    Some(())
}

/// Points the pool operands of `op` at `ops`.
pub(crate) fn set_list(op: &mut Op, ops: Operands) {
    match op {
        Op::Phi { args, .. } | Op::Invoke { args, .. } => *args = ops,
        Op::FilledNewArray { elems, .. } => *elems = ops,
        _ => {}
    }
}

/// Rewrites the values and block targets of terminator `t`.
pub(crate) fn map_term(
    t: &mut Terminator,
    mut f: impl FnMut(ValueId) -> Option<ValueId>,
    block: &dyn Fn(BlockId) -> Option<BlockId>,
    tables: &BTreeMap<SwitchId, SwitchId>,
) -> Option<()> {
    match t {
        Terminator::Goto(b) => *b = block(*b)?,
        Terminator::If {
            lhs,
            rhs,
            then_,
            else_,
            ..
        } => {
            *lhs = f(*lhs)?;
            if let Some(r) = rhs {
                *r = f(*r)?;
            }
            *then_ = block(*then_)?;
            *else_ = block(*else_)?;
        }
        Terminator::Switch {
            key,
            table,
            default,
        } => {
            *key = f(*key)?;
            *table = *tables.get(table)?;
            *default = block(*default)?;
        }
        Terminator::Return(Some(v)) | Terminator::Throw(v) => *v = f(*v)?,
        Terminator::Return(None) | Terminator::Unreachable => {}
    }
    Some(())
}

/// Merges CFG pre/post pass outcomes into a `MethodDeobf` record.
pub(crate) fn merge_into_record(
    record: &mut MethodDeobf,
    pre: &CfgOutcome,
    post: Option<&CfgOutcome>,
) {
    record.folds.extend(pre.folds.iter().cloned());
    if pre.fuel_exhausted {
        record.refuse("budget-share");
    }
    if let Some(p) = post {
        record.folds.extend(p.folds.iter().cloned());
        if p.fuel_exhausted {
            record.refuse("budget-share");
        }
    }
    sort_folds(&mut record.folds);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_model::CodeUnit;
    use dexrs_plugin::FoldRoot;

    #[test]
    fn merge_into_record_sorts_folds_deterministically() {
        let mk = |at: u32, kind: FoldKind| FoldRecord {
            at: CodeUnit(at),
            kind,
            value: None,
            root: FoldRoot::Other,
            assumption: None,
        };
        let mut record = MethodDeobf::default();
        record.folds.push(mk(20, FoldKind::Constant));
        record.folds.push(mk(10, FoldKind::Removal));

        let pre = CfgOutcome {
            ir: None,
            stats: CfgStats::default(),
            folds: vec![mk(30, FoldKind::Branch), mk(10, FoldKind::Branch)],
            fuel_exhausted: false,
        };
        let post = CfgOutcome {
            ir: None,
            stats: CfgStats::default(),
            folds: vec![mk(5, FoldKind::Branch), mk(20, FoldKind::Branch)],
            fuel_exhausted: true,
        };

        merge_into_record(&mut record, &pre, Some(&post));

        let keys: Vec<(u32, FoldKind)> = record.folds.iter().map(|f| (f.at.0, f.kind)).collect();
        assert_eq!(
            keys,
            vec![
                (5, FoldKind::Branch),
                (10, FoldKind::Branch),
                (10, FoldKind::Removal),
                (20, FoldKind::Constant),
                (20, FoldKind::Branch),
                (30, FoldKind::Branch),
            ]
        );
        assert_eq!(record.refusals.get("budget-share").copied(), Some(1));
    }
}
