//! `docs/KOTLIN.md` §4.7, String templates: `template` (`String` `+` chains -> `"..${e}.."`)
//! and `stringPlus` (`Intrinsics.stringPlus(a, b)` -> `a + b`).

use std::collections::BTreeMap;

use dexrs_ast::{
    ClassAst, ConcatMode, Expr, ExprKind, JBinOp, JString, JType, KArg, KBlock, KCall, KInit, KLog,
    LambdaBody, Literal, LocalDecl, LocalId, LocalRole, MemberAst, Stmt, TemplatePart, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{CodeUnit, Prim, Program, TypeId};

use crate::pass::exprs::{stmt_for_each_child_list_mut, stmt_for_each_expr_mut};
use crate::pass::{KotlinRow, RowScope};
use crate::plan::languages::classify_ir_concat_chains;
use crate::plan::{KotlinPlanned, RuntimeRole};

/// `template`: rewrites `String` `+` chains (produced by `COMMON`'s string-concat row) into
/// Kotlin string templates `"text${expr}text"` (`docs/KOTLIN.md` §4.7).
struct TemplatePass;

/// `stringPlus`: rewrites `Intrinsics.stringPlus(a, b)` into `a + b` (`docs/KOTLIN.md` §4.7).
struct StringPlusPass;

static TEMPLATE: TemplatePass = TemplatePass;
static STRING_PLUS: StringPlusPass = StringPlusPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.7's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&TEMPLATE, RowScope::Body, "4.7"),
    KotlinRow::late(&STRING_PLUS, RowScope::Body, "4.7"),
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

fn is_string_jtype(ty: &JType, string_ty: TypeId) -> bool {
    matches!(ty, JType::Class { ty: t, .. } if *t == string_ty)
}

fn is_str_add(e: &Expr, string_ty: TypeId) -> bool {
    matches!(
        e.kind,
        ExprKind::Binary {
            op: JBinOp::Add,
            ..
        }
    ) && is_string_jtype(&e.ty, string_ty)
}

fn is_char_array(ty: &JType) -> bool {
    matches!(ty, JType::Array(elem) if **elem == JType::CHAR)
}

/// Whether `ty` is a type whose `toString()` is immutable/pure (primitives, boxed primitives,
/// `String`, `null`), so evaluating it before vs after a later effectful operand produces the
/// exact same text in both `Indy` and `Inline` concat modes.
fn has_immutable_to_string(program: &Program<'_>, ty: &JType) -> bool {
    match ty {
        JType::Prim(_) | JType::Null => true,
        JType::Class { ty: tid, .. } => matches!(
            program.symbols().type_desc(*tid),
            "Ljava/lang/String;"
                | "Ljava/lang/Boolean;"
                | "Ljava/lang/Byte;"
                | "Ljava/lang/Short;"
                | "Ljava/lang/Character;"
                | "Ljava/lang/Integer;"
                | "Ljava/lang/Long;"
                | "Ljava/lang/Float;"
                | "Ljava/lang/Double;"
        ),
        _ => false,
    }
}

/// Conservatively checks whether evaluating `e` may have observable side effects (calls,
/// mutations, allocations, control expressions).
fn expr_may_have_effects(e: &Expr, depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::OuterThis(_)
        | ExprKind::OuterSuper(_)
        | ExprKind::ClassLit(_)
        | ExprKind::ObjectRef(_)
        | ExprKind::CoroutineContext
        | ExprKind::Lambda { .. }
        | ExprKind::KLambda(_)
        | ExprKind::MethodRef { .. }
        | ExprKind::CallableRef { .. } => false,
        ExprKind::Call { .. }
        | ExprKind::KCall(_)
        | ExprKind::ExternCall { .. }
        | ExprKind::SynthCall { .. }
        | ExprKind::New { .. }
        | ExprKind::KNew(_)
        | ExprKind::StructEq { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Run(_)
        | ExprKind::Remember { .. }
        | ExprKind::TryExpr { .. }
        | ExprKind::When(_)
        | ExprKind::IfExpr { .. }
        | ExprKind::Elvis { .. }
        | ExprKind::CallSite { .. } => true,
        ExprKind::Unary { op, e: inner } => {
            op.is_increment() || expr_may_have_effects(inner, depth + 1)
        }
        _ => {
            let mut eff = false;
            e.for_each_child(|c| {
                if !eff && expr_may_have_effects(c, depth + 1) {
                    eff = true;
                }
            });
            eff
        }
    }
}

/// Checks whether `e` (which may be a `String` `+` subtree or `StringTemplate`) contains any
/// operand with potentially mutable `toString()`.
fn subtree_has_mutable_to_string(
    program: &Program<'_>,
    string_ty: TypeId,
    e: &Expr,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    if is_str_add(e, string_ty) {
        if let ExprKind::Binary { l, r, .. } = &e.kind {
            return subtree_has_mutable_to_string(program, string_ty, l, depth + 1)
                || subtree_has_mutable_to_string(program, string_ty, r, depth + 1);
        }
    }
    if let ExprKind::StringTemplate(parts) = &e.kind {
        return parts.iter().any(|p| match p {
            TemplatePart::Text(_) => false,
            TemplatePart::Expr(x) => !has_immutable_to_string(program, &x.ty),
        });
    }
    !has_immutable_to_string(program, &e.ty)
}

/// Flattens a `String` `+` tree in left-to-right evaluation order without flattening across a
/// separate nested concat subtree whose mutable `toString()` precedes a later effectful operand.
fn flatten_str_add(
    program: &Program<'_>,
    e: Expr,
    string_ty: TypeId,
    outer_prov: Option<dexrs_ast::Provenance>,
    later_has_effects: bool,
    out: &mut Vec<Expr>,
    depth: usize,
) {
    if depth < MAX_WALK && is_str_add(&e, string_ty) {
        let e_prov = e.prov;
        if let ExprKind::Binary { l, r, .. } = e.kind {
            let r_has_effects = later_has_effects || expr_may_have_effects(&r, 0);
            // A distinct nested chain on the left (different provenance, or paired with a
            // right-hand `String` `+` subtree rather than a flat left-associative chain) must not
            // be flattened if it holds a mutable-`toString` operand before a later effectful one.
            let l_is_separate = is_str_add(&l, string_ty)
                && ((l.prov.is_some() && l.prov != outer_prov && l.prov != e_prov)
                    || is_str_add(&r, string_ty));
            if l_is_separate
                && r_has_effects
                && subtree_has_mutable_to_string(program, string_ty, &l, 0)
            {
                out.push(*l);
            } else {
                flatten_str_add(
                    program,
                    *l,
                    string_ty,
                    outer_prov,
                    r_has_effects,
                    out,
                    depth + 1,
                );
            }
            // A right-hand `String` `+` subtree is always a separate nested chain (since COMMON
            // builds left-associative trees); do not flatten it if it holds a mutable-`toString`
            // operand before a later effectful sibling.
            if is_str_add(&r, string_ty)
                && later_has_effects
                && subtree_has_mutable_to_string(program, string_ty, &r, 0)
            {
                out.push(*r);
            } else {
                flatten_str_add(
                    program,
                    *r,
                    string_ty,
                    outer_prov,
                    later_has_effects,
                    out,
                    depth + 1,
                );
            }
            return;
        }
    }
    out.push(e);
}

fn flush_pending_text(parts: &mut Vec<TemplatePart>, pending: &mut Vec<u16>) {
    if !pending.is_empty() {
        parts.push(TemplatePart::Text(JString::from_utf16(std::mem::take(
            pending,
        ))));
    }
}

enum ConcatRefusal {
    /// Keep as `Binary(Add)` (e.g. `char[]` operand or non-String leftmost).
    KeepAdd(&'static str),
    /// Mode-dependent concat whose mode disagrees with `unit_mode` or cannot be verified:
    /// rebuild as an explicit `StringBuilder().append(..).toString()` chain per §4.7.
    ExplicitBuilder {
        reason: &'static str,
        actual_mode: Option<ConcatMode>,
    },
}

struct TemplateCx<'a> {
    program: &'a Program<'a>,
    string_ty: TypeId,
    sb_ty: Option<TypeId>,
    unit_mode: ConcatMode,
    chain_modes: Option<&'a BTreeMap<CodeUnit, ConcatMode>>,
    body_locals: Option<&'a mut Vec<LocalDecl>>,
    fuel: &'a mut Fuel,
    log: &'a mut Vec<(&'static str, KLog)>,
    changed: bool,
}

impl TemplateCx<'_> {
    fn rewrite_stmts(&mut self, stmts: &mut [Stmt], depth: usize) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        for s in stmts {
            if self.fuel.consume(1).is_err() {
                return;
            }
            stmt_for_each_expr_mut(s, |e| self.rewrite_expr(e, depth + 1));
            stmt_for_each_child_list_mut(s, &mut |list| self.rewrite_stmts(list, depth + 1));
        }
    }

    fn rewrite_block(&mut self, block: &mut KBlock, depth: usize) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        self.rewrite_stmts(&mut block.stmts, depth + 1);
        if let Some(v) = &mut block.value {
            self.rewrite_expr(v, depth + 1);
        }
    }

    fn rewrite_expr(&mut self, e: &mut Expr, depth: usize) {
        if depth >= MAX_WALK || self.fuel.consume(1).is_err() {
            return;
        }
        if is_str_add(e, self.string_ty) {
            self.try_fold_concat(e, depth);
            return;
        }
        e.for_each_child_mut(|c| self.rewrite_expr(c, depth + 1));
        e.for_each_block_mut(|b| self.rewrite_block(b, depth + 1));
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &mut e.kind
        {
            self.rewrite_stmts(stmts, depth + 1);
        }
    }

    fn try_fold_concat(&mut self, e: &mut Expr, depth: usize) {
        // First flatten and rewrite nested concats without losing `e`.
        let prov = e.prov;
        let ty = e.ty.clone();
        let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
        let mut operands = Vec::new();
        flatten_str_add(
            self.program,
            owned,
            self.string_ty,
            prov,
            false,
            &mut operands,
            0,
        );

        // Rewrite nested concats inside every operand first.
        for op in &mut operands {
            self.rewrite_expr(op, depth + 1);
        }

        // Check preconditions (§4.7).
        if let Some(refusal) = self.check_concat_preconditions(&operands, prov) {
            match refusal {
                ConcatRefusal::KeepAdd(reason) => {
                    *e = rebuild_add_chain(operands, ty, prov);
                    self.log.push(("template", KLog::Refused(reason.into())));
                }
                ConcatRefusal::ExplicitBuilder {
                    reason,
                    actual_mode,
                } => {
                    let locals = self.body_locals.as_deref_mut();
                    if let Some(sb_expr) = build_explicit_string_builder_chain(
                        self.program,
                        self.string_ty,
                        self.sb_ty,
                        operands.clone(),
                        ty.clone(),
                        prov,
                        actual_mode,
                        locals,
                    ) {
                        *e = sb_expr;
                        self.changed = true;
                    } else {
                        *e = rebuild_add_chain(operands, ty, prov);
                    }
                    self.log.push(("template", KLog::Refused(reason.into())));
                }
            }
            return;
        }

        // Precompute suffix `has_effects` so we never flatten a nested `StringTemplate` holding a
        // mutable-`toString` operand across a later effectful sibling operand.
        let mut suffix_effects = vec![false; operands.len() + 1];
        let mut seen_eff = false;
        for (op, slot) in operands
            .iter()
            .rev()
            .zip(suffix_effects.iter_mut().rev().skip(1))
        {
            seen_eff |= expr_may_have_effects(op, 0);
            *slot = seen_eff;
        }

        // Build flattened `TemplatePart` list using one reusable UTF-16 buffer (O(N) total).
        let mut parts: Vec<TemplatePart> = Vec::with_capacity(operands.len());
        let mut pending_text: Vec<u16> = Vec::new();
        for (idx, op) in operands.into_iter().enumerate() {
            let later_effects = suffix_effects.get(idx + 1).copied().unwrap_or(false);
            match op.kind {
                ExprKind::Lit(Literal::Str(s)) => {
                    pending_text.extend_from_slice(s.units());
                }
                ExprKind::Lit(Literal::Char(c)) => {
                    pending_text.push(c);
                }
                ExprKind::StringTemplate(sub) => {
                    let unsafe_to_flatten = later_effects
                        && sub.iter().any(|p| match p {
                            TemplatePart::Text(_) => false,
                            TemplatePart::Expr(x) => !has_immutable_to_string(self.program, &x.ty),
                        });
                    if unsafe_to_flatten {
                        flush_pending_text(&mut parts, &mut pending_text);
                        parts.push(TemplatePart::Expr(Expr::new(
                            ExprKind::StringTemplate(sub),
                            op.ty,
                            op.prov,
                        )));
                    } else {
                        for p in sub {
                            match p {
                                TemplatePart::Text(s) => pending_text.extend_from_slice(s.units()),
                                TemplatePart::Expr(x) => {
                                    flush_pending_text(&mut parts, &mut pending_text);
                                    parts.push(TemplatePart::Expr(x));
                                }
                            }
                        }
                    }
                }
                ExprKind::Cast {
                    ty: JType::Prim(Prim::Int),
                    e: inner,
                } if matches!(inner.ty, JType::Prim(Prim::Byte | Prim::Short)) => {
                    // §4.7: Byte/Short appended with append(I) needs no `.toInt()` conversion.
                    flush_pending_text(&mut parts, &mut pending_text);
                    parts.push(TemplatePart::Expr(*inner));
                }
                _ => {
                    flush_pending_text(&mut parts, &mut pending_text);
                    parts.push(TemplatePart::Expr(op));
                }
            }
        }
        flush_pending_text(&mut parts, &mut pending_text);
        if parts.is_empty() {
            parts.push(TemplatePart::Text(JString::from("")));
        }
        *e = Expr::new(ExprKind::StringTemplate(parts), ty, prov);
        self.log.push(("template", KLog::Rewrite));
        self.changed = true;
    }

    fn check_concat_preconditions(
        &self,
        operands: &[Expr],
        prov: Option<dexrs_ast::Provenance>,
    ) -> Option<ConcatRefusal> {
        let first = operands.first()?;
        if !is_string_jtype(&first.ty, self.string_ty)
            && !matches!(first.kind, ExprKind::Lit(Literal::Str(_)))
        {
            return Some(ConcatRefusal::KeepAdd("leftmost operand is not String"));
        }
        if operands.iter().any(|op| is_char_array(&op.ty)) {
            return Some(ConcatRefusal::KeepAdd("char[] operand"));
        }
        // Check mode compatibility only when the chain is mode-dependent: an operand with
        // potentially mutable `toString()` precedes an operand with side effects.
        let mut saw_mutable_to_string = false;
        let mut mode_dependent = false;
        for op in operands {
            if saw_mutable_to_string && expr_may_have_effects(op, 0) {
                mode_dependent = true;
                break;
            }
            if !has_immutable_to_string(self.program, &op.ty) {
                saw_mutable_to_string = true;
            }
        }
        if mode_dependent {
            let confirmed = prov
                .and_then(|p| self.chain_modes.and_then(|modes| modes.get(&p.at)))
                .copied();
            match confirmed {
                Some(ir_mode) if ir_mode == self.unit_mode => {}
                Some(ir_mode) => {
                    return Some(ConcatRefusal::ExplicitBuilder {
                        reason: "concat mode mismatch",
                        actual_mode: Some(ir_mode),
                    });
                }
                None => {
                    return Some(ConcatRefusal::ExplicitBuilder {
                        reason: "concat mode mismatch",
                        actual_mode: None,
                    });
                }
            }
        }
        None
    }
}

/// Builds an explicit `StringBuilder().append(..).toString()` `ExprKind::KCall` chain so that
/// `COMMON`'s string-concat pass will not re-fold it into `+` and kotlinc preserves exact
/// evaluation order regardless of the unit's concat mode (§4.7).
///
/// When `actual_mode == Some(ConcatMode::Indy)` (an Indy chain inside an Inline unit) and
/// `body_locals` is available, non-literal operands are hoisted into `val` temporaries inside a
/// `run { ... }` block before `StringBuilder().append(..)`, so all operands are evaluated before
/// any `toString()` runs.
#[allow(
    clippy::too_many_arguments,
    reason = "constructs explicit StringBuilder KCall chain from concat operands and mode"
)]
fn build_explicit_string_builder_chain(
    program: &Program<'_>,
    string_ty: TypeId,
    sb_ty: Option<TypeId>,
    operands: Vec<Expr>,
    res_ty: JType,
    prov: Option<dexrs_ast::Provenance>,
    actual_mode: Option<ConcatMode>,
    body_locals: Option<&mut Vec<LocalDecl>>,
) -> Option<Expr> {
    let sb_ty = sb_ty?;
    let symbols = program.symbols();
    let init_proto = symbols.lookup_proto_desc("()V")?;
    let init_m = symbols.lookup_method(sb_ty, "<init>", init_proto)?;
    let to_string_proto = symbols.lookup_proto_desc("()Ljava/lang/String;")?;
    let to_string_m = symbols.lookup_method(sb_ty, "toString", to_string_proto)?;
    let sb_jty = JType::class(sb_ty);

    let mut hoist_stmts: Vec<Stmt> = Vec::new();
    let eval_operands: Vec<Expr> = if actual_mode == Some(ConcatMode::Indy) {
        if let Some(locals) = body_locals {
            let mut out = Vec::with_capacity(operands.len());
            for op in operands {
                if matches!(op.kind, ExprKind::Lit(_)) {
                    out.push(op);
                } else if let Some(lid) = LocalId::from_index(locals.len()) {
                    let op_ty = op.ty.clone();
                    locals.push(LocalDecl {
                        name_hint: None,
                        ty: op_ty.clone(),
                        values: Vec::new(),
                        is_final: true,
                        role: LocalRole::Var,
                        origin: None,
                        kotlin: None,
                    });
                    hoist_stmts.push(Stmt::Declare {
                        local: lid,
                        init: Some(op),
                    });
                    out.push(Expr::local(lid, op_ty));
                } else {
                    out.push(op);
                }
            }
            out
        } else {
            operands
        }
    } else {
        operands
    };

    let mut acc = Expr::synth(
        ExprKind::New {
            ty: sb_jty.clone(),
            ctor: Some(init_m),
            outer: None,
            args: Vec::new(),
            body: None,
        },
        sb_jty.clone(),
    );

    let obj_append_proto =
        symbols.lookup_proto_desc("(Ljava/lang/Object;)Ljava/lang/StringBuilder;");
    let obj_append_m = obj_append_proto.and_then(|p| symbols.lookup_method(sb_ty, "append", p));

    for op in eval_operands {
        let desc = match &op.ty {
            JType::Prim(Prim::Boolean) => "(Z)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Char) => "(C)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Byte | Prim::Short | Prim::Int) => "(I)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Long) => "(J)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Float) => "(F)Ljava/lang/StringBuilder;",
            JType::Prim(Prim::Double) => "(D)Ljava/lang/StringBuilder;",
            ty if is_string_jtype(ty, string_ty) => "(Ljava/lang/String;)Ljava/lang/StringBuilder;",
            _ => "(Ljava/lang/Object;)Ljava/lang/StringBuilder;",
        };
        let append_m = symbols
            .lookup_proto_desc(desc)
            .and_then(|p| symbols.lookup_method(sb_ty, "append", p))
            .or(obj_append_m)?;
        acc = Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: Some(acc),
                target: append_m,
                kind: InvokeKind::Virtual,
                args: vec![KArg {
                    param: 0,
                    name: None,
                    value: op,
                }],
                suspend: false,
                composable: false,
                default: None,
            })),
            sb_jty.clone(),
        );
    }

    let ts_call = Expr::new(
        ExprKind::KCall(Box::new(KCall {
            recv: Some(acc),
            target: to_string_m,
            kind: InvokeKind::Virtual,
            args: Vec::new(),
            suspend: false,
            composable: false,
            default: None,
        })),
        res_ty.clone(),
        prov,
    );

    if hoist_stmts.is_empty() {
        Some(ts_call)
    } else {
        Some(Expr::new(
            ExprKind::Run(Box::new(KBlock {
                stmts: hoist_stmts,
                value: Some(Box::new(ts_call)),
            })),
            res_ty,
            prov,
        ))
    }
}

fn rebuild_add_chain(operands: Vec<Expr>, ty: JType, prov: Option<dexrs_ast::Provenance>) -> Expr {
    let mut iter = operands.into_iter();
    let Some(mut acc) = iter.next() else {
        return Expr::lit(Literal::Str(JString::from("")), ty);
    };
    let rest: Vec<Expr> = iter.collect();
    let last_idx = rest.len().saturating_sub(1);
    for (i, rhs) in rest.into_iter().enumerate() {
        let p = if i == last_idx { prov } else { None };
        acc = Expr::new(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(acc),
                r: Box::new(rhs),
            },
            ty.clone(),
            p,
        );
    }
    acc
}

fn has_str_add_in_stmts(stmts: &[Stmt], string_ty: TypeId, fuel: &mut Fuel, depth: usize) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    for s in stmts {
        if fuel.consume(1).is_err() {
            return false;
        }
        let mut found = false;
        walk::stmt_parts(s, &mut |part| {
            if found {
                return;
            }
            match part {
                walk::Part::Expr(e) => {
                    found = has_str_add_in_expr(e, string_ty, fuel, depth + 1);
                }
                walk::Part::Stmts(list) => {
                    found = has_str_add_in_stmts(list, string_ty, fuel, depth + 1);
                }
            }
        });
        if found {
            return true;
        }
    }
    false
}

fn has_str_add_in_expr(e: &Expr, string_ty: TypeId, fuel: &mut Fuel, depth: usize) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    if is_str_add(e, string_ty) {
        return true;
    }
    let mut found = false;
    walk::expr_parts(e, &mut |part| {
        if found {
            return;
        }
        match part {
            walk::Part::Expr(c) => {
                found = has_str_add_in_expr(c, string_ty, fuel, depth + 1);
            }
            walk::Part::Stmts(list) => {
                found = has_str_add_in_stmts(list, string_ty, fuel, depth + 1);
            }
        }
    });
    found
}

fn run_template_on_class(
    class: &mut ClassAst,
    facts: &UnitFacts<'_>,
    string_ty: TypeId,
    sb_ty: Option<TypeId>,
    unit_mode: ConcatMode,
    fuel: &mut Fuel,
) -> bool {
    if class.hidden.is_some() || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    clear_refusals(&mut class.kotlin_log, "template");

    for member in &mut class.members {
        match member {
            MemberAst::Method(m) => {
                if m.hidden.is_some() || fuel.is_exhausted() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "template");
                let has_body_add = has_str_add_in_stmts(&m.body.stmts, string_ty, fuel, 0);
                let has_default_add = m.kotlin.as_ref().is_some_and(|kf| {
                    kf.params.iter().any(|p| {
                        p.default
                            .as_ref()
                            .is_some_and(|d| has_str_add_in_expr(d, string_ty, fuel, 0))
                    })
                });
                if !has_body_add && !has_default_add {
                    continue;
                }
                let chain_modes = facts
                    .method(m.id)
                    .and_then(|mf| mf.ir.as_ref())
                    .map(|ir| classify_ir_concat_chains(facts.program, ir, sb_ty, fuel));
                if has_body_add {
                    let mut cx = TemplateCx {
                        program: facts.program,
                        string_ty,
                        sb_ty,
                        unit_mode,
                        chain_modes: chain_modes.as_ref(),
                        body_locals: Some(&mut m.body.locals),
                        fuel,
                        log: &mut m.kotlin_log,
                        changed: false,
                    };
                    cx.rewrite_stmts(&mut m.body.stmts, 0);
                    changed |= cx.changed;
                }
                if has_default_add {
                    let mut cx = TemplateCx {
                        program: facts.program,
                        string_ty,
                        sb_ty,
                        unit_mode,
                        chain_modes: chain_modes.as_ref(),
                        body_locals: None,
                        fuel,
                        log: &mut m.kotlin_log,
                        changed: false,
                    };
                    if let Some(kf) = &mut m.kotlin {
                        for p in &mut kf.params {
                            if let Some(def) = &mut p.default {
                                cx.rewrite_expr(def, 0);
                            }
                        }
                    }
                    changed |= cx.changed;
                }
            }
            MemberAst::Field(f) => {
                if f.hidden.is_some() || fuel.is_exhausted() {
                    continue;
                }
                if let Some(init) = &mut f.init {
                    if has_str_add_in_expr(init, string_ty, fuel, 0) {
                        let mut cx = TemplateCx {
                            program: facts.program,
                            string_ty,
                            sb_ty,
                            unit_mode,
                            chain_modes: None,
                            body_locals: None,
                            fuel,
                            log: &mut class.kotlin_log,
                            changed: false,
                        };
                        cx.rewrite_expr(init, 0);
                        changed |= cx.changed;
                    }
                }
            }
            MemberAst::Synth(sm) => {
                if !fuel.is_exhausted() && has_str_add_in_stmts(&sm.body.stmts, string_ty, fuel, 0)
                {
                    let mut cx = TemplateCx {
                        program: facts.program,
                        string_ty,
                        sb_ty,
                        unit_mode,
                        chain_modes: None,
                        body_locals: Some(&mut sm.body.locals),
                        fuel,
                        log: &mut class.kotlin_log,
                        changed: false,
                    };
                    cx.rewrite_stmts(&mut sm.body.stmts, 0);
                    changed |= cx.changed;
                }
            }
            MemberAst::Class(_) => {}
        }
    }

    // Class-level Kotlin initialisers and defaults.
    if let Some(kd) = &mut class.kotlin {
        let mut cx = TemplateCx {
            program: facts.program,
            string_ty,
            sb_ty,
            unit_mode,
            chain_modes: None,
            body_locals: None,
            fuel,
            log: &mut class.kotlin_log,
            changed: false,
        };
        if let Some(primary) = &mut kd.primary {
            for p in &mut primary.params {
                if let Some(def) = &mut p.default {
                    cx.rewrite_expr(def, 0);
                }
            }
            if let Some(del) = &mut primary.delegation {
                for a in del {
                    cx.rewrite_expr(a, 0);
                }
            }
        }
        for prop in &mut kd.properties {
            if let Some(e) = &mut prop.init {
                cx.rewrite_expr(e, 0);
            }
            if let Some(e) = &mut prop.delegate {
                cx.rewrite_expr(e, 0);
            }
            if let Some(b) = &mut prop.get_body {
                cx.rewrite_stmts(&mut b.stmts, 0);
            }
            if let Some(b) = &mut prop.set_body {
                cx.rewrite_stmts(&mut b.stmts, 0);
            }
        }
        for init in &mut kd.init_order {
            if let KInit::Block(stmts) = init {
                cx.rewrite_stmts(stmts, 0);
            }
        }
        changed |= cx.changed;
    }

    // Enum constant arguments.
    if !class.enum_constants.is_empty() || !class.named_enum_constants.is_empty() {
        let mut cx = TemplateCx {
            program: facts.program,
            string_ty,
            sb_ty,
            unit_mode,
            chain_modes: None,
            body_locals: None,
            fuel,
            log: &mut class.kotlin_log,
            changed: false,
        };
        for c in &mut class.enum_constants {
            for a in &mut c.args {
                cx.rewrite_expr(a, 0);
            }
        }
        for (_, c) in &mut class.named_enum_constants {
            for a in &mut c.args {
                cx.rewrite_expr(a, 0);
            }
        }
        changed |= cx.changed;
    }

    changed
}

impl Pass for TemplatePass {
    fn name(&self) -> &'static str {
        "template"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(string_ty) = facts.symbols().lookup_type("Ljava/lang/String;") else {
            return false;
        };
        let sb_ty = facts.symbols().lookup_type("Ljava/lang/StringBuilder;");
        let unit_mode = unit
            .kotlin
            .as_ref()
            .map_or(ConcatMode::Indy, |ku| ku.concat);
        let mut changed = false;
        for class in &mut unit.classes {
            changed |= run_template_on_class(class, facts, string_ty, sb_ty, unit_mode, fuel);
        }
        changed
    }
}

struct StringPlusCx<'a> {
    planned: &'a KotlinPlanned,
    string_ty: TypeId,
    fuel: &'a mut Fuel,
    log: &'a mut Vec<(&'static str, KLog)>,
    changed: bool,
}

impl StringPlusCx<'_> {
    fn rewrite_stmts(&mut self, stmts: &mut [Stmt], depth: usize) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        for s in stmts {
            if self.fuel.consume(1).is_err() {
                return;
            }
            stmt_for_each_expr_mut(s, |e| self.rewrite_expr(e, depth + 1));
            stmt_for_each_child_list_mut(s, &mut |list| self.rewrite_stmts(list, depth + 1));
        }
    }

    fn rewrite_block(&mut self, block: &mut KBlock, depth: usize) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        self.rewrite_stmts(&mut block.stmts, depth + 1);
        if let Some(v) = &mut block.value {
            self.rewrite_expr(v, depth + 1);
        }
    }

    fn rewrite_expr(&mut self, e: &mut Expr, depth: usize) {
        if depth >= MAX_WALK || self.fuel.consume(1).is_err() {
            return;
        }
        e.for_each_child_mut(|c| self.rewrite_expr(c, depth + 1));
        e.for_each_block_mut(|b| self.rewrite_block(b, depth + 1));
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &mut e.kind
        {
            self.rewrite_stmts(stmts, depth + 1);
        }

        let is_string_plus = matches!(
            &e.kind,
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                args,
                ..
            } if args.len() == 2
                && self.planned.program.runtime().role_of_method(*m) == Some(RuntimeRole::StringPlus)
        );
        if !is_string_plus {
            return;
        }
        let prov = e.prov;
        let ty = e.ty.clone();
        let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
        let ExprKind::Call { mut args, .. } = owned.kind else {
            return;
        };
        let mut it = args.drain(..);
        let (Some(mut lhs), Some(rhs)) = (it.next(), it.next()) else {
            return;
        };
        let str_jty = JType::class(self.string_ty);
        if !is_string_jtype(&lhs.ty, self.string_ty) {
            lhs = Expr::synth(
                ExprKind::Cast {
                    ty: str_jty.clone(),
                    e: Box::new(lhs),
                },
                str_jty,
            );
        }
        *e = Expr::new(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(lhs),
                r: Box::new(rhs),
            },
            ty,
            prov,
        );
        self.log.push(("stringPlus", KLog::Rewrite));
        self.changed = true;
    }
}

impl Pass for StringPlusPass {
    fn name(&self) -> &'static str {
        "stringPlus"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        if planned
            .program
            .runtime()
            .methods(RuntimeRole::StringPlus)
            .is_empty()
        {
            return false;
        }
        let Some(string_ty) = facts.symbols().lookup_type("Ljava/lang/String;") else {
            return false;
        };
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                match member {
                    MemberAst::Method(m) if m.hidden.is_none() => {
                        let mut cx = StringPlusCx {
                            planned,
                            string_ty,
                            fuel,
                            log: &mut m.kotlin_log,
                            changed: false,
                        };
                        cx.rewrite_stmts(&mut m.body.stmts, 0);
                        changed |= cx.changed;
                    }
                    MemberAst::Field(f) if f.hidden.is_none() => {
                        if let Some(init) = &mut f.init {
                            let mut cx = StringPlusCx {
                                planned,
                                string_ty,
                                fuel,
                                log: &mut class.kotlin_log,
                                changed: false,
                            };
                            cx.rewrite_expr(init, 0);
                            changed |= cx.changed;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(kd) = &mut class.kotlin {
                let mut cx = StringPlusCx {
                    planned,
                    string_ty,
                    fuel,
                    log: &mut class.kotlin_log,
                    changed: false,
                };
                for prop in &mut kd.properties {
                    if let Some(e) = &mut prop.init {
                        cx.rewrite_expr(e, 0);
                    }
                    if let Some(b) = &mut prop.get_body {
                        cx.rewrite_stmts(&mut b.stmts, 0);
                    }
                    if let Some(b) = &mut prop.set_body {
                        cx.rewrite_stmts(&mut b.stmts, 0);
                    }
                }
                for init in &mut kd.init_order {
                    if let KInit::Block(stmts) = init {
                        cx.rewrite_stmts(stmts, 0);
                    }
                }
                changed |= cx.changed;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flush_pending_text_merges_adjacent_text_parts() {
        let mut parts = Vec::new();
        let mut pending = Vec::new();
        pending.extend_from_slice(&[u16::from(b'a'), u16::from(b'b')]);
        pending.extend_from_slice(&[u16::from(b'c')]);
        flush_pending_text(&mut parts, &mut pending);
        assert!(pending.is_empty());
        assert_eq!(parts, vec![TemplatePart::Text(JString::from("abc"))]);
    }

    #[test]
    fn expr_may_have_effects_distinguishes_pure_and_effectful() {
        let pure = Expr::lit(Literal::Int(1), JType::INT);
        assert!(!expr_may_have_effects(&pure, 0));
        let inc = Expr::synth(
            ExprKind::Unary {
                op: dexrs_ast::JUnOp::PostInc,
                e: Box::new(Expr::local(dexrs_ast::LocalId(0), JType::INT)),
            },
            JType::INT,
        );
        assert!(expr_may_have_effects(&inc, 0));
    }
}
