//! `docs/KOTLIN.md` §4.3 "captured var" row (`Body` pass): unboxes `kotlin.jvm.internal.Ref.*`
//! cells (`Ref$IntRef`, `Ref$LongRef`, `Ref$ObjectRef`, ..., or their obfuscated R8 equivalents)
//! into direct `var x` locals when every use of the box in the enclosing body (and its nested
//! lambdas) is a read or write of its `.element` field.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, Expr, ExprKind, JType, KBlock, KLocal, KLog, KType, LambdaBody, Literal, LocalId,
    LocalRole, MemberAst, Stmt, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts};
use dexrs_ir::Fuel;
use dexrs_model::{FieldId, Prim, TypeId};

use super::fold::{
    ChildMut, MAX_DEPTH, for_each_expr_child_mut, kotlin_plan, visit_stmt_children_mut,
    visit_stmt_exprs_mut,
};
use crate::plan::RuntimeRole;

/// The `captured var` pass (`docs/KOTLIN.md` §4.3).
pub(crate) struct CapturedVarPass;

/// Registered instance.
pub(crate) static CAPTURED_VAR: CapturedVarPass = CapturedVarPass;

impl Pass for CapturedVarPass {
    fn name(&self) -> &'static str {
        "captured var"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(kp) = kotlin_plan(facts) else {
            return false;
        };
        let ref_boxes = collect_ref_box_elements(facts, kp);
        if ref_boxes.is_empty() {
            return false;
        }

        let mut changed = false;
        for c in &mut unit.classes {
            if c.hidden.is_some() {
                continue;
            }
            for member in &mut c.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let (rewrites, refused) = rewrite_body(&mut m.body, &ref_boxes, facts);
                if rewrites > 0 {
                    changed = true;
                    for _ in 0..rewrites {
                        m.kotlin_log.push(("captured var", KLog::Rewrite));
                    }
                }
                for reason in refused {
                    m.kotlin_log.push(("captured var", KLog::Refused(reason)));
                }
            }
        }
        changed
    }
}

/// Maps each `Ref.*Ref` box [`TypeId`] to its single `(element_field_id, element_jtype)`.
fn collect_ref_box_elements(
    facts: &UnitFacts<'_>,
    kp: &crate::plan::KotlinPlanned,
) -> BTreeMap<TypeId, (FieldId, JType)> {
    let mut out = BTreeMap::new();
    let s = facts.symbols();
    for box_ty in kp.program.runtime().types(RuntimeRole::RefBoxes) {
        if let Some(def) = facts.program.class(box_ty) {
            let inst_fields: Vec<_> = def.fields.iter().filter(|f| !f.is_static).collect();
            if let [only] = inst_fields.as_slice() {
                let fty = s.field(only.id).ty;
                let jty = type_id_to_jtype(facts, fty);
                out.insert(box_ty, (only.id, jty));
            }
        } else {
            // Referenced stdlib `Ref.*Ref` (not defined in program): find `FieldId` in symbols.
            let desc = s.type_desc(box_ty);
            let fty_desc = match desc {
                "Lkotlin/jvm/internal/Ref$BooleanRef;" => Some("Z"),
                "Lkotlin/jvm/internal/Ref$ByteRef;" => Some("B"),
                "Lkotlin/jvm/internal/Ref$ShortRef;" => Some("S"),
                "Lkotlin/jvm/internal/Ref$CharRef;" => Some("C"),
                "Lkotlin/jvm/internal/Ref$IntRef;" => Some("I"),
                "Lkotlin/jvm/internal/Ref$LongRef;" => Some("J"),
                "Lkotlin/jvm/internal/Ref$FloatRef;" => Some("F"),
                "Lkotlin/jvm/internal/Ref$DoubleRef;" => Some("D"),
                "Lkotlin/jvm/internal/Ref$ObjectRef;" => Some("Ljava/lang/Object;"),
                _ => None,
            };
            if let Some(fd) = fty_desc {
                if let Some(fty) = s.lookup_type(fd) {
                    if let Some(fid) = s.lookup_field(box_ty, "element", fty) {
                        let jty = type_id_to_jtype(facts, fty);
                        out.insert(box_ty, (fid, jty));
                    }
                }
            }
        }
    }
    out
}

fn type_id_to_jtype(facts: &UnitFacts<'_>, ty: TypeId) -> JType {
    let desc = facts.symbols().type_desc(ty);
    match desc {
        "Z" => JType::Prim(Prim::Boolean),
        "B" => JType::Prim(Prim::Byte),
        "S" => JType::Prim(Prim::Short),
        "C" => JType::Prim(Prim::Char),
        "I" => JType::Prim(Prim::Int),
        "J" => JType::Prim(Prim::Long),
        "F" => JType::Prim(Prim::Float),
        "D" => JType::Prim(Prim::Double),
        "V" => JType::Prim(Prim::Void),
        _ => JType::class(ty),
    }
}

/// Checks uses of candidate `Ref` box locals inside `body`.
struct BoxCheck<'a> {
    candidates: &'a BTreeMap<LocalId, (TypeId, FieldId, JType)>,
    /// Number of times each candidate is created (`new RefBox()`).
    creations: BTreeMap<LocalId, u32>,
    /// Number of `.element` accesses (reads or writes) per candidate.
    element_uses: BTreeMap<LocalId, u32>,
    /// Candidates that escaped (passed to a call, stored, returned, compared, reassigned, etc.).
    escaped: BTreeSet<LocalId>,
    /// Whether `body` contains any unfolded anonymous class (whose methods might capture a box).
    has_anon: bool,
    depth_exceeded: bool,
}

impl BoxCheck<'_> {
    fn visit_stmts(&mut self, stmts: &[Stmt], depth: usize) {
        if depth >= MAX_DEPTH {
            self.depth_exceeded = true;
            return;
        }
        for s in stmts {
            match s {
                Stmt::Declare { local, init } if self.candidates.contains_key(local) => {
                    if let Some(init) = init {
                        if self.is_box_new(*local, init) {
                            *self.creations.entry(*local).or_insert(0) += 1;
                        } else {
                            self.escaped.insert(*local);
                            self.visit_expr(init, depth + 1);
                        }
                    }
                    continue;
                }
                Stmt::LocalClass(_) => {
                    self.has_anon = true;
                }
                _ => {}
            }
            s.for_each_expr(|e| self.visit_expr(e, depth + 1));
            for list in s.child_lists() {
                self.visit_stmts(list, depth + 1);
            }
        }
    }

    fn is_box_new(&self, local: LocalId, e: &Expr) -> bool {
        let Some((box_ty, _, _)) = self.candidates.get(&local) else {
            return false;
        };
        matches!(
            &e.kind,
            ExprKind::New {
                ty,
                outer: None,
                args,
                body: None,
                ..
            } if ty.class_id() == Some(*box_ty) && args.is_empty()
        )
    }

    fn visit_block(&mut self, b: &KBlock, depth: usize) {
        if depth >= MAX_DEPTH {
            self.depth_exceeded = true;
            return;
        }
        self.visit_stmts(&b.stmts, depth + 1);
        if let Some(v) = &b.value {
            self.visit_expr(v, depth + 1);
        }
    }

    fn visit_expr(&mut self, e: &Expr, depth: usize) {
        if depth >= MAX_DEPTH {
            self.depth_exceeded = true;
            return;
        }
        match &e.kind {
            ExprKind::New { body: Some(_), .. } => {
                self.has_anon = true;
            }
            ExprKind::Assign {
                target,
                op: None,
                value,
            } => {
                if let ExprKind::Local(l) = target.kind {
                    if self.candidates.contains_key(&l) {
                        if self.is_box_new(l, value) {
                            *self.creations.entry(l).or_insert(0) += 1;
                        } else {
                            self.escaped.insert(l);
                            self.visit_expr(value, depth + 1);
                        }
                        return;
                    }
                }
            }
            ExprKind::Field {
                obj: Some(obj),
                field,
            } => {
                if let ExprKind::Local(l) = obj.kind {
                    if let Some((_, elem_field, _)) = self.candidates.get(&l) {
                        if field == elem_field {
                            *self.element_uses.entry(l).or_insert(0) += 1;
                            return;
                        }
                        self.escaped.insert(l);
                        return;
                    }
                }
            }
            ExprKind::Local(l) if self.candidates.contains_key(l) => {
                self.escaped.insert(*l);
                return;
            }
            _ => {}
        }
        e.for_each_child(|c| self.visit_expr(c, depth + 1));
        e.for_each_block(|b| self.visit_block(b, depth + 1));
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &e.kind
        {
            self.visit_stmts(stmts, depth + 1);
        }
    }
}

fn rewrite_body(
    body: &mut Body,
    ref_boxes: &BTreeMap<TypeId, (FieldId, JType)>,
    _facts: &UnitFacts<'_>,
) -> (u32, Vec<Box<str>>) {
    let mut candidates: BTreeMap<LocalId, (TypeId, FieldId, JType)> = BTreeMap::new();
    for (i, d) in body.locals.iter().enumerate() {
        if d.role != LocalRole::Var {
            continue;
        }
        if let Some(ty) = d.ty.class_id() {
            if let Some((fid, ejty)) = ref_boxes.get(&ty) {
                if let Some(id) = LocalId::from_index(i) {
                    candidates.insert(id, (ty, *fid, ejty.clone()));
                }
            }
        }
    }
    if candidates.is_empty() {
        return (0, Vec::new());
    }

    let mut check = BoxCheck {
        candidates: &candidates,
        creations: BTreeMap::new(),
        element_uses: BTreeMap::new(),
        escaped: BTreeSet::new(),
        has_anon: false,
        depth_exceeded: false,
    };
    check.visit_stmts(&body.stmts, 0);
    if check.depth_exceeded || check.has_anon {
        return (0, Vec::new());
    }

    let mut accepted: BTreeMap<LocalId, (FieldId, JType)> = BTreeMap::new();
    let mut refused = Vec::new();
    for (&local, &(_, fid, ref ejty)) in &candidates {
        let creates = check.creations.get(&local).copied().unwrap_or(0);
        let uses = check.element_uses.get(&local).copied().unwrap_or(0);
        if check.escaped.contains(&local) {
            refused.push("Ref box escapes enclosing body".into());
            continue;
        }
        if creates != 1 || uses == 0 {
            continue;
        }
        // Only unbox when the box is declared at a statement (either `Declare { init: Some(new) }`
        // or `Declare { init: None }` followed by `local = new`).
        if !has_single_top_or_nested_decl(&body.stmts, local, 0) {
            continue;
        }
        accepted.insert(local, (fid, ejty.clone()));
    }
    if accepted.is_empty() {
        return (0, refused);
    }

    // Update each accepted local's declaration type and mutability (`var x`).
    for (&local, (_, ejty)) in &accepted {
        if let Some(decl) = body.local_mut(local) {
            decl.ty = ejty.clone();
            decl.is_final = false;
            let kty = if ejty.is_primitive() {
                KType::not_null(ejty.clone())
            } else {
                KType::nullable(ejty.clone())
            };
            decl.kotlin = Some(KLocal {
                null: kty.null(),
                ty: kty,
                explicit_type: !ejty.is_primitive(),
            });
        }
    }

    let mut stmts = std::mem::take(&mut body.stmts);
    unbox_stmts(&mut stmts, &accepted, 0);
    body.stmts = stmts;
    (u32::try_from(accepted.len()).unwrap_or(u32::MAX), refused)
}

fn has_single_top_or_nested_decl(stmts: &[Stmt], target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    for s in stmts {
        if matches!(s, Stmt::Declare { local, init: Some(_) } if *local == target) {
            return true;
        }
        for list in s.child_lists() {
            if has_single_top_or_nested_decl(list, target, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn expr_mentions_local(e: &Expr, target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    if matches!(e.kind, ExprKind::Local(l) if l == target) {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| {
        if !hit && expr_mentions_local(c, target, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    e.for_each_block(|b| {
        if !hit && block_mentions_local(b, target, depth + 1) {
            hit = true;
        }
    });
    if hit {
        return true;
    }
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &e.kind
    {
        if stmts_mention_local(stmts, target, depth + 1) {
            return true;
        }
    }
    false
}

fn block_mentions_local(b: &KBlock, target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    stmts_mention_local(&b.stmts, target, depth + 1)
        || b.value
            .as_deref()
            .is_some_and(|v| expr_mentions_local(v, target, depth + 1))
}

fn stmts_mention_local(stmts: &[Stmt], target: LocalId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    for s in stmts {
        let mut hit = false;
        s.for_each_expr(|e| {
            if !hit && expr_mentions_local(e, target, depth + 1) {
                hit = true;
            }
        });
        if hit {
            return true;
        }
        for list in s.child_lists() {
            if stmts_mention_local(list, target, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn default_lit_for(ty: &JType) -> Expr {
    let lit = match ty {
        JType::Prim(Prim::Boolean) => Literal::Bool(false),
        JType::Prim(Prim::Byte) => Literal::Byte(0),
        JType::Prim(Prim::Short) => Literal::Short(0),
        JType::Prim(Prim::Char) => Literal::Char(0),
        JType::Prim(Prim::Int) => Literal::Int(0),
        JType::Prim(Prim::Long) => Literal::Long(0),
        JType::Prim(Prim::Float) => Literal::Float(0.0f32.to_bits()),
        JType::Prim(Prim::Double) => Literal::Double(0.0f64.to_bits()),
        _ => Literal::Null,
    };
    Expr::lit(lit, ty.clone())
}

fn unbox_stmts(
    stmts: &mut Vec<Stmt>,
    accepted: &BTreeMap<LocalId, (FieldId, JType)>,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut i = 0usize;
    while i < stmts.len() {
        let decl_local = match stmts.get(i) {
            Some(Stmt::Declare {
                local,
                init: Some(_),
            }) if accepted.contains_key(local) => Some(*local),
            _ => None,
        };
        if let Some(local) = decl_local {
            if let Some(&(elem_field, ref ejty)) = accepted.get(&local) {
                // Check if the immediately following statement is `local.element = init_val;`
                // AND `init_val` does not read `local` (avoiding `var x = x + 1` or
                // `var f = { f?.invoke() }` self-referential initializers).
                let next_is_init = matches!(
                    stmts.get(i + 1),
                    Some(Stmt::Expr(e)) if matches!(
                        &e.kind,
                        ExprKind::Assign { target, op: None, value } if matches!(
                            &target.kind,
                            ExprKind::Field { obj: Some(obj), field }
                            if matches!(obj.kind, ExprKind::Local(l) if l == local) && *field == elem_field
                        ) && !expr_mentions_local(value, local, 0)
                    )
                );
                if next_is_init {
                    let next_stmt = stmts.remove(i + 1);
                    if let Stmt::Expr(e) = next_stmt {
                        if let ExprKind::Assign { mut value, .. } = e.kind {
                            unbox_expr(&mut value, accepted, depth + 1);
                            if let Some(Stmt::Declare { init, .. }) = stmts.get_mut(i) {
                                *init = Some(*value);
                            }
                        }
                    }
                } else if let Some(Stmt::Declare { init, .. }) = stmts.get_mut(i) {
                    *init = Some(default_lit_for(ejty));
                }
            }
            i += 1;
            continue;
        }

        if let Some(s) = stmts.get_mut(i) {
            visit_stmt_exprs_mut(s, &mut |e| unbox_expr(e, accepted, depth + 1));
            visit_stmt_children_mut(s, &mut |list| {
                unbox_stmts(list, accepted, depth + 1);
            });
        }
        i += 1;
    }
}

fn unbox_block(b: &mut KBlock, accepted: &BTreeMap<LocalId, (FieldId, JType)>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in &mut b.stmts {
        visit_stmt_exprs_mut(s, &mut |e| unbox_expr(e, accepted, depth + 1));
        visit_stmt_children_mut(s, &mut |list| {
            for inner in list.iter_mut() {
                unbox_stmt_nested(inner, accepted, depth + 1);
            }
        });
    }
    if let Some(v) = &mut b.value {
        unbox_expr(v, accepted, depth + 1);
    }
}

fn unbox_stmt_nested(s: &mut Stmt, accepted: &BTreeMap<LocalId, (FieldId, JType)>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    visit_stmt_exprs_mut(s, &mut |e| unbox_expr(e, accepted, depth + 1));
    visit_stmt_children_mut(s, &mut |list| {
        for inner in list.iter_mut() {
            unbox_stmt_nested(inner, accepted, depth + 1);
        }
    });
}

fn unbox_expr(e: &mut Expr, accepted: &BTreeMap<LocalId, (FieldId, JType)>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let ExprKind::Field {
        obj: Some(obj),
        field,
    } = &e.kind
    {
        if let ExprKind::Local(l) = obj.kind {
            if let Some((elem_field, ejty)) = accepted.get(&l) {
                if field == elem_field {
                    e.kind = ExprKind::Local(l);
                    e.ty = ejty.clone();
                    return;
                }
            }
        }
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => unbox_expr(c, accepted, depth + 1),
        ChildMut::Block(b) => unbox_block(b, accepted, depth + 1),
        ChildMut::Stmts(list) => {
            for s in list.iter_mut() {
                unbox_stmt_nested(s, accepted, depth + 1);
            }
        }
    });
}
