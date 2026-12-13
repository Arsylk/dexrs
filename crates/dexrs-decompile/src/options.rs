//! What a caller can ask of the decompiler.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use dexrs_ast::{PrintOptions, ResourceAnnotations, UserComments};
use dexrs_idioms::IdiomTarget;
use dexrs_kotlin::StrippedKotlinMode;
use dexrs_model::{ClassId, MethodId};
use dexrs_plugin::PluginOptions;
use dexrs_structure::OutputTarget;
use dexrs_verify::VerifyMode;

use crate::renames::UserRenames;

/// The deterministic work budgets of the stages of one method or unit, in the work units
/// of [`dexrs_ir::Fuel`] (`docs/DECOMPILE.md` §1). A stage that runs out drops the method
/// to a fallback tier with the reason `budget`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Budgets {
    /// Lifting one method.
    pub lift: u64,
    /// Building a unit's generic signatures.
    pub signatures: u64,
    /// Inferring one method's types.
    pub infer: u64,
    /// Structuring one method at one tier.
    pub structure: u64,
    /// The idiom fixpoint of a unit: this much, plus [`idioms_per_node`](Self::idioms_per_node)
    /// for every statement and expression of the unit.
    pub idioms: u64,
    /// The idiom budget per statement and expression of the unit.
    pub idioms_per_node: u64,
    /// Checking one body with `check_types`.
    pub check: u64,
    /// The plan's throws summary of one method (its lift included).
    pub throws: u64,
    /// An IR stage on one method, its evaluations included (`docs/DEOBF.md` §1.3; the
    /// method's lift has its own [`lift`](Self::lift) budget): the base of the per-method
    /// budget, which grows with the method's size up to a cap ([`deobf_for`](Self::deobf_for)).
    pub deobf: u64,
    /// An IR stage's whole-program facts: each class's scan, and the merge of the scans,
    /// each on a budget of this size (`docs/DEOBF.md` §1.3).
    pub deobf_plan: u64,
    /// The Kotlin plan's two calls under `--target kotlin` (`docs/KOTLIN.md` §2.1), charged
    /// per unit in `UnitId` order: `KotlinBudgets::plan`.
    pub kotlin_plan: u64,
    /// The Kotlin IR step and the plan checks a Kotlin unit repeats, per method
    /// (`docs/KOTLIN.md` §3.1, §6.2): `KotlinBudgets::method`.
    pub kotlin: u64,
    /// The verifier's lowering, canonicalisation and simulation of one method
    /// (`docs/VERIFY.md` §7).
    pub verify: u64,
}

impl Budgets {
    /// The budgets the CLI and the oracles use.
    pub const DEFAULT: Self = Self {
        lift: 50_000_000,
        signatures: 1 << 24,
        infer: 10_000_000,
        structure: 20_000_000,
        idioms: 20_000_000,
        idioms_per_node: 400,
        check: 10_000_000,
        throws: 50_000_000,
        deobf: 50_000_000,
        deobf_plan: 500_000_000,
        kotlin_plan: 4_000_000_000,
        kotlin: 50_000_000,
        verify: 20_000_000,
    };

    /// How many instructions and blocks of a method's lifted IR add one more
    /// [`deobf`](Self::deobf) to its stage budget ([`deobf_for`](Self::deobf_for)).
    pub const DEOBF_GROWTH: u64 = 5_000;

    /// The most [`deobf`](Self::deobf)s one method's stage budget may hold
    /// ([`deobf_for`](Self::deobf_for)).
    pub const DEOBF_CAP: u64 = 20;

    /// The IR stage's budget for one method whose lifted IR has `size` instructions and
    /// blocks together (`docs/DEOBF.md` §1.5): [`deobf`](Self::deobf), plus `deobf` for every
    /// [`DEOBF_GROWTH`](Self::DEOBF_GROWTH) of them (pro rata), at most
    /// [`DEOBF_CAP`](Self::DEOBF_CAP) times `deobf`.
    ///
    /// The stage's work on a method grows with its size (each fold site is evaluated, and
    /// each replay and sweep walks the method), so a flat budget refuses a large method's
    /// later sites that a small method of the same shape folds. The growth keeps the run's
    /// total linear in the program's size: the budgets of all methods sum to at most
    /// `deobf` per method plus `deobf / DEOBF_GROWTH` per instruction and block; the cap
    /// bounds any one method, hostile or not. With the default `deobf` of 50,000,000 a method
    /// gains 10,000 units per instruction and block and reaches the cap of 1,000,000,000 at
    /// 95,000 of them.
    #[must_use]
    pub fn deobf_for(&self, size: usize) -> u64 {
        let base = u128::from(self.deobf);
        let size = u128::try_from(size).unwrap_or(u128::MAX);
        let grown = base.saturating_add(base.saturating_mul(size) / u128::from(Self::DEOBF_GROWTH));
        let cap = base.saturating_mul(u128::from(Self::DEOBF_CAP));
        u64::try_from(grown.min(cap)).unwrap_or(u64::MAX)
    }
}

impl Default for Budgets {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The options of [`plan`](crate::plan()), [`decompile_unit`](crate::decompile_unit()) and
/// [`export`](crate::export()). A plain value: the hooks the enabled plugins offer travel
/// separately ([`Hooks`](crate::Hooks)); these are the data that configure them
/// (`docs/PLUGINS.md` §3.2, §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecompileOptions {
    /// Methods printed at the bytecode tier with the reason `forced` (the recompilation
    /// oracle's `--force-fallback`, `docs/DECOMPILE.md` §11).
    pub force_fallback: BTreeSet<MethodId>,
    /// Classes printed without generic signatures and annotations (`--erase-class`).
    pub erase_class: BTreeSet<ClassId>,
    /// The printer's options (`qualify_all`, `--qualify-all`).
    pub print: PrintOptions,
    /// The work budgets.
    pub budgets: Budgets,
    /// The threads [`export`](crate::export()) uses; 0 for rayon's default. The output does
    /// not depend on it.
    pub threads: usize,
    /// The enabled plugins and each one's complete option map (`docs/PLUGINS.md` §5). The
    /// plan records them, and the hooks passed with these options must be the ones the
    /// enabled plugins offer under them.
    pub plugins: PluginOptions,
    /// Also rename classes, fields and methods whose names are shorter than 3 or longer
    /// than 64 UTF-16 code units (`--rename-short`, `docs/DECOMPILE.md` §2,
    /// `docs/PLUGINS.md` §6.2). Off by default; independent of plugins.
    pub rename_short: bool,
    /// How many cleaned IRs the plan keeps (`docs/DEOBF.md` §1.3), in `MethodId` order; 0,
    /// the default, keeps all. A consumer of a method whose IR the plan did not keep runs the
    /// stage again (`ir_of`), which gives the same IR: this changes memory use, not output.
    pub keep_stage_irs: usize,
    /// Run the readability (tidy) passes of `docs/DECOMPILE.md` §8.1: on by default; off
    /// (`--no-tidy`) gives the Phase 3 output. Passed to the idiom passes' tidy flag and to
    /// the printer's tidy switch.
    pub tidy: bool,
    /// The output target (`--target java|kotlin`, `docs/KOTLIN.md` §1.1): Java by default.
    /// Under Kotlin the plan runs the Kotlin plan and marks the units that print as Kotlin;
    /// every other unit prints as under Java.
    pub target: OutputTarget,
    /// Class-path jars whose `kotlin.Metadata` the Kotlin plan reads for the library classes
    /// the program references (`--kotlin-lib`, repeatable, `docs/KOTLIN.md` §2.1). Read only
    /// under `--target kotlin`.
    pub kotlin_libraries: Vec<PathBuf>,
    /// Send every unit that declares or calls a composable to Java instead of eliding its
    /// composables (`--compose-plain`, `docs/KOTLIN.md` §4.4, §11 D5). Read only under
    /// `--target kotlin`.
    pub compose_plain: bool,
    /// How `--target kotlin` handles classes whose `@kotlin.Metadata` was stripped by R8/ProGuard
    /// (`--kotlin-stripped[=off|auto|all]`). Default [`StrippedKotlinMode::Off`].
    pub kotlin_stripped: StrippedKotlinMode,
    /// The verifier's mode (`--verify off|report|enforce`, `docs/VERIFY.md` §7); `None` is
    /// the target's default ([`verify_mode`](Self::verify_mode)).
    pub verify: Option<VerifyMode>,
    /// Collect identifier navigation spans at print time and write `nav.jsonl` beside
    /// `report.json` during [`export`](crate::export()) (`--nav`, `docs/DECOMPILE.md` §12).
    /// Off by default; when off, no navigation data is collected or written.
    pub nav: bool,
    /// Lowercase hex SHA-256 of the input artifact bytes, written into the `nav.jsonl` header
    /// when [`nav`](Self::nav) is enabled (`""` when `None`). Ignored when `nav` is false.
    pub input_sha256: Option<String>,
    /// Optional user-specified symbol and local-variable renames applied during alias
    /// planning and local naming (`docs/DAEMON.md` §3.6). Default `None`.
    pub user_renames: Option<Arc<UserRenames>>,
    /// Optional analyst-authored comments rendered as sanitized `// <line>` lines during
    /// printing (`docs/DAEMON.md` §3.6). Default `None`.
    pub user_comments: Option<Arc<UserComments>>,
    /// Optional Android `R.*` resource annotations rendered as sanitized inline
    /// `/* R.<type>.<name> */` comments beside matching 32-bit integer literals during
    /// printing. Default `None`.
    pub resources: Option<Arc<ResourceAnnotations>>,
    /// Collect exact UTF-16 local variable and parameter navigation spans
    /// ([`UnitOutput::local_nav`](crate::UnitOutput::local_nav)). Default `false`.
    pub local_nav: bool,
}

impl DecompileOptions {
    /// The idiom target of [`target`](Self::target) (`docs/KOTLIN.md` §3.2).
    #[must_use]
    pub const fn idiom_target(&self) -> IdiomTarget {
        match self.target {
            OutputTarget::Java => IdiomTarget::Java,
            OutputTarget::Kotlin => IdiomTarget::Kotlin,
        }
    }

    /// The verifier's mode: [`verify`](Self::verify), else the target's default (`Off` for
    /// Java, `Enforce` for Kotlin, `docs/KOTLIN.md` §11, D8).
    #[must_use]
    pub fn verify_mode(&self) -> VerifyMode {
        self.verify
            .unwrap_or_else(|| VerifyMode::default_for(self.idiom_target()))
    }
}

impl Default for DecompileOptions {
    fn default() -> Self {
        Self {
            force_fallback: BTreeSet::new(),
            erase_class: BTreeSet::new(),
            print: PrintOptions::default(),
            budgets: Budgets::default(),
            threads: 0,
            plugins: PluginOptions::default(),
            rename_short: false,
            keep_stage_irs: 0,
            tidy: true,
            target: OutputTarget::Java,
            kotlin_libraries: Vec::new(),
            compose_plain: false,
            kotlin_stripped: StrippedKotlinMode::Off,
            verify: None,
            nav: false,
            input_sha256: None,
            user_renames: None,
            user_comments: None,
            resources: None,
            local_nav: false,
        }
    }
}
