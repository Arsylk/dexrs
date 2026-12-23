//! `docs/KOTLIN.md` §4.11, Data and value classes: `data class`, `data object`, and `value class`.

use std::collections::BTreeSet;

use dexrs_ast::{
    Expr, ExprKind, HideKind, JType, JvmAnnotation, KClassKind, KFlags, KInit, KLocal, KLog,
    KModifiers, KParam, KType, KVisibility, KotlinFunDecl, KotlinHide, LocalRole, MemberAst,
    MemberKey, MethodAst, MethodKind, Modality, NameHint, PrimaryCtor, PropRef, PropertyAst,
    PropertyId, Stmt, Tier, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, RefKey, UnitFacts, hide, walk};
use dexrs_ir::{
    BinOp, BlockId, Cond, ConstValue, Def, Fuel, InvokeKind, InvokeTarget, MethodIr, Op,
    Terminator, UnOp, ValueId,
};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Program, TypeId};

use super::metadata::km_ast::{
    OverrideCache, class_tp_scope, ensure_class_kotlin, fun_type_params, hidden_by,
    ir_has_handlers, java_string_hash, jvm_body_modifiers, km_modality, km_to_ktype, km_visibility,
    merge_locals, planned_of, printed_fq_name, prop_id, remap_stmts_locals,
    rewrite_all_unit_exprs_fuel, substitute_local_in_stmts,
};
use super::{KotlinRow, RowScope};
use crate::km::{KmClass, KmClassKind, KmFunction, KmMemberKind};
use crate::metadata::KotlinMetadata;
use crate::plan::runtime::RuntimeRole;
use crate::plan::{KotlinProgram, shape};

static DATA_CLASS: DataClassPass = DataClassPass;
static DATA_OBJECT: DataObjectPass = DataObjectPass;
static VALUE_CLASS: ValueClassPass = ValueClassPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.11's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&DATA_CLASS, RowScope::Class, "4.11"),
    KotlinRow::late(&DATA_OBJECT, RowScope::Class, "4.11"),
    KotlinRow::late(&VALUE_CLASS, RowScope::Class, "4.11"),
];

// ---------------------------------------------------------------------------
// Row 1: `data class`
// ---------------------------------------------------------------------------

struct DataClassPass;

impl Pass for DataClassPass {
    fn name(&self) -> &'static str {
        "data class"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let s = program.symbols();
        let mut changed = false;

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) else {
                continue;
            };
            if !kc.flags.is_data() || kc.flags.kind() != Some(KmClassKind::Class) {
                continue;
            }
            let Some(c) = unit.class(cid) else { continue };
            let Some(kd) = c.kotlin.as_deref() else {
                continue;
            };
            if kd.modifiers.flags.contains(KFlags::DATA) {
                continue;
            }
            // Kotlin requires a data class to be final, non-inner, with a primary constructor
            // whose every parameter is a `val`/`var` property.
            if kd.modifiers.modality != Modality::Final
                || kd.modifiers.flags.contains(KFlags::INNER)
            {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "data class",
                        KLog::Refused("non-final or inner data class".into()),
                    );
                }
                continue;
            }
            let Some(primary) = &kd.primary else {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "data class",
                        KLog::Refused("no primary constructor".into()),
                    );
                }
                continue;
            };
            if primary.params.is_empty() || primary.property.iter().any(Option::is_none) {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "data class",
                        KLog::Refused("primary constructor parameter not a property".into()),
                    );
                }
                continue;
            }

            // Collect primary constructor properties in order.
            let mut primary_props: Vec<PrimaryPropInfo> = Vec::with_capacity(primary.params.len());
            let mut props_ok = true;
            for &pi_opt in &primary.property {
                let Some(pi) = pi_opt else {
                    props_ok = false;
                    break;
                };
                let Some(p) = kd.properties.get(pi as usize) else {
                    props_ok = false;
                    break;
                };
                let Some(fid) = p.field else {
                    props_ok = false;
                    break;
                };
                primary_props.push(PrimaryPropInfo {
                    name: p.name.to_string(),
                    field: fid,
                    getter: p.getter,
                });
            }
            if !props_ok {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(
                        &mut cm.kotlin_log,
                        "data class",
                        KLog::Refused("primary property missing backing field".into()),
                    );
                }
                continue;
            }

            let simple_name = facts.plan.aliases().class_name(s, c.ty).simple.into_owned();
            let primary_ctor = primary.ctor;
            let class_ty = c.ty;

            let mut to_hide: Vec<MethodId> = Vec::new();
            let mut refusal: Option<&'static str> = None;
            let mut saw_equals = false;
            let mut saw_hash_code = false;
            let mut saw_to_string = false;

            for m in c.methods() {
                if m.hidden.is_some()
                    || matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
                {
                    continue;
                }
                let mname = shape::name(program, m.id);
                let pdesc = shape::proto_desc(program, m.id);

                // Determine if metadata declares this method as user-written (`Declaration`).
                // Per KOTLIN §4.11, a user-written member of a generated name stays printed.
                let km_kind = kp
                    .decl_of_method(m.id)
                    .and_then(|d| kp.index().function(d))
                    .map(|f| f.flags.kind());
                let is_user_written = km_kind == Some(KmMemberKind::Declaration);

                // 1. `componentN()`
                if let Some(n) = parse_component_n(mname) {
                    if !m.access.is_static() && m.params.is_empty() {
                        if let Some(prop) = n.checked_sub(1).and_then(|i| primary_props.get(i)) {
                            if is_user_written {
                                continue;
                            }
                            if facts
                                .ir(m.id)
                                .is_some_and(|ir| ir_is_component_n(&ir, prop.field, prop.getter))
                            {
                                to_hide.push(m.id);
                            } else {
                                refusal = Some("componentN body mismatch");
                                break;
                            }
                            continue;
                        }
                    }
                }

                // 2. `copy(...)`
                if mname == "copy"
                    && !m.access.is_static()
                    && m.params.len() == primary_props.len()
                    && m.ret.class_id() == Some(class_ty)
                {
                    if is_user_written {
                        continue;
                    }
                    if facts.ir(m.id).is_some_and(|ir| {
                        ir_is_data_copy(
                            program,
                            kp,
                            &ir,
                            class_ty,
                            primary_ctor,
                            primary_props.len(),
                        )
                    }) {
                        to_hide.push(m.id);
                    } else {
                        refusal = Some("copy body mismatch");
                        break;
                    }
                    continue;
                }

                // 3. `copy$default(...)`
                if mname == "copy$default"
                    && m.access.is_static()
                    && m.access.is_synthetic()
                    && m.ret.class_id() == Some(class_ty)
                {
                    if facts.ir(m.id).is_some_and(|ir| {
                        ir_is_copy_default(program, &ir, class_ty, &primary_props)
                    }) {
                        to_hide.push(m.id);
                    } else {
                        refusal = Some("copy$default body mismatch");
                        break;
                    }
                    continue;
                }

                // 4. `equals(Ljava/lang/Object;)Z`
                if mname == "equals" && pdesc == "(Ljava/lang/Object;)Z" && !m.access.is_static() {
                    saw_equals = true;
                    if is_user_written {
                        continue;
                    }
                    if facts.ir(m.id).is_some_and(|ir| {
                        ir_is_data_equals(program, kp, &ir, class_ty, &primary_props)
                    }) {
                        to_hide.push(m.id);
                    } else {
                        refusal = Some("equals body mismatch");
                        break;
                    }
                    continue;
                }

                // 5. `hashCode()I`
                if mname == "hashCode" && pdesc == "()I" && !m.access.is_static() {
                    saw_hash_code = true;
                    if is_user_written {
                        continue;
                    }
                    if facts
                        .ir(m.id)
                        .is_some_and(|ir| ir_is_data_hash_code(program, kp, &ir, &primary_props))
                    {
                        to_hide.push(m.id);
                    } else {
                        refusal = Some("hashCode body mismatch");
                        break;
                    }
                    continue;
                }

                // 6. `toString()Ljava/lang/String;`
                if mname == "toString" && pdesc == "()Ljava/lang/String;" && !m.access.is_static() {
                    saw_to_string = true;
                    if is_user_written {
                        continue;
                    }
                    if facts.ir(m.id).is_some_and(|ir| {
                        ir_is_data_to_string(program, &ir, &simple_name, &primary_props)
                    }) {
                        to_hide.push(m.id);
                    }
                    // Otherwise keep `override fun toString()` printed (e.g. R8-obfuscated
                    // class/property names whose literal preserves the original name).
                }
            }

            // KOTLIN §4.11: `equals`, `hashCode`, and `toString` may be absent ONLY when the
            // program creates no instance of the class (no `new` of it, no subclass).
            if refusal.is_none() && (!saw_equals || !saw_hash_code || !saw_to_string) {
                let hidden_set: BTreeSet<MethodId> = to_hide.iter().copied().collect();
                if class_is_instantiated_or_subclassed(program, facts, c, &hidden_set) {
                    refusal = Some("equals/hashCode/toString absent on instantiated data class");
                }
            }

            if let Some(why) = refusal {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(&mut cm.kotlin_log, "data class", KLog::Refused(why.into()));
                }
                continue;
            }

            // Mark `data class` and hide every matched generated member.
            if let Some(cm) = unit.class_mut(cid) {
                if let Some(kd) = cm.kotlin.as_deref_mut() {
                    kd.modifiers.flags = kd.modifiers.flags.with(KFlags::DATA);
                }
                cm.kotlin_log.push(("data class", KLog::Rewrite));
            }
            for mid in to_hide {
                hide::hide(
                    unit,
                    MemberKey::Method(mid),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::DataMember),
                        MemberKey::Class(cid),
                    ),
                );
            }
            changed = true;
        }
        changed
    }
}

/// Checks whether `class` can be instantiated (`new`) or subclassed anywhere in `program`.
fn class_is_instantiated_or_subclassed(
    program: &Program<'_>,
    facts: &UnitFacts<'_>,
    class: &dexrs_ast::ClassAst,
    hidden_data_methods: &BTreeSet<MethodId>,
) -> bool {
    if !program.subclasses(class.ty).is_empty() {
        return true;
    }
    let ctor_ids: BTreeSet<MethodId> = class
        .methods()
        .filter(|m| m.kind == MethodKind::Constructor)
        .map(|m| m.id)
        .collect();
    for &ctor in &ctor_ids {
        if !facts.plan.decl_refs().of(RefKey::Method(ctor)).is_empty() {
            return true;
        }
        for site in program.xrefs_to_method(ctor) {
            if !ctor_ids.contains(&site.method) && !hidden_data_methods.contains(&site.method) {
                return true;
            }
        }
    }
    false
}

struct PrimaryPropInfo {
    name: String,
    field: FieldId,
    getter: Option<MethodId>,
}

fn parse_component_n(name: &str) -> Option<usize> {
    let rest = name.strip_prefix("component")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<usize>().ok().filter(|&n| n >= 1)
}

/// Checks whether `ir` is `return this.<field>` (or `return this.<getter>()`).
fn ir_is_component_n(ir: &MethodIr, field: FieldId, getter: Option<MethodId>) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 1 {
        return false;
    }
    let Some(&this_val) = ir.params.first() else {
        return false;
    };
    let mut returned = shape::returned(ir);
    let Some(ret_v) = returned.next() else {
        return false;
    };
    if returned.next().is_some() {
        return false;
    }
    // No side-effecting instructions other than the single field/getter read.
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. } => {}
            Op::InstanceGet { obj, field: f, .. } if obj == this_val && f == field => {}
            Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } if Some(m) == getter && ir.operands_of(args) == [this_val] => {}
            _ => return false,
        }
    }
    match shape::def_op(ir, ret_v) {
        Some(Op::InstanceGet { obj, field: f, .. }) => *obj == this_val && *f == field,
        Some(Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        }) if Some(*m) == getter => ir.operands_of(*args) == [this_val],
        _ => false,
    }
}

/// Checks whether `ir` is `new Self(p1..pn)` (allowing parameter null checks).
fn ir_is_data_copy(
    program: &Program<'_>,
    kp: &KotlinProgram,
    ir: &MethodIr,
    class_ty: TypeId,
    primary_ctor: MethodId,
    param_count: usize,
) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != param_count + 1 {
        return false;
    }
    let mut returned = shape::returned(ir);
    let Some(ret_v) = returned.next() else {
        return false;
    };
    if returned.next().is_some() {
        return false;
    }
    if !matches!(shape::def_op(ir, ret_v), Some(Op::NewInstance { ty, .. }) if *ty == class_ty) {
        return false;
    }
    let mut saw_ctor = false;
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::NewInstance { .. } | Op::CheckCast { .. } => {}
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
            } if m == primary_ctor
                || (program.symbols().method(m).class == class_ty
                    && shape::name(program, m) == "<init>") =>
            {
                let op_args = ir.operands_of(args);
                if op_args.len() != param_count + 1 || op_args.first() != Some(&ret_v) {
                    return false;
                }
                for (a, p) in op_args.iter().skip(1).zip(ir.params.iter().skip(1)) {
                    if a != p {
                        return false;
                    }
                }
                saw_ctor = true;
            }
            Op::Invoke {
                dst: None,
                target: InvokeTarget::Method(m),
                ..
            } if is_param_check_ir_method(program, kp, m) => {}
            _ => return false,
        }
    }
    saw_ctor
}

fn is_param_check_ir_method(program: &Program<'_>, kp: &KotlinProgram, m: MethodId) -> bool {
    matches!(
        kp.runtime().role_of_method(m),
        Some(RuntimeRole::CheckNotNullParameter | RuntimeRole::CheckParameterIsNotNull)
    ) || (shape::name(program, m) == "getClass"
        && shape::proto_desc(program, m) == "()Ljava/lang/Class;")
}

/// Checks whether `ir` is `copy$default`: reads only `primary_props` fields on mask bits and
/// returns `copy(...)` (or `new Self(...)` if R8 inlined `copy`).
fn ir_is_copy_default(
    program: &Program<'_>,
    ir: &MethodIr,
    class_ty: TypeId,
    props: &[PrimaryPropInfo],
) -> bool {
    if ir_has_handlers(ir) {
        return false;
    }
    let prop_fields: BTreeSet<FieldId> = props.iter().map(|p| p.field).collect();
    let mut calls_copy_or_new = false;
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } | Op::Binary { .. } | Op::CheckCast { .. } => {}
            Op::InstanceGet { field, .. } => {
                if !prop_fields.contains(&field) {
                    return false;
                }
            }
            Op::NewInstance { ty, .. } if ty == class_ty => {
                calls_copy_or_new = true;
            }
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let sym = program.symbols().method(m);
                let name = shape::name(program, m);
                if sym.class == class_ty && (name == "copy" || name == "<init>") {
                    calls_copy_or_new = true;
                } else if name == "getClass"
                    || program.symbols().type_desc(sym.class)
                        == "Ljava/lang/UnsupportedOperationException;"
                {
                    // Super-call check or R8 null check.
                } else {
                    return false;
                }
            }
            Op::NewInstance { ty, .. }
                if program.symbols().type_desc(ty)
                    == "Ljava/lang/UnsupportedOperationException;" => {}
            _ => return false,
        }
    }
    calls_copy_or_new
}

// ---------------------------------------------------------------------------
// Exact CFG & expression validators for `equals`, `hashCode`, `toString`
// ---------------------------------------------------------------------------

/// Follows unconditional `Goto`s from `target` (coming from predecessor `pred`) and resolves
/// whether the path unconditionally returns a constant `bool` (`1` = true, `0` = false).
fn block_returns_const_bool(ir: &MethodIr, mut pred: BlockId, mut cur: BlockId) -> Option<bool> {
    let mut visited = BTreeSet::new();
    for _ in 0..16 {
        if !visited.insert(cur) {
            return None;
        }
        let blk = ir.blocks.get(cur.index())?;
        // No side-effecting instructions on a pure return path.
        for &iid in &blk.insts {
            let inst = ir.insts.get(iid.index())?;
            if !matches!(
                inst.op,
                Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. }
            ) {
                return None;
            }
        }
        match blk.term {
            Terminator::Goto(next) => {
                pred = cur;
                cur = next;
            }
            Terminator::Return(Some(v)) => {
                let resolved = resolve_phi_from_pred(ir, cur, pred, v);
                return match shape::def_op(ir, resolved) {
                    Some(Op::Const {
                        value: ConstValue::I32(1),
                        ..
                    }) => Some(true),
                    Some(Op::Const {
                        value: ConstValue::I32(0),
                        ..
                    }) => Some(false),
                    _ => None,
                };
            }
            _ => return None,
        }
    }
    None
}

/// Returns the defining [`Op`] of `v`, including `Def::Phi` instructions (which `shape::def_op`
/// excludes).
fn def_op_or_phi(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    match ir.value(v)?.def {
        Def::Inst(i) | Def::Phi(i) => Some(&ir.inst(i)?.op),
        _ => None,
    }
}

/// If `v` is defined by a `Phi` in `block`, returns the incoming operand corresponding to `pred`.
fn resolve_phi_from_pred(ir: &MethodIr, block: BlockId, pred: BlockId, v: ValueId) -> ValueId {
    let Some(blk) = ir.blocks.get(block.index()) else {
        return v;
    };
    let Some(Def::Phi(inst_id)) = ir.value(v).map(|val| val.def) else {
        return v;
    };
    let Some(inst) = ir.inst(inst_id) else {
        return v;
    };
    if inst.block != block {
        return v;
    }
    let Op::Phi { args, .. } = inst.op else {
        return v;
    };
    let op_args = ir.operands_of(args);
    for (p, &arg) in blk.preds.iter().zip(op_args.iter()) {
        if p.block == pred {
            return arg;
        }
    }
    v
}

/// Advances across trivial `Goto` blocks (no branches), returning the first non-`Goto` block.
fn skip_gotos(ir: &MethodIr, mut cur: BlockId) -> Option<BlockId> {
    let mut visited = BTreeSet::new();
    for _ in 0..32 {
        if !visited.insert(cur) {
            return None;
        }
        let blk = ir.blocks.get(cur.index())?;
        match blk.term {
            Terminator::Goto(next) => cur = next,
            _ => return Some(cur),
        }
    }
    None
}

fn is_const_zero(ir: &MethodIr, v: ValueId) -> bool {
    matches!(
        shape::def_op(ir, v),
        Some(Op::Const {
            value: ConstValue::I32(0),
            ..
        })
    )
}

fn unwrap_cast_val(ir: &MethodIr, mut v: ValueId) -> ValueId {
    for _ in 0..8 {
        if let Some(Op::CheckCast { obj, .. }) = shape::def_op(ir, v) {
            v = *obj;
        } else {
            break;
        }
    }
    v
}

/// Given an `If { cond, lhs, rhs, then_, else_ }` comparing boolean/int `lhs` against 0 (or
/// `rhs == None`), returns `(zero_branch, nonzero_branch)` if `cond` is `Eq` or `Ne`.
fn split_zero_branch(
    ir: &MethodIr,
    cond: Cond,
    lhs: ValueId,
    rhs: Option<ValueId>,
    then_: BlockId,
    else_: BlockId,
) -> Option<(ValueId, BlockId, BlockId)> {
    let tested = match rhs {
        None => lhs,
        Some(r) if is_const_zero(ir, r) => lhs,
        Some(r) if is_const_zero(ir, lhs) => r,
        _ => return None,
    };
    match cond {
        Cond::Eq => Some((tested, then_, else_)),
        Cond::Ne => Some((tested, else_, then_)),
        _ => None,
    }
}

/// Checks whether `(a, b)` matches the unordered pair `{this.<field>, other.<field>}` (allowing
/// primitive boxing on either operand when passed to an `Object`-typed helper).
fn is_field_pair(
    program: &Program<'_>,
    ir: &MethodIr,
    this_val: ValueId,
    cast_other: &BTreeSet<ValueId>,
    field: FieldId,
    a: ValueId,
    b: ValueId,
) -> bool {
    let unwrap_box = |v: ValueId| -> ValueId {
        let u = unwrap_cast_val(ir, v);
        if let Some(Op::Invoke {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            args,
            ..
        }) = shape::def_op(ir, u)
        {
            if shape::name(program, *m) == "valueOf" {
                if let [inner] = ir.operands_of(*args) {
                    return unwrap_cast_val(ir, *inner);
                }
            }
        }
        u
    };
    let ua = unwrap_box(a);
    let ub = unwrap_box(b);
    let is_this_f = |v: ValueId| {
        matches!(
            shape::def_op(ir, v),
            Some(Op::InstanceGet { obj, field: f, .. }) if *obj == this_val && *f == field
        )
    };
    let is_other_f = |v: ValueId| {
        matches!(
            shape::def_op(ir, v),
            Some(Op::InstanceGet { obj, field: f, .. }) if cast_other.contains(obj) && *f == field
        )
    };
    (is_this_f(ua) && is_other_f(ub)) || (is_this_f(ub) && is_other_f(ua))
}

/// Checks whether `ir` matches kotlinc's generated `data class` `equals(Object)Z` over `props`
/// IN EXACT PRIMARY-PROPERTY ORDER:
/// - optional `if (this == other) return true;`
/// - `if (!(other instanceof Self)) return false;`
/// - for each `prop` in `props`: fieldwise equality check whose false branch returns `false`
/// - final fallthrough returns `true` (or last prop directly returns its equality boolean).
fn ir_is_data_equals(
    program: &Program<'_>,
    kp: &KotlinProgram,
    ir: &MethodIr,
    class_ty: TypeId,
    props: &[PrimaryPropInfo],
) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 2 || props.is_empty() {
        return false;
    }
    let s = program.symbols();
    let Some(&this_val) = ir.params.first() else {
        return false;
    };
    let Some(&other_val) = ir.params.get(1) else {
        return false;
    };
    let prop_fields: BTreeSet<FieldId> = props.iter().map(|p| p.field).collect();
    let mut cast_other: BTreeSet<ValueId> = BTreeSet::from([other_val]);

    // 1. Instruction whitelist (no side effects, no unrelated calls, no non-primary field reads).
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } | Op::Compare { .. } | Op::Unary { .. } => {}
            Op::InstanceOf { obj, ty, .. } => {
                if obj != other_val || ty != class_ty {
                    return false;
                }
            }
            Op::CheckCast { dst, obj, ty } => {
                if ty == class_ty && cast_other.contains(&obj) {
                    cast_other.insert(dst);
                }
            }
            Op::InstanceGet { obj, field, .. } => {
                if !prop_fields.contains(&field) || (obj != this_val && !cast_other.contains(&obj))
                {
                    return false;
                }
            }
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let is_eq_helper = matches!(
                    kp.runtime().role_of_method(m),
                    Some(RuntimeRole::AreEqual | RuntimeRole::AreEqualIeee)
                ) || is_allowed_equals_callee(program, kp, s, m);
                if !is_eq_helper {
                    return false;
                }
            }
            _ => return false,
        }
    }

    // 2. Walk CFG from entry.
    let Some(mut cur) = skip_gotos(ir, ir.entry) else {
        return false;
    };

    // Optional step A: `if (this == other) return true;`
    if let Some(blk) = ir.blocks.get(cur.index()) {
        if let Terminator::If {
            cond: cond @ (Cond::Eq | Cond::Ne),
            lhs,
            rhs: Some(rhs),
            then_,
            else_,
        } = blk.term
        {
            if (lhs == this_val && rhs == other_val) || (lhs == other_val && rhs == this_val) {
                let (eq_blk, ne_blk) = if cond == Cond::Eq {
                    (then_, else_)
                } else {
                    (else_, then_)
                };
                if block_returns_const_bool(ir, cur, eq_blk) != Some(true) {
                    return false;
                }
                let Some(next) = skip_gotos(ir, ne_blk) else {
                    return false;
                };
                cur = next;
            }
        }
    }

    // Required step B: `if (!(other instanceof Self)) return false;`
    {
        let Some(blk) = ir.blocks.get(cur.index()) else {
            return false;
        };
        let Terminator::If {
            cond,
            lhs,
            rhs,
            then_,
            else_,
        } = blk.term
        else {
            return false;
        };
        let Some((tested, zero_blk, nonzero_blk)) =
            split_zero_branch(ir, cond, lhs, rhs, then_, else_)
        else {
            return false;
        };
        if !matches!(
            shape::def_op(ir, tested),
            Some(Op::InstanceOf { obj, ty, .. }) if *obj == other_val && *ty == class_ty
        ) {
            return false;
        }
        if block_returns_const_bool(ir, cur, zero_blk) != Some(false) {
            return false;
        }
        let Some(next) = skip_gotos(ir, nonzero_blk) else {
            return false;
        };
        cur = next;
    }

    // Required step C: per-field comparisons in exact `props[0..n]` order.
    let mut visited_steps = BTreeSet::new();
    for (idx, prop) in props.iter().enumerate() {
        let is_last = idx + 1 == props.len();
        if !visited_steps.insert(cur) {
            return false;
        }
        let Some(blk) = ir.blocks.get(cur.index()) else {
            return false;
        };
        match blk.term {
            // Last property may return the boolean result of `areEqual` / `Arrays.equals` /
            // `equals-impl0` directly.
            Terminator::Return(Some(v)) if is_last => {
                if is_field_eq_call(program, kp, s, ir, this_val, &cast_other, prop.field, v) {
                    return true;
                }
                return false;
            }
            Terminator::If {
                cond: cond @ (Cond::Eq | Cond::Ne),
                lhs,
                rhs: Some(rhs),
                then_,
                else_,
            } if is_field_pair(program, ir, this_val, &cast_other, prop.field, lhs, rhs) => {
                // Direct primitive comparison (`this.f == other.f` or `this.f != other.f`).
                let (eq_blk, ne_blk) = if cond == Cond::Eq {
                    (then_, else_)
                } else {
                    (else_, then_)
                };
                if block_returns_const_bool(ir, cur, ne_blk) != Some(false) {
                    return false;
                }
                if is_last {
                    return block_returns_const_bool(ir, cur, eq_blk) == Some(true);
                }
                let Some(next) = skip_gotos(ir, eq_blk) else {
                    return false;
                };
                cur = next;
            }
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            } => {
                let Some((tested, zero_blk, nonzero_blk)) =
                    split_zero_branch(ir, cond, lhs, rhs, then_, else_)
                else {
                    return false;
                };
                if is_field_compare_val(program, s, ir, this_val, &cast_other, prop.field, tested) {
                    // `cmp(this.f, other.f) == 0` -> match on `zero_blk`, mismatch on `nonzero_blk`.
                    if block_returns_const_bool(ir, cur, nonzero_blk) != Some(false) {
                        return false;
                    }
                    if is_last {
                        return block_returns_const_bool(ir, cur, zero_blk) == Some(true);
                    }
                    let Some(next) = skip_gotos(ir, zero_blk) else {
                        return false;
                    };
                    cur = next;
                } else if is_field_eq_call(
                    program,
                    kp,
                    s,
                    ir,
                    this_val,
                    &cast_other,
                    prop.field,
                    tested,
                ) {
                    // `areEqual(this.f, other.f) != 0` -> mismatch on `zero_blk`, match on `nonzero_blk`.
                    if block_returns_const_bool(ir, cur, zero_blk) != Some(false) {
                        return false;
                    }
                    if is_last {
                        return block_returns_const_bool(ir, cur, nonzero_blk) == Some(true);
                    }
                    let Some(next) = skip_gotos(ir, nonzero_blk) else {
                        return false;
                    };
                    cur = next;
                } else if let Some(next_blk) = match_inlined_are_equal_step(
                    ir,
                    cur,
                    tested,
                    zero_blk,
                    nonzero_blk,
                    this_val,
                    &cast_other,
                    prop.field,
                    is_last,
                ) {
                    match next_blk {
                        InlinedStepResult::DoneTrue => return true,
                        InlinedStepResult::Next(n) => {
                            let Some(next) = skip_gotos(ir, n) else {
                                return false;
                            };
                            cur = next;
                        }
                    }
                } else {
                    return false;
                }
            }
            _ => return false,
        }
    }
    false
}

enum InlinedStepResult {
    DoneTrue,
    Next(BlockId),
}

/// Matches R8-inlined `areEqual(a, b)` for one field (`a == null ? b == null : a.equals(b)`).
#[allow(
    clippy::too_many_arguments,
    reason = "CFG step matcher over one IR field pair"
)]
fn match_inlined_are_equal_step(
    ir: &MethodIr,
    cur: BlockId,
    tested: ValueId,
    null_blk: BlockId,
    nonnull_blk: BlockId,
    this_val: ValueId,
    cast_other: &BTreeSet<ValueId>,
    field: FieldId,
    is_last: bool,
) -> Option<InlinedStepResult> {
    let is_this_f = matches!(
        shape::def_op(ir, tested),
        Some(Op::InstanceGet { obj, field: f, .. }) if *obj == this_val && *f == field
    );
    let is_other_f = matches!(
        shape::def_op(ir, tested),
        Some(Op::InstanceGet { obj, field: f, .. }) if cast_other.contains(obj) && *f == field
    );
    if !is_this_f && !is_other_f {
        return None;
    }
    let other_matches = |v: ValueId| match shape::def_op(ir, v) {
        Some(Op::InstanceGet { obj, field: f, .. }) if *f == field => {
            if is_this_f {
                cast_other.contains(obj)
            } else {
                *obj == this_val
            }
        }
        _ => false,
    };

    // Null branch must test `other_f == null` -> true/join when null, false when non-null.
    let nb = skip_gotos(ir, null_blk)?;
    let n_blk = ir.blocks.get(nb.index())?;
    let null_ok_target = match n_blk.term {
        Terminator::If {
            cond,
            lhs,
            rhs,
            then_,
            else_,
        } => {
            let (t2, z2, nz2) = split_zero_branch(ir, cond, lhs, rhs, then_, else_)?;
            if !other_matches(t2) || block_returns_const_bool(ir, nb, nz2) != Some(false) {
                return None;
            }
            if is_last {
                if block_returns_const_bool(ir, nb, z2) != Some(true) {
                    return None;
                }
                None
            } else {
                Some(skip_gotos(ir, z2)?)
            }
        }
        _ => return None,
    };

    // Non-null branch must call `tested.equals(other_f)` -> false when 0, true/join when != 0.
    let nnb = skip_gotos(ir, nonnull_blk)?;
    let nn_blk = ir.blocks.get(nnb.index())?;
    let check_equals_call = |v: ValueId| -> bool {
        matches!(
            shape::def_op(ir, v),
            Some(Op::Invoke { args, .. })
                if matches!(ir.operands_of(*args), [a0, a1] if *a0 == tested && other_matches(*a1))
        )
    };
    let _ = cur;
    match nn_blk.term {
        Terminator::Return(Some(v)) if is_last && check_equals_call(v) => {
            Some(InlinedStepResult::DoneTrue)
        }
        Terminator::If {
            cond,
            lhs,
            rhs,
            then_,
            else_,
        } => {
            let (t3, z3, nz3) = split_zero_branch(ir, cond, lhs, rhs, then_, else_)?;
            if !check_equals_call(t3) || block_returns_const_bool(ir, nnb, z3) != Some(false) {
                return None;
            }
            if is_last {
                (block_returns_const_bool(ir, nnb, nz3) == Some(true))
                    .then_some(InlinedStepResult::DoneTrue)
            } else {
                let join = skip_gotos(ir, nz3)?;
                (null_ok_target == Some(join)).then_some(InlinedStepResult::Next(join))
            }
        }
        _ => None,
    }
}

/// Checks whether `v` is `Op::Compare(this.f, other.f)` or `Double/Float.compare(this.f, other.f)`.
fn is_field_compare_val(
    program: &Program<'_>,
    s: &dexrs_model::Symbols,
    ir: &MethodIr,
    this_val: ValueId,
    cast_other: &BTreeSet<ValueId>,
    field: FieldId,
    v: ValueId,
) -> bool {
    match shape::def_op(ir, v) {
        Some(Op::Compare { lhs, rhs, .. }) => {
            is_field_pair(program, ir, this_val, cast_other, field, *lhs, *rhs)
        }
        Some(Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        }) => {
            let cdesc = s.type_desc(s.method(*m).class);
            let name = shape::name(program, *m);
            let is_cmp =
                name == "compare" && matches!(cdesc, "Ljava/lang/Double;" | "Ljava/lang/Float;");
            if !is_cmp {
                return false;
            }
            matches!(
                ir.operands_of(*args),
                [a0, a1] if is_field_pair(program, ir, this_val, cast_other, field, *a0, *a1)
            )
        }
        _ => false,
    }
}

/// Checks whether `v` is an equality helper call comparing `this.f` and `other.f`.
#[allow(
    clippy::too_many_arguments,
    reason = "helper checking one field equality call"
)]
fn is_field_eq_call(
    program: &Program<'_>,
    kp: &KotlinProgram,
    s: &dexrs_model::Symbols,
    ir: &MethodIr,
    this_val: ValueId,
    cast_other: &BTreeSet<ValueId>,
    field: FieldId,
    v: ValueId,
) -> bool {
    let Some(Op::Invoke {
        target: InvokeTarget::Method(m),
        args,
        ..
    }) = shape::def_op(ir, v)
    else {
        return false;
    };
    let is_eq = matches!(
        kp.runtime().role_of_method(*m),
        Some(RuntimeRole::AreEqual | RuntimeRole::AreEqualIeee)
    ) || is_allowed_equals_callee(program, kp, s, *m);
    if !is_eq {
        return false;
    }
    matches!(
        ir.operands_of(*args),
        [a0, a1] if is_field_pair(program, ir, this_val, cast_other, field, *a0, *a1)
    )
}

fn is_allowed_equals_callee(
    program: &Program<'_>,
    kp: &KotlinProgram,
    s: &dexrs_model::Symbols,
    m: MethodId,
) -> bool {
    let sym = s.method(m);
    let name = shape::name(program, m);
    let cdesc = s.type_desc(sym.class);
    let pdesc = shape::proto_desc(program, m);
    match (name, pdesc.as_str()) {
        ("equals", "(Ljava/lang/Object;)Z" | "(Ljava/lang/Object;Ljava/lang/Object;)Z") => true,
        ("compare", "(DD)I") if cdesc == "Ljava/lang/Double;" => true,
        ("compare", "(FF)I") if cdesc == "Ljava/lang/Float;" => true,
        ("equals", _) if cdesc == "Ljava/util/Arrays;" => true,
        // Value-class `equals-impl0` or `equals-impl` static helpers (including R8-renamed).
        (n, _) if n.starts_with("equals-impl") => true,
        ("valueOf", _)
            if matches!(
                cdesc,
                "Ljava/lang/Integer;"
                    | "Ljava/lang/Long;"
                    | "Ljava/lang/Float;"
                    | "Ljava/lang/Double;"
                    | "Ljava/lang/Boolean;"
                    | "Ljava/lang/Byte;"
                    | "Ljava/lang/Short;"
                    | "Ljava/lang/Character;"
            ) =>
        {
            true
        }
        _ => is_value_class_static_helper(program, kp, s, m, true),
    }
}

/// Checks whether `m` is an R8-renamed `equals-impl0(T, T)Z` (`is_equals = true`) or
/// `hashCode-impl(T)I` (`is_equals = false`) static helper on a `@JvmInline value class`.
fn is_value_class_static_helper(
    program: &Program<'_>,
    kp: &KotlinProgram,
    s: &dexrs_model::Symbols,
    m: MethodId,
    is_equals: bool,
) -> bool {
    let Some((cdef, idx)) = program.method_def(m) else {
        return false;
    };
    if !cdef
        .methods
        .get(idx)
        .is_some_and(|md| md.access.is_static())
    {
        return false;
    }
    let is_val_cls = matches!(
        kp.metadata(cdef.id).map(|mt| &mt.metadata),
        Some(KotlinMetadata::Class(kc)) if kc.flags.is_value()
    );
    if !is_val_cls {
        return false;
    }
    let Some(proto) = s.get_proto(s.method(m).proto) else {
        return false;
    };
    if is_equals {
        proto.params.len() == 2
            && proto.params.first() == proto.params.get(1)
            && s.type_desc(proto.ret) == "Z"
    } else {
        proto.params.len() == 1 && s.type_desc(proto.ret) == "I"
    }
}

/// Checks whether `ir` matches kotlinc's generated `data class` `hashCode()I` over `props`
/// in exact primary-property order with `* 31 +` accumulation.
fn ir_is_data_hash_code(
    program: &Program<'_>,
    kp: &KotlinProgram,
    ir: &MethodIr,
    props: &[PrimaryPropInfo],
) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 1 || props.is_empty() {
        return false;
    }
    let s = program.symbols();
    let Some(&this_val) = ir.params.first() else {
        return false;
    };
    let prop_fields: BTreeSet<FieldId> = props.iter().map(|p| p.field).collect();

    // 1. Instruction whitelist: pure hash computation over primary property fields only.
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. }
            | Op::Phi { .. }
            | Op::Unary { .. }
            | Op::Binary {
                op: BinOp::Mul | BinOp::Add | BinOp::Xor | BinOp::Ushr,
                ..
            } => {}
            Op::InstanceGet { obj, field, .. } => {
                if obj != this_val || !prop_fields.contains(&field) {
                    return false;
                }
            }
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let name = shape::name(program, m);
                let cdesc = s.type_desc(s.method(m).class);
                let ok = name == "hashCode"
                    || name.starts_with("hashCode-impl")
                    || (cdesc == "Ljava/lang/Double;" && name == "doubleToLongBits")
                    || (cdesc == "Ljava/lang/Float;" && name == "floatToIntBits")
                    || is_value_class_static_helper(program, kp, s, m, false);
                if !ok {
                    return false;
                }
            }
            _ => return false,
        }
    }

    // 2. Return value(s): single returned value peeling `acc * 31 + hash(props[i])` backwards, or
    //    (for a single nullable reference property split by R8 into two return blocks)
    //    `if (this.f == null) return 0; return this.f.hashCode();`.
    let returned: Vec<ValueId> = shape::returned(ir).collect();
    if props.len() == 1 {
        if let &[r0, r1] = returned.as_slice() {
            let Some(first_prop) = props.first() else {
                return false;
            };
            let is_zero = |x: ValueId| {
                matches!(
                    shape::def_op(ir, x),
                    Some(Op::Const {
                        value: ConstValue::I32(0),
                        ..
                    })
                )
            };
            let all_ifs_test_field = ir.blocks.iter().all(|b| match b.term {
                Terminator::If { lhs, rhs: None, .. } => matches!(
                    shape::def_op(ir, lhs),
                    Some(Op::InstanceGet { obj, field, .. })
                        if *obj == this_val && *field == first_prop.field
                ),
                Terminator::If { .. } | Terminator::Switch { .. } | Terminator::Throw(_) => false,
                _ => true,
            });
            return all_ifs_test_field
                && ((is_zero(r0)
                    && is_field_hash_expr(program, kp, s, ir, this_val, first_prop.field, r1))
                    || (is_zero(r1)
                        && is_field_hash_expr(
                            program,
                            kp,
                            s,
                            ir,
                            this_val,
                            first_prop.field,
                            r0,
                        )));
        }
    }
    let &[mut cur_v] = returned.as_slice() else {
        return false;
    };

    for prop in props.iter().skip(1).rev() {
        let Some(Op::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        }) = shape::def_op(ir, cur_v)
        else {
            return false;
        };
        if let Some(prev) = match_mul_31(ir, *lhs) {
            if is_field_hash_expr(program, kp, s, ir, this_val, prop.field, *rhs) {
                cur_v = prev;
                continue;
            }
        }
        if let Some(prev) = match_mul_31(ir, *rhs) {
            if is_field_hash_expr(program, kp, s, ir, this_val, prop.field, *lhs) {
                cur_v = prev;
                continue;
            }
        }
        return false;
    }

    let Some(first_prop) = props.first() else {
        return false;
    };
    is_field_hash_expr(program, kp, s, ir, this_val, first_prop.field, cur_v)
}

fn match_mul_31(ir: &MethodIr, v: ValueId) -> Option<ValueId> {
    let Some(Op::Binary {
        op: BinOp::Mul,
        lhs,
        rhs,
        ..
    }) = shape::def_op(ir, v)
    else {
        return None;
    };
    if matches!(
        shape::def_op(ir, *rhs),
        Some(Op::Const {
            value: ConstValue::I32(31),
            ..
        })
    ) {
        return Some(*lhs);
    }
    if matches!(
        shape::def_op(ir, *lhs),
        Some(Op::Const {
            value: ConstValue::I32(31),
            ..
        })
    ) {
        return Some(*rhs);
    }
    None
}

fn is_field_hash_expr(
    program: &Program<'_>,
    kp: &KotlinProgram,
    s: &dexrs_model::Symbols,
    ir: &MethodIr,
    this_val: ValueId,
    field: FieldId,
    v: ValueId,
) -> bool {
    let is_this_f = |x: ValueId| {
        matches!(
            shape::def_op(ir, x),
            Some(Op::InstanceGet { obj, field: f, .. }) if *obj == this_val && *f == field
        )
    };
    // Direct `int`/`short`/`byte`/`char` field read.
    if is_this_f(v) {
        return true;
    }
    match def_op_or_phi(ir, v) {
        // `Integer/Long/Float/Double/Boolean.hashCode(this.f)`, `this.f.hashCode()`,
        // `Arrays.hashCode(this.f)`, `Float.floatToIntBits(this.f)`, `hashCode-impl(this.f)`.
        Some(Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        }) => {
            let name = shape::name(program, *m);
            let cdesc = s.type_desc(s.method(*m).class);
            let ok_callee = name == "hashCode"
                || name.starts_with("hashCode-impl")
                || (cdesc == "Ljava/lang/Float;" && name == "floatToIntBits")
                || is_value_class_static_helper(program, kp, s, *m, false);
            ok_callee && matches!(ir.operands_of(*args), [a0] if is_this_f(*a0))
        }
        // `(int)(x ^ (x >>> 32))` for `long` or `Double.doubleToLongBits(this.f)`.
        Some(Op::Unary {
            op: UnOp::LongToInt,
            src,
            ..
        }) => is_long_xor_ushr32(program, s, ir, this_val, field, *src),
        // Nullable reference `x == null ? 0 : x.hashCode()` or boolean `b ? 1231 : 1237`.
        Some(Op::Phi { args, .. }) => {
            let &[a0, a1] = ir.operands_of(*args) else {
                return false;
            };
            let is_zero = |x: ValueId| {
                matches!(
                    shape::def_op(ir, x),
                    Some(Op::Const {
                        value: ConstValue::I32(0),
                        ..
                    })
                )
            };
            if (is_zero(a0) && is_field_hash_expr(program, kp, s, ir, this_val, field, a1))
                || (is_zero(a1) && is_field_hash_expr(program, kp, s, ir, this_val, field, a0))
            {
                return true;
            }
            // Boolean inline `b ? 1231 : 1237` (or legacy `b ? 1 : 0`).
            let const_i32 = |x: ValueId| match shape::def_op(ir, x) {
                Some(Op::Const {
                    value: ConstValue::I32(n),
                    ..
                }) => Some(*n),
                _ => None,
            };
            matches!(
                (const_i32(a0), const_i32(a1)),
                (Some(1231), Some(1237))
                    | (Some(1237), Some(1231))
                    | (Some(1), Some(0))
                    | (Some(0), Some(1))
            ) && phi_condition_reads_field(ir, v, this_val, field)
        }
        _ => false,
    }
}

fn phi_condition_reads_field(
    ir: &MethodIr,
    phi_v: ValueId,
    this_val: ValueId,
    field: FieldId,
) -> bool {
    let Some(Def::Inst(iid) | Def::Phi(iid)) = ir.value(phi_v).map(|val| val.def) else {
        return false;
    };
    let Some(phi_blk) = ir.inst(iid).map(|i| i.block) else {
        return false;
    };
    let Some(blk) = ir.blocks.get(phi_blk.index()) else {
        return false;
    };
    // Check immediate or 1-hop predecessor `If` tests `this.field`.
    for p in &blk.preds {
        let mut check_blk = p.block;
        for _ in 0..2 {
            let Some(pb) = ir.blocks.get(check_blk.index()) else {
                break;
            };
            if let Terminator::If { lhs, .. } = pb.term {
                if matches!(
                    shape::def_op(ir, lhs),
                    Some(Op::InstanceGet { obj, field: f, .. })
                        if *obj == this_val && *f == field
                ) {
                    return true;
                }
            }
            if let [only_pred] = pb.preds.as_slice() {
                check_blk = only_pred.block;
            } else {
                break;
            }
        }
    }
    false
}

fn is_long_xor_ushr32(
    program: &Program<'_>,
    s: &dexrs_model::Symbols,
    ir: &MethodIr,
    this_val: ValueId,
    field: FieldId,
    v: ValueId,
) -> bool {
    let Some(Op::Binary {
        op: BinOp::Xor,
        lhs,
        rhs,
        ..
    }) = shape::def_op(ir, v)
    else {
        return false;
    };
    let is_long_src = |x: ValueId| -> bool {
        match shape::def_op(ir, x) {
            Some(Op::InstanceGet { obj, field: f, .. }) => *obj == this_val && *f == field,
            Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            }) => {
                let cdesc = s.type_desc(s.method(*m).class);
                cdesc == "Ljava/lang/Double;"
                    && shape::name(program, *m) == "doubleToLongBits"
                    && ir.operands_of(*args).first().is_some_and(|&a0| {
                        matches!(
                            shape::def_op(ir, a0),
                            Some(Op::InstanceGet { obj, field: f, .. })
                                if *obj == this_val && *f == field
                        )
                    })
            }
            _ => false,
        }
    };
    let is_ushr32 = |x: ValueId, base: ValueId| -> bool {
        matches!(
            shape::def_op(ir, x),
            Some(Op::Binary {
                op: BinOp::Ushr,
                lhs: sl,
                rhs: sr,
                ..
            }) if *sl == base
                && matches!(
                    shape::def_op(ir, *sr),
                    Some(Op::Const {
                        value: ConstValue::I32(32),
                        ..
                    })
                )
        )
    };
    (is_long_src(*lhs) && is_ushr32(*rhs, *lhs)) || (is_long_src(*rhs) && is_ushr32(*lhs, *rhs))
}

#[derive(Debug, PartialEq, Eq)]
enum ToStringPart {
    Lit(String),
    Field(FieldId),
}

/// Checks whether `ir` matches kotlinc's generated `data class` `toString()String` for the
/// printed class simple name and printed property names in EXACT order with closing `")"`
/// (`"SimpleName(a=" + a + ", b=" + b + ")"`).
fn ir_is_data_to_string(
    program: &Program<'_>,
    ir: &MethodIr,
    simple_name: &str,
    props: &[PrimaryPropInfo],
) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 1 || props.is_empty() {
        return false;
    }
    let s = program.symbols();
    let Some(&this_val) = ir.params.first() else {
        return false;
    };
    let prop_fields: BTreeSet<FieldId> = props.iter().map(|p| p.field).collect();

    // 1. Instruction whitelist.
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. } => {}
            Op::NewInstance { ty, .. } => {
                if s.type_desc(ty) != "Ljava/lang/StringBuilder;" {
                    return false;
                }
            }
            Op::InstanceGet { obj, field, .. } => {
                if obj != this_val || !prop_fields.contains(&field) {
                    return false;
                }
            }
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let cdesc = s.type_desc(s.method(m).class);
                let name = shape::name(program, m);
                let ok = (cdesc == "Ljava/lang/StringBuilder;"
                    && matches!(name, "<init>" | "append" | "toString"))
                    || (cdesc == "Ljava/lang/String;" && name == "valueOf")
                    || (cdesc == "Ljava/util/Arrays;" && name == "toString")
                    || name.starts_with("toString-impl");
                if !ok {
                    return false;
                }
            }
            _ => return false,
        }
    }

    // 2. Trace the `StringBuilder` chain in block order to `return sb.toString()`.
    let mut returned = shape::returned(ir);
    let Some(ret_v) = returned.next() else {
        return false;
    };
    if returned.next().is_some() {
        return false;
    }
    let Some(Op::Invoke {
        target: InvokeTarget::Method(to_str_m),
        args: to_str_args,
        ..
    }) = shape::def_op(ir, ret_v)
    else {
        return false;
    };
    if s.type_desc(s.method(*to_str_m).class) != "Ljava/lang/StringBuilder;"
        || shape::name(program, *to_str_m) != "toString"
    {
        return false;
    }
    let Some(&final_sb) = ir.operands_of(*to_str_args).first() else {
        return false;
    };

    // Collect every value that aliases `sb` (`NewInstance(StringBuilder)` and chained `append` returns).
    let mut sb_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut parts: Vec<ToStringPart> = Vec::new();
    let mut saw_to_string = false;

    for blk in &ir.blocks {
        for &iid in &blk.insts {
            let Some(inst) = ir.insts.get(iid.index()) else {
                continue;
            };
            match inst.op {
                Op::NewInstance { dst, ty } if s.type_desc(ty) == "Ljava/lang/StringBuilder;" => {
                    if !sb_vals.is_empty() {
                        return false;
                    }
                    sb_vals.insert(dst);
                }
                Op::Invoke {
                    dst,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } => {
                    let cdesc = s.type_desc(s.method(m).class);
                    let name = shape::name(program, m);
                    let op_args = ir.operands_of(args);
                    if cdesc == "Ljava/lang/StringBuilder;" && name == "<init>" {
                        if !op_args.first().is_some_and(|v| sb_vals.contains(v)) {
                            return false;
                        }
                        if let Some(&arg1) = op_args.get(1) {
                            let Some(part) =
                                to_string_arg_part(program, s, ir, this_val, arg1, false)
                            else {
                                return false;
                            };
                            push_to_string_part(&mut parts, part);
                        }
                    } else if cdesc == "Ljava/lang/StringBuilder;" && name == "append" {
                        if !op_args.first().is_some_and(|v| sb_vals.contains(v)) {
                            return false;
                        }
                        if let Some(d) = dst {
                            sb_vals.insert(d);
                        }
                        let Some(&arg1) = op_args.get(1) else {
                            return false;
                        };
                        let is_char_append = shape::proto_desc(program, m).starts_with("(C)");
                        let Some(part) =
                            to_string_arg_part(program, s, ir, this_val, arg1, is_char_append)
                        else {
                            return false;
                        };
                        push_to_string_part(&mut parts, part);
                    } else if cdesc == "Ljava/lang/StringBuilder;" && name == "toString" {
                        if op_args.first() != Some(&final_sb) || !sb_vals.contains(&final_sb) {
                            return false;
                        }
                        saw_to_string = true;
                    }
                }
                _ => {}
            }
        }
    }
    if !saw_to_string {
        return false;
    }

    // 3. Verify EXACT sequence: `"SimpleName(p0="`, `p0`, `", p1="`, `p1`, ..., `")"`.
    let expected_len = props.len().saturating_mul(2).saturating_add(1);
    if parts.len() != expected_len {
        return false;
    }
    let Some(first_prop) = props.first() else {
        return false;
    };
    let first_prefix = format!("{simple_name}({}=", first_prop.name);
    if parts.first() != Some(&ToStringPart::Lit(first_prefix))
        || parts.get(1) != Some(&ToStringPart::Field(first_prop.field))
    {
        return false;
    }
    for (i, p) in props.iter().enumerate().skip(1) {
        let label = format!(", {}=", p.name);
        if parts.get(i * 2) != Some(&ToStringPart::Lit(label))
            || parts.get(i * 2 + 1) != Some(&ToStringPart::Field(p.field))
        {
            return false;
        }
    }
    parts.last() == Some(&ToStringPart::Lit(")".to_owned()))
}

fn push_to_string_part(parts: &mut Vec<ToStringPart>, part: ToStringPart) {
    if let ToStringPart::Lit(text) = part {
        if let Some(ToStringPart::Lit(prev)) = parts.last_mut() {
            prev.push_str(&text);
            return;
        }
        parts.push(ToStringPart::Lit(text));
    } else {
        parts.push(part);
    }
}

fn to_string_arg_part(
    program: &Program<'_>,
    symbols: &dexrs_model::Symbols,
    ir: &MethodIr,
    this_val: ValueId,
    val: ValueId,
    is_char: bool,
) -> Option<ToStringPart> {
    let unwrapped = unwrap_cast_val(ir, val);
    match def_op_or_phi(ir, unwrapped) {
        Some(Op::Const {
            value: ConstValue::String(sid),
            ..
        }) => symbols
            .get_string(*sid)
            .map(|st| ToStringPart::Lit(st.to_owned())),
        Some(Op::Const {
            value: ConstValue::I32(n),
            ..
        }) if is_char => {
            let ch = u32::try_from(*n).ok().and_then(char::from_u32)?;
            Some(ToStringPart::Lit(ch.to_string()))
        }
        Some(Op::InstanceGet { obj, field, .. }) if *obj == this_val => {
            Some(ToStringPart::Field(*field))
        }
        Some(Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        }) => {
            let cdesc = symbols.type_desc(symbols.method(*m).class);
            let name = shape::name(program, *m);
            let ok = (cdesc == "Ljava/util/Arrays;" && name == "toString")
                || (cdesc == "Ljava/lang/String;" && name == "valueOf")
                || name.starts_with("toString-impl");
            if !ok {
                return None;
            }
            let [arg0] = ir.operands_of(*args) else {
                return None;
            };
            if let Some(Op::InstanceGet { obj, field, .. }) =
                shape::def_op(ir, unwrap_cast_val(ir, *arg0))
            {
                if *obj == this_val {
                    return Some(ToStringPart::Field(*field));
                }
            }
            None
        }
        Some(Op::Phi { args, .. }) => {
            // Nullable value class: `x == null ? "null" : toString-impl(x)`.
            let phi_args = ir.operands_of(*args);
            let mut found_field = None;
            let mut found_null_str = false;
            for &av in phi_args {
                match to_string_arg_part(program, symbols, ir, this_val, av, false) {
                    Some(ToStringPart::Lit(st)) if st == "null" => found_null_str = true,
                    Some(ToStringPart::Field(fid))
                        if found_field.is_none() || found_field == Some(fid) =>
                    {
                        found_field = Some(fid);
                    }
                    _ => return None,
                }
            }
            if found_null_str {
                found_field.map(ToStringPart::Field)
            } else {
                None
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Row 2: `data object`
// ---------------------------------------------------------------------------

struct DataObjectPass;

impl Pass for DataObjectPass {
    fn name(&self) -> &'static str {
        "data object"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let s = program.symbols();
        let aliases = facts.plan.aliases();
        let mut changed = false;

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) else {
                continue;
            };
            if !kc.flags.is_data() || kc.flags.kind() != Some(KmClassKind::Object) {
                continue;
            }
            let Some(c) = unit.class(cid) else { continue };
            let Some(kd) = c.kotlin.as_deref() else {
                continue;
            };
            if kd.kind == KClassKind::DataObject {
                continue;
            }
            if kd.kind != KClassKind::Object {
                // Must first pass `objects::OBJECT` exactness.
                continue;
            }

            let simple_name = aliases.class_name(s, c.ty).simple.into_owned();
            let fq_name = printed_fq_name(s, aliases, c.ty);
            let expected_hash = java_string_hash(&fq_name);

            let mut to_hide: Vec<MethodId> = Vec::new();
            let mut refusal: Option<&'static str> = None;

            for m in c.methods() {
                if m.hidden.is_some()
                    || matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
                {
                    continue;
                }
                let mname = shape::name(program, m.id);
                let pdesc = shape::proto_desc(program, m.id);
                let is_user_written = kp
                    .decl_of_method(m.id)
                    .and_then(|d| kp.index().function(d))
                    .is_some_and(|f| f.flags.kind() == KmMemberKind::Declaration);

                if mname == "equals" && pdesc == "(Ljava/lang/Object;)Z" && !m.access.is_static() {
                    if is_user_written {
                        continue;
                    }
                    if facts
                        .ir(m.id)
                        .is_some_and(|ir| ir_is_data_object_equals(&ir, c.ty))
                    {
                        to_hide.push(m.id);
                    } else {
                        refusal = Some("data object equals body mismatch");
                        break;
                    }
                } else if mname == "hashCode" && pdesc == "()I" && !m.access.is_static() {
                    if is_user_written {
                        continue;
                    }
                    match facts.ir(m.id).and_then(|ir| ir_returns_const_int(&ir)) {
                        Some(h) if h == expected_hash => {
                            to_hide.push(m.id);
                        }
                        Some(_) => {
                            // R8-renamed class keeps its original hash constant: keep printed!
                        }
                        None => {
                            refusal = Some("data object hashCode not constant");
                            break;
                        }
                    }
                } else if mname == "toString"
                    && pdesc == "()Ljava/lang/String;"
                    && !m.access.is_static()
                {
                    if is_user_written {
                        continue;
                    }
                    match facts
                        .ir(m.id)
                        .and_then(|ir| ir_returns_const_string(s, &ir))
                    {
                        Some(st) if st == simple_name => {
                            to_hide.push(m.id);
                        }
                        Some(_) => {
                            // R8-renamed class keeps its original simple name: keep printed!
                        }
                        None => {
                            refusal = Some("data object toString not constant");
                            break;
                        }
                    }
                }
            }

            if let Some(why) = refusal {
                if let Some(cm) = unit.class_mut(cid) {
                    log_once(&mut cm.kotlin_log, "data object", KLog::Refused(why.into()));
                }
                continue;
            }

            if let Some(cm) = unit.class_mut(cid) {
                if let Some(kd) = cm.kotlin.as_deref_mut() {
                    kd.kind = KClassKind::DataObject;
                }
                cm.kotlin_log.push(("data object", KLog::Rewrite));
            }
            for mid in to_hide {
                hide::hide(
                    unit,
                    MemberKey::Method(mid),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::DataMember),
                        MemberKey::Class(cid),
                    ),
                );
            }
            changed = true;
        }
        changed
    }
}

/// Checks whether `ir` matches `this == o || o instanceof Self` (data object's `equals`),
/// verifying exact branch polarity (rejecting inverted `!(o is Self)`).
fn ir_is_data_object_equals(ir: &MethodIr, class_ty: TypeId) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 2 {
        return false;
    }
    let Some(&this_val) = ir.params.first() else {
        return false;
    };
    let Some(&other_val) = ir.params.get(1) else {
        return false;
    };
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } => {}
            Op::InstanceOf { obj, ty, .. } if obj == other_val && ty == class_ty => {}
            Op::CheckCast { ty, .. } if ty == class_ty => {}
            _ => return false,
        }
    }

    let Some(mut cur) = skip_gotos(ir, ir.entry) else {
        return false;
    };

    // Optional `if (this == other) return true;`
    if let Some(blk) = ir.blocks.get(cur.index()) {
        if let Terminator::If {
            cond: cond @ (Cond::Eq | Cond::Ne),
            lhs,
            rhs: Some(rhs),
            then_,
            else_,
        } = blk.term
        {
            if (lhs == this_val && rhs == other_val) || (lhs == other_val && rhs == this_val) {
                let (eq_blk, ne_blk) = if cond == Cond::Eq {
                    (then_, else_)
                } else {
                    (else_, then_)
                };
                if block_returns_const_bool(ir, cur, eq_blk) != Some(true) {
                    return false;
                }
                let Some(next) = skip_gotos(ir, ne_blk) else {
                    return false;
                };
                cur = next;
            }
        }
    }

    let Some(blk) = ir.blocks.get(cur.index()) else {
        return false;
    };
    match blk.term {
        Terminator::Return(Some(v)) => matches!(
            shape::def_op(ir, v),
            Some(Op::InstanceOf { obj, ty, .. }) if *obj == other_val && *ty == class_ty
        ),
        Terminator::If {
            cond,
            lhs,
            rhs,
            then_,
            else_,
        } => {
            let Some((tested, zero_blk, nonzero_blk)) =
                split_zero_branch(ir, cond, lhs, rhs, then_, else_)
            else {
                return false;
            };
            matches!(
                shape::def_op(ir, tested),
                Some(Op::InstanceOf { obj, ty, .. }) if *obj == other_val && *ty == class_ty
            ) && block_returns_const_bool(ir, cur, zero_blk) == Some(false)
                && block_returns_const_bool(ir, cur, nonzero_blk) == Some(true)
        }
        _ => false,
    }
}

fn ir_returns_const_int(ir: &MethodIr) -> Option<i32> {
    if ir_has_handlers(ir) {
        return None;
    }
    let mut found = None;
    for v in shape::returned(ir) {
        let Some(Op::Const {
            value: ConstValue::I32(n),
            ..
        }) = shape::def_op(ir, v)
        else {
            return None;
        };
        match found {
            None => found = Some(*n),
            Some(prev) if prev == *n => {}
            Some(_) => return None,
        }
    }
    if ir
        .insts
        .iter()
        .any(|i| !matches!(i.op, Op::Const { .. } | Op::Phi { .. }))
    {
        return None;
    }
    found
}

fn ir_returns_const_string(s: &dexrs_model::Symbols, ir: &MethodIr) -> Option<String> {
    if ir_has_handlers(ir) {
        return None;
    }
    let mut found: Option<&str> = None;
    for v in shape::returned(ir) {
        let Some(Op::Const {
            value: ConstValue::String(sid),
            ..
        }) = shape::def_op(ir, v)
        else {
            return None;
        };
        let text = s.get_string(*sid)?;
        match found {
            None => found = Some(text),
            Some(prev) if prev == text => {}
            Some(_) => return None,
        }
    }
    if ir
        .insts
        .iter()
        .any(|i| !matches!(i.op, Op::Const { .. } | Op::Phi { .. }))
    {
        return None;
    }
    found.map(str::to_owned)
}

// ---------------------------------------------------------------------------
// Row 3: `value class`
// ---------------------------------------------------------------------------

struct ValueClassPass;

impl Pass for ValueClassPass {
    fn name(&self) -> &'static str {
        "value class"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let s = program.symbols();
        let mut changed = false;
        let mut overrides_cache = OverrideCache::default();

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        for cid in class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(KotlinMetadata::Class(kc)) = kp.metadata(cid).map(|m| &m.metadata) else {
                continue;
            };
            if !kc.flags.is_value() || kc.flags.kind() != Some(KmClassKind::Class) {
                continue;
            }
            if unit
                .class(cid)
                .and_then(|c| c.kotlin.as_deref())
                .is_some_and(|k| k.modifiers.flags.contains(KFlags::VALUE))
            {
                continue;
            }
            if fold_value_class(unit, facts, kp, cid, kc, s, &mut overrides_cache, fuel) {
                changed = true;
            }
        }
        changed
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "value class folding with shared pass context"
)]
fn fold_value_class(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    cid: ClassId,
    kc: &KmClass,
    s: &dexrs_model::Symbols,
    overrides_cache: &mut OverrideCache,
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    let Some(underlying_name) = kc.inline_class_underlying_property_name.as_deref() else {
        return false;
    };
    let Some((prop_idx, km_prop)) = kc
        .properties
        .iter()
        .enumerate()
        .find(|(_, p)| p.name == underlying_name)
    else {
        return false;
    };
    let groups = kp.facts().property_groups(cid);
    let Some(group) = groups.get(prop_idx) else {
        return false;
    };
    let Some(underlying_field) = group.field else {
        return false;
    };

    // Must have a single private `<init>(T)V` constructor.
    let (class_ty, ctor_id, ctor_locals, ctor_p0) = {
        let Some(c) = unit.class(cid) else {
            return false;
        };
        let Some(m) = c
            .methods()
            .find(|m| m.kind == MethodKind::Constructor && m.params.len() == 1)
        else {
            return false;
        };
        let Some(p0) = m.params.first().map(|p| p.local) else {
            return false;
        };
        (c.ty, m.id, m.body.locals.clone(), p0)
    };

    let scope = class_tp_scope(program, kp, cid);
    let fb = unit.field(underlying_field).map(|(_, f)| f.ty.clone());
    let prop_ty = km_to_ktype(s, &scope, &km_prop.return_type, false, fb.as_ref());
    let simple_name = facts
        .plan
        .aliases()
        .class_name(s, class_ty)
        .simple
        .into_owned();

    // Classify and validate every method on the value class before mutating anything.
    let mut hide_methods: Vec<MethodId> = Vec::new();
    let mut demangle_methods: Vec<(MethodId, KmFunction)> = Vec::new();
    let mut ctor_impl_id: Option<MethodId> = None;
    let mut box_impl_id: Option<MethodId> = None;
    let mut unbox_impl_id: Option<MethodId> = None;
    let mut refusal: Option<&'static str> = None;

    if let Some(c) = unit.class(cid) {
        for m in c.methods() {
            if m.hidden.is_some()
                || matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
            {
                continue;
            }
            let name = shape::name(program, m.id);
            if Some(m.id) == group.getter {
                if m.tier >= Tier::Listing
                    || !facts
                        .ir(m.id)
                        .is_some_and(|ir| ir_is_component_n(&ir, underlying_field, None))
                {
                    refusal = Some("value class getter body mismatch");
                    break;
                }
                hide_methods.push(m.id);
                continue;
            }
            if name == "constructor-impl" && m.access.is_static() {
                if m.tier >= Tier::Listing
                    || m.params.len() != 1
                    || !value_ctor_impl_valid(m, &prop_ty, program, kp)
                {
                    refusal = Some("value class constructor-impl body cannot be placed");
                    break;
                }
                ctor_impl_id = Some(m.id);
                hide_methods.push(m.id);
                continue;
            }
            if name == "box-impl" && m.access.is_static() {
                if m.tier >= Tier::Listing
                    || !facts
                        .ir(m.id)
                        .is_some_and(|ir| ir_is_value_box_impl(program, &ir, class_ty, ctor_id))
                {
                    refusal = Some("value class box-impl body mismatch");
                    break;
                }
                box_impl_id = Some(m.id);
                hide_methods.push(m.id);
                continue;
            }
            if name == "unbox-impl" && !m.access.is_static() {
                if m.tier >= Tier::Listing
                    || !facts
                        .ir(m.id)
                        .is_some_and(|ir| ir_is_component_n(&ir, underlying_field, None))
                {
                    refusal = Some("value class unbox-impl body mismatch");
                    break;
                }
                unbox_impl_id = Some(m.id);
                hide_methods.push(m.id);
                continue;
            }
            if name == "equals-impl" && m.access.is_static() {
                if m.tier >= Tier::Listing
                    || !facts.ir(m.id).is_some_and(|ir| {
                        ir_is_value_equals_impl(program, kp, &ir, class_ty, underlying_field)
                    })
                {
                    refusal = Some("value class equals-impl body mismatch");
                    break;
                }
                hide_methods.push(m.id);
                continue;
            }
            if name == "equals-impl0" && m.access.is_static() {
                if m.tier >= Tier::Listing
                    || !facts
                        .ir(m.id)
                        .is_some_and(|ir| ir_is_value_equals_impl0(program, kp, &ir))
                {
                    refusal = Some("value class equals-impl0 body mismatch");
                    break;
                }
                hide_methods.push(m.id);
                continue;
            }
            if name == "hashCode-impl" && m.access.is_static() {
                if m.tier >= Tier::Listing
                    || !facts
                        .ir(m.id)
                        .is_some_and(|ir| ir_is_value_hash_code_impl(program, kp, &ir))
                {
                    refusal = Some("value class hashCode-impl body mismatch");
                    break;
                }
                hide_methods.push(m.id);
                continue;
            }
            if matches!(name, "equals" | "hashCode" | "toString") && !m.access.is_static() {
                if m.tier >= Tier::Listing
                    || !facts.ir(m.id).is_some_and(|ir| {
                        ir_is_value_instance_forwarder(
                            program,
                            &ir,
                            class_ty,
                            underlying_field,
                            name,
                        )
                    })
                {
                    refusal = Some("value class instance forwarder mismatch");
                    break;
                }
                hide_methods.push(m.id);
                continue;
            }
            if name == "toString-impl" && m.access.is_static() {
                let km_fn = kc.functions.iter().find(|f| {
                    f.signature
                        .as_ref()
                        .is_some_and(|sg| sg.name == "toString-impl")
                });
                let is_user_written =
                    km_fn.is_some_and(|f| f.flags.kind() == KmMemberKind::Declaration);
                if is_user_written {
                    if let Some(kf) = km_fn {
                        if m.params.len() == 1 && m.tier <= Tier::Statement {
                            demangle_methods.push((m.id, kf.clone()));
                            continue;
                        }
                    }
                    refusal = Some("value class toString-impl cannot be demangled");
                    break;
                }
                if m.tier >= Tier::Listing
                    || !facts.ir(m.id).is_some_and(|ir| {
                        ir_is_value_to_string_impl(program, &ir, &simple_name, underlying_name)
                    })
                {
                    refusal = Some("value class toString-impl body mismatch");
                    break;
                }
                hide_methods.push(m.id);
                continue;
            }
            if m.access.is_static() {
                if let Some(decl) = kp.decl_of_method(m.id) {
                    if let Some(kf) = kp.index().function(decl) {
                        if kf.value_parameters.is_empty()
                            && m.params.len() == 1
                            && m.tier <= Tier::Statement
                        {
                            demangle_methods.push((m.id, kf.clone()));
                            continue;
                        }
                    }
                }
                refusal = Some("value class has complex mangled members");
                break;
            }
        }
    }

    if let Some(why) = refusal {
        if let Some(cm) = unit.class_mut(cid) {
            log_once(&mut cm.kotlin_log, "value class", KLog::Refused(why.into()));
        }
        return false;
    }

    // Extract any `init { ... }` statements from `constructor-impl` before checking callers.
    let ctor_init_bundle: Option<(Vec<Stmt>, Vec<dexrs_ast::LocalDecl>, dexrs_ast::LocalId)> =
        ctor_impl_id.and_then(|cmid| {
            let (_, cm) = unit.method(cmid)?;
            let p0 = cm.params.first()?.local;
            let stmts = extract_value_ctor_init_stmts(cm, p0, &prop_ty, program, kp)?;
            if stmts.is_empty() {
                None
            } else {
                Some((stmts, cm.body.locals.clone(), p0))
            }
        });
    let has_init_block = ctor_init_bundle.is_some();

    // Verify all callers of hidden / demangled value-class methods across the program:
    // - No external-unit caller may remain targeting `-impl` / `box-impl` / `unbox-impl` /
    //   `constructor-impl` / demangled methods (other units don't rewrite them).
    // - In-unit callers are checked & rewritten; if any call to a hidden/demangled method cannot
    //   be rewritten cleanly, refuse folding so emitted Kotlin stays compilable.
    let hide_set: BTreeSet<MethodId> = hide_methods.iter().copied().collect();
    let demangle_ids: BTreeSet<MethodId> = demangle_methods.iter().map(|(id, _)| *id).collect();
    let mut external_caller = false;
    for &mid in hide_set.iter().chain(demangle_ids.iter()) {
        // `group.getter` on a boxed value class is a valid property getter if no `-impl` calls fail;
        // still require no unrewritable external references to `-impl` methods.
        if Some(mid) == group.getter {
            continue;
        }
        for &cid_ref in facts.plan.decl_refs().of(RefKey::Method(mid)) {
            if cid_ref != cid {
                external_caller = true;
                break;
            }
        }
        if external_caller {
            break;
        }
        for site in program.xrefs_to_method(mid) {
            if hide_set.contains(&site.method) {
                continue;
            }
            let in_this_unit = program
                .method_def(site.method)
                .is_some_and(|(cd, _)| facts.in_unit(cd.id));
            if !in_this_unit {
                external_caller = true;
                break;
            }
        }
        if external_caller {
            break;
        }
    }
    if external_caller {
        if let Some(cm) = unit.class_mut(cid) {
            log_once(
                &mut cm.kotlin_log,
                "value class",
                KLog::Refused("value class -impl method called from another unit".into()),
            );
        }
        return false;
    }

    // Check whether any in-unit non-hidden method calls any `-impl` / `box-impl` / `unbox-impl` /
    // demangled method; if so, verify every call can be rewritten cleanly before committing.
    let tracked_impls: BTreeSet<MethodId> = hide_set
        .iter()
        .copied()
        .filter(|&m| Some(m) != group.getter)
        .chain(demangle_ids.iter().copied())
        .collect();
    let mut unit_probe = unit.clone();
    let pid = prop_id(cid, 0);
    let rewrite_ok = rewrite_in_unit_value_class_calls(
        &mut unit_probe,
        cid,
        class_ty,
        pid,
        ctor_impl_id,
        box_impl_id,
        unbox_impl_id,
        &demangle_ids,
        &tracked_impls,
        &hide_set,
        has_init_block,
        fuel,
    );
    if !rewrite_ok {
        if let Some(cm) = unit.class_mut(cid) {
            log_once(
                &mut cm.kotlin_log,
                "value class",
                KLog::Refused("value class in-unit -impl caller cannot be rewritten".into()),
            );
        }
        return false;
    }
    *unit = unit_probe;

    // Preserve primary constructor visibility from `KmConstructor` metadata.
    let ctor_vis = kc
        .constructors
        .iter()
        .find(|c| !c.flags.is_secondary())
        .map_or(KVisibility::Public, |c| km_visibility(c.flags.visibility()));

    let prop_vis = km_visibility(km_prop.flags.visibility());
    let prop_ast = PropertyAst {
        name: km_prop.name.as_str().into(),
        ty: prop_ty.clone(),
        mutable: false,
        field: Some(underlying_field),
        getter: group.getter,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: None,
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: Vec::new(),
        modifiers: KModifiers {
            visibility: prop_vis,
            modality: Modality::Final,
            flags: KFlags::NONE,
            jvm: Vec::new(),
        },
    };

    if let Some(c) = unit.class_mut(cid) {
        // Strip `@JvmInline` from `c.annotations` so `JvmAnnotation::Inline` prints it once.
        c.annotations
            .retain(|a| s.type_desc(a.ty) != "Lkotlin/jvm/JvmInline;");
        let kd = ensure_class_kotlin(program, kp, c, KClassKind::Class);
        kd.modifiers.flags = kd.modifiers.flags.with(KFlags::VALUE);
        if !kd.modifiers.jvm.contains(&JvmAnnotation::Inline) {
            kd.modifiers.jvm.push(JvmAnnotation::Inline);
        }
        let map = merge_locals(&mut kd.locals, &ctor_locals);
        let Some(&new_p0) = map.get(ctor_p0.index()) else {
            return false;
        };
        if let Some(ld) = kd.locals.get_mut(new_p0.index()) {
            ld.role = LocalRole::Param;
            ld.name_hint = Some(NameHint::Metadata(underlying_name.into()));
            ld.kotlin = Some(KLocal {
                ty: prop_ty.clone(),
                null: prop_ty.null(),
                explicit_type: false,
            });
        }
        kd.properties.clear();
        kd.properties.push(prop_ast);
        kd.primary = Some(PrimaryCtor {
            ctor: ctor_id,
            visibility: ctor_vis,
            params: vec![KParam {
                local: new_p0,
                name: underlying_name.into(),
                ty: prop_ty.clone(),
                default: None,
                vararg: false,
            }],
            property: vec![Some(0)],
            delegation: None,
            jvm: Vec::new(),
        });

        // Place any extracted `constructor-impl` `init { ... }` statements into `kd.init_order`.
        if let Some((mut init_stmts, init_locals, init_p0)) = ctor_init_bundle {
            let mut clean_locals = init_locals;
            for d in &mut clean_locals {
                d.role = LocalRole::Var;
                d.kotlin = None;
            }
            let init_map = merge_locals(&mut kd.locals, &clean_locals);
            remap_stmts_locals(&mut init_stmts, &init_map);
            if let Some(&remapped_p0) = init_map.get(init_p0.index()) {
                let p0_expr = Expr {
                    kind: ExprKind::Local(new_p0),
                    ty: prop_ty.ty.clone(),
                    prov: None,
                };
                substitute_local_in_stmts(&mut init_stmts, remapped_p0, &p0_expr);
            }
            kd.init_order.push(KInit::Block(init_stmts));
        }

        // Demangle single-receiver `-impl` methods into instance methods on `c`.
        for (mid, kf) in demangle_methods {
            if let Some(m) = c.members.iter_mut().find_map(|mem| match mem {
                MemberAst::Method(x) if x.id == mid => Some(x),
                _ => None,
            }) {
                if let Some(p0_local) = m.params.first().map(|p| p.local) {
                    let prop_expr = Expr {
                        kind: ExprKind::PropertyRead {
                            recv: Some(Box::new(Expr {
                                kind: ExprKind::This,
                                ty: JType::class(c.ty),
                                prov: None,
                            })),
                            prop: PropRef::Kotlin(pid),
                        },
                        ty: prop_ty.ty.clone(),
                        prov: None,
                    };
                    substitute_local_in_stmts(&mut m.body.stmts, p0_local, &prop_expr);
                }
                m.params.clear();
                m.kind = MethodKind::Instance;
                m.access = m.access.without(AccessFlags::STATIC);

                let fn_scope = scope.with(&kf.type_parameters);
                let type_params = fun_type_params(s, &fn_scope, m.access, &kf);
                let mut flags = KFlags::NONE;
                if kf.flags.is_inline() {
                    flags = flags.with(KFlags::INLINE);
                }
                if kf.flags.is_infix() {
                    flags = flags.with(KFlags::INFIX);
                }
                if kf.flags.is_operator() {
                    flags = flags.with(KFlags::OPERATOR);
                }
                if kf.flags.is_tailrec() {
                    flags = flags.with(KFlags::TAILREC);
                }
                if kf.flags.is_external() {
                    flags = flags.with(KFlags::EXTERNAL);
                }
                let ret_desc = s
                    .get_proto(s.method(mid).proto)
                    .map_or("", |p| s.type_desc(p.ret));
                let full_desc = format!("(){ret_desc}");
                if overrides_cache
                    .is_override_by_sig(program, kp, c.ty, &kf.name, "", &full_desc, fuel)
                {
                    flags = flags.with(KFlags::OVERRIDE);
                }
                let ret = km_to_ktype(s, &fn_scope, &kf.return_type, m.ret.is_void(), Some(&m.ret));
                let (modality, flags) =
                    jvm_body_modifiers(m.access, km_modality(kf.flags.modality()), flags);
                m.kotlin = Some(Box::new(KotlinFunDecl {
                    name: kf.name.as_str().into(),
                    modifiers: KModifiers {
                        visibility: km_visibility(kf.flags.visibility()),
                        modality,
                        flags,
                        jvm: Vec::new(),
                    },
                    type_params,
                    receiver: None,
                    receiver_local: None,
                    params: Vec::new(),
                    ret,
                }));
            }
        }
        c.kotlin_log.push(("value class", KLog::Rewrite));
    }

    hide::hide(
        unit,
        MemberKey::Method(ctor_id),
        hidden_by(HideKind::DefaultConstructor, MemberKey::Class(cid)),
    );
    hide::hide(
        unit,
        MemberKey::Field(underlying_field),
        hidden_by(
            HideKind::Kotlin(KotlinHide::Accessor(pid)),
            MemberKey::Class(cid),
        ),
    );
    for mid in hide_methods {
        hide::hide(
            unit,
            MemberKey::Method(mid),
            hidden_by(
                HideKind::Kotlin(KotlinHide::DataMember),
                MemberKey::Class(cid),
            ),
        );
    }
    true
}

/// Validates that `constructor-impl` ends with `return p0;`, contains no earlier `return`
/// statements, and never reassigns `p0`.
fn value_ctor_impl_valid(
    m: &MethodAst,
    prop_ty: &KType,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> bool {
    let Some(p0) = m.params.first().map(|p| p.local) else {
        return false;
    };
    extract_value_ctor_init_stmts(m, p0, prop_ty, program, kp).is_some()
}

fn extract_value_ctor_init_stmts(
    m: &MethodAst,
    p0: dexrs_ast::LocalId,
    prop_ty: &KType,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> Option<Vec<Stmt>> {
    let non_comment: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let (last, rest) = non_comment.split_last()?;
    if !matches!(last, Stmt::Return(Some(Expr { kind: ExprKind::Local(l), .. })) if *l == p0) {
        return None;
    }
    let strip_non_null_check = !prop_ty.nullable && !prop_ty.flexible && !prop_ty.ty.is_primitive();
    let mut init_stmts = Vec::new();
    let mut seen_non_check = false;
    for &st in rest {
        if !seen_non_check && strip_non_null_check && is_value_param_null_check(st, p0, program, kp)
        {
            continue;
        }
        seen_non_check = true;
        if stmt_has_return_or_mutates(st, p0) {
            return None;
        }
        init_stmts.push(st.clone());
    }
    Some(init_stmts)
}

fn is_value_param_null_check(
    st: &Stmt,
    p0: dexrs_ast::LocalId,
    program: &Program<'_>,
    kp: &KotlinProgram,
) -> bool {
    let Stmt::Expr(Expr {
        kind:
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(cm),
                args,
                ..
            },
        ..
    }) = st
    else {
        return false;
    };
    if matches!(
        kp.runtime().role_of_method(*cm),
        Some(RuntimeRole::CheckNotNullParameter | RuntimeRole::CheckParameterIsNotNull)
    ) {
        return args
            .first()
            .is_some_and(|a| matches!(a.kind, ExprKind::Local(l) if l == p0));
    }
    if shape::name(program, *cm) == "getClass"
        && shape::proto_desc(program, *cm) == "()Ljava/lang/Class;"
        && args.is_empty()
    {
        return recv
            .as_deref()
            .is_some_and(|r| matches!(r.kind, ExprKind::Local(l) if l == p0));
    }
    false
}

fn stmt_has_return_or_mutates(st: &Stmt, target: dexrs_ast::LocalId) -> bool {
    if let Stmt::Labeled { stmt: inner, .. } = st {
        return stmt_has_return_or_mutates(inner, target);
    }
    let mut bad = matches!(st, Stmt::Return(_));
    walk::stmt_parts(st, &mut |part| match part {
        walk::Part::Stmts(ss) => {
            if ss.iter().any(|s| stmt_has_return_or_mutates(s, target)) {
                bad = true;
            }
        }
        walk::Part::Expr(e) => {
            let w = walk::for_each_expr_in(e, &mut |sub| {
                if let ExprKind::Assign { target: lhs, .. } = &sub.kind {
                    if matches!(lhs.kind, ExprKind::Local(l) if l == target) {
                        bad = true;
                    }
                }
            });
            if w.truncated {
                bad = true;
            }
        }
    });
    bad
}

fn ir_is_value_box_impl(
    program: &Program<'_>,
    ir: &MethodIr,
    class_ty: TypeId,
    ctor_id: MethodId,
) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 1 {
        return false;
    }
    let Some(&p0) = ir.params.first() else {
        return false;
    };
    let mut returned = shape::returned(ir);
    let Some(ret_v) = returned.next() else {
        return false;
    };
    if returned.next().is_some() {
        return false;
    }
    if !matches!(shape::def_op(ir, ret_v), Some(Op::NewInstance { ty, .. }) if *ty == class_ty) {
        return false;
    }
    let mut saw_ctor = false;
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::NewInstance { .. } => {}
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
            } if m == ctor_id
                || (program.symbols().method(m).class == class_ty
                    && shape::name(program, m) == "<init>") =>
            {
                if ir.operands_of(args) != [ret_v, p0] {
                    return false;
                }
                saw_ctor = true;
            }
            _ => return false,
        }
    }
    saw_ctor
}

fn ir_is_value_equals_impl(
    program: &Program<'_>,
    kp: &KotlinProgram,
    ir: &MethodIr,
    class_ty: TypeId,
    underlying_field: FieldId,
) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 2 {
        return false;
    }
    let s = program.symbols();
    let Some(&other_val) = ir.params.get(1) else {
        return false;
    };
    let mut saw_instanceof = false;
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } | Op::Compare { .. } | Op::Unary { .. } => {}
            Op::InstanceOf { obj, ty, .. } if obj == other_val && ty == class_ty => {
                saw_instanceof = true;
            }
            Op::CheckCast { ty, .. } if ty == class_ty => {}
            Op::InstanceGet { field, .. } if field == underlying_field => {}
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let name = shape::name(program, m);
                let ok = name == "unbox-impl"
                    || matches!(
                        kp.runtime().role_of_method(m),
                        Some(RuntimeRole::AreEqual | RuntimeRole::AreEqualIeee)
                    )
                    || is_allowed_equals_callee(program, kp, s, m);
                if !ok {
                    return false;
                }
            }
            _ => return false,
        }
    }
    saw_instanceof
}

fn ir_is_value_equals_impl0(program: &Program<'_>, kp: &KotlinProgram, ir: &MethodIr) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 2 {
        return false;
    }
    let s = program.symbols();
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. } | Op::Phi { .. } | Op::Compare { .. } | Op::Unary { .. } => {}
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let ok = matches!(
                    kp.runtime().role_of_method(m),
                    Some(RuntimeRole::AreEqual | RuntimeRole::AreEqualIeee)
                ) || is_allowed_equals_callee(program, kp, s, m);
                if !ok {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn ir_is_value_hash_code_impl(program: &Program<'_>, kp: &KotlinProgram, ir: &MethodIr) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 1 {
        return false;
    }
    let s = program.symbols();
    for inst in &ir.insts {
        match inst.op {
            Op::Const { .. }
            | Op::Phi { .. }
            | Op::Unary { .. }
            | Op::Binary {
                op: BinOp::Xor | BinOp::Ushr,
                ..
            } => {}
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let name = shape::name(program, m);
                let cdesc = s.type_desc(s.method(m).class);
                let ok = name == "hashCode"
                    || name.starts_with("hashCode-impl")
                    || (cdesc == "Ljava/lang/Double;" && name == "doubleToLongBits")
                    || (cdesc == "Ljava/lang/Float;" && name == "floatToIntBits")
                    || is_value_class_static_helper(program, kp, s, m, false);
                if !ok {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn ir_is_value_to_string_impl(
    program: &Program<'_>,
    ir: &MethodIr,
    simple_name: &str,
    prop_name: &str,
) -> bool {
    if ir_has_handlers(ir) || ir.params.len() != 1 {
        return false;
    }
    let s = program.symbols();
    let Some(&p0) = ir.params.first() else {
        return false;
    };
    let mut parts: Vec<Option<String>> = Vec::new(); // Some(lit) or None (p0)
    let mut saw_sb_to_str = false;
    for blk in &ir.blocks {
        for &iid in &blk.insts {
            let Some(inst) = ir.insts.get(iid.index()) else {
                continue;
            };
            match inst.op {
                Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. } => {}
                Op::NewInstance { ty, .. } if s.type_desc(ty) == "Ljava/lang/StringBuilder;" => {}
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } => {
                    let cdesc = s.type_desc(s.method(m).class);
                    let name = shape::name(program, m);
                    let op_args = ir.operands_of(args);
                    if cdesc == "Ljava/lang/StringBuilder;" && name == "<init>" {
                        if let Some(&arg1) = op_args.get(1) {
                            if let Some(Op::Const {
                                value: ConstValue::String(sid),
                                ..
                            }) = shape::def_op(ir, arg1)
                            {
                                if let Some(st) = s.get_string(*sid) {
                                    parts.push(Some(st.to_owned()));
                                }
                            }
                        }
                    } else if cdesc == "Ljava/lang/StringBuilder;" && name == "append" {
                        let Some(&arg1) = op_args.get(1) else {
                            return false;
                        };
                        let is_char = shape::proto_desc(program, m).starts_with("(C)");
                        let u = unwrap_cast_val(ir, arg1);
                        if u == p0 {
                            parts.push(None);
                        } else if let Some(Op::Const {
                            value: ConstValue::String(sid),
                            ..
                        }) = shape::def_op(ir, u)
                        {
                            parts.push(Some(s.get_string(*sid).unwrap_or("").to_owned()));
                        } else if is_char {
                            if let Some(Op::Const {
                                value: ConstValue::I32(n),
                                ..
                            }) = shape::def_op(ir, u)
                            {
                                if let Some(ch) = u32::try_from(*n).ok().and_then(char::from_u32) {
                                    parts.push(Some(ch.to_string()));
                                } else {
                                    return false;
                                }
                            } else {
                                return false;
                            }
                        } else if let Some(Op::Invoke {
                            target: InvokeTarget::Method(am),
                            args: aargs,
                            ..
                        }) = shape::def_op(ir, u)
                        {
                            let aname = shape::name(program, *am);
                            if (aname == "toString" || aname.starts_with("toString-impl"))
                                && ir.operands_of(*aargs) == [p0]
                            {
                                parts.push(None);
                            } else {
                                return false;
                            }
                        } else {
                            return false;
                        }
                    } else if cdesc == "Ljava/lang/StringBuilder;" && name == "toString" {
                        saw_sb_to_str = true;
                    } else if (cdesc == "Ljava/util/Arrays;" && name == "toString")
                        || name.starts_with("toString-impl")
                    {
                    } else {
                        return false;
                    }
                }
                _ => return false,
            }
        }
    }
    if !saw_sb_to_str {
        return false;
    }
    // Coalesce adjacent literals.
    let mut merged: Vec<Option<String>> = Vec::new();
    for p in parts {
        match (merged.last_mut(), p) {
            (Some(Some(prev)), Some(s_new)) => prev.push_str(&s_new),
            (_, other) => merged.push(other),
        }
    }
    let prefix = format!("{simple_name}({prop_name}=");
    merged == vec![Some(prefix), None, Some(")".to_owned())]
}

fn ir_is_value_instance_forwarder(
    program: &Program<'_>,
    ir: &MethodIr,
    class_ty: TypeId,
    underlying_field: FieldId,
    method_name: &str,
) -> bool {
    if ir_has_handlers(ir) {
        return false;
    }
    let Some(&this_val) = ir.params.first() else {
        return false;
    };
    let expected_impl = format!("{method_name}-impl");
    let mut returned = shape::returned(ir);
    let Some(ret_v) = returned.next() else {
        return false;
    };
    if returned.next().is_some() {
        return false;
    }
    let Some(Op::Invoke {
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(target),
        args,
        ..
    }) = shape::def_op(ir, ret_v)
    else {
        return false;
    };
    if program.symbols().method(*target).class != class_ty
        || shape::name(program, *target) != expected_impl
    {
        return false;
    }
    let op_args = ir.operands_of(*args);
    let Some(&first_arg) = op_args.first() else {
        return false;
    };
    if op_args.len() != ir.params.len() {
        return false;
    }
    let first_ok = matches!(
        shape::def_op(ir, first_arg),
        Some(Op::InstanceGet { obj, field, .. }) if *obj == this_val && *field == underlying_field
    );
    first_ok && op_args.get(1..) == ir.params.get(1..)
}

/// Attempts to rewrite all in-unit calls to a value class's `-impl` / `box-impl` / `unbox-impl` /
/// demangled methods. Returns `true` ONLY when zero unrewritten calls to `tracked_impls` remain
/// in any non-hidden method of `unit`.
#[allow(
    clippy::too_many_arguments,
    reason = "in-unit value class call-site rewriter"
)]
fn rewrite_in_unit_value_class_calls(
    unit: &mut UnitAst,
    cid: ClassId,
    class_ty: TypeId,
    pid: PropertyId,
    ctor_impl: Option<MethodId>,
    box_impl: Option<MethodId>,
    unbox_impl: Option<MethodId>,
    demangle_ids: &BTreeSet<MethodId>,
    tracked_impls: &BTreeSet<MethodId>,
    hide_set: &BTreeSet<MethodId>,
    has_init_block: bool,
    fuel: &mut Fuel,
) -> bool {
    // 1. Rewrite direct expression compositions across the unit:
    //    - `box-impl(constructor-impl(x))` -> `New(Self, [x])`
    //    - `box-impl(x)` (when no `init` block) -> `New(Self, [x])`
    //    - `unbox-impl(e)` -> `e.value`
    //    - `demangled-impl(unbox-impl(e))` -> `e.demangled()`
    //    - `demangled-impl(constructor-impl(x))` -> `New(Self, [x]).demangled()`
    let _ = rewrite_all_unit_exprs_fuel(unit, fuel, &mut |e| {
        let ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            kind,
            args,
            ..
        } = &mut e.kind
        else {
            return false;
        };
        if Some(*m) == box_impl && *kind == InvokeKind::Static && args.len() == 1 {
            let arg0 = args.remove(0);
            let inner_arg = match arg0.kind {
                ExprKind::Call {
                    target: InvokeTarget::Method(inner_m),
                    kind: InvokeKind::Static,
                    mut args,
                    ..
                } if Some(inner_m) == ctor_impl && args.len() == 1 => args.remove(0),
                _ if !has_init_block => arg0,
                other => {
                    // Cannot strip `box-impl(x)` when `init` block exists without knowing `x` was
                    // constructed via `constructor-impl`. Restore and fail later check.
                    args.push(Expr {
                        kind: other,
                        ty: arg0.ty,
                        prov: arg0.prov,
                    });
                    return false;
                }
            };
            e.kind = ExprKind::New {
                ty: JType::class(class_ty),
                outer: None,
                args: vec![inner_arg],
                body: None,
                ctor: None,
            };
            e.ty = JType::class(class_ty);
            return true;
        }
        if Some(*m) == unbox_impl && *kind != InvokeKind::Static && args.is_empty() {
            if let Some(r) = recv.take() {
                e.kind = ExprKind::PropertyRead {
                    recv: Some(r),
                    prop: PropRef::Kotlin(pid),
                };
                return true;
            }
        }
        if demangle_ids.contains(m) && *kind == InvokeKind::Static && args.len() == 1 {
            let arg0 = args.remove(0);
            let new_recv = match arg0.kind {
                ExprKind::Call {
                    target: InvokeTarget::Method(inner_m),
                    kind: InvokeKind::Static,
                    mut args,
                    ..
                } if Some(inner_m) == ctor_impl && args.len() == 1 => {
                    let x = args.remove(0);
                    Some(Box::new(Expr {
                        kind: ExprKind::New {
                            ty: JType::class(class_ty),
                            outer: None,
                            args: vec![x],
                            body: None,
                            ctor: None,
                        },
                        ty: JType::class(class_ty),
                        prov: arg0.prov,
                    }))
                }
                ExprKind::PropertyRead {
                    recv: Some(r),
                    prop: PropRef::Kotlin(p),
                } if p == pid => Some(r),
                other => {
                    args.push(Expr {
                        kind: other,
                        ty: arg0.ty,
                        prov: arg0.prov,
                    });
                    return false;
                }
            };
            if let Some(r) = new_recv {
                *recv = Some(r);
                *kind = InvokeKind::Virtual;
                return true;
            }
        }
        false
    });

    // 2. Verify zero calls to `tracked_impls` remain in any non-hidden member (except `cid`'s own
    //    methods being hidden in `hide_set`).
    let mut dangling = false;
    for c in &unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for m in c.methods() {
            if m.hidden.is_some() || (c.id == cid && hide_set.contains(&m.id)) {
                continue;
            }
            let w = walk::for_each_expr(&m.body.stmts, &mut |e| {
                if let ExprKind::Call {
                    target: InvokeTarget::Method(target),
                    kind,
                    ..
                } = &e.kind
                {
                    if tracked_impls.contains(target)
                        && (*kind == InvokeKind::Static || !demangle_ids.contains(target))
                    {
                        dangling = true;
                    }
                }
            });
            if w.truncated || dangling {
                return false;
            }
        }
        if let Some(kd) = c.kotlin.as_deref() {
            for p in &kd.properties {
                for expr in p.init.iter().chain(p.delegate.iter()) {
                    let w = walk::for_each_expr_in(expr, &mut |e| {
                        if let ExprKind::Call {
                            target: InvokeTarget::Method(target),
                            kind,
                            ..
                        } = &e.kind
                        {
                            if tracked_impls.contains(target)
                                && (*kind == InvokeKind::Static || !demangle_ids.contains(target))
                            {
                                dangling = true;
                            }
                        }
                    });
                    if w.truncated || dangling {
                        return false;
                    }
                }
            }
            for item in &kd.init_order {
                if let KInit::Block(ss) = item {
                    let w = walk::for_each_expr(ss, &mut |e| {
                        if let ExprKind::Call {
                            target: InvokeTarget::Method(target),
                            kind,
                            ..
                        } = &e.kind
                        {
                            if tracked_impls.contains(target)
                                && (*kind == InvokeKind::Static || !demangle_ids.contains(target))
                            {
                                dangling = true;
                            }
                        }
                    });
                    if w.truncated || dangling {
                        return false;
                    }
                }
            }
        }
    }
    !dangling
}

fn log_once(log: &mut Vec<(&'static str, KLog)>, pass: &'static str, entry: KLog) {
    if !log.iter().any(|(p, e)| *p == pass && *e == entry) {
        log.push((pass, entry));
    }
}
