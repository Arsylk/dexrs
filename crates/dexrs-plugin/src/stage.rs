//! The IR stage between lift and infer (`docs/DEOBF.md` §1.1, `docs/PLUGINS.md` §4.1): the
//! [`IrStage`] trait and the values it exchanges with the plan.
//!
//! The plan runs [`IrStage::scan`] over every class in parallel and [`IrStage::merge`] once on
//! the scans in `ClassId` order, which gives the stage's whole-program facts; then
//! [`IrStage::clean`] over every method with code, [`IrStage::notes`] for every cleaned method,
//! and [`IrStage::report`] once over every method's outcome. Parallelism stays in the driver.

use std::any::Any;
use std::fmt;

use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, MethodId, Program};

use crate::jdk::{JdkFailure, JdkOracle};
use crate::options::PluginOptions;
use crate::pipeline::PipelineHost;
use crate::records::{MethodDeobf, StageReport};

/// The IR stage (`docs/DEOBF.md` §1.1): turns a method's lifted IR into a cleaned IR, from
/// whole-program facts computed once per plan. Every method is a pure function of the
/// program, the facts, the lifted IR, the options, the helper's identity and the registered
/// pipelines with their versions; it never changes its inputs, never panics on input, and is
/// bounded by `fuel`.
pub trait IrStage: Send + Sync {
    /// Scans one class for the facts (one unit of fuel per instruction scanned).
    fn scan(
        &self,
        program: &Program<'_>,
        class: ClassId,
        cx: &StageCx<'_>,
        fuel: &mut Fuel,
    ) -> ClassScan;

    /// Merges the scans of every class, in `ClassId` order, into the facts.
    fn merge(
        &self,
        program: &Program<'_>,
        scans: Vec<ClassScan>,
        cx: &StageCx<'_>,
        fuel: &mut Fuel,
    ) -> Box<dyn StageFacts>;

    /// Cleans one method's lifted IR. A cleaned IR is a new value that passes
    /// `dexrs_ir::verify_with`; the plan treats one that does not as
    /// `Refused { reason: "verify" }`.
    fn clean(
        &self,
        program: &Program<'_>,
        facts: &dyn StageFacts,
        ir: &MethodIr,
        cx: &StageCx<'_>,
        fuel: &mut Fuel,
    ) -> StageOutcome;

    /// The comment lines of a cleaned method (`docs/DEOBF.md` §12.2), rendered from its
    /// record; nothing when the plugin's `comments` option is off.
    fn notes(&self, record: &MethodDeobf, opts: &PluginOptions) -> Vec<Box<str>>;

    /// The stage's section of `report.json` (`docs/DEOBF.md` §12.3), from every method the
    /// stage ran on, with its outcome and record, in `MethodId` order.
    fn report(
        &self,
        program: &Program<'_>,
        facts: &dyn StageFacts,
        methods: &[(MethodId, StageMethod<'_>)],
        cx: &StageCx<'_>,
    ) -> StageReport;
}

/// What [`IrStage::clean`] did to one method (`docs/DEOBF.md` §1.1).
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    clippy::large_enum_variant,
    reason = "the contract's shape (docs/DEOBF.md §1.1): one value per method, moved once into the plan"
)]
pub enum StageOutcome {
    /// The method keeps its lifted IR; the record keeps its refusals and the sites the
    /// assumption modes would fold, and has no fold records.
    Unchanged {
        /// The method's record.
        record: MethodDeobf,
    },
    /// The method's IR is `ir`.
    Cleaned {
        /// The cleaned IR.
        ir: MethodIr,
        /// The method's record.
        record: MethodDeobf,
    },
    /// The stage left the method alone for `reason` (`budget`, `verify`, ...); the record has
    /// no fold records.
    Refused {
        /// Why.
        reason: &'static str,
        /// The method's record.
        record: MethodDeobf,
    },
    /// A JVM helper infrastructure failure (`docs/DEOBF.md` §3.4): the one outcome that stops
    /// the run.
    Fatal(JdkFailure),
}

impl StageOutcome {
    /// The outcome without its IR or failure, `None` for [`Fatal`](Self::Fatal).
    #[must_use]
    pub const fn kind(&self) -> Option<MethodOutcome> {
        match self {
            Self::Unchanged { .. } => Some(MethodOutcome::Unchanged),
            Self::Cleaned { .. } => Some(MethodOutcome::Cleaned),
            Self::Refused { reason, .. } => Some(MethodOutcome::Refused(reason)),
            Self::Fatal(_) => None,
        }
    }

    /// The method's record, `None` for [`Fatal`](Self::Fatal).
    #[must_use]
    pub const fn record(&self) -> Option<&MethodDeobf> {
        match self {
            Self::Unchanged { record }
            | Self::Cleaned { record, .. }
            | Self::Refused { record, .. } => Some(record),
            Self::Fatal(_) => None,
        }
    }
}

/// One method as [`IrStage::report`] sees it: its outcome and its record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageMethod<'a> {
    /// What the stage did.
    pub outcome: MethodOutcome,
    /// The method's record.
    pub record: &'a MethodDeobf,
}

/// What the stage did to one method, without its IR.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MethodOutcome {
    /// The stage cleaned it.
    Cleaned,
    /// The stage changed nothing.
    Unchanged,
    /// The stage refused it, with the reason.
    Refused(&'static str),
}

impl MethodOutcome {
    /// The outcome as `report.json` and `MethodReport::deobf` write it: `cleaned`,
    /// `unchanged`, or the refusal's reason.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cleaned => "cleaned",
            Self::Unchanged => "unchanged",
            Self::Refused(reason) => reason,
        }
    }
}

/// One class's scan, the stage's own value behind [`Any`]; only the stage downcasts it.
pub struct ClassScan(pub Box<dyn Any + Send>);

impl fmt::Debug for ClassScan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClassScan(..)")
    }
}

/// The stage's whole-program facts, its own value; only the stage downcasts it. Immutable
/// once [`IrStage::merge`] returns it.
pub trait StageFacts: Any + Send + Sync {
    /// The facts as [`Any`], for the stage to downcast.
    fn as_any(&self) -> &dyn Any;
}

/// What the stage may read besides the program and the facts (`docs/DEOBF.md` §1.1).
#[derive(Clone, Copy)]
pub struct StageCx<'a> {
    /// The run's plugin options.
    pub opts: &'a PluginOptions,
    /// The JVM helper, `None` when the run has none.
    pub jdk: Option<&'a dyn JdkOracle>,
    /// The replacement-pipeline host, `None` unless `script-pipelines` is on and the binary
    /// has one.
    pub pipelines: Option<&'a dyn PipelineHost>,
    /// A read-only lifter of other methods under the plan's lift budget, built by
    /// `dexrs-decompile` (the stage has no `dexrs-lift` dependency); `None` when the method
    /// has no code or does not lift.
    pub lift: &'a (dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
}

impl fmt::Debug for StageCx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StageCx")
            .field("opts", self.opts)
            .field("jdk", &self.jdk.map(JdkOracle::identity))
            .field("pipelines", &self.pipelines.map(|p| p.pipelines().len()))
            .finish_non_exhaustive()
    }
}
