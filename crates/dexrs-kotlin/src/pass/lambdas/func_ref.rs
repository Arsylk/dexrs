//! `docs/KOTLIN.md` §4.3 "function reference" row (`Class` pass): folds subclasses of
//! `FunctionReferenceImpl`, `AdaptedFunctionReference`, `FunInterfaceConstructorReference`,
//! and `PropertyReference*Impl` (and direct `PropertyReference*Impl` creations) into
//! `ExprKind::CallableRef { origin: Some(class), .. }`.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, CtorKind, Expr, ExprKind, HiddenReason, HideKind, JType, KBlock, KLog, KotlinHide,
    Literal, MemberAst, MemberKey, MethodAst, MethodKind, PropRef, PropertyId, RefTarget, Stmt,
    UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, RefKey, UnitFacts, printed_refs};
use dexrs_ir::{ConstValue, Fuel, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{ClassId, FieldId, MethodId, TypeId};

use super::fold::{
    ChildMut, MAX_DEPTH, const_i64, find_instance_field, for_each_expr_child_mut, kotlin_plan,
    visit_stmt_children_mut, visit_stmt_exprs_mut,
};

/// The `function reference` pass (`docs/KOTLIN.md` §4.3).
pub(crate) struct FunctionReferencePass;

/// Registered instance.
pub(crate) static FUNCTION_REFERENCE: FunctionReferencePass = FunctionReferencePass;

impl Pass for FunctionReferencePass {
    fn name(&self) -> &'static str {
        "function reference"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(kp) = kotlin_plan(facts) else {
            return false;
        };
        let ref_classes: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| {
                c.id != unit.top
                    && (c.hidden.is_none()
                        || c.hidden
                            .as_ref()
                            .is_some_and(|h| matches!(h.why, HideKind::Anonymous)))
                    && kp.program.facts().function_references().contains(&c.id)
            })
            .map(|c| c.id)
            .collect();

        if ref_classes.is_empty() {
            return false;
        }

        // Resolve all candidate reference classes up front so replacement and remaining-reference
        // checks run in a single O(S) pass across the unit instead of O(N * S).
        let mut resolved: BTreeMap<ClassId, ResolvedRef> = BTreeMap::new();
        let mut by_instance_field: BTreeMap<FieldId, ClassId> = BTreeMap::new();
        let mut by_class_ty: BTreeMap<TypeId, ClassId> = BTreeMap::new();

        for cid in ref_classes {
            if fuel.consume(1).is_err() {
                break;
            }
            let Some(class_ast) = unit.class(cid) else {
                continue;
            };
            let class_ty = class_ast.ty;
            let instance_field = find_instance_field(unit, cid, facts);

            let Some(spec) = parse_ref_ctor(class_ast, facts) else {
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push((
                        "function reference",
                        KLog::Refused("unrecognised reference constructor".into()),
                    ));
                }
                continue;
            };

            let Some(target) = resolve_ref_target(unit, class_ast, facts, &spec) else {
                if let Some(c) = unit.class_mut(cid) {
                    c.kotlin_log.push((
                        "function reference",
                        KLog::Refused("reference target unresolved or renamed".into()),
                    ));
                }
                continue;
            };

            let ref_ty = class_ast
                .interfaces
                .first()
                .cloned()
                .unwrap_or_else(|| JType::class(class_ty));

            if let Some(f) = instance_field {
                if spec.recv_param.is_none() {
                    by_instance_field.insert(f, cid);
                }
            }
            by_class_ty.insert(class_ty, cid);
            resolved.insert(
                cid,
                ResolvedRef {
                    class_ty,
                    spec,
                    target,
                    ref_ty,
                },
            );
        }

        if resolved.is_empty() {
            return false;
        }

        // Single pass across all non-hidden classes in the unit to replace all resolved
        // reference sites simultaneously.
        let mut replaced_counts: BTreeMap<ClassId, usize> = BTreeMap::new();
        for c in &mut unit.classes {
            if c.hidden.is_some() || resolved.contains_key(&c.id) {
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
                    break;
                }
                let mut retyped: BTreeSet<ClassId> = BTreeSet::new();
                {
                    let mut replacer = MultiRefReplacer {
                        resolved: &resolved,
                        by_instance_field: &by_instance_field,
                        by_class_ty: &by_class_ty,
                        replaced_counts: &mut replaced_counts,
                        retyped: &mut retyped,
                    };
                    replacer.stmts(&mut m.body.stmts, 0);
                }
                if !retyped.is_empty() {
                    for decl in &mut m.body.locals {
                        if let Some(ty) = decl.ty.class_id() {
                            if let Some(&cid) = by_class_ty.get(&ty) {
                                if retyped.contains(&cid) {
                                    if let Some(rr) = resolved.get(&cid) {
                                        decl.ty = rr.ref_ty.clone();
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let replaced_cids: Vec<ClassId> = replaced_counts
            .iter()
            .filter_map(|(&cid, &cnt)| (cnt > 0).then_some(cid))
            .collect();
        if replaced_cids.is_empty() {
            return false;
        }

        // Speculatively hide all eligible replaced reference classes, run `printed_refs` once
        // (iterating only if any class had to be unhidden), and log rewrites.
        let mut prev_hidden: BTreeMap<ClassId, Option<HiddenReason>> = BTreeMap::new();
        for &cid in &replaced_cids {
            if let Some(rr) = resolved.get(&cid) {
                if facts.all_refs_in_unit(RefKey::Class(rr.class_ty)) {
                    if let Some(c) = unit.class_mut(cid) {
                        prev_hidden.insert(cid, c.hidden.clone());
                        c.hidden =
                            Some(HiddenReason::new(HideKind::Kotlin(KotlinHide::LambdaClass)));
                    }
                }
            }
        }
        if !prev_hidden.is_empty() {
            loop {
                let refs = printed_refs(unit, facts.symbols());
                let mut restored_any = false;
                let pending: Vec<ClassId> = prev_hidden.keys().copied().collect();
                for cid in pending {
                    if refs.truncated || refs.refers_to(unit, MemberKey::Class(cid)) {
                        if let Some(old) = prev_hidden.remove(&cid) {
                            if let Some(c) = unit.class_mut(cid) {
                                c.hidden = old;
                            }
                            restored_any = true;
                        }
                    }
                }
                if !restored_any || prev_hidden.is_empty() {
                    break;
                }
            }
        }

        for cid in replaced_cids {
            if let Some(c) = unit.class_mut(cid) {
                c.kotlin_log.push(("function reference", KLog::Rewrite));
            }
        }
        true
    }
}

/// Extracted metadata from a `FunctionReferenceImpl` / `PropertyReference*Impl` subclass ctor.
struct RefSpec {
    owner: TypeId,
    name: String,
    jvm_sig: String,
    /// Constructor parameter index holding the bound receiver, if this is a bound reference.
    recv_param: Option<usize>,
    /// Superconstructor argument index holding the bound receiver (used when `COMMON`'s
    /// `anonymous` pass already rewrote `New { body: Some(cid), args }` to pass super-ctor args).
    super_recv_idx: Option<usize>,
    /// Total superconstructor argument count.
    super_args_len: usize,
    /// Total constructor parameter count.
    ctor_params: usize,
    /// Whether the reference's superclass is a property reference rather than a function ref.
    is_property_ref: bool,
}

struct ResolvedRef {
    class_ty: TypeId,
    spec: RefSpec,
    target: RefTarget,
    ref_ty: JType,
}

fn parse_ref_ctor(class: &ClassAst, facts: &UnitFacts<'_>) -> Option<RefSpec> {
    let class_is_anon_hidden = class
        .hidden
        .as_ref()
        .is_some_and(|h| matches!(h.why, HideKind::Anonymous));
    let ctors: Vec<&MethodAst> = class
        .methods()
        .filter(|m| {
            m.kind == MethodKind::Constructor
                && (m.hidden.is_none()
                    || (class_is_anon_hidden
                        && m.hidden
                            .as_ref()
                            .is_some_and(|h| matches!(h.why, HideKind::Anonymous))))
        })
        .collect();
    let [ctor] = ctors.as_slice() else {
        return None;
    };
    let super_desc = class
        .superclass
        .as_ref()
        .and_then(JType::class_id)
        .map_or("", |t| facts.symbols().type_desc(t));
    let is_property_ref = super_desc.contains("PropertyReference")
        || (!class.methods().any(|m| {
            !m.access.is_static()
                && !matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
                && {
                    let n = facts
                        .symbols()
                        .get_method(m.id)
                        .and_then(|s| facts.symbols().get_string(s.name))
                        .unwrap_or("");
                    n == "invoke"
                }
        }) && class.methods().any(|m| {
            !m.access.is_static()
                && !matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
                && {
                    let n = facts
                        .symbols()
                        .get_method(m.id)
                        .and_then(|s| facts.symbols().get_string(s.name))
                        .unwrap_or("");
                    n == "get"
                }
        }));

    // Try AST first, then fall back to IR (handles R8 local temporaries before `super(...)`).
    if let Some(spec) = parse_ref_ctor_ast(ctor, is_property_ref) {
        return Some(spec);
    }
    let ir = facts.ir(ctor.id)?;
    parse_ref_ctor_ir(&ir, ctor.params.len(), is_property_ref, facts)
}

fn parse_ref_ctor_ast(ctor: &MethodAst, is_property_ref: bool) -> Option<RefSpec> {
    let ctor_call = ctor.body.stmts.iter().find_map(|s| match s {
        Stmt::CtorCall {
            kind: CtorKind::Super,
            outer: None,
            args,
            ..
        } => Some(args.as_slice()),
        _ => None,
    })?;
    let split = ctor_call.len().checked_sub(4)?;
    if ctor_call.len() > 6 {
        return None;
    }
    let (head, tail) = ctor_call.split_at(split);
    let [owner_e, name_e, sig_e, flags_e] = tail else {
        return None;
    };
    let ExprKind::ClassLit(owner_jty) = &owner_e.kind else {
        return None;
    };
    let owner = owner_jty.class_id()?;
    let ExprKind::Lit(Literal::Str(name_js)) = &name_e.kind else {
        return None;
    };
    let ExprKind::Lit(Literal::Str(sig_js)) = &sig_e.kind else {
        return None;
    };
    let _flags = const_i64(flags_e)?;
    let name = name_js.to_string_lossy();
    let jvm_sig = sig_js.to_string_lossy();

    let (recv_param, super_recv_idx) = match head {
        [] => (None, None),
        [a] => {
            if const_i64(a).is_some() {
                (None, None)
            } else if let ExprKind::Local(l) = a.kind {
                (
                    Some(ctor.params.iter().position(|p| p.local == l)?),
                    Some(0),
                )
            } else {
                return None;
            }
        }
        [a, b] => {
            const_i64(a)?;
            let ExprKind::Local(l) = b.kind else {
                return None;
            };
            (
                Some(ctor.params.iter().position(|p| p.local == l)?),
                Some(1),
            )
        }
        _ => return None,
    };

    Some(RefSpec {
        owner,
        name,
        jvm_sig,
        recv_param,
        super_recv_idx,
        super_args_len: ctor_call.len(),
        ctor_params: ctor.params.len(),
        is_property_ref,
    })
}

fn parse_ref_ctor_ir(
    ir: &MethodIr,
    ctor_params: usize,
    is_property_ref: bool,
    facts: &UnitFacts<'_>,
) -> Option<RefSpec> {
    let s = facts.symbols();
    for inst in &ir.insts {
        let Op::Invoke {
            kind: dexrs_ir::InvokeKind::Direct,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        else {
            continue;
        };
        let sym = s.method(m);
        if s.get_string(sym.name) != Some("<init>") {
            continue;
        }
        let ops = ir.operands_of(args);
        // ops[0] is `this`, ops[1..] are super constructor arguments.
        let super_args = ops.get(1..)?;
        let split = super_args.len().checked_sub(4)?;
        if super_args.len() > 6 {
            continue;
        }
        let (head, tail) = super_args.split_at(split);
        let [owner_v, name_v, sig_v, flags_v] = tail else {
            continue;
        };
        let owner = ir_const_class(ir, *owner_v)?;
        let name = ir_const_string(ir, *name_v, facts)?;
        let jvm_sig = ir_const_string(ir, *sig_v, facts)?;
        let _flags = ir_const_i64(ir, *flags_v)?;

        let (recv_param, super_recv_idx) = match head {
            [] => (None, None),
            [a] => {
                if ir_const_i64(ir, *a).is_some() {
                    (None, None)
                } else {
                    // `ir.params[0]` is `this`; constructor params are `ir.params[1..]`.
                    let pos = ir.params.iter().skip(1).position(|&p| p == *a)?;
                    (Some(pos), Some(0))
                }
            }
            [a, b] => {
                ir_const_i64(ir, *a)?;
                let pos = ir.params.iter().skip(1).position(|&p| p == *b)?;
                (Some(pos), Some(1))
            }
            _ => continue,
        };

        return Some(RefSpec {
            owner,
            name,
            jvm_sig,
            recv_param,
            super_recv_idx,
            super_args_len: super_args.len(),
            ctor_params,
            is_property_ref,
        });
    }
    None
}

fn ir_def_op(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    let idx = ir.value(v)?.def.inst()?;
    Some(&ir.inst(idx)?.op)
}

fn ir_const_class(ir: &MethodIr, v: ValueId) -> Option<TypeId> {
    match ir_def_op(ir, v)? {
        Op::Const {
            value: ConstValue::Class(t),
            ..
        } => Some(*t),
        _ => None,
    }
}

fn ir_const_string(ir: &MethodIr, v: ValueId, facts: &UnitFacts<'_>) -> Option<String> {
    let units = ir.const_string(facts.symbols(), v)?;
    Some(String::from_utf16_lossy(&units))
}

fn ir_const_i64(ir: &MethodIr, v: ValueId) -> Option<i64> {
    match ir_def_op(ir, v)? {
        Op::Const {
            value: ConstValue::I32(n),
            ..
        } => Some(i64::from(*n)),
        Op::Const {
            value: ConstValue::I64(n),
            ..
        } => Some(*n),
        _ => None,
    }
}

/// Resolves `(spec.owner, spec.name, spec.jvm_sig)` to a [`RefTarget`] under `docs/KOTLIN.md`
/// §4.3's exactness rule: the member must resolve in the program or the class set, and its
/// printed name must equal `spec.name`.
fn resolve_ref_target(
    unit: &UnitAst,
    class: &ClassAst,
    facts: &UnitFacts<'_>,
    spec: &RefSpec,
) -> Option<RefTarget> {
    let paren = spec.jvm_sig.find('(')?;
    let (jvm_name, proto_desc) = spec.jvm_sig.split_at_checked(paren)?;

    let mid = lookup_method_in_hierarchy(facts, spec.owner, jvm_name, proto_desc)
        .or_else(|| resolve_target_from_ref_invoke(class, facts, spec))?;

    if spec.name == "<init>" && jvm_name == "<init>" {
        let sym = facts.symbols().method(mid);
        if sym.class == spec.owner && facts.symbols().get_string(sym.name) == Some("<init>") {
            return Some(RefTarget::Ctor(mid));
        }
        return None;
    }

    // Property reference?
    if spec.is_property_ref
        || (jvm_name != spec.name && (jvm_name.starts_with("get") || jvm_name.starts_with("is")))
    {
        if let Some(kp) = kotlin_plan(facts) {
            if let Some(owner_cid) = facts.program.class_id(spec.owner) {
                for group in kp.program.facts().property_groups(owner_cid) {
                    if group.getter == Some(mid) {
                        let prop_name = kp
                            .program
                            .metadata(owner_cid)
                            .and_then(|m| {
                                crate::plan::index::properties(&m.metadata)
                                    .get(group.index as usize)
                            })
                            .map(|p| p.name.as_str());
                        if prop_name == Some(spec.name.as_str()) {
                            let pid = PropertyId {
                                class: owner_cid,
                                index: group.index,
                            };
                            // Use `PropRef::Kotlin` only when the printer can resolve `pid`'s
                            // owner class (in-unit with `KotlinClassDecl::properties` populated,
                            // or registered in `NameEnv`); otherwise use `PropRef::JavaGetter`
                            // or `Method` (for mapped builtins) so `Owner::prop` always prints
                            // cleanly!
                            let has_unit_prop = unit.class(owner_cid).is_some_and(|c| {
                                c.kotlin.as_deref().is_some_and(|kd| {
                                    kd.properties.get(group.index as usize).is_some()
                                })
                            });
                            if has_unit_prop
                                || facts.plan.env().kotlin_property_owner(pid).is_some()
                            {
                                return Some(RefTarget::Property(PropRef::Kotlin(pid)));
                            }
                        }
                    }
                }
            }
        }
        // Check mapped builtin (e.g., `String.length()I` -> `String::length`).
        if let Some(b) = dexrs_ast::mapped_builtin(facts.symbols(), facts.plan.env(), mid) {
            if b.name == spec.name {
                return Some(RefTarget::Method(mid));
            }
        }
        // Check Java getter property syntax (`getB()String` -> `b`, `isActive()Z` -> `isActive`).
        let printed_getter = facts.plan.aliases().method_name(facts.symbols(), mid);
        let is_bool = facts
            .symbols()
            .get_method(mid)
            .and_then(|s| facts.symbols().get_proto(s.proto))
            .is_some_and(|p| facts.symbols().type_desc(p.ret) == "Z");
        if dexrs_ast::java_property_name(printed_getter, is_bool).as_deref()
            == Some(spec.name.as_str())
        {
            return Some(RefTarget::Property(PropRef::JavaGetter {
                get: mid,
                set: None,
            }));
        }
        return None;
    }

    // Function reference: check printed name (Kotlin metadata name, mapped builtin, or JVM alias)
    // matches `spec.name`.
    if let Some(b) = dexrs_ast::mapped_builtin(facts.symbols(), facts.plan.env(), mid) {
        if b.name == spec.name {
            return Some(RefTarget::Method(mid));
        }
    }
    let printed_name = facts.plan.aliases().method_name(facts.symbols(), mid);
    if printed_name == spec.name {
        return Some(RefTarget::Method(mid));
    }
    if let Some(kp) = kotlin_plan(facts) {
        if let Some(decl) = kp.program.decl_of_method(mid) {
            if let Some(f) = kp.program.index().function(decl) {
                if f.name == spec.name {
                    return Some(RefTarget::Method(mid));
                }
            }
        }
    }
    None
}

/// Fallback target lookup when R8 renamed the JVM method name or obfuscated parameter descriptors
/// in `spec.jvm_sig`: inspects `class`'s `invoke`/`get` method (following one bridge if needed)
/// to find the actual `MethodId` called on `spec.owner` (or its hierarchy).
fn resolve_target_from_ref_invoke(
    class: &ClassAst,
    facts: &UnitFacts<'_>,
    spec: &RefSpec,
) -> Option<MethodId> {
    let s = facts.symbols();
    let owner_hier = collect_owner_hierarchy(facts, spec.owner);
    let non_ctor: Vec<&MethodAst> = class
        .methods()
        .filter(|m| {
            !m.access.is_static()
                && !matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
        })
        .collect();
    // Prefer non-bridge typed invoke/get method.
    let typed = non_ctor
        .iter()
        .find(|m| !m.access.is_bridge())
        .or_else(|| non_ctor.first())?;
    let ir = facts.ir(typed.id)?;
    let mut found: Option<MethodId> = None;
    for inst in &ir.insts {
        let Op::Invoke {
            target: InvokeTarget::Method(m),
            ..
        } = inst.op
        else {
            continue;
        };
        let sym = s.method(m);
        if sym.class == class.ty {
            continue;
        }
        // Skip boxing/unboxing helpers.
        let cls_desc = s.type_desc(sym.class);
        if cls_desc.starts_with("Ljava/lang/")
            && matches!(
                s.get_string(sym.name),
                Some(
                    "valueOf"
                        | "intValue"
                        | "longValue"
                        | "floatValue"
                        | "doubleValue"
                        | "booleanValue"
                        | "byteValue"
                        | "shortValue"
                        | "charValue"
                )
            )
        {
            continue;
        }
        if owner_hier.contains(&sym.class) {
            if found.is_some() {
                return None;
            }
            found = Some(m);
        }
    }
    found
}

fn collect_owner_hierarchy(facts: &UnitFacts<'_>, owner: TypeId) -> BTreeSet<TypeId> {
    let mut visited = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(owner);
    let mut steps = 0usize;
    while let Some(ty) = queue.pop_front() {
        steps += 1;
        if steps > 64 || !visited.insert(ty) {
            continue;
        }
        if let Some(def) = facts.program.class(ty) {
            if let Some(sup) = def.superclass {
                queue.push_back(sup);
            }
            for &iface in def.interfaces.iter() {
                queue.push_back(iface);
            }
        }
    }
    visited
}

/// Looks up `(owner, name, proto_desc)` in `program` (walking superclasses/interfaces) or
/// `program.symbols()` + `class_set`.
fn lookup_method_in_hierarchy(
    facts: &UnitFacts<'_>,
    owner: TypeId,
    name: &str,
    proto_desc: &str,
) -> Option<MethodId> {
    let s = facts.symbols();
    // 1. Direct lookup in program class definitions (owner + superclasses + interfaces).
    let mut visited = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(owner);
    let mut steps = 0usize;
    while let Some(ty) = queue.pop_front() {
        steps += 1;
        if steps > 64 || !visited.insert(ty) {
            continue;
        }
        if let Some(def) = facts.program.class(ty) {
            for m in &def.methods {
                let sym = s.method(m.id);
                if s.get_string(sym.name) == Some(name)
                    && s.proto_descriptor(sym.proto) == proto_desc
                {
                    return Some(m.id);
                }
            }
            if let Some(sup) = def.superclass {
                queue.push_back(sup);
            }
            for &iface in def.interfaces.iter() {
                queue.push_back(iface);
            }
        }
    }

    // 2. Referenced method in `symbols` (e.g., `String.length()I`, library/framework method),
    // verified against `framework` when present.
    let owner_desc = s.type_desc(owner);
    let full_desc = format!("{owner_desc}->{name}{proto_desc}");
    if let Some(mid) = s.lookup_method_desc(&full_desc) {
        if let Some(fw) = facts.program.framework() {
            if let Some(ci) = fw.find(owner_desc) {
                if ci
                    .methods()
                    .any(|m| m.name() == name && m.descriptor() == proto_desc)
                {
                    return Some(mid);
                }
                return None;
            }
        }
        return Some(mid);
    }
    None
}

struct MultiRefReplacer<'a> {
    resolved: &'a BTreeMap<ClassId, ResolvedRef>,
    by_instance_field: &'a BTreeMap<FieldId, ClassId>,
    by_class_ty: &'a BTreeMap<TypeId, ClassId>,
    replaced_counts: &'a mut BTreeMap<ClassId, usize>,
    retyped: &'a mut BTreeSet<ClassId>,
}

impl MultiRefReplacer<'_> {
    fn stmts(&mut self, stmts: &mut [Stmt], depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        for s in stmts {
            visit_stmt_exprs_mut(s, &mut |e| self.expr(e, depth + 1));
            visit_stmt_children_mut(s, &mut |list| self.stmts(list, depth + 1));
        }
    }

    fn block(&mut self, b: &mut KBlock, depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        self.stmts(&mut b.stmts, depth + 1);
        if let Some(v) = &mut b.value {
            self.expr(v, depth + 1);
        }
    }

    fn expr(&mut self, e: &mut Expr, depth: usize) {
        if depth >= MAX_DEPTH {
            return;
        }
        // Rewrite children first so nested references in receiver expressions also fold.
        for_each_expr_child_mut(e, &mut |child| match child {
            ChildMut::Expr(c) => self.expr(c, depth + 1),
            ChildMut::Block(b) => self.block(b, depth + 1),
            ChildMut::Stmts(list) => self.stmts(list, depth + 1),
        });

        match &e.kind {
            ExprKind::Field { obj: None, field } => {
                let Some(&cid) = self.by_instance_field.get(field) else {
                    return;
                };
                let Some(rr) = self.resolved.get(&cid) else {
                    return;
                };
                if rr.spec.recv_param.is_some() {
                    return;
                }
                let prov = e.prov;
                *e = Expr {
                    kind: ExprKind::CallableRef {
                        recv: None,
                        target: rr.target.clone(),
                        origin: Some(cid),
                    },
                    ty: rr.ref_ty.clone(),
                    prov,
                };
                let cnt = self.replaced_counts.entry(cid).or_insert(0);
                *cnt = cnt.saturating_add(1);
                self.retyped.insert(cid);
            }
            ExprKind::New {
                ty,
                outer: None,
                args,
                body,
                ..
            } => {
                let (cid, is_anon) = match *body {
                    Some(origin) if self.resolved.contains_key(&origin) => (origin, true),
                    None => {
                        let Some(cty) = ty.class_id() else {
                            return;
                        };
                        let Some(&cid) = self.by_class_ty.get(&cty) else {
                            return;
                        };
                        (cid, false)
                    }
                    _ => return,
                };
                let Some(rr) = self.resolved.get(&cid) else {
                    return;
                };
                let recv = if is_anon {
                    // `COMMON`'s `anonymous` pass rewrites `New { body: Some(cid), args }` to
                    // carry the superconstructor's argument list (e.g. `[arity, recv, owner, ...]`).
                    if args.len() != rr.spec.super_args_len {
                        return;
                    }
                    match rr.spec.super_recv_idx {
                        Some(idx) => {
                            let Some(r) = args.get(idx).cloned() else {
                                return;
                            };
                            Some(Box::new(r))
                        }
                        None => None,
                    }
                } else {
                    if ty.class_id() != Some(rr.class_ty) || args.len() != rr.spec.ctor_params {
                        return;
                    }
                    match rr.spec.recv_param {
                        Some(idx) => {
                            let Some(r) = args.get(idx).cloned() else {
                                return;
                            };
                            Some(Box::new(r))
                        }
                        None => None,
                    }
                };
                let prov = e.prov;
                *e = Expr {
                    kind: ExprKind::CallableRef {
                        recv,
                        target: rr.target.clone(),
                        origin: Some(cid),
                    },
                    ty: rr.ref_ty.clone(),
                    prov,
                };
                let cnt = self.replaced_counts.entry(cid).or_insert(0);
                *cnt = cnt.saturating_add(1);
                self.retyped.insert(cid);
            }
            _ => {}
        }
    }
}
