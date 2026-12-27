//! The re-lowering verifier (`docs/VERIFY.md`): it re-lowers the AST of a printed unit to IR
//! and checks, for each original method, that the result is isomorphic modulo names to the
//! method's reference IR (`ir_of`, `docs/DEOBF.md` §1.2) after one shared canonicalisation.
//!
//! Phase 4 landed the modes ([`VerifyMode`], §7), the call finish makes ([`verify_unit`]),
//! the verdicts it returns ([`UnitVerdicts`], [`Verdict`]), the report section
//! `dexrs-decompile` writes ([`VerifyReport`], §8), the Java re-lowering (stage V1, §2.1,
//! Braun et al. SSA construction), the Kotlin re-lowering and coroutine/Compose checks
//! (stage V2, `src/kotlin/`, §2.2 & §6), shared canonicalisation (§3), and simulation-based
//! isomorphism modulo names (§4, D9).
//!
//! The verifier is a pure function of the unit's AST, the reference IRs, the program and the
//! options; it never changes the AST or an IR (§1). What a verdict does is finish's decision
//! (§7).

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod canon;
mod java;
mod kotlin;
mod report;
mod sim;
mod ssa;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use dexrs_ast::{HideKind, KotlinHide, MemberAst, Tier, UnitAst};
use dexrs_idioms::IdiomTarget;
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, MethodId, Program};

pub use kotlin::KotlinVerifyInput;
pub use report::VerifyReport;

/// The reason text returned when a Kotlin unit is verified without [`KotlinVerifyInput`]
/// attached (and previously used by K1's pre-V1/V2 stub).
pub const NOT_BUILT: &str = "verifier not built";

/// How the verifier runs in finish (`docs/VERIFY.md` §7). `DecompileOptions::verify` is an
/// `Option` of it, `None` meaning the target's default: [`Off`](Self::Off) for Java and
/// [`Enforce`](Self::Enforce) for Kotlin (`docs/KOTLIN.md` §11, D8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VerifyMode {
    /// The verifier does not run, and `report.json` has no `verify` section.
    #[default]
    Off,
    /// The verifier runs once over each unit after finish has settled every method, and
    /// records its results; the output does not change.
    Report,
    /// The verifier runs after each finish round; a rejected checked method drops one tier
    /// (reason `relower: <kind>`), and an unverified one prints the marker
    /// `dex-rs: not verified: <reason>`.
    Enforce,
}

impl VerifyMode {
    /// The default of `target` (`docs/KOTLIN.md` §11, D8): `Off` for Java, `Enforce` for
    /// Kotlin.
    #[must_use]
    pub const fn default_for(target: IdiomTarget) -> Self {
        match target {
            IdiomTarget::Kotlin => Self::Enforce,
            _ => Self::Off,
        }
    }

    /// The mode's name as `--verify` spells it: `off`, `report` or `enforce`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Report => "report",
            Self::Enforce => "enforce",
        }
    }

    /// The mode `--verify` names, `None` for any other text.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "report" => Some(Self::Report),
            "enforce" => Some(Self::Enforce),
            _ => None,
        }
    }

    /// Whether the verifier runs at all.
    #[must_use]
    pub const fn is_on(self) -> bool {
        !matches!(self, Self::Off)
    }
}

impl fmt::Display for VerifyMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Why a method is unverified (`docs/VERIFY.md` §1): neither accepted nor rejected.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unverified {
    /// The verifier's budget (`Budgets::verify`) ran out.
    Budget,
    /// The re-lowering needs a rule that does not exist: `no lowering: <node>`.
    NoLowering(Box<str>),
}

impl fmt::Display for Unverified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Budget => f.write_str("budget"),
            Self::NoLowering(node) => write!(f, "no lowering: {node}"),
        }
    }
}

/// A rejection: the first mismatch the simulation found (`docs/VERIFY.md` §4).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rejection {
    /// The mismatch kind, as `relower: <kind>` names it.
    pub kind: Box<str>,
    /// Where it lies in the original: a provenance in `ref(m)`.
    pub original: Box<str>,
    /// Where it lies in the re-lowering: a provenance in the printed AST.
    pub printed: Box<str>,
    /// For a coroutine method, the failed check of `docs/VERIFY.md` §6.1 (1 to 3).
    pub coroutine_check: Option<u8>,
}

/// The verifier's answer for one method (`docs/VERIFY.md` §1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// §4 holds between the canonical forms.
    Accepted,
    /// §4 holds after a canonical rule of the original side (§6), e.g. an elided composable.
    AcceptedCanonical,
    /// §4 fails.
    Rejected(Rejection),
    /// The verifier could not decide.
    Unverified(Unverified),
}

impl Verdict {
    /// Whether the method is accepted, canonically or not.
    #[must_use]
    pub const fn is_accepted(&self) -> bool {
        matches!(self, Self::Accepted | Self::AcceptedCanonical)
    }
}

/// What a checked member is (`docs/VERIFY.md` §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Checked {
    /// A method printed at tier 1 or 2, at that tier.
    Printed(Tier),
    /// A hidden member with code whose printed code absorbed it (§5.2).
    Absorbed,
    /// A hidden member with code that re-lowering regenerates (§5.2).
    Regenerated,
}

/// The verdict of one checked member.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MethodVerdict {
    /// The method.
    pub method: MethodId,
    /// What was checked.
    pub checked: Checked,
    /// The answer.
    pub verdict: Verdict,
    /// The passes that changed the method (`FixpointReport::changed`), in order.
    pub passes: Vec<&'static str>,
}

/// The verdicts of one unit, in `MethodId` order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct UnitVerdicts {
    /// Whether the unit printed as Kotlin; `false` for a Java unit, also in a Kotlin run.
    pub kotlin: bool,
    /// One per checked member, in `MethodId` order.
    pub methods: Vec<MethodVerdict>,
    /// The parameters a Kotlin unit printed non-null that an R8 build no longer checks
    /// (`param-check-added`, `docs/KOTLIN.md` §11, D6).
    pub param_check_added: u64,
}

impl UnitVerdicts {
    /// The verdict of method `m`, when it was checked.
    #[must_use]
    pub fn get(&self, m: MethodId) -> Option<&MethodVerdict> {
        let i = self.methods.binary_search_by_key(&m, |v| v.method).ok()?;
        self.methods.get(i)
    }
}

/// What [`verify_unit`] reads (`docs/VERIFY.md` §1): the unit's AST as it prints, the
/// program, the target the unit prints in, the reference IR of each method, the passes that
/// changed each method, and the budget.
pub struct VerifyInput<'a> {
    /// The program.
    pub program: &'a Program<'a>,
    /// The unit's AST at the end of the finish round (or of finish, in `Report` mode).
    pub unit: &'a UnitAst,
    /// The language the unit prints in.
    pub target: IdiomTarget,
    /// The reference IR `ref(m)` of method `m`: its `ir_of`, never `kir_of`
    /// (`docs/KOTLIN.md` §3.1); `None` when it has none.
    pub reference: &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    /// The passes that changed each method, in order of their first change.
    pub passes: &'a BTreeMap<MethodId, Vec<&'static str>>,
    /// The work budget of one method's lowering, canonicalisation and simulation
    /// (`Budgets::verify`).
    pub budget: u64,
    /// Optional Kotlin plan and coroutine inversions for Kotlin units (`docs/VERIFY.md` §2.2, §6).
    pub kotlin: Option<KotlinVerifyInput<'a>>,
    /// Optional printed-name alias table (`Plan::aliases`), used so enum constant names match the
    /// identifiers javac compiles rather than R8-obfuscated DEX field names.
    pub aliases: Option<&'a dexrs_ast::AliasTable>,
}

impl fmt::Debug for VerifyInput<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerifyInput")
            .field("unit", &self.unit.top)
            .field("target", &self.target)
            .field("budget", &self.budget)
            .finish_non_exhaustive()
    }
}

/// Verifies one unit (`docs/VERIFY.md` §1): every method printed at tier 1 or 2 and every
/// hidden member with code.
///
/// For Java units (`IdiomTarget::Java`), re-lowers the unit's AST, canonicalises both sides
/// under `docs/VERIFY.md` §3 and checks simulation-based isomorphism under §4. For Kotlin units
/// (`IdiomTarget::Kotlin`), dispatches to V2 Kotlin re-lowering (`src/kotlin/`, `docs/VERIFY.md`
/// §2.2 & §6), answering [`Verdict::Unverified`] with [`Unverified::NoLowering`] of
/// [`NOT_BUILT`] only if [`VerifyInput::kotlin`] is `None`.
#[must_use]
pub fn verify_unit(input: &VerifyInput<'_>) -> UnitVerdicts {
    let printed: BTreeSet<ClassId> = dexrs_idioms::printed_classes(input.unit)
        .into_iter()
        .collect();
    let mut seen: BTreeMap<MethodId, Checked> = BTreeMap::new();
    for class in &input.unit.classes {
        let class_printed = printed.contains(&class.id);
        for member in &class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if !has_code(input.program, m.id) {
                continue;
            }
            let checked = match (&m.hidden, class_printed) {
                (None, true) if m.tier <= Tier::Statement => Checked::Printed(m.tier),
                (None, true) => continue,
                (Some(h), _) => hidden_kind(&h.why, h.absorbed_by.is_some()),
                (None, false) => match &class.hidden {
                    Some(ch) => hidden_kind(&ch.why, ch.absorbed_by.is_some()),
                    None => Checked::Regenerated,
                },
            };
            seen.entry(m.id).or_insert(checked);
        }
    }

    if matches!(input.target, IdiomTarget::Kotlin) {
        return kotlin::verify_kotlin_unit(input, seen, &printed);
    }

    let unit_cache = canon::UnitCanonCache::default();
    let lowered = java::lower_java_unit(
        input.program,
        input.unit,
        &printed,
        input.reference,
        input.aliases,
        &unit_cache,
        input.budget,
    );

    let methods = seen
        .into_iter()
        .map(|(method, checked)| {
            let verdict = verify_java_method(input, &lowered, &unit_cache, method, checked);
            MethodVerdict {
                method,
                checked,
                verdict,
                passes: input.passes.get(&method).cloned().unwrap_or_default(),
            }
        })
        .collect();

    UnitVerdicts {
        kotlin: false,
        methods,
        param_check_added: 0,
    }
}

fn verify_java_method(
    input: &VerifyInput<'_>,
    lowered: &java::LoweredJavaUnit,
    unit_cache: &canon::UnitCanonCache,
    method: MethodId,
    checked: Checked,
) -> Verdict {
    if checked == Checked::Absorbed && lowered.absorbed_accepted.contains(&method) {
        return Verdict::Accepted;
    }
    let Some((low_res, remaining_fuel)) = lowered.methods.get(&method) else {
        return Verdict::Unverified(Unverified::NoLowering("missing lowered body".into()));
    };
    let low = match low_res {
        Ok(l) => l,
        Err(u) => return Verdict::Unverified(u.clone()),
    };
    let Some(ref_ir) = (input.reference)(method) else {
        return Verdict::Unverified(Unverified::NoLowering("missing reference IR".into()));
    };

    let calling_class = input
        .program
        .symbols()
        .get_method(method)
        .map(|ms| ms.class);
    let is_instance_method = input
        .program
        .method_def(method)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| !d.access.is_static());
    let is_clinit = input
        .program
        .symbols()
        .get_method(method)
        .and_then(|ms| input.program.symbols().get_string(ms.name))
        == Some("<clinit>");
    // Continue with the single per-method `Budgets::verify` fuel remaining after lowering (§7).
    let mut fuel = Fuel::new(remaining_fuel.remaining());

    let low_ctx = canon::CanonCtx {
        program: input.program,
        calling_class,
        is_instance_method,
        is_clinit,
        reference: input.reference,
        value_types: Some(&low.value_types),
        inst_provs: Some(&low.inst_provs),
        term_provs: Some(&low.term_provs),
        kotlin: None,
        unit_cache: Some(unit_cache),
    };
    let ref_ctx = canon::CanonCtx {
        program: input.program,
        calling_class,
        is_instance_method,
        is_clinit,
        reference: input.reference,
        value_types: None,
        inst_provs: None,
        term_provs: None,
        kotlin: None,
        unit_cache: Some(unit_cache),
    };
    let mut attempt = || {
        let mut canon = |ir: &MethodIr, ctx: &canon::CanonCtx<'_>| {
            canon::canonicalise(ir, ctx, &mut fuel).map_err(|e| match e {
                canon::CanonError::Budget => Unverified::Budget,
                canon::CanonError::InvalidIr(msg) => Unverified::NoLowering(msg.into()),
            })
        };
        let canon_l = match canon(&low.ir, &low_ctx) {
            Ok(c) => c,
            Err(u) => return Verdict::Unverified(u),
        };
        let canon_r = match canon(&ref_ir, &ref_ctx) {
            Ok(c) => c,
            Err(u) => return Verdict::Unverified(u),
        };
        match sim::compare(&canon_l, &canon_r, &mut fuel) {
            sim::SimResult::Accepted => Verdict::Accepted,
            sim::SimResult::Rejected(rej) => {
                if std::env::var("W7DUMP").is_ok_and(|w| { // ZZTOG
                    let sy = input.program.symbols();
                    sy.get_method(method).is_some_and(|m| format!("{}->{}", sy.type_desc(m.class), sy.get_string(m.name).unwrap_or("")) == w)
                }) {
                    eprintln!("ZZL {}\nZZR {}\nZZ {rej:?}", canon_l.debug_fmt(), canon_r.debug_fmt());
                }
                Verdict::Rejected(rej)
            }
            sim::SimResult::Budget => Verdict::Unverified(Unverified::Budget),
        }
    };
    let first = attempt();
    // R8 leaves the accesses of objects it knows are not null out of its ranges and javac
    // covers them (§3.13): both forms are exact, and dropping those handlers can only help
    // a method that has some.
    let handlers = |ir: &MethodIr| ir.blocks.iter().any(|b| !b.catches.is_empty());
    if !canon::zz('A') && matches!(first, Verdict::Rejected(_)) && (handlers(&low.ir) || handlers(&ref_ir)) {
        unit_cache.non_null.set(true);
        let second = attempt();
        unit_cache.non_null.set(false);
        if second == Verdict::Accepted {
            return second;
        }
    }
    first
}

/// How a hidden member counts (`docs/VERIFY.md` §5.2): absorbed when printed code absorbed
/// it (by `absorbed_by` or an absorbed `HideKind`), regenerated otherwise.
fn hidden_kind(why: &HideKind, absorbed: bool) -> Checked {
    if absorbed
        || matches!(
            why,
            HideKind::Accessor
                | HideKind::AccessConstructor
                | HideKind::Lambda
                | HideKind::Kotlin(
                    KotlinHide::LambdaClass
                        | KotlinHide::Continuation { .. }
                        | KotlinHide::WhenMapping
                )
        )
    {
        Checked::Absorbed
    } else {
        Checked::Regenerated
    }
}

/// Whether method `m` has code in the program.
fn has_code(program: &Program<'_>, m: MethodId) -> bool {
    program
        .method_def(m)
        .and_then(|(class, i)| class.methods.get(i))
        .is_some_and(|d| d.code.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_parse_and_print_by_name() {
        for m in [VerifyMode::Off, VerifyMode::Report, VerifyMode::Enforce] {
            assert_eq!(VerifyMode::parse(m.name()), Some(m));
            assert_eq!(m.to_string(), m.name());
        }
        assert_eq!(VerifyMode::parse("on"), None);
        assert_eq!(VerifyMode::parse("Report"), None);
        assert!(!VerifyMode::Off.is_on());
        assert!(VerifyMode::Report.is_on());
    }

    #[test]
    fn the_defaults_are_d8s() {
        assert_eq!(VerifyMode::default_for(IdiomTarget::Java), VerifyMode::Off);
        assert_eq!(
            VerifyMode::default_for(IdiomTarget::Kotlin),
            VerifyMode::Enforce
        );
        assert_eq!(VerifyMode::default(), VerifyMode::Off);
    }

    #[test]
    fn unverified_reasons_read_as_the_contract_writes_them() {
        assert_eq!(Unverified::Budget.to_string(), "budget");
        assert_eq!(
            Unverified::NoLowering("Elvis".into()).to_string(),
            "no lowering: Elvis"
        );
    }

    #[test]
    fn hidden_kind_distinguishes_absorbed_from_regenerated() {
        assert_eq!(hidden_kind(&HideKind::Accessor, false), Checked::Absorbed);
        assert_eq!(
            hidden_kind(&HideKind::AccessConstructor, false),
            Checked::Absorbed
        );
        assert_eq!(hidden_kind(&HideKind::Lambda, false), Checked::Absorbed);
        assert_eq!(
            hidden_kind(&HideKind::Kotlin(KotlinHide::LambdaClass), false),
            Checked::Absorbed
        );
        assert_eq!(
            hidden_kind(&HideKind::Kotlin(KotlinHide::WhenMapping), false),
            Checked::Absorbed
        );
        assert_eq!(hidden_kind(&HideKind::Bridge, true), Checked::Absorbed);
        assert_eq!(hidden_kind(&HideKind::Bridge, false), Checked::Regenerated);
        assert_eq!(
            hidden_kind(&HideKind::Kotlin(KotlinHide::DataMember), false),
            Checked::Regenerated
        );
    }
}
