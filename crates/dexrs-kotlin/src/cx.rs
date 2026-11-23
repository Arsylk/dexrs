//! The plan checks' context and answer (`docs/KOTLIN.md` §6.2): [`PlanCx`], which gives a
//! check the program, the Kotlin plan, the provisional unit languages and `lift_other`
//! under a fuel budget, and [`KotlinRefusal`], the reason a check refuses.

use std::cell::{Cell, RefCell};
use std::fmt;

use dexrs_idioms::{DeclRefs, UnitId};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, MethodId, Program};

use crate::plan::{KotlinProgram, LiftOther};

/// Why a Kotlin unit prints as Java: the text of a report reason after
/// `kotlin: java fallback: ` (`docs/KOTLIN.md` §6.2), such as `coroutine: stub` or
/// `no Kotlin form: La/B; static member f`.
///
/// The contract calls it `Refusal`; `dexrs_deobf::Refusal` holds that name in the workspace.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KotlinRefusal(Box<str>);

/// The prefix of every Java-fallback reason in the report.
pub const FALLBACK_PREFIX: &str = "kotlin: java fallback: ";

impl KotlinRefusal {
    /// A refusal with the text `text`.
    #[must_use]
    pub fn new(text: impl Into<Box<str>>) -> Self {
        Self(text.into())
    }

    /// The text after `kotlin: java fallback: `.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The full report reason, `kotlin: java fallback: <text>`.
    #[must_use]
    pub fn reason(&self) -> String {
        format!("{FALLBACK_PREFIX}{}", self.0)
    }

    /// The stage whose code decides this reason (`docs/KOTLIN.md` §6.3's owner table): K2a
    /// for `clinit: ..`, K3 for `compose` and `compose: ..`, K4 for `coroutine: ..`, K1 for
    /// everything else (`no Kotlin form: ..`, a JVM name, a multi-file facade, `budget`).
    #[must_use]
    pub fn owner(&self) -> KotlinStage {
        let head = self.0.split(':').next().unwrap_or("");
        match head {
            "clinit" => KotlinStage::K2a,
            "compose" => KotlinStage::K3,
            "coroutine" => KotlinStage::K4,
            _ => KotlinStage::K1,
        }
    }
}

impl fmt::Display for KotlinRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A stage of Phase 4 that owns fallback reasons (`docs/ROADMAP.md` Phase 4,
/// `docs/KOTLIN.md` §6.3), in report order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KotlinStage {
    /// Foundation.
    K1,
    /// Declarations.
    K2a,
    /// Expressions.
    K2b,
    /// Lambdas and Compose.
    K3,
    /// Coroutines and R8 inversions.
    K4,
}

impl KotlinStage {
    /// Every stage, in report order.
    pub const ALL: [Self; 5] = [Self::K1, Self::K2a, Self::K2b, Self::K3, Self::K4];

    /// The stage's name as the report writes it (`K2a`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::K1 => "K1",
            Self::K2a => "K2a",
            Self::K2b => "K2b",
            Self::K3 => "K3",
            Self::K4 => "K4",
        }
    }

    const fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

/// A set of [`KotlinStage`]s: the owner set of a Java candidate unit (`docs/KOTLIN.md`
/// §6.3). It prints as its stages joined by `+` in stage order (`K2a+K4`), and as nothing
/// when empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OwnerSet(u8);

impl OwnerSet {
    /// The empty set.
    pub const EMPTY: Self = Self(0);

    /// The set holding `stage` only.
    #[must_use]
    pub const fn of(stage: KotlinStage) -> Self {
        Self(stage.bit())
    }

    /// Adds `stage`.
    pub fn insert(&mut self, stage: KotlinStage) {
        self.0 |= stage.bit();
    }

    /// The union of the two sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether `stage` is in the set.
    #[must_use]
    pub const fn contains(self, stage: KotlinStage) -> bool {
        self.0 & stage.bit() != 0
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The stages of the set, in stage order.
    pub fn iter(self) -> impl Iterator<Item = KotlinStage> {
        KotlinStage::ALL
            .into_iter()
            .filter(move |s| self.contains(*s))
    }
}

impl fmt::Display for OwnerSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, s) in self.iter().enumerate() {
            if i > 0 {
                f.write_str("+")?;
            }
            f.write_str(s.name())?;
        }
        Ok(())
    }
}

/// What a plan check reads (`docs/KOTLIN.md` §6.2): the program, the Kotlin plan, the
/// provisional languages of §1.2's repetition, the references the IR stage added, and
/// `lift_other` charged to a fuel budget (the plan's in `languages`, the method's
/// `Budgets::kotlin` when a unit's row asks again).
///
/// A check is a pure function of what it reads here, so the same question asked with the
/// same languages and enough fuel gets the same answer. Every lift is charged its
/// instructions plus its blocks; once the budget is out, [`lift`](Self::lift) answers
/// `None` and [`exhausted`](Self::exhausted) is true, and the caller treats the check as
/// unfinished (reason `budget`, or `plan mismatch` in a unit's row).
///
/// It is used by one thread at a time (it is `Send` but not `Sync`).
pub struct PlanCx<'a> {
    program: &'a Program<'a>,
    kotlin: &'a KotlinProgram,
    languages: &'a (dyn Fn(UnitId) -> bool + Sync + 'a),
    unit_of: &'a (dyn Fn(ClassId) -> Option<UnitId> + Sync + 'a),
    added_refs: Option<&'a DeclRefs>,
    lift_other: LiftOther<'a>,
    fuel: Cell<Fuel>,
    exhausted: Cell<bool>,
    named_java: RefCell<Vec<UnitId>>,
}

impl fmt::Debug for PlanCx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlanCx")
            .field("fuel", &self.fuel.get())
            .field("exhausted", &self.exhausted.get())
            .finish_non_exhaustive()
    }
}

impl<'a> PlanCx<'a> {
    /// A context over `program` and its Kotlin plan. `languages(u)` is unit `u`'s
    /// (provisional) language, true for Kotlin; `unit_of(c)` the unit holding class `c`;
    /// `added_refs` the IR stage's added references (`StagePlan::added_refs`), when a stage
    /// ran; `lift_other` reads `ir_of`; `fuel` bounds the lifts.
    #[must_use]
    pub fn new(
        program: &'a Program<'a>,
        kotlin: &'a KotlinProgram,
        languages: &'a (dyn Fn(UnitId) -> bool + Sync + 'a),
        unit_of: &'a (dyn Fn(ClassId) -> Option<UnitId> + Sync + 'a),
        added_refs: Option<&'a DeclRefs>,
        lift_other: LiftOther<'a>,
        fuel: Fuel,
    ) -> Self {
        Self {
            program,
            kotlin,
            languages,
            unit_of,
            added_refs,
            lift_other,
            fuel: Cell::new(fuel),
            exhausted: Cell::new(fuel.is_exhausted()),
            named_java: RefCell::new(Vec::new()),
        }
    }

    /// The program.
    #[must_use]
    pub fn program(&self) -> &'a Program<'a> {
        self.program
    }

    /// The Kotlin plan's first part.
    #[must_use]
    pub fn kotlin(&self) -> &'a KotlinProgram {
        self.kotlin
    }

    /// The references the IR stage added, when a stage ran.
    #[must_use]
    pub fn added_refs(&self) -> Option<&'a DeclRefs> {
        self.added_refs
    }

    /// Whether unit `u` (provisionally) prints as Kotlin. A check that reads another unit's
    /// language and finds Java is recorded as naming that unit, so that its refusal carries
    /// the unit's owners (`docs/KOTLIN.md` §6.3).
    #[must_use]
    pub fn is_kotlin(&self, u: UnitId) -> bool {
        let kotlin = (self.languages)(u);
        if !kotlin {
            self.named_java.borrow_mut().push(u);
        }
        kotlin
    }

    /// The unit holding class `c`, `None` for a class in no unit.
    #[must_use]
    pub fn unit_of(&self, c: ClassId) -> Option<UnitId> {
        (self.unit_of)(c)
    }

    /// The unit holding the class that defines method `m`.
    #[must_use]
    pub fn unit_of_method(&self, m: MethodId) -> Option<UnitId> {
        let (def, _) = self.program.method_def(m)?;
        self.unit_of(def.id)
    }

    /// `ir_of(m)` through `lift_other`, charged its instructions plus its blocks (or at least
    /// 1 unit when lifting fails). `None` when the method has no code, cannot be lifted, or the
    /// budget ran out (then [`exhausted`](Self::exhausted) is true).
    #[must_use]
    pub fn lift(&self, m: MethodId) -> Option<MethodIr> {
        if self.exhausted.get() {
            return None;
        }
        let Some(ir) = (self.lift_other)(m) else {
            let penalty = self
                .program
                .method_def(m)
                .and_then(|(c, i)| {
                    c.methods
                        .get(i)
                        .and_then(|d| crate::plan::shape::code_units(self.program, d, c))
                })
                .map_or(1, |n| (n as u64).max(1));
            let _ = self.charge(penalty);
            return None;
        };
        let cost = (ir.insts.len() as u64)
            .saturating_add(ir.blocks.len() as u64)
            .max(1);
        self.charge(cost).then_some(ir)
    }

    /// Charges `units` of work; false (and exhausted from then on) when the budget does not
    /// hold them.
    pub fn charge(&self, units: u64) -> bool {
        let mut fuel = self.fuel.get();
        let ok = fuel.consume(units).is_ok();
        self.fuel.set(fuel);
        if !ok {
            self.exhausted.set(true);
        }
        ok
    }

    /// Whether a charge failed (or the budget was empty from the start).
    #[must_use]
    pub fn exhausted(&self) -> bool {
        self.exhausted.get()
    }

    /// The work units left.
    #[must_use]
    pub fn fuel_left(&self) -> u64 {
        self.fuel.get().remaining()
    }

    /// The Java units the checks run so far found by [`is_kotlin`](Self::is_kotlin), and
    /// forgets them.
    pub(crate) fn take_named_java(&self) -> Vec<UnitId> {
        std::mem::take(&mut *self.named_java.borrow_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_follow_the_reason_prefix() {
        let k = |s: &str| KotlinRefusal::new(s).owner();
        assert_eq!(k("coroutine: stub"), KotlinStage::K4);
        assert_eq!(k("compose"), KotlinStage::K3);
        assert_eq!(k("compose: singletons"), KotlinStage::K3);
        assert_eq!(k("clinit: stub"), KotlinStage::K2a);
        assert_eq!(k("budget"), KotlinStage::K1);
        assert_eq!(k("no Kotlin form: La; static member f"), KotlinStage::K1);
        assert_eq!(
            KotlinRefusal::new("budget").reason(),
            "kotlin: java fallback: budget"
        );
    }

    #[test]
    fn owner_sets_print_in_stage_order() {
        let mut s = OwnerSet::of(KotlinStage::K4);
        s.insert(KotlinStage::K2a);
        assert_eq!(s.to_string(), "K2a+K4");
        assert_eq!(OwnerSet::EMPTY.to_string(), "");
        assert!(s.contains(KotlinStage::K4) && !s.contains(KotlinStage::K3));
        assert_eq!(
            s.union(OwnerSet::of(KotlinStage::K1)).to_string(),
            "K1+K2a+K4"
        );
    }

    #[test]
    fn plan_cx_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<PlanCx<'_>>();
    }
}
