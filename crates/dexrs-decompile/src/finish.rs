//! Finish (`docs/DECOMPILE.md` §10): the rounds of assembly, idioms, checks and tier drops,
//! derived hiding, class placement and printing.
//!
//! Each round assembles the unit from the methods' current tiers, runs the idiom fixpoint
//! and then legalise over the whole unit, applies the class-level fallbacks of the classes
//! the passes did not handle, places the classes no pass placed, derives hiding, and checks
//! every printed body (`dexrs_ast::verify`, `dexrs_idioms::check_types`, every synthesised
//! method and field initialiser). A failing method drops one tier (a body that refers to a
//! field whose stores a pass removed, or calls a method with fewer printed parameters than
//! it passes, drops to the bytecode tier) and the next round starts again from the
//! skeleton, so a rebuilt body passes through the idioms and legalise again and a pass that
//! can no longer apply to its class is not applied: undoing a class-level pass is
//! rebuilding the unit without it. A fixpoint that runs out of fuel drops the methods it
//! was rewriting one tier with the reason `budget`. Rounds end when every printed body
//! passes; a method listed by the printer as nested too deep drops a tier too.
//!
//! The rounds are bounded: after [`MAX_ROUNDS`] ordinary rounds a failing method drops
//! straight to the bytecode tier, and after [`FINAL_ROUNDS`] more the unit prints as it is.
//!
//! Time: what a round spends on one method (its checks, its restructuring after a tier
//! drop) is added to that method's own time; the rest of the round (assembly, the idiom
//! fixpoint, legalise, the class-level fallbacks, hiding, placement, the unit-wide checks
//! and printing) is shared out among the unit's methods with code in proportion to the
//! size of their printed bodies ([`apportion`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use dexrs_ast::{
    ClassNesting, ExprKind, HiddenReason, HideKind, JavaOutput, MemberAst, MemberKey, PrintContext,
    Stmt, Tier, UnitAst, print_java, verify,
};
use dexrs_idioms::{
    IdiomTarget, Scope, UnitFacts, UnitIndex, check_expr, check_synth, check_types_with_fuel, hide,
    pass_list, printed_classes, printed_refs, printed_refs_without, run_fixpoint, run_legalise,
    walk,
};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{AccessFlags, ClassId, Enclosing, FieldId, MethodId};

use crate::classlevel;
use crate::driver::{Cx, MethodState, restructure};

/// The ordinary rounds of a unit, in which a failing method drops one tier.
const MAX_ROUNDS: usize = 8;

/// The rounds after the ordinary ones, in which a failing method drops straight to the
/// bytecode tier; past them the unit prints as it is.
const FINAL_ROUNDS: usize = 4;

/// What finishing a unit produced.
pub(crate) struct Finished {
    pub ast: UnitAst,
    pub output: JavaOutput,
    /// The passes that changed each method, from the last round.
    pub passes: BTreeMap<MethodId, Vec<&'static str>>,
    /// The classes printed through a class-level fallback, with its kind and order source.
    pub class_fallbacks: BTreeMap<ClassId, classlevel::ClassFallback>,
}

/// One method's failure in a round.
struct Failure {
    method: MethodId,
    reason: String,
    /// What a `verify` or `types` check found, for the report.
    detail: Option<String>,
    to_bytecode: bool,
}

impl Failure {
    /// A failure without a detail.
    fn new(method: MethodId, reason: impl Into<String>, to_bytecode: bool) -> Self {
        Self {
            method,
            reason: reason.into(),
            detail: None,
            to_bytecode,
        }
    }
}

/// Runs the rounds of one unit.
pub(crate) fn run(
    cx: &mut Cx<'_, '_>,
    states: &mut [MethodState],
    budgets_hit: &mut BTreeSet<&'static str>,
) -> Finished {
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
        let mut ast = crate::skeleton::build(cx, states);
        let lift_budget = cx.opts.budgets.lift;
        let program = cx.program;
        let lift_other = move |m: MethodId| {
            dexrs_lift::lift_method(program, m, &mut Fuel::new(lift_budget)).ok()
        };
        let facts = UnitFacts {
            program: cx.program,
            plan: cx.plan,
            sigs: &cx.sigs,
            methods: &cx.facts,
            lift_other: &lift_other,
            unit: cx.unit,
        };
        let size = unit_size(&ast);
        let budget = cx
            .opts
            .budgets
            .idioms
            .saturating_add(cx.opts.budgets.idioms_per_node.saturating_mul(size));
        let mut failures: Vec<Failure> = Vec::new();
        let mut report = run_fixpoint(
            &mut ast,
            &facts,
            &pass_list(IdiomTarget::Java),
            &mut Fuel::new(budget),
        );
        if report.budget_exhausted {
            // An exhausted idiom budget drops the methods the fixpoint was rewriting one
            // tier (all of the unit's bodies when it changed none yet).
            budgets_hit.insert("idioms");
            let changed: Vec<MethodId> = if report.changed.is_empty() {
                states.iter().map(|s| s.id).collect()
            } else {
                report.changed.keys().copied().collect()
            };
            for m in changed {
                if state(states, m).is_some_and(|s| s.has_code && s.tier <= Tier::Statement) {
                    failures.push(Failure::new(m, "budget", false));
                }
            }
        }
        // Legalise runs after every fixpoint, on a budget of its own. When it runs out, the
        // bodies it did not reach lack casts and qualifications that may change their
        // meaning, and which ones it reached is not known: every body of the unit at tier 1
        // or 2 drops one tier with the reason `budget`.
        let legal = run_legalise(&mut ast, &facts, &mut Fuel::new(budget));
        if legal.budget_exhausted {
            budgets_hit.insert("legalise");
            for st in states.iter() {
                if st.has_code && st.tier <= Tier::Statement {
                    failures.push(Failure::new(st.id, "budget", false));
                }
            }
        }
        report.absorb(legal);
        let mut class_fallbacks = BTreeMap::new();
        let forced = classlevel::apply(cx, &mut ast, states, &mut class_fallbacks);
        failures.extend(
            forced
                .into_iter()
                .map(|(method, reason)| Failure::new(method, reason, true)),
        );
        derive_hiding(cx, &mut ast, &mut failures);
        place(cx, &mut ast);
        if failures.is_empty() || last {
            failures.extend(check(cx, &facts, &ast, &mut own));
            failures.extend(static_init_exceptions(cx, &ast));
        }
        if last {
            // Whatever still fails stays as it is: every method that could drop did.
            let output = print(cx, &ast);
            account(states, &ast, round_start.elapsed(), &own);
            return Finished {
                ast,
                output,
                passes: report.changed,
                class_fallbacks,
            };
        }
        if failures.is_empty() {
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
            if deep.is_empty() {
                account(states, &ast, round_start.elapsed(), &own);
                return Finished {
                    ast,
                    output,
                    passes: report.changed,
                    class_fallbacks,
                };
            }
            failures.extend(
                deep.into_iter()
                    .map(|m| Failure::new(m, "structure: too deep", false)),
            );
        }
        let mut dropped = false;
        let mut done: BTreeSet<MethodId> = BTreeSet::new();
        for f in failures {
            if !done.insert(f.method) {
                continue;
            }
            // Past the ordinary rounds a failing method goes straight to the bytecode tier.
            let to_bytecode = f.to_bytecode || strict;
            let start = Instant::now();
            dropped |= drop_tier(cx, states, f.method, f.reason, f.detail, to_bytecode);
            *own.entry(f.method).or_default() += start.elapsed();
        }
        account(states, &ast, round_start.elapsed(), &own);
        if !dropped {
            // Nothing could drop further: the next round is the last.
            round = MAX_ROUNDS + FINAL_ROUNDS;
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
    st.reasons.push(reason);
    st.details.extend(detail);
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
                st.reasons.push(r);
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

/// Prints the unit, with the plan's name environment completed for it
/// (`plan::env::for_unit`).
fn print(cx: &Cx<'_, '_>, ast: &UnitAst) -> JavaOutput {
    let s = cx.program.symbols();
    let aliases = cx.plan.aliases();
    let refs = printed_refs(ast, s);
    let classes: Vec<dexrs_model::TypeId> = ast.classes.iter().map(|c| c.ty).collect();
    let package = cx
        .program
        .get_class_by_id(cx.top)
        .map(|d| aliases.class_name(s, d.ty).package.into_owned())
        .unwrap_or_default();
    let env = crate::plan::env::for_unit(
        cx.program,
        aliases,
        cx.plan.env(),
        &package,
        &classes,
        &refs.types,
    );
    let ctx = PrintContext {
        symbols: s,
        aliases,
        env: &env,
        options: &cx.opts.print,
    };
    print_java(ast, &ctx)
}

/// Places every class of the unit that no pass placed and that is not hidden
/// (`docs/DECOMPILE.md` §9, "Nesting"). A synthetic class of rule (2) prints as a static
/// member class of the top-level class. A local or anonymous class prints as a local class
/// at the start of the method its `EnclosingMethod` names (an anonymous one with a
/// comment) when that method prints with a body and no other printed code names the
/// class; otherwise, like a local or anonymous class of an initialiser, as a static member
/// class of the class it is nested in, with a comment. Their state is explicit (outer
/// instances and captures are constructor parameters stored in fields), so either place
/// keeps the code's meaning.
fn place(cx: &Cx<'_, '_>, ast: &mut UnitAst) {
    let placed: BTreeSet<ClassId> = printed_classes(ast).into_iter().collect();
    // The classes by type and by id, and the member classes each lists: one index per
    // round instead of a scan per moved class.
    let by_type: BTreeMap<dexrs_model::TypeId, usize> = ast
        .classes
        .iter()
        .enumerate()
        .map(|(i, c)| (c.ty, i))
        .collect();
    let by_id: BTreeMap<ClassId, usize> = ast
        .classes
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id, i))
        .collect();
    let mut members_of: BTreeMap<usize, BTreeSet<ClassId>> = BTreeMap::new();
    for (i, c) in ast.classes.iter().enumerate() {
        for m in &c.members {
            if let MemberAst::Class(x) = m {
                members_of.entry(i).or_default().insert(*x);
            }
        }
    }
    let top_ty = cx.program.get_class_by_id(cx.top).map(|d| d.ty);
    let mut moves: Vec<(ClassId, dexrs_model::TypeId, &'static str)> = Vec::new();
    let mut locals: Vec<(ClassId, MethodId)> = Vec::new();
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
        let (outer, note) = if info.joined {
            (top_ty, "synthetic class of the unit, printed as a member")
        } else {
            match info.nesting {
                ClassNesting::Local => (info.outer, "local class placed as a member by dex-rs"),
                ClassNesting::Anonymous => {
                    (info.outer, "anonymous class placed as a member by dex-rs")
                }
                ClassNesting::Member | ClassNesting::TopLevel => (info.outer, ""),
            }
        };
        let Some(outer) = outer.or(top_ty) else {
            continue;
        };
        if !info.joined && matches!(info.nesting, ClassNesting::Local | ClassNesting::Anonymous) {
            if let Some(Enclosing::Method(m)) = info.decl.as_ref().map(|d| d.enclosing) {
                locals.push((id, m));
            }
        }
        moves.push((id, outer, note));
    }
    for (id, outer, note) in moves {
        // A class whose code a pass gave `Outer.this` (the inner-classes pass removed its
        // explicit outer instance) needs one: it prints as an inner member class.
        let inner = by_id
            .get(&id)
            .and_then(|&i| ast.classes.get(i))
            .is_some_and(needs_outer_instance);
        if let Some(c) = by_id.get(&id).and_then(|&i| ast.classes.get_mut(i)) {
            c.access = c.access.without(AccessFlags::PRIVATE);
            c.access = if inner {
                c.access.without(AccessFlags::STATIC)
            } else {
                c.access.with(AccessFlags::STATIC)
            };
            if !note.is_empty() {
                c.comments.push(note.into());
            }
        }
        if let Some(&o) = by_type.get(&outer) {
            if members_of.entry(o).or_default().insert(id) {
                if let Some(c) = ast.classes.get_mut(o) {
                    c.members.push(MemberAst::Class(id));
                }
            }
        }
    }
    // Into their methods, where nothing else names them.
    let mut names: BTreeMap<MethodId, BTreeSet<String>> = BTreeMap::new();
    for (id, m) in locals {
        if !only_named_in(cx, ast, id, m) {
            continue;
        }
        let Some(ty) = ast.class(id).map(|c| c.ty) else {
            continue;
        };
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
        let Some(method) = ast.method_mut(m) else {
            continue;
        };
        let stmts = &mut method.body.stmts;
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
        stmts.insert(at.min(stmts.len()), Stmt::LocalClass(id));
        for c in &mut ast.classes {
            c.members
                .retain(|x| !matches!(x, MemberAst::Class(k) if *k == id));
        }
        if let Some(c) = ast.class_mut(id) {
            c.access = c.access.without(AccessFlags::STATIC);
            c.comments
                .retain(|t| !t.ends_with("placed as a member by dex-rs"));
            if cx
                .info(id)
                .is_some_and(|i| i.nesting == ClassNesting::Anonymous)
            {
                c.comments
                    .push("anonymous class placed as a local class by dex-rs".into());
            }
        }
    }
}

/// Whether the code of class `c` (its methods, synthesised methods and field initialisers)
/// reads an enclosing instance (`Outer.this`, `Outer.super`).
fn needs_outer_instance(c: &dexrs_ast::ClassAst) -> bool {
    let mut hit = false;
    let mut look = |e: &dexrs_ast::Expr| {
        if matches!(e.kind, ExprKind::OuterThis(_) | ExprKind::OuterSuper(_)) {
            hit = true;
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
    hit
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
                        Some(HideKind::RecordSupport) => {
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

/// Derived hiding (`docs/DECOMPILE.md` §10, step 2): a hidden member or class that a printed
/// body still refers to prints after all, except a field whose stores a pass removed:
/// the bodies reading it drop to the bytecode tier.
fn derive_hiding(cx: &Cx<'_, '_>, ast: &mut UnitAst, failures: &mut Vec<Failure>) {
    let s = cx.program.symbols();
    let refs = printed_refs(ast, s);
    let ix = HiddenIndex::of(ast);
    let hidden: Vec<MemberKey> = hide::hidden_members(ast)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let mut unhide: Vec<MemberKey> = Vec::new();
    // The fields whose readers drop, and the hidden enum constant classes whose namers do.
    let mut removed: BTreeSet<FieldId> = BTreeSet::new();
    let mut named: BTreeSet<dexrs_model::TypeId> = BTreeSet::new();
    for key in hidden {
        if !refs.refers_to(ast, key) {
            continue;
        }
        match key {
            MemberKey::Field(f) if ix.stores_removed.contains(&f) => {
                removed.insert(f);
            }
            MemberKey::Field(f) if ix.listed.contains(&f) => {}
            // An ACC_ENUM subclass never prints as a class: code naming it has no form.
            MemberKey::Class(c) if ix.enum_support.contains(&c) => {
                if let Some(ty) = ast.class(c).map(|k| k.ty) {
                    named.insert(ty);
                }
            }
            // javac regenerates these, and a reference binds to its own member.
            MemberKey::Method(m) if ix.regenerated.contains(&m) => {}
            other => unhide.push(other),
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
    if !removed.is_empty() {
        for m in bodies_reading(ast, &removed) {
            failures.push(Failure::new(
                m,
                "no Java form: a field whose stores a pass removed".to_owned(),
                true,
            ));
        }
    }
    for k in unhide {
        hide::unhide(ast, k);
    }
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
/// undeclarable; a `<clinit>` printed with a body fails unless legalise wrapped that body
/// (a `try` whose catch rethrows through `dexrs$sneaky`), and so does one whose code a pass
/// moved into a static field initialiser that calls a method declaring one of those
/// exceptions. Such a `<clinit>` drops a tier; its stub raises nothing checked.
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
            && !sneaky_wrapped(&clinit.body.stmts)
            && raises_in(&clinit.body.stmts)
        {
            out.push(Failure::new(clinit.id, reason, false));
            continue;
        }
        // Initialisers that came from <clinit>.
        let declares_raised = |m: MethodId| {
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
                                ..
                            }
                            | ExprKind::New { ctor: Some(m), .. } => Some(*m),
                            _ => None,
                        };
                        if let Some(m) = target {
                            hit |= e.prov.is_some_and(|pv| pv.method == clinit.id)
                                && declares_raised(m);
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

/// Whether a body is wrapped as legalise wraps an undeclarable exception: one `try` whose
/// catch rethrows through `dexrs$sneaky`.
fn sneaky_wrapped(stmts: &[Stmt]) -> bool {
    let body: Vec<&Stmt> = stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    matches!(body.as_slice(), [Stmt::Try { catches, .. }]
        if catches.iter().any(|c| matches!(c.body.as_slice(),
            [Stmt::Throw(dexrs_ast::Expr { kind: ExprKind::SynthCall { name, .. }, .. })]
                if &**name == "dexrs$sneaky")))
}

/// Whether a body can raise anything at all: it calls, creates or throws.
fn raises_in(stmts: &[Stmt]) -> bool {
    let mut hit = false;
    walk::for_each_expr(stmts, &mut |e| {
        if matches!(
            e.kind,
            ExprKind::Call { .. } | ExprKind::New { .. } | ExprKind::SynthCall { .. }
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
            if let Err(e) = verify(&m.body, m.kind) {
                out.push(Failure {
                    detail: Some(e.to_string()),
                    ..Failure::new(m.id, e.fallback_reason(), false)
                });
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
            let failed = verify(&sm.body, sm.kind()).is_err()
                || check_synth(sm, &Scope::for_synth(facts, ast, c, sm).with_index(index)).is_err();
            if let (true, MemberKey::Method(cause)) = (failed, sm.cause) {
                out.push(Failure::new(cause, "types", false));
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
            if let Err(e) = check_expr(init, Some(&f.ty), &scope) {
                let mut prov = None;
                walk::for_each_expr_in(init, &mut |x| {
                    if prov.is_none() {
                        prov = x.prov;
                    }
                });
                if let Some(p) = prov {
                    out.push(Failure::new(
                        p.method,
                        e.fallback_reason().to_owned(),
                        false,
                    ));
                }
            }
        }
        MemberAst::Class(_) => {}
    }
}
