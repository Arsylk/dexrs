//! Finish (`docs/DECOMPILE.md` §10): the rounds of assembly, idioms, checks and tier drops,
//! derived hiding, class placement and printing.
//!
//! The first round assembles the unit from the methods' tiers and runs the idiom fixpoint
//! and then legalise over the whole unit. Every round then applies the class-level
//! fallbacks of the classes the passes did not handle, places the classes no pass placed,
//! derives hiding, declares the class-initialisation helper `dexrs$init` in the classes
//! whose printed code calls it and removes it from the others (a call no class can declare
//! fails its method, [`crate::init_helper`]), and checks every printed body (`dexrs_ast::verify_method`, which also
//! checks a compact constructor against its record class, `dexrs_idioms::check_types`,
//! every synthesised method and field initialiser). A failing
//! method drops one tier (a body that refers to a field whose stores a pass removed, or
//! calls a method with fewer printed parameters than it passes, drops to the bytecode
//! tier) and is rebuilt in the next round:
//!
//! - **incrementally** when it printed and no class-structure pass changed it (or, for a
//!   method other than a constructor or static initialiser, it dropped to a stub and its
//!   body placed no class): the last whole run's unit is kept, only the dropped methods
//!   are built again, and their bodies alone pass through `COMMON`'s body passes (with
//!   the constructors pass, whose `super()` marking depends on the body alone) and
//!   legalise (`rebuild`);
//! - **as a whole** otherwise: the unit is assembled again from every method's tier and the
//!   fixpoint and legalise run over it, so a class-level pass that can no longer apply to
//!   its class is not applied (undoing it is rebuilding the unit without it).
//!
//! A fixpoint that runs out of fuel drops the methods it was rewriting one tier with the
//! reason `budget` (only the largest, when it holds more than half of their code), and the
//! round after it is a whole one. Rounds end when every printed
//! body passes, or when no failing method can drop further (another round would assemble
//! the same unit); a method listed by the printer as nested too deep drops a tier too.
//!
//! The rounds are bounded: after [`MAX_ROUNDS`] ordinary rounds a failing method drops
//! straight to the bytecode tier, and after [`FINAL_ROUNDS`] more the unit prints as it is.
//!
//! Time: what a round spends on one method (its checks, its restructuring after a tier
//! drop, the passes over its rebuilt body) is added to that method's own time; the rest of
//! the round (assembly, a whole fixpoint, legalise, the class-level fallbacks, hiding,
//! placement, the unit-wide checks and printing) is shared out among the unit's methods
//! with code in proportion to the size of their bodies in that round ([`apportion`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use dexrs_ast::{
    Body, ClassAst, ClassNesting, Expr, ExprKind, FieldAst, HiddenReason, HideKind, JAnnotation,
    JClassKind, JElementValue, JParam, JRefQualifier, JType, JTypeArg, JTypeVarOwner,
    JvmAnnotation, KInit, KLambda, KLocal, KNull, KType, KTypeArg, KTypeParam, KotlinBodyCx,
    KotlinHide, Literal, LocalDecl, LocalId, LocalNavSpan, LocalRole, MemberAst, MemberKey,
    MethodAst, MethodKind, NameEnv, NameHint, NavSpans, PrintContext, PropRef, PropertyId,
    RESTRICTED_IDENTIFIERS, RefTarget, SourceMap, Stmt, Tier, UnitAst, WhenCond,
    is_java_identifier, print_java, print_kotlin, verify, verify_kotlin, verify_kotlin_class,
    verify_kotlin_method, verify_method,
};
use dexrs_idioms::{
    COMMON_ORDER, FixpointReport, IdiomTarget, Pass, RefKey, Scope, UnitFacts, UnitIndex,
    check_expr, check_synth, check_types_with_fuel, common_passes, hide, printed_classes,
    printed_refs, printed_refs_without, referring_classes, run_fixpoint_and_legalise, run_legalise,
    run_legalise_with, target_passes, walk,
};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget, MethodIr};
use dexrs_kotlin::{KotlinTypeErrorKind, check_kotlin_expr, check_kotlin_with_fuel};
use dexrs_model::{AccessFlags, ClassId, CodeUnit, Enclosing, FieldId, MethodId, Symbols, TypeId};
use dexrs_plugin::{Hooks, PassScope};
use dexrs_types::{Type, TypeVar, TypeVarOwner};
use dexrs_verify::{UnitVerdicts, VerifyMode};

use crate::classlevel;
use crate::driver::{Cx, KotlinUnitOutput, MethodState, restructure};

/// The ordinary rounds of a unit, in which a failing method drops one tier.
const MAX_ROUNDS: usize = 8;

/// The rounds after the ordinary ones, in which a failing method drops straight to the
/// bytecode tier; past them the unit prints as it is.
const FINAL_ROUNDS: usize = 4;

/// How many rounds finishing a unit took, by kind (`docs/DECOMPILE.md` §10, step 1): the
/// whole ones, which assembled the unit and ran the idioms over all of it, and the
/// incremental ones, which rebuilt only the methods that dropped a tier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinishRounds {
    /// Rounds over the whole unit (the first among them).
    pub whole: u32,
    /// Rounds that rebuilt only the dropped methods.
    pub incremental: u32,
}

/// The printed result of a unit, Java or Kotlin.
pub(crate) struct PrintedOutput {
    pub text: String,
    pub source_map: SourceMap,
    pub nav: Option<NavSpans>,
    pub local_nav: Option<Vec<LocalNavSpan>>,
    pub path: String,
    pub too_deep: Vec<MemberKey>,
    pub obscured: Vec<String>,
    pub no_form: Vec<(MemberKey, Box<str>)>,
    pub kotlin: Option<KotlinUnitOutput>,
}

/// What finishing a unit produced.
pub(crate) struct Finished {
    pub ast: UnitAst,
    pub output: PrintedOutput,
    /// The rounds it took.
    pub rounds: FinishRounds,
    /// The passes that changed each method, from the last round.
    pub passes: BTreeMap<MethodId, Vec<&'static str>>,
    /// The classes printed through a class-level fallback, with its kind and order source.
    pub class_fallbacks: BTreeMap<ClassId, classlevel::ClassFallback>,
    /// The verifier's verdicts on the unit as it prints (`docs/VERIFY.md` §7): `None` when
    /// the mode is `Off`.
    pub verify: Option<UnitVerdicts>,
}

/// One method's failure in a round.
struct Failure {
    method: MethodId,
    reason: String,
    /// What a `verify` or `types` check found, for the report.
    detail: Option<String>,
    to_bytecode: bool,
    /// The method is a constructor whose body does not start with its constructor call
    /// (`dexrs_ast::BodyErrorKind::MissingCtorCall`, or `EarlyConstruction` of a prologue
    /// Java 25 cannot write either): statements the constructor-prologue
    /// row, a class pass, may move once the body is rebuilt.
    missing_ctor_call: bool,
}

impl Failure {
    /// A failure without a detail.
    fn new(method: MethodId, reason: impl Into<String>, to_bytecode: bool) -> Self {
        Self {
            method,
            reason: reason.into(),
            detail: None,
            to_bytecode,
            missing_ctor_call: false,
        }
    }
}

/// What the last whole-unit idiom run left, for the rounds after it: the unit after the
/// fixpoint and legalise, before the class-level fallbacks, hiding and placement, and the
/// passes that changed each method.
struct Base {
    ast: UnitAst,
    report: FixpointReport,
}

/// The class pass whose rewrite of a body depends on that body alone (a leading `super()`
/// marked implicit) and which an incremental round therefore runs on the rebuilt bodies.
const BODY_CLASS_PASS: &str = "constructors";

/// The pass lists of a unit's rounds, the plugin passes of the run's hooks merged in
/// (`docs/PLUGINS.md` §4.2): the whole-unit list, the passes an incremental round runs on
/// rebuilt bodies, the names of the class passes whose changes to a method make its
/// rebuild a whole-unit round, and the legalise pass. There is one set per target
/// (`docs/KOTLIN.md` §3.2): a Kotlin unit gets the Kotlin set, every other unit the Java
/// set, so no `COMMON` pass reads the unit's language.
pub(crate) struct PassSets {
    /// Java: `pass_list(Java)` with every plugin pass whose targets list Java: `COMMON`'s
    /// rows, then the passes no table row names (those plugin passes among them) in name
    /// order, then `JAVA`'s rows, as `dexrs_idioms`'s list orders a pass it does not know.
    /// Kotlin: [`crate::kotlin_passes`]'s list.
    pub(crate) whole: Vec<&'static dyn Pass>,
    /// `COMMON`'s expression and statement passes and [`BODY_CLASS_PASS`], in table order,
    /// then the plugin passes of scope `Body` in name order (and, under Kotlin, the
    /// `Body`-scoped `KOTLIN` rows).
    pub(crate) bodies: Vec<&'static dyn Pass>,
    /// The names of the other class-structure passes, and of the plugin passes of scope
    /// `Class` (and, under Kotlin, of the `Class`-scoped `KOTLIN` rows).
    pub(crate) class: BTreeSet<&'static str>,
    /// The legalise pass: `None` for Java's (`run_legalise`), Kotlin legalise for a Kotlin
    /// unit (`run_legalise_with`, `docs/KOTLIN.md` §3.2).
    pub(crate) legalise: Option<&'static dyn Pass>,
}

impl PassSets {
    /// The pass sets of a run with `hooks` for a unit printed in `target` and, when `tidy`
    /// is set, the tidy passes of `docs/DECOMPILE.md` §8.1 after every other pass of a
    /// round, in the whole-unit list and in the incremental one (each of them rewrites
    /// bodies only).
    pub(crate) fn new(hooks: &Hooks<'_>, tidy: bool, target: IdiomTarget) -> Self {
        if target == IdiomTarget::Kotlin {
            return crate::kotlin_passes::sets(hooks, tidy);
        }
        let mut class: BTreeSet<&'static str> = dexrs_idioms::class::passes()
            .iter()
            .map(|p| p.name())
            .filter(|n| *n != BODY_CLASS_PASS)
            .collect();
        let expr: BTreeSet<&'static str> = dexrs_idioms::expr::passes()
            .iter()
            .map(|p| p.name())
            .collect();
        let plugin = plugin_passes(hooks, IdiomTarget::Java);
        let mut bodies: Vec<&'static dyn Pass> = common_passes()
            .into_iter()
            .filter(|p| expr.contains(p.name()) || p.name() == BODY_CLASS_PASS)
            .collect();
        for &(p, scope) in &plugin {
            match scope {
                PassScope::Body => bodies.push(p),
                PassScope::Class => {
                    class.insert(p.name());
                }
            }
        }
        // The whole list: COMMON's known rows, then every pass no row names, by name.
        let common = common_passes();
        let (mut whole, mut unknown): (Vec<&'static dyn Pass>, Vec<&'static dyn Pass>) = common
            .into_iter()
            .partition(|p| COMMON_ORDER.contains(&p.name()));
        unknown.extend(plugin.iter().map(|&(p, _)| p));
        unknown.sort_by(|a, b| a.name().cmp(b.name()));
        whole.extend(unknown);
        whole.extend(target_passes(IdiomTarget::Java));
        let tidy =
            dexrs_idioms::tidy::passes_for(&dexrs_idioms::tidy::IdiomOptions::with_tidy(tidy));
        whole.extend(tidy.iter().copied());
        bodies.extend(tidy);
        Self {
            whole,
            bodies,
            class,
            legalise: None,
        }
    }

    /// Runs the set's legalise over `ast` (`run_legalise` for Java, `run_legalise_with`
    /// with Kotlin legalise for Kotlin).
    pub(crate) fn run_legalise(
        &self,
        ast: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> FixpointReport {
        match self.legalise {
            Some(pass) => run_legalise_with(ast, facts, pass, fuel),
            None => run_legalise(ast, facts, fuel),
        }
    }
}

/// The plugin passes of `hooks` whose [`Pass::targets`] list `target`, in name order
/// (`docs/KOTLIN.md` §7).
pub(crate) fn plugin_passes(
    hooks: &Hooks<'_>,
    target: IdiomTarget,
) -> Vec<(&'static dyn Pass, PassScope)> {
    let mut plugin: Vec<(&'static dyn Pass, PassScope)> = hooks
        .passes
        .iter()
        .copied()
        .filter(|(p, _)| p.targets().contains(&target))
        .collect();
    plugin.sort_by(|a, b| a.0.name().cmp(b.0.name()));
    plugin
}

/// Runs the rounds of one unit.
///
/// The first round, any round after a budget ran out, and any round whose dropped methods
/// [`rebuildable`] refuses (a class-level pass rewrote them) assembles the whole unit and
/// runs the idiom fixpoint and legalise over it. Every other
/// round is incremental (`docs/DECOMPILE.md` §10, step 1): it starts from the last whole
/// run's unit, rebuilds only the methods that dropped a tier, runs `COMMON`'s body passes
/// and legalise on those bodies alone ([`rebuild`]), and then, like every round, applies
/// the class-level fallbacks, derives hiding, places classes and checks every body.
pub(crate) fn run(
    cx: &mut Cx<'_, '_>,
    states: &mut [MethodState],
    budgets_hit: &mut BTreeSet<&'static str>,
) -> Finished {
    let sets = PassSets::new(cx.hooks, cx.opts.tidy, cx.target);
    let mut rounds = FinishRounds::default();
    let mut base: Option<Base> = None;
    // Why the enums pass left each enum alone, from the first round that said.
    let mut enum_refusals: BTreeMap<ClassId, String> = BTreeMap::new();
    // The methods the last round dropped, and whether a budget dropped them.
    let mut dropped: BTreeSet<MethodId> = BTreeSet::new();
    // The constructors among them that dropped for a missing constructor call to a tier
    // that still has a body (tier 2).
    let mut missing_call: BTreeSet<MethodId> = BTreeSet::new();
    let mut budget_drop = false;
    // The classes whose captures a round dropped without finding them a place that has the
    // captured variables in scope: they keep them.
    let mut explicit: BTreeSet<ClassId> = BTreeSet::new();
    let mut round = 0;
    loop {
        round += 1;
        let round_start = Instant::now();
        // What this round spends on single methods.
        let mut own: BTreeMap<MethodId, Duration> = BTreeMap::new();
        let strict = round > MAX_ROUNDS;
        let last = round > MAX_ROUNDS + FINAL_ROUNDS;
        for f in &mut cx.facts {
            if let Ok(i) = states.binary_search_by_key(&f.method, |s| s.id) {
                if let Some(st) = states.get(i) {
                    f.tier = st.tier;
                }
            }
        }
        let lift_budget = cx.opts.budgets.lift;
        let program = cx.program;
        let irs = cx.irs;
        // `ir_of` (`docs/PLUGINS.md` §3.3): a method the IR stage cleaned is its cleaned IR;
        // a JVM helper failure is kept in `irs` and reads as a failed lift.
        let lift_other = move |m: MethodId| {
            irs.ir(program, m, &mut Fuel::new(lift_budget))
                .map(std::borrow::Cow::into_owned)
        };
        let facts = UnitFacts {
            program: cx.program,
            plan: cx.plan,
            sigs: &cx.sigs,
            methods: &cx.facts,
            lift_other: &lift_other,
            unit: cx.unit,
        };
        let mut failures: Vec<Failure> = Vec::new();
        let incremental = !budget_drop
            && base.as_ref().is_some_and(|b| {
                rebuildable(states, b, &dropped, &missing_call, &sets)
                    && !(cx.target == IdiomTarget::Kotlin
                        && drops_read_synthetic_static(cx.program, b, &dropped))
            });
        let (mut ast, mut report) = if let (true, Some(b)) = (incremental, base.as_mut()) {
            rounds.incremental = rounds.incremental.saturating_add(1);
            let start = Instant::now();
            let (ast, report) = rebuild(cx, &facts, states, b, &dropped, &sets);
            // The rebuilt bodies' passes are their own work, shared among them by size.
            let w: BTreeMap<MethodId, u64> = weights(states, &ast)
                .into_iter()
                .filter(|(m, _)| dropped.contains(m))
                .collect();
            let mut part: Vec<MethodState> = states
                .iter()
                .filter(|st| dropped.contains(&st.id))
                .map(|st| MethodState {
                    shared: Duration::ZERO,
                    ..st.clone()
                })
                .collect();
            apportion(&mut part, &w, start.elapsed());
            for st in part {
                *own.entry(st.id).or_default() += st.shared;
            }
            if report.budget_exhausted {
                budgets_hit.insert("idioms");
                for &m in &dropped {
                    if state(states, m).is_some_and(|s| s.has_code && s.tier <= Tier::Statement) {
                        failures.push(Failure::new(m, "budget", false));
                    }
                }
            }
            (ast, report)
        } else {
            rounds.whole = rounds.whole.saturating_add(1);
            let (ast, report) = whole(
                cx,
                &facts,
                states,
                &sets,
                &explicit,
                budgets_hit,
                &mut failures,
            );
            base = (!report.budget_exhausted).then(|| Base {
                ast: ast.clone(),
                report: report.clone(),
            });
            (ast, report)
        };
        let mut class_fallbacks = BTreeMap::new();
        let mut fallback_fuel = Fuel::new(idiom_budget(cx, &ast, 1));
        let forced = classlevel::apply(
            cx,
            &facts,
            &mut fallback_fuel,
            &mut ast,
            states,
            &mut class_fallbacks,
            &mut enum_refusals,
        );
        failures.extend(forced.into_iter().map(|(method, reason, detail)| Failure {
            detail,
            ..Failure::new(method, reason, true)
        }));
        if cx.target == IdiomTarget::Java {
            keep_values_fields(cx, &mut ast, None);
        }
        derive_hiding(cx, &mut ast, &mut failures);
        let (mut placed_local, moved) = place(cx, &mut ast);
        if moved {
            // The code of the classes just placed prints too: what it names must as well, and
            // a class that prints for it needs a place in turn.
            if derive_hiding(cx, &mut ast, &mut failures) {
                placed_local |= place(cx, &mut ast).0;
            }
        }
        if cx.target == IdiomTarget::Java && !last {
            let known = explicit.len();
            explicit.extend(captures_out_of_scope(&ast));
            if explicit.len() > known && round <= MAX_ROUNDS {
                // Another whole round, in which those classes keep their captures.
                base = None;
                dropped.clear();
                missing_call.clear();
                budget_drop = false;
                account(states, &ast, round_start.elapsed(), &own);
                continue;
            }
        }
        let erased_vars = cx.target == IdiomTarget::Java && erase_out_of_scope_vars(cx, &mut ast);
        // Legalise ran before `place()` inside `whole()`/`rebuild()`, so classes that
        // `place()` inserted into method bodies (`Stmt::LocalClass`) were not yet in lexical
        // scope (`enclosing_owns`), and member classes whose out-of-scope type variables were
        // just erased may now need adjusted casts. Run legalise again only when either
        // happened.
        if (placed_local || erased_vars) && cx.target == IdiomTarget::Java {
            let budget = idiom_budget(cx, &ast, 1);
            let legal = sets.run_legalise(&mut ast, &facts, &mut Fuel::new(budget));
            if legal.budget_exhausted {
                budgets_hit.insert("legalise");
                for st in states.iter() {
                    if st.has_code && st.tier <= Tier::Statement {
                        failures.push(Failure::new(st.id, "budget", false));
                    }
                }
            }
            report.absorb(legal);
        }
        failures.extend(named_outside_placed(cx, &ast, states));
        renamed_constants(cx, &mut ast);
        identity_hashes(cx, &mut ast);
        // The class-initialisation helper of what printed code calls it (STRUCTURE §2
        // step 5), declared or removed again in every round.
        failures.extend(
            crate::init_helper::declare(cx.program.symbols(), &mut ast)
                .into_iter()
                .map(|m| Failure::new(m, crate::init_helper::UNDECLARABLE, false)),
        );
        if cx.target == IdiomTarget::Kotlin {
            annotate_init_helper_kotlin(&mut ast);
        } else {
            let program = cx.program;
            crate::definite::relax(program, &mut ast, &|f| {
                program.field_writes(f).any(|site| {
                    program
                        .method_def(site.method)
                        .is_some_and(|(c, _)| cx.plan.unit_of(c.id) != Some(cx.unit))
                })
            });
        }
        if failures.is_empty() || last {
            failures.extend(check(cx, &facts, &ast, &mut own));
            // Kotlin has no checked exceptions (`docs/KOTLIN.md` §3.3).
            if cx.target == IdiomTarget::Java {
                failures.extend(static_init_exceptions(cx, &ast));
            }
        }
        if last {
            // Whatever still fails stays as it is: every method that could drop did.
            let verify = crate::verifier::settle(cx, &mut ast, &report.changed, None);
            before_print(cx, &mut ast);
            let output = print(cx, &ast);
            account(states, &ast, round_start.elapsed(), &own);
            return Finished {
                ast,
                output,
                rounds,
                passes: report.changed,
                class_fallbacks,
                verify,
            };
        }
        // `Enforce` (`docs/VERIFY.md` §7): the verifier runs over the unit as this round
        // prints it, and a rejected method drops one tier like any failed check.
        let mut enforced: Option<UnitVerdicts> = None;
        if failures.is_empty() && cx.verify == VerifyMode::Enforce {
            let v = crate::verifier::run(cx, &ast, &report.changed);
            failures.extend(
                crate::verifier::rejections(&v).map(|(m, reason)| Failure::new(m, reason, false)),
            );
            enforced = Some(v);
        }
        let mut printed: Option<PrintedOutput> = None;
        if failures.is_empty() {
            let verify = crate::verifier::settle(cx, &mut ast, &report.changed, enforced.take());
            before_print(cx, &mut ast);
            let output = print(cx, &ast);
            let deep: Vec<MethodId> = output
                .too_deep
                .iter()
                .filter_map(|k| match k {
                    MemberKey::Method(m) => Some(*m),
                    _ => None,
                })
                .filter(|m| state(states, *m).is_some_and(|s| s.tier < Tier::Bytecode))
                .collect();
            let no_form: Vec<(MethodId, String)> = output
                .no_form
                .iter()
                .filter_map(|(k, why)| match k {
                    MemberKey::Method(m) => Some((*m, why.to_string())),
                    _ => None,
                })
                .filter(|(m, _)| state(states, *m).is_some_and(|s| s.tier < Tier::Bytecode))
                .collect();
            if deep.is_empty() && no_form.is_empty() {
                account(states, &ast, round_start.elapsed(), &own);
                return Finished {
                    ast,
                    output,
                    rounds,
                    passes: report.changed,
                    class_fallbacks,
                    verify,
                };
            }
            enforced = verify;
            failures.extend(
                deep.into_iter()
                    .map(|m| Failure::new(m, "structure: too deep", false)),
            );
            failures.extend(
                no_form
                    .into_iter()
                    .map(|(m, why)| Failure::new(m, why, false)),
            );
            printed = Some(output);
        }
        dropped.clear();
        missing_call.clear();
        budget_drop = false;
        let mut done: BTreeSet<MethodId> = BTreeSet::new();
        for f in failures {
            if !done.insert(f.method) {
                continue;
            }
            // Past the ordinary rounds a failing method goes straight to the bytecode tier.
            let to_bytecode = f.to_bytecode || strict;
            let start = Instant::now();
            let budget = f.reason == "budget";
            let missing = f.missing_ctor_call;
            if drop_tier(cx, states, f.method, f.reason, f.detail, to_bytecode) {
                dropped.insert(f.method);
                if missing && state(states, f.method).is_some_and(|s| s.tier <= Tier::Statement) {
                    missing_call.insert(f.method);
                }
                budget_drop |= budget;
            }
            *own.entry(f.method).or_default() += start.elapsed();
        }
        if dropped.is_empty() {
            // Nothing could drop further: another round would assemble the same unit, so it
            // prints as it is.
            let (output, verify) = if let Some(output) = printed {
                (output, enforced)
            } else {
                let verify = crate::verifier::settle(cx, &mut ast, &report.changed, None);
                before_print(cx, &mut ast);
                (print(cx, &ast), verify)
            };
            account(states, &ast, round_start.elapsed(), &own);
            return Finished {
                ast,
                output,
                rounds,
                passes: report.changed,
                class_fallbacks,
                verify,
            };
        }
        account(states, &ast, round_start.elapsed(), &own);
    }
}

/// A whole-unit round's assembly and idioms: the unit built from every method's current
/// tier, the idiom fixpoint, then legalise. A fixpoint that runs out of fuel drops the
/// methods it was rewriting one tier (every body of the unit when it changed none yet; only
/// the largest when it holds more than half of their code, so the others may fit next round);
/// a legalise run that does drops every body at tier 1 or 2, since which ones it reached
/// is not known. The classes of `explicit` keep their captures.
fn whole(
    cx: &Cx<'_, '_>,
    facts: &UnitFacts<'_>,
    states: &[MethodState],
    sets: &PassSets,
    explicit: &BTreeSet<ClassId>,
    budgets_hit: &mut BTreeSet<&'static str>,
    failures: &mut Vec<Failure>,
) -> (UnitAst, FixpointReport) {
    let mut ast = crate::skeleton::build(cx, states);
    if !explicit.is_empty() {
        for c in &mut ast.classes {
            if explicit.contains(&c.id) {
                dexrs_idioms::class::keep_captures(c);
            }
        }
    }
    let budget = idiom_budget(cx, &ast, sets.whole.len());
    let (mut report, legal) = run_fixpoint_and_legalise(
        &mut ast,
        facts,
        &sets.whole,
        sets.legalise,
        &mut Fuel::new(budget),
        &mut Fuel::new(budget),
        true,
    );
    if report.budget_exhausted {
        budgets_hit.insert("idioms");
        let changed: Vec<MethodId> = if report.changed.is_empty() {
            states.iter().map(|s| s.id).collect()
        } else {
            // One method holding more than half of the rewritten code (a merged dispatcher
            // the size of the rest together) drops alone first, so the next round can fit
            // the others in the budget.
            let all: Vec<MethodId> = report.changed.keys().copied().collect();
            let w = weights(states, &ast);
            let size = |m: MethodId| w.get(&m).copied().unwrap_or(0);
            let total: u64 = all.iter().map(|&m| size(m)).sum();
            match all
                .iter()
                .copied()
                .max_by_key(|&m| (size(m), std::cmp::Reverse(m)))
            {
                Some(big) if all.len() > 1 && size(big).saturating_mul(2) > total => vec![big],
                _ => all,
            }
        };
        for m in changed {
            if state(states, m).is_some_and(|s| s.has_code && s.tier <= Tier::Statement) {
                failures.push(Failure::new(m, "budget", false));
            }
        }
    }
    if legal.budget_exhausted {
        budgets_hit.insert("legalise");
        for st in states {
            if st.has_code && st.tier <= Tier::Statement {
                failures.push(Failure::new(st.id, "budget", false));
            }
        }
    }
    report.absorb(legal);
    (ast, report)
}

/// Baseline pass count that `Budgets::idioms_per_node` (default 400) was sized for:
/// Java's 44 passes across `MAX_ROUNDS = 8` (44 * 8 = 352 <= 400).
const JAVA_PASS_BASELINE: u64 = 44;

/// Computes the per-node idiom budget for a fixpoint over `pass_count` passes.
fn scaled_per_node(idioms_per_node: u64, pass_count: usize) -> u64 {
    let count = pass_count as u64;
    if count <= JAVA_PASS_BASELINE {
        idioms_per_node
    } else {
        idioms_per_node
            .saturating_mul(count)
            .saturating_add(JAVA_PASS_BASELINE - 1)
            / JAVA_PASS_BASELINE
    }
}

/// The idiom budget of a run over `ast`: the base plus the per-node budget (scaled when more
/// passes than Java's baseline are registered, e.g. Kotlin's 127 passes) for every statement
/// and expression of its bodies and initialisers.
fn idiom_budget(cx: &Cx<'_, '_>, ast: &UnitAst, pass_count: usize) -> u64 {
    let b = &cx.opts.budgets;
    let per_node = scaled_per_node(b.idioms_per_node, pass_count);
    b.idioms
        .saturating_add(per_node.saturating_mul(unit_size(ast)))
}

/// Whether the methods `dropped` can be rebuilt incrementally on `base`: each is printed in
/// `base` (neither it nor its class hidden), and either no class-structure pass changed it
/// there (for a constructor or static initialiser: none of its class's), or it is a method
/// other than a constructor or static initialiser that dropped to a stub (tier 3 or 4) and
/// whose body in `base` placed no class. A class pass's
/// rewrite of a body depends on that body (creation sites folded, calls redirected, reads
/// of an enclosing instance) and a rebuilt body would lose it, so those passes are undone
/// by a whole-unit round instead (`docs/DECOMPILE.md` §10, step 1). A stub refers to
/// nothing, so it needs no such rewrite; only a class the old body placed (an anonymous
/// class at its creation site, a local class), whose code reads that body's variables,
/// would be left without its place.
///
/// A constructor in `missing_call` (it dropped to the statement tier because its body does
/// not start with its constructor call) is never rebuilt alone: only the
/// constructor-prologue row, a class pass the incremental rebuild does not run, gives such a
/// body its call, and the rebuilt body has a new shape the row may accept where it declined
/// the old one (a `this(..)` whose arguments the statement tier computes in groups it can
/// move into helpers). Left to the incremental rebuild it would drop on to the listing tier
/// whenever no class pass had happened to change another initialiser of its class. A stub
/// (tier 3 or 4) needs no class pass and is rebuilt alone as before.
/// Whether a method in `dropped` reads a static synthetic field the last whole run printed
/// (Kotlin's `$$delegatedProperties`): a class-level row hides such a field (and its
/// `<clinit>` store) once no printed code reads it, which only a whole round can see, so a
/// Kotlin unit is rebuilt as a whole then (`docs/KOTLIN.md` §4.12 cleanup).
fn drops_read_synthetic_static(
    program: &dexrs_model::Program<'_>,
    base: &Base,
    dropped: &BTreeSet<MethodId>,
) -> bool {
    base.ast.classes.iter().any(|c| {
        c.fields().any(|f| {
            f.hidden.is_none()
                && f.access.is_static()
                && f.access.is_synthetic()
                && program
                    .field_reads(f.id)
                    .any(|s| dropped.contains(&s.method))
        })
    })
}

fn rebuildable(
    states: &[MethodState],
    base: &Base,
    dropped: &BTreeSet<MethodId>,
    missing_call: &BTreeSet<MethodId>,
    sets: &PassSets,
) -> bool {
    if dropped.is_empty() {
        return false;
    }
    let blocking = |m: MethodId| {
        base.report
            .changed
            .get(&m)
            .is_some_and(|passes| passes.iter().any(|p| sets.class.contains(p)))
    };
    let printed: BTreeMap<MethodId, (&dexrs_ast::MethodAst, bool)> = base
        .ast
        .classes
        .iter()
        .flat_map(|c| {
            let class_hidden = c.hidden.is_some();
            c.methods()
                .map(move |m| (m.id, (m, class_hidden || m.hidden.is_some())))
        })
        .collect();
    // The classes some of whose constructors or static initialiser a class pass changed:
    // its decision (stores moved into field initialisers, parameters dropped) took every
    // one of them into account.
    let initialisers_changed: BTreeSet<ClassId> = base
        .ast
        .classes
        .iter()
        .filter(|c| {
            c.methods().any(|m| {
                matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit) && blocking(m.id)
            })
        })
        .map(|c| c.id)
        .collect();
    dropped.iter().all(|m| {
        let Some(st) = state(states, *m) else {
            return false;
        };
        let Some(&(old, false)) = printed.get(m) else {
            return false;
        };
        match st.kind {
            MethodKind::Instance | MethodKind::Static => {
                !blocking(*m) || (st.tier >= Tier::Listing && !places_class(old))
            }
            // A constructor's or static initialiser's declaration and statements are what
            // the class-level passes rewrite (parameters dropped, stores moved), deciding
            // from all of a class's: one is rebuilt alone only when they left every one of
            // its class's alone.
            MethodKind::Constructor | MethodKind::StaticInit => {
                !initialisers_changed.contains(&st.class) && !missing_call.contains(m)
            }
        }
    })
}

/// Whether the body of `m` holds a class: an anonymous class at a creation site or a local
/// class declaration (also when a walk too deep to complete cannot tell).
fn places_class(m: &dexrs_ast::MethodAst) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr(&m.body.stmts, &mut |e| {
        if matches!(e.kind, ExprKind::New { body: Some(_), .. }) {
            hit = true;
        }
    });
    walk::for_each_stmt(&m.body.stmts, &mut |s| {
        if matches!(s, Stmt::LocalClass(_)) {
            hit = true;
        }
    });
    hit || w.truncated
}

/// An incremental round's assembly and idioms (`docs/DECOMPILE.md` §10, step 1): `base`'s
/// unit with the methods `rebuilt` built again at their new tiers, their bodies run
/// through `passes` (`COMMON`'s body passes) to a fixpoint and then legalise. Only those
/// bodies are visible to the passes: every other body, initialiser and enum constant's
/// arguments is set aside during the run and put back after it, and every class's and
/// member's `hidden` is restored, so that what the passes decide from the code they see
/// stays inside the rebuilt bodies. A method a pass synthesises for them is kept. `base`
/// becomes the result, and its report takes the rebuilt methods' changes.
fn rebuild(
    cx: &Cx<'_, '_>,
    facts: &UnitFacts<'_>,
    states: &[MethodState],
    base: &mut Base,
    rebuilt: &BTreeSet<MethodId>,
    sets: &PassSets,
) -> (UnitAst, FixpointReport) {
    let mut ast = base.ast.clone();
    drop_orphan_synths(&mut ast, rebuilt);
    let method_loc: Option<HashMap<MethodId, (usize, usize)>> = if rebuilt.len() >= 2 {
        let mut map = HashMap::new();
        for (ci, c) in ast.classes.iter().enumerate() {
            for (mi, member) in c.members.iter().enumerate() {
                if let MemberAst::Method(x) = member {
                    map.entry(x.id).or_insert((ci, mi));
                }
            }
        }
        Some(map)
    } else {
        None
    };
    for &m in rebuilt {
        let fresh = state(states, m).and_then(|st| crate::skeleton::method(cx, st));
        let slot = if let Some(loc) = method_loc.as_ref() {
            loc.get(&m)
                .and_then(|&(ci, mi)| ast.classes.get_mut(ci)?.members.get_mut(mi))
                .and_then(|member| match member {
                    MemberAst::Method(x) => Some(x),
                    _ => None,
                })
        } else {
            ast.method_mut(m)
        };
        if let (Some(mut fresh), Some(slot)) = (fresh, slot) {
            if cx.target == IdiomTarget::Kotlin {
                if let Some(mut kf) = slot.kotlin.take() {
                    let off = usize::from(kf.receiver.is_some());
                    if kf.receiver.is_some() {
                        kf.receiver_local = fresh.params.first().map(|p| p.local);
                    }
                    if fresh.params.len() == off + kf.params.len() {
                        for (i, kp) in kf.params.iter_mut().enumerate() {
                            if let Some(fp) = fresh.params.get(off + i) {
                                kp.local = fp.local;
                                if let Some(ld) = fresh.body.local_mut(fp.local) {
                                    if ld.kotlin.is_none() && !kp.vararg {
                                        ld.kotlin = Some(KLocal {
                                            ty: kp.ty.clone(),
                                            null: kp.ty.null(),
                                            explicit_type: false,
                                        });
                                    }
                                }
                            }
                        }
                        fresh.kotlin = Some(kf);
                    }
                }
            }
            *slot = fresh;
        }
    }
    let aside = SetAside::take(&mut ast, rebuilt);
    let budget = idiom_budget(cx, &ast, sets.bodies.len());
    let mut fuel = Fuel::new(budget);
    let (mut report, legal) = run_fixpoint_and_legalise(
        &mut ast,
        facts,
        &sets.bodies,
        sets.legalise,
        &mut fuel,
        &mut Fuel::new(budget),
        false,
    );
    if !report.budget_exhausted {
        report.absorb(legal);
    }
    aside.restore(&mut ast);
    let mut merged = base.report.clone();
    for m in rebuilt {
        merged.changed.remove(m);
    }
    for (m, p) in &report.changed {
        if rebuilt.contains(m) {
            merged.changed.insert(*m, p.clone());
        }
    }
    merged.budget_exhausted = report.budget_exhausted;
    base.ast = ast.clone();
    base.report = merged.clone();
    (ast, merged)
}

/// Removes from `ast` the methods a pass synthesised for the old bodies of `rebuilt` (the
/// synthesised method's cause) that no other code of the unit calls: they go with those
/// bodies, and the passes over the rebuilt bodies add them again if they still need them.
/// One that other code calls, or that a walk too deep to complete might call, stays.
fn drop_orphan_synths(ast: &mut UnitAst, rebuilt: &BTreeSet<MethodId>) {
    let caused = |s: &dexrs_ast::SynthMethodAst| matches!(s.cause, MemberKey::Method(m) if rebuilt.contains(&m));
    let any = ast.classes.iter().any(|c| c.synth_methods().any(&caused));
    if !any {
        return;
    }
    let mut called: BTreeSet<(dexrs_model::TypeId, Box<str>)> = BTreeSet::new();
    let mut truncated = false;
    let mut note = |e: &dexrs_ast::Expr| {
        if let ExprKind::SynthCall { class, name, .. } = &e.kind {
            called.insert((*class, name.clone()));
        }
    };
    for c in &ast.classes {
        for k in c.enum_constants_in_order() {
            for a in k.args() {
                truncated |= walk::for_each_expr_in(a, &mut note).truncated;
            }
        }
        for m in &c.members {
            let w = match m {
                MemberAst::Method(x) if rebuilt.contains(&x.id) => continue,
                MemberAst::Method(x) => walk::for_each_expr(&x.body.stmts, &mut note),
                MemberAst::Synth(x) => walk::for_each_expr(&x.body.stmts, &mut note),
                MemberAst::Field(f) => match &f.init {
                    Some(init) => walk::for_each_expr_in(init, &mut note),
                    None => continue,
                },
                MemberAst::Class(_) => continue,
            };
            truncated |= w.truncated;
        }
    }
    if truncated {
        return;
    }
    for c in &mut ast.classes {
        let ty = c.ty;
        c.members.retain(|m| match m {
            MemberAst::Synth(s) => !caused(s) || called.contains(&(ty, s.name.clone())),
            _ => true,
        });
    }
}

/// What an incremental round sets aside while the passes run on the rebuilt bodies: the
/// statements of every other method and of every synthesised method, the field
/// initialisers, the enum constants' arguments, and every `hidden`.
struct SetAside {
    methods: BTreeMap<MethodId, Vec<Stmt>>,
    synths: BTreeMap<(ClassId, Box<str>, usize), Vec<Stmt>>,
    inits: BTreeMap<FieldId, dexrs_ast::Expr>,
    constants: BTreeMap<(ClassId, FieldId), Vec<dexrs_ast::Expr>>,
    hidden: BTreeMap<MemberOrClass, Option<HiddenReason>>,
}

/// A class or member, by id, for [`SetAside::hidden`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum MemberOrClass {
    Class(ClassId),
    Method(MethodId),
    Field(FieldId),
}

impl SetAside {
    /// Takes everything but the bodies of `keep` out of `ast`.
    fn take(ast: &mut UnitAst, keep: &BTreeSet<MethodId>) -> Self {
        let mut out = Self {
            methods: BTreeMap::new(),
            synths: BTreeMap::new(),
            inits: BTreeMap::new(),
            constants: BTreeMap::new(),
            hidden: BTreeMap::new(),
        };
        for c in &mut ast.classes {
            out.hidden
                .insert(MemberOrClass::Class(c.id), c.hidden.clone());
            for k in &mut c.enum_constants {
                out.constants
                    .insert((c.id, k.field), std::mem::take(&mut k.args));
            }
            for m in &mut c.members {
                match m {
                    MemberAst::Method(x) => {
                        out.hidden
                            .insert(MemberOrClass::Method(x.id), x.hidden.clone());
                        if !keep.contains(&x.id) {
                            out.methods.insert(x.id, std::mem::take(&mut x.body.stmts));
                        }
                    }
                    MemberAst::Synth(x) => {
                        out.synths.insert(
                            (c.id, x.name.clone(), x.params.len()),
                            std::mem::take(&mut x.body.stmts),
                        );
                    }
                    MemberAst::Field(f) => {
                        out.hidden
                            .insert(MemberOrClass::Field(f.id), f.hidden.clone());
                        if let Some(init) = f.init.take() {
                            out.inits.insert(f.id, init);
                        }
                    }
                    MemberAst::Class(_) => {}
                }
            }
        }
        out
    }

    /// Puts everything back into `ast`.
    fn restore(mut self, ast: &mut UnitAst) {
        for c in &mut ast.classes {
            if let Some(h) = self.hidden.remove(&MemberOrClass::Class(c.id)) {
                c.hidden = h;
            }
            for k in &mut c.enum_constants {
                if let Some(args) = self.constants.remove(&(c.id, k.field)) {
                    k.args = args;
                }
            }
            for m in &mut c.members {
                match m {
                    MemberAst::Method(x) => {
                        if let Some(h) = self.hidden.remove(&MemberOrClass::Method(x.id)) {
                            x.hidden = h;
                        }
                        if let Some(stmts) = self.methods.remove(&x.id) {
                            x.body.stmts = stmts;
                        }
                    }
                    MemberAst::Synth(x) => {
                        // A method synthesised during the run keeps its body.
                        if let Some(stmts) =
                            self.synths.remove(&(c.id, x.name.clone(), x.params.len()))
                        {
                            x.body.stmts = stmts;
                        }
                    }
                    MemberAst::Field(f) => {
                        if let Some(h) = self.hidden.remove(&MemberOrClass::Field(f.id)) {
                            f.hidden = h;
                        }
                        if let Some(init) = self.inits.remove(&f.id) {
                            f.init = Some(init);
                        }
                    }
                    MemberAst::Class(_) => {}
                }
            }
        }
    }
}

/// The state of method `m` (`states` is sorted by id).
fn state(states: &[MethodState], m: MethodId) -> Option<&MethodState> {
    let i = states.binary_search_by_key(&m, |s| s.id).ok()?;
    states.get(i)
}

/// The weight of each method with code in the unit's work: one plus the statements and
/// expressions of its body as `ast` prints it.
pub(crate) fn weights(states: &[MethodState], ast: &UnitAst) -> BTreeMap<MethodId, u64> {
    let mut out: BTreeMap<MethodId, u64> = states
        .iter()
        .filter(|s| s.has_code)
        .map(|s| (s.id, 1))
        .collect();
    for c in &ast.classes {
        for m in c.methods() {
            if let Some(w) = out.get_mut(&m.id) {
                *w = w.saturating_add(walk::node_count(&m.body.stmts) as u64);
            }
        }
    }
    out
}

/// Shares `time` out among the methods of `weights` in proportion to their weights.
pub(crate) fn apportion(
    states: &mut [MethodState],
    weights: &BTreeMap<MethodId, u64>,
    time: Duration,
) {
    let total: u128 = weights.values().map(|&w| u128::from(w)).sum();
    if total == 0 {
        return;
    }
    for st in states.iter_mut() {
        let Some(&w) = weights.get(&st.id) else {
            continue;
        };
        let nanos = time.as_nanos().saturating_mul(u128::from(w)) / total;
        st.shared += Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
    }
}

/// Books a round of `elapsed`: each method's own part (`own`) to its time, the rest
/// shared out by the weights of the round's `ast`.
fn account(
    states: &mut [MethodState],
    ast: &UnitAst,
    elapsed: Duration,
    own: &BTreeMap<MethodId, Duration>,
) {
    let mut spent = Duration::ZERO;
    for (m, &t) in own {
        if let Ok(i) = states.binary_search_by_key(m, |s| s.id) {
            if let Some(st) = states.get_mut(i) {
                st.time += t;
                spent += t;
            }
        }
    }
    let w = weights(states, ast);
    apportion(states, &w, elapsed.saturating_sub(spent));
}

/// Drops method `m` one tier (or to the bytecode tier); whether its tier changed.
fn drop_tier(
    cx: &Cx<'_, '_>,
    states: &mut [MethodState],
    m: MethodId,
    reason: String,
    detail: Option<String>,
    to_bytecode: bool,
) -> bool {
    let Ok(i) = states.binary_search_by_key(&m, |s| s.id) else {
        return false;
    };
    let Some(st) = states.get_mut(i) else {
        return false;
    };
    if !st.has_code || st.tier == Tier::Bytecode {
        return false;
    }
    st.note(reason, detail);
    if to_bytecode {
        st.tier = Tier::Bytecode;
        st.structured = None;
        return true;
    }
    match st.tier {
        Tier::Expression => match restructure(cx, m) {
            Ok(s) => {
                st.tier = Tier::Statement;
                st.structured = Some(s);
            }
            Err(r) => {
                st.note(r, None);
                st.tier = if cx.facts_ir(m).is_some() {
                    Tier::Listing
                } else {
                    Tier::Bytecode
                };
                st.structured = None;
            }
        },
        Tier::Statement => {
            st.tier = if cx.facts_ir(m).is_some() {
                Tier::Listing
            } else {
                Tier::Bytecode
            };
            st.structured = None;
        }
        Tier::Listing | Tier::Bytecode => {
            st.tier = Tier::Bytecode;
            st.structured = None;
        }
    }
    true
}

/// The statements and expressions of the unit's bodies and initialisers.
fn unit_size(ast: &UnitAst) -> u64 {
    let mut n = 0u64;
    for c in &ast.classes {
        for m in &c.members {
            let k = match m {
                MemberAst::Method(x) => walk::node_count(&x.body.stmts),
                MemberAst::Synth(x) => walk::node_count(&x.body.stmts),
                MemberAst::Field(f) => f
                    .init
                    .as_ref()
                    .map_or(0, |e| walk::for_each_expr_in(e, &mut |_| {}).nodes),
                MemberAst::Class(_) => 0,
            };
            n = n.saturating_add(k as u64);
        }
    }
    n
}

/// Asks the run's local name provider (`docs/PLUGINS.md` §4.3), immediately before a print,
/// about every local and parameter of the unit's methods (lambda bodies inlined into them
/// included) other than a capture, whose hint is neither a program name the printer takes
/// (a Java identifier that is no restricted identifier) nor already a proposal, with the
/// plan's alias table as the view and the `ir_of` of the method whose IR defines the
/// local's values: its `origin` when set, else the method printed. A local of a field
/// initialiser or an enum constant's arguments is asked about only when its `origin` is
/// set, since nothing else says which IR its values index, and the locals of a synthesised
/// method never (it has no IR). A proposal becomes the local's hint; asking again gives the
/// same answer, and a local already holding one is not asked again.
fn propose_locals(cx: &Cx<'_, '_>, ast: &mut UnitAst) {
    if let Some(ur) = cx.opts.user_renames.as_deref().filter(|u| !u.is_empty()) {
        apply_user_renames_to_unit(cx, ast, ur);
    }
    let Some(provider) = cx.hooks.locals else {
        return;
    };
    let names = crate::plan::aliases::TableNames::new(cx.plan.aliases(), cx.program.symbols());
    let kotlin = cx.target == IdiomTarget::Kotlin;
    let mut others: BTreeMap<MethodId, Option<MethodIr>> = BTreeMap::new();
    let mut ask = |own: Option<MethodId>, decl: &mut LocalDecl| {
        if matches!(decl.role, LocalRole::Captured(_)) {
            return;
        }
        match &decl.name_hint {
            // A user rename (`NameHint::User`) or a name from `docs/KOTLIN.md` §2.4's
            // sources 2 to 6 comes before a proposal (§7): a proposal fills only what they left.
            Some(
                NameHint::User(_)
                | NameHint::Proposed(_)
                | NameHint::Metadata(_)
                | NameHint::DebugMetadata(_)
                | NameHint::Intrinsic(_)
                | NameHint::ToString(_),
            ) => return,
            Some(NameHint::Dex(h)) => {
                let taken = cx
                    .program
                    .symbols()
                    .get_string(*h)
                    .is_some_and(|n| usable_name(kotlin, n));
                if taken {
                    return;
                }
            }
            None => {}
        }
        let Some(m) = decl.origin.or(own) else {
            return;
        };
        let ir = if let Some(ir) = cx.facts_ir(m) {
            ir
        } else {
            let lifted = others.entry(m).or_insert_with(|| {
                cx.irs
                    .ir(cx.program, m, &mut Fuel::new(cx.opts.budgets.lift))
                    .map(|ir| cx.kotlin_ir(ir.into_owned()))
            });
            let Some(ir) = lifted.as_ref() else {
                return;
            };
            ir
        };
        if let Some(p) = provider.propose(cx.program, &names, ir, decl) {
            // The Kotlin namer takes a proposal only when it prints bare (`docs/KOTLIN.md`
            // §7): a Kotlin identifier and no hard keyword.
            if !kotlin || usable_name(true, &p) {
                decl.name_hint = Some(NameHint::Proposed(p));
            }
        }
    };
    for class in &mut ast.classes {
        for member in &mut class.members {
            match member {
                MemberAst::Method(m) => {
                    let id = m.id;
                    for decl in &mut m.body.locals {
                        ask(Some(id), decl);
                    }
                }
                MemberAst::Field(f) => {
                    for decl in &mut f.locals {
                        ask(None, decl);
                    }
                }
                MemberAst::Class(_) | MemberAst::Synth(_) => {}
            }
        }
        for c in &mut class.enum_constants {
            for decl in &mut c.locals {
                ask(None, decl);
            }
        }
        for (_, c) in &mut class.named_enum_constants {
            for decl in &mut c.locals {
                ask(None, decl);
            }
        }
        if let Some(kd) = &mut class.kotlin {
            for decl in &mut kd.locals {
                ask(None, decl);
            }
            for prop in &mut kd.properties {
                if let Some(body) = &mut prop.get_body {
                    let own = prop.getter;
                    for decl in &mut body.locals {
                        ask(own, decl);
                    }
                }
                if let Some(body) = &mut prop.set_body {
                    let own = prop.setter;
                    for decl in &mut body.locals {
                        ask(own, decl);
                    }
                }
            }
        }
    }
}

/// Computes the earliest bytecode definition offset of `decl`'s SSA values in `ir`.
fn local_def_at(ir: &MethodIr, decl: &LocalDecl) -> Option<CodeUnit> {
    decl.values
        .iter()
        .filter_map(|&v| {
            let inst_id = ir.value(v)?.def.inst()?;
            Some(ir.inst(inst_id)?.at)
        })
        .min()
}

/// Resolves `fid` to its declaring [`FieldId`] in `program` (returning `fid` unchanged
/// when already a declaration or unresolved).
pub(crate) fn resolve_declaring_field_id(
    program: &dexrs_model::Program<'_>,
    fid: FieldId,
) -> FieldId {
    if program.field_def(fid).is_some() {
        return fid;
    }
    match program.resolve_field(fid) {
        dexrs_model::Resolution::Defined { class, def }
        | dexrs_model::Resolution::DefinedInSuper {
            found: class, def, ..
        } => program
            .get_class_by_id(class)
            .and_then(|c| c.fields.get(def))
            .map_or(fid, |d| d.id),
        _ => fid,
    }
}

/// Clears Kotlin lambda implicit `it` flags for any local in `renamed` across `stmts`.
fn clear_klambda_it_in_stmts(stmts: &mut Vec<Stmt>, renamed: &BTreeSet<LocalId>) {
    if renamed.is_empty() {
        return;
    }
    walk::rewrite_exprs(stmts, |e| {
        if let ExprKind::KLambda(lam) = &mut e.kind {
            for p in &mut lam.params {
                if p.it && renamed.contains(&p.local) {
                    p.it = false;
                }
            }
        }
        false
    });
}

/// Clears Kotlin lambda implicit `it` flags for any local in `renamed` across `expr`.
fn clear_klambda_it_in_expr(expr: &mut Expr, renamed: &BTreeSet<LocalId>) {
    if renamed.is_empty() {
        return;
    }
    walk::rewrite_expr_tree(expr, |e| {
        if let ExprKind::KLambda(lam) = &mut e.kind {
            for p in &mut lam.params {
                if p.it && renamed.contains(&p.local) {
                    p.it = false;
                }
            }
        }
        false
    });
}

/// Whether rewriting Kotlin property `prop.name` to `new_name` is safe for its getter and
/// setter JVM names: `final` non-override properties may carry `@get:`/`@set:JvmName`, while
/// `open`, `abstract`, and `override` properties require their accessor JVM names to match
/// `new_name` in lockstep (`dexrs_ast::kotlin_accessor_name_prints`).
fn kotlin_property_rename_allowed(
    s: &dexrs_model::Symbols,
    aliases: &dexrs_ast::AliasTable,
    prop: &dexrs_ast::PropertyAst,
    new_name: &str,
) -> bool {
    let is_internal = prop.modifiers.visibility == dexrs_ast::KVisibility::Internal;
    let getter_ok = prop.getter.is_none_or(|g| {
        dexrs_ast::kotlin_accessor_name_prints(
            &prop.modifiers,
            new_name,
            aliases.method_name(s, g),
            true,
            is_internal,
        )
    });
    let setter_ok = prop.setter.is_none_or(|st| {
        let setter_internal = prop.setter_access == Some(dexrs_ast::KVisibility::Internal)
            || (prop.setter_access.is_none() && is_internal);
        dexrs_ast::kotlin_accessor_name_prints(
            &prop.modifiers,
            new_name,
            aliases.method_name(s, st),
            false,
            setter_internal,
        )
    });
    getter_ok && setter_ok
}

/// Applies [`UserRenames`](crate::UserRenames) parameter/local renames as
/// [`NameHint::User`] and syncs Kotlin metadata declaration names (`KotlinFunDecl::name`,
/// `PropertyAst::name`) with user-renamed methods and backing fields.
fn apply_user_renames_to_unit(
    cx: &Cx<'_, '_>,
    ast: &mut UnitAst,
    ur: &crate::renames::UserRenames,
) {
    let kotlin = cx.target == IdiomTarget::Kotlin;
    let aliases = cx.plan.aliases();
    let s = cx.program.symbols();
    let mut others: BTreeMap<MethodId, Option<MethodIr>> = BTreeMap::new();
    let mut apply_body_locals = |own: Option<MethodId>,
                                 params: &[dexrs_ast::JParam],
                                 locals: &mut [LocalDecl],
                                 stmts: Option<&mut Vec<Stmt>>|
     -> BTreeSet<LocalId> {
        let mut renamed_locals: BTreeSet<LocalId> = BTreeSet::new();
        if !ur.has_local_renames() {
            return renamed_locals;
        }
        // 1. Parameter renames (`#param:<k>`).
        if let Some(m) = own {
            for (idx, p) in params.iter().enumerate() {
                let Ok(k) = u16::try_from(idx) else {
                    continue;
                };
                if let Some(name) = ur.params.get(&(m, k)) {
                    if crate::renames::is_valid_user_identifier(name, false, kotlin) {
                        if let Some(decl) = locals.get_mut(p.local.index()) {
                            decl.name_hint = Some(NameHint::User(name.clone()));
                            renamed_locals.insert(p.local);
                        }
                    }
                }
            }
        }
        // 2. Local variable renames (`#def:@0x<cu>` then `#local:<idx>`).
        if !ur.locals_by_def.is_empty() || !ur.locals_by_index.is_empty() {
            for (idx, decl) in locals.iter_mut().enumerate() {
                let Some(lid) = LocalId::from_index(idx) else {
                    continue;
                };
                if matches!(decl.role, LocalRole::Captured(_)) || renamed_locals.contains(&lid) {
                    continue;
                }
                let Some(owner) = decl.origin.or(own) else {
                    continue;
                };
                let mut applied = None;
                if !ur.locals_by_def.is_empty() {
                    let ir = if let Some(ir) = cx.facts_ir(owner) {
                        Some(ir)
                    } else {
                        others
                            .entry(owner)
                            .or_insert_with(|| {
                                cx.irs
                                    .ir(cx.program, owner, &mut Fuel::new(cx.opts.budgets.lift))
                                    .map(|ir| cx.kotlin_ir(ir.into_owned()))
                            })
                            .as_ref()
                    };
                    if let Some(cu) = ir.and_then(|ir| local_def_at(ir, decl)) {
                        if let Some(name) = ur.locals_by_def.get(&(owner, cu)) {
                            if crate::renames::is_valid_user_identifier(name, false, kotlin) {
                                applied = Some(name.clone());
                            }
                        }
                    }
                }
                if applied.is_none() && !ur.locals_by_index.is_empty() {
                    if let Some(name) = ur.locals_by_index.get(&(owner, lid.0)) {
                        if crate::renames::is_valid_user_identifier(name, false, kotlin) {
                            applied = Some(name.clone());
                        }
                    }
                }
                if let Some(name) = applied {
                    decl.name_hint = Some(NameHint::User(name));
                    renamed_locals.insert(lid);
                }
            }
        }
        // If a user explicitly renamed a Kotlin lambda's implicit `it` parameter, print it explicitly.
        if kotlin && !renamed_locals.is_empty() {
            if let Some(stmts) = stmts {
                clear_klambda_it_in_stmts(stmts, &renamed_locals);
            }
        }
        renamed_locals
    };

    // Normalize `ur.fields` keys to declaring `FieldId`s so call-site/subclass-qualified keys
    // match Kotlin property backing fields.
    let user_field_targets: BTreeSet<FieldId> = if kotlin && !ur.fields.is_empty() {
        ur.fields
            .keys()
            .map(|&fid| resolve_declaring_field_id(cx.program, fid))
            .collect()
    } else {
        BTreeSet::new()
    };

    for class in &mut ast.classes {
        for member in &mut class.members {
            match member {
                MemberAst::Method(m) => {
                    let id = m.id;
                    let renamed_locals = apply_body_locals(
                        Some(id),
                        &m.params,
                        &mut m.body.locals,
                        Some(&mut m.body.stmts),
                    );
                    if let Some(kf) = &mut m.kotlin {
                        // Sync Kotlin parameter names with user-renamed locals, and clear `it`
                        // in parameter default lambdas when needed.
                        for kp in &mut kf.params {
                            if let Some(NameHint::User(u)) = m
                                .body
                                .locals
                                .get(kp.local.index())
                                .and_then(|d| d.name_hint.as_ref())
                            {
                                kp.name = u.clone();
                            }
                            if let Some(def) = &mut kp.default {
                                clear_klambda_it_in_expr(def, &renamed_locals);
                            }
                        }
                        // Sync Kotlin function name if this method or its override group (including
                        // bridges, inherited-interface links, and call-site keys) was user-renamed.
                        if aliases.is_user_renamed_method(id) {
                            if let Some(alias) = aliases.method(id) {
                                kf.name = alias.name.clone();
                            }
                        }
                    }
                }
                MemberAst::Field(f) => {
                    apply_body_locals(None, &[], &mut f.locals, None);
                }
                MemberAst::Class(_) | MemberAst::Synth(_) => {}
            }
        }
        for c in &mut class.enum_constants {
            apply_body_locals(None, &[], &mut c.locals, None);
        }
        for (_, c) in &mut class.named_enum_constants {
            apply_body_locals(None, &[], &mut c.locals, None);
        }
        if let Some(kd) = &mut class.kotlin {
            let mut kd_renamed: BTreeSet<LocalId> = BTreeSet::new();
            if let Some(primary) = &mut kd.primary {
                let ctor_id = primary.ctor;
                for (idx, kp) in primary.params.iter_mut().enumerate() {
                    if let Ok(k) = u16::try_from(idx) {
                        if let Some(name) = ur.params.get(&(ctor_id, k)) {
                            if crate::renames::is_valid_user_identifier(name, false, true) {
                                if let Some(decl) = kd.locals.get_mut(kp.local.index()) {
                                    decl.name_hint = Some(NameHint::User(name.clone()));
                                }
                                kp.name = name.clone();
                                kd_renamed.insert(kp.local);
                            }
                        }
                    }
                }
            }
            let primary_ctor = kd.primary.as_ref().map(|p| p.ctor);
            kd_renamed.extend(apply_body_locals(primary_ctor, &[], &mut kd.locals, None));
            if !kd_renamed.is_empty() {
                for init in &mut kd.init_order {
                    if let KInit::Block(stmts) = init {
                        clear_klambda_it_in_stmts(stmts, &kd_renamed);
                    }
                }
                for prop in &mut kd.properties {
                    if let Some(e) = &mut prop.init {
                        clear_klambda_it_in_expr(e, &kd_renamed);
                    }
                    if let Some(e) = &mut prop.delegate {
                        clear_klambda_it_in_expr(e, &kd_renamed);
                    }
                }
                if let Some(primary) = &mut kd.primary {
                    for kp in &mut primary.params {
                        if let Some(e) = &mut kp.default {
                            clear_klambda_it_in_expr(e, &kd_renamed);
                        }
                    }
                    if let Some(deleg) = &mut primary.delegation {
                        for e in deleg {
                            clear_klambda_it_in_expr(e, &kd_renamed);
                        }
                    }
                }
            }
            // Sync Kotlin property names when their backing field was user-renamed, skipping
            // open/abstract/override properties whose accessors cannot print in lockstep.
            if !user_field_targets.is_empty() {
                for (pi, prop) in kd.properties.iter_mut().enumerate() {
                    if let Some(fid) = prop.field {
                        let decl_fid = resolve_declaring_field_id(cx.program, fid);
                        if aliases.is_user_renamed_field(decl_fid)
                            && user_field_targets.contains(&decl_fid)
                        {
                            if let Some(alias) = aliases.field(decl_fid) {
                                if kotlin_property_rename_allowed(s, aliases, prop, &alias.name) {
                                    prop.name = alias.name.clone();
                                    if let Some(primary) = &mut kd.primary {
                                        for (i, prop_idx) in primary.property.iter().enumerate() {
                                            if prop_idx.and_then(|x| usize::try_from(x).ok())
                                                == Some(pi)
                                            {
                                                if let Some(kp) = primary.params.get_mut(i) {
                                                    kp.name = alias.name.clone();
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for prop in &mut kd.properties {
                if let Some(body) = &mut prop.get_body {
                    apply_body_locals(prop.getter, &[], &mut body.locals, Some(&mut body.stmts));
                }
                if let Some(body) = &mut prop.set_body {
                    if let Some(setter) = prop.setter {
                        if let Some(val_idx) =
                            body.locals.iter().position(|d| d.role == LocalRole::Param)
                        {
                            if let Some(name) = ur.params.get(&(setter, 0)) {
                                if crate::renames::is_valid_user_identifier(name, false, true) {
                                    if let Some(decl) = body.locals.get_mut(val_idx) {
                                        decl.name_hint = Some(NameHint::User(name.clone()));
                                    }
                                }
                            }
                        }
                    }
                    apply_body_locals(prop.setter, &[], &mut body.locals, Some(&mut body.stmts));
                }
            }
        }
    }
}

/// Enriches `LocalNavSpan::def_at` with exact SSA definition offsets from `MethodIr` so
/// `LocalNavSpan::def_at` matches `UserRenames::locals_by_def` lookup in `propose_locals`.
///
/// Lifts cross-unit origin IRs via `cx.irs.ir(...)` (matching `apply_user_renames_to_unit`)
/// and indexes locals by enclosing method/container `(enclosing, LocalId)` rather than
/// `(origin, LocalId)` so inlined lambda locals across distinct methods never collide.
fn enrich_local_nav_def_ats(
    cx: &Cx<'_, '_>,
    ast: &UnitAst,
    source_map: &SourceMap,
    spans: &mut [LocalNavSpan],
) {
    if spans.is_empty() {
        return;
    }
    let mut others: BTreeMap<MethodId, Option<MethodIr>> = BTreeMap::new();
    let mut by_method: BTreeMap<(MethodId, LocalId), (MethodId, CodeUnit)> = BTreeMap::new();
    let mut by_field: BTreeMap<(FieldId, MethodId, LocalId), CodeUnit> = BTreeMap::new();
    let mut by_class: BTreeMap<(ClassId, MethodId, LocalId), CodeUnit> = BTreeMap::new();
    let mut setter_of_getter: BTreeMap<MethodId, MethodId> = BTreeMap::new();

    let mut compute_def_at = |origin: MethodId, decl: &LocalDecl| -> Option<CodeUnit> {
        let ir = if let Some(ir) = cx.facts_ir(origin) {
            Some(ir)
        } else {
            others
                .entry(origin)
                .or_insert_with(|| {
                    cx.irs
                        .ir(cx.program, origin, &mut Fuel::new(cx.opts.budgets.lift))
                        .map(|ir| cx.kotlin_ir(ir.into_owned()))
                })
                .as_ref()
        };
        ir.and_then(|ir| local_def_at(ir, decl))
    };

    for c in &ast.classes {
        for member in &c.members {
            if let MemberAst::Method(m) = member {
                for (i, decl) in m.body.locals.iter().enumerate() {
                    let Some(lid) = LocalId::from_index(i) else {
                        continue;
                    };
                    let origin = decl.origin.unwrap_or(m.id);
                    if let Some(cu) = compute_def_at(origin, decl) {
                        by_method.insert((m.id, lid), (origin, cu));
                    }
                }
            }
        }
        if let Some(kd) = &c.kotlin {
            let primary_ctor = kd.primary.as_ref().map(|p| p.ctor);
            for (i, decl) in kd.locals.iter().enumerate() {
                let Some(lid) = LocalId::from_index(i) else {
                    continue;
                };
                let Some(origin) = decl.origin.or(primary_ctor) else {
                    continue;
                };
                if let Some(cu) = compute_def_at(origin, decl) {
                    by_class.insert((c.id, origin, lid), cu);
                    if let Some(ctor) = primary_ctor {
                        by_method.insert((ctor, lid), (origin, cu));
                    }
                }
            }
            for prop in &kd.properties {
                if let (Some(g), Some(st)) = (prop.getter, prop.setter) {
                    setter_of_getter.insert(g, st);
                }
                if let Some(b) = &prop.get_body {
                    for (i, decl) in b.locals.iter().enumerate() {
                        let Some(lid) = LocalId::from_index(i) else {
                            continue;
                        };
                        let Some(origin) = decl.origin.or(prop.getter) else {
                            continue;
                        };
                        if let Some(cu) = compute_def_at(origin, decl) {
                            if let Some(g) = prop.getter {
                                by_method.insert((g, lid), (origin, cu));
                            }
                            if let Some(f) = prop.field {
                                by_field.insert((f, origin, lid), cu);
                            }
                        }
                    }
                }
                if let Some(b) = &prop.set_body {
                    for (i, decl) in b.locals.iter().enumerate() {
                        let Some(lid) = LocalId::from_index(i) else {
                            continue;
                        };
                        let Some(origin) = decl.origin.or(prop.setter) else {
                            continue;
                        };
                        if let Some(cu) = compute_def_at(origin, decl) {
                            if let Some(st) = prop.setter {
                                by_method.insert((st, lid), (origin, cu));
                            }
                            if let Some(f) = prop.field {
                                by_field.insert((f, origin, lid), cu);
                            }
                        }
                    }
                }
            }
        }
    }

    // Container spans sorted innermost-first (smallest span length first) so nested methods
    // and captured outer locals both resolve unambiguously.
    let mut containers: Vec<(u32, u32, dexrs_ast::SpanId)> = source_map
        .spans
        .iter()
        .filter(|s| {
            matches!(
                s.id,
                dexrs_ast::SpanId::Method(_)
                    | dexrs_ast::SpanId::Field(_)
                    | dexrs_ast::SpanId::Class(_)
            )
        })
        .map(|s| (s.start, s.end, s.id))
        .collect();
    containers.sort_by_key(|&(start, end, _)| (end.saturating_sub(start), start));

    for sp in spans {
        let mut resolved = None;
        for &(c_start, c_end, span_id) in &containers {
            if c_start > sp.start || sp.end > c_end {
                continue;
            }
            resolved = match span_id {
                dexrs_ast::SpanId::Method(enc) => by_method
                    .get(&(enc, sp.local))
                    .filter(|&&(origin, _)| origin == sp.method)
                    .map(|&(_, cu)| cu)
                    .or_else(|| {
                        setter_of_getter.get(&enc).and_then(|&st| {
                            by_method
                                .get(&(st, sp.local))
                                .filter(|&&(origin, _)| origin == sp.method)
                                .map(|&(_, cu)| cu)
                        })
                    }),
                dexrs_ast::SpanId::Field(fid) => by_field.get(&(fid, sp.method, sp.local)).copied(),
                dexrs_ast::SpanId::Class(cid) => by_class.get(&(cid, sp.method, sp.local)).copied(),
                dexrs_ast::SpanId::Expr(_) => None,
            };
            if resolved.is_some() {
                break;
            }
        }
        if resolved.is_none() {
            resolved = by_method
                .get(&(sp.method, sp.local))
                .filter(|&&(origin, _)| origin == sp.method)
                .map(|&(_, cu)| cu);
        }
        if let Some(cu) = resolved {
            sp.def_at = Some(cu);
        }
    }
}

/// Whether a debug-info name `n` prints as it is, so that no proposal replaces it: a Java
/// identifier that is not restricted, or under Kotlin (`kotlin`) a Kotlin identifier that is
/// no hard keyword (`docs/KOTLIN.md` §5.1, §7).
fn usable_name(kotlin: bool, n: &str) -> bool {
    if kotlin {
        dexrs_ast::is_kotlin_identifier(n) && !dexrs_ast::is_kotlin_hard_keyword(n)
    } else {
        is_java_identifier(n) && !RESTRICTED_IDENTIFIERS.contains(&n)
    }
}

/// Prints the unit, with the plan's name environment completed for it
/// (`plan::env::for_unit`, and `add_kotlin_facts` for a Kotlin unit).
fn print(cx: &Cx<'_, '_>, ast: &UnitAst) -> PrintedOutput {
    let s = cx.program.symbols();
    let aliases = cx.plan.aliases();
    let refs = printed_refs(ast, s);
    let classes: Vec<dexrs_model::TypeId> = ast.classes.iter().map(|c| c.ty).collect();
    let package = cx
        .program
        .get_class_by_id(cx.top)
        .map(|d| aliases.class_name(s, d.ty).package.into_owned())
        .unwrap_or_default();
    let mut env = crate::plan::env::for_unit(
        cx.program,
        aliases,
        cx.plan.env(),
        &package,
        &classes,
        &refs.types,
    );
    if cx.target == IdiomTarget::Kotlin {
        if let Some(planned) = crate::kotlin_plan::of(cx.plan) {
            crate::plan::env::add_kotlin_facts(
                cx.program,
                aliases,
                cx.plan,
                planned,
                &cx.sigs,
                ast,
                &classes,
                &refs.types,
                cx.opts.user_renames.as_deref(),
                &mut env,
            );
            if cx.print.nav {
                add_kotlin_property_nav_members(cx.program, aliases, planned, ast, &mut env);
            }
        }
        let ctx = PrintContext {
            symbols: s,
            aliases,
            env: &env,
            options: &cx.print,
        };
        let mut ko = print_kotlin(ast, &ctx);
        if let Some(ref mut spans) = ko.local_nav {
            enrich_local_nav_def_ats(cx, ast, &ko.source_map, spans);
        }
        let text = ko.file_text();
        let source_map = ko.file_source_map();
        let nav = if cx.build_kotlin_file_nav {
            ko.file_nav()
        } else {
            None
        };
        let local_nav = if cx.build_kotlin_file_nav {
            ko.file_local_nav()
        } else {
            None
        };
        return PrintedOutput {
            text,
            source_map,
            nav,
            local_nav,
            path: ko.path,
            too_deep: ko.too_deep,
            obscured: ko.obscured,
            no_form: ko.no_form,
            kotlin: Some(KotlinUnitOutput {
                file_annotations: ko.file_annotations,
                package: ko.package,
                imports: ko.imports,
                body: ko.body,
                body_source_map: ko.source_map,
                qualified: ko.qualified,
                body_nav: ko.nav,
                import_targets: ko.import_targets,
                body_local_nav: ko.local_nav,
            }),
        };
    }
    let ctx = PrintContext {
        symbols: s,
        aliases,
        env: &env,
        options: &cx.print,
    };
    let mut jo = print_java(ast, &ctx);
    if let Some(ref mut spans) = jo.local_nav {
        enrich_local_nav_def_ats(cx, ast, &jo.source_map, spans);
    }
    PrintedOutput {
        text: jo.text,
        source_map: jo.source_map,
        nav: jo.nav,
        local_nav: jo.local_nav,
        path: jo.path,
        too_deep: jo.too_deep,
        obscured: jo.obscured,
        no_form: Vec::new(),
        kotlin: None,
    }
}

/// Populates backing field / getter / setter ids on `env` for cross-unit `PropRef::Kotlin(p)`
/// references when `nav` is enabled so the Kotlin printer emits exact navigation spans for
/// them. Never runs when `nav` is false.
fn add_kotlin_property_nav_members(
    program: &dexrs_model::Program<'_>,
    aliases: &dexrs_ast::AliasTable,
    planned: &dexrs_kotlin::KotlinPlanned,
    ast: &UnitAst,
    env: &mut NameEnv,
) {
    let mut props: BTreeSet<PropertyId> = BTreeSet::new();
    let mut collect_prop = |e: &Expr| match &e.kind {
        ExprKind::PropertyRead {
            prop: PropRef::Kotlin(p),
            ..
        }
        | ExprKind::CallableRef {
            target: RefTarget::Property(PropRef::Kotlin(p)),
            ..
        } => {
            props.insert(*p);
        }
        _ => {}
    };
    for c in &ast.classes {
        for m in &c.members {
            match m {
                MemberAst::Method(x) => {
                    walk::for_each_expr(&x.body.stmts, &mut collect_prop);
                    if let Some(kf) = &x.kotlin {
                        for p in &kf.params {
                            if let Some(def) = &p.default {
                                walk::for_each_expr_in(def, &mut collect_prop);
                            }
                        }
                    }
                }
                MemberAst::Synth(s) => {
                    walk::for_each_expr(&s.body.stmts, &mut collect_prop);
                }
                MemberAst::Field(f) => {
                    if let Some(init) = &f.init {
                        walk::for_each_expr_in(init, &mut collect_prop);
                    }
                }
                MemberAst::Class(_) => {}
            }
        }
        for k in &c.enum_constants {
            for a in &k.args {
                walk::for_each_expr_in(a, &mut collect_prop);
            }
        }
        for (_, k) in &c.named_enum_constants {
            for a in &k.args {
                walk::for_each_expr_in(a, &mut collect_prop);
            }
        }
        if let Some(kd) = &c.kotlin {
            if let Some(primary) = &kd.primary {
                for p in &primary.params {
                    if let Some(def) = &p.default {
                        walk::for_each_expr_in(def, &mut collect_prop);
                    }
                }
                if let Some(deleg) = &primary.delegation {
                    for e in deleg {
                        walk::for_each_expr_in(e, &mut collect_prop);
                    }
                }
            }
            for prop in &kd.properties {
                if let Some(e) = &prop.init {
                    walk::for_each_expr_in(e, &mut collect_prop);
                }
                if let Some(e) = &prop.delegate {
                    walk::for_each_expr_in(e, &mut collect_prop);
                }
                if let Some(b) = &prop.get_body {
                    walk::for_each_expr(&b.stmts, &mut collect_prop);
                }
                if let Some(b) = &prop.set_body {
                    walk::for_each_expr(&b.stmts, &mut collect_prop);
                }
            }
            for init in &kd.init_order {
                if let KInit::Block(stmts) = init {
                    walk::for_each_expr(stmts, &mut collect_prop);
                }
            }
        }
    }
    let kp = &planned.program;
    for p in props {
        let (field, getter, setter) = resolve_kotlin_property_members(program, aliases, kp, p);
        if field.is_some() || getter.is_some() || setter.is_some() {
            env.add_kotlin_property_members(p, field, getter, setter);
        }
    }
}

/// Resolves the `(field, getter, setter)` JVM members for Kotlin property `p`:
///
/// 1. Queries `kp.facts().property_groups(p.class)` first (O(1), already resolves own members
///    and companion backing fields moved onto the enclosing outer class).
/// 2. For any remaining `None` member, falls back to metadata signature lookup across `p.class`,
///    its enclosing outer class (for companion objects), and its same-package `k = 4` facade class
///    (for `MultiFileClassPart`), validating own definitions on candidate classes before falling
///    back to raw symbol lookup on `p.class`.
pub(crate) fn resolve_kotlin_property_members(
    program: &dexrs_model::Program<'_>,
    aliases: &dexrs_ast::AliasTable,
    kp: &dexrs_kotlin::KotlinProgram,
    p: PropertyId,
) -> (Option<FieldId>, Option<MethodId>, Option<MethodId>) {
    let idx = usize::try_from(p.index).ok();
    let (mut field, mut getter, mut setter) = idx
        .and_then(|i| kp.facts().property_groups(p.class).get(i))
        .map_or((None, None, None), |g| (g.field, g.getter, g.setter));

    if field.is_some() && getter.is_some() && setter.is_some() {
        return (field, getter, setter);
    }

    let Some(owner_ty) = program.get_class_by_id(p.class).map(|d| d.ty) else {
        return (field, getter, setter);
    };
    let Some(meta) = kp.metadata(p.class) else {
        return (field, getter, setter);
    };
    let Some(i) = idx else {
        return (field, getter, setter);
    };
    let s = program.symbols();
    let (prop, facade_ty, is_companion) = match &meta.metadata {
        dexrs_kotlin::KotlinMetadata::Class(c) => (
            c.properties.get(i),
            None,
            c.flags.kind() == Some(dexrs_kotlin::KmClassKind::CompanionObject),
        ),
        dexrs_kotlin::KotlinMetadata::FileFacade(pkg) => (pkg.properties.get(i), None, false),
        dexrs_kotlin::KotlinMetadata::MultiFileClassPart {
            package: pkg,
            facade_class_name,
        } => {
            let facade_desc = format!("L{facade_class_name};");
            let fty = s.lookup_type(&facade_desc).filter(|&ty| {
                let Some(fcid) = program.class_id(ty) else {
                    return false;
                };
                if !matches!(
                    kp.metadata(fcid).map(|fm| &fm.metadata),
                    Some(dexrs_kotlin::KotlinMetadata::MultiFileClassFacade(_))
                ) {
                    return false;
                }
                desc_package(s.type_desc(owner_ty)) == desc_package(&facade_desc)
            });
            (pkg.properties.get(i), fty, false)
        }
        _ => (None, None, false),
    };
    let Some(prop) = prop else {
        return (field, getter, setter);
    };

    if field.is_none() {
        if let Some(fs) = &prop.field_signature {
            let outer_ty = kp
                .facts()
                .companions()
                .get(&p.class)
                .and_then(|&outer| program.get_class_by_id(outer))
                .map(|d| d.ty)
                .or_else(|| {
                    is_companion
                        .then(|| aliases.class(owner_ty).and_then(|a| a.outer))
                        .flatten()
                });
            let candidates = [Some(owner_ty), outer_ty, facade_ty];
            field = candidates
                .into_iter()
                .flatten()
                .find_map(|ty| own_field(program, ty, fs))
                .or_else(|| {
                    s.lookup_type(&fs.descriptor)
                        .and_then(|ty| s.lookup_field(owner_ty, &fs.name, ty))
                });
        }
    }
    if getter.is_none() {
        if let Some(ms) = &prop.getter_signature {
            let candidates = [Some(owner_ty), facade_ty];
            getter = candidates
                .into_iter()
                .flatten()
                .find_map(|ty| own_method(program, ty, ms))
                .or_else(|| {
                    s.lookup_proto_desc(&ms.descriptor)
                        .and_then(|proto| s.lookup_method(owner_ty, &ms.name, proto))
                });
        }
    }
    if setter.is_none() {
        if let Some(ms) = &prop.setter_signature {
            let candidates = [Some(owner_ty), facade_ty];
            setter = candidates
                .into_iter()
                .flatten()
                .find_map(|ty| own_method(program, ty, ms))
                .or_else(|| {
                    s.lookup_proto_desc(&ms.descriptor)
                        .and_then(|proto| s.lookup_method(owner_ty, &ms.name, proto))
                });
        }
    }
    (field, getter, setter)
}

fn own_field(
    program: &dexrs_model::Program<'_>,
    class: dexrs_model::TypeId,
    sig: &dexrs_kotlin::JvmFieldSignature,
) -> Option<FieldId> {
    let s = program.symbols();
    let ty = s.lookup_type(&sig.descriptor)?;
    let f = s.lookup_field(class, &sig.name, ty)?;
    let (def, _) = program.field_def(f)?;
    (def.ty == class).then_some(f)
}

fn own_method(
    program: &dexrs_model::Program<'_>,
    class: dexrs_model::TypeId,
    sig: &dexrs_kotlin::JvmMethodSignature,
) -> Option<MethodId> {
    let s = program.symbols();
    let proto = s.lookup_proto_desc(&sig.descriptor)?;
    let m = s.lookup_method(class, &sig.name, proto)?;
    let (def, _) = program.method_def(m)?;
    (def.ty == class).then_some(m)
}

fn desc_package(desc: &str) -> &str {
    let inner = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    inner.rsplit_once('/').map_or("", |(pkg, _)| pkg)
}

/// Places every class of the unit that no pass placed and that is not hidden
/// (`docs/DECOMPILE.md` §9, "Nesting"). A synthetic class of rule (2) prints as a static
/// member class of the top-level class. A local or anonymous class prints as a local class
/// at the start of the method its `EnclosingMethod` names (an anonymous one with a
/// comment) when that method prints with a body, no other printed code names the class,
/// and no class outside its enclosing class names it (the plan's alias then makes it a
/// member, so that other units print `Outer.Name`); otherwise, like a local or anonymous
/// class of an initialiser, as a member class of the class it is nested in (static unless
/// its code reads an enclosing instance), with a comment. Their state is explicit (outer
/// instances and captures are constructor parameters stored in fields), so either place
/// keeps the code's meaning.
///
/// A class counts as placed when some code of the unit places it, reachable from the
/// top-level class yet or not ([`placed_anywhere`]): a pass may have placed it in a class
/// that this round moves (a local class inside an anonymous class named outside its
/// enclosing class, which becomes a member here), and placing it again would declare it
/// twice. A class placed only in code that stays unreachable after the moves (dead classes
/// creating each other) is moved too, one at a time, until the top-level class reaches it.
///
/// Returns whether it put a class into a method, and whether it placed any.
fn place(cx: &Cx<'_, '_>, ast: &mut UnitAst) -> (bool, bool) {
    let anywhere = placed_anywhere(ast);
    let mut placed: HashSet<ClassId> = printed_classes(ast).into_iter().collect();
    placed.extend(anywhere.iter().copied());
    // The classes by type and by id, and the member classes each lists: one index per
    // round instead of a scan per moved class.
    let mut by_type: HashMap<TypeId, usize> = HashMap::with_capacity(ast.classes.len());
    let mut by_id: HashMap<ClassId, usize> = HashMap::with_capacity(ast.classes.len());
    for (i, c) in ast.classes.iter().enumerate() {
        by_type.insert(c.ty, i);
        by_id.entry(c.id).or_insert(i);
    }
    let mut members_of: HashMap<usize, HashSet<ClassId>> = HashMap::new();
    for (i, c) in ast.classes.iter().enumerate() {
        for m in &c.members {
            if let MemberAst::Class(x) = m {
                members_of.entry(i).or_default().insert(*x);
            }
        }
    }
    let top_ty = cx.program.get_class_by_id(cx.top).map(|d| d.ty);
    let mut moves: Vec<(ClassId, TypeId, &'static str)> = Vec::new();
    let mut locals: Vec<(ClassId, MethodId)> = Vec::new();
    // Where a class no code places goes: the class it is a member of, a note, and the
    // method it goes into as a local class when nothing else names it.
    let target = |info: &crate::driver::ClassInfo<'_>| {
        let (outer, note) = if info.joined {
            (top_ty, "synthetic class of the unit, printed as a member")
        } else {
            match info.declared {
                ClassNesting::Local => (info.outer, "local class placed as a member by dex-rs"),
                ClassNesting::Anonymous => (info.outer, ANONYMOUS_AS_MEMBER),
                ClassNesting::Member | ClassNesting::TopLevel => (info.outer, ""),
            }
        };
        let outer = outer.or(top_ty)?;
        let local = if !info.joined
            && matches!(info.nesting, ClassNesting::Local | ClassNesting::Anonymous)
        {
            match info.decl.as_ref().map(|d| d.enclosing) {
                Some(Enclosing::Method(m)) => Some(m),
                _ => None,
            }
        } else {
            None
        };
        Some((outer, note, local))
    };
    for info in &cx.classes {
        let id = info.def.id;
        if id == cx.top || placed.contains(&id) {
            continue;
        }
        if by_id
            .get(&id)
            .and_then(|&i| ast.classes.get(i))
            .is_none_or(|c| c.hidden.is_some())
        {
            continue;
        }
        let Some((outer, note, local)) = target(info) else {
            continue;
        };
        if let Some(m) = local {
            locals.push((id, m));
        }
        moves.push((id, outer, note));
    }
    // The class each class of the unit is nested in, for the reads of enclosing instances.
    let parents: HashMap<TypeId, TypeId> = ast
        .classes
        .iter()
        .filter_map(|c| {
            let outer = match cx.program.class_decl(c.ty).map(|d| d.enclosing) {
                Some(Enclosing::Class(o)) => Some(o),
                Some(Enclosing::Method(m)) => cx.program.symbols().get_method(m).map(|s| s.class),
                _ => None,
            };
            outer.map(|o| (c.ty, o))
        })
        .collect();
    let needs_outer = outer_instance_needed(&parents, ast);
    let mut move_member = |ast: &mut UnitAst, id: ClassId, outer: TypeId, note: &str| {
        // A class whose code a pass gave `Outer.this` (the inner-classes pass removed its
        // explicit outer instance) needs one: it prints as an inner member class.
        let inner = by_id
            .get(&id)
            .and_then(|&i| ast.classes.get(i))
            .is_some_and(|c| needs_outer.contains(&c.ty));
        if let Some(c) = by_id.get(&id).and_then(|&i| ast.classes.get_mut(i)) {
            c.access = c.access.without(AccessFlags::PRIVATE);
            c.access = if inner {
                c.access.without(AccessFlags::STATIC)
            } else {
                c.access.with(AccessFlags::STATIC)
            };
            if !note.is_empty() {
                let text = if note == ANONYMOUS_AS_MEMBER {
                    dexrs_idioms::class::anonymous_comment(c, note)
                } else {
                    note.to_owned()
                };
                c.comments.push(text.into());
            }
        }
        if let Some(&o) = by_type.get(&outer) {
            if members_of.entry(o).or_default().insert(id) {
                if let Some(c) = ast.classes.get_mut(o) {
                    c.members.push(MemberAst::Class(id));
                }
            }
        }
    };
    let mut moved: HashSet<ClassId> = HashSet::with_capacity(moves.len());
    for (id, outer, note) in moves {
        move_member(ast, id, outer, note);
        moved.insert(id);
    }
    // Classes placed only in code nothing reaches: moved one at a time, smallest first,
    // each move possibly reaching others. Reachability is maintained incrementally in
    // O(V + E) total time rather than recomputing `printed_classes` on every move.
    let mut reach: Option<ReachGraph> = None;
    for &id in &anywhere {
        if moved.contains(&id) || id == cx.top {
            continue;
        }
        let rg = reach.get_or_insert_with(|| ReachGraph::build(ast, &by_id));
        if by_id.get(&id).is_some_and(|&i| rg.is_reached(i)) {
            continue;
        }
        let Some((outer, note, local)) = cx.info(id).and_then(&target) else {
            continue;
        };
        if by_id
            .get(&id)
            .and_then(|&i| ast.classes.get(i))
            .is_none_or(|c| c.hidden.is_some())
        {
            continue;
        }
        move_member(ast, id, outer, note);
        moved.insert(id);
        if let Some(m) = local {
            locals.push((id, m));
        }
        if let (Some(&o), Some(&id_idx)) = (by_type.get(&outer), by_id.get(&id)) {
            rg.add_edge_and_propagate(o, id_idx);
        }
    }
    // Into their methods, where nothing else names them.
    let mut placed_local = false;
    if !locals.is_empty() {
        // Index every method's `(class_idx, member_idx)` once instead of linear scans.
        let mut method_loc: HashMap<MethodId, (usize, usize)> = HashMap::new();
        for (ci, c) in ast.classes.iter().enumerate() {
            for (mi, member) in c.members.iter().enumerate() {
                if let MemberAst::Method(x) = member {
                    method_loc.entry(x.id).or_insert((ci, mi));
                }
            }
        }
        let mut names: HashMap<MethodId, HashSet<String>> = HashMap::new();
        let mut pindex: Option<(FastPlacementIndex, BfsScratch)> = if locals.len() >= 2 {
            let ids: Vec<ClassId> = locals.iter().map(|&(id, _)| id).collect();
            let pi = FastPlacementIndex::build(ast, cx.program.symbols(), &ids);
            let scratch = BfsScratch::new(ast.classes.len());
            Some((pi, scratch))
        } else {
            None
        };
        // Defer `Stmt::LocalClass` splices and `MemberAst::Class` removals to one pass
        // after the loop so `method_loc` stays valid and placing N classes stays O(N).
        let mut pending_locals: HashMap<MethodId, Vec<ClassId>> = HashMap::new();
        let mut removed_members: HashSet<ClassId> = HashSet::new();
        let through = if cx.target == IdiomTarget::Java {
            named_through(ast, cx.program.symbols(), &parents, &locals)
        } else {
            HashSet::new()
        };
        for (id, m) in locals {
            let Some(&id_ci) = by_id.get(&id) else {
                continue;
            };
            let Some(ty) = ast.classes.get(id_ci).map(|c| c.ty) else {
                continue;
            };
            if through.contains(&id)
                || (cx.target == IdiomTarget::Java
                    && ast
                        .classes
                        .get(id_ci)
                        .is_some_and(creates_itself_statically))
            {
                continue;
            }
            let Some(&(m_ci, m_mi)) = method_loc.get(&m) else {
                continue;
            };
            // A local class is declared inside the body, after its constructor call.
            let named_before = ast
                .classes
                .get(m_ci)
                .and_then(|c| c.members.get(m_mi))
                .is_some_and(|x| matches!(x, MemberAst::Method(x) if names_before_body(x, ty)));
            if named_before && cx.target == IdiomTarget::Java {
                continue;
            }
            let only_here = if let Some((pi, scratch)) = pindex.as_mut() {
                let method_ok = ast
                    .classes
                    .get(m_ci)
                    .and_then(|c| c.members.get(m_mi))
                    .is_some_and(|member| match member {
                        MemberAst::Method(method) => {
                            method.hidden.is_none() && !method.has_no_body()
                        }
                        _ => false,
                    });
                method_ok && pi.only_named_in(id, ty, m, scratch)
            } else {
                only_named_in(cx, ast, id, m)
            };
            if !only_here {
                continue;
            }
            let simple = cx
                .plan
                .aliases()
                .class_name(cx.program.symbols(), ty)
                .simple
                .into_owned();
            if !names.entry(m).or_default().insert(simple) {
                // Two local classes of one name would collide at the start of the method.
                continue;
            }
            pending_locals.entry(m).or_default().push(id);
            removed_members.insert(id);
            placed_local = true;
            if let Some((pi, _)) = pindex.as_mut() {
                pi.move_to_local(id, m, m_ci);
            }
            if let Some(c) = ast.classes.get_mut(id_ci) {
                c.access = c.access.without(AccessFlags::STATIC);
                c.comments
                    .retain(|t| !t.contains("placed as a member by dex-rs"));
                if cx
                    .info(id)
                    .is_some_and(|i| i.nesting == ClassNesting::Anonymous)
                {
                    let text = dexrs_idioms::class::anonymous_comment(
                        c,
                        dexrs_idioms::class::ANONYMOUS_AS_LOCAL,
                    );
                    c.comments.push(text.into());
                }
            }
        }
        // Splice all local-class declarations into each target method in one O(K) op
        // (reversing `ids` matches repeated front-insertion at the invariant `at`).
        for (m, ids) in pending_locals {
            if let Some(&(m_ci, m_mi)) = method_loc.get(&m) {
                if let Some(MemberAst::Method(method)) = ast
                    .classes
                    .get_mut(m_ci)
                    .and_then(|c| c.members.get_mut(m_mi))
                {
                    let stmts = &mut method.body.stmts;
                    // A pass may have declared one here already, in code nothing reached
                    // when it was moved: the declaration stays the only one.
                    let mut ids = ids;
                    walk::for_each_stmt(stmts, &mut |s| {
                        if let Stmt::LocalClass(c) = s {
                            ids.retain(|id| id != c);
                        }
                    });
                    let mut at = stmts
                        .iter()
                        .take_while(|s| matches!(s, Stmt::Comment(_)))
                        .count();
                    if let Some(k) = stmts
                        .iter()
                        .position(|s| matches!(s, Stmt::CtorCall { .. }))
                    {
                        at = at.max(k + 1);
                    }
                    let pos = at.min(stmts.len());
                    stmts.splice(pos..pos, ids.into_iter().rev().map(Stmt::LocalClass));
                }
            }
        }
        // Remove all moved `MemberAst::Class` entries in one single pass over the unit.
        if !removed_members.is_empty() {
            for c in &mut ast.classes {
                c.members
                    .retain(|x| !matches!(x, MemberAst::Class(k) if removed_members.contains(k)));
            }
        }
    }
    // The anonymous-classes pass's notes have served: a placement comment the inner-classes
    // pass gave takes its reason, and the notes go.
    for c in &mut ast.classes {
        dexrs_idioms::class::strip_anonymous_notes(c);
    }
    (placed_local, !moved.is_empty())
}

/// The classes of `ast`, once placed, whose code reads a variable they captured where it is
/// not in scope: a member class, or a local class before the variable's declaration or
/// outside its block. The inner-classes pass drops an anonymous class's captures before it
/// knows whether the anonymous-classes pass can put the class at its creation, and a pass
/// may move the code around a class it placed.
fn captures_out_of_scope(ast: &UnitAst) -> Vec<ClassId> {
    // The variables of the enclosing method each class reads.
    let mut reads: HashMap<ClassId, BTreeSet<LocalId>> = HashMap::new();
    for c in ast.classes.iter().filter(|c| c.hidden.is_none()) {
        let mut mine: BTreeSet<LocalId> = BTreeSet::new();
        for m in c.methods() {
            if !m
                .body
                .locals
                .iter()
                .any(|d| matches!(d.role, LocalRole::Captured(_)))
            {
                continue;
            }
            walk::for_each_expr(&m.body.stmts, &mut |e| {
                if let ExprKind::Local(l) = &e.kind {
                    if let Some(LocalRole::Captured(o)) = m.body.local(*l).map(|d| d.role) {
                        mine.insert(o);
                    }
                }
            });
        }
        if !mine.is_empty() {
            reads.insert(c.id, mine);
        }
    }
    if reads.is_empty() {
        return Vec::new();
    }
    let mut out: BTreeSet<ClassId> = BTreeSet::new();
    for c in ast.classes.iter().filter(|c| c.hidden.is_none()) {
        for m in &c.members {
            match m {
                MemberAst::Class(k) if reads.contains_key(k) => {
                    out.insert(*k);
                }
                MemberAst::Method(m) if m.hidden.is_none() => {
                    let mut scope: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
                    scope_misses(&m.body, &m.body.stmts, &mut scope, &reads, &mut out, 0);
                }
                _ => {}
            }
        }
    }
    out.into_iter().collect()
}

/// Adds to `out` the classes that `stmts` declares where a variable they read (`reads`) is
/// not in `scope`, the variables declared so far around the statements; the variables of
/// `body` that are parameters or captures of the method itself are always in scope. Bodies
/// nested past the walk's bound are left unread.
fn scope_misses(
    body: &dexrs_ast::Body,
    stmts: &[Stmt],
    scope: &mut Vec<LocalId>,
    reads: &HashMap<ClassId, BTreeSet<LocalId>>,
    out: &mut BTreeSet<ClassId>,
    depth: usize,
) {
    if depth > walk::WALK_DEPTH {
        return;
    }
    let mark = scope.len();
    for s in stmts {
        let mut s = s;
        while let Stmt::Labeled { stmt, .. } = s {
            s = stmt;
        }
        match s {
            Stmt::LocalClass(c) => {
                let missing = reads.get(c).is_some_and(|r| {
                    r.iter().any(|l| {
                        !scope.contains(l)
                            && matches!(body.local(*l).map(|d| d.role), None | Some(LocalRole::Var))
                    })
                });
                if missing {
                    out.insert(*c);
                }
            }
            Stmt::Declare { local, .. } => scope.push(*local),
            _ => {}
        }
        let inner = scope.len();
        match s {
            Stmt::ForEach { var, .. } => scope.push(*var),
            Stmt::For { init, .. } => scope.extend(init.iter().filter_map(|x| match x {
                Stmt::Declare { local, .. } => Some(*local),
                _ => None,
            })),
            Stmt::Try {
                resources, catches, ..
            } => {
                scope.extend(resources.iter().map(|r| r.local));
                scope.extend(catches.iter().map(|c| c.param));
            }
            _ => {}
        }
        for list in s.child_lists() {
            scope_misses(body, list, scope, reads, out, depth + 1);
        }
        scope.truncate(inner);
    }
    scope.truncate(mark);
}

/// Erases any type in a placed class of `ast` (Java units) that references a type variable
/// whose declaring class or method does not lexically enclose that class at its placed
/// position (for example, an `Enclosing::Method` anonymous class that [`place`] left as a
/// `static` member class because another method also names it). Returns whether any type
/// changed.
fn erase_out_of_scope_vars(cx: &Cx<'_, '_>, ast: &mut UnitAst) -> bool {
    let scopes = lexical_class_scopes(ast);
    let mut changed = false;
    let object = cx.program.object_type();
    for c in &mut ast.classes {
        if c.hidden.is_some() {
            continue;
        }
        let Some(class_scope) = scopes.get(&c.id) else {
            continue;
        };
        for tp in &mut c.type_params {
            for b in &mut tp.bounds {
                changed |= erase_if_out_of_scope(cx, b, class_scope);
            }
            tp.bounds.retain(|b| {
                !matches!(b, JType::Class { ty, args, outer: None } if *ty == object && args.is_empty())
            });
        }
        if let Some(sup) = &mut c.superclass {
            changed |= erase_if_out_of_scope(cx, sup, class_scope);
        }
        for iface in &mut c.interfaces {
            changed |= erase_if_out_of_scope(cx, iface, class_scope);
        }
        for rc in &mut c.record_components {
            changed |= erase_if_out_of_scope(cx, &mut rc.ty, class_scope);
        }
        for member in &mut c.members {
            match member {
                MemberAst::Field(f) => {
                    let scope: &[JTypeVarOwner] = if f.access.is_static() {
                        &[]
                    } else {
                        class_scope
                    };
                    changed |= erase_if_out_of_scope(cx, &mut f.ty, scope);
                    if let Some(init) = &mut f.init {
                        changed |= erase_expr_out_of_scope(cx, init, scope);
                    }
                }
                MemberAst::Method(m) => {
                    let mut scope = Vec::with_capacity(class_scope.len() + 1);
                    scope.push(JTypeVarOwner::Method(m.id));
                    if !m.access.is_static() {
                        scope.extend_from_slice(class_scope);
                    }
                    for tp in &mut m.type_params {
                        for b in &mut tp.bounds {
                            changed |= erase_if_out_of_scope(cx, b, &scope);
                        }
                        tp.bounds.retain(|b| {
                            !matches!(b, JType::Class { ty, args, outer: None } if *ty == object && args.is_empty())
                        });
                    }
                    changed |= erase_if_out_of_scope(cx, &mut m.ret, &scope);
                    for th in &mut m.throws {
                        changed |= erase_if_out_of_scope(cx, th, &scope);
                    }
                    for local in &mut m.body.locals {
                        changed |= erase_if_out_of_scope(cx, &mut local.ty, &scope);
                    }
                    changed |= erase_stmts_out_of_scope(cx, &mut m.body.stmts, &scope);
                }
                MemberAst::Synth(_) | MemberAst::Class(_) => {}
            }
        }
    }
    for i in 0..ast.classes.len() {
        changed |= follow_raw_header(cx, ast, i);
    }
    changed
}

/// Brings the members of class `at` of `ast` in line with its header where a supertype that
/// names an out-of-scope type variable now prints raw: the plan judged them against the
/// generic one (`docs/DECOMPILE.md` §9, headers and overrides). A raw supertype's methods
/// are erased (JLS §4.8), so what overrides something prints its descriptor's types, and a
/// bridge javac wrote through the generic supertype prints. Returns whether anything changed.
fn follow_raw_header(cx: &Cx<'_, '_>, ast: &mut UnitAst, at: usize) -> bool {
    let Some(hierarchy) = cx.plan.hierarchy() else {
        return false;
    };
    let s = cx.program.symbols();
    let Some(c) = ast.classes.get_mut(at) else {
        return false;
    };
    let Some(info) = cx.info(c.id).filter(|i| i.outer.is_some() && !i.erased) else {
        return false;
    };
    if c.hidden.is_some() {
        return false;
    }
    let printed: Vec<&JType> = c.superclass.iter().chain(&c.interfaces).collect();
    let raw = |t: &JType| matches!(t, JType::Class { args, .. } if args.is_empty());
    let dropped = printed.iter().any(|t| raw(t))
        && crate::skeleton::header(cx, info).is_some_and(|(_, sup, ifs)| {
            let planned: Vec<&JType> = sup.iter().chain(&ifs).collect();
            planned.len() == printed.len()
                && planned.iter().zip(&printed).any(|(p, t)| raw(t) && !raw(p))
        });
    if !dropped {
        return false;
    }
    let mut changed = false;
    // The raw supertypes beside the generic ones left: seen one way again, where the class
    // can write that.
    if let Some(g) = cx.sigs.class(c.ty) {
        let keep = |t: &dexrs_types::Type, p: Option<&JType>| {
            if p.is_some_and(raw) {
                t.raw()
            } else {
                t.clone()
            }
        };
        let left = dexrs_types::ClassGeneric {
            superclass: g
                .superclass
                .as_ref()
                .map(|t| keep(t, c.superclass.as_ref())),
            interfaces: g
                .interfaces
                .iter()
                .enumerate()
                .map(|(i, t)| keep(t, c.interfaces.get(i)))
                .collect(),
            ..g.clone()
        };
        let mut sigs = cx.sigs.clone();
        sigs.replace_class(left.clone());
        if let Ok(g) = crate::plan::headers::reconcile(cx.program, &mut sigs, left) {
            let one = |t: &dexrs_types::Type| crate::skeleton::source_type(cx, t);
            let sup = g.superclass.as_ref().and_then(one);
            let ifs: Option<Vec<JType>> = g.interfaces.iter().map(one).collect();
            if let (Some(sup), Some(ifs)) = (sup, ifs) {
                if c.superclass.as_ref() != Some(&sup) || c.interfaces != ifs {
                    c.superclass = Some(sup);
                    c.interfaces = ifs;
                    changed = true;
                }
            }
        }
    }
    for member in &mut c.members {
        let MemberAst::Method(m) = member else {
            continue;
        };
        if m.kind != MethodKind::Instance
            || m.access.is_private()
            || !m.type_params.is_empty()
            || cx.program.overridden_by(m.id).is_empty()
        {
            continue;
        }
        let Some(proto) = s.get_method(m.id).and_then(|x| s.get_proto(x.proto)) else {
            continue;
        };
        if m.hidden.as_ref().is_some_and(|h| h.why == HideKind::Bridge)
            && hierarchy
                .hidden
                .get(&m.id)
                .is_some_and(|h| !crate::skeleton::same_params(cx.program, m.id, h.target))
        {
            m.hidden = None;
            changed = true;
        }
        if m.hidden.is_some() || m.params.len() != proto.params.len() {
            continue;
        }
        let mut set = |t: &mut JType, erased: JType| {
            if *t != erased {
                *t = erased;
                changed = true;
            }
        };
        set(&mut m.ret, crate::names::jtype_of(s, proto.ret));
        // The parameters the plan gave the supertype's narrower types: the body took them
        // for casts already made, which its reads make again.
        let narrowed = hierarchy.narrowed.contains_key(&m.id);
        let assigned: HashSet<LocalId> = if narrowed {
            walk::find_exprs(&m.body.stmts, |e| matches!(e.kind, ExprKind::Assign { .. }))
                .items
                .into_iter()
                .filter_map(|e| match &e.kind {
                    ExprKind::Assign { target, .. } => match target.kind {
                        ExprKind::Local(l) => Some(l),
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        } else {
            HashSet::new()
        };
        let mut casts: HashMap<LocalId, JType> = HashMap::new();
        for (p, &t) in m.params.iter().zip(&proto.params) {
            if assigned.contains(&p.local) {
                continue;
            }
            if let Some(l) = m.body.local_mut(p.local) {
                let erased = crate::names::jtype_of(s, t);
                if narrowed && l.ty != erased {
                    casts.insert(p.local, l.ty.clone());
                }
                set(&mut l.ty, erased);
            }
        }
        if !casts.is_empty() {
            let types: HashMap<LocalId, JType> = m
                .params
                .iter()
                .filter_map(|p| Some((p.local, m.body.local(p.local)?.ty.clone())))
                .collect();
            walk::rewrite_exprs(&mut m.body.stmts, |e| {
                let ExprKind::Local(l) = e.kind else {
                    return false;
                };
                let (Some(to), Some(from)) = (casts.get(&l), types.get(&l)) else {
                    return false;
                };
                let read = Expr {
                    ty: from.clone(),
                    ..e.clone()
                };
                *e = Expr::new(
                    ExprKind::Cast {
                        ty: to.clone(),
                        e: Box::new(read),
                    },
                    to.clone(),
                    None,
                );
                true
            });
        }
    }
    changed
}

/// The lexical `JTypeVarOwner`s in scope at each reachable non-hidden class of `ast` after
/// placement (JLS §6.3): a class's own owner plus, when it is a non-static `Class`, its
/// enclosing class or method's scope.
fn lexical_class_scopes(ast: &UnitAst) -> BTreeMap<ClassId, Vec<JTypeVarOwner>> {
    let by_id: BTreeMap<ClassId, usize> = ast
        .classes
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id, i))
        .collect();
    let mut out: BTreeMap<ClassId, Vec<JTypeVarOwner>> = BTreeMap::new();
    // Whether the class is a member too: only a member class can be `static`, whatever flags
    // kotlinc gives a local or anonymous one.
    let mut stack: Vec<(ClassId, Vec<JTypeVarOwner>, bool)> = vec![(ast.top, Vec::new(), true)];
    while let Some((id, enclosing, member)) = stack.pop() {
        if out.contains_key(&id) {
            continue;
        }
        let Some(c) = by_id.get(&id).and_then(|&i| ast.classes.get(i)) else {
            continue;
        };
        if c.hidden.is_some() {
            continue;
        }
        let mut class_scope = Vec::with_capacity(enclosing.len() + 1);
        class_scope.push(JTypeVarOwner::Class(c.ty));
        if !(member && c.access.is_static()) && c.kind == JClassKind::Class {
            class_scope.extend_from_slice(&enclosing);
        }
        for m in &c.members {
            match m {
                MemberAst::Class(child) => {
                    stack.push((*child, class_scope.clone(), true));
                }
                MemberAst::Method(m) => {
                    let mut method_scope = Vec::with_capacity(class_scope.len() + 1);
                    method_scope.push(JTypeVarOwner::Method(m.id));
                    if !m.access.is_static() {
                        method_scope.extend_from_slice(&class_scope);
                    }
                    for s in
                        walk::find_stmts(&m.body.stmts, |s| matches!(s, Stmt::LocalClass(_))).items
                    {
                        if let Stmt::LocalClass(child) = s {
                            stack.push((*child, method_scope.clone(), false));
                        }
                    }
                    for e in walk::find_exprs(&m.body.stmts, |e| {
                        matches!(e.kind, ExprKind::New { body: Some(_), .. })
                    })
                    .items
                    {
                        if let ExprKind::New {
                            body: Some(child), ..
                        } = e.kind
                        {
                            stack.push((child, method_scope.clone(), false));
                        }
                    }
                }
                MemberAst::Field(f) => {
                    if let Some(init) = &f.init {
                        let field_scope = if f.access.is_static() {
                            Vec::new()
                        } else {
                            class_scope.clone()
                        };
                        walk::for_each_expr_in(init, &mut |e| {
                            if let ExprKind::New {
                                body: Some(child), ..
                            } = e.kind
                            {
                                stack.push((child, field_scope.clone(), false));
                            }
                        });
                    }
                }
                MemberAst::Synth(_) => {}
            }
        }
        for ec in c.enum_constants_in_order() {
            if let Some(child) = ec.body() {
                stack.push((child, Vec::new(), false));
            }
        }
        out.insert(id, class_scope);
    }
    out
}

fn has_out_of_scope_var(t: &JType, scope: &[JTypeVarOwner], depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    match t {
        JType::Prim(_) | JType::Null => false,
        JType::TypeVar { owner, .. } => *owner != JTypeVarOwner::Synth && !scope.contains(owner),
        JType::Array(c) => has_out_of_scope_var(c, scope, depth + 1),
        JType::Class { args, outer, .. } => {
            outer
                .as_deref()
                .is_some_and(|o| has_out_of_scope_var(o, scope, depth + 1))
                || args.iter().any(|a| {
                    a.ty()
                        .is_some_and(|x| has_out_of_scope_var(x, scope, depth + 1))
                })
        }
        JType::Wildcard(a) => a
            .ty()
            .is_some_and(|x| has_out_of_scope_var(x, scope, depth + 1)),
        JType::Intersection(parts) => parts
            .iter()
            .any(|p| has_out_of_scope_var(p, scope, depth + 1)),
    }
}

fn erase_jtype(cx: &Cx<'_, '_>, t: &JType, depth: usize) -> JType {
    if depth > walk::WALK_DEPTH {
        return JType::class(cx.program.object_type());
    }
    match t {
        JType::Prim(_) | JType::Null => t.clone(),
        JType::Class { ty, .. } => JType::class(*ty),
        JType::Array(c) => JType::Array(Box::new(erase_jtype(cx, c, depth + 1))),
        JType::TypeVar { owner, index, .. } => {
            let tv_owner = match *owner {
                JTypeVarOwner::Class(c) => Some(TypeVarOwner::Class(c)),
                JTypeVarOwner::Method(m) => Some(TypeVarOwner::Method(m)),
                JTypeVarOwner::Synth => None,
            };
            tv_owner
                .and_then(|o| {
                    let erased = cx.sigs.erasure(
                        cx.program,
                        &Type::TypeVar(TypeVar {
                            owner: o,
                            index: *index,
                        }),
                    );
                    crate::skeleton::source_type(cx, &erased)
                })
                .unwrap_or_else(|| JType::class(cx.program.object_type()))
        }
        JType::Wildcard(a) => a.ty().map_or_else(
            || JType::class(cx.program.object_type()),
            |x| erase_jtype(cx, x, depth + 1),
        ),
        JType::Intersection(parts) => parts.first().map_or_else(
            || JType::class(cx.program.object_type()),
            |p| erase_jtype(cx, p, depth + 1),
        ),
    }
}

fn erase_if_out_of_scope(cx: &Cx<'_, '_>, t: &mut JType, scope: &[JTypeVarOwner]) -> bool {
    if !has_out_of_scope_var(t, scope, 0) {
        return false;
    }
    *t = erase_jtype(cx, t, 0);
    true
}

fn erase_one_expr_out_of_scope(cx: &Cx<'_, '_>, x: &mut Expr, scope: &[JTypeVarOwner]) -> bool {
    let mut ch = erase_if_out_of_scope(cx, &mut x.ty, scope);
    match &mut x.kind {
        ExprKind::Cast { ty, .. }
        | ExprKind::New { ty, .. }
        | ExprKind::NewArray { ty, .. }
        | ExprKind::InstanceOf { ty, .. } => {
            ch |= erase_if_out_of_scope(cx, ty, scope);
        }
        ExprKind::Call { type_args, .. }
        | ExprKind::ExternCall { type_args, .. }
        | ExprKind::MethodRef { type_args, .. }
            if type_args.iter().any(|t| has_out_of_scope_var(t, scope, 0)) =>
        {
            type_args.clear();
            ch = true;
        }
        _ => {}
    }
    ch
}

fn erase_expr_out_of_scope(cx: &Cx<'_, '_>, e: &mut Expr, scope: &[JTypeVarOwner]) -> bool {
    walk::rewrite_expr_tree(e, |x| erase_one_expr_out_of_scope(cx, x, scope)).changed
}

fn erase_stmts_out_of_scope(
    cx: &Cx<'_, '_>,
    stmts: &mut Vec<Stmt>,
    scope: &[JTypeVarOwner],
) -> bool {
    walk::rewrite_exprs(stmts, |x| erase_one_expr_out_of_scope(cx, x, scope)).changed
}

/// The comment of an anonymous class finish places as a member class (followed by the
/// anonymous-classes pass's reason for not inlining it, `docs/DECOMPILE.md` §9).
const ANONYMOUS_AS_MEMBER: &str = "anonymous class placed as a member by dex-rs";

/// The reason a constructor drops for when a pass placed its class in a method although
/// the class is named outside its enclosing class.
pub(crate) const NAMED_OUTSIDE: &str = "no Java form: class named outside its enclosing class";

/// The failures that keep a class the alias table makes a member out of a method body
/// (`docs/DECOMPILE.md` §9, §10 step 3): a local or anonymous class that code outside its
/// enclosing class names (another unit's field type, a cast) can only be a member, which
/// those references print as `Outer.Name`, but a pass may still have placed it as a local
/// class or at its creation site, folding the captures that a member class keeps as
/// constructor parameters. Each such class's first constructor that still has a body (tier
/// 1 or 2) drops a tier, so that the class passes, which take a class only when all its
/// constructors are structured, leave it as it is; finish then places it as a member,
/// its captures explicit and its code unchanged.
fn named_outside_placed(cx: &Cx<'_, '_>, ast: &UnitAst, states: &[MethodState]) -> Vec<Failure> {
    let named: HashSet<ClassId> = cx
        .classes
        .iter()
        .filter(|i| {
            i.nesting == ClassNesting::Member
                && matches!(i.declared, ClassNesting::Local | ClassNesting::Anonymous)
        })
        .map(|i| i.def.id)
        .collect();
    if named.is_empty() {
        return Vec::new();
    }
    let mut min_ctor: HashMap<ClassId, MethodId> = HashMap::new();
    for st in states {
        if st.kind == MethodKind::Constructor
            && st.has_code
            && st.tier <= Tier::Statement
            && named.contains(&st.class)
        {
            min_ctor
                .entry(st.class)
                .and_modify(|cur| {
                    if st.id < *cur {
                        *cur = st.id;
                    }
                })
                .or_insert(st.id);
        }
    }
    let mut out = Vec::new();
    for id in placed_in_bodies(ast, false) {
        if let Some(&m) = min_ctor.get(&id) {
            out.push(Failure::new(m, NAMED_OUTSIDE, false));
        }
    }
    out
}

/// The classes some code of the unit places, whether the top-level class reaches that code
/// or not: the member classes of every class that is not hidden, and what
/// [`placed_in_bodies`] finds, enum constants' bodies included.
fn placed_anywhere(ast: &UnitAst) -> BTreeSet<ClassId> {
    let mut out = placed_in_bodies(ast, true);
    for c in ast.classes.iter().filter(|c| c.hidden.is_none()) {
        for m in &c.members {
            if let MemberAst::Class(x) = m {
                out.insert(*x);
            }
        }
    }
    out
}

/// The classes the code of the unit declares in a body, reachable from the top-level class
/// or not: the local class declarations and anonymous class bodies in the printed methods,
/// synthesised methods and field initialisers of every class that is not hidden, and in
/// its enum constants' arguments; with `constants`, the enum constants' bodies too.
fn placed_in_bodies(ast: &UnitAst, constants: bool) -> BTreeSet<ClassId> {
    fn in_body(stmts: &[Stmt], out: &mut BTreeSet<ClassId>) {
        walk::for_each_stmt(stmts, &mut |s| {
            if let Stmt::LocalClass(c) = s {
                out.insert(*c);
            }
        });
        walk::for_each_expr(stmts, &mut |e| {
            if let ExprKind::New { body: Some(c), .. } = &e.kind {
                out.insert(*c);
            }
        });
    }
    fn in_expr(e: &dexrs_ast::Expr, out: &mut BTreeSet<ClassId>) {
        walk::for_each_expr_in(e, &mut |x| {
            if let ExprKind::New { body: Some(c), .. } = &x.kind {
                out.insert(*c);
            }
        });
    }
    let mut out = BTreeSet::new();
    for c in ast.classes.iter().filter(|c| c.hidden.is_none()) {
        for m in &c.members {
            match m {
                MemberAst::Method(x) if x.hidden.is_none() => in_body(&x.body.stmts, &mut out),
                MemberAst::Synth(x) => in_body(&x.body.stmts, &mut out),
                MemberAst::Field(f) if f.hidden.is_none() => {
                    if let Some(init) = &f.init {
                        in_expr(init, &mut out);
                    }
                }
                MemberAst::Method(_) | MemberAst::Field(_) | MemberAst::Class(_) => {}
            }
        }
        for k in c.enum_constants_in_order() {
            if constants {
                if let Some(b) = k.body() {
                    out.insert(b);
                }
            }
            for a in k.args() {
                in_expr(a, &mut out);
            }
        }
    }
    out
}

/// Gives every enum constant whose field the plan renamed (an R8-renamed field named
/// after the name its `<clinit>` passes, `docs/DECOMPILE.md` §2) the declaration comment
/// `renamed from: <original>` that a renamed field's declaration prints.
/// `invoke-super java.lang.Object.hashCode()` on an object other than `this` (the gemalto
/// obfuscator's identity hash), in a method of a class whose superclass is
/// `java.lang.Object` (so the call runs `Object.hashCode()`, ART resolving `invoke-super`
/// through the calling class's superclass): `System.identityHashCode(Objects
/// .requireNonNull(x))`, the same identity hash and the same `NullPointerException` on a
/// `null` `x` (`docs/DECOMPILE.md` §10). Only in a Java unit, in a method body without
/// lambdas (a lambda's code may come from another class), when the program names
/// `java.lang.System` and `java.util.Objects`; anything else stays raw.
fn identity_hashes(cx: &Cx<'_, '_>, ast: &mut UnitAst) {
    if ast.kotlin.is_some() {
        return;
    }
    let s = cx.program.symbols();
    let object = cx.program.object_type();
    let (Some(system), Some(objects)) = (
        s.lookup_type("Ljava/lang/System;"),
        s.lookup_type("Ljava/util/Objects;"),
    ) else {
        return;
    };
    let hash_code = s.lookup_method_desc("Ljava/lang/Object;->hashCode()I");
    let is_identity_hash = |e: &Expr| match &e.kind {
        ExprKind::Call {
            kind: InvokeKind::Super,
            recv: Some(r),
            target: InvokeTarget::Method(m),
            args,
            ..
        } => Some(*m) == hash_code && args.is_empty() && !is_this_like(r),
        ExprKind::ExternCall {
            kind: InvokeKind::Super,
            recv: Some(r),
            class,
            name,
            descriptor,
            args,
            ..
        } => {
            *class == object
                && &**name == "hashCode"
                && &**descriptor == "()I"
                && args.is_empty()
                && !is_this_like(r)
        }
        _ => false,
    };
    for c in &mut ast.classes {
        if cx.program.class(c.ty).and_then(|d| d.superclass) != Some(object) {
            continue;
        }
        for m in c.members.iter_mut().filter_map(|x| match x {
            MemberAst::Method(m) => Some(m),
            _ => None,
        }) {
            let found = walk::find_exprs(&m.body.stmts, |e| {
                is_identity_hash(e) || matches!(e.kind, ExprKind::Lambda { .. })
            });
            if found.walked.truncated
                || found.items.is_empty()
                || found
                    .items
                    .iter()
                    .any(|e| matches!(e.kind, ExprKind::Lambda { .. }))
            {
                continue;
            }
            walk::rewrite_exprs(&mut m.body.stmts, |e| {
                if !is_identity_hash(e) {
                    return false;
                }
                let (ExprKind::Call { recv: Some(r), .. }
                | ExprKind::ExternCall { recv: Some(r), .. }) = &mut e.kind
                else {
                    return false;
                };
                let x = std::mem::replace(&mut **r, Expr::lit(Literal::Null, JType::Null));
                let ty = x.ty.clone();
                let checked = Expr::synth(
                    ExprKind::ExternCall {
                        class: objects,
                        name: "requireNonNull".into(),
                        descriptor: "(Ljava/lang/Object;)Ljava/lang/Object;".into(),
                        kind: InvokeKind::Static,
                        recv: None,
                        args: vec![x],
                        type_args: Vec::new(),
                    },
                    ty,
                );
                let prov = e.prov;
                let mut hash = Expr::synth(
                    ExprKind::ExternCall {
                        class: system,
                        name: "identityHashCode".into(),
                        descriptor: "(Ljava/lang/Object;)I".into(),
                        kind: InvokeKind::Static,
                        recv: None,
                        args: vec![checked],
                        type_args: Vec::new(),
                    },
                    JType::INT,
                );
                hash.prov = prov;
                *e = hash;
                true
            });
        }
    }
}

/// Whether `e` is `this`, `super`, `Outer.this` or `Outer.super`.
const fn is_this_like(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::This | ExprKind::Super | ExprKind::OuterThis(_) | ExprKind::OuterSuper(_)
    )
}

fn renamed_constants(cx: &Cx<'_, '_>, ast: &mut UnitAst) {
    let aliases = cx.plan.aliases();
    for c in &mut ast.classes {
        for k in &mut c.enum_constants {
            let Some(orig) = aliases
                .field(k.field)
                .and_then(|a| a.renamed_from.as_deref())
            else {
                continue;
            };
            let text = format!("renamed from: {orig}");
            if !k.comments.iter().any(|t| **t == *text) {
                k.comments.push(text.into());
            }
        }
    }
}

/// The classes of the unit whose code (their methods, synthesised methods and field
/// initialisers) reads an enclosing instance (`Outer.this`, `Outer.super`), or the code of a
/// class nested in which (which prints inside it: an anonymous class at a creation site in its
/// code, a local class of one of its methods, a member class) reads one of a class enclosing
/// it: the inner-classes pass reads `this.this$1.this$0` of a nested class as `Outer.this`,
/// which only an inner class has. One walk of every class's code, then, for each instance a
/// class reads, its at most 64 enclosing classes by `parents` that the instance's class lies
/// outside of (it is neither one of them nor nested in it).
fn outer_instance_needed(parents: &HashMap<TypeId, TypeId>, ast: &UnitAst) -> HashSet<TypeId> {
    let mut out = HashSet::new();
    let mut reads = Vec::new();
    let mut around = Vec::with_capacity(65);
    for k in &ast.classes {
        reads.clear();
        outer_instances_read(k, &mut reads);
        if reads.is_empty() {
            continue;
        }
        reads.sort_unstable();
        reads.dedup();
        out.insert(k.ty);
        for &t in &reads {
            // `t` and the classes it is nested in, which do not lie outside it.
            around.clear();
            around.push(t);
            let mut cur = t;
            for _ in 0..64 {
                let Some(next) = parents.get(&cur).copied() else {
                    break;
                };
                around.push(next);
                cur = next;
            }
            let mut cur = k.ty;
            for _ in 0..64 {
                let Some(next) = parents.get(&cur).copied() else {
                    break;
                };
                if !around.contains(&next) {
                    out.insert(next);
                }
                cur = next;
            }
        }
    }
    out
}

/// Appends the enclosing instances `T.this` (or `T.super`) the code of class `c` reads into `out`.
fn outer_instances_read(c: &ClassAst, out: &mut Vec<TypeId>) {
    let mut look = |e: &Expr| {
        if let ExprKind::OuterThis(t) | ExprKind::OuterSuper(t) = e.kind {
            out.push(t);
        }
    };
    for m in &c.members {
        match m {
            MemberAst::Method(x) => {
                walk::for_each_expr(&x.body.stmts, &mut look);
            }
            MemberAst::Synth(x) => {
                walk::for_each_expr(&x.body.stmts, &mut look);
            }
            MemberAst::Field(f) => {
                if let Some(init) = &f.init {
                    walk::for_each_expr_in(init, &mut look);
                }
            }
            MemberAst::Class(_) => {}
        }
    }
}

/// Whether method `m` names class `ty` where a local class of its body is not in scope: its
/// return type, parameters and `throws` clause, or the arguments of its constructor call.
fn names_before_body(m: &MethodAst, ty: TypeId) -> bool {
    let tys = BTreeSet::from([ty]);
    let params = m.params.iter().filter_map(|p| m.body.local(p.local));
    if names_type(&m.ret, &tys)
        || m.throws.iter().any(|t| names_type(t, &tys))
        || params.into_iter().any(|d| names_type(&d.ty, &tys))
    {
        return true;
    }
    let Some(call) = m
        .body
        .stmts
        .iter()
        .position(|s| matches!(s, Stmt::CtorCall { .. }))
    else {
        return false;
    };
    let mut hit = false;
    let before = m.body.stmts.get(..=call).unwrap_or(&[]);
    let w = walk::for_each_expr(before, &mut |e| {
        hit |= names_type(&e.ty, &tys)
            || match &e.kind {
                ExprKind::New { ty: t, .. }
                | ExprKind::Cast { ty: t, .. }
                | ExprKind::ClassLit(t) => names_type(t, &tys),
                _ => false,
            };
    });
    hit || w.truncated
}

/// Whether a static member of class `c` creates an instance of `c` (kotlinc's `INSTANCE` of
/// a lambda class without captures): a local class has no static context that may (JLS
/// §15.9.2), so it stays a member class.
fn creates_itself_statically(c: &ClassAst) -> bool {
    let news = |e: &Expr| matches!(&e.kind, ExprKind::New { ty, body: None, .. } if ty.class_id() == Some(c.ty));
    c.members.iter().any(|m| {
        let mut hit = false;
        let mut note = |e: &Expr| hit |= news(e);
        let walked = match m {
            MemberAst::Field(f) if f.hidden.is_none() && f.access.is_static() => match &f.init {
                Some(init) => walk::for_each_expr_in(init, &mut note),
                None => return false,
            },
            MemberAst::Method(m) if m.hidden.is_none() && m.kind.is_static() => {
                walk::for_each_expr(&m.body.stmts, &mut note)
            }
            _ => return false,
        };
        hit || walked.truncated
    })
}

/// The classes of `locals` (each with the method it would go into as a local class) that a
/// name written outside that method goes through: a class nested in one of them is named
/// there, `Local.Nested`, which only a member class allows. `parents` gives the class each
/// class of the unit is nested in.
fn named_through(
    ast: &UnitAst,
    symbols: &Symbols,
    parents: &HashMap<TypeId, TypeId>,
    locals: &[(ClassId, MethodId)],
) -> HashSet<ClassId> {
    let mut out = HashSet::new();
    let method_of: HashMap<ClassId, MethodId> = locals.iter().copied().collect();
    let into: HashMap<TypeId, (ClassId, MethodId)> = ast
        .classes
        .iter()
        .filter_map(|c| Some((c.ty, (c.id, *method_of.get(&c.id)?))))
        .collect();
    // The enclosing classes of each class, itself first.
    let chain = |ty: TypeId| {
        let mut v = vec![ty];
        let mut at = ty;
        while let Some(&o) = parents.get(&at) {
            if v.len() >= 64 || v.contains(&o) {
                break;
            }
            v.push(o);
            at = o;
        }
        v
    };
    let chains: Vec<Vec<TypeId>> = ast.classes.iter().map(|c| chain(c.ty)).collect();
    let nested: Vec<(ClassId, TypeId, &Vec<TypeId>)> = ast
        .classes
        .iter()
        .zip(&chains)
        .filter(|(c, v)| c.hidden.is_none() && v.iter().skip(1).any(|o| into.contains_key(o)))
        .map(|(c, v)| (c.id, c.ty, v))
        .collect();
    if nested.is_empty() {
        return out;
    }
    let ids: Vec<ClassId> = nested.iter().map(|(id, _, _)| *id).collect();
    let index = FastPlacementIndex::build(ast, symbols, &ids);
    for (_, ty, v) in nested {
        let Some(sites) = index.type_referrers.get(&ty) else {
            continue;
        };
        for o in v.iter().skip(1) {
            let Some(&(id, m)) = into.get(o) else {
                continue;
            };
            let outside = sites.iter().any(|site| {
                let (ci, own) = match *site {
                    RefSite::ClassBase(ci) => (ci, false),
                    RefSite::Method(ci, x) => (ci, x == m),
                };
                !own && chains.get(ci).is_none_or(|w| !w.contains(o))
            });
            if outside {
                out.insert(id);
            }
        }
    }
    out
}

/// Whether method `m` prints with a body and is the only printed code naming class `id`
/// (the class's own code aside).
fn only_named_in(cx: &Cx<'_, '_>, ast: &mut UnitAst, id: ClassId, m: MethodId) -> bool {
    let Some((_, method)) = ast.method(m) else {
        return false;
    };
    if method.hidden.is_some() || method.has_no_body() {
        return false;
    }
    let probe = HiddenReason::new(HideKind::Pass("placement probe"));
    if !hide::hide(ast, MemberKey::Method(m), probe) {
        return false;
    }
    let refs = printed_refs_without(ast, cx.program.symbols(), MemberKey::Class(id));
    hide::unhide(ast, MemberKey::Method(m));
    !refs.truncated && !refs.refers_to(ast, MemberKey::Class(id))
}

/// Incremental class reachability from `ast.top` for the unreachable-class placement loop in
/// [`place`]. Maintains the exact reachability set of [`printed_classes`] across edge additions
/// (`MemberAst::Class`) in `O(V + E)` total time.
struct ReachGraph {
    out: Vec<Vec<usize>>,
    reached: Vec<bool>,
    queue: Vec<usize>,
}

impl ReachGraph {
    fn build(ast: &UnitAst, by_id: &HashMap<ClassId, usize>) -> Self {
        let n = ast.classes.len();
        let mut out = vec![Vec::new(); n];
        for (ci, c) in ast.classes.iter().enumerate() {
            // Match `classes_by_id`: first occurrence per `ClassId`.
            if by_id.get(&c.id).copied() != Some(ci) {
                continue;
            }
            let Some(edges) = out.get_mut(ci) else {
                continue;
            };
            let mut add = |target: ClassId| {
                if let Some(&ti) = by_id.get(&target) {
                    edges.push(ti);
                }
            };
            for m in &c.members {
                match m {
                    MemberAst::Class(inner) => {
                        if by_id
                            .get(inner)
                            .and_then(|&ti| ast.classes.get(ti))
                            .is_some_and(|k| k.hidden.is_none())
                        {
                            add(*inner);
                        }
                    }
                    MemberAst::Method(x) if x.hidden.is_none() => {
                        collect_placed_stmts(&x.body.stmts, 0, &mut add);
                        if let Some(kf) = &x.kotlin {
                            for p in &kf.params {
                                if let Some(d) = &p.default {
                                    collect_placed_expr(d, 0, &mut add);
                                }
                            }
                        }
                    }
                    MemberAst::Synth(s) => collect_placed_stmts(&s.body.stmts, 0, &mut add),
                    MemberAst::Field(f) if f.hidden.is_none() => {
                        if let Some(init) = &f.init {
                            collect_placed_expr(init, 0, &mut add);
                        }
                    }
                    MemberAst::Method(_) | MemberAst::Field(_) => {}
                }
            }
            for k in c.enum_constants_in_order() {
                if let Some(b) = k.body() {
                    add(b);
                }
                for a in k.args() {
                    collect_placed_expr(a, 0, &mut add);
                }
            }
            if let Some(kd) = &c.kotlin {
                if let Some(comp) = kd.companion {
                    if by_id
                        .get(&comp)
                        .and_then(|&ti| ast.classes.get(ti))
                        .is_some_and(|k| k.hidden.is_none())
                    {
                        add(comp);
                    }
                }
                if let Some(primary) = &kd.primary {
                    for p in &primary.params {
                        if let Some(d) = &p.default {
                            collect_placed_expr(d, 0, &mut add);
                        }
                    }
                    if let Some(deleg) = &primary.delegation {
                        for e in deleg {
                            collect_placed_expr(e, 0, &mut add);
                        }
                    }
                }
                for prop in &kd.properties {
                    if let Some(e) = &prop.init {
                        collect_placed_expr(e, 0, &mut add);
                    }
                    if let Some(e) = &prop.delegate {
                        collect_placed_expr(e, 0, &mut add);
                    }
                    if let Some(b) = &prop.get_body {
                        collect_placed_stmts(&b.stmts, 0, &mut add);
                    }
                    if let Some(b) = &prop.set_body {
                        collect_placed_stmts(&b.stmts, 0, &mut add);
                    }
                }
                for init in &kd.init_order {
                    if let KInit::Block(stmts) = init {
                        collect_placed_stmts(stmts, 0, &mut add);
                    }
                }
            }
        }
        let mut rg = Self {
            out,
            reached: vec![false; n],
            queue: Vec::new(),
        };
        if let Some(&top_idx) = by_id.get(&ast.top) {
            if ast.classes.get(top_idx).is_some_and(|c| c.hidden.is_none()) {
                rg.propagate_from(top_idx);
            }
        }
        rg
    }

    fn is_reached(&self, idx: usize) -> bool {
        self.reached.get(idx).copied().unwrap_or(false)
    }

    fn add_edge_and_propagate(&mut self, from: usize, to: usize) {
        if let Some(edges) = self.out.get_mut(from) {
            edges.push(to);
        }
        if self.is_reached(from) {
            self.propagate_from(to);
        }
    }

    fn propagate_from(&mut self, start: usize) {
        if self.is_reached(start) {
            return;
        }
        if let Some(slot) = self.reached.get_mut(start) {
            *slot = true;
        }
        self.queue.clear();
        self.queue.push(start);
        while let Some(cur) = self.queue.pop() {
            let len = self.out.get(cur).map_or(0, Vec::len);
            for i in 0..len {
                let Some(&next) = self.out.get(cur).and_then(|v| v.get(i)) else {
                    continue;
                };
                if let Some(slot) = self.reached.get_mut(next) {
                    if !*slot {
                        *slot = true;
                        self.queue.push(next);
                    }
                }
            }
        }
    }
}

fn collect_placed_stmts(stmts: &[Stmt], depth: usize, out: &mut impl FnMut(ClassId)) {
    if depth > walk::WALK_DEPTH {
        return;
    }
    for s in stmts {
        if let Stmt::LocalClass(c) = s {
            out(*c);
        }
        walk::stmt_parts(s, &mut |p| match p {
            walk::Part::Stmts(list) => collect_placed_stmts(list, depth + 1, out),
            walk::Part::Expr(e) => collect_placed_expr(e, depth + 1, out),
        });
    }
}

fn collect_placed_expr(e: &Expr, depth: usize, out: &mut impl FnMut(ClassId)) {
    if depth > walk::WALK_DEPTH {
        return;
    }
    if let ExprKind::New { body: Some(c), .. } = &e.kind {
        out(*c);
    }
    walk::expr_parts(e, &mut |p| match p {
        walk::Part::Expr(x) => collect_placed_expr(x, depth + 1, out),
        walk::Part::Stmts(list) => collect_placed_stmts(list, depth + 1, out),
    });
}

/// A class-level or method-level site that references a target type, places a target class,
/// or truncated during AST walking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RefSite {
    ClassBase(usize),
    Method(usize, MethodId),
}

/// A directed edge into a class in the placement reachability graph, stored reversed so
/// reachability from `top` avoiding `(skip_class, skip_method)` can be answered by reverse
/// BFS along parent pointers (`O(depth)` instead of `O(V + E)` forward BFS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParentEdge {
    /// Visible `MemberAst::Class(child)` in `parent_idx`.
    Member(usize),
    /// Non-method placement (field init, synth, enum constant, Kotlin companion/properties/init).
    Other(usize),
    /// Placement inside non-hidden method `method` of `parent_idx`.
    Method(usize, MethodId),
}

/// Reusable scratch buffers for zero-allocation reverse BFS in [`FastPlacementIndex`].
struct BfsScratch {
    visited_epoch: Vec<u32>,
    epoch: u32,
    queue: Vec<usize>,
}

impl BfsScratch {
    fn new(n_classes: usize) -> Self {
        Self {
            visited_epoch: vec![0; n_classes],
            epoch: 0,
            queue: Vec::new(),
        }
    }
}

/// Inverted-index + reverse-reachability replacement for `PlacementIndex`: builds in a single
/// linear AST walk (filtering to `targets` inline with zero per-method `BTreeSet` allocations),
/// answers `only_named_in` in `O(1)` when no other site references the class and `O(depth)`
/// via reverse BFS otherwise, and updates `move_to_local` in `O(in_degree)` instead of `O(V+M)`.
struct FastPlacementIndex {
    top_idx: Option<usize>,
    top_visible: bool,
    by_id: HashMap<ClassId, usize>,
    incoming: Vec<Vec<ParentEdge>>,
    truncated_sites: Vec<RefSite>,
    type_referrers: HashMap<TypeId, Vec<RefSite>>,
    placed_referrers: HashMap<ClassId, Vec<RefSite>>,
}

impl FastPlacementIndex {
    fn build(unit: &UnitAst, symbols: &Symbols, targets: &[ClassId]) -> Self {
        let n = unit.classes.len();
        let mut by_id: HashMap<ClassId, usize> = HashMap::with_capacity(n);
        for (i, c) in unit.classes.iter().enumerate() {
            by_id.entry(c.id).or_insert(i);
        }
        let target_ids: HashSet<ClassId> = targets.iter().copied().collect();
        let target_tys: HashSet<TypeId> = targets
            .iter()
            .filter_map(|id| {
                by_id
                    .get(id)
                    .and_then(|&i| unit.classes.get(i))
                    .map(|c| c.ty)
            })
            .collect();
        let top_idx = by_id.get(&unit.top).copied();
        let top_visible = top_idx
            .and_then(|i| unit.classes.get(i))
            .is_some_and(|c| c.hidden.is_none());

        let mut col = PlacementRefCollector {
            symbols,
            by_id: &by_id,
            target_ids: &target_ids,
            target_tys: &target_tys,
            incoming: vec![Vec::new(); n],
            truncated_sites: Vec::new(),
            type_referrers: HashMap::with_capacity(target_tys.len()),
            placed_referrers: HashMap::new(),
            cur_site: RefSite::ClassBase(0),
            cur_edge: ParentEdge::Other(0),
            cur_truncated: false,
        };

        for (ci, c) in unit.classes.iter().enumerate() {
            if by_id.get(&c.id).copied() != Some(ci) {
                continue;
            }
            col.cur_site = RefSite::ClassBase(ci);
            col.cur_edge = ParentEdge::Other(ci);
            col.cur_truncated = false;
            col.class_without_methods(unit, ci, c);
            if col.cur_truncated {
                col.truncated_sites.push(col.cur_site);
            }
            for member in &c.members {
                if let MemberAst::Method(x) = member {
                    if x.hidden.is_none() {
                        col.cur_site = RefSite::Method(ci, x.id);
                        col.cur_edge = ParentEdge::Method(ci, x.id);
                        col.cur_truncated = false;
                        col.method(x);
                        if col.cur_truncated {
                            col.truncated_sites.push(col.cur_site);
                        }
                    }
                }
            }
        }

        let PlacementRefCollector {
            incoming,
            truncated_sites,
            type_referrers,
            placed_referrers,
            ..
        } = col;

        Self {
            top_idx,
            top_visible,
            by_id,
            incoming,
            truncated_sites,
            type_referrers,
            placed_referrers,
        }
    }

    /// Exact equivalent of `dexrs_idioms::PlacementIndex::only_named_in`: returns `true` iff no
    /// class/method reachable from `top` (with class `id` and method `m` omitted) is truncated,
    /// references `id_ty`, or places `id`.
    fn only_named_in(
        &self,
        id: ClassId,
        id_ty: TypeId,
        m: MethodId,
        scratch: &mut BfsScratch,
    ) -> bool {
        if !self.top_visible {
            return true;
        }
        let skip_idx = self.by_id.get(&id).copied();
        let check_site = |site: RefSite| -> Option<usize> {
            match site {
                RefSite::ClassBase(ci) => (Some(ci) != skip_idx).then_some(ci),
                RefSite::Method(ci, mid) => (Some(ci) != skip_idx && mid != m).then_some(ci),
            }
        };
        for &site in &self.truncated_sites {
            if let Some(ci) = check_site(site) {
                if self.is_reachable_without(ci, skip_idx, m, scratch) {
                    return false;
                }
            }
        }
        if let Some(sites) = self.type_referrers.get(&id_ty) {
            for &site in sites {
                if let Some(ci) = check_site(site) {
                    if self.is_reachable_without(ci, skip_idx, m, scratch) {
                        return false;
                    }
                }
            }
        }
        if let Some(sites) = self.placed_referrers.get(&id) {
            for &site in sites {
                if let Some(ci) = check_site(site) {
                    if self.is_reachable_without(ci, skip_idx, m, scratch) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn is_reachable_without(
        &self,
        start_idx: usize,
        skip_idx: Option<usize>,
        skip_method: MethodId,
        scratch: &mut BfsScratch,
    ) -> bool {
        let Some(top_idx) = self.top_idx else {
            return false;
        };
        if !self.top_visible || Some(start_idx) == skip_idx || Some(top_idx) == skip_idx {
            return false;
        }
        if start_idx == top_idx {
            return true;
        }
        scratch.epoch = scratch.epoch.wrapping_add(1);
        if scratch.epoch == 0 {
            scratch.visited_epoch.fill(0);
            scratch.epoch = 1;
        }
        let g = scratch.epoch;
        scratch.queue.clear();
        if let Some(slot) = scratch.visited_epoch.get_mut(start_idx) {
            *slot = g;
        }
        scratch.queue.push(start_idx);
        while let Some(cur) = scratch.queue.pop() {
            let Some(edges) = self.incoming.get(cur) else {
                continue;
            };
            for &edge in edges {
                let parent = match edge {
                    ParentEdge::Member(p) | ParentEdge::Other(p) => p,
                    ParentEdge::Method(p, mid) => {
                        if mid == skip_method {
                            continue;
                        }
                        p
                    }
                };
                if Some(parent) == skip_idx {
                    continue;
                }
                if parent == top_idx {
                    return true;
                }
                if let Some(slot) = scratch.visited_epoch.get_mut(parent) {
                    if *slot != g {
                        *slot = g;
                        scratch.queue.push(parent);
                    }
                }
            }
        }
        false
    }

    /// Updates the graph after moving `id` from `MemberAst::Class(id)` into `Stmt::LocalClass(id)`
    /// inside method `m` (owned by class `method_owner_idx`).
    fn move_to_local(&mut self, id: ClassId, m: MethodId, method_owner_idx: usize) {
        if let Some(&id_idx) = self.by_id.get(&id) {
            if let Some(edges) = self.incoming.get_mut(id_idx) {
                edges.retain(|e| !matches!(e, ParentEdge::Member(_)));
                let new_edge = ParentEdge::Method(method_owner_idx, m);
                if !edges.contains(&new_edge) {
                    edges.push(new_edge);
                }
            }
        }
        let site = RefSite::Method(method_owner_idx, m);
        let list = self.placed_referrers.entry(id).or_default();
        if !list.contains(&site) {
            list.push(site);
        }
    }
}

struct PlacementRefCollector<'a> {
    symbols: &'a Symbols,
    by_id: &'a HashMap<ClassId, usize>,
    target_ids: &'a HashSet<ClassId>,
    target_tys: &'a HashSet<TypeId>,
    incoming: Vec<Vec<ParentEdge>>,
    truncated_sites: Vec<RefSite>,
    type_referrers: HashMap<TypeId, Vec<RefSite>>,
    placed_referrers: HashMap<ClassId, Vec<RefSite>>,
    cur_site: RefSite,
    cur_edge: ParentEdge,
    cur_truncated: bool,
}

impl PlacementRefCollector<'_> {
    fn note_type(&mut self, ty: TypeId) {
        if self.target_tys.contains(&ty) {
            let v = self.type_referrers.entry(ty).or_default();
            if v.last() != Some(&self.cur_site) {
                v.push(self.cur_site);
            }
        }
    }

    fn note_edge(&mut self, child: ClassId, edge: ParentEdge) {
        if let Some(&child_idx) = self.by_id.get(&child) {
            if let Some(list) = self.incoming.get_mut(child_idx) {
                if list.last() != Some(&edge) {
                    list.push(edge);
                }
            }
        }
    }

    fn note_placed(&mut self, child: ClassId) {
        self.note_edge(child, self.cur_edge);
        if self.target_ids.contains(&child) {
            let v = self.placed_referrers.entry(child).or_default();
            if v.last() != Some(&self.cur_site) {
                v.push(self.cur_site);
            }
        }
    }

    fn method_ref(&mut self, m: MethodId) {
        if let Some(s) = self.symbols.get_method(m) {
            self.note_type(s.class);
        }
    }

    fn field_ref(&mut self, f: FieldId) {
        if let Some(s) = self.symbols.get_field(f) {
            self.note_type(s.class);
        }
    }

    fn annotations(&mut self, list: &[JAnnotation]) {
        for a in list {
            self.annotation(a, 0);
        }
    }

    fn annotation(&mut self, a: &JAnnotation, depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.cur_truncated = true;
            return;
        }
        self.note_type(a.ty);
        for el in &a.elements {
            if let Some(m) = el.method {
                self.method_ref(m);
            }
            self.element(&el.value, depth + 1);
        }
    }

    fn element(&mut self, v: &JElementValue, depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.cur_truncated = true;
            return;
        }
        match v {
            JElementValue::Class(t) => self.ty(t, 0),
            JElementValue::Enum(f) => self.field_ref(*f),
            JElementValue::Annotation(a) => self.annotation(a, depth + 1),
            JElementValue::Array(items) => {
                for x in items {
                    self.element(x, depth + 1);
                }
            }
            JElementValue::Lit(_) | JElementValue::Raw(_) => {}
        }
    }

    fn params(&mut self, params: &[JParam], body: &Body) {
        for p in params {
            if let Some(d) = body.local(p.local) {
                self.ty(&d.ty, 0);
            }
            self.annotations(&p.annotations);
        }
    }

    fn class_without_methods(&mut self, unit: &UnitAst, ci: usize, c: &ClassAst) {
        if let Some(s) = &c.superclass {
            self.ty(s, 0);
        }
        for t in c.interfaces.iter().chain(c.permits.iter()) {
            self.ty(t, 0);
        }
        for tp in &c.type_params {
            for b in &tp.bounds {
                self.ty(b, 0);
            }
        }
        self.annotations(&c.annotations);
        for k in c.enum_constants_in_order() {
            if let Some(b) = k.body() {
                self.note_placed(b);
            }
            for a in k.args() {
                self.walk_expr(a, 0);
            }
            self.annotations(k.annotations());
        }
        for rc in &c.record_components {
            self.ty(&rc.ty, 0);
            self.annotations(&rc.annotations);
        }
        if let Some(kd) = &c.kotlin {
            if let Some(comp) = kd.companion {
                if self
                    .by_id
                    .get(&comp)
                    .and_then(|&ti| unit.classes.get(ti))
                    .is_some_and(|k| k.hidden.is_none())
                {
                    self.note_edge(comp, ParentEdge::Other(ci));
                }
            }
            self.jvm_annotations(&kd.modifiers.jvm);
            self.ktype_params(&kd.type_params);
            for s in &kd.supertypes {
                self.ktype(s, 0);
            }
            for d in &kd.locals {
                self.ty(&d.ty, 0);
                if let Some(kl) = &d.kotlin {
                    self.ktype(&kl.ty, 0);
                }
            }
            if let Some(primary) = &kd.primary {
                for p in &primary.params {
                    self.ktype(&p.ty, 0);
                    if let Some(def) = &p.default {
                        self.walk_expr(def, 0);
                    }
                }
                if let Some(deleg) = &primary.delegation {
                    for e in deleg {
                        self.walk_expr(e, 0);
                    }
                }
            }
            for prop in &kd.properties {
                self.ktype(&prop.ty, 0);
                self.annotations(&prop.annotations);
                self.jvm_annotations(&prop.modifiers.jvm);
                if let Some(e) = &prop.init {
                    self.walk_expr(e, 0);
                }
                if let Some(e) = &prop.delegate {
                    self.walk_expr(e, 0);
                }
                if let Some(b) = &prop.get_body {
                    self.body(b);
                }
                if let Some(b) = &prop.set_body {
                    self.body(b);
                }
            }
            for init in &kd.init_order {
                if let KInit::Block(stmts) = init {
                    self.walk_stmts(stmts, 0);
                }
            }
        }
        for m in &c.members {
            match m {
                MemberAst::Class(inner) => {
                    if self
                        .by_id
                        .get(inner)
                        .and_then(|&ti| unit.classes.get(ti))
                        .is_some_and(|k| k.hidden.is_none())
                    {
                        self.note_edge(*inner, ParentEdge::Member(ci));
                    }
                }
                MemberAst::Field(f) if f.hidden.is_none() => self.field(f),
                MemberAst::Synth(s) => {
                    for tp in &s.type_params {
                        for b in &tp.bounds {
                            self.ty(b, 0);
                        }
                    }
                    self.ty(&s.ret, 0);
                    for t in &s.throws {
                        self.ty(t, 0);
                    }
                    self.params(&s.params, &s.body);
                    self.body(&s.body);
                }
                MemberAst::Field(_) | MemberAst::Method(_) => {}
            }
        }
    }

    fn field(&mut self, f: &FieldAst) {
        self.ty(&f.ty, 0);
        self.annotations(&f.annotations);
        if let Some(init) = &f.init {
            self.walk_expr(init, 0);
        }
    }

    fn method(&mut self, m: &MethodAst) {
        self.ty(&m.ret, 0);
        for t in &m.throws {
            self.ty(t, 0);
        }
        for tp in &m.type_params {
            for b in &tp.bounds {
                self.ty(b, 0);
            }
        }
        self.annotations(&m.annotations);
        if let Some(v) = &m.default_value {
            self.element(v, 0);
        }
        if let Some(kf) = &m.kotlin {
            self.jvm_annotations(&kf.modifiers.jvm);
            self.ktype_params(&kf.type_params);
            if let Some(r) = &kf.receiver {
                self.ktype(r, 0);
            }
            for p in &kf.params {
                self.ktype(&p.ty, 0);
                if let Some(def) = &p.default {
                    self.walk_expr(def, 0);
                }
            }
            self.ktype(&kf.ret, 0);
        }
        self.params(&m.params, &m.body);
        if !m.has_no_body() {
            self.body(&m.body);
        } else if !m.body.stmts.is_empty() {
            let edge = self.cur_edge;
            collect_placed_stmts(&m.body.stmts, 0, &mut |child| {
                self.note_edge(child, edge);
            });
        }
    }

    fn body(&mut self, body: &Body) {
        for d in &body.locals {
            self.ty(&d.ty, 0);
            if let Some(kl) = &d.kotlin {
                self.ktype(&kl.ty, 0);
            }
        }
        self.walk_stmts(&body.stmts, 0);
    }

    fn walk_stmts(&mut self, list: &[Stmt], depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.cur_truncated = true;
            return;
        }
        for s in list {
            match s {
                Stmt::CtorCall { ctor: Some(m), .. } => self.method_ref(*m),
                Stmt::Try { catches, .. } => {
                    for c in catches {
                        for t in &c.types {
                            self.ty(t, 0);
                        }
                    }
                }
                Stmt::LocalClass(c) => self.note_placed(*c),
                _ => {}
            }
            walk::stmt_parts(s, &mut |p| match p {
                walk::Part::Stmts(inner) => self.walk_stmts(inner, depth + 1),
                walk::Part::Expr(e) => self.walk_expr(e, depth + 1),
            });
        }
    }

    fn walk_expr(&mut self, e: &Expr, depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.cur_truncated = true;
            return;
        }
        self.node(e);
        walk::expr_parts(e, &mut |p| match p {
            walk::Part::Expr(x) => self.walk_expr(x, depth + 1),
            walk::Part::Stmts(inner) => self.walk_stmts(inner, depth + 1),
        });
    }

    fn node(&mut self, e: &Expr) {
        self.ty(&e.ty, 0);
        match &e.kind {
            ExprKind::Field { field, .. } => self.field_ref(*field),
            ExprKind::Call {
                target: InvokeTarget::Method(m) | InvokeTarget::Polymorphic { method: m, .. },
                ..
            } => self.method_ref(*m),
            ExprKind::New { ty, ctor, body, .. } => {
                self.ty(ty, 0);
                if let Some(m) = ctor {
                    self.method_ref(*m);
                }
                if let Some(c) = body {
                    self.note_placed(*c);
                }
            }
            ExprKind::NewArray { ty, .. }
            | ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::ClassLit(ty) => self.ty(ty, 0),
            ExprKind::OuterThis(t) | ExprKind::OuterSuper(t) => self.note_type(*t),
            ExprKind::MethodRef {
                qualifier, method, ..
            } => {
                if let Some(m) = method {
                    self.method_ref(*m);
                }
                match qualifier {
                    JRefQualifier::Type(t) => self.ty(t, 0),
                    JRefQualifier::IfaceSuper(t) => self.note_type(*t),
                    JRefQualifier::Expr(_) | JRefQualifier::Super => {}
                }
            }
            ExprKind::SynthCall { class, .. }
            | ExprKind::ExternCall { class, .. }
            | ExprKind::ExternField { class, .. }
            | ExprKind::ObjectRef(class) => self.note_type(*class),
            ExprKind::KCall(kc) => self.method_ref(kc.target),
            ExprKind::SafeCast { ty, .. } => self.ktype(ty, 0),
            ExprKind::When(wx) => {
                for arm in &wx.arms {
                    for cond in &arm.conds {
                        if let WhenCond::Is { ty, .. } = cond {
                            self.ktype(ty, 0);
                        }
                    }
                }
            }
            ExprKind::TryExpr { catches, .. } => {
                for c in catches {
                    self.ty(&c.ty, 0);
                }
            }
            ExprKind::KLambda(kl) => {
                if let Some(r) = &kl.receiver {
                    self.ktype(r, 0);
                }
                if let Some(sam) = kl.sam_ctor {
                    self.note_type(sam);
                }
            }
            ExprKind::CallableRef { target, .. } => match target {
                RefTarget::Method(m) | RefTarget::Ctor(m) => self.method_ref(*m),
                RefTarget::Property(prop) => self.prop_ref(prop),
            },
            ExprKind::PropertyRead { prop, .. } => self.prop_ref(prop),
            _ => {}
        }
    }

    fn prop_ref(&mut self, prop: &PropRef) {
        if let PropRef::JavaGetter { get, set } = prop {
            self.method_ref(*get);
            if let Some(s) = set {
                self.method_ref(*s);
            }
        }
    }

    fn jvm_annotations(&mut self, list: &[JvmAnnotation]) {
        for a in list {
            if let JvmAnnotation::Throws(ts) = a {
                for t in ts {
                    self.note_type(*t);
                }
            }
        }
    }

    fn ktype_params(&mut self, list: &[KTypeParam]) {
        for tp in list {
            for b in &tp.bounds {
                self.ktype(b, 0);
            }
        }
    }

    fn ktype(&mut self, t: &KType, depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.cur_truncated = true;
            return;
        }
        self.ty(&t.ty, depth);
        for a in &t.args {
            match a {
                KTypeArg::Type(x) | KTypeArg::In(x) | KTypeArg::Out(x) => {
                    self.ktype(x, depth + 1);
                }
                KTypeArg::Star => {}
            }
        }
        if let Some(ft) = &t.fun_type {
            if let Some(r) = &ft.receiver {
                self.ktype(r, depth + 1);
            }
            for p in &ft.params {
                self.ktype(p, depth + 1);
            }
            self.ktype(&ft.ret, depth + 1);
        }
    }

    fn ty(&mut self, t: &JType, depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.cur_truncated = true;
            return;
        }
        match t {
            JType::Class { ty, args, outer } => {
                self.note_type(*ty);
                for a in args {
                    match a {
                        JTypeArg::Type(x) | JTypeArg::Extends(x) | JTypeArg::Super(x) => {
                            self.ty(x, depth + 1);
                        }
                        JTypeArg::Any => {}
                    }
                }
                if let Some(o) = outer {
                    self.ty(o, depth + 1);
                }
            }
            JType::Array(c) => self.ty(c, depth + 1),
            JType::Wildcard(a) => {
                if let Some(x) = a.ty() {
                    self.ty(x, depth + 1);
                }
            }
            JType::Intersection(parts) => {
                for p in parts {
                    self.ty(p, depth + 1);
                }
            }
            JType::Prim(_) | JType::TypeVar { .. } | JType::Null => {}
        }
    }
}

/// What derived hiding needs to know of the unit's hidden members, from one pass over the
/// unit (a lookup per hidden member would scan the unit once each).
#[derive(Default)]
struct HiddenIndex {
    /// The hidden fields whose stores the pass that hid them removed, so code still
    /// reading them has no Java form.
    stores_removed: BTreeSet<FieldId>,
    /// The fields that print as record components or enum constants, or are hidden for
    /// that.
    listed: BTreeSet<FieldId>,
    /// The hidden methods javac generates from the printed declarations (an enum's
    /// `values()` and `valueOf(String)`, a record's members, a bridge, a default
    /// constructor): references to them bind to javac's member.
    regenerated: BTreeSet<MethodId>,
    /// The classes hidden as an enum's support (`ACC_ENUM` subclasses).
    enum_support: BTreeSet<ClassId>,
}

impl HiddenIndex {
    fn of(ast: &UnitAst) -> Self {
        let mut ix = Self::default();
        for c in &ast.classes {
            if c.hidden
                .as_ref()
                .is_some_and(|h| h.why == HideKind::EnumSupport)
            {
                ix.enum_support.insert(c.id);
            }
            ix.listed
                .extend(c.record_components.iter().map(|r| r.field));
            ix.listed.extend(c.enum_constants.iter().map(|k| k.field));
            if let Some(kd) = &c.kotlin {
                ix.listed
                    .extend(kd.properties.iter().filter_map(|p| p.field));
            }
            for m in &c.members {
                match m {
                    MemberAst::Field(f) => match f.hidden.as_ref().map(|h| &h.why) {
                        Some(HideKind::InnerClassField | HideKind::AssertionsDisabled) => {
                            ix.stores_removed.insert(f.id);
                        }
                        Some(HideKind::EnumSupport) => {
                            if f.access.is_enum() {
                                ix.listed.insert(f.id);
                            } else {
                                ix.stores_removed.insert(f.id);
                            }
                        }
                        Some(
                            HideKind::RecordSupport
                            | HideKind::Kotlin(
                                KotlinHide::Accessor(_)
                                | KotlinHide::Delegate(_)
                                | KotlinHide::CompanionAccessor,
                            ),
                        ) => {
                            ix.listed.insert(f.id);
                        }
                        _ => {}
                    },
                    MemberAst::Method(x) => {
                        if matches!(
                            x.hidden.as_ref().map(|h| &h.why),
                            Some(
                                HideKind::EnumSupport
                                    | HideKind::RecordSupport
                                    | HideKind::Bridge
                                    | HideKind::DefaultConstructor
                                    | HideKind::Kotlin(
                                        KotlinHide::Accessor(_)
                                            | KotlinHide::DataMember
                                            | KotlinHide::DefaultStub { .. }
                                            | KotlinHide::JvmOverload { .. }
                                            | KotlinHide::InterfaceDefault
                                            | KotlinHide::JvmStaticProxy
                                            | KotlinHide::CompanionAccessor
                                            | KotlinHide::Entries
                                            | KotlinHide::ForInline
                                            | KotlinHide::Delegate(_)
                                            | KotlinHide::Annotations(_)
                                            | KotlinHide::MarkerAccessor { .. }
                                            | KotlinHide::ComposeRestart
                                            | KotlinHide::ComposeSingletons
                                            | KotlinHide::ComposeStability
                                    )
                            )
                        ) {
                            ix.regenerated.insert(x.id);
                        }
                    }
                    MemberAst::Class(_) | MemberAst::Synth(_) => {}
                }
            }
        }
        ix
    }
}

/// The last changes to a unit every check has passed, right before it prints.
fn before_print(cx: &Cx<'_, '_>, ast: &mut UnitAst) {
    propose_locals(cx, ast);
    if cx.target == IdiomTarget::Java {
        name_enum_bodies(cx, ast);
    }
}

/// Prints the hidden `$VALUES` field of each enum of the unit that code of another unit
/// reads, or that is one of `read`, the hidden fields printed code of the unit reads (R8
/// leaves a read of it where it removed a `values()` call whose array nothing
/// used, for the class initialisation it causes, and reads its elements directly): the
/// field prints first among the enum's members, initialised with `values()`, whose array
/// has the same elements.
fn keep_values_fields(cx: &Cx<'_, '_>, ast: &mut UnitAst, read: Option<&BTreeSet<FieldId>>) {
    let s = cx.program.symbols();
    let needed = |f: FieldId| match read {
        Some(read) => read.contains(&f),
        None => referring_classes(cx.program, cx.plan.decl_refs(), RefKey::Field(f))
            .iter()
            .any(|r| cx.plan.unit_of(*r) != Some(cx.unit)),
    };
    for c in &mut ast.classes {
        if c.kind != JClassKind::Enum || c.hidden.is_some() {
            continue;
        }
        let own = JType::array_of(JType::class(c.ty));
        let Some(at) = c.members.iter().position(|m| {
            matches!(m, MemberAst::Field(f)
                if f.access.is_static()
                    && !f.access.is_enum()
                    && f.ty == own
                    && f.hidden.as_ref().is_some_and(|h| h.why == HideKind::EnumSupport)
                    && needed(f.id))
        }) else {
            continue;
        };
        let values = c.methods().map(|m| m.id).find(|&m| {
            s.get_method(m).is_some_and(|x| {
                s.get_string(x.name) == Some("values")
                    && s.get_proto(x.proto).is_some_and(|p| p.params.is_empty())
            })
        });
        let kind = match values {
            Some(m) => ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            // R8 removed the method; javac writes one for every enum.
            None => ExprKind::ExternCall {
                class: c.ty,
                name: "values".into(),
                descriptor: format!("()[{}", s.type_desc(c.ty)).into(),
                kind: InvokeKind::Static,
                recv: None,
                type_args: Vec::new(),
                args: Vec::new(),
            },
        };
        let mut member = c.members.remove(at);
        if let MemberAst::Field(f) = &mut member {
            f.hidden = None;
            f.init = Some(Expr::synth(kind, own));
        }
        c.members.insert(0, member);
    }
}

/// Names every enum constant's body class by its enum, in every type the unit prints: the
/// class has no name in Java (JLS §8.9.1), and R8 gives fields, parameters and variables
/// that hold the constant its body's type. Every unit names it so, declarations and uses
/// alike, so the printed types agree.
fn name_enum_bodies(cx: &Cx<'_, '_>, ast: &mut UnitAst) {
    let program = cx.program;
    let mut known: HashMap<TypeId, Option<TypeId>> = HashMap::new();
    let mut enum_of = |ty: TypeId| -> Option<TypeId> {
        *known.entry(ty).or_insert_with(|| {
            let def = program.class(ty)?;
            let sup = program.class(def.superclass?)?;
            (sup.access.is_enum() && cx.plan.unit_of(def.id) == cx.plan.unit_of(sup.id))
                .then_some(sup.ty)
        })
    };
    let mut fix = |t: &mut JType| name_enum_body(&mut enum_of, t, 0);
    for c in &mut ast.classes {
        for t in c.superclass.iter_mut().chain(&mut c.interfaces) {
            fix(t);
        }
        for r in &mut c.record_components {
            fix(&mut r.ty);
        }
        let code = |x: &mut Expr, fix: &mut dyn FnMut(&mut JType)| {
            fix(&mut x.ty);
            match &mut x.kind {
                ExprKind::Cast { ty, .. } | ExprKind::NewArray { ty, .. } => fix(ty),
                ExprKind::Call { type_args, .. }
                | ExprKind::ExternCall { type_args, .. }
                | ExprKind::MethodRef { type_args, .. } => type_args.iter_mut().for_each(fix),
                _ => {}
            }
            false
        };
        for member in &mut c.members {
            match member {
                MemberAst::Field(f) => {
                    fix(&mut f.ty);
                    if let Some(init) = &mut f.init {
                        walk::rewrite_expr_tree(init, |x| code(x, &mut fix));
                    }
                }
                MemberAst::Method(m) => {
                    fix(&mut m.ret);
                    for l in &mut m.body.locals {
                        fix(&mut l.ty);
                    }
                    walk::rewrite_exprs(&mut m.body.stmts, |x| code(x, &mut fix));
                }
                MemberAst::Synth(m) => {
                    fix(&mut m.ret);
                    for l in &mut m.body.locals {
                        fix(&mut l.ty);
                    }
                    walk::rewrite_exprs(&mut m.body.stmts, |x| code(x, &mut fix));
                }
                MemberAst::Class(_) => {}
            }
        }
        for k in &mut c.enum_constants {
            for a in &mut k.args {
                walk::rewrite_expr_tree(a, |x| code(x, &mut fix));
            }
        }
    }
}

/// Replaces in `t` every class `enum_of` gives an enum for by that enum.
fn name_enum_body(enum_of: &mut impl FnMut(TypeId) -> Option<TypeId>, t: &mut JType, depth: usize) {
    if depth > dexrs_ast::MAX_TYPE_DEPTH {
        return;
    }
    match t {
        JType::Class { ty, args, outer } => {
            if let Some(e) = enum_of(*ty) {
                *t = JType::class(e);
                return;
            }
            for a in args {
                if let JTypeArg::Type(x) | JTypeArg::Extends(x) | JTypeArg::Super(x) = a {
                    name_enum_body(enum_of, x, depth + 1);
                }
            }
            if let Some(o) = outer {
                name_enum_body(enum_of, o, depth + 1);
            }
        }
        JType::Array(c) => name_enum_body(enum_of, c, depth + 1),
        JType::Intersection(parts) => {
            for p in parts {
                name_enum_body(enum_of, p, depth + 1);
            }
        }
        _ => {}
    }
}

/// Derived hiding (`docs/DECOMPILE.md` §10, step 2): a hidden member or class that a printed
/// body still refers to prints after all, except a field whose stores a pass removed:
/// the bodies reading it drop to the bytecode tier. Returns whether something prints again.
fn derive_hiding(cx: &Cx<'_, '_>, ast: &mut UnitAst, failures: &mut Vec<Failure>) -> bool {
    let s = cx.program.symbols();
    let refs = printed_refs(ast, s);
    let ix = HiddenIndex::of(ast);
    let mut class_ty: HashMap<ClassId, TypeId> = HashMap::with_capacity(ast.classes.len());
    for c in &ast.classes {
        class_ty.entry(c.id).or_insert(c.ty);
    }
    let hidden: Vec<MemberKey> = hide::hidden_members(ast)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let mut unhide_classes: HashSet<ClassId> = HashSet::new();
    let mut unhide_fields: HashSet<FieldId> = HashSet::new();
    let mut unhide_methods: HashSet<MethodId> = HashSet::new();
    // The fields whose readers drop, and the hidden enum constant classes whose namers do.
    let mut removed: BTreeSet<FieldId> = BTreeSet::new();
    let mut named: BTreeSet<TypeId> = BTreeSet::new();
    for key in hidden {
        let referred = match key {
            MemberKey::Method(m) => refs.methods.contains(&m),
            MemberKey::Field(f) => refs.fields.contains(&f),
            MemberKey::Class(c) => {
                refs.placed.contains(&c)
                    || class_ty.get(&c).is_some_and(|ty| refs.types.contains(ty))
            }
        };
        if !referred {
            continue;
        }
        match key {
            MemberKey::Field(f) if ix.stores_removed.contains(&f) => {
                removed.insert(f);
            }
            MemberKey::Field(f) if ix.listed.contains(&f) => {}
            // An ACC_ENUM subclass never prints as a class: code naming it has no form.
            MemberKey::Class(c) if ix.enum_support.contains(&c) => {
                if let Some(&ty) = class_ty.get(&c) {
                    named.insert(ty);
                }
            }
            // javac regenerates these, and a reference binds to its own member.
            MemberKey::Method(m) if ix.regenerated.contains(&m) => {}
            MemberKey::Class(c) => {
                unhide_classes.insert(c);
            }
            MemberKey::Field(f) => {
                unhide_fields.insert(f);
            }
            MemberKey::Method(m) => {
                unhide_methods.insert(m);
            }
        }
    }
    // Classes first, as `hidden_members` lists them: a method that does both drops for
    // the class.
    if !named.is_empty() {
        for m in bodies_naming(ast, &named) {
            failures.push(Failure::new(
                m,
                "no Java form: a hidden enum constant class".to_owned(),
                true,
            ));
        }
    }
    let read = removed.len();
    if read > 0 && cx.target == IdiomTarget::Java {
        keep_values_fields(cx, ast, Some(&removed));
        removed.retain(|f| ast.field(*f).is_none_or(|(_, f)| f.hidden.is_some()));
    }
    if !removed.is_empty() {
        for m in bodies_reading(ast, &removed) {
            failures.push(Failure::new(
                m,
                "no Java form: a field whose stores a pass removed".to_owned(),
                true,
            ));
        }
    }
    let again =
        !unhide_classes.is_empty() || !unhide_fields.is_empty() || !unhide_methods.is_empty();
    let kept = read > removed.len();
    if again {
        for c in &mut ast.classes {
            if unhide_classes.remove(&c.id) {
                c.hidden = None;
            }
            if !unhide_fields.is_empty() || !unhide_methods.is_empty() {
                for m in &mut c.members {
                    match m {
                        MemberAst::Field(f) if unhide_fields.remove(&f.id) => {
                            f.hidden = None;
                        }
                        MemberAst::Method(x) if unhide_methods.remove(&x.id) => {
                            x.hidden = None;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    again || kept
}

/// Whether type `t` names one of the classes `tys`, or is an array of one.
fn names_type(t: &dexrs_ast::JType, tys: &BTreeSet<dexrs_model::TypeId>) -> bool {
    t.element().class_id().is_some_and(|c| tys.contains(&c))
}

/// The printed methods whose bodies name one of the classes `tys`: creating, casting to,
/// testing, loading it, or declaring a local of its type.
fn bodies_naming(ast: &UnitAst, tys: &BTreeSet<dexrs_model::TypeId>) -> Vec<MethodId> {
    let mut out = Vec::new();
    for c in &ast.classes {
        for m in c.methods() {
            if m.hidden.is_some() {
                continue;
            }
            let mut hit = m.body.locals.iter().any(|l| names_type(&l.ty, tys));
            walk::for_each_expr(&m.body.stmts, &mut |e| match &e.kind {
                ExprKind::New { ty: t, .. }
                | ExprKind::Cast { ty: t, .. }
                | ExprKind::InstanceOf { ty: t, .. }
                | ExprKind::ClassLit(t)
                | ExprKind::NewArray { ty: t, .. } => hit |= names_type(t, tys),
                _ => {}
            });
            if hit {
                out.push(m.id);
            }
        }
    }
    out
}

/// The printed methods whose bodies read or write one of the fields `fields`.
fn bodies_reading(ast: &UnitAst, fields: &BTreeSet<FieldId>) -> Vec<MethodId> {
    let mut out = Vec::new();
    for c in &ast.classes {
        for m in c.methods() {
            if m.hidden.is_some() {
                continue;
            }
            let mut hit = false;
            walk::for_each_expr(&m.body.stmts, &mut |e| {
                if matches!(&e.kind, ExprKind::Field { field, .. } if fields.contains(field)) {
                    hit = true;
                }
            });
            if hit {
                out.push(m.id);
            }
        }
    }
    out
}

/// The methods a body calls or creates through, with the arguments passed.
fn calls(stmts: &[Stmt]) -> Vec<(MethodId, usize)> {
    let mut out = Vec::new();
    walk::for_each_expr(stmts, &mut |e| match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            args,
            ..
        }
        | ExprKind::New {
            ctor: Some(m),
            args,
            body: None,
            ..
        } => out.push((*m, args.len())),
        _ => {}
    });
    walk::for_each_stmt(stmts, &mut |s| {
        if let Stmt::CtorCall {
            ctor: Some(m),
            args,
            ..
        } = s
        {
            out.push((*m, args.len()));
        }
    });
    out
}

/// Checks every printed body of the unit; the time each method's checks take goes to
/// `own`.
fn check(
    cx: &Cx<'_, '_>,
    facts: &UnitFacts<'_>,
    ast: &UnitAst,
    own: &mut BTreeMap<MethodId, Duration>,
) -> Vec<Failure> {
    let index = UnitIndex::new(ast);
    let mut out = Vec::new();
    for c in &ast.classes {
        if cx.target == IdiomTarget::Kotlin {
            if c.hidden
                .as_ref()
                .is_some_and(|h| !matches!(h.why, HideKind::Anonymous | HideKind::EnumSupport))
            {
                continue;
            }
            if c.hidden.is_none() {
                if let Some(kd) = &c.kotlin {
                    let facade = ast
                        .kotlin
                        .as_ref()
                        .and_then(|ku| ku.facade.as_ref())
                        .is_some_and(|f| f.class == c.id);
                    if let Err(e) = verify_kotlin_class(c, facade, Some(cx.program.symbols())) {
                        if let Some(p) = e.prov {
                            out.push(Failure {
                                detail: Some(e.to_string()),
                                ..Failure::new(p.method, e.fallback_reason(), false)
                            });
                        }
                    }
                    check_kotlin_class_bodies(cx, facts, &index, c, kd, facade, &mut out);
                }
            }
        }
        for m in &c.members {
            let start = Instant::now();
            let timed = match m {
                MemberAst::Method(x) => Some(x.id),
                _ => None,
            };
            check_member(cx, facts, ast, &index, c, m, &mut out);
            if let Some(id) = timed {
                *own.entry(id).or_default() += start.elapsed();
            }
        }
    }
    out
}

/// The static initialisers that raise checked exceptions where Java allows none (JLS
/// §11.2.3: neither a static initialiser nor a class variable initialiser may complete
/// abruptly with one). The plan's throws table gives a `<clinit>` everything it raises as
/// undeclarable. Legalise wraps the body of a `<clinit>` whose printed code throws one (a
/// `try` whose catch rethrows through `dexrs$sneaky`), except in a class that declares a
/// method of that name itself: there a `<clinit>` that can raise anything fails, and so does,
/// anywhere, one whose code a pass moved into a static field initialiser that calls a method
/// declaring one of those exceptions. Such a `<clinit>` drops a tier; its stub raises nothing
/// checked.
fn static_init_exceptions(cx: &Cx<'_, '_>, ast: &UnitAst) -> Vec<Failure> {
    let p = cx.program;
    let mut out = Vec::new();
    for c in &ast.classes {
        // A `<clinit>` the field-initialisers pass emptied is hidden, its code in the
        // initialisers.
        let Some(clinit) = c
            .methods()
            .find(|m| m.kind == dexrs_ast::MethodKind::StaticInit)
        else {
            continue;
        };
        let Some(raised) = cx
            .plan
            .throws(clinit.id)
            .map(|t| &t.undeclarable)
            .filter(|t| !t.is_empty())
        else {
            continue;
        };
        if clinit.tier > Tier::Statement {
            continue;
        }
        let reason = "no Java form: a static initializer raising a checked exception";
        if clinit.hidden.is_none()
            && !clinit.has_no_body()
            && c.methods().any(|m| {
                m.hidden.is_none()
                    && cx.plan.aliases().method_name(p.symbols(), m.id) == "dexrs$sneaky"
            })
            && raises_in(&clinit.body.stmts)
        {
            out.push(Failure::new(clinit.id, reason, false));
            continue;
        }
        // Initialisers that came from <clinit>.
        let declares_raised = |m: MethodId, kind: InvokeKind| {
            let m = dexrs_idioms::class::declaration_of(p, m, kind);
            let declared: Vec<dexrs_model::TypeId> = match cx.plan.throws(m) {
                Some(t) => t.printed.to_vec(),
                None => p
                    .method_decl(m)
                    .map(|d| d.throws.to_vec())
                    .unwrap_or_default(),
            };
            declared.iter().any(|&d| {
                raised.iter().any(|&e| {
                    e == d
                        || p.is_subtype(e, d) == dexrs_model::Subtype::Yes
                        || p.is_subtype(d, e) == dexrs_model::Subtype::Yes
                })
            })
        };
        let moved = c.fields().any(|f| {
            f.hidden.is_none()
                && f.access.is_static()
                && f.init.as_ref().is_some_and(|init| {
                    let mut hit = false;
                    walk::for_each_expr_in(init, &mut |e| {
                        let target = match &e.kind {
                            ExprKind::Call {
                                target: InvokeTarget::Method(m),
                                kind,
                                ..
                            } => Some((*m, *kind)),
                            ExprKind::New { ctor: Some(m), .. } => Some((*m, InvokeKind::Direct)),
                            _ => None,
                        };
                        if let Some((m, kind)) = target {
                            hit |= e.prov.is_some_and(|pv| pv.method == clinit.id)
                                && declares_raised(m, kind);
                        }
                    });
                    hit
                })
        });
        if moved {
            out.push(Failure::new(clinit.id, reason, false));
        }
    }
    out
}

/// Whether a body can raise anything at all: it calls, creates or throws.
fn raises_in(stmts: &[Stmt]) -> bool {
    let mut hit = false;
    walk::for_each_expr(stmts, &mut |e| {
        if matches!(
            e.kind,
            ExprKind::Call { .. }
                | ExprKind::New { .. }
                | ExprKind::SynthCall { .. }
                | ExprKind::ExternCall { .. }
        ) {
            hit = true;
        }
    });
    walk::for_each_stmt(stmts, &mut |s| {
        if matches!(s, Stmt::Throw(_)) {
            hit = true;
        }
    });
    hit
}

/// The structural check of method `m` of class `c` (`dexrs_ast::verify_method`: its body,
/// and a [`compact`](dexrs_ast::MethodAst::compact) flag only on the record's canonical
/// constructor with a body a compact constructor may have), as the failure that drops it
/// one tier.
///
/// A constructor that verifies only as a Java 25 flexible body (JEP 513, `docs/DECOMPILE.md`
/// §7) at the expression tier drops to the statement tier like one missing its call: the
/// constructor-prologue row may give it a Java 17 form there; it keeps the flexible body
/// only when that tier still needs it.
fn verify_failure(c: &dexrs_ast::ClassAst, m: &dexrs_ast::MethodAst) -> Option<Failure> {
    let e = match verify_method(c, m) {
        Ok(()) if m.tier == Tier::Expression && dexrs_ast::is_flexible_ctor(&m.body, m.kind) => {
            return Some(Failure {
                detail: Some(
                    "statements before the constructor call (Java 25), tried at the statement tier"
                        .to_owned(),
                ),
                missing_ctor_call: true,
                ..Failure::new(m.id, "verify", false)
            });
        }
        Ok(()) => return None,
        Err(e) => e,
    };
    Some(Failure {
        detail: Some(e.to_string()),
        missing_ctor_call: matches!(
            e.kind,
            dexrs_ast::BodyErrorKind::MissingCtorCall | dexrs_ast::BodyErrorKind::EarlyConstruction
        ),
        ..Failure::new(m.id, e.fallback_reason(), false)
    })
}

/// Checks one member of class `c`.
fn check_member(
    cx: &Cx<'_, '_>,
    facts: &UnitFacts<'_>,
    ast: &UnitAst,
    index: &UnitIndex<'_>,
    c: &dexrs_ast::ClassAst,
    m: &MemberAst,
    out: &mut Vec<Failure>,
) {
    match m {
        MemberAst::Method(m) => {
            if m.hidden.is_some() || m.has_no_body() {
                return;
            }
            if cx.target == IdiomTarget::Kotlin {
                if let Err(e) = verify_kotlin_method(c, m, Some(cx.program.symbols())) {
                    out.push(Failure {
                        detail: Some(e.to_string()),
                        missing_ctor_call: matches!(
                            e.kind,
                            dexrs_ast::BodyErrorKind::MissingCtorCall
                                | dexrs_ast::BodyErrorKind::EarlyConstruction
                        ),
                        ..Failure::new(m.id, e.fallback_reason(), false)
                    });
                    return;
                }
                let scope = Scope::for_method(facts, ast, c, m).with_index(index);
                let mut fuel = Fuel::new(cx.opts.budgets.check);
                if let Err(e) = check_kotlin_with_fuel(&m.body, &scope, &mut fuel) {
                    // A row that refused after its plan check held: the bytecode tier
                    // (`docs/KOTLIN.md` §6.2).
                    let to_bytecode = e.kind == dexrs_kotlin::KotlinTypeErrorKind::PlanMismatch;
                    out.push(Failure {
                        detail: Some(e.to_string()),
                        ..Failure::new(m.id, e.fallback_reason(), to_bytecode)
                    });
                    return;
                }
                if let Some(kf) = &m.kotlin {
                    for p in &kf.params {
                        if let Some(def) = &p.default {
                            if let Err(e) = check_kotlin_expr(def, Some(&p.ty), &scope) {
                                out.push(Failure {
                                    detail: Some(e.to_string()),
                                    ..Failure::new(m.id, e.fallback_reason(), false)
                                });
                                return;
                            }
                        }
                    }
                }
                return;
            }
            if let Some(f) = verify_failure(c, m) {
                out.push(f);
                return;
            }
            let scope = Scope::for_method(facts, ast, c, m).with_index(index);
            let mut fuel = Fuel::new(cx.opts.budgets.check);
            if let Err(e) = check_types_with_fuel(&m.body, &scope, &mut fuel) {
                out.push(Failure {
                    detail: Some(e.to_string()),
                    ..Failure::new(m.id, e.fallback_reason(), false)
                });
                return;
            }
            // A call through which a pass removed parameters.
            for (target, n) in calls(&m.body.stmts) {
                let Some((_, t)) = index.method(target) else {
                    continue;
                };
                if t.params.len() != n && !t.access.is_varargs() {
                    out.push(Failure::new(
                        m.id,
                        "no Java form: a call of a method whose parameters a pass removed",
                        true,
                    ));
                    break;
                }
            }
        }
        MemberAst::Synth(sm) => {
            if cx.target == IdiomTarget::Kotlin {
                let kcx = KotlinBodyCx {
                    suspend: false,
                    composable: false,
                    symbols: Some(cx.program.symbols()),
                    backing_field: false,
                };
                let scope = Scope::for_synth(facts, ast, c, sm).with_index(index);
                let mut fuel = Fuel::new(cx.opts.budgets.check);
                let reason = match verify_kotlin(&sm.body, sm.kind(), &kcx) {
                    Err(e) => Some(e.fallback_reason()),
                    Ok(()) => check_kotlin_with_fuel(&sm.body, &scope, &mut fuel)
                        .err()
                        .map(|e| e.fallback_reason().to_owned()),
                };
                if let (Some(reason), MemberKey::Method(cause)) = (reason, sm.cause) {
                    out.push(Failure::new(cause, reason, false));
                }
            } else {
                let failed = verify(&sm.body, sm.kind()).is_err()
                    || check_synth(sm, &Scope::for_synth(facts, ast, c, sm).with_index(index))
                        .is_err();
                if let (true, MemberKey::Method(cause)) = (failed, sm.cause) {
                    out.push(Failure::new(cause, "types", false));
                }
            }
        }
        MemberAst::Field(f) => {
            if f.hidden.is_some() {
                return;
            }
            let Some(init) = &f.init else {
                return;
            };
            let scope = Scope::for_field(facts, ast, c, f).with_index(index);
            let err_reason: Option<&'static str> = if cx.target == IdiomTarget::Kotlin {
                let target = KType::platform(f.ty.clone());
                check_kotlin_expr(init, Some(&target), &scope)
                    .err()
                    .map(|e| e.fallback_reason())
            } else {
                check_expr(init, Some(&f.ty), &scope)
                    .err()
                    .map(|e| e.fallback_reason())
            };
            if let Some(reason) = err_reason {
                let mut prov = None;
                walk::for_each_expr_in(init, &mut |x| {
                    if prov.is_none() {
                        prov = x.prov;
                    }
                });
                if let Some(p) = prov {
                    out.push(Failure::new(p.method, reason.to_owned(), false));
                }
            }
        }
        MemberAst::Class(_) => {}
    }
}

/// Marks `dexrs$init`'s `Class<*>` parameter non-null in Kotlin units so `kt_synth_method_decl`
/// prints `c: Class<*>` instead of `c: Class<*>?` (matching `c.getName()` inside its body).
fn annotate_init_helper_kotlin(ast: &mut UnitAst) {
    for c in &mut ast.classes {
        if let Some(sm) = c.synth_method_mut(crate::init_helper::INIT) {
            for p in &sm.params {
                if let Some(local) = sm.body.locals.get_mut(p.local.index()) {
                    if local.kotlin.is_none() {
                        local.kotlin = Some(KLocal {
                            ty: KType::not_null(local.ty.clone()),
                            null: KNull::NotNull,
                            explicit_type: true,
                        });
                    }
                }
            }
        }
    }
}

/// First provenance method anywhere in `e`, if any.
fn first_expr_prov(e: &Expr) -> Option<MethodId> {
    let mut prov = None;
    walk::for_each_expr_in(e, &mut |x| {
        if prov.is_none() {
            prov = x.prov.map(|p| p.method);
        }
    });
    prov
}

/// First provenance method anywhere in `stmts`, if any.
fn first_stmts_prov(stmts: &[Stmt]) -> Option<MethodId> {
    let mut prov = None;
    walk::for_each_expr(stmts, &mut |x| {
        if prov.is_none() {
            prov = x.prov.map(|p| p.method);
        }
    });
    prov
}

/// Runs Kotlin type-checking (`check_kotlin_with_fuel` / `check_kotlin_expr`) over the bodies
/// and expressions carried on `ClassAst::kotlin`: property initialisers, delegates, getter and
/// setter bodies, `init` blocks, and primary constructor defaults/delegation.
fn check_kotlin_class_bodies(
    cx: &Cx<'_, '_>,
    facts: &UnitFacts<'_>,
    index: &UnitIndex<'_>,
    c: &dexrs_ast::ClassAst,
    kd: &dexrs_ast::KotlinClassDecl,
    facade: bool,
    out: &mut Vec<Failure>,
) {
    let class_scope = Scope::new(facts, c.ty)
        .with_index(index)
        .with_locals(&kd.locals);
    let record_expr = |e: &Expr,
                       err: dexrs_kotlin::KotlinTypeError,
                       fallback: Option<MethodId>,
                       out: &mut Vec<Failure>| {
        if let Some(m) = err
            .prov
            .map(|p| p.method)
            .or_else(|| first_expr_prov(e))
            .or(fallback)
        {
            out.push(Failure {
                detail: Some(err.to_string()),
                ..Failure::new(m, err.fallback_reason(), false)
            });
        }
    };
    if let Some(primary) = &kd.primary {
        for p in &primary.params {
            if let Some(def) = &p.default {
                if let Err(err) = check_kotlin_expr(def, Some(&p.ty), &class_scope) {
                    record_expr(def, err, Some(primary.ctor), out);
                }
            }
        }
        if let Some(deleg) = &primary.delegation {
            for arg in deleg {
                if let Err(err) = check_kotlin_expr(arg, None, &class_scope) {
                    record_expr(arg, err, Some(primary.ctor), out);
                }
            }
        }
    }
    for prop in &kd.properties {
        if let Some(init) = &prop.init {
            if let Err(err) = check_kotlin_expr(init, Some(&prop.ty), &class_scope) {
                record_expr(init, err, None, out);
            }
        }
        if let Some(deleg) = &prop.delegate {
            if let Err(err) = check_kotlin_expr(deleg, None, &class_scope) {
                record_expr(deleg, err, None, out);
            }
        }
        if let Some(b) = &prop.get_body {
            let mut sc = Scope::new(facts, c.ty)
                .with_index(index)
                .with_locals(&b.locals)
                .with_return(&prop.ty.ty);
            if let Some(gm) = prop.getter {
                sc = sc.with_method(gm, facade);
            }
            let mut fuel = Fuel::new(cx.opts.budgets.check);
            if let Err(err) = check_kotlin_with_fuel(b, &sc, &mut fuel) {
                if let Some(m) = err
                    .prov
                    .map(|p| p.method)
                    .or(prop.getter)
                    .or_else(|| first_stmts_prov(&b.stmts))
                {
                    out.push(Failure {
                        detail: Some(err.to_string()),
                        ..Failure::new(m, err.fallback_reason(), false)
                    });
                }
            }
        }
        if let Some(b) = &prop.set_body {
            let mut sc = Scope::new(facts, c.ty)
                .with_index(index)
                .with_locals(&b.locals)
                .with_return(&JType::VOID);
            if let Some(sm) = prop.setter {
                sc = sc.with_method(sm, facade);
            }
            let mut fuel = Fuel::new(cx.opts.budgets.check);
            if let Err(err) = check_kotlin_with_fuel(b, &sc, &mut fuel) {
                if let Some(m) = err
                    .prov
                    .map(|p| p.method)
                    .or(prop.setter)
                    .or_else(|| first_stmts_prov(&b.stmts))
                {
                    out.push(Failure {
                        detail: Some(err.to_string()),
                        ..Failure::new(m, err.fallback_reason(), false)
                    });
                }
            }
        }
    }
    let ctor_id = kd.primary.as_ref().map(|p| p.ctor);
    for init in &kd.init_order {
        if let KInit::Block(stmts) = init {
            if stmts.is_empty() {
                continue;
            }
            let mut tmp = Body::new();
            tmp.locals.clone_from(&kd.locals);
            tmp.stmts.clone_from(stmts);
            let mut seen_methods: BTreeSet<MethodId> = BTreeSet::new();
            // When an `init` block holds several independent folded lambdas (e.g. coroutine
            // `launch { .. }` or MVI handler blocks), replacing the specific failing folded
            // `KLambda`'s body with a `Nothing`-typed `throw` stub lets us discover other
            // failing folded lambdas in the same round without changing any outer declaration,
            // assignment, smart-cast stability, or expression type.
            let throw_ty = cx.known.uoe.unwrap_or_else(|| cx.program.throwable_type());
            for _ in 0..16 {
                let mut fuel = Fuel::new(cx.opts.budgets.check);
                let Err(err) = check_kotlin_with_fuel(&tmp, &class_scope, &mut fuel) else {
                    break;
                };
                let prov_method = err.prov.map(|p| p.method);
                let Some(report_m) = prov_method.or_else(|| first_stmts_prov(&tmp.stmts)) else {
                    break;
                };
                if !seen_methods.insert(report_m) {
                    break;
                }
                out.push(Failure {
                    detail: Some(err.to_string()),
                    ..Failure::new(report_m, err.fallback_reason(), false)
                });
                // Never stub on budget exhaustion or missing provenance: only stub a specific
                // folded lambda whose provenance points to a method distinct from the enclosing
                // constructor and that writes no outer local.
                if err.kind == KotlinTypeErrorKind::Budget {
                    break;
                }
                let Some(m) = prov_method else {
                    break;
                };
                if is_enclosing_ctor(c, ctor_id, m) {
                    break;
                }
                if !stub_failing_klambda(&mut tmp.stmts, m, err.stmt, throw_ty) {
                    break;
                }
            }
        }
    }
}

fn is_enclosing_ctor(c: &dexrs_ast::ClassAst, ctor_id: Option<MethodId>, m: MethodId) -> bool {
    if ctor_id == Some(m) {
        return true;
    }
    c.members.iter().any(|member| match member {
        MemberAst::Method(x) => {
            x.id == m && matches!(x.kind, MethodKind::Constructor | MethodKind::StaticInit)
        }
        _ => false,
    })
}

struct KLambdaCandidate {
    ordinal: usize,
    lambda_depth: usize,
    stmt_before: u32,
    stmt_after: u32,
    empty_stmts: bool,
    has_value: bool,
    mentions_method: bool,
    writes_outer_local: bool,
}

impl KLambdaCandidate {
    const fn encloses(&self, err_stmt: u32) -> bool {
        if !self.empty_stmts {
            err_stmt > self.stmt_before && err_stmt <= self.stmt_after
        } else if self.has_value {
            err_stmt >= self.stmt_before && err_stmt <= self.stmt_after
        } else {
            false
        }
    }
}

struct KLambdaScanner {
    method: MethodId,
    stmt: u32,
    ordinal: usize,
    lambda_depth: usize,
    truncated: bool,
    out: Vec<KLambdaCandidate>,
}

impl KLambdaScanner {
    fn visit_stmts(&mut self, stmts: &[Stmt], depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.truncated = true;
            return;
        }
        for s in stmts {
            self.stmt = self.stmt.saturating_add(1);
            self.visit_stmt_one(s, depth + 1);
        }
    }

    fn visit_stmt_one(&mut self, s: &Stmt, depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.truncated = true;
            return;
        }
        match s {
            // Matches `dexrs_kotlin::check::checker`: `Labeled` checks its inner statement
            // without advancing `self.stmt`, and `For` visits `init`, `cond`, `body`, `update`.
            Stmt::Labeled { stmt, .. } => self.visit_stmt_one(stmt, depth + 1),
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                self.visit_stmts(init, depth + 1);
                if let Some(c) = cond {
                    self.visit_expr(c, depth + 1);
                }
                self.visit_stmts(body, depth + 1);
                for u in update {
                    self.visit_expr(u, depth + 1);
                }
            }
            _ => {
                walk::stmt_parts(s, &mut |p| match p {
                    walk::Part::Stmts(list) => self.visit_stmts(list, depth + 1),
                    walk::Part::Expr(e) => self.visit_expr(e, depth + 1),
                });
            }
        }
    }

    fn visit_expr(&mut self, e: &Expr, depth: usize) {
        if depth > walk::WALK_DEPTH {
            self.truncated = true;
            return;
        }
        if let ExprKind::KLambda(kl) = &e.kind {
            let ordinal = self.ordinal;
            self.ordinal = self.ordinal.saturating_add(1);
            let lambda_depth = self.lambda_depth;
            let stmt_before = self.stmt;
            self.lambda_depth = self.lambda_depth.saturating_add(1);
            self.visit_stmts(&kl.body.stmts, depth + 1);
            if let Some(v) = &kl.body.value {
                self.visit_expr(v, depth + 1);
            }
            self.lambda_depth = lambda_depth;
            let stmt_after = self.stmt;
            let mentions_method = stmts_mention_method(&kl.body.stmts, self.method)
                || kl
                    .body
                    .value
                    .as_deref()
                    .is_some_and(|v| expr_mentions_method(v, self.method));
            let writes_outer_local = klambda_writes_outer_local(kl);
            self.out.push(KLambdaCandidate {
                ordinal,
                lambda_depth,
                stmt_before,
                stmt_after,
                empty_stmts: kl.body.stmts.is_empty(),
                has_value: kl.body.value.is_some(),
                mentions_method,
                writes_outer_local,
            });
            return;
        }
        walk::expr_parts(e, &mut |p| match p {
            walk::Part::Expr(x) => self.visit_expr(x, depth + 1),
            walk::Part::Stmts(list) => self.visit_stmts(list, depth + 1),
        });
    }
}

/// Replaces the body of the specific `ExprKind::KLambda` enclosing `err_stmt` for folded lambda
/// `method` with a `Nothing`-typed `throw <throw_ty>()` stub. Returns `false` (leaving `stmts`
/// untouched) if no unique innermost enclosing `KLambda` matches `method` and `err_stmt`, or if
/// that lambda writes any outer local (which would alter `collect_body_stability` smart-cast
/// stability for subsequent lambdas or the outer `init` block).
fn stub_failing_klambda(
    stmts: &mut [Stmt],
    method: MethodId,
    err_stmt: u32,
    throw_ty: dexrs_model::TypeId,
) -> bool {
    let mut scanner = KLambdaScanner {
        method,
        stmt: 0,
        ordinal: 0,
        lambda_depth: 0,
        truncated: false,
        out: Vec::new(),
    };
    scanner.visit_stmts(stmts, 0);
    if scanner.truncated {
        return false;
    }
    let enclosing: Vec<&KLambdaCandidate> = scanner
        .out
        .iter()
        .filter(|c| c.mentions_method && c.encloses(err_stmt))
        .collect();
    let Some(max_depth) = enclosing.iter().map(|c| c.lambda_depth).max() else {
        return false;
    };
    let mut deepest = enclosing
        .into_iter()
        .filter(|c| c.lambda_depth == max_depth);
    let (Some(target), None) = (deepest.next(), deepest.next()) else {
        return false;
    };
    if target.writes_outer_local {
        return false;
    }
    let target_ordinal = target.ordinal;
    let mut cur_ordinal = 0usize;
    stub_klambda_by_ordinal_stmts(stmts, target_ordinal, &mut cur_ordinal, throw_ty, 0)
}

fn stub_klambda_by_ordinal_stmts(
    stmts: &mut [Stmt],
    target: usize,
    ordinal: &mut usize,
    throw_ty: dexrs_model::TypeId,
    depth: usize,
) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    for s in stmts {
        if stub_klambda_by_ordinal_stmt_one(s, target, ordinal, throw_ty, depth + 1) {
            return true;
        }
    }
    false
}

fn stub_klambda_by_ordinal_stmt_one(
    s: &mut Stmt,
    target: usize,
    ordinal: &mut usize,
    throw_ty: dexrs_model::TypeId,
    depth: usize,
) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    match s {
        Stmt::Labeled { stmt, .. } => {
            stub_klambda_by_ordinal_stmt_one(stmt, target, ordinal, throw_ty, depth + 1)
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            if stub_klambda_by_ordinal_stmts(init, target, ordinal, throw_ty, depth + 1) {
                return true;
            }
            if let Some(c) = cond {
                if stub_klambda_by_ordinal_expr(c, target, ordinal, throw_ty, depth + 1) {
                    return true;
                }
            }
            if stub_klambda_by_ordinal_stmts(body, target, ordinal, throw_ty, depth + 1) {
                return true;
            }
            for u in update {
                if stub_klambda_by_ordinal_expr(u, target, ordinal, throw_ty, depth + 1) {
                    return true;
                }
            }
            false
        }
        _ => {
            let mut hit = false;
            walk::stmt_parts_mut(s, &mut |p| {
                if hit {
                    return;
                }
                match p {
                    walk::PartMut::Stmts(list) => {
                        hit = stub_klambda_by_ordinal_stmts(
                            list,
                            target,
                            ordinal,
                            throw_ty,
                            depth + 1,
                        );
                    }
                    walk::PartMut::Stmt(inner) => {
                        hit = stub_klambda_by_ordinal_stmt_one(
                            inner,
                            target,
                            ordinal,
                            throw_ty,
                            depth + 1,
                        );
                    }
                    walk::PartMut::Expr(e) => {
                        hit = stub_klambda_by_ordinal_expr(e, target, ordinal, throw_ty, depth + 1);
                    }
                }
            });
            hit
        }
    }
}

fn stub_klambda_by_ordinal_expr(
    e: &mut Expr,
    target: usize,
    ordinal: &mut usize,
    throw_ty: dexrs_model::TypeId,
    depth: usize,
) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    if let ExprKind::KLambda(kl) = &mut e.kind {
        let cur = *ordinal;
        *ordinal = cur.saturating_add(1);
        if cur == target {
            let ty = JType::class(throw_ty);
            kl.body.stmts = vec![Stmt::Throw(Expr::synth(
                ExprKind::New {
                    ty: ty.clone(),
                    ctor: None,
                    outer: None,
                    args: Vec::new(),
                    body: None,
                },
                ty,
            ))];
            kl.body.value = None;
            return true;
        }
        if stub_klambda_by_ordinal_stmts(&mut kl.body.stmts, target, ordinal, throw_ty, depth + 1) {
            return true;
        }
        if let Some(v) = &mut kl.body.value {
            if stub_klambda_by_ordinal_expr(v, target, ordinal, throw_ty, depth + 1) {
                return true;
            }
        }
        return false;
    }
    let mut hit = false;
    walk::expr_parts_mut(e, &mut |p| {
        if hit {
            return;
        }
        match p {
            walk::PartMut::Expr(x) => {
                hit = stub_klambda_by_ordinal_expr(x, target, ordinal, throw_ty, depth + 1);
            }
            walk::PartMut::Stmts(list) => {
                hit = stub_klambda_by_ordinal_stmts(list, target, ordinal, throw_ty, depth + 1);
            }
            walk::PartMut::Stmt(inner) => {
                hit = stub_klambda_by_ordinal_stmt_one(inner, target, ordinal, throw_ty, depth + 1);
            }
        }
    });
    hit
}

/// Returns `true` if `kl` assigns or increments any local not declared inside `kl` (or if
/// walking `kl` exceeds `walk::WALK_DEPTH`).
fn klambda_writes_outer_local(kl: &KLambda) -> bool {
    let mut inner_locals: BTreeSet<LocalId> = kl.params.iter().map(|p| p.local).collect();
    let mut writes: Vec<LocalId> = Vec::new();
    let mut truncated = false;
    collect_stmts_locals_writes(
        &kl.body.stmts,
        &mut inner_locals,
        &mut writes,
        &mut truncated,
        0,
    );
    if let Some(v) = &kl.body.value {
        collect_expr_locals_writes(v, &mut inner_locals, &mut writes, &mut truncated, 0);
    }
    if truncated {
        return true;
    }
    writes.into_iter().any(|l| !inner_locals.contains(&l))
}

fn collect_stmts_locals_writes(
    stmts: &[Stmt],
    inner_locals: &mut BTreeSet<LocalId>,
    writes: &mut Vec<LocalId>,
    truncated: &mut bool,
    depth: usize,
) {
    if depth > walk::WALK_DEPTH {
        *truncated = true;
        return;
    }
    for s in stmts {
        match s {
            Stmt::Declare { local, .. } => {
                inner_locals.insert(*local);
            }
            Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => {
                inner_locals.insert(*var);
            }
            Stmt::Try {
                resources, catches, ..
            } => {
                for r in resources {
                    inner_locals.insert(r.local);
                }
                for c in catches {
                    inner_locals.insert(c.param);
                }
            }
            _ => {}
        }
        walk::stmt_parts(s, &mut |p| match p {
            walk::Part::Stmts(list) => {
                collect_stmts_locals_writes(list, inner_locals, writes, truncated, depth + 1);
            }
            walk::Part::Expr(e) => {
                collect_expr_locals_writes(e, inner_locals, writes, truncated, depth + 1);
            }
        });
    }
}

fn collect_expr_locals_writes(
    e: &Expr,
    inner_locals: &mut BTreeSet<LocalId>,
    writes: &mut Vec<LocalId>,
    truncated: &mut bool,
    depth: usize,
) {
    if depth > walk::WALK_DEPTH {
        *truncated = true;
        return;
    }
    match &e.kind {
        ExprKind::Assign { target, .. } => {
            if let ExprKind::Local(l) = target.kind {
                writes.push(l);
            }
        }
        ExprKind::Unary { op, e: x } if op.is_increment() => {
            if let ExprKind::Local(l) = x.kind {
                writes.push(l);
            }
        }
        ExprKind::Lambda { params, .. } => {
            inner_locals.extend(params.iter().copied());
        }
        ExprKind::KLambda(inner) => {
            inner_locals.extend(inner.params.iter().map(|p| p.local));
        }
        ExprKind::TryExpr { catches, .. } => {
            inner_locals.extend(catches.iter().map(|c| c.param));
        }
        ExprKind::When(w) => {
            if let Some(binding) = w.subject.as_ref().and_then(|s| s.binding) {
                inner_locals.insert(binding);
            }
        }
        _ => {}
    }
    walk::expr_parts(e, &mut |p| match p {
        walk::Part::Expr(x) => {
            collect_expr_locals_writes(x, inner_locals, writes, truncated, depth + 1);
        }
        walk::Part::Stmts(list) => {
            collect_stmts_locals_writes(list, inner_locals, writes, truncated, depth + 1);
        }
    });
}

fn stmts_mention_method(stmts: &[Stmt], method: MethodId) -> bool {
    walk::any_expr(stmts, |e| e.prov.is_some_and(|p| p.method == method))
}

fn expr_mentions_method(e: &Expr, method: MethodId) -> bool {
    let mut hit = false;
    let _ = walk::for_each_expr_in(e, &mut |x| {
        if x.prov.is_some_and(|p| p.method == method) {
            hit = true;
        }
    });
    hit
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test failures are the test's")]
mod tests {
    use dexrs_ast::{
        ClassAst, CtorKind, JClassKind, JParam, JRecordComponent, JType, LocalDecl, MethodAst,
        MethodKind, Stmt,
    };
    use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, TypeId};

    use super::verify_failure;

    /// `record Range(int lo, int hi)` with a constructor of `params` `int` parameters whose
    /// body is an implicit `super()`.
    fn record_and_ctor(params: usize) -> (ClassAst, MethodAst) {
        let mut class = ClassAst::new(ClassId(0), TypeId(7), AccessFlags::FINAL);
        class.kind = JClassKind::Record;
        for f in [FieldId(1), FieldId(2)] {
            class.record_components.push(JRecordComponent {
                field: f,
                ty: JType::INT,
                varargs: false,
                annotations: vec![],
            });
        }
        let mut m = MethodAst::new(
            MethodId(3),
            MethodKind::Constructor,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        for _ in 0..params {
            let local = m.body.add_local(LocalDecl::param(JType::INT)).unwrap();
            m.params.push(JParam {
                local,
                annotations: vec![],
            });
        }
        m.body.stmts = vec![Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        }];
        (class, m)
    }

    /// Finish checks a method with `verify_method`, which sees its class: a `compact` flag on
    /// a constructor that is not the record's canonical one fails with that reason and drops
    /// one tier (not straight to the bytecode tier), while the same body unflagged, and the
    /// flag on the canonical constructor, pass.
    #[test]
    fn a_compact_flag_on_a_non_canonical_constructor_drops_a_tier() {
        let (class, mut one) = record_and_ctor(1);
        assert!(verify_failure(&class, &one).is_none());
        one.compact = true;
        let f = verify_failure(&class, &one).unwrap();
        assert_eq!(f.method, MethodId(3));
        assert_eq!(f.reason, "verify");
        assert!(!f.to_bytecode);
        assert!(
            f.detail
                .as_deref()
                .is_some_and(|d| d.contains("compact constructor that is not the canonical")),
            "{:?}",
            f.detail
        );
        let (class, mut canonical) = record_and_ctor(2);
        canonical.compact = true;
        assert!(verify_failure(&class, &canonical).is_none());
    }

    #[test]
    fn idiom_budget_scales_for_kotlin_pass_count_and_keeps_java_unchanged() {
        assert_eq!(super::scaled_per_node(400, 44), 400);
        assert_eq!(super::scaled_per_node(400, 20), 400);
        // 127 Kotlin passes across MAX_ROUNDS = 8 requires > 1016 fuel/node of driver overhead.
        let kt = super::scaled_per_node(400, 127);
        assert!(
            kt > 127 * (dexrs_idioms::MAX_ROUNDS as u64),
            "expected Kotlin per-node budget {kt} > 127 * MAX_ROUNDS"
        );
        assert_eq!(super::scaled_per_node(0, 127), 0);
    }

    #[test]
    fn hidden_index_tracks_kotlin_regenerated_members_and_property_fields() {
        use dexrs_ast::{
            FieldAst, HiddenReason, HideKind, KClassKind, KFlags, KModifiers, KType, KVisibility,
            KotlinClassDecl, KotlinHide, MemberAst, Modality, PropertyAst, PropertyId, UnitAst,
        };

        let mut class = ClassAst::new(ClassId(0), TypeId(1), AccessFlags::PUBLIC);
        let prop_field = FieldId(10);
        let getter_m = MethodId(20);
        let data_m = MethodId(21);
        let lambda_m = MethodId(22);

        let mut f = FieldAst::new(prop_field, AccessFlags::PRIVATE, JType::INT);
        f.hidden = Some(HiddenReason::new(HideKind::Kotlin(KotlinHide::Accessor(
            PropertyId {
                class: ClassId(0),
                index: 0,
            },
        ))));
        let mut gm = MethodAst::new(
            getter_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::INT,
        );
        gm.hidden = Some(HiddenReason::new(HideKind::Kotlin(KotlinHide::Accessor(
            PropertyId {
                class: ClassId(0),
                index: 0,
            },
        ))));
        let mut dm = MethodAst::new(
            data_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::INT,
        );
        dm.hidden = Some(HiddenReason::new(HideKind::Kotlin(KotlinHide::DataMember)));
        let mut lm = MethodAst::new(
            lambda_m,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        lm.hidden = Some(HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass)));

        class.members = vec![
            MemberAst::Field(f),
            MemberAst::Method(gm),
            MemberAst::Method(dm),
            MemberAst::Method(lm),
        ];
        class.kotlin = Some(Box::new(KotlinClassDecl {
            kind: KClassKind::Class,
            modifiers: KModifiers {
                visibility: KVisibility::Public,
                modality: Modality::Final,
                flags: KFlags::default(),
                jvm: vec![],
            },
            type_params: vec![],
            supertypes: vec![],
            primary: None,
            properties: vec![PropertyAst {
                name: "x".into(),
                ty: KType::not_null(JType::INT),
                mutable: false,
                field: Some(prop_field),
                getter: Some(getter_m),
                setter: None,
                setter_access: None,
                lateinit: false,
                constant: false,
                jvm_field: false,
                init: None,
                delegate: None,
                get_body: None,
                set_body: None,
                annotations: vec![],
                modifiers: KModifiers {
                    visibility: KVisibility::Public,
                    modality: Modality::Final,
                    flags: KFlags::default(),
                    jvm: vec![],
                },
            }],
            init_order: vec![],
            companion: None,
            locals: vec![],
        }));

        let unit = UnitAst::new(ClassId(0), vec![class]);
        let ix = super::HiddenIndex::of(&unit);
        assert!(ix.listed.contains(&prop_field));
        assert!(ix.regenerated.contains(&getter_m));
        assert!(ix.regenerated.contains(&data_m));
        assert!(!ix.regenerated.contains(&lambda_m));
    }

    #[test]
    #[allow(clippy::expect_used, clippy::panic)]
    fn resolve_kotlin_property_members_finds_companion_and_multifile_backing_fields() {
        use dexrs_container::Artifact;
        use dexrs_model::{Program, Role};
        use dexrs_plugin::Hooks;
        use dexrs_structure::OutputTarget;

        use crate::options::DecompileOptions;

        let framework = crate::embedded_framework().expect("embedded framework");
        for fixture in [
            "kotlin-objects.dex",
            "kotlin-multifile.dex",
            "kotlin-classes.dex",
            "kotlin-special.dex",
        ] {
            let path = dexrs_testkit::fixtures_dir().join(fixture);
            let artifact = Artifact::open(&path).unwrap();
            let entries = artifact.dex_entries().unwrap();
            let mut program = Program::new();
            program.set_framework(&framework).unwrap();
            for e in &entries {
                let dex = e.open().unwrap();
                program
                    .add_dex_with(&e.to_string(), dex, Role::Primary, e.is_art_loadable())
                    .unwrap();
            }
            program.finish().unwrap();
            program.build_xrefs();

            let opts = DecompileOptions {
                target: OutputTarget::Kotlin,
                threads: 1,
                ..DecompileOptions::default()
            };
            let plan = crate::plan(&program, &opts, &Hooks::none());
            let planned = crate::kotlin_plan::of(&plan).expect("kotlin plan");
            let kp = &planned.program;
            let s = program.symbols();

            // Every backing field mapped by MetadataIndex must also be resolved by
            // `resolve_kotlin_property_members` (catching moved companion outer-class fields
            // and MultiFileClassPart k=4 facade fields).
            let mut checked = 0usize;
            for def in program.classes() {
                for f in &def.fields {
                    let Some(decl) = kp.decl_of_field(f.id) else {
                        continue;
                    };
                    let dexrs_kotlin::MemberDeclKind::Field(idx) = decl.kind else {
                        continue;
                    };
                    let pid = dexrs_ast::PropertyId {
                        class: decl.class,
                        index: idx,
                    };
                    let (resolved_field, _, _) =
                        super::resolve_kotlin_property_members(&program, plan.aliases(), kp, pid);
                    assert_eq!(
                        resolved_field,
                        Some(f.id),
                        "{fixture}: property {pid:?} missed backing field {} on {}",
                        s.field_descriptor(f.id),
                        s.type_desc(def.ty),
                    );
                    checked += 1;
                }
            }
            assert!(checked > 0, "{fixture}: expected Kotlin property fields");

            if fixture == "kotlin-objects.dex" {
                let maker_ty = s.lookup_type("Lfx/kotlin/objects/Token$Maker;").unwrap();
                let maker_cid = program.class_id(maker_ty).unwrap();
                let empty_pid = dexrs_ast::PropertyId {
                    class: maker_cid,
                    index: 0,
                };
                let (empty_field, _, _) =
                    super::resolve_kotlin_property_members(&program, plan.aliases(), kp, empty_pid);
                let empty_field =
                    empty_field.expect("Token$Maker.EMPTY must resolve to Token;->EMPTY");
                assert_eq!(
                    s.field_descriptor(empty_field),
                    "Lfx/kotlin/objects/Token;->EMPTY:Lfx/kotlin/objects/Token;"
                );

                // Find Counter$Companion.total (companion var with moved field + getter/setter).
                let comp_ty = s
                    .lookup_type("Lfx/kotlin/objects/Counter$Companion;")
                    .unwrap();
                let comp_cid = program.class_id(comp_ty).unwrap();
                let comp_props = match &kp.metadata(comp_cid).unwrap().metadata {
                    dexrs_kotlin::KotlinMetadata::Class(c) => &c.properties,
                    other => panic!("expected Class metadata, got {other:?}"),
                };
                let total_idx = comp_props
                    .iter()
                    .position(|p| p.name == "total")
                    .expect("Counter$Companion.total");
                let total_pid = dexrs_ast::PropertyId {
                    class: comp_cid,
                    index: u32::try_from(total_idx).unwrap(),
                };
                let (total_field, total_getter, _) =
                    super::resolve_kotlin_property_members(&program, plan.aliases(), kp, total_pid);
                let total_field =
                    total_field.expect("Counter$Companion.total must resolve to Counter;->total");
                assert_eq!(
                    s.field_descriptor(total_field),
                    "Lfx/kotlin/objects/Counter;->total:I"
                );
                assert!(
                    total_getter.is_some(),
                    "Counter$Companion.total has a getter"
                );

                // End-to-end check: cross-unit PropRef::Kotlin in a method body AND in
                // `named_enum_constants` populates `NameEnv` and makes `print_kotlin` emit
                // exact `FieldRead`/`FieldWrite` spans targeting the moved outer-class fields.
                let caller_ty = s.lookup_type("Lfx/kotlin/objects/Idle;").unwrap();
                let caller_cid = program.class_id(caller_ty).unwrap();
                let mut caller_cls = ClassAst::new(caller_cid, caller_ty, AccessFlags::PUBLIC);
                let mut caller_m = MethodAst::new(
                    MethodId(0),
                    MethodKind::Static,
                    AccessFlags::PUBLIC | AccessFlags::STATIC,
                    JType::VOID,
                );
                let empty_read = dexrs_ast::Expr::synth(
                    dexrs_ast::ExprKind::PropertyRead {
                        recv: None,
                        prop: dexrs_ast::PropRef::Kotlin(empty_pid),
                    },
                    JType::class(s.lookup_type("Lfx/kotlin/objects/Token;").unwrap()),
                );
                let total_read = dexrs_ast::Expr::synth(
                    dexrs_ast::ExprKind::PropertyRead {
                        recv: None,
                        prop: dexrs_ast::PropRef::Kotlin(total_pid),
                    },
                    JType::INT,
                );
                let total_write = dexrs_ast::Expr::synth(
                    dexrs_ast::ExprKind::Assign {
                        target: Box::new(total_read.clone()),
                        op: None,
                        value: Box::new(dexrs_ast::Expr::lit(
                            dexrs_ast::Literal::Int(1),
                            JType::INT,
                        )),
                    },
                    JType::INT,
                );
                caller_m.body.stmts = vec![
                    Stmt::Expr(empty_read.clone()),
                    Stmt::Expr(total_read),
                    Stmt::Expr(total_write),
                ];
                caller_cls
                    .members
                    .push(dexrs_ast::MemberAst::Method(caller_m));
                let ast = dexrs_ast::UnitAst::new(caller_cid, vec![caller_cls]);

                let mut env = dexrs_ast::NameEnv::default();
                env.add_kotlin_property(empty_pid, "EMPTY");
                env.add_kotlin_property_owner(empty_pid, maker_ty);
                env.add_kotlin_property(total_pid, "total");
                env.add_kotlin_property_owner(total_pid, comp_ty);
                super::add_kotlin_property_nav_members(
                    &program,
                    plan.aliases(),
                    planned,
                    &ast,
                    &mut env,
                );
                assert_eq!(
                    env.kotlin_property_members(empty_pid),
                    Some((Some(empty_field), None, None))
                );
                assert_eq!(
                    env.kotlin_property_members(total_pid).unwrap().0,
                    Some(total_field)
                );

                let print_opts = dexrs_ast::PrintOptions {
                    nav: true,
                    ..dexrs_ast::PrintOptions::default()
                };
                let ctx = dexrs_ast::PrintContext {
                    symbols: s,
                    aliases: plan.aliases(),
                    env: &env,
                    options: &print_opts,
                };
                let ko = dexrs_ast::print_kotlin(&ast, &ctx);
                let nav = ko.nav.expect("print_kotlin nav");
                assert!(
                    nav.spans.iter().any(|sp| {
                        sp.kind == dexrs_ast::NavKind::FieldRead
                            && sp.target == dexrs_ast::NavTarget::Field(empty_field)
                    }),
                    "expected FieldRead for Token;->EMPTY in {:?}",
                    nav.spans
                );
                assert!(
                    nav.spans.iter().any(|sp| {
                        sp.kind == dexrs_ast::NavKind::FieldRead
                            && sp.target == dexrs_ast::NavTarget::Field(total_field)
                    }),
                    "expected FieldRead for Counter;->total in {:?}",
                    nav.spans
                );
                assert!(
                    nav.spans.iter().any(|sp| {
                        sp.kind == dexrs_ast::NavKind::FieldWrite
                            && sp.target == dexrs_ast::NavTarget::Field(total_field)
                    }),
                    "expected FieldWrite for Counter;->total in {:?}",
                    nav.spans
                );

                // Also verify `named_enum_constants` arguments are walked by
                // `add_kotlin_property_nav_members`.
                let mut enum_cls = ClassAst::new(caller_cid, caller_ty, AccessFlags::PUBLIC);
                enum_cls.named_enum_constants.push((
                    0,
                    dexrs_ast::JEnumConstantNamed {
                        name: "A".into(),
                        args: vec![empty_read],
                        body: None,
                        locals: Vec::new(),
                        annotations: Vec::new(),
                        comments: Vec::new(),
                    },
                ));
                let enum_ast = dexrs_ast::UnitAst::new(caller_cid, vec![enum_cls]);
                let mut enum_env = dexrs_ast::NameEnv::default();
                super::add_kotlin_property_nav_members(
                    &program,
                    plan.aliases(),
                    planned,
                    &enum_ast,
                    &mut enum_env,
                );
                assert_eq!(
                    enum_env.kotlin_property_members(empty_pid),
                    Some((Some(empty_field), None, None))
                );
            }
            if fixture == "kotlin-multifile.dex" {
                let part_ty = s
                    .lookup_type("Lfx/kotlin/multifile/Multi__PartAKt;")
                    .unwrap();
                let part_cid = program.class_id(part_ty).unwrap();
                let props = match &kp.metadata(part_cid).unwrap().metadata {
                    dexrs_kotlin::KotlinMetadata::MultiFileClassPart { package, .. } => {
                        &package.properties
                    }
                    other => panic!("expected MultiFileClassPart, got {other:?}"),
                };
                let part_a_idx = props
                    .iter()
                    .position(|p| p.name == "PART_A")
                    .expect("PART_A property");
                let part_a_pid = dexrs_ast::PropertyId {
                    class: part_cid,
                    index: u32::try_from(part_a_idx).unwrap(),
                };
                let (part_a_field, _, _) = super::resolve_kotlin_property_members(
                    &program,
                    plan.aliases(),
                    kp,
                    part_a_pid,
                );
                let part_a_field =
                    part_a_field.expect("Multi__PartAKt.PART_A must resolve to Multi;->PART_A");
                assert_eq!(
                    s.field_descriptor(part_a_field),
                    "Lfx/kotlin/multifile/Multi;->PART_A:Ljava/lang/String;"
                );
            }
        }
    }

    #[test]
    fn stub_failing_klambda_targets_enclosing_stmt_and_respects_outer_local_writes() {
        use dexrs_ast::{
            Expr, ExprKind, JUnOp, KBlock, KLambda, LambdaOrigin, LambdaParam, Literal, LocalId,
            Provenance,
        };
        use dexrs_model::CodeUnit;

        let m_lam = MethodId(50);
        let m_inner = MethodId(51);
        let throw_ty = TypeId(99);
        let prov = |m: MethodId| Provenance {
            method: m,
            at: CodeUnit(0),
        };
        let int_lit = |m: MethodId| {
            let mut e = Expr::lit(Literal::Int(1), JType::INT);
            e.prov = Some(prov(m));
            e
        };
        let make_klambda = |params: Vec<LambdaParam>, stmts: Vec<Stmt>, m: MethodId| {
            Expr::synth(
                ExprKind::KLambda(Box::new(KLambda {
                    params,
                    body: KBlock { stmts, value: None },
                    suspend: false,
                    composable: false,
                    receiver: None,
                    sam_ctor: None,
                    origin: LambdaOrigin::Impl(m),
                })),
                JType::Null,
            )
        };

        // Two sibling lambdas mentioning the same method `m_lam`:
        // Stmt 1 -> L0 (body stmt 2); Stmt 3 -> L1 (body stmt 4).
        // Failing at err.stmt == 4 must stub ONLY L1, leaving L0 intact.
        let mut stmts = vec![
            Stmt::Expr(make_klambda(
                vec![],
                vec![Stmt::Expr(int_lit(m_lam))],
                m_lam,
            )),
            Stmt::Expr(make_klambda(
                vec![],
                vec![Stmt::Expr(int_lit(m_lam))],
                m_lam,
            )),
        ];
        // `err.stmt == 1` is on the outer stmt before L0's body stmt (2): must not stub.
        assert!(!super::stub_failing_klambda(&mut stmts, m_lam, 1, throw_ty));
        assert!(super::stub_failing_klambda(&mut stmts, m_lam, 4, throw_ty));
        match &stmts[0] {
            Stmt::Expr(Expr {
                kind: ExprKind::KLambda(kl),
                ..
            }) => assert!(matches!(kl.body.stmts.first(), Some(Stmt::Expr(_)))),
            other => panic!("unexpected stmt 0: {other:?}"),
        }
        match &stmts[1] {
            Stmt::Expr(Expr {
                kind: ExprKind::KLambda(kl),
                ..
            }) => assert!(matches!(kl.body.stmts.first(), Some(Stmt::Throw(_)))),
            other => panic!("unexpected stmt 1: {other:?}"),
        }

        // A lambda that writes an outer local (`LocalId(0)`) via Assign or Unary++ must NOT be stubbed.
        let outer_local = LocalId(0);
        let assign_outer = Expr {
            kind: ExprKind::Assign {
                target: Box::new(Expr::local(outer_local, JType::INT)),
                op: None,
                value: Box::new(int_lit(m_lam)),
            },
            ty: JType::INT,
            prov: Some(prov(m_lam)),
        };
        let mut writes_outer = vec![Stmt::Expr(make_klambda(
            vec![],
            vec![Stmt::Expr(assign_outer)],
            m_lam,
        ))];
        assert!(!super::stub_failing_klambda(
            &mut writes_outer,
            m_lam,
            2,
            throw_ty
        ));

        let inc_outer = Expr {
            kind: ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(Expr::local(outer_local, JType::INT)),
            },
            ty: JType::INT,
            prov: Some(prov(m_lam)),
        };
        let mut incs_outer = vec![Stmt::Expr(make_klambda(
            vec![],
            vec![Stmt::Expr(inc_outer)],
            m_lam,
        ))];
        assert!(!super::stub_failing_klambda(
            &mut incs_outer,
            m_lam,
            2,
            throw_ty
        ));

        // A lambda that writes ONLY its own parameter (`LocalId(1)`) or an inner `Declare`
        // (`LocalId(2)`) IS safe to stub.
        let param_local = LocalId(1);
        let inner_local = LocalId(2);
        let assign_inner = Expr {
            kind: ExprKind::Assign {
                target: Box::new(Expr::local(inner_local, JType::INT)),
                op: None,
                value: Box::new(int_lit(m_inner)),
            },
            ty: JType::INT,
            prov: Some(prov(m_inner)),
        };
        let mut safe_inner = vec![Stmt::Expr(make_klambda(
            vec![LambdaParam {
                local: param_local,
                typed: false,
                it: false,
            }],
            vec![
                Stmt::Declare {
                    local: inner_local,
                    init: Some(Expr::local(param_local, JType::INT)),
                },
                Stmt::Expr(assign_inner),
            ],
            m_inner,
        ))];
        assert!(super::stub_failing_klambda(
            &mut safe_inner,
            m_inner,
            3,
            throw_ty
        ));
    }

    #[test]
    fn fast_placement_index_matches_reference_placement_index() {
        use std::collections::BTreeSet;

        use dexrs_ast::{Expr, ExprKind, HiddenReason, HideKind, MemberAst, UnitAst};
        use dexrs_idioms::PlacementIndex;
        use dexrs_model::Symbols;

        let symbols = Symbols::new();
        let top_id = ClassId(0);
        let top_ty = TypeId(100);
        let c1 = ClassId(1);
        let t1 = TypeId(101);
        let c2 = ClassId(2);
        let t2 = TypeId(102);
        let c3 = ClassId(3);
        let t3 = TypeId(103);
        let c4 = ClassId(4);
        let t4 = TypeId(104);
        let dead_a = ClassId(5);
        let dead_a_ty = TypeId(105);
        let dead_b = ClassId(6);
        let dead_b_ty = TypeId(106);

        let m1 = MethodId(10);
        let m2 = MethodId(11);
        let m_c1 = MethodId(12);
        let m_dead_a = MethodId(13);

        let ref_ty = |ty: TypeId| {
            Stmt::Expr(Expr::synth(
                ExprKind::ClassLit(JType::class(ty)),
                JType::class(ty),
            ))
        };

        // `top` has methods `m1` (names t1, t2) and `m2` (names t3), and member classes c1..c4.
        let mut top = ClassAst::new(top_id, top_ty, AccessFlags::PUBLIC);
        let mut meth1 = MethodAst::new(m1, MethodKind::Instance, AccessFlags::PUBLIC, JType::VOID);
        meth1.body.stmts = vec![ref_ty(t1), ref_ty(t2)];
        let mut meth2 = MethodAst::new(m2, MethodKind::Instance, AccessFlags::PUBLIC, JType::VOID);
        meth2.body.stmts = vec![ref_ty(t3)];
        top.members = vec![
            MemberAst::Method(meth1),
            MemberAst::Method(meth2),
            MemberAst::Class(c1),
            MemberAst::Class(c2),
            MemberAst::Class(c3),
            MemberAst::Class(c4),
        ];

        // `c1` references `t2` (same enclosing method `m1`!). Before `c1` moves into `m1`,
        // `c1` is reachable from `top` as a member class so `c2` is named outside `m1`;
        // AFTER `c1` moves into `m1`, `c1` is only reachable via `m1`, so `c2` becomes
        // only-named-in `m1`!
        let mut cls1 = ClassAst::new(c1, t1, AccessFlags::STATIC);
        let mut mc1 = MethodAst::new(m_c1, MethodKind::Instance, AccessFlags::PUBLIC, JType::VOID);
        mc1.body.stmts = vec![ref_ty(t2)];
        cls1.members.push(MemberAst::Method(mc1));

        let cls2 = ClassAst::new(c2, t2, AccessFlags::STATIC);
        let cls3 = ClassAst::new(c3, t3, AccessFlags::STATIC);
        let cls4 = ClassAst::new(c4, t4, AccessFlags::STATIC);

        // Unreachable dead cycle `dead_a <-> dead_b` that also references `t4`: must NOT
        // block `c4` from being placed in `m1`.
        let mut cls_da = ClassAst::new(dead_a, dead_a_ty, AccessFlags::STATIC);
        let mut mda = MethodAst::new(
            m_dead_a,
            MethodKind::Instance,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        mda.body.stmts = vec![Stmt::LocalClass(dead_b), ref_ty(t4)];
        cls_da.members.push(MemberAst::Method(mda));
        let mut cls_db = ClassAst::new(dead_b, dead_b_ty, AccessFlags::STATIC);
        cls_db.members.push(MemberAst::Class(dead_a));

        let unit = UnitAst::new(top_id, vec![top, cls1, cls2, cls3, cls4, cls_da, cls_db]);
        let targets = [c1, c2, c3, c4];
        let mut ref_idx = PlacementIndex::build(&unit, &symbols, &targets);
        let mut fast_idx = super::FastPlacementIndex::build(&unit, &symbols, &targets);
        let mut scratch = super::BfsScratch::new(unit.classes.len());

        let queries = [
            (c1, t1, m1),
            (c1, t1, m2),
            (c2, t2, m1),
            (c2, t2, m2),
            (c3, t3, m1),
            (c3, t3, m2),
            (c4, t4, m1),
            (c4, t4, m2),
        ];
        // Initial state: c1 is a member of `top`, so c2 is NOT only named in `m1`.
        assert!(!fast_idx.only_named_in(c2, t2, m1, &mut scratch));
        // Dead cycle referencing `t4` is unreachable, so `c4` IS only named in `m1`.
        assert!(fast_idx.only_named_in(c4, t4, m1, &mut scratch));
        for &(cid, ty, mid) in &queries {
            assert_eq!(
                fast_idx.only_named_in(cid, ty, mid, &mut scratch),
                ref_idx.only_named_in(cid, ty, mid),
                "initial mismatch on ({cid:?}, {mid:?})"
            );
        }

        // Move `c1` into `m1`: now `c2` MUST become only-named-in `m1`!
        ref_idx.move_to_local(c1, m1);
        fast_idx.move_to_local(c1, m1, 0);
        assert!(fast_idx.only_named_in(c2, t2, m1, &mut scratch));
        assert!(!fast_idx.only_named_in(c2, t2, m2, &mut scratch));
        for &(cid, ty, mid) in &queries {
            assert_eq!(
                fast_idx.only_named_in(cid, ty, mid, &mut scratch),
                ref_idx.only_named_in(cid, ty, mid),
                "after moving c1 mismatch on ({cid:?}, {mid:?})"
            );
        }

        // Move `c2` into `m1` and `c3` into `m2`.
        ref_idx.move_to_local(c2, m1);
        fast_idx.move_to_local(c2, m1, 0);
        ref_idx.move_to_local(c3, m2);
        fast_idx.move_to_local(c3, m2, 0);
        for &(cid, ty, mid) in &queries {
            assert_eq!(
                fast_idx.only_named_in(cid, ty, mid, &mut scratch),
                ref_idx.only_named_in(cid, ty, mid),
                "final mismatch on ({cid:?}, {mid:?})"
            );
        }

        // Hidden top class: nothing is reachable, so every query returns `true`.
        let mut hidden_unit = unit.clone();
        hidden_unit.classes[0].hidden = Some(HiddenReason::new(HideKind::Anonymous));
        let ref_hidden = PlacementIndex::build(&hidden_unit, &symbols, &targets);
        let fast_hidden = super::FastPlacementIndex::build(&hidden_unit, &symbols, &targets);
        let mut hidden_scratch = super::BfsScratch::new(hidden_unit.classes.len());
        for &(cid, ty, mid) in &queries {
            assert_eq!(
                fast_hidden.only_named_in(cid, ty, mid, &mut hidden_scratch),
                ref_hidden.only_named_in(cid, ty, mid),
                "hidden top mismatch on ({cid:?}, {mid:?})"
            );
        }

        // ReachGraph incremental updates must match `printed_classes` on dead cycles becoming live.
        let mut unit2 = unit;
        let by_id: std::collections::HashMap<ClassId, usize> = unit2
            .classes
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i))
            .collect();
        let mut rg = super::ReachGraph::build(&unit2, &by_id);
        let check_reach = |u: &UnitAst, rg: &super::ReachGraph| {
            let expected: BTreeSet<ClassId> =
                dexrs_idioms::printed_classes(u).into_iter().collect();
            let got: BTreeSet<ClassId> = u
                .classes
                .iter()
                .enumerate()
                .filter(|&(i, _)| rg.is_reached(i))
                .map(|(_, c)| c.id)
                .collect();
            assert_eq!(got, expected);
        };
        check_reach(&unit2, &rg);
        // Attach `dead_a` to `top`: BOTH `dead_a` and `dead_b` must become reached!
        unit2.classes[0].members.push(MemberAst::Class(dead_a));
        rg.add_edge_and_propagate(0, by_id[&dead_a]);
        check_reach(&unit2, &rg);
    }

    #[test]
    fn place_index_scales_linearly_on_2000_unplaced_local_classes() {
        use std::collections::HashMap;
        use std::time::{Duration, Instant};

        use dexrs_ast::{Expr, ExprKind, MemberAst, UnitAst};
        use dexrs_model::Symbols;

        const N: u32 = 2_000;
        let symbols = Symbols::new();
        let top_id = ClassId(0);
        let top_ty = TypeId(0);

        let mut classes = Vec::with_capacity((N + 1) as usize);
        let mut top = ClassAst::new(top_id, top_ty, AccessFlags::PUBLIC);
        let mut locals: Vec<(ClassId, TypeId, MethodId)> = Vec::with_capacity(N as usize);
        let mut parents: HashMap<TypeId, TypeId> = HashMap::with_capacity(N as usize);

        for i in 1..=N {
            let cid = ClassId(i);
            let ty = TypeId(i);
            let mid = MethodId(i);
            let mut m = MethodAst::new(mid, MethodKind::Instance, AccessFlags::PUBLIC, JType::VOID);
            m.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::ClassLit(JType::class(ty)),
                JType::class(ty),
            )));
            top.members.push(MemberAst::Method(m));
            top.members.push(MemberAst::Class(cid));
            locals.push((cid, ty, mid));
            parents.insert(ty, top_ty);
        }
        classes.push(top);
        for i in 1..=N {
            let cid = ClassId(i);
            let ty = TypeId(i);
            let mut c = ClassAst::new(cid, ty, AccessFlags::STATIC);
            let mut run = MethodAst::new(
                MethodId(N + i),
                MethodKind::Instance,
                AccessFlags::PUBLIC,
                JType::VOID,
            );
            run.body.stmts.push(Stmt::Expr(Expr::synth(
                ExprKind::OuterThis(top_ty),
                JType::class(top_ty),
            )));
            c.members.push(MemberAst::Method(run));
            classes.push(c);
        }

        let unit = UnitAst::new(top_id, classes);
        let target_ids: Vec<ClassId> = locals.iter().map(|&(cid, _, _)| cid).collect();
        let start = Instant::now();
        let needs_outer = super::outer_instance_needed(&parents, &unit);
        assert_eq!(needs_outer.len(), N as usize);
        let mut idx = super::FastPlacementIndex::build(&unit, &symbols, &target_ids);
        let mut scratch = super::BfsScratch::new(unit.classes.len());
        let mut moved = 0usize;
        for &(cid, ty, mid) in &locals {
            assert!(idx.only_named_in(cid, ty, mid, &mut scratch));
            idx.move_to_local(cid, mid, 0);
            moved += 1;
        }
        let elapsed = start.elapsed();
        assert_eq!(moved, N as usize);
        assert!(
            elapsed < Duration::from_secs(1),
            "2,000 unplaced local classes took {elapsed:?} (expected < 1s)"
        );
    }
}
