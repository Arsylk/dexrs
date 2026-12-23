//! `docs/KOTLIN.md` §4.6, `when`:
//! - `enum when` (`$WhenMappings` switches, nullable enum switches, `if`-chains on mapping arrays)
//! - `enum when, raw` (`switch (e.ordinal())`)
//! - `exhaustive when` (drop `else -> throw NoWhenBranchMatchedException()` on exhaustive enum/sealed `when`)
//! - `string when` (kotlinc's single `hashCode()` switch, `COMMON` string switches, `equals` chains)
//! - `type when` (`is T` / `areEqual(x, O)` / `null` chains on one stable subject)
//! - `subject-less when` (`if / else if` chains of 3+ arms)
//! - `when on Int` (`int` switches and comparison chains on one integral/Char subject)

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Case, CaseLabel, Expr, ExprKind, HiddenReason, HideKind, JBinOp, JString, JType, JUnOp, KBlock,
    KLog, KType, KotlinHide, LabelId, LambdaBody, Literal, LocalId, LocalRole, MemberAst,
    MemberKey, RangeKind, Stmt, UnitAst, WhenArm, WhenCond, WhenExpr, WhenOrigin, WhenSubject,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, printed_refs_without, walk};
use dexrs_ir::{ConstValue, Def, Fuel, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Prim, Program, Symbols, TypeId};
use dexrs_types::Nullability;

use crate::km::KmModality;
use crate::metadata::KotlinMetadata;
use crate::pass::exprs::{
    local_reads_in, local_reads_in_expr, local_rw_in, local_writes_in,
    stmt_for_each_child_list_mut, stmt_for_each_expr_mut, type_desc,
};
use crate::pass::{KotlinRow, RowScope};
use crate::plan::{KotlinPlanned, RuntimeRole};

struct EnumWhenPass;
struct EnumWhenRawPass;
struct ExhaustiveWhenPass;
struct StringWhenPass;
struct TypeWhenPass;
struct SubjectlessWhenPass;
struct WhenOnIntPass;

static ENUM_WHEN: EnumWhenPass = EnumWhenPass;
static ENUM_WHEN_RAW: EnumWhenRawPass = EnumWhenRawPass;
static EXHAUSTIVE_WHEN: ExhaustiveWhenPass = ExhaustiveWhenPass;
static STRING_WHEN: StringWhenPass = StringWhenPass;
static TYPE_WHEN: TypeWhenPass = TypeWhenPass;
static SUBJECTLESS_WHEN: SubjectlessWhenPass = SubjectlessWhenPass;
static WHEN_ON_INT: WhenOnIntPass = WhenOnIntPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.6's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&ENUM_WHEN, RowScope::Class, "4.6"),
    KotlinRow::late(&ENUM_WHEN_RAW, RowScope::Body, "4.6"),
    KotlinRow::late(&EXHAUSTIVE_WHEN, RowScope::Body, "4.6"),
    KotlinRow::late(&STRING_WHEN, RowScope::Body, "4.6"),
    KotlinRow::late(&TYPE_WHEN, RowScope::Body, "4.6"),
    KotlinRow::late(&SUBJECTLESS_WHEN, RowScope::Body, "4.6"),
    KotlinRow::late(&WHEN_ON_INT, RowScope::Body, "4.6"),
];

const MAX_WALK: usize = walk::WALK_DEPTH;

fn kotlin_planned<'a>(facts: &'a UnitFacts<'a>) -> Option<&'a KotlinPlanned> {
    facts
        .plan
        .kotlin()?
        .as_any()
        .downcast_ref::<KotlinPlanned>()
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>, pass: &'static str) {
    log.retain(|(p, k)| !(*p == pass && matches!(k, KLog::Refused(_))));
}

fn snapshot_log(tracking: bool, log: &[(&'static str, KLog)]) -> Option<Vec<(&'static str, KLog)>> {
    (tracking && !log.is_empty()).then(|| log.to_vec())
}

fn log_changed(before: Option<&[(&'static str, KLog)]>, after: &[(&'static str, KLog)]) -> bool {
    before.map_or(!after.is_empty(), |prev| prev != after)
}

type MapCache = BTreeMap<FieldId, Option<(ClassId, BTreeMap<i32, FieldId>)>>;
type IntChain = (Vec<(Vec<i32>, Vec<Stmt>)>, Option<Vec<Stmt>>);

fn method_name(symbols: &Symbols, m: MethodId) -> Option<&str> {
    symbols.get_string(symbols.get_method(m)?.name)
}

fn java_hash(units: &[u16]) -> i32 {
    units
        .iter()
        .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

// ============================================================================
// Mapping-class `<clinit>` analysis (with Phi-closure for R8 try/catch blocks)
// ============================================================================

fn def_op(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    match ir.value(v)?.def {
        Def::Inst(i) => ir.inst(i).map(|x| &x.op),
        _ => None,
    }
}

fn const_int(ir: &MethodIr, v: ValueId) -> Option<i32> {
    match def_op(ir, v)? {
        Op::Const {
            value: ConstValue::I32(x),
            ..
        } => Some(*x),
        _ => None,
    }
}

fn clinit_of(program: &Program<'_>, ty: TypeId) -> Option<MethodId> {
    let def = program.class(ty)?;
    def.methods
        .iter()
        .find(|m| method_name(program.symbols(), m.id) == Some("<clinit>"))
        .map(|m| m.id)
}

/// Parses a `$WhenMappings` field `map` from its class's `<clinit>` IR, returning the map
/// from case key (`int`) to enum constant (`FieldId`). Handles phi-aliased array values across
/// `try { map[E.X.ordinal()] = k } catch (NoSuchFieldError) {}` blocks.
fn parse_mapping_field(
    facts: &UnitFacts<'_>,
    map: FieldId,
    fuel: &mut Fuel,
) -> Option<(ClassId, BTreeMap<i32, FieldId>)> {
    let symbols = facts.symbols();
    let class_ty = symbols.get_field(map)?.class;
    let class_id = facts.program.class_id(class_ty)?;
    let clinit = clinit_of(facts.program, class_ty)?;
    let ir = facts.ir(clinit)?;
    if fuel.consume((ir.insts.len() as u64).max(1)).is_err() {
        return None;
    }

    // Collect array aliases: value stored into `map` (a NewArray), every StaticGet of `map`,
    // and any Phi whose operands are all in `aliases`.
    let mut aliases: BTreeSet<ValueId> = BTreeSet::new();
    let mut stores = 0usize;
    for inst in &ir.insts {
        match inst.op {
            Op::StaticPut { field, value, .. } if field == map => {
                stores += 1;
                if !matches!(def_op(&ir, value), Some(Op::NewArray { .. })) {
                    return None;
                }
                aliases.insert(value);
            }
            Op::StaticGet { dst, field, .. } if field.field() == Some(map) => {
                aliases.insert(dst);
            }
            _ => {}
        }
    }
    if stores != 1 {
        return None;
    }
    // Close `aliases` over Phis (bounded).
    for _ in 0..16 {
        let mut grew = false;
        for inst in &ir.insts {
            if let Op::Phi { dst, args } = inst.op {
                if !aliases.contains(&dst) {
                    let ops = ir.operands_of(args);
                    if !ops.is_empty() && ops.iter().all(|v| aliases.contains(v)) {
                        aliases.insert(dst);
                        grew = true;
                    }
                }
            }
        }
        if !grew {
            break;
        }
    }

    // Verify no code outside `<clinit>` writes `map`.
    for site in facts.program.xrefs_to_field(map) {
        if site.method != clinit && !site.is_read() {
            return None;
        }
    }

    let mut out: BTreeMap<i32, FieldId> = BTreeMap::new();
    for inst in &ir.insts {
        let Op::ArrayPut {
            array,
            index,
            value,
            ..
        } = inst.op
        else {
            continue;
        };
        if !aliases.contains(&array) {
            continue;
        }
        let Some(Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        }) = def_op(&ir, index)
        else {
            return None;
        };
        if method_name(symbols, *m) != Some("ordinal") {
            return None;
        }
        let [c] = ir.operands_of(*args) else {
            return None;
        };
        let Some(Op::StaticGet {
            field: dexrs_ir::FieldTarget::Field(constant),
            ..
        }) = def_op(&ir, *c)
        else {
            return None;
        };
        let k = const_int(&ir, value)?;
        if out.insert(k, *constant).is_some() {
            return None;
        }
    }
    (!out.is_empty()).then_some((class_id, out))
}

/// Parses an enum class's `<clinit>` to map each ordinal `0..n` to its enum constant `FieldId`.
fn parse_enum_ordinals(
    facts: &UnitFacts<'_>,
    enum_ty: TypeId,
    fuel: &mut Fuel,
) -> Option<BTreeMap<i32, FieldId>> {
    let def = facts.program.class(enum_ty)?;
    if !def.access.is_enum() {
        return None;
    }
    let enum_fields: BTreeSet<FieldId> = def
        .fields
        .iter()
        .filter(|f| f.is_static && f.access.is_enum())
        .map(|f| f.id)
        .collect();
    let clinit = clinit_of(facts.program, enum_ty)?;
    let ir = facts.ir(clinit)?;
    if fuel.consume((ir.insts.len() as u64).max(1)).is_err() {
        return None;
    }
    let symbols = facts.symbols();
    let mut ordinal_of: BTreeMap<ValueId, Option<i32>> = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        {
            if method_name(symbols, m) == Some("<init>") {
                let a = ir.operands_of(args);
                if let Some(this) = a.first() {
                    let k = a.get(2).and_then(|v| const_int(&ir, *v));
                    ordinal_of.entry(*this).or_insert(k);
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::StaticPut { field, value, .. } = inst.op {
            if !enum_fields.contains(&field) {
                continue;
            }
            if !matches!(def_op(&ir, value), Some(Op::NewInstance { .. })) {
                return None;
            }
            let k = (*ordinal_of.get(&value)?)?;
            if out.insert(k, field).is_some() {
                return None;
            }
        }
    }
    (out.len() == enum_fields.len()).then_some(out)
}

fn is_ordinal_call<'a>(symbols: &Symbols, e: &'a Expr) -> Option<&'a Expr> {
    let ExprKind::Call {
        recv: Some(r),
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    if args.is_empty() && method_name(symbols, *m) == Some("ordinal") {
        Some(r)
    } else {
        None
    }
}

/// Recognises `M.map[e.ordinal()]` (or `arr[e.ordinal()]` where `arr` aliases `M.map`)
/// -> `Some((map_field, e, nullable_minus_one=false))`
/// or `e == null ? -1 : M.map[e.ordinal()]` / `e != null ? M.map[e.ordinal()] : -1`
/// -> `Some((map_field, e, nullable_minus_one=true))`.
fn match_map_lookup<'a>(
    symbols: &Symbols,
    aliases: &BTreeMap<LocalId, FieldId>,
    e: &'a Expr,
) -> Option<(FieldId, &'a Expr, bool)> {
    fn inner<'a>(
        symbols: &Symbols,
        aliases: &BTreeMap<LocalId, FieldId>,
        e: &'a Expr,
        depth: usize,
    ) -> Option<(FieldId, &'a Expr, bool)> {
        if depth >= MAX_WALK {
            return None;
        }
        match &e.kind {
            ExprKind::ArrayIndex { arr, idx } => {
                let map_field = match walk::as_field(arr) {
                    Some((None, f)) => f,
                    _ => walk::as_local(arr).and_then(|l| aliases.get(&l).copied())?,
                };
                let subj = is_ordinal_call(symbols, idx)?;
                Some((map_field, subj, false))
            }
            ExprKind::Cond { c, t, e: f } => {
                let (tested, is_ne) = match_null_cmp(c)?;
                let (lookup, minus_one) = if is_ne { (t, f) } else { (f, t) };
                if !matches!(minus_one.kind, ExprKind::Lit(Literal::Int(-1))) {
                    return None;
                }
                let (map_field, subj, false) = inner(symbols, aliases, lookup, depth + 1)? else {
                    return None;
                };
                if same_subject_expr(tested, subj) {
                    Some((map_field, subj, true))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
    inner(symbols, aliases, e, 0)
}

/// Recognises `e == null` (`false`) or `e != null` (`true`).
fn match_null_cmp(e: &Expr) -> Option<(&Expr, bool)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    let is_ne = match op {
        JBinOp::Ne => true,
        JBinOp::Eq => false,
        _ => return None,
    };
    if matches!(r.kind, ExprKind::Lit(Literal::Null)) {
        Some((l, is_ne))
    } else if matches!(l.kind, ExprKind::Lit(Literal::Null)) {
        Some((r, is_ne))
    } else {
        None
    }
}

fn same_subject_expr(a: &Expr, b: &Expr) -> bool {
    // Strip `NotNull` wrapper on `b` if legalise/pass added one.
    let b = match &b.kind {
        ExprKind::NotNull(inner) => inner,
        _ => b,
    };
    let a = match &a.kind {
        ExprKind::NotNull(inner) => inner,
        _ => a,
    };
    match (&a.kind, &b.kind) {
        (ExprKind::Local(x), ExprKind::Local(y)) => x == y,
        (ExprKind::This, ExprKind::This) => true,
        _ => false,
    }
}

// ============================================================================
// Switch-to-When conversion helper (no fallthrough, no nested break)
// ============================================================================

fn stmts_complete_with_break(stmts: &[Stmt]) -> bool {
    matches!(
        stmts.last(),
        Some(Stmt::Break(None) | Stmt::Return(_) | Stmt::Throw(_) | Stmt::Continue(_))
    )
}

fn contains_unlabeled_switch_break(stmts: &[Stmt], depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        match s {
            // Reject both unlabeled breaks AND labeled breaks targeting an outer label so
            // `tidy/labels.rs` can still see and eliminate outer labeled blocks before we wrap
            // them inside `ExprKind::When` (whose `KBlock` arms `Stmt::child_lists` does not enter).
            Stmt::Break(_) => return true,
            // Loops and nested switches capture their own unlabeled `break`, but labeled breaks
            // could still target an outer labeled block.
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::For { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. } => {
                if contains_labeled_break(body, depth + 1) {
                    return true;
                }
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    if contains_labeled_break(&c.body, depth + 1) {
                        return true;
                    }
                }
            }
            _ => {
                for list in s.child_lists() {
                    if contains_unlabeled_switch_break(list, depth + 1) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn contains_labeled_break(stmts: &[Stmt], depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Break(Some(_)) => return true,
            _ => {
                for list in s.child_lists() {
                    if contains_labeled_break(list, depth + 1) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Converts `Stmt::Switch` cases (with no fallthrough and no non-trailing unlabeled `break`)
/// into `(arms, else_)` using `map_label` for every `CaseLabel`.
fn switch_cases_to_when_arms(
    cases: &[Case],
    mut map_label: impl FnMut(&CaseLabel) -> Option<WhenCond>,
) -> Option<(Vec<WhenArm>, Option<KBlock>)> {
    let mut arms = Vec::new();
    let mut else_: Option<KBlock> = None;
    let mut i = 0;
    while i < cases.len() {
        let mut conds: Vec<WhenCond> = Vec::new();
        let mut has_default = false;
        let mut j = i;
        while let Some(c) = cases.get(j) {
            if c.is_default {
                has_default = true;
            }
            for l in &c.labels {
                conds.push(map_label(l)?);
            }
            if !c.body.is_empty() || j + 1 >= cases.len() {
                break;
            }
            j += 1;
        }
        let group = cases.get(j)?;
        // Check no fallthrough into next group.
        if j + 1 < cases.len() && !stmts_complete_with_break(&group.body) {
            return None;
        }
        let mut body_stmts = group.body.clone();
        if matches!(body_stmts.last(), Some(Stmt::Break(None))) {
            body_stmts.pop();
        }
        if contains_unlabeled_switch_break(&body_stmts, 0) {
            return None;
        }
        let kblock = KBlock::stmts(body_stmts);
        if has_default {
            // Default (alone or mixed with explicit case labels sharing its body) becomes `else`.
            else_ = Some(kblock);
        } else {
            arms.push(WhenArm {
                conds,
                body: kblock,
            });
        }
        i = j + 1;
    }
    Some((arms, else_))
}

fn enum_field_expr(symbols: &Symbols, field: FieldId) -> Expr {
    let ty = symbols
        .get_field(field)
        .map_or(JType::Null, |f| JType::class(f.class));
    Expr::synth(ExprKind::Field { obj: None, field }, ty)
}

#[derive(Clone, Copy)]
struct SubjectNullCx<'a> {
    program: &'a Program<'a>,
    planned: Option<&'a KotlinPlanned>,
    body_locals: &'a [dexrs_ast::LocalDecl],
    method_id: Option<MethodId>,
}

impl SubjectNullCx<'_> {
    /// Returns `true` only when `e` is provably non-null in Kotlin's static type system.
    fn is_provably_non_null(&self, e: &Expr) -> bool {
        if e.ty.is_primitive() {
            return true;
        }
        match &e.kind {
            ExprKind::NotNull(_)
            | ExprKind::This
            | ExprKind::OuterThis(_)
            | ExprKind::ObjectRef(_)
            | ExprKind::New { .. }
            | ExprKind::Lit(Literal::Str(_)) => true,
            ExprKind::Local(l) => {
                let Some(decl) = self.body_locals.get(l.index()) else {
                    return false;
                };
                if let Some(k) = &decl.kotlin {
                    return !k.ty.nullable && !k.ty.flexible;
                }
                if decl.role == LocalRole::Param {
                    if let (Some(mid), Some(kp)) = (self.method_id, self.planned) {
                        let pidx = self
                            .body_locals
                            .iter()
                            .take(l.index())
                            .filter(|d| d.role == LocalRole::Param)
                            .count();
                        if let Some(kd) = kp.program.kotlin_decl(self.program, mid) {
                            if let Some(slot) = kd.params.get(pidx) {
                                return slot.nullability == Nullability::NotNull && !slot.flexible;
                            }
                        }
                    }
                }
                false
            }
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            } => self
                .planned
                .and_then(|kp| kp.program.kotlin_decl(self.program, *m))
                .is_some_and(|d| d.ret.nullability == Nullability::NotNull && !d.ret.flexible),
            ExprKind::KCall(kc) => self
                .planned
                .and_then(|kp| kp.program.kotlin_decl(self.program, kc.target))
                .is_some_and(|d| d.ret.nullability == Nullability::NotNull && !d.ret.flexible),
            ExprKind::Field { field, .. } => self
                .planned
                .and_then(|kp| kp.program.kotlin_slot(self.program, *field))
                .is_some_and(|s| s.nullability == Nullability::NotNull && !s.flexible),
            _ => false,
        }
    }

    /// Wraps `subject` in `NotNull` (`subject!!`) when `nullable_branch_present` is `false` and
    /// `subject` is not provably non-null, preserving NPE semantics from `.ordinal()` / `.hashCode()`
    /// / `.equals(...)` (§4.6).
    fn ensure_non_null(&self, subject: Expr, nullable_branch_present: bool) -> Expr {
        if nullable_branch_present || self.is_provably_non_null(&subject) {
            return subject;
        }
        let ty = subject.ty.clone();
        Expr::synth(ExprKind::NotNull(Box::new(subject)), ty)
    }
}

/// O(log M) check whether `field` belongs to a known `$WhenMappings` class.
fn mapping_class_of_field(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    field: FieldId,
) -> Option<ClassId> {
    let class_ty = program.symbols().get_field(field)?.class;
    let cid = program.class_id(class_ty)?;
    planned
        .program
        .facts()
        .mapping_classes()
        .get(&cid)
        .is_some_and(|mc| mc.fields.contains(&field))
        .then_some(cid)
}

/// Collects total read counts per local across `stmts` in one fuel-bounded pass, returning
/// `(counts, truncated)`. Used to verify outer-scope `Assign` `idx` locals have no reads outside
/// a nested enum-dispatch statement.
fn collect_local_read_counts(stmts: &[Stmt], fuel: &mut Fuel) -> (BTreeMap<LocalId, usize>, bool) {
    fn walk_stmts(
        stmts: &[Stmt],
        counts: &mut BTreeMap<LocalId, usize>,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK {
            *truncated = true;
            return;
        }
        for s in stmts {
            if fuel.consume(1).is_err() {
                *truncated = true;
                return;
            }
            walk::stmt_parts(s, &mut |part| match part {
                walk::Part::Expr(e) => walk_expr(e, counts, truncated, fuel, depth + 1),
                walk::Part::Stmts(list) => walk_stmts(list, counts, truncated, fuel, depth + 1),
            });
        }
    }
    fn walk_expr(
        e: &Expr,
        counts: &mut BTreeMap<LocalId, usize>,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK || fuel.consume(1).is_err() {
            *truncated = true;
            return;
        }
        match &e.kind {
            ExprKind::Local(l) => {
                *counts.entry(*l).or_insert(0) += 1;
                return;
            }
            ExprKind::Assign { target, op, value } => {
                if let Some(l) = walk::as_local(target) {
                    if op.is_some() {
                        *counts.entry(l).or_insert(0) += 1;
                    }
                } else {
                    walk_expr(target, counts, truncated, fuel, depth + 1);
                }
                walk_expr(value, counts, truncated, fuel, depth + 1);
                return;
            }
            ExprKind::Unary { op, e: inner } if op.is_increment() => {
                if let Some(l) = walk::as_local(inner) {
                    *counts.entry(l).or_insert(0) += 1;
                } else {
                    walk_expr(inner, counts, truncated, fuel, depth + 1);
                }
                return;
            }
            _ => {}
        }
        walk::expr_parts(e, &mut |part| match part {
            walk::Part::Expr(c) => walk_expr(c, counts, truncated, fuel, depth + 1),
            walk::Part::Stmts(list) => walk_stmts(list, counts, truncated, fuel, depth + 1),
        });
    }
    let mut counts = BTreeMap::new();
    let mut truncated = false;
    walk_stmts(stmts, &mut counts, &mut truncated, fuel, 0);
    (counts, truncated)
}

/// Checks whether deleting an `Assign` to `idx_local` inside `stmts[i]` is safe when folding
/// `dispatch_slice` (`stmts[i + 1..i + 1 + consumed]`). For block-scoped `Stmt::Declare` or
/// top-level `depth == 0`, checking `after_slice` suffices; for nested `Assign`, every read of
/// `idx_local` in the entire enclosing method must lie inside `dispatch_slice`.
fn idx_dead_outside_dispatch(
    is_assign: bool,
    depth: usize,
    idx_local: LocalId,
    dispatch_slice: &[Stmt],
    after_slice: &[Stmt],
    method_reads: &BTreeMap<LocalId, usize>,
    method_reads_truncated: bool,
) -> Option<usize> {
    if !is_assign || depth == 0 {
        if local_reads_in(after_slice, idx_local) == 0 {
            let rw = local_rw_in(dispatch_slice, idx_local);
            return (!rw.truncated).then_some(rw.reads);
        }
        return None;
    }
    if method_reads_truncated {
        return None;
    }
    let rw = local_rw_in(dispatch_slice, idx_local);
    if rw.truncated {
        return None;
    }
    let total = method_reads.get(&idx_local).copied().unwrap_or(0);
    (total == rw.reads).then_some(rw.reads)
}

// ============================================================================
// Row 1: `enum when` (`$WhenMappings`)
// ============================================================================

struct EnumMapCx<'a> {
    facts: &'a UnitFacts<'a>,
    planned: &'a KotlinPlanned,
    null_cx: SubjectNullCx<'a>,
    method_ir: Option<&'a MethodIr>,
    method_reads: BTreeMap<LocalId, usize>,
    method_reads_truncated: bool,
}

/// Rewrites `if (M.map[e.ordinal()] == k)` / `var t = M.map[e.ordinal()]; if (t == k) ...`
/// chains, sequential guard `if (i == k) { return ... }` sequences, hoisted `var arr = M.map`
/// aliases, and nullable/non-nullable switches/whens over `$WhenMappings` fields.
#[allow(
    clippy::too_many_arguments,
    reason = "enum-when rewriter threads context, block aliases, cache, fuel, log, and recursion depth"
)]
fn rewrite_enum_map_stmts(
    cx: &mut EnumMapCx<'_>,
    stmts: &mut Vec<Stmt>,
    outer_aliases: &BTreeMap<LocalId, FieldId>,
    cache: &mut MapCache,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let symbols = cx.facts.symbols();
    let mut changed = false;

    // Collect local aliases `var arr = M.map` declared in this block (when `arr` is never
    // reassigned in this block and `M.map` is a known mapping field).
    let mut aliases = outer_aliases.clone();
    let mut local_alias_decls: Vec<LocalId> = Vec::new();
    for s in stmts.iter() {
        if let Stmt::Declare {
            local,
            init: Some(init),
        } = s
        {
            if let Some((None, field)) = walk::as_field(init) {
                let is_mapping_field =
                    mapping_class_of_field(cx.facts.program, cx.planned, field).is_some();
                if is_mapping_field && local_writes_in(stmts, *local) <= 1 {
                    aliases.insert(*local, field);
                    local_alias_decls.push(*local);
                }
            }
        }
    }

    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_enum_map_stmts(cx, list, &aliases, cache, fuel, log, depth + 1);
        });
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_enum_map_expr_blocks(cx, e, &aliases, cache, fuel, log, depth + 1);
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        if fuel.consume(1).is_err() {
            return changed;
        }

        // Pattern A: `var idx = (e == null ? -1 : M.map[e.ordinal()]);` (or `M.map[e.ordinal()]`)
        // followed immediately by:
        //   (A1) `switch (idx)` / `when (idx)` / `if (idx == k) ...`
        //   (A2) sequential guard `if (idx == k1) { ... return/throw }; if (idx == k2) { ... }; ...`
        if i + 1 < stmts.len() {
            let temp_lookup = match stmts.get(i) {
                Some(Stmt::Declare {
                    local,
                    init: Some(init),
                }) => match_map_lookup(symbols, &aliases, init)
                    .map(|(f, s, n)| (*local, f, s.clone(), n, false)),
                Some(Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target,
                            op: None,
                            value,
                        },
                    ..
                })) => walk::as_local(target).and_then(|local| {
                    match_map_lookup(symbols, &aliases, value)
                        .map(|(f, s, n)| (local, f, s.clone(), n, true))
                }),
                _ => None,
            };
            if let Some((idx_local, map_field, subj, nullable_m1, is_assign)) = temp_lookup {
                if let Some((map_class, keys)) = cache
                    .entry(map_field)
                    .or_insert_with(|| parse_mapping_field(cx.facts, map_field, fuel))
                    .clone()
                {
                    // (A1) Single dispatch statement at `stmts[i + 1]` (if `idx_local` unused outside).
                    let dispatch_single = stmts.get(i + 1..i + 2).unwrap_or(&[]);
                    let after_single = stmts.get(i + 2..).unwrap_or(&[]);
                    if let Some(consumed_reads) = idx_dead_outside_dispatch(
                        is_assign,
                        depth,
                        idx_local,
                        dispatch_single,
                        after_single,
                        &cx.method_reads,
                        cx.method_reads_truncated,
                    ) {
                        if let Some(when_stmt) = stmts.get(i + 1).and_then(|next| {
                            try_fold_mapped_dispatch(
                                symbols,
                                next,
                                idx_local,
                                &subj,
                                nullable_m1,
                                map_class,
                                map_field,
                                &keys,
                                &cx.null_cx,
                            )
                        }) {
                            if let Some(cnt) = cx.method_reads.get_mut(&idx_local) {
                                *cnt = cnt.saturating_sub(consumed_reads);
                            }
                            if let Some(slot) = stmts.get_mut(i) {
                                *slot = when_stmt;
                            }
                            stmts.remove(i + 1);
                            log.push(("enum when", KLog::Rewrite));
                            changed = true;
                            i += 1;
                            continue;
                        }
                    }
                    // (A2) Sequential guard `if (idx == k) { ... return/throw }` statements
                    // (`PRN/o.kt` pattern produced by `tidy/guards.rs`).
                    if let Some((when_stmt, consumed)) = try_fold_mapped_guard_sequence(
                        symbols,
                        stmts.get(i + 1..).unwrap_or(&[]),
                        idx_local,
                        &subj,
                        nullable_m1,
                        map_class,
                        map_field,
                        &keys,
                        &cx.null_cx,
                    ) {
                        let dispatch_slice = stmts.get(i + 1..i + 1 + consumed).unwrap_or(&[]);
                        let after_slice = stmts.get(i + 1 + consumed..).unwrap_or(&[]);
                        if let Some(consumed_reads) = idx_dead_outside_dispatch(
                            is_assign,
                            depth,
                            idx_local,
                            dispatch_slice,
                            after_slice,
                            &cx.method_reads,
                            cx.method_reads_truncated,
                        ) {
                            if let Some(cnt) = cx.method_reads.get_mut(&idx_local) {
                                *cnt = cnt.saturating_sub(consumed_reads);
                            }
                            if let Some(slot) = stmts.get_mut(i) {
                                *slot = when_stmt;
                            }
                            stmts.drain(i + 1..i + 1 + consumed);
                            log.push(("enum when", KLog::Rewrite));
                            changed = true;
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // Pattern B1: Direct `Stmt::Switch` over `M.map[e.ordinal()]` (or `arr[e.ordinal()]`)
        // or `e == null ? -1 : M.map[e.ordinal()]`, OR `Stmt::Switch` already rewritten by
        // COMMON's `enum switch` (CaseLabel::Enum).
        if let Some(Stmt::Switch { subject, cases }) = stmts.get(i) {
            if let Some((map_field, subj, nullable_m1)) =
                match_map_lookup(symbols, &aliases, subject)
            {
                let subj_owned = subj.clone();
                if let Some((map_class, keys)) = cache
                    .entry(map_field)
                    .or_insert_with(|| parse_mapping_field(cx.facts, map_field, fuel))
                    .clone()
                {
                    let arms_res = switch_cases_to_when_arms(cases, |lbl| match lbl {
                        CaseLabel::Lit(Literal::Int(-1)) if nullable_m1 => Some(WhenCond::Null),
                        CaseLabel::Lit(Literal::Int(k)) => keys
                            .get(k)
                            .map(|&f| WhenCond::Value(enum_field_expr(symbols, f))),
                        _ => None,
                    });
                    if let Some((arms, else_)) = arms_res {
                        let prov = subject.prov;
                        let subj_expr = cx.null_cx.ensure_non_null(subj_owned, nullable_m1);
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Expr(Expr::new(
                                ExprKind::When(Box::new(WhenExpr {
                                    subject: Some(WhenSubject {
                                        e: subj_expr,
                                        binding: None,
                                    }),
                                    arms,
                                    else_,
                                    origin: WhenOrigin::EnumMap {
                                        map_class,
                                        map_field,
                                    },
                                    exhaustive: None,
                                })),
                                JType::VOID,
                                prov,
                            ));
                        }
                        log.push(("enum when", KLog::Rewrite));
                        changed = true;
                        i += 1;
                        continue;
                    }
                }
            } else if cases
                .iter()
                .any(|c| c.labels.iter().any(|l| matches!(l, CaseLabel::Enum(_))))
            {
                let map_origin = subject.prov.and_then(|p| {
                    find_mapping_field_at_prov(cx.facts.program, cx.planned, cx.method_ir?, p.at)
                });
                if let Some((map_class, map_field)) = map_origin {
                    if let Some((arms, else_)) = switch_cases_to_when_arms(cases, |lbl| match lbl {
                        CaseLabel::Enum(f) => Some(WhenCond::Value(enum_field_expr(symbols, *f))),
                        CaseLabel::Lit(_) => None,
                    }) {
                        let prov = subject.prov;
                        let subj_expr = cx.null_cx.ensure_non_null(subject.clone(), false);
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Expr(Expr::new(
                                ExprKind::When(Box::new(WhenExpr {
                                    subject: Some(WhenSubject {
                                        e: subj_expr,
                                        binding: None,
                                    }),
                                    arms,
                                    else_,
                                    origin: WhenOrigin::EnumMap {
                                        map_class,
                                        map_field,
                                    },
                                    exhaustive: None,
                                })),
                                JType::VOID,
                                prov,
                            ));
                        }
                        log.push(("enum when", KLog::Rewrite));
                        changed = true;
                        i += 1;
                        continue;
                    }
                }
            }
        }

        // Pattern B2: `ExprKind::When` over `M.map[e.ordinal()]` or `arr[e.ordinal()]`
        // (already converted from `Stmt::Switch` by `when on Int` on a prior round).
        if let Some(Stmt::Expr(Expr {
            kind: ExprKind::When(w),
            prov,
            ..
        })) = stmts.get(i)
        {
            if let Some(sub) = &w.subject {
                if sub.binding.is_none() {
                    if let Some((map_field, subj, nullable_m1)) =
                        match_map_lookup(symbols, &aliases, &sub.e)
                    {
                        let subj_owned = subj.clone();
                        let prov = *prov;
                        if let Some((map_class, keys)) = cache
                            .entry(map_field)
                            .or_insert_with(|| parse_mapping_field(cx.facts, map_field, fuel))
                            .clone()
                        {
                            if let Some(rewritten_w) = rewrite_int_when_to_enum_map(
                                symbols,
                                w,
                                None,
                                subj_owned,
                                nullable_m1,
                                map_class,
                                map_field,
                                &keys,
                                &cx.null_cx,
                            ) {
                                if let Some(slot) = stmts.get_mut(i) {
                                    *slot = Stmt::Expr(Expr::new(
                                        ExprKind::When(Box::new(rewritten_w)),
                                        JType::VOID,
                                        prov,
                                    ));
                                }
                                log.push(("enum when", KLog::Rewrite));
                                changed = true;
                                i += 1;
                                continue;
                            }
                        }
                    }
                }
            }
        }

        // Pattern C: Direct `if (M.map[e.ordinal()] == k) { ... } else ...` (1- or 2-arm enum when!).
        if let Some(if_stmt @ Stmt::If { .. }) = stmts.get(i) {
            if let Some(when_stmt) = try_fold_direct_map_if_chain(
                cx.facts,
                symbols,
                &aliases,
                if_stmt,
                &cx.null_cx,
                cache,
                fuel,
            ) {
                if let Some(slot) = stmts.get_mut(i) {
                    *slot = when_stmt;
                }
                log.push(("enum when", KLog::Rewrite));
                changed = true;
                i += 1;
                continue;
            }
        }

        i += 1;
    }

    // Remove dead `var arr = M.map` declarations once every lookup using `arr` has been folded!
    if !local_alias_decls.is_empty() {
        let mut idx = 0;
        while idx < stmts.len() {
            let dead = match stmts.get(idx) {
                Some(Stmt::Declare { local, .. }) if local_alias_decls.contains(local) => {
                    local_reads_in(stmts, *local) == 0
                }
                _ => false,
            };
            if dead {
                stmts.remove(idx);
                changed = true;
            } else {
                idx += 1;
            }
        }
    }

    changed
}

/// Recurses into expression-hosted statement blocks (`KLambda`, `Lambda`, `IfExpr`, `When`,
/// `TryExpr`, `Run`, `Remember`) so enum `when`s inside lambdas/expressions also fold.
#[allow(
    clippy::too_many_arguments,
    reason = "enum-when expression-block recursion threads context, aliases, cache, fuel, log, and depth"
)]
fn rewrite_enum_map_expr_blocks(
    cx: &mut EnumMapCx<'_>,
    e: &mut Expr,
    aliases: &BTreeMap<LocalId, FieldId>,
    cache: &mut MapCache,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_enum_map_expr_blocks(cx, c, aliases, cache, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_enum_map_stmts(cx, &mut b.stmts, aliases, cache, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_enum_map_expr_blocks(cx, v, aliases, cache, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_enum_map_stmts(cx, stmts, aliases, cache, fuel, log, depth + 1);
    }
    changed
}

/// Checks `method_ir` around `at` for a `StaticGet` of a known mapping field feeding `ArrayGet`.
fn find_mapping_field_at_prov(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    ir: &MethodIr,
    at: dexrs_model::CodeUnit,
) -> Option<(ClassId, FieldId)> {
    for inst in &ir.insts {
        if inst.at != at {
            continue;
        }
        if let Op::ArrayGet { array, .. } = inst.op {
            if let Some(Op::StaticGet {
                field: dexrs_ir::FieldTarget::Field(f),
                ..
            }) = def_op(ir, array)
            {
                if let Some(cid) = mapping_class_of_field(program, planned, *f) {
                    return Some((cid, *f));
                }
            }
        }
    }
    None
}

/// Unwraps a trailing `else` block that begins with `if (idx != k) { ... throw/return }; rest...`
/// (`pr/t3.kt` and `PRN/o.kt` patterns!), returning `Some((k, rest, guard_then))`.
fn unwrap_else_ne_guard(
    else_stmts: &[Stmt],
    idx_local: LocalId,
) -> Option<(Vec<i32>, Vec<Stmt>, Vec<Stmt>)> {
    let Stmt::If { cond, then, else_ } = else_stmts.first()? else {
        return None;
    };
    if !else_.is_empty() || !matches!(then.last(), Some(Stmt::Throw(_) | Stmt::Return(_))) {
        return None;
    }
    if local_reads_in(then, idx_local) > 0 {
        return None;
    }
    let ks = match_local_int_ne_and(cond, idx_local)?;
    let rest = else_stmts.get(1..).unwrap_or(&[]).to_vec();
    if local_reads_in(&rest, idx_local) > 0 {
        return None;
    }
    Some((ks, rest, then.clone()))
}

/// Folds a value expression (`Cond` / `IfExpr`) dispatching on `idx_local` (e.g.
/// `if (i == 1) 0 else { if (i != 2) throw C33519(); 1 }`) into a value `ExprKind::When`
/// (`androidx/compose/ui/window/m.kt` pattern!).
#[allow(
    clippy::too_many_arguments,
    reason = "folds mapped enum dispatch value expressions from distinct AST and mapping fields"
)]
fn fold_mapped_value_expr(
    symbols: &Symbols,
    expr: &Expr,
    idx_local: LocalId,
    subj: &Expr,
    nullable_m1: bool,
    map_class: ClassId,
    map_field: FieldId,
    keys: &BTreeMap<i32, FieldId>,
    null_cx: &SubjectNullCx<'_>,
) -> Option<Expr> {
    let mut arms: Vec<WhenArm> = Vec::new();
    let mut else_: Option<KBlock> = None;
    let mut cur = expr;
    let res_ty = expr.ty.clone();
    let prov = expr.prov;
    let mut completed = false;

    for _ in 0..32 {
        match &cur.kind {
            ExprKind::Cond { c, t, e } => {
                let (ks, arm_val, next_e) = if let Some(ks) = match_local_int_eq_or(c, idx_local) {
                    (ks, &**t, &**e)
                } else {
                    (match_local_int_ne_and(c, idx_local)?, &**e, &**t)
                };
                if local_reads_in_expr(arm_val, idx_local) > 0 {
                    return None;
                }
                let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
                arms.push(WhenArm {
                    conds,
                    body: KBlock::value(arm_val.clone()),
                });
                if matches!(next_e.kind, ExprKind::Cond { .. } | ExprKind::IfExpr { .. })
                    && local_reads_in_expr(next_e, idx_local) > 0
                {
                    cur = next_e;
                    continue;
                }
                if local_reads_in_expr(next_e, idx_local) > 0 {
                    return None;
                }
                else_ = Some(KBlock::value(next_e.clone()));
                completed = true;
                break;
            }
            ExprKind::IfExpr {
                cond,
                then,
                else_: el,
            } => {
                let (ks, arm_blk, next_blk) =
                    if let Some(ks) = match_local_int_eq_or(cond, idx_local) {
                        (ks, &**then, &**el)
                    } else {
                        (match_local_int_ne_and(cond, idx_local)?, &**el, &**then)
                    };
                if local_reads_in(&arm_blk.stmts, idx_local) > 0
                    || arm_blk
                        .value
                        .as_ref()
                        .is_some_and(|v| local_reads_in_expr(v, idx_local) > 0)
                {
                    return None;
                }
                let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
                arms.push(WhenArm {
                    conds,
                    body: arm_blk.clone(),
                });
                // Check if `next_blk` is a nested `IfExpr` / `Cond` value.
                if next_blk.stmts.is_empty() {
                    if let Some(nv) = &next_blk.value {
                        if matches!(nv.kind, ExprKind::Cond { .. } | ExprKind::IfExpr { .. })
                            && local_reads_in_expr(nv, idx_local) > 0
                        {
                            cur = nv;
                            continue;
                        }
                    }
                }
                // Check if `next_blk` starts with `if (idx != k) { throw/return }` followed by
                // remaining statements and trailing value!
                if let Some((ks2, rest_stmts, guard_then)) =
                    unwrap_else_ne_guard(&next_blk.stmts, idx_local)
                {
                    if next_blk
                        .value
                        .as_ref()
                        .is_some_and(|v| local_reads_in_expr(v, idx_local) > 0)
                    {
                        return None;
                    }
                    let conds2 = map_int_keys_to_conds(symbols, &ks2, nullable_m1, keys)?;
                    arms.push(WhenArm {
                        conds: conds2,
                        body: KBlock {
                            stmts: rest_stmts,
                            value: next_blk.value.clone(),
                        },
                    });
                    else_ = Some(KBlock::stmts(guard_then));
                    completed = true;
                    break;
                }
                if local_reads_in(&next_blk.stmts, idx_local) > 0
                    || next_blk
                        .value
                        .as_ref()
                        .is_some_and(|v| local_reads_in_expr(v, idx_local) > 0)
                {
                    return None;
                }
                else_ = Some(next_blk.clone());
                completed = true;
                break;
            }
            _ => return None,
        }
    }
    if !completed || arms.is_empty() {
        return None;
    }
    let subj_expr = null_cx.ensure_non_null(subj.clone(), nullable_m1);
    Some(Expr::new(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: subj_expr,
                binding: None,
            }),
            arms,
            else_,
            origin: WhenOrigin::EnumMap {
                map_class,
                map_field,
            },
            exhaustive: None,
        })),
        res_ty,
        prov,
    ))
}

fn map_int_keys_to_conds(
    symbols: &Symbols,
    ks: &[i32],
    nullable_m1: bool,
    keys: &BTreeMap<i32, FieldId>,
) -> Option<Vec<WhenCond>> {
    let mut conds = Vec::with_capacity(ks.len());
    for &k in ks {
        if k == -1 && nullable_m1 {
            conds.push(WhenCond::Null);
        } else if let Some(&f) = keys.get(&k) {
            conds.push(WhenCond::Value(enum_field_expr(symbols, f)));
        } else {
            return None;
        }
    }
    Some(conds)
}

/// Converts an existing `WhenExpr` over `Int` keys (from `when on Int`) into an `EnumMap` `WhenExpr`,
/// also unwrapping `else -> { if (idx != k) throw ...; rest }` when `idx_local` is `Some`.
#[allow(
    clippy::too_many_arguments,
    reason = "rewrites an Int-keyed WhenExpr to EnumMap using mapping table and subject nullability"
)]
fn rewrite_int_when_to_enum_map(
    symbols: &Symbols,
    w: &WhenExpr,
    idx_local: Option<LocalId>,
    subj: Expr,
    nullable_m1: bool,
    map_class: ClassId,
    map_field: FieldId,
    keys: &BTreeMap<i32, FieldId>,
    null_cx: &SubjectNullCx<'_>,
) -> Option<WhenExpr> {
    let mut new_arms = Vec::with_capacity(w.arms.len() + 1);
    for arm in &w.arms {
        if let Some(il) = idx_local {
            if local_reads_in(&arm.body.stmts, il) > 0 {
                return None;
            }
        }
        let mut conds = Vec::with_capacity(arm.conds.len());
        for c in &arm.conds {
            match c {
                WhenCond::Value(Expr {
                    kind: ExprKind::Lit(Literal::Int(-1)),
                    ..
                }) if nullable_m1 => conds.push(WhenCond::Null),
                WhenCond::Value(Expr {
                    kind: ExprKind::Lit(Literal::Int(k)),
                    ..
                }) => {
                    let f = *keys.get(k)?;
                    conds.push(WhenCond::Value(enum_field_expr(symbols, f)));
                }
                _ => return None,
            }
        }
        new_arms.push(WhenArm {
            conds,
            body: arm.body.clone(),
        });
    }
    let mut new_else = w.else_.clone();
    if let (Some(il), Some(el)) = (idx_local, &new_else) {
        if local_reads_in(&el.stmts, il) > 0 {
            if el.value.is_none() {
                let (ks, rest, throw_stmts) = unwrap_else_ne_guard(&el.stmts, il)?;
                let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
                new_arms.push(WhenArm {
                    conds,
                    body: KBlock::stmts(rest),
                });
                new_else = Some(KBlock::stmts(throw_stmts));
            } else {
                return None;
            }
        }
    }
    let subj_expr = null_cx.ensure_non_null(subj, nullable_m1);
    Some(WhenExpr {
        subject: Some(WhenSubject {
            e: subj_expr,
            binding: None,
        }),
        arms: new_arms,
        else_: new_else,
        origin: WhenOrigin::EnumMap {
            map_class,
            map_field,
        },
        exhaustive: None,
    })
}

/// Folds sequential guard statements after `var idx = M.map[e.ordinal()]`:
/// `if (idx == k1) { ... return/throw }; if (idx == k2) { ... return/throw }; ... [else_tail]`
/// (`PRN/o.kt` pattern). Returns `(when_stmt, number_of_tail_stmts_consumed)`.
#[allow(
    clippy::too_many_arguments,
    reason = "folds sequential mapped-enum guard statements using mapping table and nullability context"
)]
fn try_fold_mapped_guard_sequence(
    symbols: &Symbols,
    rest: &[Stmt],
    idx_local: LocalId,
    subj: &Expr,
    nullable_m1: bool,
    map_class: ClassId,
    map_field: FieldId,
    keys: &BTreeMap<i32, FieldId>,
    null_cx: &SubjectNullCx<'_>,
) -> Option<(Stmt, usize)> {
    let mut arms: Vec<WhenArm> = Vec::new();
    let mut pos = 0usize;
    while let Some(Stmt::If { cond, then, else_ }) = rest.get(pos) {
        if !else_.is_empty() {
            break;
        }
        // Only treat as guard sequence when `then` diverges (`return`/`throw`) so execution
        // would never fall through to the next guard.
        if !matches!(then.last(), Some(Stmt::Return(_) | Stmt::Throw(_))) {
            break;
        }
        if contains_labeled_break(then, 0) || local_reads_in(then, idx_local) > 0 {
            return None;
        }
        let Some(ks) = match_local_int_eq_or(cond, idx_local) else {
            break;
        };
        let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
        arms.push(WhenArm {
            conds,
            body: KBlock::stmts(then.clone()),
        });
        pos += 1;
    }
    // Need at least 2 consecutive guards (or 1 guard followed by a final `if (idx != k) throw`
    // tail) so we don't fold an unrelated single `if`.
    let tail = rest.get(pos..).unwrap_or(&[]);
    let (else_blk, consumed) = if tail.is_empty() {
        if arms.len() < 2 {
            return None;
        }
        (None, pos)
    } else if let Some((ks, body_rest, throw_stmts)) = unwrap_else_ne_guard(tail, idx_local) {
        if arms.is_empty() || contains_labeled_break(&body_rest, 0) {
            return None;
        }
        let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
        arms.push(WhenArm {
            conds,
            body: KBlock::stmts(body_rest),
        });
        (Some(KBlock::stmts(throw_stmts)), rest.len())
    } else if local_reads_in(tail, idx_local) == 0 {
        if arms.len() < 2 || contains_labeled_break(tail, 0) {
            return None;
        }
        (Some(KBlock::stmts(tail.to_vec())), rest.len())
    } else {
        return None;
    };

    let subj_expr = null_cx.ensure_non_null(subj.clone(), nullable_m1);
    let stmt = Stmt::Expr(Expr::synth(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: subj_expr,
                binding: None,
            }),
            arms,
            else_: else_blk,
            origin: WhenOrigin::EnumMap {
                map_class,
                map_field,
            },
            exhaustive: None,
        })),
        JType::VOID,
    ));
    Some((stmt, consumed))
}

/// Folds `switch (idx_local)`, `when (idx_local)`, or `if (idx_local == k) ...` when `idx_local`
/// was just set to `M.map[subj.ordinal()]` (or `subj == null ? -1 : M.map[subj.ordinal()]`).
#[allow(
    clippy::too_many_arguments,
    reason = "dispatches mapped-enum switch/when/if folding with mapping table and nullability context"
)]
fn try_fold_mapped_dispatch(
    symbols: &Symbols,
    stmt: &Stmt,
    idx_local: LocalId,
    subj: &Expr,
    nullable_m1: bool,
    map_class: ClassId,
    map_field: FieldId,
    keys: &BTreeMap<i32, FieldId>,
    null_cx: &SubjectNullCx<'_>,
) -> Option<Stmt> {
    match stmt {
        Stmt::Switch { subject, cases } if walk::as_local(subject) == Some(idx_local) => {
            let (mut arms, mut else_) = switch_cases_to_when_arms(cases, |lbl| match lbl {
                CaseLabel::Lit(Literal::Int(-1)) if nullable_m1 => Some(WhenCond::Null),
                CaseLabel::Lit(Literal::Int(k)) => keys
                    .get(k)
                    .map(|&f| WhenCond::Value(enum_field_expr(symbols, f))),
                _ => None,
            })?;
            for arm in &arms {
                if local_reads_in(&arm.body.stmts, idx_local) > 0 {
                    return None;
                }
            }
            if let Some(el) = &else_ {
                if local_reads_in(&el.stmts, idx_local) > 0 {
                    let (ks, rest, throw_stmts) = unwrap_else_ne_guard(&el.stmts, idx_local)?;
                    let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
                    arms.push(WhenArm {
                        conds,
                        body: KBlock::stmts(rest),
                    });
                    else_ = Some(KBlock::stmts(throw_stmts));
                }
            }
            let subj_expr = null_cx.ensure_non_null(subj.clone(), nullable_m1);
            Some(Stmt::Expr(Expr::new(
                ExprKind::When(Box::new(WhenExpr {
                    subject: Some(WhenSubject {
                        e: subj_expr,
                        binding: None,
                    }),
                    arms,
                    else_,
                    origin: WhenOrigin::EnumMap {
                        map_class,
                        map_field,
                    },
                    exhaustive: None,
                })),
                JType::VOID,
                subject.prov,
            )))
        }
        Stmt::Expr(Expr {
            kind: ExprKind::When(w),
            prov,
            ..
        }) if w
            .subject
            .as_ref()
            .is_some_and(|s| s.binding.is_none() && walk::as_local(&s.e) == Some(idx_local)) =>
        {
            let new_w = rewrite_int_when_to_enum_map(
                symbols,
                w,
                Some(idx_local),
                subj.clone(),
                nullable_m1,
                map_class,
                map_field,
                keys,
                null_cx,
            )?;
            Some(Stmt::Expr(Expr::new(
                ExprKind::When(Box::new(new_w)),
                JType::VOID,
                *prov,
            )))
        }
        Stmt::If { .. } => {
            let (arms, mut else_) = extract_int_local_if_chain(stmt, idx_local)?;
            for (_, body) in &arms {
                if local_reads_in(body, idx_local) > 0 {
                    return None;
                }
            }
            let mut when_arms = Vec::with_capacity(arms.len() + 1);
            for (ks, body) in arms {
                let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
                when_arms.push(WhenArm {
                    conds,
                    body: KBlock::stmts(body),
                });
            }
            if let Some(el) = &else_ {
                if local_reads_in(el, idx_local) > 0 {
                    let (ks, rest, throw_stmts) = unwrap_else_ne_guard(el, idx_local)?;
                    let conds = map_int_keys_to_conds(symbols, &ks, nullable_m1, keys)?;
                    when_arms.push(WhenArm {
                        conds,
                        body: KBlock::stmts(rest),
                    });
                    else_ = Some(throw_stmts);
                }
            }
            let subj_expr = null_cx.ensure_non_null(subj.clone(), nullable_m1);
            Some(Stmt::Expr(Expr::synth(
                ExprKind::When(Box::new(WhenExpr {
                    subject: Some(WhenSubject {
                        e: subj_expr,
                        binding: None,
                    }),
                    arms: when_arms,
                    else_: else_.map(KBlock::stmts),
                    origin: WhenOrigin::EnumMap {
                        map_class,
                        map_field,
                    },
                    exhaustive: None,
                })),
                JType::VOID,
            )))
        }
        Stmt::Declare {
            local,
            init: Some(init),
        } => {
            let new_init = fold_mapped_value_expr(
                symbols,
                init,
                idx_local,
                subj,
                nullable_m1,
                map_class,
                map_field,
                keys,
                null_cx,
            )?;
            Some(Stmt::Declare {
                local: *local,
                init: Some(new_init),
            })
        }
        Stmt::Return(Some(ret_e)) => {
            let new_ret = fold_mapped_value_expr(
                symbols,
                ret_e,
                idx_local,
                subj,
                nullable_m1,
                map_class,
                map_field,
                keys,
                null_cx,
            )?;
            Some(Stmt::Return(Some(new_ret)))
        }
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ty,
            prov,
        }) if local_reads_in_expr(target, idx_local) == 0 => {
            let new_val = fold_mapped_value_expr(
                symbols,
                value,
                idx_local,
                subj,
                nullable_m1,
                map_class,
                map_field,
                keys,
                null_cx,
            )?;
            Some(Stmt::Expr(Expr::new(
                ExprKind::Assign {
                    target: target.clone(),
                    op: None,
                    value: Box::new(new_val),
                },
                ty.clone(),
                *prov,
            )))
        }
        _ => None,
    }
}

/// Extracts `if (x == k1 [|| x == k2]) { b1 } else if (x == k3) { b2 } [else { b3 }]`
/// (including inverted `if (x != k1) { b_else } else { b1 }`).
fn extract_int_local_if_chain(stmt: &Stmt, local: LocalId) -> Option<IntChain> {
    let mut arms = Vec::new();
    let mut cur = stmt;
    for _ in 0..64 {
        let Stmt::If { cond, then, else_ } = cur else {
            return None;
        };
        if let Some(ks) = match_local_int_eq_or(cond, local) {
            arms.push((ks, then.clone()));
            if else_.is_empty() {
                return Some((arms, None));
            }
            if let [next @ Stmt::If { .. }] = else_.as_slice() {
                cur = next;
                continue;
            }
            return Some((arms, Some(else_.clone())));
        }
        if let Some(ks) = match_local_int_ne_and(cond, local) {
            if else_.is_empty() {
                return None;
            }
            arms.push((ks, else_.clone()));
            if let [next @ Stmt::If { .. }] = then.as_slice() {
                cur = next;
                continue;
            }
            return Some((arms, Some(then.clone())));
        }
        return None;
    }
    None
}

fn match_local_int_eq_or(e: &Expr, local: LocalId) -> Option<Vec<i32>> {
    fn inner(e: &Expr, local: LocalId, depth: usize) -> Option<Vec<i32>> {
        if depth >= MAX_WALK {
            return None;
        }
        match &e.kind {
            ExprKind::Binary {
                op: JBinOp::CondOr,
                l,
                r,
            } => {
                let mut a = inner(l, local, depth + 1)?;
                let b = inner(r, local, depth + 1)?;
                a.extend(b);
                Some(a)
            }
            ExprKind::Binary {
                op: JBinOp::Eq,
                l,
                r,
            } => {
                if walk::as_local(l) == Some(local) {
                    if let ExprKind::Lit(Literal::Int(k)) = r.kind {
                        return Some(vec![k]);
                    }
                }
                if walk::as_local(r) == Some(local) {
                    if let ExprKind::Lit(Literal::Int(k)) = l.kind {
                        return Some(vec![k]);
                    }
                }
                None
            }
            _ => None,
        }
    }
    inner(e, local, 0)
}

fn match_local_int_ne_and(e: &Expr, local: LocalId) -> Option<Vec<i32>> {
    fn inner(e: &Expr, local: LocalId, depth: usize) -> Option<Vec<i32>> {
        if depth >= MAX_WALK {
            return None;
        }
        match &e.kind {
            ExprKind::Binary {
                op: JBinOp::CondAnd,
                l,
                r,
            } => {
                let mut a = inner(l, local, depth + 1)?;
                let b = inner(r, local, depth + 1)?;
                a.extend(b);
                Some(a)
            }
            ExprKind::Binary {
                op: JBinOp::Ne,
                l,
                r,
            } => {
                if walk::as_local(l) == Some(local) {
                    if let ExprKind::Lit(Literal::Int(k)) = r.kind {
                        return Some(vec![k]);
                    }
                }
                if walk::as_local(r) == Some(local) {
                    if let ExprKind::Lit(Literal::Int(k)) = l.kind {
                        return Some(vec![k]);
                    }
                }
                None
            }
            _ => None,
        }
    }
    inner(e, local, 0)
}

/// Folds direct `if (M.map[e.ordinal()] == k) { ... } else { ... }` or
/// `if (M.map[e.ordinal()] != k) { ... } else { ... }`.
#[allow(
    clippy::too_many_arguments,
    reason = "folds direct mapped-enum if-chains with facts, aliases, nullability context, cache, and fuel"
)]
fn try_fold_direct_map_if_chain(
    facts: &UnitFacts<'_>,
    symbols: &Symbols,
    aliases: &BTreeMap<LocalId, FieldId>,
    stmt: &Stmt,
    null_cx: &SubjectNullCx<'_>,
    cache: &mut MapCache,
    fuel: &mut Fuel,
) -> Option<Stmt> {
    let Stmt::If { cond, then, else_ } = stmt else {
        return None;
    };
    let ExprKind::Binary { op, l, r } = &cond.kind else {
        return None;
    };
    let is_eq = match op {
        JBinOp::Eq => true,
        JBinOp::Ne => false,
        _ => return None,
    };
    let (lookup_e, k) = match (&l.kind, &r.kind) {
        (_, ExprKind::Lit(Literal::Int(k))) => (&**l, *k),
        (ExprKind::Lit(Literal::Int(k)), _) => (&**r, *k),
        _ => return None,
    };
    let (map_field, subj, nullable_m1) = match_map_lookup(symbols, aliases, lookup_e)?;
    let (map_class, keys) = cache
        .entry(map_field)
        .or_insert_with(|| parse_mapping_field(facts, map_field, fuel))
        .clone()?;
    let cond_item = if k == -1 && nullable_m1 {
        WhenCond::Null
    } else {
        WhenCond::Value(enum_field_expr(symbols, *keys.get(&k)?))
    };
    let (match_body, other_body) = if is_eq {
        (then.clone(), else_.clone())
    } else {
        (else_.clone(), then.clone())
    };
    let subj_expr = null_cx.ensure_non_null(subj.clone(), nullable_m1);
    Some(Stmt::Expr(Expr::synth(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: subj_expr,
                binding: None,
            }),
            arms: vec![WhenArm {
                conds: vec![cond_item],
                body: KBlock::stmts(match_body),
            }],
            else_: (!other_body.is_empty()).then(|| KBlock::stmts(other_body)),
            origin: WhenOrigin::EnumMap {
                map_class,
                map_field,
            },
            exhaustive: None,
        })),
        JType::VOID,
    )))
}

impl Pass for EnumWhenPass {
    fn name(&self) -> &'static str {
        "enum when"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let symbols = facts.symbols();
        let mut changed = false;
        let mut cache: MapCache = BTreeMap::new();

        // 1. Rewrite switches / if-chains over `$WhenMappings` in every printed method.
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                if !walk::any_expr(&m.body.stmts, |e| {
                    matches!(e.kind, ExprKind::ArrayIndex { .. })
                }) && !walk::any_stmt(&m.body.stmts, |s| matches!(s, Stmt::Switch { .. }))
                {
                    continue;
                }
                let method_ir = facts.method(m.id).and_then(|mf| mf.ir.as_ref());
                let (method_reads, method_reads_truncated) =
                    collect_local_read_counts(&m.body.stmts, fuel);
                let empty_aliases = BTreeMap::new();
                let mut cx = EnumMapCx {
                    facts,
                    planned,
                    null_cx: SubjectNullCx {
                        program: facts.program,
                        planned: Some(planned),
                        body_locals: &m.body.locals,
                        method_id: Some(m.id),
                    },
                    method_ir,
                    method_reads,
                    method_reads_truncated,
                };
                changed |= rewrite_enum_map_stmts(
                    &mut cx,
                    &mut m.body.stmts,
                    &empty_aliases,
                    &mut cache,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
            if let Some(kd) = &mut class.kotlin {
                let empty_aliases = BTreeMap::new();
                for prop in &mut kd.properties {
                    if let Some(b) = &mut prop.get_body {
                        let (method_reads, method_reads_truncated) =
                            collect_local_read_counts(&b.stmts, fuel);
                        let mut cx = EnumMapCx {
                            facts,
                            planned,
                            null_cx: SubjectNullCx {
                                program: facts.program,
                                planned: Some(planned),
                                body_locals: &b.locals,
                                method_id: None,
                            },
                            method_ir: None,
                            method_reads,
                            method_reads_truncated,
                        };
                        changed |= rewrite_enum_map_stmts(
                            &mut cx,
                            &mut b.stmts,
                            &empty_aliases,
                            &mut cache,
                            fuel,
                            &mut class.kotlin_log,
                            0,
                        );
                    }
                    if let Some(b) = &mut prop.set_body {
                        let (method_reads, method_reads_truncated) =
                            collect_local_read_counts(&b.stmts, fuel);
                        let mut cx = EnumMapCx {
                            facts,
                            planned,
                            null_cx: SubjectNullCx {
                                program: facts.program,
                                planned: Some(planned),
                                body_locals: &b.locals,
                                method_id: None,
                            },
                            method_ir: None,
                            method_reads,
                            method_reads_truncated,
                        };
                        changed |= rewrite_enum_map_stmts(
                            &mut cx,
                            &mut b.stmts,
                            &empty_aliases,
                            &mut cache,
                            fuel,
                            &mut class.kotlin_log,
                            0,
                        );
                    }
                }
                for init in &mut kd.init_order {
                    if let dexrs_ast::KInit::Block(stmts) = init {
                        let (method_reads, method_reads_truncated) =
                            collect_local_read_counts(stmts, fuel);
                        let mut cx = EnumMapCx {
                            facts,
                            planned,
                            null_cx: SubjectNullCx {
                                program: facts.program,
                                planned: Some(planned),
                                body_locals: &kd.locals,
                                method_id: None,
                            },
                            method_ir: None,
                            method_reads,
                            method_reads_truncated,
                        };
                        changed |= rewrite_enum_map_stmts(
                            &mut cx,
                            stmts,
                            &empty_aliases,
                            &mut cache,
                            fuel,
                            &mut class.kotlin_log,
                            0,
                        );
                    }
                }
            }
        }

        // 2. Upgrade `$WhenMappings` hidden by COMMON's `enum switch` to
        // `HideKind::Kotlin(KotlinHide::WhenMapping)`, and hide any newly-unreferenced mapping
        // class in this unit.
        let mapping_cids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| planned.program.facts().is_mapping_class(c.id))
            .map(|c| c.id)
            .collect();

        // Charge fuel proportional to unit size before each `printed_refs_without` walk.
        let unit_walk_cost: u64 = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| {
                c.members
                    .iter()
                    .map(|m| match m {
                        MemberAst::Method(mm) if mm.hidden.is_none() => {
                            mm.body.stmts.len() as u64 + 1
                        }
                        _ => 1,
                    })
                    .sum::<u64>()
                    + 1
            })
            .sum::<u64>()
            .max(1);

        for cid in mapping_cids {
            if fuel.consume(1).is_err() {
                break;
            }
            let already_enum_switch_hidden = unit.classes.iter().any(|c| {
                c.id == cid
                    && c.hidden
                        .as_ref()
                        .is_some_and(|h| matches!(h.why, HideKind::Pass("enum switch")))
            });
            if already_enum_switch_hidden {
                if let Some(c) = unit.classes.iter_mut().find(|c| c.id == cid) {
                    c.hidden = Some(HiddenReason::new(HideKind::Kotlin(KotlinHide::WhenMapping)));
                    c.kotlin_log.push(("enum when", KLog::Rewrite));
                    changed = true;
                }
                continue;
            }
            let is_visible = unit
                .classes
                .iter()
                .any(|c| c.id == cid && c.hidden.is_none());
            if !is_visible {
                continue;
            }
            let Some(mc) = planned.program.facts().mapping_classes().get(&cid) else {
                continue;
            };
            if fuel.consume(unit_walk_cost).is_err() {
                break;
            }
            let refs = printed_refs_without(unit, symbols, MemberKey::Class(cid));
            let class_ty = unit.classes.iter().find(|c| c.id == cid).map(|c| c.ty);
            let still_used = refs.truncated
                || class_ty.is_some_and(|t| refs.types.contains(&t))
                || mc.fields.iter().any(|f| refs.fields.contains(f));
            if !still_used {
                if let Some(c) = unit.classes.iter_mut().find(|c| c.id == cid) {
                    c.hidden = Some(HiddenReason::new(HideKind::Kotlin(KotlinHide::WhenMapping)));
                    c.kotlin_log.push(("enum when", KLog::Rewrite));
                    changed = true;
                }
            } else if mapping_used_by_holder_only(facts.program, unit, cid, fuel) {
                // A table some use of which stayed prints as an `object` (`docs/KOTLIN.md`
                // §5.2), private like the synthetic class kotlinc wrote it as.
                if let Some(c) = unit.classes.iter_mut().find(|c| c.id == cid) {
                    if !c.access.is_private() {
                        c.access = c
                            .access
                            .without(AccessFlags::PUBLIC | AccessFlags::PROTECTED)
                            .with(AccessFlags::PRIVATE);
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

/// Whether mapping class `cid` is a member of a class of `unit` and only the code of that
/// class, the classes nested in it and its own `<clinit>` name it, so it can be `private`.
fn mapping_used_by_holder_only(
    program: &Program<'_>,
    unit: &UnitAst,
    cid: ClassId,
    fuel: &mut Fuel,
) -> bool {
    let Some(holder) = unit
        .classes
        .iter()
        .find(|c| c.member_classes().any(|m| m == cid))
    else {
        return false;
    };
    let mut inside = vec![holder.id];
    let mut next = 0usize;
    while let Some(c) = inside.get(next).copied() {
        next += 1;
        if fuel.consume(1).is_err() {
            return false;
        }
        if let Some(c) = unit.class(c) {
            for m in c.member_classes() {
                if !inside.contains(&m) {
                    inside.push(m);
                }
            }
        }
    }
    let Some(def) = program.get_class_by_id(cid) else {
        return false;
    };
    let mut sites: Vec<_> = program
        .xrefs_to_type(def.ty)
        .iter()
        .map(|s| s.method)
        .collect();
    for f in &def.fields {
        sites.extend(program.xrefs_to_field(f.id).iter().map(|s| s.method));
    }
    if fuel.consume(sites.len() as u64).is_err() {
        return false;
    }
    sites.iter().all(|&m| {
        program
            .method_def(m)
            .is_some_and(|(cd, _)| inside.contains(&cd.id))
    })
}

// ============================================================================
// Row 2: `enum when, raw` (`switch (e.ordinal())`)
// ============================================================================

fn match_raw_ordinal_lookup<'a>(symbols: &Symbols, e: &'a Expr) -> Option<(&'a Expr, bool)> {
    if let Some(subj) = is_ordinal_call(symbols, e) {
        return Some((subj, false));
    }
    if let ExprKind::Cond { c, t, e: f } = &e.kind {
        let (tested, is_ne) = match_null_cmp(c)?;
        let (lookup, minus_one) = if is_ne { (t, f) } else { (f, t) };
        if !matches!(minus_one.kind, ExprKind::Lit(Literal::Int(-1))) {
            return None;
        }
        let subj = is_ordinal_call(symbols, lookup)?;
        if same_subject_expr(tested, subj) {
            return Some((subj, true));
        }
    }
    None
}

fn rewrite_enum_raw_stmts(
    facts: &UnitFacts<'_>,
    null_cx: &SubjectNullCx<'_>,
    stmts: &mut [Stmt],
    enum_cache: &mut BTreeMap<TypeId, Option<BTreeMap<i32, FieldId>>>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let symbols = facts.symbols();
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |=
                rewrite_enum_raw_stmts(facts, null_cx, list, enum_cache, fuel, log, depth + 1);
        });
    }

    for s in stmts.iter_mut() {
        let Stmt::Switch { subject, cases } = s else {
            continue;
        };
        // 1. Already rewritten by COMMON's `enum switch` (not caught as EnumMap above).
        if cases
            .iter()
            .any(|c| c.labels.iter().any(|l| matches!(l, CaseLabel::Enum(_))))
        {
            if let Some((arms, else_)) = switch_cases_to_when_arms(cases, |lbl| match lbl {
                CaseLabel::Enum(f) => Some(WhenCond::Value(enum_field_expr(symbols, *f))),
                CaseLabel::Lit(_) => None,
            }) {
                let prov = subject.prov;
                let subj_expr = null_cx.ensure_non_null(subject.clone(), false);
                *s = Stmt::Expr(Expr::new(
                    ExprKind::When(Box::new(WhenExpr {
                        subject: Some(WhenSubject {
                            e: subj_expr,
                            binding: None,
                        }),
                        arms,
                        else_,
                        origin: WhenOrigin::EnumOrdinal,
                        exhaustive: None,
                    })),
                    JType::VOID,
                    prov,
                ));
                log.push(("enum when, raw", KLog::Rewrite));
                changed = true;
            }
            continue;
        }
        // 2. Raw `e.ordinal()` or `e == null ? -1 : e.ordinal()`.
        if let Some((subj, nullable_m1)) = match_raw_ordinal_lookup(symbols, subject) {
            let Some(enum_ty) = subj.ty.class_id() else {
                continue;
            };
            let subj_owned = subj.clone();
            if let Some(ords) = enum_cache
                .entry(enum_ty)
                .or_insert_with(|| parse_enum_ordinals(facts, enum_ty, fuel))
                .clone()
            {
                if let Some((arms, else_)) = switch_cases_to_when_arms(cases, |lbl| match lbl {
                    CaseLabel::Lit(Literal::Int(-1)) if nullable_m1 => Some(WhenCond::Null),
                    CaseLabel::Lit(Literal::Int(k)) => ords
                        .get(k)
                        .map(|&f| WhenCond::Value(enum_field_expr(symbols, f))),
                    _ => None,
                }) {
                    let prov = subject.prov;
                    let subj_expr = null_cx.ensure_non_null(subj_owned, nullable_m1);
                    *s = Stmt::Expr(Expr::new(
                        ExprKind::When(Box::new(WhenExpr {
                            subject: Some(WhenSubject {
                                e: subj_expr,
                                binding: None,
                            }),
                            arms,
                            else_,
                            origin: WhenOrigin::EnumOrdinal,
                            exhaustive: None,
                        })),
                        JType::VOID,
                        prov,
                    ));
                    log.push(("enum when, raw", KLog::Rewrite));
                    changed = true;
                }
            }
        }
    }
    changed
}

impl Pass for EnumWhenRawPass {
    fn name(&self) -> &'static str {
        "enum when, raw"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let planned = kotlin_planned(facts);
        let mut enum_cache = BTreeMap::new();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                let null_cx = SubjectNullCx {
                    program: facts.program,
                    planned,
                    body_locals: &m.body.locals,
                    method_id: Some(m.id),
                };
                changed |= rewrite_enum_raw_stmts(
                    facts,
                    &null_cx,
                    &mut m.body.stmts,
                    &mut enum_cache,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

// ============================================================================
// Row 3: `exhaustive when`
// ============================================================================

/// Returns `Some(ex_ty)` when `block` is solely `throw new Ex()` where `Ex` is
/// `NoWhenBranchMatchedException` (or an R8-renamed `NoWhenBranchMatchedException` when
/// `Lkotlin/NoWhenBranchMatchedException;` is absent from the program).
fn match_no_when_branch_throw(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    block: &KBlock,
) -> Option<TypeId> {
    if block.value.is_some() {
        return None;
    }
    let [Stmt::Throw(thrown)] = block.stmts.as_slice() else {
        return None;
    };
    let ExprKind::New { ty, args, .. } = &thrown.kind else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let ex_ty = ty.class_id()?;
    let symbols = program.symbols();
    let desc = type_desc(symbols, ex_ty)?;
    if desc == "Lkotlin/NoWhenBranchMatchedException;" {
        return Some(ex_ty);
    }
    // R8-renamed `NoWhenBranchMatchedException` (§4.6): only match when the standard
    // `NoWhenBranchMatchedException` is absent from the program, the class directly extends
    // `RuntimeException` with no metadata, no fields, no interfaces, and only `<init>()V` (plus
    // optionally `<init>(Ljava/lang/String;)V` when merged with the lateinit exception).
    if symbols
        .lookup_type("Lkotlin/NoWhenBranchMatchedException;")
        .is_some()
    {
        return None;
    }
    let rte = symbols.lookup_type("Ljava/lang/RuntimeException;")?;
    let cls = program.class(ex_ty)?;
    if cls.superclass != Some(rte)
        || !cls.interfaces.is_empty()
        || !cls.fields.is_empty()
        || planned.program.metadata(cls.id).is_some()
    {
        return None;
    }
    let mut saw_zero_arg = false;
    for m in &cls.methods {
        let sym = symbols.get_method(m.id)?;
        if symbols.get_string(sym.name) != Some("<init>") {
            return None;
        }
        let proto = symbols.get_proto(sym.proto)?;
        match &*proto.params {
            [] => saw_zero_arg = true,
            [p0] if type_desc(symbols, *p0) == Some("Ljava/lang/String;") => {
                // Only accept a `(String)V` constructor if it is used for lateinit throws (or
                // if xrefs are available, never constructed outside Kotlin/runtime code).
                if program.has_xrefs() {
                    let xrefs = program.xrefs_to_method(m.id);
                    let rt_uninit = planned
                        .program
                        .runtime()
                        .methods(RuntimeRole::ThrowUninitializedProperty);
                    let all_lateinit_or_kotlin = xrefs.iter().all(|site| {
                        rt_uninit.contains(&site.method)
                            || symbols
                                .get_method(site.method)
                                .and_then(|ms| program.class_id(ms.class))
                                .is_some_and(|cid| planned.program.is_kotlin_class(cid))
                    });
                    if !all_lateinit_or_kotlin {
                        return None;
                    }
                }
            }
            _ => return None,
        }
    }
    saw_zero_arg.then_some(ex_ty)
}

fn rewrite_exhaustive_stmts(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    null_cx: &SubjectNullCx<'_>,
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_exhaustive_expr(program, planned, null_cx, e, fuel, log, depth + 1);
        });
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |=
                rewrite_exhaustive_stmts(program, planned, null_cx, list, fuel, log, depth + 1);
        });
    }
    changed
}

fn rewrite_exhaustive_expr(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    null_cx: &SubjectNullCx<'_>,
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_exhaustive_expr(program, planned, null_cx, c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_exhaustive_stmts(
            program,
            planned,
            null_cx,
            &mut b.stmts,
            fuel,
            log,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= rewrite_exhaustive_expr(program, planned, null_cx, v, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_exhaustive_stmts(program, planned, null_cx, stmts, fuel, log, depth + 1);
    }

    let ExprKind::When(w) = &mut e.kind else {
        return changed;
    };
    let (Some(sub), Some(else_blk)) = (&w.subject, &w.else_) else {
        return changed;
    };
    let Some(ex_ty) = match_no_when_branch_throw(program, planned, else_blk) else {
        return changed;
    };
    let Some(sub_ty) = sub.e.ty.class_id() else {
        return changed;
    };
    let Some(sub_def) = program.class(sub_ty) else {
        return changed;
    };
    // Treat any subject not provably `NotNull` as potentially needing `null ->` (§4.6).
    let need_null = !null_cx.is_provably_non_null(&sub.e);
    let has_null = w
        .arms
        .iter()
        .any(|a| a.conds.iter().any(|c| matches!(c, WhenCond::Null)));
    if need_null && !has_null {
        return changed;
    }

    // Case 1: Enum subject.
    if sub_def.access.is_enum() {
        let all_constants: BTreeSet<FieldId> = sub_def
            .fields
            .iter()
            .filter(|f| f.is_static && f.access.is_enum())
            .map(|f| f.id)
            .collect();
        if all_constants.is_empty() {
            return changed;
        }
        let mut covered: BTreeSet<FieldId> = BTreeSet::new();
        for arm in &w.arms {
            for c in &arm.conds {
                if let WhenCond::Value(v) = c {
                    if let Some((None, f)) = walk::as_field(v) {
                        covered.insert(f);
                    }
                }
            }
        }
        if all_constants.is_subset(&covered) {
            w.else_ = None;
            w.exhaustive = Some(ex_ty);
            log.push(("exhaustive when", KLog::Rewrite));
            return true;
        }
        return changed;
    }

    // Case 2: Sealed class/interface subject (must be `sealed` in metadata!).
    let is_sealed = planned.program.metadata(sub_def.id).is_some_and(|m| {
        matches!(
            &m.metadata,
            KotlinMetadata::Class(k) if k.flags.modality() == KmModality::Sealed
        )
    });
    if !is_sealed {
        log.push((
            "exhaustive when",
            KLog::Refused("hierarchy is not sealed".into()),
        ));
        return changed;
    }
    let sealed_subs = planned.program.facts().sealed_subclasses(sub_def.id);
    if sealed_subs.is_empty() {
        return changed;
    }
    let mut covered_types: BTreeSet<TypeId> = BTreeSet::new();
    for arm in &w.arms {
        for c in &arm.conds {
            match c {
                WhenCond::Is { ty, negated: false } => {
                    if let Some(t) = ty.ty.class_id() {
                        covered_types.insert(t);
                    }
                }
                WhenCond::Value(v) => match &v.kind {
                    ExprKind::ObjectRef(t) => {
                        covered_types.insert(*t);
                    }
                    ExprKind::Field { obj: None, field } => {
                        if let Some(sym) = program.symbols().get_field(*field) {
                            if sym.ty == sym.class {
                                if let Some(cid) = program.class_id(sym.class) {
                                    if planned.program.facts().objects().contains(&cid) {
                                        covered_types.insert(sym.class);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
    let all_covered = sealed_subs.iter().all(|&cid| {
        program
            .get_class_by_id(cid)
            .is_some_and(|d| covered_types.contains(&d.ty))
    });
    if all_covered {
        w.else_ = None;
        w.exhaustive = Some(ex_ty);
        log.push(("exhaustive when", KLog::Rewrite));
        return true;
    }
    changed
}

impl Pass for ExhaustiveWhenPass {
    fn name(&self) -> &'static str {
        "exhaustive when"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "exhaustive when");
                let null_cx = SubjectNullCx {
                    program: facts.program,
                    planned: Some(planned),
                    body_locals: &m.body.locals,
                    method_id: Some(m.id),
                };
                changed |= rewrite_exhaustive_stmts(
                    facts.program,
                    planned,
                    &null_cx,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

// ============================================================================
// Row 4: `string when`
// ============================================================================

fn is_string_hash_code(symbols: &Symbols, e: &Expr) -> Option<LocalId> {
    let ExprKind::Call {
        recv: Some(r),
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    if !args.is_empty() || method_name(symbols, *m) != Some("hashCode") {
        return None;
    }
    let cls = symbols.get_method(*m)?.class;
    if type_desc(symbols, cls) != Some("Ljava/lang/String;") {
        return None;
    }
    walk::as_local(r)
}

/// Matches `s.equals("lit")` (`derefs_s = true`), `"lit".equals(s)` (`derefs_s = false`), or
/// `Intrinsics.areEqual(s, "lit")` (`derefs_s = false`).
fn match_string_eq<'a>(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    e: &'a Expr,
    s: LocalId,
) -> Option<(&'a JString, bool)> {
    if let ExprKind::StructEq {
        l: a0,
        r: a1,
        negated: false,
    } = &e.kind
    {
        if walk::as_local(a0) == Some(s) {
            if let ExprKind::Lit(Literal::Str(lit)) = &a1.kind {
                return Some((lit, false));
            }
        }
        if walk::as_local(a1) == Some(s) {
            if let ExprKind::Lit(Literal::Str(lit)) = &a0.kind {
                return Some((lit, false));
            }
        }
        return None;
    }
    let ExprKind::Call {
        recv,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    if let (Some(r), [arg]) = (recv.as_deref(), args.as_slice()) {
        if method_name(symbols, *m) == Some("equals") {
            if walk::as_local(r) == Some(s) {
                if let ExprKind::Lit(Literal::Str(lit)) = &arg.kind {
                    return Some((lit, true));
                }
            }
            if walk::as_local(arg) == Some(s) {
                if let ExprKind::Lit(Literal::Str(lit)) = &r.kind {
                    return Some((lit, false));
                }
            }
        }
    } else if recv.is_none()
        && planned.program.runtime().role_of_method(*m) == Some(RuntimeRole::AreEqual)
    {
        if let [a0, a1] = args.as_slice() {
            if walk::as_local(a0) == Some(s) {
                if let ExprKind::Lit(Literal::Str(lit)) = &a1.kind {
                    return Some((lit, false));
                }
            }
            if walk::as_local(a1) == Some(s) {
                if let ExprKind::Lit(Literal::Str(lit)) = &a0.kind {
                    return Some((lit, false));
                }
            }
        }
    }
    None
}

/// Strips a trailing `Stmt::Break(lbl)` from `stmts` if it matches `target_label`.
fn strip_trailing_break(mut stmts: Vec<Stmt>, target_label: Option<LabelId>) -> Vec<Stmt> {
    if let Some(Stmt::Break(l)) = stmts.last() {
        if *l == target_label || l.is_none() {
            stmts.pop();
        }
    }
    stmts
}

/// Tries to fold kotlinc's single-switch `hashCode()` pattern, either directly on
/// `Stmt::Switch { subject: s.hashCode(), cases }` or wrapped in `L_outer: { switch (s.hashCode()) { ... }; shared_tail }`
/// (the exact shape emitted for `ControlKt.colour`!).
fn try_fold_string_hash_stmt(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    null_cx: &SubjectNullCx<'_>,
    stmt: &Stmt,
) -> Option<Stmt> {
    // Unwrap `L_outer: { [L_sw:] switch (s.hashCode()) { ... }; shared_tail... }`
    let (outer_lbl, switch_lbl, switch_stmt, shared_tail): (
        Option<LabelId>,
        Option<LabelId>,
        &Stmt,
        Option<Vec<Stmt>>,
    ) = match stmt {
        Stmt::Switch { .. } => (None, None, stmt, None),
        Stmt::Labeled { label, stmt: inner } => {
            if let Stmt::Nested(list) = &**inner {
                let (first, rest) = list.split_first()?;
                let (sw_lbl, sw) = match first {
                    Stmt::Switch { .. } => (None, first),
                    Stmt::Labeled {
                        label: sl,
                        stmt: s2,
                    } if matches!(**s2, Stmt::Switch { .. }) => (Some(*sl), &**s2),
                    _ => return None,
                };
                let tail = strip_trailing_break(rest.to_vec(), Some(*label));
                (Some(*label), sw_lbl, sw, (!tail.is_empty()).then_some(tail))
            } else {
                return None;
            }
        }
        _ => return None,
    };

    let Stmt::Switch { subject, cases } = switch_stmt else {
        return None;
    };
    let s_local = is_string_hash_code(symbols, subject)?;
    let string_ty = symbols.lookup_type("Ljava/lang/String;")?;

    // Parse every case bucket:
    // Each non-default bucket has `if (s.equals("lit")) { arm_body }` (one or more for hash
    // collisions), followed by the bucket's fallthrough default statements.
    // All buckets' fallthrough defaults and the switch's `default` must agree!
    let mut lit_arms: Vec<(JString, Vec<Stmt>)> = Vec::new();
    let mut expected_else: Option<Vec<Stmt>> = None;

    let normalize_bucket_body = |stmts: &[Stmt], require_exit: bool| -> Option<Vec<Stmt>> {
        // Check if the body ends in `break@switch_lbl` (meaning jump to `shared_tail`) or
        // `break@outer_lbl` / `break` / `return` / `throw`.
        if let Some(tail) = &shared_tail {
            if let [Stmt::Break(l)] = stmts {
                if *l == switch_lbl || (switch_lbl.is_none() && l.is_none()) {
                    return Some(tail.clone());
                }
            }
        }
        if let Some(ol) = outer_lbl {
            if matches!(stmts.last(), Some(Stmt::Break(Some(l))) if *l == ol) {
                let mut v = stmts.to_vec();
                v.pop();
                if contains_unlabeled_switch_break(&v, 0) {
                    return None;
                }
                return Some(v);
            }
        }
        // Without outer_lbl, require an explicit terminator (`break`/`return`/`throw`) whenever
        // `require_exit` is set so we never silently drop trailing bucket statements or fallthrough.
        if outer_lbl.is_none() {
            let mut v = stmts.to_vec();
            let has_term = match v.last() {
                Some(Stmt::Break(None)) => {
                    v.pop();
                    true
                }
                Some(Stmt::Return(_) | Stmt::Throw(_)) => true,
                _ => false,
            };
            if require_exit && !has_term {
                return None;
            }
            if contains_unlabeled_switch_break(&v, 0) {
                return None;
            }
            return Some(v);
        }
        // Inside outer_lbl: return/throw also exits cleanly.
        if matches!(stmts.last(), Some(Stmt::Return(_) | Stmt::Throw(_))) {
            return Some(stmts.to_vec());
        }
        None
    };

    for (ci, c) in cases.iter().enumerate() {
        let is_last_case = ci + 1 == cases.len();
        if c.is_default {
            let norm = normalize_bucket_body(&c.body, !is_last_case)?;
            if let Some(prev) = &expected_else {
                if prev != &norm {
                    return None;
                }
            } else {
                expected_else = Some(norm);
            }
            continue;
        }
        // Every label in a hash bucket must be a single `Int` hash.
        let [CaseLabel::Lit(Literal::Int(hash_key))] = c.labels.as_slice() else {
            return None;
        };
        let hash_key = *hash_key;
        // Walk leading `if (s.equals("lit")) { ... }` checks in this bucket.
        let mut idx = 0;
        let mut saw_any = false;
        let mut handled_else = false;
        while let Some(Stmt::If { cond, then, else_ }) = c.body.get(idx) {
            let Some((lit, _)) = match_string_eq(symbols, planned, cond, s_local) else {
                break;
            };
            if java_hash(lit.units()) != hash_key {
                return None;
            }
            let has_more_in_bucket = idx + 1 < c.body.len();
            let then_require_exit = if else_.is_empty() {
                has_more_in_bucket || !is_last_case
            } else {
                !is_last_case
            };
            let arm_body = normalize_bucket_body(then, then_require_exit)?;
            lit_arms.push((lit.clone(), arm_body));
            saw_any = true;
            if !else_.is_empty() {
                // `if (s.equals("a")) { ... } else { default }`
                if idx + 1 != c.body.len() {
                    return None;
                }
                let norm = normalize_bucket_body(else_, !is_last_case)?;
                if let Some(prev) = &expected_else {
                    if prev != &norm {
                        return None;
                    }
                } else {
                    expected_else = Some(norm);
                }
                handled_else = true;
                idx = c.body.len();
                break;
            }
            idx += 1;
        }
        if !saw_any {
            return None;
        }
        if !handled_else {
            let rest = c.body.get(idx..).unwrap_or(&[]);
            if rest.is_empty() {
                // Empty fallthrough out of a non-last case enters the next case -> refuse!
                if !is_last_case {
                    return None;
                }
                let fall_out = if outer_lbl.is_some() {
                    shared_tail.clone().unwrap_or_default()
                } else {
                    Vec::new()
                };
                if let Some(prev) = &expected_else {
                    if prev != &fall_out {
                        return None;
                    }
                } else {
                    expected_else = Some(fall_out);
                }
            } else {
                let norm = normalize_bucket_body(rest, !is_last_case)?;
                if let Some(prev) = &expected_else {
                    if prev != &norm {
                        return None;
                    }
                } else {
                    expected_else = Some(norm);
                }
            }
        }
    }

    if lit_arms.is_empty() {
        return None;
    }

    // Group identical arm bodies (preserving order of first occurrence) -> `"blue", "azure" -> ...`
    let mut arms: Vec<WhenArm> = Vec::new();
    for (lit, body) in lit_arms {
        let cond = WhenCond::Value(Expr::lit(Literal::Str(lit), JType::class(string_ty)));
        if let Some(existing) = arms.iter_mut().find(|a| a.body.stmts == body) {
            existing.conds.push(cond);
        } else {
            arms.push(WhenArm {
                conds: vec![cond],
                body: KBlock::stmts(body),
            });
        }
    }

    let else_blk = expected_else.and_then(|v| (!v.is_empty()).then(|| KBlock::stmts(v)));
    // `s.hashCode()` throws NPE on `null`, so wrap nullable/platform `s` in `s!!`.
    let subj_expr = null_cx.ensure_non_null(Expr::local(s_local, JType::class(string_ty)), false);
    Some(Stmt::Expr(Expr::new(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: subj_expr,
                binding: None,
            }),
            arms,
            else_: else_blk,
            origin: WhenOrigin::StringHash,
            exhaustive: None,
        })),
        JType::VOID,
        subject.prov,
    )))
}

/// Folds `if (s.equals("a")) ... else if (s.equals("b")) ...` (2+ string equality arms).
fn try_fold_string_eq_chain(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    null_cx: &SubjectNullCx<'_>,
    stmt: &Stmt,
) -> Option<Stmt> {
    let Stmt::If { cond, .. } = stmt else {
        return None;
    };
    let string_ty = symbols.lookup_type("Ljava/lang/String;")?;
    // Identify candidate local `s` from the first condition.
    let s_local = find_string_eq_subject(symbols, planned, cond)?;

    let mut arms: Vec<WhenArm> = Vec::new();
    let mut else_: Option<KBlock> = None;
    let mut cur = stmt;
    let mut any_derefs_s = false;
    let mut completed = false;
    for _ in 0..64 {
        let Stmt::If {
            cond,
            then,
            else_: el,
        } = cur
        else {
            return None;
        };
        let (lits, derefs_s) = match_string_eq_or(symbols, planned, cond, s_local, 0)?;
        any_derefs_s |= derefs_s;
        let conds = lits
            .into_iter()
            .map(|l| WhenCond::Value(Expr::lit(Literal::Str(l), JType::class(string_ty))))
            .collect();
        arms.push(WhenArm {
            conds,
            body: KBlock::stmts(then.clone()),
        });
        if el.is_empty() {
            completed = true;
            break;
        }
        if let [next @ Stmt::If { .. }] = el.as_slice() {
            cur = next;
            continue;
        }
        else_ = Some(KBlock::stmts(el.clone()));
        completed = true;
        break;
    }
    if !completed || arms.len() < 2 {
        return None;
    }
    let subj_expr =
        null_cx.ensure_non_null(Expr::local(s_local, JType::class(string_ty)), !any_derefs_s);
    Some(Stmt::Expr(Expr::synth(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: subj_expr,
                binding: None,
            }),
            arms,
            else_,
            origin: WhenOrigin::Chain,
            exhaustive: None,
        })),
        JType::VOID,
    )))
}

fn find_string_eq_subject(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    mut e: &Expr,
) -> Option<LocalId> {
    for _ in 0..MAX_WALK {
        match &e.kind {
            ExprKind::Binary {
                op: JBinOp::CondOr,
                l,
                ..
            } => {
                e = l;
            }
            ExprKind::StructEq {
                l: a0,
                r: a1,
                negated: false,
            } => {
                if matches!(a1.kind, ExprKind::Lit(Literal::Str(_))) {
                    return walk::as_local(a0);
                }
                if matches!(a0.kind, ExprKind::Lit(Literal::Str(_))) {
                    return walk::as_local(a1);
                }
                return None;
            }
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(m),
                args,
                ..
            } => {
                if let (Some(r), [arg]) = (recv.as_deref(), args.as_slice()) {
                    if method_name(symbols, *m) == Some("equals") {
                        if matches!(arg.kind, ExprKind::Lit(Literal::Str(_))) {
                            return walk::as_local(r);
                        }
                        if matches!(r.kind, ExprKind::Lit(Literal::Str(_))) {
                            return walk::as_local(arg);
                        }
                    }
                } else if recv.is_none()
                    && planned.program.runtime().role_of_method(*m) == Some(RuntimeRole::AreEqual)
                {
                    if let [a0, a1] = args.as_slice() {
                        if matches!(a1.kind, ExprKind::Lit(Literal::Str(_))) {
                            return walk::as_local(a0);
                        }
                        if matches!(a0.kind, ExprKind::Lit(Literal::Str(_))) {
                            return walk::as_local(a1);
                        }
                    }
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}

fn match_string_eq_or(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    e: &Expr,
    s: LocalId,
    depth: usize,
) -> Option<(Vec<JString>, bool)> {
    if depth >= MAX_WALK {
        return None;
    }
    if let ExprKind::Binary {
        op: JBinOp::CondOr,
        l,
        r,
    } = &e.kind
    {
        let (mut a, da) = match_string_eq_or(symbols, planned, l, s, depth + 1)?;
        let (b, db) = match_string_eq_or(symbols, planned, r, s, depth + 1)?;
        a.extend(b);
        return Some((a, da || db));
    }
    match_string_eq(symbols, planned, e, s).map(|(l, derefs)| (vec![l.clone()], derefs))
}

fn rewrite_string_when_stmts(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    null_cx: &SubjectNullCx<'_>,
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    // Match outer chains top-down first so an inner `else if` is not split into a nested `when`.
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        // 1. COMMON-folded `Stmt::Switch` with String labels (derived from `s.hashCode()`).
        if let Stmt::Switch { subject, cases } = s {
            if cases.iter().any(|c| {
                c.labels
                    .iter()
                    .any(|l| matches!(l, CaseLabel::Lit(Literal::Str(_))))
            }) {
                if let Some(string_ty) = symbols.lookup_type("Ljava/lang/String;") {
                    if let Some((arms, else_)) = switch_cases_to_when_arms(cases, |lbl| match lbl {
                        CaseLabel::Lit(Literal::Str(lit)) => Some(WhenCond::Value(Expr::lit(
                            Literal::Str(lit.clone()),
                            JType::class(string_ty),
                        ))),
                        _ => None,
                    }) {
                        let prov = subject.prov;
                        let subj_expr = null_cx.ensure_non_null(subject.clone(), false);
                        *s = Stmt::Expr(Expr::new(
                            ExprKind::When(Box::new(WhenExpr {
                                subject: Some(WhenSubject {
                                    e: subj_expr,
                                    binding: None,
                                }),
                                arms,
                                else_,
                                origin: WhenOrigin::StringHash,
                                exhaustive: None,
                            })),
                            JType::VOID,
                            prov,
                        ));
                        log.push(("string when", KLog::Rewrite));
                        changed = true;
                        continue;
                    }
                }
            }
        }
        // 2. Kotlinc's single-switch `hashCode()` form (direct or labeled).
        if let Some(when_stmt) = try_fold_string_hash_stmt(symbols, planned, null_cx, s) {
            *s = when_stmt;
            log.push(("string when", KLog::Rewrite));
            changed = true;
            continue;
        }
        // 3. `if (s.equals("a")) ... else if (s.equals("b")) ...` chain.
        if let Some(when_stmt) = try_fold_string_eq_chain(symbols, planned, null_cx, s) {
            *s = when_stmt;
            log.push(("string when", KLog::Rewrite));
            changed = true;
        }
    }
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |=
                rewrite_string_when_stmts(symbols, planned, null_cx, list, fuel, log, depth + 1);
        });
    }
    changed
}

impl Pass for StringWhenPass {
    fn name(&self) -> &'static str {
        "string when"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let symbols = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                let null_cx = SubjectNullCx {
                    program: facts.program,
                    planned: Some(planned),
                    body_locals: &m.body.locals,
                    method_id: Some(m.id),
                };
                changed |= rewrite_string_when_stmts(
                    symbols,
                    planned,
                    &null_cx,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

// ============================================================================
// Row 5: `type when` (`is T` / `areEqual(x, O)` / `null` chains on one subject)
// ============================================================================

#[derive(Clone, PartialEq, Eq)]
enum TypeSubject {
    Local(LocalId),
    This(JType),
}

fn expr_as_type_subject(e: &Expr) -> Option<TypeSubject> {
    match &e.kind {
        ExprKind::Local(l) => Some(TypeSubject::Local(*l)),
        ExprKind::This => Some(TypeSubject::This(e.ty.clone())),
        _ => None,
    }
}

fn expr_matches_type_subject(e: &Expr, subj: &TypeSubject) -> bool {
    match (&e.kind, subj) {
        (ExprKind::Local(l), TypeSubject::Local(s)) => l == s,
        (ExprKind::This, TypeSubject::This(_)) => true,
        _ => false,
    }
}

/// Whether `e` is a valid object singleton for structural `areEqual(x, O)` arms:
/// `ExprKind::ObjectRef(_)` or a static self-typed field of a verified Kotlin `object`.
fn is_are_equal_object_expr(program: &Program<'_>, planned: &KotlinPlanned, e: &Expr) -> bool {
    match &e.kind {
        ExprKind::ObjectRef(_) => true,
        ExprKind::Field { obj: None, field } => {
            let Some(sym) = program.symbols().get_field(*field) else {
                return false;
            };
            if sym.ty != sym.class {
                return false;
            }
            program
                .class_id(sym.class)
                .is_some_and(|cid| planned.program.facts().objects().contains(&cid))
        }
        _ => false,
    }
}

/// Whether `e` is safe to fold from reference-identity (`x === O` / `x !== O`) into a Kotlin
/// `when` value arm (`O -> ...`, which uses `areEqual` / `Object.equals`).
///
/// Only accepts `ExprKind::ObjectRef(_)` or a static `INSTANCE` / self-typed field of a verified
/// non-data `object` that does not override `equals(Object)` — never an arbitrary static field or
/// a `data object` / class with custom `equals`.
fn is_identity_eq_object_expr(program: &Program<'_>, planned: &KotlinPlanned, e: &Expr) -> bool {
    match &e.kind {
        ExprKind::ObjectRef(_) => true,
        ExprKind::Field { obj: None, field } => {
            let symbols = program.symbols();
            let Some(sym) = symbols.get_field(*field) else {
                return false;
            };
            if sym.ty != sym.class {
                return false;
            }
            let Some(cid) = program.class_id(sym.class) else {
                return false;
            };
            if !planned.program.facts().objects().contains(&cid) {
                return false;
            }
            if planned.program.metadata(cid).is_some_and(
                |m| matches!(&m.metadata, KotlinMetadata::Class(k) if k.flags.is_data()),
            ) {
                return false;
            }
            let Some(cls) = program.get_class_by_id(cid) else {
                return false;
            };
            let overrides_equals = cls.methods.iter().any(|m| {
                symbols.get_method(m.id).is_some_and(|ms| {
                    symbols.get_string(ms.name) == Some("equals")
                        && symbols.get_proto(ms.proto).is_some_and(|p| {
                            p.params.len() == 1
                                && p.params
                                    .first()
                                    .copied()
                                    .and_then(|t| type_desc(symbols, t))
                                    == Some("Ljava/lang/Object;")
                                && type_desc(symbols, p.ret) == Some("Z")
                        })
                })
            });
            !overrides_equals
        }
        _ => false,
    }
}

fn match_type_arm_cond(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    e: &Expr,
    subj: &TypeSubject,
    depth: usize,
) -> Option<Vec<WhenCond>> {
    if depth >= MAX_WALK {
        return None;
    }
    if let ExprKind::Binary {
        op: JBinOp::CondOr,
        l,
        r,
    } = &e.kind
    {
        let mut a = match_type_arm_cond(program, planned, l, subj, depth + 1)?;
        let b = match_type_arm_cond(program, planned, r, subj, depth + 1)?;
        a.extend(b);
        return Some(a);
    }
    match &e.kind {
        ExprKind::InstanceOf { e: inner, ty } if expr_matches_type_subject(inner, subj) => {
            Some(vec![WhenCond::Is {
                ty: KType::not_null(ty.clone()),
                negated: false,
            }])
        }
        ExprKind::Binary {
            op: JBinOp::Eq,
            l,
            r,
        } => {
            if expr_matches_type_subject(l, subj) && matches!(r.kind, ExprKind::Lit(Literal::Null))
            {
                return Some(vec![WhenCond::Null]);
            }
            if expr_matches_type_subject(r, subj) && matches!(l.kind, ExprKind::Lit(Literal::Null))
            {
                return Some(vec![WhenCond::Null]);
            }
            if expr_matches_type_subject(l, subj) && is_identity_eq_object_expr(program, planned, r)
            {
                return Some(vec![WhenCond::Value((**r).clone())]);
            }
            if expr_matches_type_subject(r, subj) && is_identity_eq_object_expr(program, planned, l)
            {
                return Some(vec![WhenCond::Value((**l).clone())]);
            }
            None
        }
        ExprKind::StructEq {
            l: a0,
            r: a1,
            negated: false,
        } => {
            if expr_matches_type_subject(a0, subj) && is_are_equal_object_expr(program, planned, a1)
            {
                return Some(vec![WhenCond::Value((**a1).clone())]);
            }
            if expr_matches_type_subject(a1, subj) && is_are_equal_object_expr(program, planned, a0)
            {
                return Some(vec![WhenCond::Value((**a0).clone())]);
            }
            None
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args,
            ..
        } if planned.program.runtime().role_of_method(*m) == Some(RuntimeRole::AreEqual) => {
            if let [a0, a1] = args.as_slice() {
                if expr_matches_type_subject(a0, subj)
                    && is_are_equal_object_expr(program, planned, a1)
                {
                    return Some(vec![WhenCond::Value(a1.clone())]);
                }
                if expr_matches_type_subject(a1, subj)
                    && is_are_equal_object_expr(program, planned, a0)
                {
                    return Some(vec![WhenCond::Value(a0.clone())]);
                }
            }
            None
        }
        _ => None,
    }
}

fn find_type_when_subject(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    mut cond: &Expr,
) -> Option<TypeSubject> {
    for _ in 0..MAX_WALK {
        // Also handle inverted `x !is T`, `!areEqual(x, O)`, or `x !== null` at the head of a chain.
        match &cond.kind {
            ExprKind::Unary {
                op: JUnOp::Not,
                e: inner,
            } => match &inner.kind {
                ExprKind::InstanceOf { e, .. } => return expr_as_type_subject(e),
                ExprKind::StructEq {
                    l: a0,
                    r: a1,
                    negated: false,
                } => {
                    if is_are_equal_object_expr(program, planned, a1) {
                        return expr_as_type_subject(a0);
                    }
                    if is_are_equal_object_expr(program, planned, a0) {
                        return expr_as_type_subject(a1);
                    }
                }
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } if planned.program.runtime().role_of_method(*m)
                    == Some(RuntimeRole::AreEqual) =>
                {
                    if let [a0, a1] = args.as_slice() {
                        if is_are_equal_object_expr(program, planned, a1) {
                            return expr_as_type_subject(a0);
                        }
                        if is_are_equal_object_expr(program, planned, a0) {
                            return expr_as_type_subject(a1);
                        }
                    }
                }
                _ => {}
            },
            ExprKind::InstanceOf { e, .. } => return expr_as_type_subject(e),
            ExprKind::Binary {
                op: JBinOp::Eq | JBinOp::Ne,
                l,
                r,
            } => {
                if matches!(r.kind, ExprKind::Lit(Literal::Null))
                    || is_identity_eq_object_expr(program, planned, r)
                {
                    return expr_as_type_subject(l);
                }
                if matches!(l.kind, ExprKind::Lit(Literal::Null))
                    || is_identity_eq_object_expr(program, planned, l)
                {
                    return expr_as_type_subject(r);
                }
                return None;
            }
            ExprKind::StructEq {
                l: a0,
                r: a1,
                negated: false,
            } => {
                if is_are_equal_object_expr(program, planned, a1) {
                    return expr_as_type_subject(a0);
                }
                if is_are_equal_object_expr(program, planned, a0) {
                    return expr_as_type_subject(a1);
                }
                return None;
            }
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(m),
                args,
                ..
            } if planned.program.runtime().role_of_method(*m) == Some(RuntimeRole::AreEqual) => {
                if let [a0, a1] = args.as_slice() {
                    if is_are_equal_object_expr(program, planned, a1) {
                        return expr_as_type_subject(a0);
                    }
                    if is_are_equal_object_expr(program, planned, a0) {
                        return expr_as_type_subject(a1);
                    }
                }
                return None;
            }
            ExprKind::Binary {
                op: JBinOp::CondOr,
                l,
                ..
            } => {
                cond = l;
                continue;
            }
            _ => return None,
        }
        return None;
    }
    None
}

/// Checks whether `local` is mutated anywhere inside `stmts`.
fn local_written_in(stmts: &[Stmt], local: LocalId) -> bool {
    local_writes_in(stmts, local) > 0
}

/// Matches an inverted type/null/object guard: `x !is T`, `!areEqual(x, O)`, `x !== null`, `x !== O`.
fn match_inverted_type_arm_cond(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    e: &Expr,
    subj: &TypeSubject,
) -> Option<Vec<WhenCond>> {
    match &e.kind {
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => match_type_arm_cond(program, planned, inner, subj, 0),
        ExprKind::Binary {
            op: JBinOp::Ne,
            l,
            r,
        } => {
            if (expr_matches_type_subject(l, subj)
                && matches!(r.kind, ExprKind::Lit(Literal::Null)))
                || (expr_matches_type_subject(r, subj)
                    && matches!(l.kind, ExprKind::Lit(Literal::Null)))
            {
                return Some(vec![WhenCond::Null]);
            }
            if expr_matches_type_subject(l, subj) && is_identity_eq_object_expr(program, planned, r)
            {
                return Some(vec![WhenCond::Value((**r).clone())]);
            }
            if expr_matches_type_subject(r, subj) && is_identity_eq_object_expr(program, planned, l)
            {
                return Some(vec![WhenCond::Value((**l).clone())]);
            }
            None
        }
        _ => None,
    }
}

fn try_fold_type_when(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    body_locals: &[dexrs_ast::LocalDecl],
    stmt: &Stmt,
) -> Option<Stmt> {
    let Stmt::If { cond, .. } = stmt else {
        return None;
    };
    let subj = find_type_when_subject(program, planned, cond)?;
    // Subject must not be mutated anywhere in the chain (§4.6).
    if let TypeSubject::Local(l) = &subj {
        if local_written_in(std::slice::from_ref(stmt), *l) {
            return None;
        }
    }
    let subj_expr = match &subj {
        TypeSubject::Local(l) => {
            let subj_ty = body_locals
                .get(l.index())
                .map_or(JType::Null, |d| d.ty.clone());
            Expr::local(*l, subj_ty)
        }
        TypeSubject::This(ty) => Expr::synth(ExprKind::This, ty.clone()),
    };

    let mut arms: Vec<WhenArm> = Vec::new();
    let mut else_: Option<KBlock> = None;
    let mut has_is_arm = false;
    let mut cur = stmt;
    let mut completed = false;

    for _ in 0..64 {
        let Stmt::If {
            cond,
            then,
            else_: el,
        } = cur
        else {
            return None;
        };
        let (conds, arm_stmts, next_stmts) =
            if let Some(c) = match_type_arm_cond(program, planned, cond, &subj, 0) {
                (c, then.as_slice(), el.as_slice())
            } else if !el.is_empty() {
                let c = match_inverted_type_arm_cond(program, planned, cond, &subj)?;
                (c, el.as_slice(), then.as_slice())
            } else {
                return None;
            };
        if contains_labeled_break(arm_stmts, 0) {
            return None;
        }
        if conds.iter().any(|c| matches!(c, WhenCond::Is { .. })) {
            has_is_arm = true;
        }
        arms.push(WhenArm {
            conds,
            body: KBlock::stmts(arm_stmts.to_vec()),
        });
        if next_stmts.is_empty() {
            completed = true;
            break;
        }
        if let [next @ Stmt::If { .. }] = next_stmts {
            cur = next;
            continue;
        }
        // Kotlinc's sealed-when tail pattern (`ControlKt.eval`):
        // `else { if (!areEqual(e, O.INSTANCE)) { throw NoWhenBranchMatchedException() }; rest... }`
        if let Some(Stmt::If {
            cond: neg_c,
            then: throw_then,
            else_: inner_el,
        }) = next_stmts.first()
        {
            if inner_el.is_empty() {
                if let ExprKind::Unary {
                    op: JUnOp::Not,
                    e: inner_c,
                } = &neg_c.kind
                {
                    if let Some(tail_conds) =
                        match_type_arm_cond(program, planned, inner_c, &subj, 0)
                    {
                        if matches!(throw_then.as_slice(), [Stmt::Throw(_)]) {
                            let rest = next_stmts.get(1..).unwrap_or(&[]);
                            if contains_labeled_break(rest, 0) {
                                return None;
                            }
                            arms.push(WhenArm {
                                conds: tail_conds,
                                body: KBlock::stmts(rest.to_vec()),
                            });
                            else_ = Some(KBlock::stmts(throw_then.clone()));
                            completed = true;
                            break;
                        }
                    }
                }
            }
        }
        if contains_labeled_break(next_stmts, 0) {
            return None;
        }
        else_ = Some(KBlock::stmts(next_stmts.to_vec()));
        completed = true;
        break;
    }

    // Require completion (never truncate >64-arm chains), >= 2 arms, and >= 1 `is T` arm.
    if !completed || arms.len() < 2 || !has_is_arm {
        return None;
    }
    Some(Stmt::Expr(Expr::synth(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: subj_expr,
                binding: None,
            }),
            arms,
            else_,
            origin: WhenOrigin::Chain,
            exhaustive: None,
        })),
        JType::VOID,
    )))
}

fn rewrite_type_when_stmts(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    body_locals: &[dexrs_ast::LocalDecl],
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    // Match outer `if`/`else if` chains top-down first so inner tails stay part of one `when`.
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        if let Some(when_stmt) = try_fold_type_when(program, planned, body_locals, s) {
            *s = when_stmt;
            log.push(("type when", KLog::Rewrite));
            changed = true;
        }
    }
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |=
                rewrite_type_when_stmts(program, planned, body_locals, list, fuel, log, depth + 1);
        });
    }
    changed
}

impl Pass for TypeWhenPass {
    fn name(&self) -> &'static str {
        "type when"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_type_when_stmts(
                    facts.program,
                    planned,
                    &m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

// ============================================================================
// Row 6: `subject-less when` (`if / else if` chain of 3+ arms)
// ============================================================================

fn try_fold_subjectless_when(stmt: &Stmt) -> Option<Stmt> {
    let mut arms: Vec<WhenArm> = Vec::new();
    let mut else_: Option<KBlock> = None;
    let mut cur = stmt;
    let mut completed = false;
    for _ in 0..64 {
        let Stmt::If {
            cond,
            then,
            else_: el,
        } = cur
        else {
            return None;
        };
        if contains_labeled_break(then, 0) {
            return None;
        }
        arms.push(WhenArm {
            conds: vec![WhenCond::Value(unwrap_bool_cond(cond).clone())],
            body: KBlock::stmts(then.clone()),
        });
        if el.is_empty() {
            completed = true;
            break;
        }
        if let [next @ Stmt::If { .. }] = el.as_slice() {
            cur = next;
            continue;
        }
        if contains_labeled_break(el, 0) {
            return None;
        }
        else_ = Some(KBlock::stmts(el.clone()));
        completed = true;
        break;
    }
    if !completed || arms.len() < 3 {
        return None;
    }
    Some(Stmt::Expr(Expr::synth(
        ExprKind::When(Box::new(WhenExpr {
            subject: None,
            arms,
            else_,
            origin: WhenOrigin::Chain,
            exhaustive: None,
        })),
        JType::VOID,
    )))
}

/// Descends into arm bodies of a skipped `if`/`else if` int-when chain without re-checking each
/// nested `else if` link as a separate chain head (avoiding O(L^2) rescans).
fn rewrite_skipped_int_chain_bodies(
    body_locals: &[dexrs_ast::LocalDecl],
    mut stmt: &mut Stmt,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    let mut changed = false;
    for _ in 0..64 {
        if depth >= MAX_WALK || fuel.consume(1).is_err() {
            return changed;
        }
        let Stmt::If { then, else_, .. } = stmt else {
            return changed;
        };
        changed |= rewrite_subjectless_when_stmts(body_locals, then, fuel, log, depth + 1);
        if matches!(else_.as_slice(), [Stmt::If { .. }]) {
            if let Some(next) = else_.first_mut() {
                stmt = next;
                continue;
            }
        } else {
            changed |= rewrite_subjectless_when_stmts(body_locals, else_, fuel, log, depth + 1);
        }
        break;
    }
    changed
}

fn rewrite_subjectless_when_stmts(
    body_locals: &[dexrs_ast::LocalDecl],
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        // Don't swallow an int-comparison chain that `when on Int` handles right after;
        // descend into its arm bodies directly without re-scanning its `else if` suffixes.
        if is_int_when_chain(s, body_locals) {
            changed |= rewrite_skipped_int_chain_bodies(body_locals, s, fuel, log, depth + 1);
            continue;
        }
        if let Some(when_stmt) = try_fold_subjectless_when(s) {
            *s = when_stmt;
            log.push(("subject-less when", KLog::Rewrite));
            changed = true;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_subjectless_when_stmts(body_locals, list, fuel, log, depth + 1);
        });
    }
    changed
}

impl Pass for SubjectlessWhenPass {
    fn name(&self) -> &'static str {
        "subject-less when"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        Self::run_inner(unit, fuel, None)
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        _facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<MethodId>)> {
        let mut methods = Vec::new();
        let changed = Self::run_inner(unit, fuel, Some(&mut methods));
        Some((changed, methods))
    }
}

impl SubjectlessWhenPass {
    fn run_inner(
        unit: &mut UnitAst,
        fuel: &mut Fuel,
        mut tracked: Option<&mut Vec<MethodId>>,
    ) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                let log_before = snapshot_log(tracked.is_some(), &m.kotlin_log);
                let m_changed = rewrite_subjectless_when_stmts(
                    &m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
                if m_changed {
                    changed = true;
                }
                if let Some(t) = tracked.as_deref_mut() {
                    if m_changed || log_changed(log_before.as_deref(), &m.kotlin_log) {
                        t.push(m.id);
                    }
                }
            }
        }
        changed
    }
}

// ============================================================================
// Row 7: `when on Int` (`int` switches & kotlinc comparison chains on one local)
// ============================================================================

fn is_integral_or_char_prim(ty: &JType) -> bool {
    matches!(
        ty,
        JType::Prim(Prim::Byte | Prim::Short | Prim::Char | Prim::Int | Prim::Long)
    )
}

/// Subject types valid for `when (x) { k -> .. in a..b -> .. }` chains in Kotlin (`Int`, `Long`,
/// `Char`; `Byte`/`Short` lack matching literal/range forms without explicit casts).
fn is_when_chain_prim(ty: &JType) -> bool {
    matches!(ty, JType::Prim(Prim::Char | Prim::Int | Prim::Long))
}

/// Unwraps a trivial boolean conditional `c ? true : false` -> `c` (iteratively, depth-bounded).
fn unwrap_bool_cond(mut e: &Expr) -> &Expr {
    for _ in 0..MAX_WALK {
        if let ExprKind::Cond { c, t, e: f } = &e.kind {
            if matches!(t.kind, ExprKind::Lit(Literal::Bool(true)))
                && matches!(f.kind, ExprKind::Lit(Literal::Bool(false)))
            {
                e = c;
                continue;
            }
        }
        break;
    }
    e
}

/// Coerces an equality constant literal to match `subj_ty` (`Int`, `Long`, or `Char`).
fn typed_eq_literal(e: &Expr, subj_ty: &JType) -> Option<Literal> {
    match (subj_ty, &e.kind) {
        (JType::Prim(Prim::Int), ExprKind::Lit(Literal::Int(k))) => Some(Literal::Int(*k)),
        (JType::Prim(Prim::Long), ExprKind::Lit(Literal::Long(k))) => Some(Literal::Long(*k)),
        (JType::Prim(Prim::Char), ExprKind::Lit(Literal::Char(c))) => Some(Literal::Char(*c)),
        (JType::Prim(Prim::Char), ExprKind::Lit(Literal::Int(k))) => {
            u16::try_from(*k).ok().map(Literal::Char)
        }
        _ => None,
    }
}

fn match_local_typed_eq_or(
    e: &Expr,
    local: LocalId,
    subj_ty: &JType,
    depth: usize,
) -> Option<Vec<Literal>> {
    if depth >= MAX_WALK {
        return None;
    }
    match &e.kind {
        ExprKind::Binary {
            op: JBinOp::CondOr,
            l,
            r,
        } => {
            let mut a = match_local_typed_eq_or(l, local, subj_ty, depth + 1)?;
            let b = match_local_typed_eq_or(r, local, subj_ty, depth + 1)?;
            a.extend(b);
            Some(a)
        }
        ExprKind::Binary {
            op: JBinOp::Eq,
            l,
            r,
        } => {
            if walk::as_local(l) == Some(local) {
                return typed_eq_literal(r, subj_ty).map(|lit| vec![lit]);
            }
            if walk::as_local(r) == Some(local) {
                return typed_eq_literal(l, subj_ty).map(|lit| vec![lit]);
            }
            None
        }
        _ => None,
    }
}

fn match_local_typed_ne_and(
    e: &Expr,
    local: LocalId,
    subj_ty: &JType,
    depth: usize,
) -> Option<Vec<Literal>> {
    if depth >= MAX_WALK {
        return None;
    }
    match &e.kind {
        ExprKind::Binary {
            op: JBinOp::CondAnd,
            l,
            r,
        } => {
            let mut a = match_local_typed_ne_and(l, local, subj_ty, depth + 1)?;
            let b = match_local_typed_ne_and(r, local, subj_ty, depth + 1)?;
            a.extend(b);
            Some(a)
        }
        ExprKind::Binary {
            op: JBinOp::Ne,
            l,
            r,
        } => {
            if walk::as_local(l) == Some(local) {
                return typed_eq_literal(r, subj_ty).map(|lit| vec![lit]);
            }
            if walk::as_local(r) == Some(local) {
                return typed_eq_literal(l, subj_ty).map(|lit| vec![lit]);
            }
            None
        }
        _ => None,
    }
}

/// Matches a range check on `local`: `a <= x && x <= b` (`Closed`), `a <= x && x < b` (`Until`),
/// or already-rewritten `x in a..b` / `x in a..<b`, requiring every bound's type to match `subj_ty`.
fn match_int_range_cond(e: &Expr, local: LocalId, subj_ty: &JType) -> Option<WhenCond> {
    let e = unwrap_bool_cond(e);
    if let ExprKind::In {
        e: x,
        range,
        negated: false,
    } = &e.kind
    {
        if walk::as_local(x) == Some(local) && range.ty == *subj_ty {
            let bounds_ok = match &range.kind {
                ExprKind::Range { from, to, .. } => from.ty == *subj_ty && to.ty == *subj_ty,
                _ => true,
            };
            if bounds_ok {
                return Some(WhenCond::In {
                    range: (**range).clone(),
                    negated: false,
                });
            }
        }
    }
    let ExprKind::Binary {
        op: JBinOp::CondAnd,
        l,
        r,
    } = &e.kind
    else {
        return None;
    };
    let (low, high_kind, high) = match (extract_lower(l, local), extract_upper(r, local)) {
        (Some(lo), Some((k, hi))) => (lo, k, hi),
        _ => match (extract_upper(l, local), extract_lower(r, local)) {
            (Some((k, hi)), Some(lo)) => (lo, k, hi),
            _ => return None,
        },
    };
    if low.ty != *subj_ty || high.ty != *subj_ty {
        return None;
    }
    Some(WhenCond::In {
        range: Expr::synth(
            ExprKind::Range {
                from: Box::new(low),
                to: Box::new(high),
                kind: high_kind,
                step: None,
            },
            subj_ty.clone(),
        ),
        negated: false,
    })
}

fn is_pure_int_bound(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Lit(Literal::Int(_) | Literal::Long(_) | Literal::Char(_))
    )
}

fn extract_lower(e: &Expr, local: LocalId) -> Option<Expr> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    match op {
        JBinOp::Ge if walk::as_local(l) == Some(local) && is_pure_int_bound(r) => {
            Some((**r).clone())
        }
        JBinOp::Le if walk::as_local(r) == Some(local) && is_pure_int_bound(l) => {
            Some((**l).clone())
        }
        _ => None,
    }
}

fn extract_upper(e: &Expr, local: LocalId) -> Option<(RangeKind, Expr)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    match op {
        JBinOp::Le if walk::as_local(l) == Some(local) && is_pure_int_bound(r) => {
            Some((RangeKind::Closed, (**r).clone()))
        }
        JBinOp::Ge if walk::as_local(r) == Some(local) && is_pure_int_bound(l) => {
            Some((RangeKind::Closed, (**l).clone()))
        }
        JBinOp::Lt if walk::as_local(l) == Some(local) && is_pure_int_bound(r) => {
            Some((RangeKind::Until, (**r).clone()))
        }
        JBinOp::Gt if walk::as_local(r) == Some(local) && is_pure_int_bound(l) => {
            Some((RangeKind::Until, (**l).clone()))
        }
        _ => None,
    }
}

fn find_int_chain_subject(mut cond: &Expr) -> Option<LocalId> {
    for _ in 0..MAX_WALK {
        cond = unwrap_bool_cond(cond);
        match &cond.kind {
            ExprKind::In {
                e: x,
                negated: false,
                ..
            } if is_when_chain_prim(&x.ty) => return walk::as_local(x),
            ExprKind::Binary {
                op: JBinOp::CondOr | JBinOp::CondAnd,
                l,
                ..
            } => {
                cond = l;
            }
            ExprKind::Binary {
                op: JBinOp::Eq | JBinOp::Ne | JBinOp::Lt | JBinOp::Le | JBinOp::Gt | JBinOp::Ge,
                l,
                r,
            } => {
                if is_pure_int_bound(r) && is_when_chain_prim(&l.ty) {
                    return walk::as_local(l);
                }
                if is_pure_int_bound(l) && is_when_chain_prim(&r.ty) {
                    return walk::as_local(r);
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}

fn match_int_when_arm_cond(
    e: &Expr,
    local: LocalId,
    subj_ty: &JType,
    depth: usize,
) -> Option<Vec<WhenCond>> {
    if depth >= MAX_WALK {
        return None;
    }
    let e = unwrap_bool_cond(e);
    if let Some(lits) = match_local_typed_eq_or(e, local, subj_ty, 0) {
        return Some(
            lits.into_iter()
                .map(|lit| WhenCond::Value(Expr::lit(lit, subj_ty.clone())))
                .collect(),
        );
    }
    if let Some(r) = match_int_range_cond(e, local, subj_ty) {
        return Some(vec![r]);
    }
    if let ExprKind::Binary {
        op: JBinOp::CondOr,
        l,
        r,
    } = &e.kind
    {
        let mut a = match_int_when_arm_cond(l, local, subj_ty, depth + 1)?;
        let b = match_int_when_arm_cond(r, local, subj_ty, depth + 1)?;
        a.extend(b);
        return Some(a);
    }
    None
}

/// Non-allocating read-only predicate checking whether `stmt` is an `Int`/`Long`/`Char` comparison
/// chain that `WhenOnIntPass` will fold (used by `SubjectlessWhenPass` to avoid swallowing it).
fn is_int_when_chain(stmt: &Stmt, body_locals: &[dexrs_ast::LocalDecl]) -> bool {
    let Stmt::If { cond, .. } = stmt else {
        return false;
    };
    let Some(subj) = find_int_chain_subject(cond) else {
        return false;
    };
    if local_written_in(std::slice::from_ref(stmt), subj) {
        return false;
    }
    let subj_ty = body_locals
        .get(subj.index())
        .map_or(JType::INT, |d| d.ty.clone());
    if !is_when_chain_prim(&subj_ty) {
        return false;
    }
    let mut arm_count = 0usize;
    let mut has_range_or_multi = false;
    let mut cur = stmt;
    let mut completed = false;
    for _ in 0..64 {
        let Stmt::If {
            cond,
            then,
            else_: el,
        } = cur
        else {
            return false;
        };
        if let Some(conds) = match_int_when_arm_cond(cond, subj, &subj_ty, 0) {
            if contains_labeled_break(then, 0) {
                return false;
            }
            if conds.len() > 1 || conds.iter().any(|c| matches!(c, WhenCond::In { .. })) {
                has_range_or_multi = true;
            }
            arm_count += 1;
            if el.is_empty() {
                completed = true;
                break;
            }
            if let [next @ Stmt::If { .. }] = el.as_slice() {
                cur = next;
                continue;
            }
            if contains_labeled_break(el, 0) {
                return false;
            }
            completed = true;
            break;
        }
        if let Some(lits) = match_local_typed_ne_and(cond, subj, &subj_ty, 0) {
            if el.is_empty() || contains_labeled_break(el, 0) {
                return false;
            }
            if lits.len() > 1 {
                has_range_or_multi = true;
            }
            arm_count += 1;
            if let [next @ Stmt::If { .. }] = then.as_slice() {
                cur = next;
                continue;
            }
            if contains_labeled_break(then, 0) {
                return false;
            }
            completed = true;
            break;
        }
        return false;
    }
    completed && arm_count >= 2 && (arm_count >= 3 || has_range_or_multi)
}

fn try_fold_int_when_chain(stmt: &Stmt, body_locals: &[dexrs_ast::LocalDecl]) -> Option<Stmt> {
    let Stmt::If { cond, .. } = stmt else {
        return None;
    };
    let subj = find_int_chain_subject(cond)?;
    if local_written_in(std::slice::from_ref(stmt), subj) {
        return None;
    }
    let subj_ty = body_locals
        .get(subj.index())
        .map_or(JType::INT, |d| d.ty.clone());
    if !is_when_chain_prim(&subj_ty) {
        return None;
    }

    let mut arms: Vec<WhenArm> = Vec::new();
    let mut else_: Option<KBlock> = None;
    let mut has_range_or_multi = false;
    let mut cur = stmt;
    let mut completed = false;

    for _ in 0..64 {
        let Stmt::If {
            cond,
            then,
            else_: el,
        } = cur
        else {
            return None;
        };
        if let Some(conds) = match_int_when_arm_cond(cond, subj, &subj_ty, 0) {
            if contains_labeled_break(then, 0) {
                return None;
            }
            if conds.len() > 1 || conds.iter().any(|c| matches!(c, WhenCond::In { .. })) {
                has_range_or_multi = true;
            }
            arms.push(WhenArm {
                conds,
                body: KBlock::stmts(then.clone()),
            });
            if el.is_empty() {
                completed = true;
                break;
            }
            if let [next @ Stmt::If { .. }] = el.as_slice() {
                cur = next;
                continue;
            }
            if contains_labeled_break(el, 0) {
                return None;
            }
            else_ = Some(KBlock::stmts(el.clone()));
            completed = true;
            break;
        }
        // Inverted `if (x != 0) { ... } else { ... }` (as in `ControlKt.classify`).
        if let Some(lits) = match_local_typed_ne_and(cond, subj, &subj_ty, 0) {
            if el.is_empty() || contains_labeled_break(el, 0) {
                return None;
            }
            if lits.len() > 1 {
                has_range_or_multi = true;
            }
            let conds = lits
                .into_iter()
                .map(|lit| WhenCond::Value(Expr::lit(lit, subj_ty.clone())))
                .collect();
            arms.push(WhenArm {
                conds,
                body: KBlock::stmts(el.clone()),
            });
            if let [next @ Stmt::If { .. }] = then.as_slice() {
                cur = next;
                continue;
            }
            if contains_labeled_break(then, 0) {
                return None;
            }
            else_ = Some(KBlock::stmts(then.clone()));
            completed = true;
            break;
        }
        return None;
    }

    // Require completion (never truncate >64-arm chains) and >= 3 arms (or >= 2 with range/multi).
    if !completed || arms.len() < 2 || (arms.len() < 3 && !has_range_or_multi) {
        return None;
    }
    Some(Stmt::Expr(Expr::synth(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: Expr::local(subj, subj_ty),
                binding: None,
            }),
            arms,
            else_,
            origin: WhenOrigin::Chain,
            exhaustive: None,
        })),
        JType::VOID,
    )))
}

fn rewrite_int_when_stmts(
    body_locals: &[dexrs_ast::LocalDecl],
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    // Match outer `if`/`else if` chains and switches top-down first.
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        // 1. Plain integer/char `Stmt::Switch` without fallthrough or nested break.
        if let Stmt::Switch { subject, cases } = s {
            if is_integral_or_char_prim(&subject.ty)
                && cases
                    .iter()
                    .all(|c| c.labels.iter().all(|l| matches!(l, CaseLabel::Lit(_))))
            {
                let subj_is_char = subject.ty == JType::CHAR;
                let widen_to_int = matches!(
                    subject.ty,
                    JType::Prim(Prim::Byte | Prim::Short | Prim::Char)
                ) && cases.iter().any(|c| {
                    c.labels
                        .iter()
                        .any(|l| matches!(l, CaseLabel::Lit(Literal::Int(_))))
                }) && !subj_is_char;
                let arms_res = switch_cases_to_when_arms(cases, |lbl| match lbl {
                    CaseLabel::Lit(Literal::Int(k)) if subj_is_char => u16::try_from(*k)
                        .ok()
                        .map(|u| WhenCond::Value(Expr::lit(Literal::Char(u), JType::CHAR))),
                    CaseLabel::Lit(Literal::Int(k)) => {
                        Some(WhenCond::Value(Expr::lit(Literal::Int(*k), JType::INT)))
                    }
                    CaseLabel::Lit(Literal::Char(c)) => {
                        Some(WhenCond::Value(Expr::lit(Literal::Char(*c), JType::CHAR)))
                    }
                    CaseLabel::Lit(Literal::Byte(b)) => Some(WhenCond::Value(Expr::lit(
                        Literal::Int(i32::from(*b)),
                        JType::INT,
                    ))),
                    CaseLabel::Lit(Literal::Short(v)) => Some(WhenCond::Value(Expr::lit(
                        Literal::Int(i32::from(*v)),
                        JType::INT,
                    ))),
                    _ => None,
                });
                if let Some((arms, else_)) = arms_res {
                    let prov = subject.prov;
                    let subj_expr = if widen_to_int {
                        Expr::synth(
                            ExprKind::Cast {
                                ty: JType::INT,
                                e: Box::new(subject.clone()),
                            },
                            JType::INT,
                        )
                    } else {
                        subject.clone()
                    };
                    *s = Stmt::Expr(Expr::new(
                        ExprKind::When(Box::new(WhenExpr {
                            subject: Some(WhenSubject {
                                e: subj_expr,
                                binding: None,
                            }),
                            arms,
                            else_,
                            origin: WhenOrigin::IntSwitch,
                            exhaustive: None,
                        })),
                        JType::VOID,
                        prov,
                    ));
                    log.push(("when on Int", KLog::Rewrite));
                    changed = true;
                    continue;
                }
            }
        }
        // 2. Integer comparison chain (`ControlKt.classify`).
        if let Some(when_stmt) = try_fold_int_when_chain(s, body_locals) {
            *s = when_stmt;
            log.push(("when on Int", KLog::Rewrite));
            changed = true;
        }
    }
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_int_when_stmts(body_locals, list, fuel, log, depth + 1);
        });
    }
    changed
}

impl Pass for WhenOnIntPass {
    fn name(&self) -> &'static str {
        "when on Int"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_int_when_stmts(
                    &m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_hash_matches_jvm_string_hash_code() {
        assert_eq!(java_hash(JString::from("red").units()), 112_785);
        assert_eq!(java_hash(JString::from("blue").units()), 3_027_034);
        assert_eq!(java_hash(JString::from("azure").units()), 93_332_111);
        assert_eq!(java_hash(JString::from("green").units()), 98_619_139);
    }

    #[test]
    fn unwrap_bool_cond_strips_true_false_ternary() {
        let inner = Expr::local(LocalId(0), JType::BOOLEAN);
        let wrapped = Expr::synth(
            ExprKind::Cond {
                c: Box::new(inner.clone()),
                t: Box::new(Expr::lit(Literal::Bool(true), JType::BOOLEAN)),
                e: Box::new(Expr::lit(Literal::Bool(false), JType::BOOLEAN)),
            },
            JType::BOOLEAN,
        );
        assert_eq!(unwrap_bool_cond(&wrapped), &inner);
    }
}
