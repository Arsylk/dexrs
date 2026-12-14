//! The IR stage (`docs/DEOBF.md` §1.1 to §1.5): the plugin's [`IrStage`] implementation.
//!
//! [`scan`](IrStage::scan) and [`merge`](IrStage::merge) delegate to the facts
//! ([`scan_class`](crate::scan_class), [`merge_scans`](crate::merge_scans)).
//! [`clean`](IrStage::clean) runs [`clean_method_hooked`] on one method:
//!
//! 0. **Forwarding wrappers** (inline.rs, §9): calls of obfuscators' forwarding wrappers are
//!    inlined into a new IR first, which the rest of the stage cleans as if lifted.
//! 1. **Knowledge** (fold.rs, with outparam.rs for §10.1's out-param decoders and assume.rs for
//!    §11.1's device ranges): one pass over the reachable blocks in reverse postorder
//!    proves values constant, in the value form: constants, arithmetic and conversions
//!    (§6.2 `fold-consts`), constant static and instance reads (§4.6, §4.7), element reads
//!    of static tables (§4.4) and local arrays (§5.5), calls of program methods and JDK
//!    members whose arguments are constant, opaque or known local arrays (root calls,
//!    §5.3), `StringBuilder` observers (§5.4), and values that depend on objects the
//!    method builds itself (`new String(..)`, `new Random(42)`, `MessageDigest`), which are
//!    replayed in one evaluation under §5.4's rule (slice.rs). Conditions of `if` and
//!    `switch` fold to the taken edge (§7.4).
//!    A *plain* value (a static read, an instance `String` read, a constant, a phi or cast
//!    of plain values only) is known to all of this but never a replacement itself (§6.2).
//! 2. **De-indirection** (deindirect.rs, slots.rs, §8.2): a reflective `Method.invoke` whose
//!    handle resolves (§8.1), whose receiver, argument array and exceptions meet §8.2's
//!    conditions, is rewritten in place into the direct call, with the unboxing of its
//!    primitive arguments and the re-boxing of a primitive result that something reads; its
//!    result's reads read the rewrite's. The `Boxed.valueOf(x).xxxValue()` pairs this leaves,
//!    and any others, collapse to `x`.
//!    Reflective reads of static fields become the field reads (fieldread.rs, rewrite 2 of
//!    plugin run P5).
//! 3. **Assumption resolvers and pipelines** (assume.rs, pipelines.rs): §11.2's appended-key
//!    decryptor (in its mode) and the replacement pipelines of `docs/PLUGINS.md` §4.4, last,
//!    on the calls the built-ins left alone.
//! 4. **Fold boundary** (§6.1, §6.3, §6.4): a proven value replaces the uses of the original
//!    only when it is representable, fits its type, is fresh when it is an array, cannot be
//!    told apart by identity in the method, and is not a decoy name (`suppress-decoy-lookups`).
//! 5. **Removals** (sweep.rs, §7): the folded-calls, dead-pure, dead-array and consumed-blob
//!    sweeps in one fixpoint under the removal rule of §7.1, then dead builders, box
//!    `valueOf`, framework queries and reflective scaffolding (§7.3); stores are kept (§7.2).
//!    Catch edges that no remaining throwing instruction reaches, and those a de-indirection
//!    drops, go, and blocks no longer reachable go with them. Use counts are of the cleaned
//!    IR: a rewritten call reads what it emits, a substituted value's reads its substitute.
//! 6. **Rebuild** (rebuild.rs): a new [`MethodIr`] built with [`IrBuilder`](dexrs_ir::IrBuilder)
//!    from the lifted one; the input IR is never changed (§1.1).
//!
//! The records (§12.2) are the method's [`MethodDeobf`]: the inlined wrappers, then value folds
//! (assumption and pipeline folds carrying their assumption), then de-indirections (and
//! collapsed unboxings), then branch folds, then removals, each in `at` order. The record's
//! refusal map also counts, apart from refusals, the rewrites of plugin run P5
//! ([`REWRITE_KEYS`]) and §11.2's discards ([`APPENDED_DISCARD_KEY`]). [`method_notes`] renders the method comment and
//! [`stage_report`] the stage's section of `report.json` (§12.3).

#![allow(
    clippy::many_single_char_names,
    reason = "instruction, value, block and symbol-table names as the IR code writes them"
)]

mod assume;
mod deindirect;
mod fieldread;
mod fold;
mod handlers;
mod inline;
mod local_fast;
mod notes;
mod outparam;
mod pipelines;
mod rebuild;
mod report;
mod slice;
mod slots;
mod sweep;
mod types;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_ir::{BlockId, EdgeKind, Fuel, InstId, MethodIr, ValueId};
use dexrs_model::{ClassId, CodeUnit, MethodId, Program, TypeId};
use dexrs_plugin::{
    ClassScan, FoldKind, FoldRecord, FoldRoot, IrStage, JdkFailure, JdkOracle, MemberRef,
    MethodDeobf, PipelineHost, PluginOptions, StageCx, StageFacts, StageMethod, StageOutcome,
    StageReport, WireValue,
};

use crate::eval::{EvalCx, Evaluator};
use crate::facts::EvalFacts;
use crate::flow::Flow;
use crate::options::DeobfOptions;
use crate::refusal::{EvalResult, Reason, Refusal};
use crate::{Effects, StringDecrypt};

pub use assume::APPENDED_DISCARD_KEY;
pub use deindirect::MAX_PEEL;
pub use notes::method_notes;
pub use report::stage_report;

/// The refusal-map key under which a method's record counts the removals that rest on the
/// framework-initialisation assumption (`docs/DEOBF.md` §4.1). It is not a refusal: the
/// report adds these counts to the assumptions' section and leaves them out of its
/// refusals.
pub const FRAMEWORK_INIT_KEY: &str = "assumes-framework-init";

/// The refusal-map keys under which a method's record counts the static reads the stage
/// admitted only because of `trust-statics`, by the rule (a), (b) or (c) of `docs/DEOBF.md`
/// §4.1 the strict facts would have applied (§12.3). They are not refusals: the report adds
/// them to the assumptions' section.
pub const TRUST_READ_KEYS: [&str; 3] = [
    "assumes-trust-statics-a",
    "assumes-trust-statics-b",
    "assumes-trust-statics-c",
];

/// The refusal-map key under which a method's record counts the unread `Class.forName` calls of
/// a program class it removed because §7.1 (c) guarantees the class's initialisation at the call
/// (rewrite 1 of plugin run P5, a §7.3 amendment). Not a refusal: the report lists it among the
/// rewrites (§12.3).
pub const FORNAME_KEY: &str = "rewrites-forname";

/// The refusal-map key under which a method's record counts the reflective reads of a static
/// field it made direct (rewrite 2 of plugin run P5, an amendment of §8.2's last paragraph).
/// Not a refusal: the report lists it among the rewrites.
pub const FIELD_READ_KEY: &str = "rewrites-field-read";

/// The refusal-map key under which a method's record counts the out-param decoder calls the
/// out-param sweep removed with their `new T[n]` (§10.1, §7.3's row). Not a refusal: the report
/// lists it among the rewrites.
pub const OUT_PARAM_CALL_KEY: &str = "rewrites-out-param-call";

/// The refusal-map keys that count rewrites rather than refusals, in report order.
pub const REWRITE_KEYS: [&str; 3] = [FORNAME_KEY, FIELD_READ_KEY, OUT_PARAM_CALL_KEY];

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
        if !cx.opts.is_enabled(crate::CFG_ID) {
            return clean_method_hooked(
                program,
                facts,
                ir,
                &opts,
                cx.lift,
                cx.jdk,
                cx.pipelines,
                fuel,
            );
        }
        // Composed mode (`--plugins string-decrypt,cfg-deobf`): run up to 2 composed rounds
        // (`pre cfg` -> `string-decrypt` -> `post cfg`; if `post cfg` made changes and fuel
        // remains, run one more `string-decrypt` + `post cfg` pass so newly unflattened or
        // dead-branch-pruned code gets its strings decrypted immediately).
        let cfg_opts = crate::cfg::CfgDeobfOptions::from_plugin(cx.opts);
        let mut pre = crate::cfg::clean_method_with_lift(
            program,
            Some(facts),
            ir,
            &cfg_opts,
            Some(cx.lift),
            fuel,
        );
        let mut current_ir: Option<MethodIr> = pre.ir.take();
        let mut combined_record = MethodDeobf::default();
        let mut extra_cfg: Vec<crate::cfg::CfgOutcome> = Vec::new();
        let mut sd_refused: Option<&'static str> = None;

        for round in 0..2 {
            let working = current_ir.as_ref().unwrap_or(ir);
            let mid = clean_method_hooked(
                program,
                facts,
                working,
                &opts,
                cx.lift,
                cx.jdk,
                cx.pipelines,
                fuel,
            );
            match mid {
                StageOutcome::Fatal(f) => return StageOutcome::Fatal(f),
                StageOutcome::Cleaned { ir: mid_ir, record } => {
                    merge_method_records(&mut combined_record, record);
                    current_ir = Some(mid_ir);
                }
                StageOutcome::Unchanged { record } => {
                    merge_method_records(&mut combined_record, record);
                    break;
                }
                StageOutcome::Refused { reason, record } => {
                    merge_method_records(&mut combined_record, record);
                    if current_ir.is_none() {
                        sd_refused = Some(reason);
                    }
                    break;
                }
            }

            if fuel.is_exhausted() {
                break;
            }
            let post_src = current_ir.as_ref().unwrap_or(ir);
            let mut post = crate::cfg::clean_method_with_lift(
                program,
                Some(facts),
                post_src,
                &cfg_opts,
                Some(cx.lift),
                fuel,
            );
            let post_changed = if let Some(post_ir) = post.ir.take() {
                current_ir = Some(post_ir);
                true
            } else {
                false
            };
            extra_cfg.push(post);
            if round == 0 && post_changed && !fuel.is_exhausted() {
                continue;
            }
            break;
        }

        if let Some(final_ir) = current_ir {
            let mut posts = extra_cfg.iter();
            crate::cfg::merge_into_record(&mut combined_record, &pre, posts.next());
            for p in posts {
                crate::cfg::merge_into_record(&mut combined_record, p, None);
            }
            StageOutcome::Cleaned {
                ir: final_ir,
                record: combined_record,
            }
        } else if let Some(reason) = sd_refused {
            StageOutcome::Refused {
                reason,
                record: combined_record,
            }
        } else if pre.fuel_exhausted && fuel.is_exhausted() {
            combined_record.refuse("budget");
            StageOutcome::Refused {
                reason: "budget",
                record: combined_record,
            }
        } else {
            if pre.fuel_exhausted {
                combined_record.refuse("budget-share");
            }
            StageOutcome::Unchanged {
                record: combined_record,
            }
        }
    }

    fn notes(&self, record: &MethodDeobf, opts: &PluginOptions) -> Vec<Box<str>> {
        let deobf_opts = DeobfOptions::from_plugin(opts);
        let notes = method_notes(record, &deobf_opts);
        if notes.is_empty() && deobf_opts.comments && opts.is_enabled(crate::CFG_ID) {
            return crate::CFG_PLUGIN.notes(record, opts);
        }
        notes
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

/// Merges one `string-decrypt` round's [`MethodDeobf`] record into `dst`: keeps `folds`
/// additive across rounds, preserves non-empty `notes` from earlier rounds when a later
/// round returns empty `notes`, and replaces `refusals` and `would_fold` with the latest
/// round's values so surviving sites are not double-counted.
fn merge_method_records(dst: &mut MethodDeobf, src: MethodDeobf) {
    dst.folds.extend(src.folds);
    dst.refusals = src.refusals;
    dst.would_fold = src.would_fold;
    if !src.notes.is_empty() {
        dst.notes = src.notes;
    }
}

/// Cleans one method's lifted IR (`docs/DEOBF.md` §1.1) without the JVM helper: see
/// [`clean_method_with`].
pub fn clean_method(
    program: &Program<'_>,
    facts: &EvalFacts,
    ir: &MethodIr,
    opts: &DeobfOptions,
    lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
    fuel: &mut Fuel,
) -> StageOutcome {
    clean_method_with(program, facts, ir, opts, lift, None, fuel)
}

/// Cleans one method's lifted IR (`docs/DEOBF.md` §1.1): the folds, branch folds,
/// de-indirections and removals of this stage, over the whole-program `facts`, under `opts`,
/// with `lift` as the lifter of other methods (`StageCx::lift`), `jdk` as the run's JVM helper
/// (`StageCx::jdk`, §3.4; `None` refuses every helper call `helper-absent`) and `fuel` as the
/// budget.
///
/// `ir` is not changed. The outcome is `Cleaned` with a new IR when anything changed,
/// `Unchanged` otherwise, and `Refused { reason: "budget" }` (without fold records) when the
/// fuel ran out; every outcome carries the method's record. `Fatal` carries a helper
/// infrastructure failure the evaluation met (§3.4), whatever else happened.
/// `Refused { reason: "rebuild" }` would say that the new IR could not be built
/// consistently, a defect of the stage that the tests check never happens.
pub fn clean_method_with(
    program: &Program<'_>,
    facts: &EvalFacts,
    ir: &MethodIr,
    opts: &DeobfOptions,
    lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
    jdk: Option<&dyn JdkOracle>,
    fuel: &mut Fuel,
) -> StageOutcome {
    clean_method_hooked(program, facts, ir, opts, lift, jdk, None, fuel)
}

/// Cleans one method's lifted IR as [`clean_method_with`] does, with `pipelines` as the run's
/// replacement-pipeline host (`StageCx::pipelines`, `docs/PLUGINS.md` §4.4): the stage's last
/// resolver asks the registered pipelines about the calls the built-ins left alone. `None`, or
/// a host with no pipeline registered, gives exactly [`clean_method_with`]'s outcome. A
/// transport failure of the host, or a response that does not decode, is `Fatal`.
#[allow(
    clippy::too_many_arguments,
    reason = "the stage's inputs, as StageCx carries them"
)]
pub fn clean_method_hooked(
    program: &Program<'_>,
    facts: &EvalFacts,
    ir: &MethodIr,
    opts: &DeobfOptions,
    lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
    jdk: Option<&dyn JdkOracle>,
    pipelines: Option<&dyn PipelineHost>,
    fuel: &mut Fuel,
) -> StageOutcome {
    let cx = EvalCx {
        program,
        facts,
        opts,
        lift,
    };
    let mut first = Cleaner::new(cx, ir, jdk);
    first.pipelines = pipelines;
    // Forwarding wrappers (§9) are inlined before anything else, so that the constants at
    // their call sites reach the calls in their bodies; the stage then cleans the new IR.
    // The pre-pass evaluates nothing: its only refusal is the budget.
    let Ok(splices) = first.forwarders(fuel) else {
        let mut record = first.record.without_folds();
        record.refuse("budget");
        return StageOutcome::Refused {
            reason: "budget",
            record,
        };
    };
    let inlined = if splices.is_empty() {
        None
    } else {
        let Ok(new) = first.inline_ir(&splices, fuel) else {
            let mut record = first.record.without_folds();
            record.refuse("budget");
            return StageOutcome::Refused {
                reason: "budget",
                record,
            };
        };
        new
    };
    match &inlined {
        None => finish_clean(first, fuel),
        Some(new) => {
            let mut cleaner = Cleaner::new(cx, &new.ir, jdk);
            cleaner.pipelines = pipelines;
            cleaner.record = first.record;
            cleaner.inlined_sites.clone_from(&new.sites);
            cleaner.inlined_insts.clone_from(&new.insts);
            finish_clean(cleaner, fuel)
        }
    }
}

/// Runs `cleaner` and turns what it did into the method's outcome.
fn finish_clean(mut cleaner: Cleaner<'_, '_>, fuel: &mut Fuel) -> StageOutcome {
    let out = cleaner.run(fuel);
    // An infrastructure failure of the helper stops the run (§3.4): it never turns into
    // "not folded". So does one of the pipeline host (`docs/PLUGINS.md` §4.4).
    if let Some(f) = cleaner.ev.jdk_failure() {
        return StageOutcome::Fatal(f.clone());
    }
    if let Some(f) = cleaner.pipeline_failure.take() {
        return StageOutcome::Fatal(f);
    }
    match out {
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
    /// The assumption the fold rests on (§11, `docs/PLUGINS.md` §4.4), `None` for a sound
    /// fold.
    pub assumption: Option<Box<str>>,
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
    /// For a replayed call (the folded instruction of a replay, or a call of its slice): the
    /// objects of the slice that exist when the call runs, none of which may be used after
    /// the call for the call to be removable (it may have changed them, or an object
    /// reachable from them).
    pub objects: SliceObjects,
    /// The new-instance whose constructor this call is, when the call is a modelled framework
    /// constructor whose object folded (`new String(..)`): removed together.
    pub constructs: Option<InstId>,
}

/// The objects of a replayed slice (§5.4) that exist when one of its calls runs: the first
/// [`len`](Self::len) of a list of the slice's objects in the order the replay creates them,
/// shared by every call of the replay (one list per replay, not one per call).
#[derive(Clone, Debug, Default)]
pub(crate) struct SliceObjects {
    /// Every object of the slice, by creation.
    all: Option<std::rc::Rc<[ValueId]>>,
    /// How many of them exist when the call runs.
    len: usize,
}

impl SliceObjects {
    /// The first `len` objects of `all`.
    pub(crate) fn new(all: &std::rc::Rc<[ValueId]>, len: usize) -> Self {
        Self {
            all: Some(std::rc::Rc::clone(all)),
            len: len.min(all.len()),
        }
    }

    /// The objects.
    pub(crate) fn as_slice(&self) -> &[ValueId] {
        self.all
            .as_deref()
            .and_then(|a| a.get(..self.len))
            .unwrap_or(&[])
    }

    /// Whether there is none.
    pub(crate) fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }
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
    /// The device ranges the decision rests on (§11.1, §7.4's last sentence), `None` for a
    /// sound one.
    pub assumption: Option<crate::jdk::ranges::RangeSources>,
}

/// The constant a folded terminator was decided by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decided {
    /// An `if`: whether the condition holds.
    Condition(bool),
    /// A `switch`: its key.
    Key(i32),
}

/// A value the cleaned IR reads: one of the lifted IR, or one that a rewrite emits (the
/// emitted instruction `k` of the rewrite of instruction `i`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Val {
    /// A value of the lifted IR.
    Old(ValueId),
    /// The value emitted instruction `.1` of the rewrite of instruction `.0` defines.
    New(InstId, u16),
}

/// What a read of a lifted value takes in the cleaned IR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    /// The constant of this folded value.
    Fold(ValueId),
    /// This value.
    Val(Val),
}

/// The method an emitted call calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Callee {
    /// A method the program's symbols name.
    Method(MethodId),
    /// A framework method without a `MethodId` (`docs/DEOBF.md` §2.1).
    Extern(dexrs_ir::ExternMethod),
}

/// The static field an emitted read reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReadField {
    /// A field the program's symbols name.
    Field(dexrs_model::FieldId),
    /// A framework static field without a `FieldId` (`docs/DEOBF.md` §2.1).
    Extern(dexrs_ir::ExternField),
}

/// An instruction a rewrite emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EmitOp {
    /// A call.
    Invoke {
        /// The invoke kind (§8.2 (5)).
        kind: dexrs_ir::InvokeKind,
        /// The method.
        callee: Callee,
        /// The arguments, the receiver first for an instance call.
        args: Vec<Val>,
    },
    /// A primitive widening conversion.
    Unary {
        /// The conversion.
        op: dexrs_ir::UnOp,
        /// The operand.
        src: Val,
    },
    /// The constant `null`.
    Null,
    /// A read of a static field (rewrite 2 of plugin run P5, fieldread.rs).
    StaticGet {
        /// The access width.
        kind: dexrs_ir::ElemKind,
        /// The field.
        field: ReadField,
    },
}

impl EmitOp {
    /// The values the instruction reads.
    pub(crate) fn operands(&self) -> Vec<Val> {
        match self {
            Self::Invoke { args, .. } => args.clone(),
            Self::Unary { src, .. } => vec![*src],
            Self::Null | Self::StaticGet { .. } => Vec::new(),
        }
    }
}

/// One instruction a rewrite emits, in place of the rewritten one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Emit {
    /// What it does.
    pub op: EmitOp,
    /// The hint of the value it defines, `None` when it defines none.
    pub dst: Option<dexrs_ir::TypeHint>,
    /// Whether it is emitted only when its value is read (a re-boxing `valueOf`).
    pub on_demand: bool,
}

/// The instructions that replace one instruction of the lifted IR (`docs/DEOBF.md` §8.2: a
/// reflective call made direct), what its result becomes, and the catch edge its block
/// loses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rewrite {
    /// The instructions, in order.
    pub emits: Vec<Emit>,
    /// What every read of the replaced instruction's result reads instead.
    pub result: Option<Val>,
    /// The handlers whose catch edges the instruction's block loses: the one that only
    /// unwrapped the target's exception (§8.2 (6), second case), or every one when nothing in
    /// the block can throw any more (the first case, with a receiver that cannot be `null`, or
    /// a static target whose class's initialisation §7.1 (c) guarantees at the call).
    pub drop_catches: Vec<BlockId>,
    /// The argument arrays whose slots gave the emitted call its arguments, outermost
    /// first (one per reflective layer).
    pub arrays: Vec<ValueId>,
    /// What the rewrite makes direct.
    pub kind: RewriteKind,
}

/// What a [`Rewrite`] makes direct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RewriteKind {
    /// A `Method.invoke` (§8.2).
    Reflective,
    /// A `Field` getter of a static field (rewrite 2 of plugin run P5, fieldread.rs): its
    /// instructions throw nothing checked.
    FieldRead,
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
    /// The *plain* values (§6.2): a static read, an instance `String` field read, a constant,
    /// and a phi or cast of plain values only. They are known to the evaluator but never a
    /// replacement; what an evaluated operation computes from them folds.
    pub plain: Vec<bool>,
    /// The values known through a reflective chain (§8.1): a fold of a call that reads one
    /// is a reflective chain too (§12.3).
    pub via_reflection: Vec<bool>,
    /// Arrays proven non-null with this length, by value (their length cannot change).
    pub lengths: BTreeMap<ValueId, i32>,
    /// The reads of the class's own static arrays in its `<clinit>` that the simulation
    /// evaluated exactly (§4.6): the read and the array as it was there.
    pub clinit_arrays: BTreeMap<ValueId, (InstId, &'a WireValue)>,
    /// The values that fold, by value.
    pub folds: BTreeMap<ValueId, Folded>,
    /// The calls the evaluator completed, by instruction.
    pub calls: BTreeMap<InstId, CallEval>,
    /// The casts a replay ran (§5.4): each succeeds on every execution.
    pub proven_casts: BTreeSet<InstId>,
    /// The folded conditions, by block.
    pub taken: Vec<Option<Taken>>,
    /// The rewritten instructions (§8.2), by instruction.
    pub rewrites: BTreeMap<InstId, Rewrite>,
    /// Lifted values whose every kept read reads another value instead: a rewritten call's
    /// result, and the `xxxValue()` of a `valueOf` box (§8.2's collapse).
    pub subst: BTreeMap<ValueId, Val>,
    /// The `xxxValue()` calls whose result the collapse replaced: they cannot throw and have
    /// no effect, so the folded-calls sweep may remove them once nothing reads them.
    pub unboxes: BTreeSet<InstId>,
    /// The index of each emitted value in the counts of the sweep, after the lifted values.
    pub new_index: BTreeMap<(InstId, u16), usize>,
    /// The reflective calls de-indirection decided, and whether each was rewritten.
    pub deind_done: BTreeMap<InstId, bool>,
    /// The reflective calls being resolved (a guard against cycles).
    pub deind_active: BTreeSet<InstId>,
    /// The catch edges (block, handler) the rewrites drop (§8.2 (6), second case), and those
    /// the dead-handler rule drops (handlers.rs).
    pub dropped: BTreeSet<(BlockId, BlockId)>,
    /// The effects of the target the evaluator last ran to normal completion while deciding
    /// a de-indirection (§8.2 (6), first case).
    pub proven: Option<Effects>,
    /// The method's record, built as the stage goes.
    pub record: MethodDeobf,
    /// The class of the method being cleaned.
    pub own_class: Option<TypeId>,
    /// Whether the method is static.
    pub is_static: bool,
    /// The fuel the replays of this method may use together (half the fuel the stage
    /// starts with), and what they used so far.
    pub replay_cap: u64,
    /// The fuel the replays used so far.
    pub replay_spent: u64,
    /// Work the analyses that take no fuel themselves did (use walks, path searches), charged
    /// to the fuel at the next [`charge_work`](Self::charge_work).
    pub work: std::cell::Cell<u64>,
    /// Whether each class-literal lookup of the lifted IR the reflective-scaffolding sweep
    /// asked about may go (§7.3): `Some(false)` for a program member, `Some(true)` for a
    /// framework member under §3.6 P19, `None` when it stays; decided once, since what it
    /// reads does not change between the sweep's rounds.
    pub lookup_memo: std::cell::RefCell<BTreeMap<InstId, Option<bool>>>,
    /// The same for the lookups a rewrite made direct.
    pub rewritten_memo: std::cell::RefCell<BTreeMap<InstId, Option<bool>>>,
    /// The initialising instructions of the lifted IR, indexed for §7.1 (c), built when
    /// de-indirection first needs them (§8.2 (6)).
    deind_inits: Option<sweep::InitIndex>,
    /// The unread `Class.forName` calls of a program class the reflective-scaffolding sweep
    /// decided to remove (rewrite 1 of plugin run P5), counted under [`FORNAME_KEY`] when they
    /// reach the plan.
    pub forname_removals: std::cell::RefCell<BTreeSet<InstId>>,
    /// The unread `Class.forName` calls rewrite 1 would remove but keeps because their block
    /// has a catch-all edge, counted under `forname-try` when reachable.
    pub forname_try: std::cell::RefCell<BTreeSet<InstId>>,
    /// The run's replacement-pipeline host (`docs/PLUGINS.md` §4.4), `None` without one.
    pub pipelines: Option<&'a dyn PipelineHost>,
    /// The first infrastructure failure of the pipeline host, which stops the run.
    pub pipeline_failure: Option<JdkFailure>,
    /// The calls a pipeline's `replace` answered: removed whatever their effects (the
    /// pipeline's assertion).
    pub pipeline_replaced: BTreeSet<InstId>,
    /// The array builds a `replace`'s `cleanupArgs` named, which the consumed-blob sweep
    /// removes once nothing else reads them.
    pub blob_args: BTreeSet<ValueId>,
    /// The forwarding-wrapper calls inlined before the stage ran (§9): each call's code unit
    /// and the block its body went into.
    pub inlined_sites: Vec<(CodeUnit, BlockId)>,
    /// The instructions of [`ir`](Self::ir) that come from an inlined wrapper's body: their
    /// `at` is the call's, so the facts keyed by code unit (§4.6's in-`<clinit>` reads) say
    /// nothing about them.
    pub inlined_insts: BTreeSet<InstId>,
    /// The out-param writer calls evaluated (§10.1), by call: `None` when the evaluation was
    /// refused.
    pub out_writers: BTreeMap<InstId, Option<outparam::OutWriter>>,
    /// The writer call of each array the out-param rule asked about (§10.1), `None` when the
    /// array has no out-param shape: decided once per array.
    pub out_shapes: BTreeMap<ValueId, Option<InstId>>,
    /// The `aget`s of those out arrays that are the only read of their element (a constant
    /// index no other read of the array may take): where an array the writer stored may
    /// fold (§10.1, §6.3).
    pub out_sole_reads: BTreeSet<InstId>,
    /// The values known as device ranges (§11.1): getters' results and what the range algebra
    /// computes from them.
    pub ranges: BTreeMap<ValueId, crate::jdk::ranges::RangeValue>,
    /// With `device-ranges`, the device ranges each known value rests on (§11).
    pub taint: Vec<Option<crate::jdk::ranges::RangeSources>>,
    /// The device ranges the value the knowledge pass is about to fold rests on.
    pub pending_ranges: Option<crate::jdk::ranges::RangeSources>,
    /// The calls whose evaluation refused because the original throws there
    /// ([`Reason::Throws`]): never removed as pure queries.
    pub threw: BTreeSet<InstId>,
    /// Values returned by pure helper calls whose provenance is a static/foreign array
    /// (`Provenance::Foreign`): never folded directly as fresh arrays, but callers passing them
    /// as arguments replay through `replay_value` just like `Known::Table`.
    pub foreign_arrays: BTreeSet<ValueId>,
}

impl<'a, 'p> Cleaner<'a, 'p> {
    /// The state of a `clean` call over `ir`.
    pub(crate) fn new(
        cx: EvalCx<'a, 'p>,
        ir: &'a MethodIr,
        jdk: Option<&'a dyn JdkOracle>,
    ) -> Self {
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
            ev: Evaluator::new(cx).with_jdk(jdk),
            uses,
            known: vec![None; ir.values.len()],
            plain: vec![false; ir.values.len()],
            via_reflection: vec![false; ir.values.len()],
            lengths: BTreeMap::new(),
            clinit_arrays: BTreeMap::new(),
            folds: BTreeMap::new(),
            calls: BTreeMap::new(),
            proven_casts: BTreeSet::new(),
            taken: vec![None; ir.blocks.len()],
            rewrites: BTreeMap::new(),
            subst: BTreeMap::new(),
            unboxes: BTreeSet::new(),
            new_index: BTreeMap::new(),
            deind_done: BTreeMap::new(),
            deind_active: BTreeSet::new(),
            dropped: BTreeSet::new(),
            proven: None,
            record: MethodDeobf::default(),
            own_class,
            is_static,
            replay_cap: 0,
            replay_spent: 0,
            work: std::cell::Cell::new(0),
            lookup_memo: std::cell::RefCell::new(BTreeMap::new()),
            rewritten_memo: std::cell::RefCell::new(BTreeMap::new()),
            deind_inits: None,
            forname_removals: std::cell::RefCell::new(BTreeSet::new()),
            forname_try: std::cell::RefCell::new(BTreeSet::new()),
            pipelines: None,
            pipeline_failure: None,
            pipeline_replaced: BTreeSet::new(),
            blob_args: BTreeSet::new(),
            inlined_sites: Vec::new(),
            inlined_insts: BTreeSet::new(),
            out_writers: BTreeMap::new(),
            out_shapes: BTreeMap::new(),
            out_sole_reads: BTreeSet::new(),
            ranges: BTreeMap::new(),
            taint: vec![None; ir.values.len()],
            pending_ranges: None,
            threw: BTreeSet::new(),
            foreign_arrays: BTreeSet::new(),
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
        // The phases share the method's budget (a deterministic bound where §1.5 is silent):
        // the knowledge pass at most 70% of it (its replays at most half), de-indirection at
        // most half of what is left, so that a very large method still reaches its sweeps.
        // A phase past its share stops where it is: what it proved stays proven, the rest is
        // not known, and the record counts `budget-share`.
        let start = fuel.remaining();
        self.replay_cap = start / 2;
        self.phase(fuel, start / 10 * 7, |c, f| {
            c.knowledge(f)?;
            c.charge_work(f)
        })?;
        if let Some(ir) = self.try_fold_whole_method(fuel)? {
            return Ok(Some(ir));
        }
        let rest = fuel.remaining();
        self.phase(fuel, rest / 2, |c, f| {
            c.deindirect(f)?;
            c.field_reads(f)?;
            c.charge_work(f)
        })?;
        self.collapse_unboxes(fuel)?;
        self.charge_work(fuel)?;
        // The assumption resolvers and the pipelines share half of what is left, as
        // de-indirection does: a resolver past its share stops there (`budget-share`) and the
        // sweeps still run on what the earlier phases proved.
        let rest = fuel.remaining();
        self.phase(fuel, rest / 2, |c, f| {
            c.appended_keys(f)?;
            c.charge_work(f)?;
            c.run_pipelines(f)?;
            c.charge_work(f)
        })?;
        let plan = self.sweep(fuel)?;
        self.charge_work(fuel)?;
        self.count_kept_fornames(&plan);
        if !plan.changed() && self.inlined_sites.is_empty() {
            return Ok(None);
        }
        let ir = self.rebuild(&plan, fuel)?;
        self.records(&plan);
        Ok(Some(ir))
    }

    /// What a kept read of lifted value `u` at `site` (an instruction, `None` for a
    /// terminator) takes in the cleaned IR: the constant of a fold (`u`'s own, unless `site`
    /// is the one instruction that keeps reading the original), or the value `u` is
    /// substituted by, followed through further substitutions and folds.
    pub(crate) fn read_of(&self, u: ValueId, site: Option<InstId>) -> Read {
        if self
            .folds
            .get(&u)
            .is_some_and(|f| f.except.is_none() || f.except != site)
        {
            return Read::Fold(u);
        }
        let mut cur = u;
        for _ in 0..64 {
            match self.subst.get(&cur) {
                Some(&Val::Old(w)) => {
                    if self.folds.get(&w).is_some_and(|f| f.except.is_none()) {
                        return Read::Fold(w);
                    }
                    cur = w;
                }
                Some(&v) => return Read::Val(v),
                None => return Read::Val(Val::Old(cur)),
            }
        }
        Read::Val(Val::Old(cur))
    }

    /// The index of `v` in the sweep's counts: a lifted value's own, an emitted value's after
    /// them.
    pub(crate) fn val_index(&self, v: Val) -> Option<usize> {
        match v {
            Val::Old(u) => Some(u.index()),
            Val::New(i, k) => self.new_index.get(&(i, k)).copied(),
        }
    }

    /// The number of values the sweep counts: the lifted ones and the emitted ones.
    pub(crate) fn counted_values(&self) -> usize {
        self.ir.values.len() + self.new_index.len()
    }

    /// The values kept instruction `x` reads, as the sweep counts them: a rewritten
    /// instruction's emitted operands (not those it emits itself), any other's operands.
    /// A phi's arguments are the caller's to filter by edge.
    pub(crate) fn reads_of(&self, x: InstId) -> Vec<Val> {
        if let Some(r) = self.rewrites.get(&x) {
            return r
                .emits
                .iter()
                .flat_map(|e| e.op.operands())
                .filter(|v| !matches!(v, Val::New(i, _) if *i == x))
                .collect();
        }
        self.ir
            .inst(x)
            .map(|inst| self.ir.uses_of(inst).map(Val::Old).collect())
            .unwrap_or_default()
    }

    /// Whether the catch edge from block `b` to `handler` is dropped by a rewrite of an
    /// instruction of `b` (§8.2 (6), second case) or by the dead-handler rule.
    pub(crate) fn catch_dropped(&self, b: BlockId, handler: BlockId) -> bool {
        self.dropped.contains(&(b, handler))
    }

    /// Runs phase `f` on at most `cap` units of `fuel` (charged to `fuel` as it uses them);
    /// a phase that runs out of its share stops there and the stage goes on, counting
    /// `budget-share`; one that runs out of `fuel` itself stops the stage.
    ///
    /// The phase sees only its share, so every budget refusal it returns is one of its share,
    /// whether the share is empty or not: the evaluator refuses an export that needs more
    /// units than are left without spending them (`eval/mod.rs`), and a stage that refused the
    /// whole method there would lose every fold the phase proved, depending only on whether
    /// its share ran out on an instruction or on an export.
    fn phase(
        &mut self,
        fuel: &mut Fuel,
        cap: u64,
        f: impl FnOnce(&mut Self, &mut Fuel) -> EvalResult<()>,
    ) -> EvalResult<()> {
        let cap = cap.min(fuel.remaining());
        let mut share = Fuel::new(cap);
        let out = f(self, &mut share);
        fuel.consume(cap - share.remaining())
            .map_err(Refusal::from)?;
        match out {
            Err(r) if r.reason == Reason::Budget && !fuel.is_exhausted() => {
                self.work.set(0);
                self.record.refuse("budget-share");
                Ok(())
            }
            other => other,
        }
    }

    /// Counts a refusal of reason `r` in the record.
    pub(crate) fn refuse(&mut self, r: Refusal) -> EvalResult<()> {
        // The budget stops the stage; so does a helper infrastructure failure, which is no
        // refusal and is not counted (`clean_method_with` turns it into `Fatal`).
        if matches!(r.reason, Reason::Budget | Reason::HelperFailure) {
            return Err(r);
        }
        self.record.refuse(r.reason.name());
        Ok(())
    }

    /// Writes the record's fold records from the plan: the value folds that reach the
    /// output, then the branch folds, then the removals, each in `at` order.
    /// Counts `forname-try` once per reachable `Class.forName` that rewrite 1 kept because
    /// its block has a catch-all edge, whether or not the method changes.
    fn count_kept_fornames(&mut self, plan: &sweep::Plan) {
        let kept = self
            .forname_try
            .borrow()
            .iter()
            .filter(|&&i| {
                !plan.removed.get(i.index()).copied().unwrap_or(false)
                    && self.ir.inst(i).is_some_and(|x| {
                        plan.reachable
                            .get(x.block.index())
                            .copied()
                            .unwrap_or(false)
                    })
            })
            .count();
        for _ in 0..kept {
            self.record.refuse("forname-try");
        }
    }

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
                assumption: f.assumption.clone(),
            })
            .collect();
        values.sort_by_key(|r| r.at);
        // The reflective calls made direct and the `valueOf`/`xxxValue` pairs collapsed
        // (§8.2), where they reach the output.
        let reached = |i: InstId| {
            self.ir.inst(i).is_some_and(|x| {
                plan.reachable
                    .get(x.block.index())
                    .copied()
                    .unwrap_or(false)
            })
        };
        let mut direct: Vec<FoldRecord> = self
            .rewrites
            .keys()
            .chain(&self.unboxes)
            .filter(|&&i| {
                reached(i)
                    && (self.unboxes.contains(&i)
                        || !plan.removed.get(i.index()).copied().unwrap_or(true))
            })
            .filter_map(|&i| {
                Some(FoldRecord {
                    at: self.ir.inst(i)?.at,
                    kind: FoldKind::DeIndirection,
                    value: None,
                    root: FoldRoot::Other,
                    assumption: None,
                })
            })
            .collect();
        direct.sort_by_key(|r| r.at);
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
                    kind: if t.assumption.is_some() {
                        FoldKind::Assumption
                    } else {
                        FoldKind::Branch
                    },
                    value: Some(match t.decided {
                        Decided::Condition(holds) => WireValue::Boolean(holds),
                        Decided::Key(k) => WireValue::Int(k),
                    }),
                    root: FoldRoot::Other,
                    assumption: t.assumption.map(|s| s.text().into_boxed_str()),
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
                // A call a pipeline replaced goes on the pipeline's assertion, which its removal
                // names too.
                let assumption = match inst.op {
                    dexrs_ir::Op::Invoke { dst: Some(d), .. }
                        if self.pipeline_replaced.contains(&InstId(i as u32)) =>
                    {
                        self.folds.get(&d).and_then(|f| f.assumption.clone())
                    }
                    _ => None,
                };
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
                    assumption,
                })
            })
            .collect();
        removals.sort_by_key(|r| r.at);
        // The wrappers inlined first (§9), where their block is still reached.
        let mut inlined: Vec<FoldRecord> = self
            .inlined_sites
            .iter()
            .filter(|(_, b)| plan.reachable.get(b.index()).copied().unwrap_or(false))
            .map(|&(at, _)| FoldRecord {
                at,
                kind: FoldKind::InlinedWrapper,
                value: None,
                root: FoldRoot::Other,
                assumption: None,
            })
            .collect();
        inlined.sort_by_key(|r| r.at);
        self.record.folds.extend(inlined);
        self.record.folds.extend(values);
        self.record.folds.extend(direct);
        self.record.folds.extend(branches);
        self.record.folds.extend(removals);
        for _ in 0..plan.framework_init {
            self.record.refuse(FRAMEWORK_INIT_KEY);
        }
        let reached_removed = |i: InstId| {
            plan.removed.get(i.index()).copied().unwrap_or(false)
                && self.ir.inst(i).is_some_and(|x| {
                    plan.reachable
                        .get(x.block.index())
                        .copied()
                        .unwrap_or(false)
                })
        };
        let forname = self
            .forname_removals
            .borrow()
            .iter()
            .filter(|&&i| reached_removed(i))
            .count();
        for _ in 0..forname {
            self.record.refuse(FORNAME_KEY);
        }
        let field_reads = self
            .rewrites
            .iter()
            .filter(|(i, r)| {
                r.kind == RewriteKind::FieldRead
                    && reached(**i)
                    && !plan.removed.get(i.index()).copied().unwrap_or(true)
            })
            .count();
        for _ in 0..field_reads {
            self.record.refuse(FIELD_READ_KEY);
        }
        let out_calls = self
            .out_writers
            .iter()
            .filter(|(i, w)| w.is_some() && reached_removed(**i))
            .count();
        for _ in 0..out_calls {
            self.record.refuse(OUT_PARAM_CALL_KEY);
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
