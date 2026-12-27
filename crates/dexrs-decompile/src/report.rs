//! What the driver reports per method, per class and per export (`docs/DECOMPILE.md` §10,
//! step 4, and §12).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use dexrs_ast::{MemberAst, Tier, UnitAst};
use dexrs_model::{ClassId, MethodId};
use dexrs_plugin::MethodOutcome;

use crate::classlevel::ClassFallback;
use crate::driver::{ClassInfo, Cx, MethodState, class_name};

/// What became of one method.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodReport {
    /// The method.
    pub method: MethodId,
    /// Its class.
    pub class: ClassId,
    /// Its descriptor (`Lcom/x/Y;->m(I)V`).
    pub name: String,
    /// The tier it prints at.
    pub tier: Tier,
    /// The fallback reasons, each once, in the order its tiers first dropped for them
    /// (`forced`, `budget`, `type Bottom`, `structure: <kind>`, `verify`, `types`,
    /// `no Java form: <node>`, ...): a method that fails one check in two rounds lists it
    /// once, so totals over reasons count methods.
    pub reasons: Vec<String>,
    /// What the first `verify` or `types` failure of each reason found (the check's message
    /// with the statement and provenance), in that order.
    pub details: Vec<String>,
    /// The passes that changed it.
    pub passes: Vec<&'static str>,
    /// Whether it has code.
    pub has_code: bool,
    /// Whether it is synthetic.
    pub synthetic: bool,
    /// Whether it is a bridge.
    pub bridge: bool,
    /// Why it is not printed, when a pass hid it.
    pub hidden: Option<String>,
    /// Whether its types hold a `Bottom`.
    pub bottom: bool,
    /// Whether `force_fallback` listed it.
    pub forced: bool,
    /// Whether it is a constructor a packer hollowed (`docs/DECOMPILE.md` §11): it prints
    /// the packer placeholder at the bytecode tier, has no fallback reason, and is counted
    /// apart from the tiers ([`TierCounts::hollowed`]).
    pub hollowed: bool,
    /// What the IR stage did to it (`docs/DEOBF.md` §1.1): `cleaned`, `unchanged`, or the
    /// reason it refused (`budget`, `verify`, ...); `None` when no IR stage ran on it. It is
    /// not one of the fallback [`reasons`](Self::reasons). A method the plan recorded as
    /// cleaned whose cleaned IR the unit could not get back, so that it was built from its
    /// lifted IR, says [`RERUN`](Self::RERUN) instead of `cleaned`: running the stage again
    /// did not clean it again, which only an impure stage does (debug builds assert it).
    pub deobf: Option<Box<str>>,
    /// The signatures ignored for it or its locals (`docs/DECOMPILE.md` §5: a parameter
    /// count or erasure that does not match the descriptor, a malformed signature), each
    /// with why; the method prints those parts erased.
    pub ignored_signatures: Vec<String>,
    /// The time spent on this method alone: its lift, inference and structuring, its
    /// restructuring after tier drops, and its checks in every finish round (excluded from
    /// comparisons).
    pub time: Duration,
    /// Its share of the work its unit does as a whole (the unit's class information and
    /// record shapes, signatures, assembly, idiom fixpoint, legalise, class-level
    /// fallbacks, placement and printing, every round), in proportion to the size of its
    /// printed body. `time + shared` is the
    /// method's whole cost, which `docs/DECOMPILE.md` §13.8 bounds (excluded from
    /// comparisons).
    pub shared: Duration,
}

impl MethodReport {
    /// The [`deobf`](Self::deobf) outcome of a method the plan recorded as cleaned but whose
    /// unit, running the stage again, did not get its cleaned IR back.
    pub const RERUN: &'static str = "rerun";

    /// Whether it counts in the recompilation denominator (`docs/DECOMPILE.md` §13.1): it
    /// has code and is neither synthetic nor a bridge.
    #[must_use]
    pub const fn in_denominator(&self) -> bool {
        self.has_code && !self.synthetic && !self.bridge
    }

    /// The method's whole cost: its own time and its share of its unit's.
    #[must_use]
    pub fn total_time(&self) -> Duration {
        self.time + self.shared
    }

    pub(crate) fn of(
        cx: &Cx<'_, '_>,
        st: &MethodState,
        printed: &Printed,
        passes: &BTreeMap<MethodId, Vec<&'static str>>,
    ) -> Self {
        let p = cx.program;
        let access = p
            .get_class_by_id(st.class)
            .and_then(|c| c.methods.get(st.index))
            .map(|m| m.access)
            .unwrap_or_default();
        let printed = printed.methods.get(&st.id);
        let hidden = printed.and_then(|(_, h)| h.clone());
        let tier = printed.map_or(
            st.tier,
            |&(t, _)| {
                if st.has_code { t.max(st.tier) } else { t }
            },
        );
        Self {
            method: st.id,
            class: st.class,
            name: p.symbols().method_descriptor(st.id),
            tier,
            reasons: st.reasons.clone(),
            details: st.details.clone(),
            passes: passes.get(&st.id).cloned().unwrap_or_default(),
            has_code: st.has_code,
            synthetic: access.is_synthetic(),
            bridge: access.is_bridge(),
            hidden,
            bottom: st.bottom,
            forced: st.forced,
            hollowed: st.hollowed,
            deobf: cx.irs.run().and_then(|r| r.outcome(st.id)).map(|o| {
                // A method with code built without its cleaned IR (not one forced to the
                // bytecode tier, which builds none) was not printed from it.
                let built = o == MethodOutcome::Cleaned && st.has_code && !st.forced;
                if built && !st.stage_ir {
                    Self::RERUN.into()
                } else {
                    o.name().into()
                }
            }),
            ignored_signatures: st.ignored_signatures.clone(),
            time: st.time,
            shared: st.shared,
        }
    }
}

/// The tier and hiding of every method and class of a final unit, looked up once.
pub(crate) struct Printed {
    methods: BTreeMap<MethodId, (Tier, Option<String>)>,
    classes: BTreeMap<ClassId, Option<String>>,
    /// The printed classes holding a synthesised constructor (`docs/DECOMPILE.md` §9).
    synth_ctors: BTreeSet<ClassId>,
}

impl Printed {
    /// Indexes `ast`.
    pub(crate) fn of(ast: &UnitAst) -> Self {
        let mut methods = BTreeMap::new();
        let mut classes = BTreeMap::new();
        let mut synth_ctors = BTreeSet::new();
        for c in &ast.classes {
            classes
                .entry(c.id)
                .or_insert_with(|| c.hidden.as_ref().map(|h| h.why.to_string()));
            if c.hidden.is_none() && c.synth_constructor().is_some() {
                synth_ctors.insert(c.id);
            }
            for m in &c.members {
                if let MemberAst::Method(x) = m {
                    methods
                        .entry(x.id)
                        .or_insert_with(|| (x.tier, x.hidden.as_ref().map(|h| h.why.to_string())));
                }
            }
        }
        Self {
            methods,
            classes,
            synth_ctors,
        }
    }
}

/// What became of one class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassReport {
    /// The class.
    pub class: ClassId,
    /// Its binary name, dotted (`com.x.Outer$Inner`).
    pub name: String,
    /// The class-level fallback it printed through (`enum`, `record`), if any.
    pub fallback: Option<&'static str>,
    /// With a class-level fallback, where the order of what it lists came from
    /// (`docs/DECOMPILE.md` §11). An enum's constants: `ordinal` (the ordinal arguments
    /// `<clinit>` passes), `array` (the constants array `<clinit>` builds), `fields`
    /// (`<clinit>` tells neither: the DEX field order, sorted by name) or `none` (it has no
    /// constants). A record's
    /// components: `annotation` (its `dalvik.annotation.Record`), `constructor` (the
    /// canonical constructor's stores of its parameters), `toString` (the component names
    /// its generated `toString` passes) or `fields` (none of them: the DEX field order).
    pub fallback_order: Option<&'static str>,
    /// Why the enums pass left an enum to its class-level fallback, when it said.
    pub fallback_reason: Option<String>,
    /// Why it is not printed, when a pass hid it.
    pub hidden: Option<String>,
    /// Whether it prints a constructor dex-rs synthesised, the input having none
    /// (`docs/DECOMPILE.md` §9: a private constructor that only calls its superclass's
    /// and throws, for a class R8 left without one, or one passing its parameters to a
    /// superclass constructor the program runs on the class directly).
    pub synthesised_constructor: bool,
    /// The signatures ignored for the class or its fields (`docs/DECOMPILE.md` §5), each
    /// with what it belongs to and why; those parts print erased.
    pub ignored_signatures: Vec<String>,
}

impl ClassReport {
    pub(crate) fn of(
        cx: &Cx<'_, '_>,
        info: &ClassInfo<'_>,
        printed: &Printed,
        fallbacks: &BTreeMap<ClassId, ClassFallback>,
        ignored_signatures: Vec<String>,
    ) -> Self {
        let id = info.def.id;
        let fallback = fallbacks.get(&id);
        Self {
            class: id,
            name: class_name(cx.program, id),
            fallback: fallback.map(|f| f.kind),
            fallback_order: fallback.map(|f| f.order),
            fallback_reason: fallback.and_then(|f| f.why.clone()),
            hidden: printed.classes.get(&id).cloned().flatten(),
            synthesised_constructor: printed.synth_ctors.contains(&id),
            ignored_signatures,
        }
    }
}

/// How many methods print at each tier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TierCounts {
    /// Tier 1.
    pub expression: u64,
    /// Tier 2.
    pub statement: u64,
    /// Tier 3.
    pub listing: u64,
    /// Tier 4.
    pub bytecode: u64,
    /// Constructors a packer hollowed ([`MethodReport::hollowed`]), in none of the tiers.
    pub hollowed: u64,
}

impl TierCounts {
    /// Counts one method at `tier`.
    pub fn add(&mut self, tier: Tier) {
        let slot = match tier {
            Tier::Expression => &mut self.expression,
            Tier::Statement => &mut self.statement,
            Tier::Listing => &mut self.listing,
            Tier::Bytecode => &mut self.bytecode,
        };
        *slot = slot.saturating_add(1);
    }

    /// Counts one method of report `m`: a hollowed constructor apart, any other at its tier.
    pub fn add_method(&mut self, m: &MethodReport) {
        if m.hollowed {
            self.hollowed = self.hollowed.saturating_add(1);
        } else {
            self.add(m.tier);
        }
    }

    /// Every method counted at a tier (hollowed constructors are not).
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.expression
            .saturating_add(self.statement)
            .saturating_add(self.listing)
            .saturating_add(self.bytecode)
    }

    /// Methods at tier 1 or 2.
    #[must_use]
    pub const fn structured(&self) -> u64 {
        self.expression.saturating_add(self.statement)
    }
}
