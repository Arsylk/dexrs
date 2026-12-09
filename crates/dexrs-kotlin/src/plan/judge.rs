//! Judging a candidate unit's census entries against its final [`UnitAst`] at the end of
//! `finish` (`docs/KOTLIN.md` §6.3), plus the `concat` count.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, Expr, ExprKind, HideKind, JBinOp, JString, JType, KBlock, KClassKind, KFlags, KInit,
    KLog, KotlinHide, LambdaBody, LambdaOrigin, Literal, MemberAst, Provenance, Stmt, UnitAst,
    UnitAstIndex,
};
use dexrs_ir::InvokeTarget;
use dexrs_model::{ClassId, MethodId, TypeId};

use super::census::{CensusEntry, Construct, Instance};
use super::facts::RESUME_BEFORE_INVOKE;
use super::runtime::{RuntimeMap, RuntimeRole};
use crate::cx::OwnerSet;

/// Judged counts for one [`Construct`] across one unit or summed over a program
/// (`docs/KOTLIN.md` §6.3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JudgedCounts {
    /// Instances in Kotlin units whose row test succeeded.
    pub rewritten: u64,
    /// Instances in Kotlin units whose row test did not succeed.
    pub kotlin_not_rewritten: u64,
    /// Instances in Java candidate units, grouped by the unit's [`OwnerSet`].
    pub java: BTreeMap<OwnerSet, u64>,
}

impl JudgedCounts {
    /// Adds `other` into `self`.
    pub fn add(&mut self, other: &Self) {
        self.rewritten = self.rewritten.saturating_add(other.rewritten);
        self.kotlin_not_rewritten = self
            .kotlin_not_rewritten
            .saturating_add(other.kotlin_not_rewritten);
        for (&owners, &n) in &other.java {
            let slot = self.java.entry(owners).or_insert(0);
            *slot = slot.saturating_add(n);
        }
    }

    /// Total instances in Java candidate units across all owner sets.
    #[must_use]
    pub fn java_total(&self) -> u64 {
        self.java.values().copied().fold(0u64, u64::saturating_add)
    }
}

/// Judged census counts for every [`Construct`], plus `concat`'s program and candidate totals
/// (which are only known after `COMMON` runs at finish).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JudgedCensus {
    counts: [JudgedCounts; Construct::ALL.len()],
    concat_program: u64,
    concat_candidate: u64,
}

impl Default for JudgedCensus {
    fn default() -> Self {
        Self {
            counts: std::array::from_fn(|_| JudgedCounts::default()),
            concat_program: 0,
            concat_candidate: 0,
        }
    }
}

impl JudgedCensus {
    /// Judged counts for `construct`.
    #[must_use]
    pub fn get(&self, construct: Construct) -> &JudgedCounts {
        static EMPTY: std::sync::OnceLock<JudgedCounts> = std::sync::OnceLock::new();
        self.counts
            .get(construct.index())
            .unwrap_or_else(|| EMPTY.get_or_init(JudgedCounts::default))
    }

    /// Program-wide `concat` count accumulated across all units (candidate or not).
    #[must_use]
    pub const fn concat_program(&self) -> u64 {
        self.concat_program
    }

    /// Candidate-unit `concat` count accumulated across candidate units.
    #[must_use]
    pub const fn concat_candidate(&self) -> u64 {
        self.concat_candidate
    }

    /// Adds `other` into `self` (used when `export` sums per-unit summaries in `UnitId`
    /// order).
    pub fn add(&mut self, other: &Self) {
        for (dst, src) in self.counts.iter_mut().zip(&other.counts) {
            dst.add(src);
        }
        self.concat_program = self.concat_program.saturating_add(other.concat_program);
        self.concat_candidate = self.concat_candidate.saturating_add(other.concat_candidate);
    }

    fn slot(&mut self, c: Construct) -> Option<&mut JudgedCounts> {
        self.counts.get_mut(c.index())
    }
}

/// Counts the maximal `String` `+` chains in `unit`'s final AST (`docs/KOTLIN.md` §6.3).
/// `string_ty` is `program.symbols().lookup_type("Ljava/lang/String;")`.
#[must_use]
pub fn count_concat(unit: &UnitAst, string_ty: Option<TypeId>) -> u64 {
    let idx = unit.index();
    let printed = dexrs_idioms::printed_classes(unit);
    count_concat_in(&idx, &printed, string_ty)
}

fn count_concat_in(idx: &UnitAstIndex<'_>, printed: &[ClassId], string_ty: Option<TypeId>) -> u64 {
    let Some(string_ty) = string_ty else {
        return 0;
    };
    let mut count = 0u64;
    visit_printed_exprs(idx, printed, &mut |e, parent_is_str_add| {
        let is_str_add = matches!(
            e.kind,
            ExprKind::Binary {
                op: JBinOp::Add,
                ..
            }
        ) && is_string_type(&e.ty, string_ty);
        if is_str_add && !parent_is_str_add {
            count = count.saturating_add(1);
        }
        is_str_add
    });
    count
}

fn is_string_type(ty: &JType, string_ty: TypeId) -> bool {
    matches!(ty, JType::Class { ty: t, .. } if *t == string_ty)
}

/// Judges a single unit at the end of `finish` (`docs/KOTLIN.md` §6.3).
///
/// - For a non-candidate unit (`is_candidate == false`), only `concat_program` is computed.
/// - For a Java candidate unit (`is_candidate && !kotlin`), every entry of `entries` and every
///   maximal `String` `+` chain counts under `java[owners]`.
/// - For a Kotlin unit (`is_candidate && kotlin`), each entry is tested by its §6.3 rule, and
///   `concat` is taken from `kotlin_log` for the `"template"` pass (or maximal `+` chains left
///   in the AST when the pass has not logged any).
#[allow(
    clippy::too_many_arguments,
    reason = "flat finish-seam signature matching k1plan-api.md without extra wrapper types"
)]
#[must_use]
pub fn judge_unit(
    entries: &[CensusEntry],
    unit: &UnitAst,
    runtime: &RuntimeMap,
    string_ty: Option<TypeId>,
    is_candidate: bool,
    kotlin: bool,
    owners: OwnerSet,
    is_fallback_tier: &dyn Fn(MethodId) -> bool,
) -> JudgedCensus {
    let mut out = JudgedCensus::default();
    let idx = unit.index();
    let printed = dexrs_idioms::printed_classes(unit);

    // Concat: program-wide count for every unit.
    let ast_concats = count_concat_in(&idx, &printed, string_ty);
    if !is_candidate {
        out.concat_program = ast_concats;
        return out;
    }

    if !kotlin {
        for entry in entries {
            if let Some(slot) = out.slot(entry.construct) {
                *slot.java.entry(owners).or_insert(0) += 1;
            }
        }
        out.concat_program = ast_concats;
        out.concat_candidate = ast_concats;
        if ast_concats > 0 {
            if let Some(slot) = out.slot(Construct::Concat) {
                *slot.java.entry(owners).or_insert(0) += ast_concats;
            }
        }
        return out;
    }

    // Kotlin unit: scan printed AST once to collect folded classes and remaining JVM sites.
    let scan = AstScan::build(&idx, &printed, runtime);

    for entry in entries {
        let rewritten = is_entry_rewritten(entry, &idx, &scan, is_fallback_tier);
        if let Some(slot) = out.slot(entry.construct) {
            if rewritten {
                slot.rewritten = slot.rewritten.saturating_add(1);
            } else {
                slot.kotlin_not_rewritten = slot.kotlin_not_rewritten.saturating_add(1);
            }
        }
    }

    // Concat in a Kotlin unit: template pass log entries (rewrote / refused), plus any
    // remaining unrewritten `+` chains when the template pass is still a K1 no-op.
    let (logged_rewritten, logged_refused) = count_template_log(unit);
    let logged_total = logged_rewritten.saturating_add(logged_refused);
    let not_rewritten = logged_refused.max(ast_concats);
    let total = logged_rewritten.saturating_add(not_rewritten);
    out.concat_program = if logged_total > 0 { total } else { ast_concats };
    out.concat_candidate = out.concat_program;
    if let Some(cslot) = out.slot(Construct::Concat) {
        cslot.rewritten = logged_rewritten;
        cslot.kotlin_not_rewritten = if logged_total > 0 {
            not_rewritten
        } else {
            ast_concats
        };
    }

    out
}

fn count_template_log(unit: &UnitAst) -> (u64, u64) {
    let mut rewritten = 0u64;
    let mut refused = 0u64;
    let mut tally = |log: &[(&'static str, KLog)]| {
        for (pass, kind) in log {
            if *pass == "template" {
                match kind {
                    KLog::Rewrite => rewritten = rewritten.saturating_add(1),
                    KLog::Refused(_) => refused = refused.saturating_add(1),
                }
            }
        }
    };
    for class in &unit.classes {
        tally(&class.kotlin_log);
        for m in class.methods() {
            tally(&m.kotlin_log);
        }
    }
    (rewritten, refused)
}

/// Facts gathered from one pass over a Kotlin unit's printed AST.
#[derive(Default)]
struct AstScan {
    suspend_lambda_folded: BTreeSet<ClassId>,
    lambda_or_ref_folded: BTreeSet<ClassId>,
    callable_ref_folded: BTreeSet<ClassId>,
    /// Provenances still holding a JVM role call (keyed by role + provenance).
    role_calls: BTreeSet<(RuntimeRole, Provenance)>,
    /// Provenances still holding the resume-before-invoke string or a call to an outline.
    rbi_sites: BTreeSet<Provenance>,
}

impl AstScan {
    fn build(idx: &UnitAstIndex<'_>, printed: &[ClassId], runtime: &RuntimeMap) -> Self {
        let mut scan = Self::default();
        visit_printed_exprs(idx, printed, &mut |e, _| {
            match &e.kind {
                ExprKind::KLambda(kl) => match kl.origin {
                    LambdaOrigin::SuspendClass(c) => {
                        scan.suspend_lambda_folded.insert(c);
                    }
                    LambdaOrigin::D8Class { class, .. }
                    | LambdaOrigin::R8Group { class, .. }
                    | LambdaOrigin::KotlinClass(class) => {
                        scan.lambda_or_ref_folded.insert(class);
                    }
                    LambdaOrigin::Impl(_) | LambdaOrigin::InvokeCustom(_) => {}
                },
                ExprKind::CallableRef {
                    origin: Some(c), ..
                } => {
                    scan.lambda_or_ref_folded.insert(*c);
                    scan.callable_ref_folded.insert(*c);
                }
                ExprKind::Call {
                    target: InvokeTarget::Method(m),
                    ..
                } => {
                    if let Some(prov) = e.prov {
                        if let Some(role) = runtime.role_of_method(*m) {
                            scan.role_calls.insert((role, prov));
                        }
                        // An outline call that remained unrewritten keeps its Call node.
                        scan.rbi_sites.insert(prov);
                    }
                }
                ExprKind::Lit(Literal::Str(s)) => {
                    if let Some(prov) = e.prov {
                        if *s == JString::from(RESUME_BEFORE_INVOKE) {
                            scan.rbi_sites.insert(prov);
                        }
                    }
                }
                _ => {}
            }
            false
        });
        scan
    }
}

fn is_entry_rewritten(
    entry: &CensusEntry,
    idx: &UnitAstIndex<'_>,
    scan: &AstScan,
    is_fallback_tier: &dyn Fn(MethodId) -> bool,
) -> bool {
    match (entry.construct, entry.instance) {
        // Rewritten only while the owner function prints at Tier 1/2: an owner that `finish`
        // or the verifier dropped to a fallback tier hides the class with it (§4.2), which is
        // not a rewrite.
        (Construct::MachineContinuation, Instance::Class(c)) => idx.class(c).is_some_and(|cl| {
            cl.hidden.as_ref().is_some_and(|h| {
                matches!(h.why, HideKind::Kotlin(KotlinHide::Continuation { function })
                    if !is_fallback_tier(function))
            })
        }),
        (Construct::MachineSuspendLambda, Instance::Class(c)) => {
            scan.suspend_lambda_folded.contains(&c)
        }
        (Construct::LambdaD8 | Construct::LambdaKotlinClass, Instance::Class(c)) => {
            idx.class(c).is_some_and(|cl| cl.hidden.is_some())
                && scan.lambda_or_ref_folded.contains(&c)
        }
        (Construct::FunctionReference, Instance::Class(c)) => scan.callable_ref_folded.contains(&c),
        (Construct::DataClass, Instance::Class(c)) => idx.class(c).is_some_and(|cl| {
            cl.kotlin.as_ref().is_some_and(|k| {
                k.kind == KClassKind::Class && k.modifiers.flags.contains(KFlags::DATA)
            })
        }),
        (Construct::DataObject, Instance::Class(c)) => idx.class(c).is_some_and(|cl| {
            cl.kotlin.as_ref().is_some_and(|k| {
                k.kind == KClassKind::DataObject
                    || (k.kind == KClassKind::Object && k.modifiers.flags.contains(KFlags::DATA))
            })
        }),
        (Construct::Object, Instance::Class(c)) => idx.class(c).is_some_and(|cl| {
            cl.kotlin.as_ref().is_some_and(|k| {
                k.kind == KClassKind::Object && !k.modifiers.flags.contains(KFlags::DATA)
            })
        }),
        (Construct::Companion, Instance::Class(c)) => idx.class(c).is_some_and(|cl| {
            cl.kotlin
                .as_ref()
                .is_some_and(|k| matches!(k.kind, KClassKind::Companion(_)))
        }),
        (Construct::DelegatedProperty, Instance::Property { class, index }) => {
            idx.class(class).is_some_and(|cl| {
                cl.kotlin.as_ref().is_some_and(|k| {
                    k.properties
                        .get(index as usize)
                        .is_some_and(|p| p.delegate.is_some())
                })
            })
        }
        (Construct::DefaultStub | Construct::DefaultCtor, Instance::Method(m)) => {
            idx.method(m).is_some_and(|(_, ma)| {
                ma.hidden.as_ref().is_some_and(|h| {
                    matches!(h.why, HideKind::Kotlin(KotlinHide::DefaultStub { .. }))
                })
            })
        }
        (Construct::WhenMapping, Instance::Class(c)) => idx.class(c).is_some_and(|cl| {
            cl.hidden
                .as_ref()
                .is_some_and(|h| matches!(h.why, HideKind::Kotlin(KotlinHide::WhenMapping)))
        }),
        (Construct::ThrowOnFailure, Instance::Site { method, at }) => site_rewritten(
            method,
            at,
            &[RuntimeRole::ThrowOnFailure],
            scan,
            is_fallback_tier,
        ),
        (Construct::ComposeRestartGroup, Instance::Site { method, at }) => site_rewritten(
            method,
            at,
            &[RuntimeRole::StartRestartGroup],
            scan,
            is_fallback_tier,
        ),
        (Construct::ComposeTrace, Instance::Site { method, at }) => site_rewritten(
            method,
            at,
            &[RuntimeRole::TraceEventStart],
            scan,
            is_fallback_tier,
        ),
        (Construct::AreEqual, Instance::Site { method, at }) => site_rewritten(
            method,
            at,
            &[RuntimeRole::AreEqual, RuntimeRole::AreEqualIeee],
            scan,
            is_fallback_tier,
        ),
        (Construct::ParamCheck, Instance::Site { method, at }) => site_rewritten(
            method,
            at,
            &[
                RuntimeRole::CheckNotNullParameter,
                RuntimeRole::CheckParameterIsNotNull,
            ],
            scan,
            is_fallback_tier,
        ),
        (Construct::ExpressionCheck, Instance::Site { method, at }) => site_rewritten(
            method,
            at,
            &[
                RuntimeRole::CheckNotNullExpressionValue,
                RuntimeRole::CheckExpressionValueIsNotNull,
            ],
            scan,
            is_fallback_tier,
        ),
        (Construct::NonNullCast, Instance::Site { method, at }) => site_rewritten(
            method,
            at,
            &[RuntimeRole::CheckNotNullMessage],
            scan,
            is_fallback_tier,
        ),
        (Construct::ResumeBeforeInvoke, Instance::Site { method, at }) => {
            if is_fallback_tier(method) {
                return false;
            }
            !scan.rbi_sites.contains(&Provenance { method, at })
        }
        _ => false,
    }
}

fn site_rewritten(
    method: MethodId,
    at: dexrs_model::CodeUnit,
    roles: &[RuntimeRole],
    scan: &AstScan,
    is_fallback_tier: &dyn Fn(MethodId) -> bool,
) -> bool {
    if is_fallback_tier(method) {
        return false;
    }
    let prov = Provenance { method, at };
    !roles.iter().any(|&r| scan.role_calls.contains(&(r, prov)))
}

/// Maximum nesting depth when walking expressions and statements (guards against pathological
/// ASTs).
const MAX_WALK_DEPTH: usize = 512;

/// Walks every expression in every printed class of `unit` (including anonymous classes placed
/// at `ExprKind::New`, local classes, and enum-constant bodies returned by
/// `dexrs_idioms::printed_classes`).
/// `f(expr, parent_state)` returns the state passed to direct child expressions.
fn visit_printed_exprs(
    idx: &UnitAstIndex<'_>,
    printed: &[ClassId],
    f: &mut dyn FnMut(&Expr, bool) -> bool,
) {
    for &cid in printed {
        if let Some(class) = idx.class(cid) {
            visit_class_exprs(class, f);
        }
    }
}

fn visit_class_exprs(class: &ClassAst, f: &mut dyn FnMut(&Expr, bool) -> bool) {
    for c in &class.enum_constants {
        for arg in &c.args {
            visit_expr(arg, false, 0, f);
        }
    }
    for (_, c) in &class.named_enum_constants {
        for arg in &c.args {
            visit_expr(arg, false, 0, f);
        }
    }
    for member in &class.members {
        match member {
            MemberAst::Field(field) => {
                if field.hidden.is_none() {
                    if let Some(init) = &field.init {
                        visit_expr(init, false, 0, f);
                    }
                }
            }
            MemberAst::Method(method) => {
                if method.hidden.is_none() {
                    if let Some(km) = &method.kotlin {
                        for p in &km.params {
                            if let Some(def) = &p.default {
                                visit_expr(def, false, 0, f);
                            }
                        }
                    }
                    visit_stmts(&method.body.stmts, 0, f);
                }
            }
            MemberAst::Synth(synth) => {
                visit_stmts(&synth.body.stmts, 0, f);
            }
            MemberAst::Class(_) => {}
        }
    }
    if let Some(kd) = &class.kotlin {
        if let Some(primary) = &kd.primary {
            for p in &primary.params {
                if let Some(def) = &p.default {
                    visit_expr(def, false, 0, f);
                }
            }
            if let Some(del) = &primary.delegation {
                for e in del {
                    visit_expr(e, false, 0, f);
                }
            }
        }
        for prop in &kd.properties {
            if let Some(e) = &prop.init {
                visit_expr(e, false, 0, f);
            }
            if let Some(e) = &prop.delegate {
                visit_expr(e, false, 0, f);
            }
            if let Some(b) = &prop.get_body {
                visit_stmts(&b.stmts, 0, f);
            }
            if let Some(b) = &prop.set_body {
                visit_stmts(&b.stmts, 0, f);
            }
        }
        for init in &kd.init_order {
            if let KInit::Block(stmts) = init {
                visit_stmts(stmts, 0, f);
            }
        }
    }
}

fn visit_stmts(stmts: &[Stmt], depth: usize, f: &mut dyn FnMut(&Expr, bool) -> bool) {
    if depth >= MAX_WALK_DEPTH {
        return;
    }
    for s in stmts {
        s.for_each_expr(|e| visit_expr(e, false, depth + 1, f));
        for child_list in s.child_lists() {
            visit_stmts(child_list, depth + 1, f);
        }
    }
}

fn visit_block(block: &KBlock, depth: usize, f: &mut dyn FnMut(&Expr, bool) -> bool) {
    if depth >= MAX_WALK_DEPTH {
        return;
    }
    visit_stmts(&block.stmts, depth + 1, f);
    if let Some(v) = &block.value {
        visit_expr(v, false, depth + 1, f);
    }
}

fn visit_expr(e: &Expr, parent_state: bool, depth: usize, f: &mut dyn FnMut(&Expr, bool) -> bool) {
    if depth >= MAX_WALK_DEPTH {
        return;
    }
    let state = f(e, parent_state);
    e.for_each_child(|c| visit_expr(c, state, depth + 1, f));
    e.for_each_block(|b| visit_block(b, depth + 1, f));
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &e.kind
    {
        visit_stmts(stmts, depth + 1, f);
    }
}
