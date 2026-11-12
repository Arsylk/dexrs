//! The IR stage (`docs/DEOBF.md` §1.1 to §1.5): the plugin's [`IrStage`] implementation.
//!
//! [`scan`](IrStage::scan) and [`merge`](IrStage::merge) delegate to the facts
//! ([`scan_class`](crate::scan_class), [`merge_scans`](crate::merge_scans)).
//! [`clean`](IrStage::clean) runs [`clean_method`] on one method:
//!
//! 1. **Knowledge** (fold.rs): one pass over the reachable blocks in reverse postorder
//!    proves values constant, in the value form: constants, arithmetic and conversions
//!    (§6.2 `fold-consts`), constant static and instance reads (§4.6, §4.7), element reads
//!    of static tables (§4.4) and local arrays (§5.5), calls of program methods and JDK
//!    members whose arguments are constant, opaque or known local arrays (root calls,
//!    §5.3), `StringBuilder` observers (§5.4), and values that depend on objects the
//!    method builds itself (`new String(..)`, `new Random(42)`, `MessageDigest`), which are
//!    replayed in one evaluation under §5.4's rule (slice.rs). Conditions of `if` and
//!    `switch` fold to the taken edge (§7.4).
//! 2. **Fold boundary** (§6.1, §6.3, §6.4): a proven value replaces the uses of the original
//!    only when it is representable, fits its type, is fresh when it is an array, cannot be
//!    told apart by identity in the method, and is not a decoy name (`suppress-decoy-lookups`).
//! 3. **Removals** (sweep.rs, §7): the folded-calls, dead-pure, dead-array and consumed-blob
//!    sweeps in one fixpoint under the removal rule of §7.1, then dead builders, box
//!    `valueOf` and framework queries; stores are kept (§7.2). Catch edges that no remaining
//!    throwing instruction reaches are dropped, and blocks no longer reachable go with them.
//! 4. **Rebuild** (rebuild.rs): a new [`MethodIr`] built with [`IrBuilder`](dexrs_ir::IrBuilder)
//!    from the lifted one; the input IR is never changed (§1.1).
//!
//! The records (§12.2) are the method's [`MethodDeobf`]: value folds, then branch folds, then
//! removals, each sweep in `at` order. [`method_notes`] renders the method comment and
//! [`stage_report`] the stage's section of `report.json` (§12.3).

#![allow(
    clippy::many_single_char_names,
    reason = "instruction, value, block and symbol-table names as the IR code writes them"
)]

mod fold;
mod notes;
mod rebuild;
mod report;
mod slice;
mod sweep;
mod types;

use std::collections::BTreeMap;
use std::rc::Rc;

use dexrs_ir::{BlockId, EdgeKind, Fuel, InstId, MethodIr, ValueId};
use dexrs_model::{ClassId, CodeUnit, MethodId, Program, TypeId};
use dexrs_plugin::{
    ClassScan, FoldKind, FoldRecord, FoldRoot, IrStage, MemberRef, MethodDeobf, PluginOptions,
    StageCx, StageFacts, StageMethod, StageOutcome, StageReport, WireValue,
};

use crate::eval::{EvalCx, Evaluator};
use crate::facts::EvalFacts;
use crate::flow::Flow;
use crate::options::DeobfOptions;
use crate::refusal::{EvalResult, Reason, Refusal};
use crate::{Effects, StringDecrypt};

pub use notes::method_notes;
pub use report::stage_report;

/// The refusal-map key under which a method's record counts the removals that rest on the
/// framework-initialisation assumption (`docs/DEOBF.md` §4.1). It is not a refusal: the
/// report adds these counts to the assumptions' section and leaves them out of its
/// refusals.
pub const FRAMEWORK_INIT_KEY: &str = "assumes-framework-init";

impl IrStage for StringDecrypt {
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
        let opts = DeobfOptions::from_plugin(cx.opts);
        let empty = EvalFacts::new();
        let facts = facts.as_any().downcast_ref::<EvalFacts>().unwrap_or(&empty);
        clean_method(program, facts, ir, &opts, cx.lift, fuel)
    }

    fn notes(&self, record: &MethodDeobf, opts: &PluginOptions) -> Vec<Box<str>> {
        method_notes(record, &DeobfOptions::from_plugin(opts))
    }

    fn report(
        &self,
        program: &Program<'_>,
        facts: &dyn StageFacts,
        methods: &[(MethodId, StageMethod<'_>)],
        cx: &StageCx<'_>,
    ) -> StageReport {
        let empty = EvalFacts::new();
        let facts = facts.as_any().downcast_ref::<EvalFacts>().unwrap_or(&empty);
        stage_report(program, facts, methods, &DeobfOptions::from_plugin(cx.opts))
    }
}

/// Cleans one method's lifted IR (`docs/DEOBF.md` §1.1): the folds, branch folds and
/// removals of this stage, over the whole-program `facts`, under `opts`, with `lift` as the
/// lifter of other methods (`StageCx::lift`) and `fuel` as the budget.
///
/// `ir` is not changed. The outcome is `Cleaned` with a new IR when anything changed,
/// `Unchanged` otherwise, and `Refused { reason: "budget" }` (without fold records) when the
/// fuel ran out; every outcome carries the method's record. `Refused { reason: "rebuild" }`
/// would say that the new IR could not be built consistently, a defect of the stage that
/// the tests check never happens.
pub fn clean_method(
    program: &Program<'_>,
    facts: &EvalFacts,
    ir: &MethodIr,
    opts: &DeobfOptions,
    lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
    fuel: &mut Fuel,
) -> StageOutcome {
    let cx = EvalCx {
        program,
        facts,
        opts,
        lift,
    };
    let mut cleaner = Cleaner::new(cx, ir);
    match cleaner.run(fuel) {
        Ok(Some(new)) => StageOutcome::Cleaned {
            ir: new,
            record: cleaner.record,
        },
        Ok(None) => StageOutcome::Unchanged {
            record: cleaner.record.without_folds(),
        },
        Err(r) => {
            // Every refusal of a fold is counted and passed over; what stops the stage is
            // the budget, or a rebuild that could not keep the IR consistent (a defect of the
            // stage, reported under its own reason).
            let mut record = cleaner.record.without_folds();
            let reason = if r.reason == Reason::Budget || fuel.is_exhausted() {
                "budget"
            } else {
                "rebuild"
            };
            record.refuse(reason);
            StageOutcome::Refused { reason, record }
        }
    }
}

/// Where a value is read: by an instruction, or by a block's terminator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum UseSite {
    /// An instruction (phis included).
    Inst(InstId),
    /// The terminator of a block.
    Term(BlockId),
}

/// A static array field's contents (a table, §4.4), at a path of indices into it.
///
/// Both arrays are the facts' own values, borrowed: a table is never copied per site, so
/// what a method's reads of it cost does not grow with the table's size (the evaluator
/// imports it once per evaluation that uses it, and charges its elements then).
#[derive(Clone, Debug)]
pub(crate) struct TableRef<'a> {
    /// The resolved field definition.
    pub field: dexrs_model::FieldId,
    /// The field as text, for fold roots.
    pub member: MemberRef,
    /// The field's whole array.
    pub root: &'a WireValue,
    /// The array at `path`.
    pub value: &'a WireValue,
    /// The indices from the field's array to this one, outermost first.
    pub path: Vec<i32>,
}

/// What the knowledge pass proved about a value.
#[derive(Clone, Debug)]
pub(crate) enum Known<'a> {
    /// An immutable constant in the value form (a 32-bit constant as `Int` until a use
    /// types it).
    Value(WireValue),
    /// A static table (or a nested array of one): read-only, never a fold value itself.
    Table(Rc<TableRef<'a>>),
}

/// Where a folded value's constant goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Anchor {
    /// Right after this instruction.
    After(InstId),
    /// At the start of this block, after its phis and `Exception`.
    BlockStart(BlockId),
}

/// A value the stage proved constant and replaces.
#[derive(Clone, Debug)]
pub(crate) struct Folded {
    /// The constant.
    pub value: WireValue,
    /// The record's category.
    pub kind: FoldKind,
    /// What produced the value.
    pub root: FoldRoot,
    /// The code unit of the instruction whose value it is.
    pub at: CodeUnit,
    /// Where the constant is placed.
    pub anchor: Anchor,
    /// The one instruction that keeps reading the original value (a constructor's receiver,
    /// when the value is the object it constructs).
    pub except: Option<InstId>,
}

/// A call (or a replayed instruction) the evaluator ran to normal completion, with what the
/// removal rule needs to know about it (§7.1 (b)).
#[derive(Clone, Debug)]
pub(crate) struct CallEval {
    /// The effects of the evaluated path.
    pub effects: Effects,
    /// Every argument array a callee wrote was one the method does not use afterwards.
    pub writes_ok: bool,
    /// The values the evaluation used as receivers while they were opaque: each must be
    /// proven non-null for the call to be removable.
    pub receivers: Vec<ValueId>,
    /// For a replayed call: the objects of its slice, none of which may be used after the
    /// call for the call to be removable (it may have changed them).
    pub objects: Vec<ValueId>,
    /// The new-instance whose constructor this call is, when the call is a modelled framework
    /// constructor whose object folded (`new String(..)`): removed together.
    pub constructs: Option<InstId>,
}

/// A folded condition: the block a terminator now always enters, the edge of the lifted IR
/// that leads there, and the constant that decided it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    /// The successor.
    pub target: BlockId,
    /// The lifted IR's edge to it.
    pub edge: EdgeKind,
    /// What the record holds (§12.2): the condition's truth for an `if`, the key for a
    /// `switch` (a key no case matches included).
    pub decided: Decided,
}

/// The constant a folded terminator was decided by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decided {
    /// An `if`: whether the condition holds.
    Condition(bool),
    /// A `switch`: its key.
    Key(i32),
}

/// The state of one `clean` call.
pub(crate) struct Cleaner<'a, 'p> {
    /// What the evaluator reads.
    pub cx: EvalCx<'a, 'p>,
    /// The lifted IR.
    pub ir: &'a MethodIr,
    /// Dominance, loops and paths of `ir`.
    pub flow: Flow<'a>,
    /// The evaluator of this call (its memo lives as long, §1.5).
    pub ev: Evaluator<'a, 'p>,
    /// Every use of each value, in `ir` order.
    pub uses: Vec<Vec<UseSite>>,
    /// What the knowledge pass proved, by value.
    pub known: Vec<Option<Known<'a>>>,
    /// Arrays proven non-null with this length, by value (their length cannot change).
    pub lengths: BTreeMap<ValueId, i32>,
    /// The values that fold, by value.
    pub folds: BTreeMap<ValueId, Folded>,
    /// The calls the evaluator completed, by instruction.
    pub calls: BTreeMap<InstId, CallEval>,
    /// The folded conditions, by block.
    pub taken: Vec<Option<Taken>>,
    /// The method's record, built as the stage goes.
    pub record: MethodDeobf,
    /// The class of the method being cleaned.
    pub own_class: Option<TypeId>,
    /// Whether the method is static.
    pub is_static: bool,
    /// Work the analyses that take no fuel themselves did (use walks, path searches), charged
    /// to the fuel at the next [`charge_work`](Self::charge_work).
    pub work: std::cell::Cell<u64>,
}

impl<'a, 'p> Cleaner<'a, 'p> {
    /// The state of a `clean` call over `ir`.
    pub(crate) fn new(cx: EvalCx<'a, 'p>, ir: &'a MethodIr) -> Self {
        let s = cx.program.symbols();
        let own_class = s.get_method(ir.method).map(|m| m.class);
        let declared = types::method_types(s, ir.method).map_or(0, |(p, _)| p.len());
        let is_static = ir.params.len() <= declared;
        let mut uses: Vec<Vec<UseSite>> = vec![Vec::new(); ir.values.len()];
        for (b, block) in ir.blocks.iter().enumerate() {
            for &i in &block.insts {
                if let Some(inst) = ir.inst(i) {
                    for u in ir.uses_of(inst) {
                        if let Some(list) = uses.get_mut(u.index()) {
                            list.push(UseSite::Inst(i));
                        }
                    }
                }
            }
            for u in block.term.uses().into_iter().flatten() {
                if let Some(list) = uses.get_mut(u.index()) {
                    list.push(UseSite::Term(BlockId(b as u32)));
                }
            }
        }
        Self {
            cx,
            ir,
            flow: Flow::new(ir),
            ev: Evaluator::new(cx),
            uses,
            known: vec![None; ir.values.len()],
            lengths: BTreeMap::new(),
            folds: BTreeMap::new(),
            calls: BTreeMap::new(),
            taken: vec![None; ir.blocks.len()],
            record: MethodDeobf::default(),
            own_class,
            is_static,
            work: std::cell::Cell::new(0),
        }
    }

    /// Counts `n` units of work of an analysis that takes no fuel itself.
    pub(crate) fn tick(&self, n: usize) {
        self.work.set(self.work.get().saturating_add(n as u64));
    }

    /// Charges the work counted since the last call to `fuel`.
    pub(crate) fn charge_work(&self, fuel: &mut Fuel) -> EvalResult<()> {
        let n = self.work.replace(0);
        fuel.consume(n).map_err(Refusal::from)
    }

    /// Runs the stage: the new IR when anything changed.
    fn run(&mut self, fuel: &mut Fuel) -> EvalResult<Option<MethodIr>> {
        let size = self.ir.insts.len() + self.ir.blocks.len();
        fuel.consume(size as u64).map_err(Refusal::from)?;
        self.knowledge(fuel)?;
        self.charge_work(fuel)?;
        let plan = self.sweep(fuel)?;
        self.charge_work(fuel)?;
        if !plan.changed() {
            return Ok(None);
        }
        let ir = self.rebuild(&plan, fuel)?;
        self.records(&plan);
        Ok(Some(ir))
    }

    /// Counts a refusal of reason `r` in the record.
    pub(crate) fn refuse(&mut self, r: Refusal) -> EvalResult<()> {
        if r.reason == Reason::Budget {
            return Err(r);
        }
        self.record.refuse(r.reason.name());
        Ok(())
    }

    /// Writes the record's fold records from the plan: the value folds that reach the
    /// output, then the branch folds, then the removals, each in `at` order.
    fn records(&mut self, plan: &sweep::Plan) {
        let mut values: Vec<FoldRecord> = self
            .folds
            .iter()
            .filter(|(v, _)| plan.materialised.contains(v))
            .map(|(_, f)| FoldRecord {
                at: f.at,
                kind: f.kind,
                value: Some(f.value.clone()),
                root: f.root.clone(),
                assumption: None,
            })
            .collect();
        values.sort_by_key(|r| r.at);
        let mut branches: Vec<FoldRecord> = self
            .taken
            .iter()
            .enumerate()
            .filter(|(b, t)| t.is_some() && plan.reachable.get(*b).copied().unwrap_or(false))
            .filter_map(|(b, t)| {
                let block = self.ir.blocks.get(b)?;
                let t = (*t)?;
                Some(FoldRecord {
                    at: block.term_at.unwrap_or(block.start),
                    kind: FoldKind::Branch,
                    value: Some(match t.decided {
                        Decided::Condition(holds) => WireValue::Boolean(holds),
                        Decided::Key(k) => WireValue::Int(k),
                    }),
                    root: FoldRoot::Other,
                    assumption: None,
                })
            })
            .collect();
        branches.sort_by_key(|r| r.at);
        let mut removals: Vec<FoldRecord> = plan
            .removed
            .iter()
            .enumerate()
            .filter(|(_, r)| **r)
            .filter_map(|(i, _)| {
                let inst = self.ir.insts.get(i)?;
                let reachable = plan
                    .reachable
                    .get(inst.block.index())
                    .copied()
                    .unwrap_or(false);
                // Constants and phis are not statements; their removal is not recorded.
                (reachable
                    && !matches!(
                        inst.op,
                        dexrs_ir::Op::Const { .. } | dexrs_ir::Op::Phi { .. }
                    ))
                .then_some(FoldRecord {
                    at: inst.at,
                    kind: FoldKind::Removal,
                    value: None,
                    root: FoldRoot::Other,
                    assumption: None,
                })
            })
            .collect();
        removals.sort_by_key(|r| r.at);
        self.record.folds.extend(values);
        self.record.folds.extend(branches);
        self.record.folds.extend(removals);
        for _ in 0..plan.framework_init {
            self.record.refuse(FRAMEWORK_INIT_KEY);
        }
    }
}

/// The method `m` resolves to with `kind` when a primary class of the program defines it:
/// its definition's id, class and whether it has code.
pub(crate) fn program_method(
    program: &Program<'_>,
    m: MethodId,
    kind: dexrs_model::InvokeKind,
) -> Option<(MethodId, TypeId)> {
    use dexrs_model::{Resolution, Role};
    match program.resolve_method(m, kind) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => {
            let cd = program.get_class_by_id(class)?;
            if program.role(cd.dex) != Role::Primary {
                return None;
            }
            let md = cd.methods.get(def)?;
            Some((md.id, cd.ty))
        }
        _ => None,
    }
}
