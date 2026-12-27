//! Kotlin expression lowering (`docs/VERIFY.md` §2.2): lowers every Kotlin [`ExprKind`] variant
//! into [`SsaBuilder`] IR matching kotlinc 2.4.21 + d8.

#![allow(
    clippy::indexing_slicing,
    reason = "length-checked parameter and argument slices in Kotlin expression lowering"
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JType, JTypeArg, KBlock, KCall, KCatch, KLambda, KNew, KNull,
    KType, LambdaBody, LambdaOrigin, Literal, PropRef, PropertyAst, PropertyId, Provenance,
    RangeKind, RefTarget, Stmt, TemplatePart, WhenArm, WhenCond, WhenExpr, WhenOrigin,
};
use dexrs_ir::{
    BinOp, Cond, ConstValue, ElemKind, ExternMethod, FieldTarget, Fuel, InvokeKind, InvokeTarget,
    NumKind, TypeHint,
};
use dexrs_kotlin::{
    KmClassifier, KmType, KmTypeParameter, KmTypeProjection, KotlinMetadata, KotlinProgram,
    RuntimeRole,
};
use dexrs_model::{FieldId, MethodId, Prim, Program, StringId, Subtype, Symbols, TypeId};
use dexrs_types::signature::{
    ClassSignature, MethodSignature, SigClass, SigType, SigTypeArg, parse_class, parse_method,
};

use crate::Unverified;
use crate::canon::{FxBuildHasher, PSEUDO_COMPOSABLE_LAMBDA, PSEUDO_REMEMBER_KEYS};
use crate::java::expr::{
    box_desc, box_prim, cached_method_sig, convert_value, erase_jtype_in_scope, lower_cond,
    lower_expr, lower_expr_no_erasure, lower_expr_to_type, lower_expr_to_type_id,
    maybe_erasure_cast, unbox_prim,
};
use crate::java::lower::MethodLowerer;
use crate::java::{
    PendingLambda, elem_kind_of_type_id, erase_jtype, field_elem_kind, jdk_invoke_target,
    lookup_ctor, prim_desc, ssa_to_unverified, type_hint_of_jtype, type_hint_of_type_id,
};
use crate::kotlin::stmt::lower_kblock;
use crate::ssa::{ActiveCatch, DraftOp, DraftVal};

/// Fingerprint identifying a [`Program`] symbol-table state for [`KotlinVerifyMethodIndex`] reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MethodIndexKey {
    instance_id: u64,
    is_finished: bool,
    dex_count: usize,
    method_count: usize,
    type_count: usize,
}

impl MethodIndexKey {
    fn of(program: &Program<'_>) -> Self {
        let symbols = program.symbols();
        Self {
            instance_id: program.instance_id(),
            is_finished: program.is_finished(),
            dex_count: program.dex_count(),
            method_count: symbols.method_count(),
            type_count: symbols.type_count(),
        }
    }
}

/// Per-program read-only index of `Symbols` methods used by Kotlin unresolved-call lowering.
///
/// Built once per [`Program`] (shared via `Arc` across worker threads, with a thread-local fast
/// slot) so lookups that previously scanned all `symbols.method_count()` methods per expression
/// are O(1) hash/CSR slice lookups with exact ascending `MethodId` tie-breaking.
struct KotlinVerifyMethodIndex {
    /// CSR offsets into `class_methods`, indexed by `TypeId.0` (`len == type_count + 1`).
    class_offsets: Box<[u32]>,
    /// All `MethodId`s in `symbols`, grouped by `ms.class` in strictly ascending `MethodId` order.
    class_methods: Box<[MethodId]>,
    /// All `Lkotlin/` and `Lkotlinx/` methods in `symbols`, keyed by `ms.name`, in strictly
    /// ascending `MethodId` order.
    kotlin_facade_by_name: HashMap<StringId, Vec<MethodId>, FxBuildHasher>,
}

impl KotlinVerifyMethodIndex {
    fn build(program: &Program<'_>) -> Self {
        let symbols = program.symbols();
        let type_count = symbols.type_count();
        let method_count = symbols.method_count();

        let mut is_kotlin_pkg = Vec::with_capacity(type_count);
        for tid_idx in 0..type_count {
            let desc = symbols.type_desc(TypeId(tid_idx as u32));
            is_kotlin_pkg.push(desc.starts_with("Lkotlin/") || desc.starts_with("Lkotlinx/"));
        }

        let mut counts: Vec<u32> = vec![0; type_count];
        let mut kotlin_facade_by_name: HashMap<StringId, Vec<MethodId>, FxBuildHasher> =
            HashMap::with_hasher(FxBuildHasher);
        for mid_idx in 0..method_count {
            let mid = MethodId(mid_idx as u32);
            let Some(ms) = symbols.get_method(mid) else {
                continue;
            };
            let cidx = ms.class.0 as usize;
            if let Some(cnt) = counts.get_mut(cidx) {
                *cnt = cnt.saturating_add(1);
            }
            if is_kotlin_pkg.get(cidx).copied().unwrap_or(false) {
                kotlin_facade_by_name.entry(ms.name).or_default().push(mid);
            }
        }

        let mut class_offsets = Vec::with_capacity(type_count + 1);
        let mut total = 0u32;
        class_offsets.push(0);
        for &c in &counts {
            total = total.saturating_add(c);
            class_offsets.push(total);
        }

        let mut cursors = class_offsets.clone();
        let mut class_methods = vec![MethodId(0); total as usize];
        for mid_idx in 0..method_count {
            let mid = MethodId(mid_idx as u32);
            let Some(ms) = symbols.get_method(mid) else {
                continue;
            };
            let cidx = ms.class.0 as usize;
            if let Some(pos) = cursors.get_mut(cidx) {
                if let Some(slot) = class_methods.get_mut(*pos as usize) {
                    *slot = mid;
                    *pos = pos.saturating_add(1);
                }
            }
        }

        Self {
            class_offsets: class_offsets.into_boxed_slice(),
            class_methods: class_methods.into_boxed_slice(),
            kotlin_facade_by_name,
        }
    }

    #[inline]
    fn methods_of_class(&self, ty: TypeId) -> &[MethodId] {
        let idx = ty.0 as usize;
        let (Some(&start), Some(&end)) = (
            self.class_offsets.get(idx),
            idx.checked_add(1)
                .and_then(|next| self.class_offsets.get(next)),
        ) else {
            return &[];
        };
        self.class_methods
            .get(start as usize..end as usize)
            .unwrap_or(&[])
    }

    #[inline]
    fn kotlin_facade_methods_named(&self, name: StringId) -> &[MethodId] {
        self.kotlin_facade_by_name
            .get(&name)
            .map_or(&[], Vec::as_slice)
    }
}

static SHARED_KOTLIN_METHOD_INDEX: Mutex<Option<(MethodIndexKey, Arc<KotlinVerifyMethodIndex>)>> =
    Mutex::new(None);

thread_local! {
    static TLS_KOTLIN_METHOD_INDEX: RefCell<Option<(MethodIndexKey, Arc<KotlinVerifyMethodIndex>)>> =
        const { RefCell::new(None) };
}

/// Clears the cached [`KotlinVerifyMethodIndex`] on the current thread and shared slot.
pub(crate) fn clear_kotlin_method_index() {
    TLS_KOTLIN_METHOD_INDEX.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            *slot = None;
        }
    });
    if let Ok(mut guard) = SHARED_KOTLIN_METHOD_INDEX.lock() {
        *guard = None;
    }
}

fn with_kotlin_method_index<R>(
    program: &Program<'_>,
    f: impl FnOnce(&KotlinVerifyMethodIndex) -> R,
) -> R {
    let key = MethodIndexKey::of(program);
    // Fast path: thread-local slot already matches `key` (zero locking).
    let tls_hit: Option<Arc<KotlinVerifyMethodIndex>> = TLS_KOTLIN_METHOD_INDEX.with(|cell| {
        cell.try_borrow().ok().and_then(|slot| {
            slot.as_ref()
                .filter(|(k, _)| *k == key)
                .map(|(_, a)| Arc::clone(a))
        })
    });
    if let Some(arc) = tls_hit {
        return f(&arc);
    }

    // Slow path (once per worker thread per Program): check/populate shared slot.
    let shared_arc = if let Ok(mut guard) = SHARED_KOTLIN_METHOD_INDEX.lock() {
        if let Some((k, arc)) = guard.as_ref() {
            if *k == key {
                Arc::clone(arc)
            } else {
                let built = Arc::new(KotlinVerifyMethodIndex::build(program));
                *guard = Some((key, Arc::clone(&built)));
                built
            }
        } else {
            let built = Arc::new(KotlinVerifyMethodIndex::build(program));
            *guard = Some((key, Arc::clone(&built)));
            built
        }
    } else {
        Arc::new(KotlinVerifyMethodIndex::build(program))
    };

    TLS_KOTLIN_METHOD_INDEX.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            *slot = Some((key, Arc::clone(&shared_arc)));
        }
    });
    f(&shared_arc)
}

/// Dispatches a Kotlin-only [`ExprKind`] variant when lowering a Kotlin unit.
pub(crate) fn lower_kotlin_expr<'a>(
    low: &mut MethodLowerer<'a, '_>,
    expr: &'a Expr,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let Some(kp) = low.cx.kotlin else {
        let name = expr.kind.kotlin_name().unwrap_or("unknown expr");
        return Err(Unverified::NoLowering(name.into()));
    };
    match &expr.kind {
        ExprKind::SafeCall { recv, call } => {
            lower_safe_call(low, recv, call, &expr.ty, expr.prov, need_value, fuel)
        }
        ExprKind::Elvis { value, default } => {
            lower_elvis(low, value, default, &expr.ty, expr.prov, need_value, fuel)
        }
        ExprKind::NotNull(inner) => lower_not_null(low, kp, inner, &expr.ty, expr.prov, fuel),
        ExprKind::NotNullCast { ty, e } => lower_not_null_cast(low, kp, e, ty, expr.prov, fuel),
        ExprKind::SafeCast { e, ty } => lower_safe_cast(low, e, ty, expr.prov, fuel),
        ExprKind::StructEq { l, r, negated } => {
            lower_struct_eq(low, kp, l, r, *negated, expr.prov, fuel)
        }
        ExprKind::StringTemplate(parts) => lower_string_template(low, parts, expr.prov, fuel),
        ExprKind::When(w) => lower_when(low, kp, w, &expr.ty, expr.prov, need_value, fuel),
        ExprKind::IfExpr { cond, then, else_ } => lower_if_expr(
            low, cond, then, else_, &expr.ty, expr.prov, need_value, fuel,
        ),
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => lower_try_expr(
            low,
            body,
            catches,
            finally.as_deref(),
            &expr.ty,
            expr.prov,
            need_value,
            fuel,
        ),
        ExprKind::Run(block) => {
            let expected = need_value.then_some(&expr.ty);
            match lower_kblock(low, block, expected, fuel)? {
                Some(v) => Ok(v),
                None => dummy_zero(low, &expr.ty, expr.prov, fuel),
            }
        }
        ExprKind::Range {
            from,
            to,
            kind,
            step,
        } => lower_range(
            low,
            from,
            to,
            *kind,
            step.as_deref(),
            &expr.ty,
            expr.prov,
            fuel,
        ),
        ExprKind::In { e, range, negated } => lower_in(low, e, range, *negated, expr.prov, fuel),
        ExprKind::KCall(c) => lower_kcall(low, kp, c, &expr.ty, expr.prov, need_value, fuel),
        ExprKind::KNew(n) => lower_knew(low, n, &expr.ty, expr.prov, fuel),
        ExprKind::KLambda(lam) => lower_klambda(low, kp, lam, &expr.ty, expr.prov, fuel),
        ExprKind::CallableRef {
            recv,
            target,
            origin,
        } => lower_callable_ref(
            low,
            recv.as_deref(),
            target,
            *origin,
            &expr.ty,
            expr.prov,
            fuel,
        ),
        ExprKind::PropertyRead { recv, prop } => {
            let recv_v = match recv.as_deref() {
                Some(r) if matches!(r.kind, ExprKind::ObjectRef(obj_ty) if prop_read_is_static_no_recv(low, kp, obj_ty, prop)) => {
                    None
                }
                Some(r) => Some(lower_expr(low, r, true, fuel)?),
                None => None,
            };
            read_property(low, kp, recv_v, prop, &expr.ty, expr.prov, fuel)
        }
        ExprKind::ObjectRef(ty) => lower_object_ref(low, *ty, expr.prov, fuel),
        ExprKind::CoroutineContext => lower_coroutine_context(low, kp, expr.prov, fuel),
        ExprKind::Remember { keys, calc } => {
            lower_remember(low, keys, calc, &expr.ty, expr.prov, need_value, fuel)
        }
        ExprKind::BackingField => read_backing_field(low, &expr.ty, expr.prov, fuel),
        ExprKind::IsInitialized { recv, prop } => {
            lower_is_initialized(low, recv.as_deref(), prop, expr.prov, fuel)
        }
        ExprKind::LocalDelegate(inner) => lower_expr(low, inner, true, fuel),
        ExprKind::Spread(_) => Err(Unverified::NoLowering("spread outside vararg call".into())),
        ExprKind::ComposeConsume {
            local,
            consume,
            kind,
        } => {
            if !is_valid_compose_consume(low, kp, *consume) {
                return Err(Unverified::NoLowering(
                    "invalid compose consume target".into(),
                ));
            }
            let comp = low
                .compose_val
                .ok_or_else(|| Unverified::NoLowering("consume outside composable".into()))?;
            let lv = lower_expr(low, local, true, fuel)?;
            let raw = emit_invoke_result(
                low,
                *kind,
                InvokeTarget::Method(*consume),
                vec![comp, lv],
                &expr.ty,
                expr.prov,
                need_value,
                fuel,
            )?;
            if need_value {
                let ret_tid = low
                    .cx
                    .symbols()
                    .get_method(*consume)
                    .and_then(|ms| low.cx.symbols().get_proto(ms.proto))
                    .map(|p| p.ret);
                maybe_erasure_cast(low, raw, ret_tid, &expr.ty, expr.prov, fuel)
            } else {
                Ok(raw)
            }
        }
        other => {
            let name = other.kotlin_name().unwrap_or("unknown expr");
            Err(Unverified::NoLowering(name.into()))
        }
    }
}

/// Whether `consume` is a valid Compose `Composer.consume(CompositionLocal)` target: either
/// directly in `kp.runtime().methods(RuntimeRole::Consume)` or an override of one of those
/// methods (same name and `(L<X>;)Ljava/lang/Object;` proto) on a `RuntimeRole::Composer`
/// implementer.
fn is_valid_compose_consume(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    consume: MethodId,
) -> bool {
    let consume_methods = kp.runtime().methods(RuntimeRole::Consume);
    if consume_methods.contains(&consume) {
        return true;
    }
    let symbols = low.cx.symbols();
    let Some(sym) = symbols.get_method(consume) else {
        return false;
    };
    let Some(proto) = symbols.get_proto(sym.proto) else {
        return false;
    };
    if proto.params.len() != 1
        || !symbols.type_desc(proto.params[0]).starts_with('L')
        || symbols.type_desc(proto.ret) != "Ljava/lang/Object;"
    {
        return false;
    }
    let matches_consume_sig = consume_methods.iter().any(|&cm| {
        symbols
            .get_method(cm)
            .is_some_and(|cs| cs.name == sym.name && cs.proto == sym.proto)
    });
    if !matches_consume_sig {
        return false;
    }
    let mut composer_types = kp.runtime().types(RuntimeRole::Composer);
    for &cm in &consume_methods {
        if let Some(cs) = symbols.get_method(cm)
            && !composer_types.contains(&cs.class)
        {
            composer_types.push(cs.class);
        }
    }
    composer_types
        .iter()
        .any(|&ct| sym.class == ct || low.cx.program.is_subtype(sym.class, ct) == Subtype::Yes)
}

/// Whether `(method, jvm_param_idx, param_tid)` is a valid `vararg` array parameter for an
/// [`ExprKind::Spread`] argument.
pub(crate) fn is_vararg_param(
    low: &MethodLowerer<'_, '_>,
    method: Option<MethodId>,
    invoke_kind: InvokeKind,
    jvm_param_idx: usize,
    param_tid: TypeId,
) -> bool {
    let symbols = low.cx.symbols();
    if !symbols.type_desc(param_tid).starts_with('[') {
        return false;
    }
    let Some(mid) = method else {
        return true;
    };
    let orig_proto_len = symbols
        .get_method(mid)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map(|pr| pr.params.len());

    let mut has_decl_info = false;

    if let Some(kp) = low.cx.kotlin {
        let resolved_mid = low
            .cx
            .program
            .resolve_method_def(mid, invoke_kind)
            .and_then(|(cid, di)| low.cx.program.get_class_by_id(cid)?.methods.get(di))
            .map_or(mid, |md| md.id);
        let km_vps: Option<(bool, &[dexrs_kotlin::KmValueParameter])> = if let Some(decl) = kp
            .decl_of_method(mid)
            .or_else(|| kp.decl_of_method(resolved_mid))
        {
            match decl.kind {
                dexrs_kotlin::MemberDeclKind::Function(_) => kp.index().function(decl).map(|f| {
                    (
                        f.receiver_parameter_type.is_some(),
                        f.value_parameters.as_slice(),
                    )
                }),
                dexrs_kotlin::MemberDeclKind::Constructor(i) => {
                    match kp.metadata(decl.class).map(|m| &m.metadata) {
                        Some(dexrs_kotlin::KotlinMetadata::Class(c)) => c
                            .constructors
                            .get(i as usize)
                            .map(|ct| (false, ct.value_parameters.as_slice())),
                        _ => None,
                    }
                }
                _ => None,
            }
        } else if let Some(decl) = kp
            .library()
            .method(mid)
            .or_else(|| kp.library().method(resolved_mid))
        {
            match decl.kind {
                dexrs_kotlin::MemberDeclKind::Function(_) => kp.library().function(decl).map(|f| {
                    (
                        f.receiver_parameter_type.is_some(),
                        f.value_parameters.as_slice(),
                    )
                }),
                dexrs_kotlin::MemberDeclKind::Constructor(i) => {
                    match kp.library().metadata(decl.class).map(|m| &m.metadata) {
                        Some(dexrs_kotlin::KotlinMetadata::Class(c)) => c
                            .constructors
                            .get(i as usize)
                            .map(|ct| (false, ct.value_parameters.as_slice())),
                        _ => None,
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some((has_ext, vps)) = km_vps {
            has_decl_info = true;
            let shift = if has_ext {
                1usize
            } else {
                let is_ctor = symbols
                    .get_method(mid)
                    .and_then(|ms| symbols.get_string(ms.name))
                    == Some("<init>");
                if is_ctor {
                    orig_proto_len.map_or(0, |n| n.saturating_sub(vps.len()))
                } else {
                    0
                }
            };
            if let Some(vp_idx) = jvm_param_idx.checked_sub(shift)
                && vps
                    .get(vp_idx)
                    .is_some_and(|vp| vp.vararg_element_type.is_some())
            {
                return true;
            }
        }
    }

    if let Some((_, decl)) = low.cx.program.resolve_method_decl(mid, invoke_kind) {
        has_decl_info = true;
        if decl.access.is_varargs() && orig_proto_len.is_some_and(|n| jvm_param_idx + 1 == n) {
            return true;
        }
    } else if let Some(decl) = low.cx.program.method_decl(mid) {
        has_decl_info = true;
        if decl.access.is_varargs() && orig_proto_len.is_some_and(|n| jvm_param_idx + 1 == n) {
            return true;
        }
    }

    !has_decl_info
}

/// Lowers a call/constructor argument `arg` to erased JVM `target`, accepting
/// [`ExprKind::Spread`] only when `inner.ty` is an array and `(method, jvm_param_idx, target)`
/// is a valid `vararg` array parameter.
pub(crate) fn lower_call_arg_to_type_id<'a>(
    low: &mut MethodLowerer<'a, '_>,
    method: Option<MethodId>,
    invoke_kind: InvokeKind,
    jvm_param_idx: usize,
    arg: &'a Expr,
    target: TypeId,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if let ExprKind::Spread(inner) = &arg.kind {
        if low.cx.kotlin.is_none()
            || !matches!(inner.ty, JType::Array(_))
            || !is_vararg_param(low, method, invoke_kind, jvm_param_idx, target)
        {
            return Err(Unverified::NoLowering("spread outside vararg call".into()));
        }
        return lower_expr_to_type_id(low, inner, target, fuel);
    }
    lower_expr_to_type_id(low, arg, target, fuel)
}

/// Emits a `Boxing.box*` call in suspend mode (§2.2), falling back to `Box.valueOf` otherwise.
#[allow(dead_code)]
pub(crate) fn kotlin_box_prim(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    val: DraftVal,
    p: Prim,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if low.is_suspend {
        let p_desc = prim_desc(p);
        let bdesc = box_desc(p);
        let expected_desc = format!("({p_desc}){bdesc}");
        let symbols = low.cx.symbols();
        if let Some(mid) = kp
            .runtime()
            .methods(RuntimeRole::Boxing)
            .into_iter()
            .find(|&m| {
                symbols
                    .get_method(m)
                    .and_then(|ms| symbols.get_proto(ms.proto))
                    .is_some_and(|pr| {
                        pr.params.len() == 1
                            && pr
                                .params
                                .first()
                                .is_some_and(|&t| symbols.type_desc(t) == p_desc)
                            && symbols.type_desc(pr.ret) == bdesc
                    })
            })
        {
            let bty = symbols.lookup_type(bdesc);
            return low
                .ssa
                .emit_val(
                    bty.map_or(TypeHint::Ref, TypeHint::Exact),
                    bty,
                    prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(mid),
                        args: vec![val],
                    },
                )
                .map_err(ssa_to_unverified);
        }
        // Inlined Boxing role (§2.2): `new Box(x)` if constructor exists, else standard `valueOf`.
        let _ = expected_desc;
    }
    box_prim(low, val, p, prov, fuel)
}

/// Casts an `Object` value to the box class of `p` and unboxes to `p`.
pub(crate) fn cast_and_unbox_from_obj(
    low: &mut MethodLowerer<'_, '_>,
    val: DraftVal,
    p: Prim,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let bdesc = box_desc(p);
    let bty = low.cx.symbols().lookup_type(bdesc);
    let casted = if let Some(tid) = bty {
        low.ssa
            .emit_val(TypeHint::Exact(tid), Some(tid), prov, fuel, |dst| {
                DraftOp::CheckCast {
                    dst,
                    obj: val,
                    ty: tid,
                }
            })
            .map_err(ssa_to_unverified)?
    } else {
        val
    };
    unbox_prim(low, casted, p, prov, fuel)
}

/// Lowers `a.compareTo(b)` on `Int` (`(I)I`) or `Long` (`(J)I`) operands as kotlinc does, to the
/// `Compare` role's `Intrinsics.compare(a, b)`; `None` when the program has no such member.
pub(crate) fn lower_prim_compare_to<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    recv: &'a Expr,
    arg: &'a Expr,
    descriptor: &str,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<Option<DraftVal>, Unverified> {
    let (desc, prim) = match descriptor {
        "(I)I" => ("(II)I", Prim::Int),
        "(J)I" => ("(JJ)I", Prim::Long),
        _ => return Ok(None),
    };
    let symbols = low.cx.symbols();
    let Some(target) = kp
        .runtime()
        .methods(RuntimeRole::Compare)
        .into_iter()
        .find(|&m| {
            symbols
                .get_method(m)
                .is_some_and(|ms| symbols.proto_descriptor(ms.proto) == desc)
        })
    else {
        return Ok(None);
    };
    let operand = JType::Prim(prim);
    let l = lower_expr_to_type(low, recv, &operand, fuel)?;
    let r = lower_expr_to_type(low, arg, &operand, fuel)?;
    low.ssa
        .emit_val(TypeHint::Prim(Prim::Int), None, prov, fuel, |dst| {
            DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(target),
                args: vec![l, r],
            }
        })
        .map(Some)
        .map_err(ssa_to_unverified)
}

/// Casts the result `val` of the generic call `expr` to `target_ty`, the type its use needs.
///
/// A function declared `fun <C : MutableCollection<in T>> toCollection(to: C): C` returns the
/// erasure of `C`; kotlinc writes `check-cast` to the type the call is used at (the return,
/// argument or variable type) when the erasure is not already one. Two conditions keep a dropped
/// explicit `as` a mismatch: the callee's *declared* return type is a type variable, or an array
/// of one, and the AST types the call itself (`expr.ty`, from its arguments) as a `target_ty`.
pub(crate) fn cast_generic_result(
    low: &mut MethodLowerer<'_, '_>,
    expr: &Expr,
    val: DraftVal,
    target_ty: &JType,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let (mid, kind) = match &expr.kind {
        ExprKind::KCall(kc) if !kc.suspend && !kc.composable => (kc.target, kc.kind),
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            kind,
            ..
        } => (*m, *kind),
        ExprKind::PropertyRead { prop, .. } => {
            let getter = match prop {
                PropRef::Kotlin(pid) => low
                    .cx
                    .kotlin
                    .and_then(|kp| lookup_property_info(low, kp, *pid))
                    .and_then(|info| info.getter),
                PropRef::JavaGetter { get, .. } => Some(*get),
            };
            let Some(m) = getter else {
                return Ok(val);
            };
            (m, invoke_kind_for(low.cx.program, low.cx.kotlin, m, false))
        }
        _ => return Ok(val),
    };
    let is_generic = cached_method_sig(low, mid, kind).is_some_and(|(_, sig)| match &sig.ret {
        Some(SigType::TypeVar(_)) => true,
        Some(SigType::Array { elem, .. }) => matches!(**elem, SigType::TypeVar(_)),
        _ => false,
    });
    if !is_generic {
        return Ok(val);
    }
    let raw = low.ssa.val_type(val);
    let typed_as_target = match (
        erase_jtype_in_scope(low, &expr.ty),
        erase_jtype_in_scope(low, target_ty),
    ) {
        (Some(t), Some(target)) => {
            t == target || low.cx.program.is_subtype(t, target) == Subtype::Yes
        }
        _ => false,
    };
    if !typed_as_target {
        return Ok(val);
    }
    maybe_erasure_cast(low, val, raw, target_ty, expr.prov, fuel)
}

fn dummy_zero(
    low: &mut MethodLowerer<'_, '_>,
    ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    match ty {
        JType::Prim(Prim::Long) => low
            .ssa
            .emit_const(
                ConstValue::I64(0),
                TypeHint::Wide,
                symbols.lookup_type("J"),
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified),
        JType::Prim(Prim::Double) => low
            .ssa
            .emit_const(
                ConstValue::I64(0),
                TypeHint::Wide,
                symbols.lookup_type("D"),
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified),
        JType::Prim(Prim::Float) => low
            .ssa
            .emit_const(
                ConstValue::I32(0),
                TypeHint::Int32,
                symbols.lookup_type("F"),
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified),
        JType::Prim(p) => low
            .ssa
            .emit_const(
                ConstValue::I32(0),
                TypeHint::Prim(*p),
                symbols.lookup_type(prim_desc(*p)),
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified),
        _ => low
            .ssa
            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
            .map_err(ssa_to_unverified),
    }
}

pub(crate) fn zero_for_type_id(
    low: &mut MethodLowerer<'_, '_>,
    tid: TypeId,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    match symbols.prim(tid) {
        Some(Prim::Long | Prim::Double) => low
            .ssa
            .emit_const(ConstValue::I64(0), TypeHint::Wide, Some(tid), prov, fuel)
            .map_err(ssa_to_unverified),
        Some(p) => low
            .ssa
            .emit_const(ConstValue::I32(0), TypeHint::Prim(p), Some(tid), prov, fuel)
            .map_err(ssa_to_unverified),
        None => low
            .ssa
            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
            .map_err(ssa_to_unverified),
    }
}

// ---------------------------------------------------------------------------
// SafeCall / Elvis / NotNull / Casts / StructEq
// ---------------------------------------------------------------------------

fn lower_safe_call<'a>(
    low: &mut MethodLowerer<'a, '_>,
    recv: &'a Expr,
    call: &'a Expr,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let rv = lower_expr(low, recv, true, fuel)?;
    let r_vk = low.ssa.fresh_temp();
    low.ssa.write_var(r_vk, rv);

    let non_null_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let null_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = need_value.then(|| low.ssa.fresh_temp());

    low.ssa
        .terminate_if(Cond::Ne, rv, None, non_null_b, null_b, prov)
        .map_err(ssa_to_unverified)?;

    // Non-null branch: evaluate `call` with `rv` bound as the implicit safe-call receiver.
    low.ssa
        .seal_block(non_null_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(non_null_b);
    let r_read = low.ssa.read_var(r_vk, fuel).map_err(ssa_to_unverified)?;
    let call_val = lower_with_safe_recv(low, call, r_read, need_value, fuel)?;
    if let Some(vk) = res_vk {
        let converted = if call.ty.is_reference() && res_ty.is_reference() {
            cast_generic_result(low, call, call_val, res_ty, fuel)?
        } else {
            convert_value(low, call_val, &call.ty, res_ty, call.prov, fuel)?
        };
        low.ssa.write_var(vk, converted);
    }
    if low.ssa.current_block().is_some() {
        low.ssa
            .terminate_goto(join_b, prov)
            .map_err(ssa_to_unverified)?;
    }

    // Null branch: result is `null`.
    low.ssa
        .seal_block(null_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(null_b);
    if let Some(vk) = res_vk {
        let nv = low
            .ssa
            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.write_var(vk, nv);
    }
    low.ssa
        .terminate_goto(join_b, prov)
        .map_err(ssa_to_unverified)?;

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    if let Some(vk) = res_vk {
        low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
    } else {
        dummy_zero(low, res_ty, prov, fuel)
    }
}

/// Lowers `call` (the right-hand side of `recv?.call`) with `recv_val` filling the missing receiver
/// slot of `Call`, `KCall`, `Field`, `PropertyRead`, or chained `SafeCall`.
fn lower_with_safe_recv<'a>(
    low: &mut MethodLowerer<'a, '_>,
    call: &'a Expr,
    recv_val: DraftVal,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let Some(kp) = low.cx.kotlin else {
        return Err(Unverified::NoLowering(
            "safe call without kotlin ctx".into(),
        ));
    };
    match &call.kind {
        ExprKind::Field { obj: None, field } => {
            let ek = field_elem_kind(low.cx.symbols(), *field);
            let tid = erase_jtype(low.cx.symbols(), &call.ty);
            let hint = type_hint_of_jtype(low.cx.symbols(), &call.ty);
            low.ssa
                .emit_val(hint, tid, call.prov, fuel, |dst| DraftOp::InstanceGet {
                    dst,
                    kind: ek,
                    obj: recv_val,
                    field: *field,
                })
                .map_err(ssa_to_unverified)
        }
        ExprKind::PropertyRead { recv: None, prop } => {
            read_property(low, kp, Some(recv_val), prop, &call.ty, call.prov, fuel)
        }
        ExprKind::Call {
            recv: None,
            target,
            kind,
            args,
            ..
        } => {
            let mut argv = Vec::with_capacity(args.len() + 1);
            argv.push(recv_val);
            let param_tys = match target {
                InvokeTarget::Method(m) => low
                    .cx
                    .symbols()
                    .get_method(*m)
                    .and_then(|ms| low.cx.symbols().get_proto(ms.proto))
                    .map(|p| p.params.to_vec()),
                _ => None,
            };
            let target_mid = match target {
                InvokeTarget::Method(m) => Some(*m),
                _ => None,
            };
            for (i, a) in args.iter().enumerate() {
                let av = if let Some(pt) = param_tys.as_ref().and_then(|ps| ps.get(i)) {
                    lower_call_arg_to_type_id(low, target_mid, *kind, i, a, *pt, fuel)?
                } else {
                    lower_expr(low, a, true, fuel)?
                };
                argv.push(av);
            }
            emit_invoke_result(
                low, *kind, *target, argv, &call.ty, call.prov, need_value, fuel,
            )
        }
        ExprKind::KCall(kc) if kc.recv.is_none() => lower_kcall_with_recv(
            low,
            kp,
            kc,
            Some(recv_val),
            &call.ty,
            call.prov,
            need_value,
            fuel,
        ),
        ExprKind::SafeCall { recv, call: inner } => {
            // Chained safe call `a?.b?.c`: evaluate `recv` with `recv_val`, then null-branch for `inner`!
            let mid = lower_with_safe_recv(low, recv, recv_val, true, fuel)?;
            let m_vk = low.ssa.fresh_temp();
            low.ssa.write_var(m_vk, mid);
            let nn_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let nl_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let jn_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let res_vk = need_value.then(|| low.ssa.fresh_temp());
            low.ssa
                .terminate_if(Cond::Ne, mid, None, nn_b, nl_b, call.prov)
                .map_err(ssa_to_unverified)?;
            low.ssa.seal_block(nn_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(nn_b);
            let mr = low.ssa.read_var(m_vk, fuel).map_err(ssa_to_unverified)?;
            let v = lower_with_safe_recv(low, inner, mr, need_value, fuel)?;
            if let Some(vk) = res_vk {
                let cv = convert_value(low, v, &inner.ty, &call.ty, inner.prov, fuel)?;
                low.ssa.write_var(vk, cv);
            }
            if low.ssa.current_block().is_some() {
                low.ssa
                    .terminate_goto(jn_b, call.prov)
                    .map_err(ssa_to_unverified)?;
            }
            low.ssa.seal_block(nl_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(nl_b);
            if let Some(vk) = res_vk {
                let nv = low
                    .ssa
                    .emit_const(ConstValue::I32(0), TypeHint::Null, None, call.prov, fuel)
                    .map_err(ssa_to_unverified)?;
                low.ssa.write_var(vk, nv);
            }
            low.ssa
                .terminate_goto(jn_b, call.prov)
                .map_err(ssa_to_unverified)?;
            low.ssa.seal_block(jn_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(jn_b);
            if let Some(vk) = res_vk {
                low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
            } else {
                dummy_zero(low, &call.ty, call.prov, fuel)
            }
        }
        _ => lower_expr(low, call, need_value, fuel),
    }
}

fn lower_elvis<'a>(
    low: &mut MethodLowerer<'a, '_>,
    value: &'a Expr,
    default: &'a ElvisDefault,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    // Fast path: `(recv?.primCall()) ?: default` where `primCall` returns a primitive (never null).
    // kotlinc emits a single null test on `recv`, avoiding a redundant second null test and boxing.
    if let ExprKind::SafeCall { recv, call } = &value.kind {
        if matches!(call.ty, JType::Prim(_)) {
            let rv = lower_expr(low, recv, true, fuel)?;
            let r_vk = low.ssa.fresh_temp();
            low.ssa.write_var(r_vk, rv);

            let non_null_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let null_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let res_vk = need_value.then(|| low.ssa.fresh_temp());

            low.ssa
                .terminate_if(Cond::Ne, rv, None, non_null_b, null_b, prov)
                .map_err(ssa_to_unverified)?;

            low.ssa
                .seal_block(non_null_b, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa.switch_to(non_null_b);
            let r_read = low.ssa.read_var(r_vk, fuel).map_err(ssa_to_unverified)?;
            let cv = lower_with_safe_recv(low, call, r_read, need_value, fuel)?;
            if let Some(vk) = res_vk {
                let converted = convert_value(low, cv, &call.ty, res_ty, call.prov, fuel)?;
                low.ssa.write_var(vk, converted);
            }
            if low.ssa.current_block().is_some() {
                low.ssa
                    .terminate_goto(join_b, prov)
                    .map_err(ssa_to_unverified)?;
            }

            low.ssa
                .seal_block(null_b, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa.switch_to(null_b);
            match default {
                ElvisDefault::Expr(e) => {
                    let dv = if need_value {
                        lower_expr_to_type(low, e, res_ty, fuel)?
                    } else {
                        lower_expr(low, e, false, fuel)?
                    };
                    if let Some(vk) = res_vk {
                        low.ssa.write_var(vk, dv);
                    }
                    if low.ssa.current_block().is_some() {
                        low.ssa
                            .terminate_goto(join_b, e.prov)
                            .map_err(ssa_to_unverified)?;
                    }
                }
                ElvisDefault::Return(ret_e) => low.lower_return(ret_e.as_ref(), fuel)?,
                ElvisDefault::Throw(th_e) => {
                    let tv = lower_expr(low, th_e, true, fuel)?;
                    low.ssa
                        .terminate_throw(tv, th_e.prov, fuel)
                        .map_err(ssa_to_unverified)?;
                }
                ElvisDefault::Break(lbl) => low.lower_break(*lbl, fuel)?,
                ElvisDefault::Continue(lbl) => low.lower_continue(*lbl, fuel)?,
            }

            low.ssa
                .seal_block(join_b, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa.switch_to(join_b);
            return if let Some(vk) = res_vk {
                low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
            } else {
                dummy_zero(low, res_ty, prov, fuel)
            };
        }
    }

    let v = lower_expr(low, value, true, fuel)?;
    // kotlinc keeps the left operand in a temporary of its type, so a generic result is cast
    // before the null test.
    let v = if value.ty.is_reference() {
        cast_generic_result(low, value, v, &value.ty, fuel)?
    } else {
        v
    };
    let v_vk = low.ssa.fresh_temp();
    low.ssa.write_var(v_vk, v);

    let non_null_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let null_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = need_value.then(|| low.ssa.fresh_temp());

    low.ssa
        .terminate_if(Cond::Ne, v, None, non_null_b, null_b, prov)
        .map_err(ssa_to_unverified)?;

    // Non-null branch: keep `v` (unboxing if `res_ty` is primitive).
    low.ssa
        .seal_block(non_null_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(non_null_b);
    if let Some(vk) = res_vk {
        let vr = low.ssa.read_var(v_vk, fuel).map_err(ssa_to_unverified)?;
        let cv = convert_value(low, vr, &value.ty, res_ty, prov, fuel)?;
        low.ssa.write_var(vk, cv);
    }
    low.ssa
        .terminate_goto(join_b, prov)
        .map_err(ssa_to_unverified)?;

    // Null branch: evaluate default or jump.
    low.ssa
        .seal_block(null_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(null_b);
    match default {
        ElvisDefault::Expr(e) => {
            let dv = if need_value {
                lower_expr_to_type(low, e, res_ty, fuel)?
            } else {
                lower_expr(low, e, false, fuel)?
            };
            if let Some(vk) = res_vk {
                low.ssa.write_var(vk, dv);
            }
            if low.ssa.current_block().is_some() {
                low.ssa
                    .terminate_goto(join_b, e.prov)
                    .map_err(ssa_to_unverified)?;
            }
        }
        ElvisDefault::Return(ret_e) => {
            low.lower_return(ret_e.as_ref(), fuel)?;
        }
        ElvisDefault::Throw(th_e) => {
            let tv = lower_expr(low, th_e, true, fuel)?;
            low.ssa
                .terminate_throw(tv, th_e.prov, fuel)
                .map_err(ssa_to_unverified)?;
        }
        ElvisDefault::Break(lbl) => {
            low.lower_break(*lbl, fuel)?;
        }
        ElvisDefault::Continue(lbl) => {
            low.lower_continue(*lbl, fuel)?;
        }
    }

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    if let Some(vk) = res_vk {
        low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
    } else {
        dummy_zero(low, res_ty, prov, fuel)
    }
}

fn lower_not_null<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    inner: &'a Expr,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let v = lower_expr(low, inner, true, fuel)?;
    emit_check_not_null(low, kp, v, prov, fuel)?;
    convert_value(low, v, &inner.ty, res_ty, prov, fuel)
}

pub(crate) fn emit_check_not_null(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    val: DraftVal,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let target = kp
        .runtime()
        .methods(RuntimeRole::CheckNotNull)
        .first()
        .copied()
        .map_or_else(
            || {
                let cls = low
                    .cx
                    .symbols()
                    .lookup_type("Lkotlin/jvm/internal/Intrinsics;")
                    .unwrap_or_else(|| low.cx.program.object_type());
                let em = low.ssa.add_extern(ExternMethod {
                    class: cls,
                    name: "checkNotNull".into(),
                    descriptor: "(Ljava/lang/Object;)V".into(),
                });
                InvokeTarget::Extern(em)
            },
            InvokeTarget::Method,
        );
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target,
                args: vec![val],
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)
}

/// Whether `e` is statically known non-null in Kotlin (so `e as T` compiles to `check-cast T`
/// alone, without `Intrinsics.checkNotNull(e, ...)`).
pub(crate) fn expr_is_kotlin_non_null(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    e: &Expr,
) -> bool {
    let symbols = low.cx.symbols();
    match &e.kind {
        ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::ObjectRef(_)
        | ExprKind::New { .. }
        | ExprKind::KNew(_)
        | ExprKind::NewArray { .. }
        | ExprKind::ArrayLit(_)
        | ExprKind::StringTemplate(_)
        | ExprKind::KLambda(_)
        | ExprKind::Lambda { .. }
        | ExprKind::CallableRef { .. }
        | ExprKind::ClassLit(_)
        | ExprKind::NotNull(_)
        | ExprKind::NotNullCast { .. } => true,
        ExprKind::Lit(lit) => !matches!(lit, Literal::Null),
        ExprKind::Cond { t, e, .. } => {
            expr_is_kotlin_non_null(low, kp, t) && expr_is_kotlin_non_null(low, kp, e)
        }
        ExprKind::IfExpr { then, else_, .. } => {
            then.value
                .as_deref()
                .is_some_and(|e| expr_is_kotlin_non_null(low, kp, e))
                && else_
                    .value
                    .as_deref()
                    .is_some_and(|e| expr_is_kotlin_non_null(low, kp, e))
        }
        ExprKind::Local(id) => {
            low.non_null_locals.contains(id)
                || low
                    .local_decl(*id)
                    .and_then(|d| d.kotlin.as_ref())
                    .is_some_and(|k| k.ty.null() == KNull::NotNull)
        }
        ExprKind::Field { field, .. } => {
            let Some(fs) = symbols.get_field(*field) else {
                return false;
            };
            // Printed `T` without a declaration of its own (`docs/KOTLIN.md` §5.3).
            let printed = low.cx.class_by_ty.get(&fs.class).is_some_and(|c| {
                c.members.iter().any(|m| {
                    matches!(m, dexrs_ast::MemberAst::Field(f)
                        if f.id == *field && f.kotlin_non_null)
                })
            });
            if printed {
                return true;
            }
            let Some(cls) = low.cx.program.class(fs.class) else {
                return false;
            };
            let Some(fname) = symbols.get_string(fs.name) else {
                return false;
            };
            kp.index().metadata(cls.id).is_some_and(|m| {
                let props = match &m.metadata {
                    dexrs_kotlin::KotlinMetadata::Class(c) => &c.properties,
                    dexrs_kotlin::KotlinMetadata::FileFacade(p)
                    | dexrs_kotlin::KotlinMetadata::MultiFileClassPart { package: p, .. } => {
                        &p.properties
                    }
                    _ => return false,
                };
                props.iter().any(|p| {
                    let backed = p
                        .field_signature
                        .as_ref()
                        .map_or(p.name.as_str(), |fsig| fsig.name.as_str());
                    backed == fname && !p.return_type.is_nullable()
                })
            })
        }
        ExprKind::KCall(kc) => {
            if let Some(ms) = symbols.get_method(kc.target) {
                if is_function_family_type(symbols, Some(kp), ms.class) {
                    if let Some(Expr {
                        kind: ExprKind::Local(id),
                        ..
                    }) = kc.recv.as_ref()
                    {
                        if let Some(ft) = low
                            .local_decl(*id)
                            .and_then(|d| d.kotlin.as_ref())
                            .and_then(|k| k.ty.fun_type.as_deref())
                        {
                            return ft.ret.null() == KNull::NotNull;
                        }
                    }
                }
            }
            kp.decl_of_method(kc.target)
                .and_then(|d| kp.index().function(d))
                .or_else(|| {
                    kp.library()
                        .method(kc.target)
                        .and_then(|d| kp.library().function(d))
                })
                .is_some_and(|kf| !kf.return_type.is_nullable())
        }
        ExprKind::PropertyRead { prop, .. } => match prop {
            PropRef::Kotlin(pid) => kp
                .index()
                .metadata(pid.class)
                .and_then(|m| match &m.metadata {
                    dexrs_kotlin::KotlinMetadata::Class(c) => c.properties.get(pid.index as usize),
                    dexrs_kotlin::KotlinMetadata::FileFacade(p)
                    | dexrs_kotlin::KotlinMetadata::MultiFileClassPart { package: p, .. } => {
                        p.properties.get(pid.index as usize)
                    }
                    _ => None,
                })
                .is_some_and(|p| !p.return_type.is_nullable()),
            PropRef::JavaGetter { .. } => false,
        },
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(mid),
            ..
        } => {
            let printed = low.cx.method_by_id.get(mid);
            if printed.is_some_and(|(_, m)| m.kotlin.is_none() && m.kotlin_ret_non_null) {
                return true;
            }
            if let Some(ms) = symbols.get_method(*mid) {
                let cdesc = symbols.type_desc(ms.class);
                if is_function_family_type(symbols, Some(kp), ms.class) {
                    if let Some(Expr {
                        kind: ExprKind::Local(id),
                        ..
                    }) = recv.as_deref()
                    {
                        if let Some(ft) = low
                            .local_decl(*id)
                            .and_then(|d| d.kotlin.as_ref())
                            .and_then(|k| k.ty.fun_type.as_deref())
                        {
                            return ft.ret.null() == KNull::NotNull;
                        }
                    }
                }
                if (cdesc == "Lkotlin/Pair;" || cdesc == "Lkotlin/Triple;")
                    && matches!(
                        symbols.get_string(ms.name),
                        Some(
                            "component1"
                                | "component2"
                                | "component3"
                                | "getFirst"
                                | "getSecond"
                                | "getThird"
                        )
                    )
                {
                    let idx = match symbols.get_string(ms.name) {
                        Some("component1" | "getFirst") => 0usize,
                        Some("component2" | "getSecond") => 1,
                        _ => 2,
                    };
                    if let Some(Expr {
                        kind: ExprKind::Local(id),
                        ..
                    }) = recv.as_deref()
                    {
                        if let Some(dexrs_ast::KTypeArg::Type(ty)) = low
                            .local_decl(*id)
                            .and_then(|d| d.kotlin.as_ref())
                            .and_then(|k| k.ty.args.get(idx))
                        {
                            return ty.null() == KNull::NotNull;
                        }
                        // Unannotated `Pair<A, B>` local whose generic args print non-null.
                        if low.local_decl(*id).is_some_and(|d| d.kotlin.is_none()) {
                            return true;
                        }
                    }
                }
            }
            kp.decl_of_method(*mid)
                .and_then(|d| kp.index().function(d))
                .or_else(|| {
                    kp.library()
                        .method(*mid)
                        .and_then(|d| kp.library().function(d))
                })
                .is_some_and(|kf| !kf.return_type.is_nullable())
        }
        _ => false,
    }
}

fn lower_not_null_cast<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    e: &'a Expr,
    ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let known_non_null = expr_is_kotlin_non_null(low, kp, e);
    // kotlinc evaluates the operand of a cast at its erased type: `f(x) as Number` is
    // `f.invoke(x)` and `check-cast Number`, with no cast to `f`'s own result type between.
    let v = if ty.is_reference() && e.ty.is_reference() {
        lower_expr_no_erasure(low, e, fuel)?
    } else {
        lower_expr(low, e, true, fuel)?
    };
    // An unchecked Kotlin type-variable cast `e as T` (erased to `Object`, where `T` may be
    // instantiated with a nullable type) emits neither `checkNotNull` nor `CheckCast` at runtime.
    if matches!(ty, JType::TypeVar { .. }) {
        return Ok(v);
    }
    // Emit `checkNotNull(v)` only when `e` is not statically known non-null in Kotlin!
    if !known_non_null {
        emit_check_not_null(low, kp, v, prov, fuel)?;
    }
    if let JType::Prim(p) = ty {
        return cast_and_unbox_from_obj(low, v, *p, prov, fuel);
    }
    let Some(tid) = erase_jtype(low.cx.symbols(), ty) else {
        return Ok(v);
    };
    low.ssa
        .emit_val(TypeHint::Exact(tid), Some(tid), prov, fuel, |dst| {
            DraftOp::CheckCast {
                dst,
                obj: v,
                ty: tid,
            }
        })
        .map_err(ssa_to_unverified)
}

fn lower_safe_cast<'a>(
    low: &mut MethodLowerer<'a, '_>,
    e: &'a Expr,
    ty: &KType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let v = lower_expr(low, e, true, fuel)?;
    let v_vk = low.ssa.fresh_temp();
    low.ssa.write_var(v_vk, v);
    let target_tid = if let JType::Prim(p) = &ty.ty {
        low.cx.symbols().lookup_type(box_desc(*p))
    } else {
        erase_jtype(low.cx.symbols(), &ty.ty)
    }
    .ok_or_else(|| Unverified::NoLowering("safe cast target type".into()))?;
    // `x as? Object` / `x as? T` (erased to `Object`): `x instanceof Object ? x : null` == `x`.
    if target_tid == low.cx.program.object_type() {
        return Ok(v);
    }

    let is_inst = low
        .ssa
        .emit_val(
            TypeHint::Prim(Prim::Boolean),
            low.cx.symbols().lookup_type("Z"),
            prov,
            fuel,
            |dst| DraftOp::InstanceOf {
                dst,
                obj: v,
                ty: target_tid,
            },
        )
        .map_err(ssa_to_unverified)?;

    let then_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let else_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = low.ssa.fresh_temp();

    low.ssa
        .terminate_if(Cond::Ne, is_inst, None, then_b, else_b, prov)
        .map_err(ssa_to_unverified)?;

    low.ssa
        .seal_block(then_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(then_b);
    let vr = low.ssa.read_var(v_vk, fuel).map_err(ssa_to_unverified)?;
    let casted = low
        .ssa
        .emit_val(
            TypeHint::Exact(target_tid),
            Some(target_tid),
            prov,
            fuel,
            |dst| DraftOp::CheckCast {
                dst,
                obj: vr,
                ty: target_tid,
            },
        )
        .map_err(ssa_to_unverified)?;
    low.ssa.write_var(res_vk, casted);
    low.ssa
        .terminate_goto(join_b, prov)
        .map_err(ssa_to_unverified)?;

    low.ssa
        .seal_block(else_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(else_b);
    let nv = low
        .ssa
        .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.write_var(res_vk, nv);
    low.ssa
        .terminate_goto(join_b, prov)
        .map_err(ssa_to_unverified)?;

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    low.ssa.read_var(res_vk, fuel).map_err(ssa_to_unverified)
}

fn lower_struct_eq<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    l: &'a Expr,
    r: &'a Expr,
    negated: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let lv = lower_expr(low, l, true, fuel)?;
    let rv = lower_expr(low, r, true, fuel)?;

    // Choose `Intrinsics.areEqual` overload matching operand JVM types (including IEEE Float/Double).
    let l_desc =
        crate::java::jtype_desc(symbols, &l.ty).unwrap_or_else(|| "Ljava/lang/Object;".into());
    let r_desc =
        crate::java::jtype_desc(symbols, &r.ty).unwrap_or_else(|| "Ljava/lang/Object;".into());
    let is_ieee = matches!(
        (l_desc.as_str(), r_desc.as_str()),
        ("D" | "Ljava/lang/Double;", "D" | "Ljava/lang/Double;")
            | ("F" | "Ljava/lang/Float;", "F" | "Ljava/lang/Float;")
    );
    let target = if is_ieee {
        kp.runtime()
            .methods(RuntimeRole::AreEqualIeee)
            .into_iter()
            .find(|&m| {
                symbols
                    .get_method(m)
                    .and_then(|ms| symbols.get_proto(ms.proto))
                    .is_some_and(|p| {
                        p.params.len() == 2
                            && symbols.type_desc(p.params[0]) == l_desc
                            && symbols.type_desc(p.params[1]) == r_desc
                    })
            })
            .map(InvokeTarget::Method)
    } else {
        None
    }
    .or_else(|| {
        kp.runtime()
            .methods(RuntimeRole::AreEqual)
            .first()
            .copied()
            .map(InvokeTarget::Method)
    })
    .unwrap_or_else(|| {
        let cls = low
            .cx
            .symbols()
            .lookup_type("Lkotlin/jvm/internal/Intrinsics;")
            .unwrap_or_else(|| low.cx.program.object_type());
        let em = low.ssa.add_extern(ExternMethod {
            class: cls,
            name: "areEqual".into(),
            descriptor: "(Ljava/lang/Object;Ljava/lang/Object;)Z".into(),
        });
        InvokeTarget::Extern(em)
    });

    // Box primitive operands if calling `(Object, Object)Z`.
    let (a0, a1) = if is_ieee {
        (lv, rv)
    } else {
        let obj_ty = JType::class(low.cx.program.object_type());
        let x0 = convert_value(low, lv, &l.ty, &obj_ty, l.prov, fuel)?;
        let x1 = convert_value(low, rv, &r.ty, &obj_ty, r.prov, fuel)?;
        (x0, x1)
    };

    let eq = low
        .ssa
        .emit_val(
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target,
                args: vec![a0, a1],
            },
        )
        .map_err(ssa_to_unverified)?;

    if !negated {
        return Ok(eq);
    }
    let one = low
        .ssa
        .emit_const(
            ConstValue::I32(1),
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    low.ssa
        .emit_val(
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
            |dst| DraftOp::Binary {
                dst,
                op: BinOp::Xor,
                kind: NumKind::Int,
                lhs: eq,
                rhs: one,
            },
        )
        .map_err(ssa_to_unverified)
}

// ---------------------------------------------------------------------------
// StringTemplate
// ---------------------------------------------------------------------------

/// Whether evaluating `e` branches (a walk too deep counts as branching).
fn has_branch(e: &Expr, depth: usize) -> bool {
    if depth > dexrs_ast::MAX_DEPTH
        || matches!(
            e.kind,
            ExprKind::Cond { .. }
                | ExprKind::IfExpr { .. }
                | ExprKind::When(_)
                | ExprKind::Elvis { .. }
                | ExprKind::SafeCall { .. }
        )
    {
        return true;
    }
    let mut hit = false;
    e.for_each_child(|c| hit = hit || has_branch(c, depth + 1));
    hit
}

fn lower_string_template<'a>(
    low: &mut MethodLowerer<'a, '_>,
    parts: &'a [TemplatePart],
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let sb_ty = symbols
        .lookup_type("Ljava/lang/StringBuilder;")
        .ok_or_else(|| Unverified::NoLowering("StringBuilder".into()))?;
    let sb_init = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/StringBuilder;",
        "<init>",
        "()V",
    )
    .ok_or_else(|| Unverified::NoLowering("StringBuilder.<init>".into()))?;
    let sb_to_str = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/StringBuilder;",
        "toString",
        "()Ljava/lang/String;",
    )
    .ok_or_else(|| Unverified::NoLowering("StringBuilder.toString".into()))?;

    let str_ty = symbols.lookup_type("Ljava/lang/String;");
    // Inside a `try` region, kotlinc evaluates template expressions before allocating
    // `new StringBuilder()` (important for exception edges!). Outside a `try` region,
    // `canon.rs` floats `new StringBuilder()` while preserving left-to-right `String.valueOf`
    // side-effect order (e.g. `outer[...] ${Tag(size)} ${sumOfInt(xs)}`).
    //
    // Compiled to `invokedynamic`, which d8 expands into the chain, every template evaluates its
    // expressions first: a part that branches keeps the chain behind it, where no float reaches.
    let indy = low
        .cx
        .unit
        .kotlin
        .as_ref()
        .is_some_and(|k| k.concat == dexrs_ast::ConcatMode::Indy);
    let branches = |p: &TemplatePart| matches!(p, TemplatePart::Expr(e) if has_branch(e, 0));
    let hoist_before_sb = low.ssa.in_catch_region() || (indy && parts.iter().any(branches));
    let emit_sb_new =
        |low: &mut MethodLowerer<'a, '_>, fuel: &mut Fuel| -> Result<DraftVal, Unverified> {
            let sb = low
                .ssa
                .emit_val(TypeHint::Exact(sb_ty), Some(sb_ty), prov, fuel, |dst| {
                    DraftOp::NewInstance { dst, ty: sb_ty }
                })
                .map_err(ssa_to_unverified)?;
            low.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: sb_init,
                        args: vec![sb],
                    },
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            Ok(sb)
        };

    let sb = if hoist_before_sb {
        let mut lowered_parts: Vec<(DraftVal, &'static str)> = Vec::with_capacity(parts.len());
        for part in parts {
            let pair = match part {
                TemplatePart::Text(s) => {
                    let units = s.units();
                    if units.len() == 1 {
                        let ch = i32::from(units[0]);
                        let cv = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(ch),
                                TypeHint::Prim(Prim::Char),
                                symbols.lookup_type("C"),
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        (cv, "(C)Ljava/lang/StringBuilder;")
                    } else {
                        let tid = low.ssa.add_str(&s.to_string());
                        let sv = low
                            .ssa
                            .emit_const(
                                ConstValue::Text(tid),
                                str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                                str_ty,
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        (sv, "(Ljava/lang/String;)Ljava/lang/StringBuilder;")
                    }
                }
                TemplatePart::Expr(e) => {
                    let ev = lower_expr(low, e, true, fuel)?;
                    let d = match &e.ty {
                        JType::Prim(Prim::Boolean) => "(Z)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Char) => "(C)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Byte | Prim::Short | Prim::Int) => {
                            "(I)Ljava/lang/StringBuilder;"
                        }
                        JType::Prim(Prim::Long) => "(J)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Float) => "(F)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Double) => "(D)Ljava/lang/StringBuilder;",
                        JType::Class { ty, .. } if Some(*ty) == str_ty => {
                            "(Ljava/lang/String;)Ljava/lang/StringBuilder;"
                        }
                        _ => "(Ljava/lang/Object;)Ljava/lang/StringBuilder;",
                    };
                    (ev, d)
                }
            };
            lowered_parts.push(pair);
        }
        let sb = emit_sb_new(low, fuel)?;
        for (val, desc) in lowered_parts {
            let app = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Ljava/lang/StringBuilder;",
                "append",
                desc,
            )
            .ok_or_else(|| Unverified::NoLowering("StringBuilder.append".into()))?;
            let _ = low
                .ssa
                .emit_val(TypeHint::Exact(sb_ty), Some(sb_ty), prov, fuel, |dst| {
                    DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Virtual,
                        target: app,
                        args: vec![sb, val],
                    }
                })
                .map_err(ssa_to_unverified)?;
        }
        sb
    } else {
        let sb = emit_sb_new(low, fuel)?;
        for part in parts {
            let (val, desc) = match part {
                TemplatePart::Text(s) => {
                    let units = s.units();
                    if units.len() == 1 {
                        let ch = i32::from(units[0]);
                        let cv = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(ch),
                                TypeHint::Prim(Prim::Char),
                                symbols.lookup_type("C"),
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        (cv, "(C)Ljava/lang/StringBuilder;")
                    } else {
                        let tid = low.ssa.add_str(&s.to_string());
                        let sv = low
                            .ssa
                            .emit_const(
                                ConstValue::Text(tid),
                                str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                                str_ty,
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        (sv, "(Ljava/lang/String;)Ljava/lang/StringBuilder;")
                    }
                }
                TemplatePart::Expr(e) => {
                    let ev = lower_expr(low, e, true, fuel)?;
                    let d = match &e.ty {
                        JType::Prim(Prim::Boolean) => "(Z)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Char) => "(C)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Byte | Prim::Short | Prim::Int) => {
                            "(I)Ljava/lang/StringBuilder;"
                        }
                        JType::Prim(Prim::Long) => "(J)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Float) => "(F)Ljava/lang/StringBuilder;",
                        JType::Prim(Prim::Double) => "(D)Ljava/lang/StringBuilder;",
                        JType::Class { ty, .. } if Some(*ty) == str_ty => {
                            "(Ljava/lang/String;)Ljava/lang/StringBuilder;"
                        }
                        _ => "(Ljava/lang/Object;)Ljava/lang/StringBuilder;",
                    };
                    (ev, d)
                }
            };
            let app = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Ljava/lang/StringBuilder;",
                "append",
                desc,
            )
            .ok_or_else(|| Unverified::NoLowering("StringBuilder.append".into()))?;
            let _ = low
                .ssa
                .emit_val(TypeHint::Exact(sb_ty), Some(sb_ty), prov, fuel, |dst| {
                    DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Virtual,
                        target: app,
                        args: vec![sb, val],
                    }
                })
                .map_err(ssa_to_unverified)?;
        }
        sb
    };
    low.ssa
        .emit_val(
            str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            str_ty,
            prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Virtual,
                target: sb_to_str,
                args: vec![sb],
            },
        )
        .map_err(ssa_to_unverified)
}

// ---------------------------------------------------------------------------
// When / IfExpr / TryExpr
// ---------------------------------------------------------------------------

fn lower_when<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    w: &'a WhenExpr,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let subj_vk = if let Some(subj) = &w.subject {
        let sv = lower_expr(low, &subj.e, true, fuel)?;
        let vk = match subj.binding {
            Some(l) => low.var_of(l),
            None => low.ssa.fresh_temp(),
        };
        low.ssa.write_var(vk, sv);
        Some((vk, &subj.e.ty))
    } else {
        None
    };

    let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = need_value.then(|| low.ssa.fresh_temp());

    // Fast path for `IntSwitch`, `EnumMap`, `EnumOrdinal`, and `StringHash`.
    if let Some((svk, subj_ty)) = subj_vk {
        if matches!(w.origin, WhenOrigin::StringHash) {
            if let Some(done) = try_lower_when_string_hash(
                low, w, svk, res_ty, res_vk, join_b, prov, need_value, fuel,
            )? {
                return Ok(done);
            }
        } else if matches!(
            w.origin,
            WhenOrigin::IntSwitch | WhenOrigin::EnumMap { .. } | WhenOrigin::EnumOrdinal
        ) {
            if let Some(done) = try_lower_when_switch(
                low, w, svk, subj_ty, res_ty, res_vk, join_b, prov, need_value, fuel,
            )? {
                return Ok(done);
            }
        }
    }

    // General chain lowering (handles `Chain`, `StringHash`, `is T`, `in range`, `null`, multi-conds).
    for arm in &w.arms {
        if low.ssa.current_block().is_none() {
            break;
        }
        let arm_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let next_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        lower_when_arm_conds(low, kp, arm, subj_vk, arm_b, next_b, prov, fuel)?;

        low.ssa.seal_block(arm_b, fuel).map_err(ssa_to_unverified)?;
        low.ssa.switch_to(arm_b);
        let expected = need_value.then_some(res_ty);
        if let Some(av) = lower_kblock(low, &arm.body, expected, fuel)? {
            if let Some(vk) = res_vk {
                low.ssa.write_var(vk, av);
            }
        }
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(join_b, prov)
                .map_err(ssa_to_unverified)?;
        }

        low.ssa
            .seal_block(next_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(next_b);
    }

    if low.ssa.current_block().is_some() {
        if let Some(el) = &w.else_ {
            let expected = need_value.then_some(res_ty);
            if let Some(ev) = lower_kblock(low, el, expected, fuel)? {
                if let Some(vk) = res_vk {
                    low.ssa.write_var(vk, ev);
                }
            }
            if low.ssa.current_block().is_some() {
                low.ssa
                    .terminate_goto(join_b, prov)
                    .map_err(ssa_to_unverified)?;
            }
        } else if let Some(ex_ty) = w.exhaustive {
            emit_throw_new_noarg(low, ex_ty, prov, fuel)?;
        } else {
            low.ssa
                .terminate_goto(join_b, prov)
                .map_err(ssa_to_unverified)?;
        }
    }

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    if let Some(vk) = res_vk {
        low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
    } else {
        dummy_zero(low, res_ty, prov, fuel)
    }
}

#[allow(clippy::too_many_arguments)]
fn try_lower_when_string_hash<'a>(
    low: &mut MethodLowerer<'a, '_>,
    w: &'a WhenExpr,
    svk: crate::ssa::VarKey,
    res_ty: &JType,
    res_vk: Option<crate::ssa::VarKey>,
    join_b: crate::ssa::DraftBlock,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<Option<DraftVal>, Unverified> {
    // Collect `(arm_idx, &JString)` for every arm; fall back to chain if any cond is not a string literal.
    let mut hash_groups: std::collections::BTreeMap<i32, Vec<(usize, &'a dexrs_ast::JString)>> =
        std::collections::BTreeMap::new();
    for (ai, arm) in w.arms.iter().enumerate() {
        for c in &arm.conds {
            let WhenCond::Value(Expr {
                kind: ExprKind::Lit(Literal::Str(s)),
                ..
            }) = c
            else {
                return Ok(None);
            };
            let h = s.units().iter().fold(0i32, |acc, &u| {
                acc.wrapping_mul(31).wrapping_add(i32::from(u))
            });
            hash_groups.entry(h).or_default().push((ai, s));
        }
    }
    if hash_groups.is_empty() {
        return Ok(None);
    }
    let symbols = low.cx.symbols();
    let hc_target = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/String;",
        "hashCode",
        "()I",
    )
    .ok_or_else(|| Unverified::NoLowering("String.hashCode".into()))?;
    let eq_target = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/lang/String;",
        "equals",
        "(Ljava/lang/Object;)Z",
    )
    .ok_or_else(|| Unverified::NoLowering("String.equals".into()))?;
    let str_ty = symbols.lookup_type("Ljava/lang/String;");

    let sv = low.ssa.read_var(svk, fuel).map_err(ssa_to_unverified)?;
    let hc = low
        .ssa
        .emit_val(
            TypeHint::Int32,
            symbols.lookup_type("I"),
            prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Virtual,
                target: hc_target,
                args: vec![sv],
            },
        )
        .map_err(ssa_to_unverified)?;

    let def_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let mut arm_blocks = Vec::with_capacity(w.arms.len());
    for _ in &w.arms {
        arm_blocks.push(low.ssa.new_block(fuel).map_err(ssa_to_unverified)?);
    }
    let mut cases = Vec::with_capacity(hash_groups.len());
    let mut group_blocks = Vec::with_capacity(hash_groups.len());
    for (&h, entries) in &hash_groups {
        let gb = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        cases.push((h, gb));
        group_blocks.push((gb, entries.clone()));
    }
    low.ssa
        .terminate_switch(hc, cases, def_b, prov)
        .map_err(ssa_to_unverified)?;

    for (gb, entries) in group_blocks {
        low.ssa.seal_block(gb, fuel).map_err(ssa_to_unverified)?;
        low.ssa.switch_to(gb);
        let n = entries.len();
        for (ei, (ai, s)) in entries.into_iter().enumerate() {
            let next_b = if ei + 1 == n {
                def_b
            } else {
                low.ssa.new_block(fuel).map_err(ssa_to_unverified)?
            };
            let sv_r = low.ssa.read_var(svk, fuel).map_err(ssa_to_unverified)?;
            let tid = low.ssa.add_text(s.units());
            let lit_v = low
                .ssa
                .emit_const(
                    ConstValue::Text(tid),
                    str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                    str_ty,
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            let eq = low
                .ssa
                .emit_val(
                    TypeHint::Prim(Prim::Boolean),
                    symbols.lookup_type("Z"),
                    prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Virtual,
                        target: eq_target,
                        args: vec![sv_r, lit_v],
                    },
                )
                .map_err(ssa_to_unverified)?;
            low.ssa
                .terminate_if(Cond::Ne, eq, None, arm_blocks[ai], next_b, prov)
                .map_err(ssa_to_unverified)?;
            if ei + 1 < n {
                low.ssa
                    .seal_block(next_b, fuel)
                    .map_err(ssa_to_unverified)?;
                low.ssa.switch_to(next_b);
            }
        }
    }

    for (arm, ab) in w.arms.iter().zip(arm_blocks) {
        low.ssa.seal_block(ab, fuel).map_err(ssa_to_unverified)?;
        low.ssa.switch_to(ab);
        let expected = need_value.then_some(res_ty);
        if let Some(av) = lower_kblock(low, &arm.body, expected, fuel)? {
            if let Some(vk) = res_vk {
                low.ssa.write_var(vk, av);
            }
        }
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(join_b, prov)
                .map_err(ssa_to_unverified)?;
        }
    }

    low.ssa.seal_block(def_b, fuel).map_err(ssa_to_unverified)?;
    low.ssa.switch_to(def_b);
    if let Some(el) = &w.else_ {
        let expected = need_value.then_some(res_ty);
        if let Some(ev) = lower_kblock(low, el, expected, fuel)? {
            if let Some(vk) = res_vk {
                low.ssa.write_var(vk, ev);
            }
        }
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(join_b, prov)
                .map_err(ssa_to_unverified)?;
        }
    } else if let Some(ex_ty) = w.exhaustive {
        emit_throw_new_noarg(low, ex_ty, prov, fuel)?;
    } else {
        low.ssa
            .terminate_goto(join_b, prov)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    let out = if let Some(vk) = res_vk {
        low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?
    } else {
        dummy_zero(low, res_ty, prov, fuel)?
    };
    Ok(Some(out))
}

#[allow(clippy::too_many_arguments)]
fn try_lower_when_switch<'a>(
    low: &mut MethodLowerer<'a, '_>,
    w: &'a WhenExpr,
    svk: crate::ssa::VarKey,
    _subj_ty: &JType,
    res_ty: &JType,
    res_vk: Option<crate::ssa::VarKey>,
    join_b: crate::ssa::DraftBlock,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<Option<DraftVal>, Unverified> {
    let symbols = low.cx.symbols();
    let sv = low.ssa.read_var(svk, fuel).map_err(ssa_to_unverified)?;

    // Compute the integer switch key and map each arm condition to an integer key.
    let (key_val, arm_keys): (DraftVal, Vec<Vec<i32>>) = match &w.origin {
        WhenOrigin::IntSwitch => {
            let mut all_keys = Vec::with_capacity(w.arms.len());
            for arm in &w.arms {
                let mut ks = Vec::with_capacity(arm.conds.len());
                for c in &arm.conds {
                    match c {
                        WhenCond::Value(Expr {
                            kind: ExprKind::Lit(Literal::Int(k)),
                            ..
                        }) => ks.push(*k),
                        WhenCond::Value(Expr {
                            kind: ExprKind::Lit(Literal::Char(ch)),
                            ..
                        }) => ks.push(i32::from(*ch)),
                        _ => return Ok(None),
                    }
                }
                all_keys.push(ks);
            }
            (sv, all_keys)
        }
        WhenOrigin::EnumMap {
            map_class,
            map_field,
        } => {
            let ord_target =
                jdk_invoke_target(low.cx, &mut low.ssa, "Ljava/lang/Enum;", "ordinal", "()I")
                    .ok_or_else(|| Unverified::NoLowering("Enum.ordinal".into()))?;
            let key_map = parse_when_mapping_keys(low.cx, *map_class, *map_field);
            if key_map.is_empty() {
                return Ok(None);
            }
            let mut all_keys = Vec::with_capacity(w.arms.len());
            for arm in &w.arms {
                let mut ks = Vec::with_capacity(arm.conds.len());
                for c in &arm.conds {
                    let WhenCond::Value(Expr {
                        kind: ExprKind::Field { field, .. },
                        ..
                    }) = c
                    else {
                        return Ok(None);
                    };
                    let Some(&k) = key_map.get(field) else {
                        return Ok(None);
                    };
                    ks.push(k);
                }
                all_keys.push(ks);
            }
            let int_arr_ty = symbols.lookup_type("[I");
            let map_arr = low
                .ssa
                .emit_val(
                    int_arr_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                    int_arr_ty,
                    prov,
                    fuel,
                    |dst| DraftOp::StaticGet {
                        dst,
                        kind: ElemKind::Object,
                        field: FieldTarget::Field(*map_field),
                    },
                )
                .map_err(ssa_to_unverified)?;
            let ord = low
                .ssa
                .emit_val(
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Virtual,
                        target: ord_target,
                        args: vec![sv],
                    },
                )
                .map_err(ssa_to_unverified)?;
            let mapped = low
                .ssa
                .emit_val(
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                    |dst| DraftOp::ArrayGet {
                        dst,
                        kind: ElemKind::Int,
                        array: map_arr,
                        index: ord,
                    },
                )
                .map_err(ssa_to_unverified)?;
            (mapped, all_keys)
        }
        WhenOrigin::EnumOrdinal => {
            let ord_target =
                jdk_invoke_target(low.cx, &mut low.ssa, "Ljava/lang/Enum;", "ordinal", "()I")
                    .ok_or_else(|| Unverified::NoLowering("Enum.ordinal".into()))?;
            let Some(enum_ty) = w
                .subject
                .as_ref()
                .and_then(|s| erase_jtype(symbols, &s.e.ty))
            else {
                return Ok(None);
            };
            let ords = crate::java::lower::enum_ordinals(low.cx, enum_ty, fuel)?;
            let mut all_keys = Vec::with_capacity(w.arms.len());
            for arm in &w.arms {
                let mut ks = Vec::with_capacity(arm.conds.len());
                for c in &arm.conds {
                    let WhenCond::Value(Expr {
                        kind: ExprKind::Field { field, .. },
                        ..
                    }) = c
                    else {
                        return Ok(None);
                    };
                    let Some(&k) = ords.get(field) else {
                        return Ok(None);
                    };
                    ks.push(k);
                }
                all_keys.push(ks);
            }
            let ord = low
                .ssa
                .emit_val(
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Virtual,
                        target: ord_target,
                        args: vec![sv],
                    },
                )
                .map_err(ssa_to_unverified)?;
            (ord, all_keys)
        }
        _ => return Ok(None),
    };

    let mut arm_blocks = Vec::with_capacity(w.arms.len());
    let mut cases: Vec<(i32, crate::ssa::DraftBlock)> = Vec::new();
    for ks in &arm_keys {
        let ab = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        for &k in ks {
            cases.push((k, ab));
        }
        arm_blocks.push(ab);
    }
    let def_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    low.ssa
        .terminate_switch(key_val, cases, def_b, prov)
        .map_err(ssa_to_unverified)?;

    for (arm, ab) in w.arms.iter().zip(arm_blocks) {
        low.ssa.seal_block(ab, fuel).map_err(ssa_to_unverified)?;
        low.ssa.switch_to(ab);
        let expected = need_value.then_some(res_ty);
        if let Some(av) = lower_kblock(low, &arm.body, expected, fuel)? {
            if let Some(vk) = res_vk {
                low.ssa.write_var(vk, av);
            }
        }
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(join_b, prov)
                .map_err(ssa_to_unverified)?;
        }
    }

    low.ssa.seal_block(def_b, fuel).map_err(ssa_to_unverified)?;
    low.ssa.switch_to(def_b);
    if let Some(el) = &w.else_ {
        let expected = need_value.then_some(res_ty);
        if let Some(ev) = lower_kblock(low, el, expected, fuel)? {
            if let Some(vk) = res_vk {
                low.ssa.write_var(vk, ev);
            }
        }
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(join_b, prov)
                .map_err(ssa_to_unverified)?;
        }
    } else if let Some(ex_ty) = w.exhaustive {
        emit_throw_new_noarg(low, ex_ty, prov, fuel)?;
    } else {
        low.ssa
            .terminate_goto(join_b, prov)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    let out = if let Some(vk) = res_vk {
        low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?
    } else {
        dummy_zero(low, res_ty, prov, fuel)?
    };
    Ok(Some(out))
}

#[allow(clippy::too_many_arguments)]
fn lower_when_arm_conds<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    arm: &'a WhenArm,
    subj: Option<(crate::ssa::VarKey, &JType)>,
    arm_b: crate::ssa::DraftBlock,
    next_b: crate::ssa::DraftBlock,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let n = arm.conds.len();
    for (ci, cond) in arm.conds.iter().enumerate() {
        let false_b = if ci + 1 == n {
            next_b
        } else {
            low.ssa.new_block(fuel).map_err(ssa_to_unverified)?
        };
        match (cond, subj) {
            (WhenCond::Value(e), None) => {
                lower_cond(low, e, arm_b, false_b, fuel)?;
            }
            (WhenCond::Null, Some((svk, _))) => {
                let sv = low.ssa.read_var(svk, fuel).map_err(ssa_to_unverified)?;
                low.ssa
                    .terminate_if(Cond::Eq, sv, None, arm_b, false_b, prov)
                    .map_err(ssa_to_unverified)?;
            }
            (WhenCond::Is { ty, negated }, Some((svk, _))) => {
                let sv = low.ssa.read_var(svk, fuel).map_err(ssa_to_unverified)?;
                let target_tid = erase_jtype(low.cx.symbols(), &ty.ty)
                    .ok_or_else(|| Unverified::NoLowering("when is type".into()))?;
                let inst = low
                    .ssa
                    .emit_val(
                        TypeHint::Prim(Prim::Boolean),
                        low.cx.symbols().lookup_type("Z"),
                        prov,
                        fuel,
                        |dst| DraftOp::InstanceOf {
                            dst,
                            obj: sv,
                            ty: target_tid,
                        },
                    )
                    .map_err(ssa_to_unverified)?;
                let c = if *negated { Cond::Eq } else { Cond::Ne };
                low.ssa
                    .terminate_if(c, inst, None, arm_b, false_b, prov)
                    .map_err(ssa_to_unverified)?;
            }
            (WhenCond::Value(e), Some((svk, subj_ty))) => {
                let sv = low.ssa.read_var(svk, fuel).map_err(ssa_to_unverified)?;
                if matches!(subj_ty, JType::Prim(_)) {
                    let ev = lower_expr_to_type(low, e, subj_ty, fuel)?;
                    low.ssa
                        .terminate_if(Cond::Eq, sv, Some(ev), arm_b, false_b, e.prov)
                        .map_err(ssa_to_unverified)?;
                } else {
                    let ev = lower_expr(low, e, true, fuel)?;
                    let target = kp
                        .runtime()
                        .methods(RuntimeRole::AreEqual)
                        .first()
                        .copied()
                        .map_or_else(
                            || {
                                let cls = low
                                    .cx
                                    .symbols()
                                    .lookup_type("Lkotlin/jvm/internal/Intrinsics;")
                                    .unwrap_or_else(|| low.cx.program.object_type());
                                let em = low.ssa.add_extern(ExternMethod {
                                    class: cls,
                                    name: "areEqual".into(),
                                    descriptor: "(Ljava/lang/Object;Ljava/lang/Object;)Z".into(),
                                });
                                InvokeTarget::Extern(em)
                            },
                            InvokeTarget::Method,
                        );
                    let eq = low
                        .ssa
                        .emit_val(
                            TypeHint::Prim(Prim::Boolean),
                            low.cx.symbols().lookup_type("Z"),
                            e.prov,
                            fuel,
                            |dst| DraftOp::Invoke {
                                dst: Some(dst),
                                kind: InvokeKind::Static,
                                target,
                                args: vec![sv, ev],
                            },
                        )
                        .map_err(ssa_to_unverified)?;
                    low.ssa
                        .terminate_if(Cond::Ne, eq, None, arm_b, false_b, e.prov)
                        .map_err(ssa_to_unverified)?;
                }
            }
            (WhenCond::In { range, negated }, Some((svk, subj_ty))) => {
                let sv = low.ssa.read_var(svk, fuel).map_err(ssa_to_unverified)?;
                let inv = lower_in_val(low, sv, subj_ty, range, *negated, prov, fuel)?;
                low.ssa
                    .terminate_if(Cond::Ne, inv, None, arm_b, false_b, prov)
                    .map_err(ssa_to_unverified)?;
            }
            _ => {
                return Err(Unverified::NoLowering(
                    "when condition without subject".into(),
                ));
            }
        }
        if ci + 1 < n {
            low.ssa
                .seal_block(false_b, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa.switch_to(false_b);
        }
    }
    Ok(())
}

fn emit_throw_new_noarg(
    low: &mut MethodLowerer<'_, '_>,
    ty: TypeId,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let obj = low
        .ssa
        .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
            DraftOp::NewInstance { dst, ty }
        })
        .map_err(ssa_to_unverified)?;
    let ctor_target = lookup_ctor(low.cx.symbols(), ty, &[]).map_or_else(
        || {
            let em = low.ssa.add_extern(ExternMethod {
                class: ty,
                name: "<init>".into(),
                descriptor: "()V".into(),
            });
            InvokeTarget::Extern(em)
        },
        InvokeTarget::Method,
    );
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: ctor_target,
                args: vec![obj],
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    low.ssa
        .terminate_throw(obj, prov, fuel)
        .map_err(ssa_to_unverified)
}

#[allow(clippy::too_many_arguments)]
fn lower_if_expr<'a>(
    low: &mut MethodLowerer<'a, '_>,
    cond: &'a Expr,
    then: &'a KBlock,
    else_: &'a KBlock,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let then_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let else_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = need_value.then(|| low.ssa.fresh_temp());

    lower_cond(low, cond, then_b, else_b, fuel)?;

    low.ssa
        .seal_block(then_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(then_b);
    let expected = need_value.then_some(res_ty);
    if let Some(tv) = lower_kblock(low, then, expected, fuel)? {
        if let Some(vk) = res_vk {
            low.ssa.write_var(vk, tv);
        }
    }
    if low.ssa.current_block().is_some() {
        low.ssa
            .terminate_goto(join_b, prov)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .seal_block(else_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(else_b);
    if let Some(ev) = lower_kblock(low, else_, expected, fuel)? {
        if let Some(vk) = res_vk {
            low.ssa.write_var(vk, ev);
        }
    }
    if low.ssa.current_block().is_some() {
        low.ssa
            .terminate_goto(join_b, prov)
            .map_err(ssa_to_unverified)?;
    }

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    if let Some(vk) = res_vk {
        low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
    } else {
        dummy_zero(low, res_ty, prov, fuel)
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_try_expr<'a>(
    low: &mut MethodLowerer<'a, '_>,
    body: &'a KBlock,
    catches: &'a [KCatch],
    finally: Option<&'a [Stmt]>,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let join_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = need_value.then(|| low.ssa.fresh_temp());
    let expected = need_value.then_some(res_ty);

    let outer_try_depth = low.ssa.try_depth();
    let finally_handler = if let Some(f_stmts) = finally {
        let fh = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        low.ssa.push_try(vec![ActiveCatch {
            ty: None,
            handler: fh,
        }]);
        low.cleanup_stack
            .push(crate::java::lower::CleanupFrame::Finally {
                stmts: f_stmts,
                try_depth: outer_try_depth,
            });
        Some(fh)
    } else {
        None
    };

    let mut catch_blocks = Vec::with_capacity(catches.len());
    let mut active_catches = Vec::new();
    for c in catches {
        let hb = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        catch_blocks.push(hb);
        active_catches.push(ActiveCatch {
            ty: erase_jtype(low.cx.symbols(), &c.ty),
            handler: hb,
        });
    }
    if !active_catches.is_empty() {
        low.ssa.push_try(active_catches);
    }
    if let Some(bv) = lower_kblock(low, body, expected, fuel)? {
        if let Some(vk) = res_vk {
            low.ssa.write_var(vk, bv);
        }
    }
    if !catches.is_empty() {
        low.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
    }
    if low.ssa.current_block().is_some() {
        if finally_handler.is_some() {
            low.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
        }
        if let Some(f) = finally {
            low.cleanup_stack.pop();
            low.lower_stmts(f, fuel)?;
            low.cleanup_stack
                .push(crate::java::lower::CleanupFrame::Finally {
                    stmts: f,
                    try_depth: outer_try_depth,
                });
        }
        if low.ssa.current_block().is_some() {
            low.ssa
                .terminate_goto(join_b, prov)
                .map_err(ssa_to_unverified)?;
        }
        if let Some(fh) = finally_handler {
            low.ssa.push_try(vec![ActiveCatch {
                ty: None,
                handler: fh,
            }]);
        }
    }

    for (c, hb) in catches.iter().zip(catch_blocks) {
        low.ssa.seal_block(hb, fuel).map_err(ssa_to_unverified)?;
        low.ssa.switch_to(hb);
        let exc_tid = erase_jtype(low.cx.symbols(), &c.ty);
        let exc_v = low
            .ssa
            .emit_exception(
                hb,
                exc_tid.map_or(TypeHint::Ref, TypeHint::Exact),
                exc_tid,
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let pvk = low.var_of(c.param);
        low.ssa.write_var_in(hb, pvk, exc_v);
        if let Some(cv) = lower_kblock(low, &c.body, expected, fuel)? {
            if let Some(vk) = res_vk {
                low.ssa.write_var(vk, cv);
            }
        }
        if low.ssa.current_block().is_some() {
            if finally_handler.is_some() {
                low.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
            }
            if let Some(f) = finally {
                low.cleanup_stack.pop();
                low.lower_stmts(f, fuel)?;
                low.cleanup_stack
                    .push(crate::java::lower::CleanupFrame::Finally {
                        stmts: f,
                        try_depth: outer_try_depth,
                    });
            }
            if low.ssa.current_block().is_some() {
                low.ssa
                    .terminate_goto(join_b, prov)
                    .map_err(ssa_to_unverified)?;
            }
            if let Some(fh) = finally_handler {
                low.ssa.push_try(vec![ActiveCatch {
                    ty: None,
                    handler: fh,
                }]);
            }
        }
    }

    if let Some(fh) = finally_handler {
        low.cleanup_stack.pop();
        low.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
        low.ssa.seal_block(fh, fuel).map_err(ssa_to_unverified)?;
        low.ssa.switch_to(fh);
        let throwable = low.cx.program.throwable_type();
        let exc_v = low
            .ssa
            .emit_exception(fh, TypeHint::Exact(throwable), Some(throwable), None, fuel)
            .map_err(ssa_to_unverified)?;
        let exc_vk = low
            .ssa
            .fresh_var(TypeHint::Exact(throwable), Some(throwable));
        low.ssa.write_var_in(fh, exc_vk, exc_v);
        if let Some(f) = finally {
            low.lower_stmts(f, fuel)?;
        }
        if low.ssa.current_block().is_some() {
            let re = low.ssa.read_var(exc_vk, fuel).map_err(ssa_to_unverified)?;
            low.ssa
                .terminate_throw(re, None, fuel)
                .map_err(ssa_to_unverified)?;
        }
    }

    low.ssa
        .seal_block(join_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(join_b);
    if let Some(vk) = res_vk {
        low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)
    } else {
        dummy_zero(low, res_ty, prov, fuel)
    }
}

// ---------------------------------------------------------------------------
// Range & In
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn lower_range<'a>(
    low: &mut MethodLowerer<'a, '_>,
    from: &'a Expr,
    to: &'a Expr,
    kind: RangeKind,
    step: Option<&'a Expr>,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let fv = lower_expr(low, from, true, fuel)?;
    let tv = lower_expr(low, to, true, fuel)?;
    let p_desc = match &from.ty {
        JType::Prim(Prim::Long) => "J",
        JType::Prim(Prim::Char) => "C",
        _ => "I",
    };
    let (range_cls, prog_cls) = match p_desc {
        "J" => (
            "Lkotlin/ranges/LongRange;",
            "Lkotlin/ranges/LongProgression;",
        ),
        "C" => (
            "Lkotlin/ranges/CharRange;",
            "Lkotlin/ranges/CharProgression;",
        ),
        _ => ("Lkotlin/ranges/IntRange;", "Lkotlin/ranges/IntProgression;"),
    };
    let mut val = match kind {
        RangeKind::Closed => {
            let tid = symbols
                .lookup_type(range_cls)
                .ok_or_else(|| Unverified::NoLowering("kotlin range class".into()))?;
            let obj = low
                .ssa
                .emit_val(TypeHint::Exact(tid), Some(tid), prov, fuel, |dst| {
                    DraftOp::NewInstance { dst, ty: tid }
                })
                .map_err(ssa_to_unverified)?;
            let desc = format!("({p_desc}{p_desc})V");
            let init = jdk_invoke_target(low.cx, &mut low.ssa, range_cls, "<init>", &desc)
                .ok_or_else(|| Unverified::NoLowering("range.<init>".into()))?;
            low.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: init,
                        args: vec![obj, fv, tv],
                    },
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            obj
        }
        RangeKind::Until => {
            let desc = format!("({p_desc}{p_desc}){range_cls}");
            let target = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Lkotlin/ranges/RangesKt;",
                "until",
                &desc,
            )
            .ok_or_else(|| Unverified::NoLowering("RangesKt.until".into()))?;
            let tid = symbols.lookup_type(range_cls);
            low.ssa
                .emit_val(
                    tid.map_or(TypeHint::Ref, TypeHint::Exact),
                    tid,
                    prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Static,
                        target,
                        args: vec![fv, tv],
                    },
                )
                .map_err(ssa_to_unverified)?
        }
        RangeKind::DownTo => {
            let desc = format!("({p_desc}{p_desc}){prog_cls}");
            let target = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Lkotlin/ranges/RangesKt;",
                "downTo",
                &desc,
            )
            .ok_or_else(|| Unverified::NoLowering("RangesKt.downTo".into()))?;
            let tid = symbols.lookup_type(prog_cls);
            low.ssa
                .emit_val(
                    tid.map_or(TypeHint::Ref, TypeHint::Exact),
                    tid,
                    prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Static,
                        target,
                        args: vec![fv, tv],
                    },
                )
                .map_err(ssa_to_unverified)?
        }
    };
    if let Some(st) = step {
        let sv = lower_expr(low, st, true, fuel)?;
        let s_desc = if p_desc == "J" { "J" } else { "I" };
        let desc = format!("({prog_cls}{s_desc}){prog_cls}");
        let target = jdk_invoke_target(
            low.cx,
            &mut low.ssa,
            "Lkotlin/ranges/RangesKt;",
            "step",
            &desc,
        )
        .ok_or_else(|| Unverified::NoLowering("RangesKt.step".into()))?;
        let tid = erase_jtype(symbols, res_ty);
        val = low
            .ssa
            .emit_val(
                tid.map_or(TypeHint::Ref, TypeHint::Exact),
                tid,
                prov,
                fuel,
                |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Static,
                    target,
                    args: vec![val, sv],
                },
            )
            .map_err(ssa_to_unverified)?;
    }
    Ok(val)
}

fn lower_in<'a>(
    low: &mut MethodLowerer<'a, '_>,
    e: &'a Expr,
    range: &'a Expr,
    negated: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let ev = lower_expr(low, e, true, fuel)?;
    lower_in_val(low, ev, &e.ty, range, negated, prov, fuel)
}

fn lower_in_val<'a>(
    low: &mut MethodLowerer<'a, '_>,
    ev: DraftVal,
    e_ty: &JType,
    range: &'a Expr,
    negated: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    // Primitive range `e in a..b` -> `a <= e && e <= b` (or `< b` for `Until`).
    if let ExprKind::Range {
        from,
        to,
        kind: kind @ (RangeKind::Closed | RangeKind::Until),
        step: None,
    } = &range.kind
    {
        if matches!(
            e_ty,
            JType::Prim(Prim::Int | Prim::Char | Prim::Byte | Prim::Short)
        ) {
            let fv = lower_expr_to_type(low, from, &JType::INT, fuel)?;
            let tv = lower_expr_to_type(low, to, &JType::INT, fuel)?;
            let check_hi = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let t_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let f_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let j_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let res_vk = low.ssa.fresh_temp();
            low.ssa
                .terminate_if(Cond::Le, fv, Some(ev), check_hi, f_b, prov)
                .map_err(ssa_to_unverified)?;
            low.ssa
                .seal_block(check_hi, fuel)
                .map_err(ssa_to_unverified)?;
            low.ssa.switch_to(check_hi);
            let hi_cond = if *kind == RangeKind::Closed {
                Cond::Le
            } else {
                Cond::Lt
            };
            low.ssa
                .terminate_if(hi_cond, ev, Some(tv), t_b, f_b, prov)
                .map_err(ssa_to_unverified)?;
            low.ssa.seal_block(t_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(t_b);
            let tv_c = low
                .ssa
                .emit_const(
                    ConstValue::I32(i32::from(!negated)),
                    TypeHint::Prim(Prim::Boolean),
                    symbols.lookup_type("Z"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            low.ssa.write_var(res_vk, tv_c);
            low.ssa
                .terminate_goto(j_b, prov)
                .map_err(ssa_to_unverified)?;
            low.ssa.seal_block(f_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(f_b);
            let fv_c = low
                .ssa
                .emit_const(
                    ConstValue::I32(i32::from(negated)),
                    TypeHint::Prim(Prim::Boolean),
                    symbols.lookup_type("Z"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            low.ssa.write_var(res_vk, fv_c);
            low.ssa
                .terminate_goto(j_b, prov)
                .map_err(ssa_to_unverified)?;
            low.ssa.seal_block(j_b, fuel).map_err(ssa_to_unverified)?;
            low.ssa.switch_to(j_b);
            return low.ssa.read_var(res_vk, fuel).map_err(ssa_to_unverified);
        }
    }

    // Collection `contains(Object)` fallback.
    let rv = lower_expr(low, range, true, fuel)?;
    let obj_ty = JType::class(low.cx.program.object_type());
    let ev_obj = convert_value(low, ev, e_ty, &obj_ty, prov, fuel)?;
    let target = jdk_invoke_target(
        low.cx,
        &mut low.ssa,
        "Ljava/util/Collection;",
        "contains",
        "(Ljava/lang/Object;)Z",
    )
    .ok_or_else(|| Unverified::NoLowering("Collection.contains".into()))?;
    let res = low
        .ssa
        .emit_val(
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Interface,
                target,
                args: vec![rv, ev_obj],
            },
        )
        .map_err(ssa_to_unverified)?;
    if !negated {
        return Ok(res);
    }
    let one = low
        .ssa
        .emit_const(
            ConstValue::I32(1),
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    low.ssa
        .emit_val(
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
            |dst| DraftOp::Binary {
                dst,
                op: BinOp::Xor,
                kind: NumKind::Int,
                lhs: res,
                rhs: one,
            },
        )
        .map_err(ssa_to_unverified)
}

// ---------------------------------------------------------------------------
// KCall / KNew / KLambda / CallableRef
// ---------------------------------------------------------------------------

fn lower_kcall<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    kc: &'a KCall,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let skip_static_obj_recv = kc.default.is_none()
        && kc.kind == InvokeKind::Static
        && kc.recv.as_ref().is_some_and(|r| {
            matches!(r.kind, ExprKind::ObjectRef(obj_ty)
                if low
                    .cx
                    .symbols()
                    .get_method(kc.target)
                    .is_some_and(|ms| {
                        object_ref_matches_static_owner(low, kp, obj_ty, ms.class)
                            && low
                                .cx
                                .symbols()
                                .get_proto(ms.proto)
                                .is_some_and(|pr| pr.params.len() == kc.args.len() + usize::from(kc.suspend))
                    }))
        });
    let recv_val = if skip_static_obj_recv {
        None
    } else {
        match &kc.recv {
            Some(r) => Some(lower_expr(low, r, true, fuel)?),
            None => None,
        }
    };
    lower_kcall_with_recv(low, kp, kc, recv_val, res_ty, prov, need_value, fuel)
}

#[allow(clippy::too_many_arguments)]
fn lower_kcall_with_recv<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    kc: &'a KCall,
    recv_val: Option<DraftVal>,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let (target_mid, mut invoke_kind) = if let Some(def) = &kc.default {
        (def.stub, InvokeKind::Static)
    } else {
        (kc.target, kc.kind)
    };
    let proto_params: Vec<TypeId> = symbols
        .get_method(target_mid)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map_or_else(Vec::new, |p| p.params.to_vec());
    // Implicit `this` receiver for member calls / member extensions where `kc.recv` was omitted.
    let target_is_defined_instance = low
        .cx
        .program
        .method_def(kc.target)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| !d.access.is_static());
    let recv_val = if recv_val.is_none() && target_is_defined_instance {
        if kc.default.is_none() && invoke_kind == InvokeKind::Static {
            invoke_kind = invoke_kind_for(low.cx.program, low.cx.kotlin, target_mid, false);
        }
        low.this_val
    } else {
        recv_val
    };
    // Kotlin extension functions (e.g. `StringsKt.repeat(CharSequence, int)` or top-level
    // `@Composable fun Int.Badge()`) are JVM `Static` methods whose JVM parameter 0 is the
    // Kotlin receiver (`recv_val`): restore `InvokeKind::Static`!
    if kc.default.is_none()
        && recv_val.is_some()
        && !target_is_defined_instance
        && invoke_kind != InvokeKind::Static
        && (kc.composable || proto_params.len() == kc.args.len() + 1 + usize::from(kc.suspend))
    {
        // Note: a `@Composable` lambda call `content()` (`FunctionN.invoke`) is `Interface`, not
        // a static extension function!
        let is_func_invoke = symbols.get_method(target_mid).is_some_and(|ms| {
            is_function_family_type(symbols, low.cx.kotlin, ms.class)
                && (symbols.get_string(ms.name) == Some("invoke")
                    || low.cx.kotlin.is_some_and(|kp| {
                        kp.runtime().role_of_type(ms.class) == Some(RuntimeRole::FunctionFamily)
                    }))
        });
        if !is_func_invoke {
            invoke_kind = InvokeKind::Static;
        }
    }

    let mut argv: Vec<DraftVal> = Vec::new();
    let mut param_cursor = 0usize;

    // Receiver: for `$default` static stub on an instance method, receiver is JVM param 0.
    // For a member extension function (e.g. `Fetcher.plusFetched(this, extRecv, args..., cont)` or
    // `@Composable fun String.Row(n: Int)` inside `Screen`), `kc.recv` is the extension receiver
    // while `this` is the implicit dispatch receiver!
    let is_member_ext = kc.default.is_none()
        && target_is_defined_instance
        && recv_val.is_some_and(|rv| {
            if kc.composable {
                low.ssa.val_type(rv).is_some_and(|rt| rt != low.class.ty)
            } else {
                proto_params.len() == kc.args.len() + 1 + usize::from(kc.suspend)
            }
        });
    if is_member_ext {
        if let Some(tv) = low.this_val {
            argv.push(tv);
        }
    }
    if let Some(rv) = recv_val {
        argv.push(rv);
        if kc.default.is_some() {
            // For a static `$default` stub, any explicit receiver `rv` (whether the dispatch
            // receiver of an instance method OR the extension receiver of a top-level extension
            // function) occupies JVM parameter slot 0.
            param_cursor = 1;
        }
    }

    if let Some(def) = &kc.default {
        // `$default` stub: fill Kotlin parameters in order, zero-value for omitted ones, then
        // `CONT` (if suspend), then `def.masks`, then trailing `null` marker.
        let n_masks = def.masks.len();
        let trailing_extra = n_masks + 1 + usize::from(kc.suspend);
        let n_kparams = proto_params
            .len()
            .saturating_sub(param_cursor)
            .saturating_sub(trailing_extra);
        for k_idx in 0..n_kparams {
            let p_tid = proto_params.get(param_cursor + k_idx).copied();
            if let Some(ka) = kc.args.iter().find(|a| a.param as usize == k_idx) {
                let orig_jvm_idx = if target_is_defined_instance {
                    k_idx
                } else {
                    param_cursor + k_idx
                };
                let v = if let Some(tid) = p_tid {
                    lower_call_arg_to_type_id(
                        low,
                        Some(kc.target),
                        kc.kind,
                        orig_jvm_idx,
                        &ka.value,
                        tid,
                        fuel,
                    )?
                } else {
                    lower_expr(low, &ka.value, true, fuel)?
                };
                argv.push(v);
            } else if let Some(tid) = p_tid {
                argv.push(zero_for_type_id(low, tid, prov, fuel)?);
            }
        }
        if kc.suspend {
            let cont = low
                .cont_val
                .ok_or_else(|| Unverified::NoLowering("suspend call outside suspend fun".into()))?;
            argv.push(cont);
        }
        for &m in &def.masks {
            let mv = low
                .ssa
                .emit_const(
                    ConstValue::I32(m),
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            argv.push(mv);
        }
        let null_marker = low
            .ssa
            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
            .map_err(ssa_to_unverified)?;
        argv.push(null_marker);
    } else if kc.composable {
        // Composable call (§2.2): fill Kotlin params (zero for omitted), then `COMPOSE` for
        // Composer and `$changed`, then `$default` mask constants if present.
        let composers: std::collections::BTreeSet<TypeId> = kp
            .runtime()
            .types(RuntimeRole::Composer)
            .into_iter()
            .collect();
        let composer_pos = proto_params
            .iter()
            .position(|t| composers.contains(t))
            .unwrap_or_else(|| {
                // Erased `FunctionN.invoke(Object..., Object composer, Object changed)`: last 2
                // params are Composer + `$changed`.
                proto_params.len().saturating_sub(2)
            });
        let comp = low
            .compose_val
            .ok_or_else(|| Unverified::NoLowering("composable call outside composable".into()))?;
        let mut default_mask = 0i32;
        // If `recv_val` already filled JVM param 0 (top-level or member extension composable),
        // user args begin at slot `1`!
        let start_k =
            usize::from((recv_val.is_some() && invoke_kind == InvokeKind::Static) || is_member_ext);
        for k_idx in start_k..composer_pos {
            let p_tid = proto_params.get(k_idx).copied();
            let arg_match = kc
                .args
                .iter()
                .find(|a| a.param as usize == k_idx || a.param as usize + start_k == k_idx);
            if let Some(ka) = arg_match {
                let v = if let Some(tid) = p_tid {
                    lower_call_arg_to_type_id(
                        low,
                        Some(kc.target),
                        invoke_kind,
                        k_idx,
                        &ka.value,
                        tid,
                        fuel,
                    )?
                } else {
                    lower_expr(low, &ka.value, true, fuel)?
                };
                argv.push(v);
            } else {
                let def_bit = k_idx.saturating_sub(start_k);
                if def_bit < 32 {
                    default_mask |= 1i32.wrapping_shl(def_bit as u32);
                }
                if let Some(tid) = p_tid {
                    argv.push(zero_for_type_id(low, tid, prov, fuel)?);
                }
            }
        }
        // Composer + `$changed`..`$changedK` slots get `COMPOSE`; trailing `$default` slot (if any) gets mask.
        // Compose allocates 1 `$changed` int word per 10 Kotlin parameters (including receiver/this).
        let n_user_slots = composer_pos
            + usize::from(
                low.cx
                    .program
                    .method_def(target_mid)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_some_and(|d| !d.access.is_static()),
            );
        let n_changed = n_user_slots.saturating_sub(1) / 10 + 1;
        let trailing = proto_params.len().saturating_sub(composer_pos);
        // Composer slot
        if trailing >= 1 {
            argv.push(comp);
        }
        // `$changed` word(s)
        let changed_slots = n_changed.min(trailing.saturating_sub(1));
        for _ in 0..changed_slots {
            argv.push(comp);
        }
        // Trailing `$default` mask word(s), if present after Composer + `$changed` words.
        if trailing > 1 + changed_slots {
            let mv = low
                .ssa
                .emit_const(
                    ConstValue::I32(default_mask),
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            argv.push(mv);
        }
    } else {
        // Regular or `suspend` KCall: emit arguments in order, then `CONT` if suspend.
        // For static extension calls (e.g. `StringsKt.repeat(CharSequence, int)`) or member
        // extension calls (`Fetcher.plusFetched(int, Cont)` with dispatch `this` + ext recv),
        // `kc.args` start at `proto_params[1]`.
        let arg_offset =
            usize::from((recv_val.is_some() && invoke_kind == InvokeKind::Static) || is_member_ext);
        for (i, ka) in kc.args.iter().enumerate() {
            let v = if let Some(&tid) = proto_params.get(arg_offset + i) {
                lower_call_arg_to_type_id(
                    low,
                    Some(kc.target),
                    invoke_kind,
                    arg_offset + i,
                    &ka.value,
                    tid,
                    fuel,
                )?
            } else {
                lower_expr(low, &ka.value, true, fuel)?
            };
            argv.push(v);
        }
        if kc.suspend {
            let cont = low
                .cont_val
                .ok_or_else(|| Unverified::NoLowering("suspend call outside suspend fun".into()))?;
            argv.push(cont);
        }
    }

    let res = emit_invoke_result(
        low,
        invoke_kind,
        InvokeTarget::Method(target_mid),
        argv,
        res_ty,
        prov,
        need_value,
        fuel,
    )?;
    // A `suspend` call returning a primitive Kotlin type (`Int`, `Long`, `Boolean`, etc.)
    // returns `Ljava/lang/Object;` on the JVM; kotlinc casts to `Number` (or `Boolean`/`Character`)
    // and calls `Number.xxxValue()` at the call site (except in a direct tail-call `return f()`).
    if kc.suspend && need_value && !low.in_tail_return {
        if let JType::Prim(p) = res_ty {
            if !matches!(p, Prim::Void)
                && low
                    .ssa
                    .val_type(res)
                    .is_some_and(|vt| symbols.prim(vt).is_none())
            {
                let (cast_desc, unbox_name, ret_desc) = match p {
                    Prim::Boolean => ("Ljava/lang/Boolean;", "booleanValue", "()Z"),
                    Prim::Char => ("Ljava/lang/Character;", "charValue", "()C"),
                    Prim::Byte => ("Ljava/lang/Number;", "byteValue", "()B"),
                    Prim::Short => ("Ljava/lang/Number;", "shortValue", "()S"),
                    Prim::Int => ("Ljava/lang/Number;", "intValue", "()I"),
                    Prim::Long => ("Ljava/lang/Number;", "longValue", "()J"),
                    Prim::Float => ("Ljava/lang/Number;", "floatValue", "()F"),
                    Prim::Double => ("Ljava/lang/Number;", "doubleValue", "()D"),
                    Prim::Void => return Ok(res),
                };
                let casted = if let Some(cty) = symbols.lookup_type(cast_desc) {
                    low.ssa
                        .emit_val(TypeHint::Exact(cty), Some(cty), prov, fuel, |dst| {
                            DraftOp::CheckCast {
                                dst,
                                obj: res,
                                ty: cty,
                            }
                        })
                        .map_err(ssa_to_unverified)?
                } else {
                    res
                };
                if let Some(target) =
                    jdk_invoke_target(low.cx, &mut low.ssa, cast_desc, unbox_name, ret_desc)
                {
                    let ptid = symbols.lookup_type(prim_desc(*p));
                    return low
                        .ssa
                        .emit_val(
                            type_hint_of_jtype(symbols, res_ty),
                            ptid,
                            prov,
                            fuel,
                            |dst| DraftOp::Invoke {
                                dst: Some(dst),
                                kind: InvokeKind::Virtual,
                                target,
                                args: vec![casted],
                            },
                        )
                        .map_err(ssa_to_unverified);
                }
                return unbox_prim(low, casted, *p, prov, fuel);
            }
        }
    }
    // An extension call whose declared result is a type parameter (`xs.getOrNull(1)`) returns its
    // erasure, and kotlinc casts it to the argument, as for the same function called statically.
    if !kc.suspend && !kc.composable && kc.default.is_none() && need_value && res_ty.is_reference()
    {
        let returns_param = kp
            .decl_of_method(kc.target)
            .and_then(|d| kp.index().function(d))
            .is_some_and(|f| {
                matches!(
                    f.return_type.classifier,
                    dexrs_kotlin::km::KmClassifier::TypeParameter(_)
                )
            });
        if returns_param {
            let raw = symbols
                .get_method(target_mid)
                .and_then(|ms| symbols.get_proto(ms.proto))
                .map(|p| p.ret);
            return maybe_erasure_cast(low, res, raw, res_ty, prov, fuel);
        }
    }
    // A `suspend` call returning a non-`Unit` reference type has JVM return type
    // `Ljava/lang/Object;`; kotlinc emits `check-cast` to the erased Kotlin return type at the
    // call site (except in a direct tail-call `return f()`). Derive the callee's declared Kotlin
    // return type from `@Metadata` `KmFunction.return_type` or the `Continuation<? super T>`
    // generic signature on `kc.target`'s last parameter — never trust unprinted `res_ty` blindly,
    // so dropping an explicit `as Sub` on `suspend fun getAny(): Any` cannot be masked.
    if kc.suspend && need_value && !low.in_tail_return && res_ty.is_reference() {
        if let Some(declared_tid) = declared_suspend_return_tid(low, kp, kc) {
            let skip_suspend_unit = symbols.type_desc(declared_tid) == "Lkotlin/Unit;"
                || kp
                    .runtime()
                    .types(RuntimeRole::Unit)
                    .contains(&declared_tid);
            if !skip_suspend_unit {
                let target_tid = erase_jtype_in_scope(low, res_ty);
                let justified = target_tid.is_some_and(|tt| {
                    tt == declared_tid
                        || low.cx.program.is_subtype(declared_tid, tt) == Subtype::Yes
                });
                if justified {
                    let raw_ret_tid = symbols
                        .get_method(target_mid)
                        .and_then(|ms| symbols.get_proto(ms.proto))
                        .map(|p| p.ret);
                    return maybe_erasure_cast(low, res, raw_ret_tid, res_ty, prov, fuel);
                }
            }
        }
    }
    Ok(res)
}

/// Derives the erased JVM reference `TypeId` declared as the Kotlin return type of `suspend` call
/// `kc` from immutable callee metadata (`@Metadata` `KmFunction.return_type`, JVM generic
/// `Continuation<? super T>` signature on `kc.target`'s last parameter, or receiver `fun_type` for
/// `FunctionN.invoke`). Never reads unprinted `expr.ty` on the call expression itself.
fn declared_suspend_return_tid(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    kc: &KCall,
) -> Option<TypeId> {
    let symbols = low.cx.symbols();
    // 1. `suspend (...) -> R` functional receiver (`FunctionN.invoke`).
    if let Some(ms) = symbols.get_method(kc.target) {
        if is_function_family_type(symbols, Some(kp), ms.class) {
            if let Some(Expr {
                kind: ExprKind::Local(id),
                ..
            }) = kc.recv.as_ref()
            {
                if let Some(ft) = low
                    .local_decl(*id)
                    .and_then(|d| d.kotlin.as_ref())
                    .and_then(|k| k.ty.fun_type.as_deref())
                {
                    return erase_jtype_in_scope(low, &ft.ret.ty);
                }
            }
        }
    }

    let resolved_mid = low
        .cx
        .program
        .resolve_method_def(kc.target, kc.kind)
        .and_then(|(cid, idx)| {
            low.cx
                .program
                .class_by_id(cid)
                .methods
                .get(idx)
                .map(|d| d.id)
        })
        .unwrap_or(kc.target);

    // 2. `@Metadata` `KmFunction.return_type` (program index or `--kotlin-lib`).
    let km_info: Option<(Option<&[KmTypeParameter]>, &dexrs_kotlin::KmFunction)> = kp
        .decl_of_method(kc.target)
        .or_else(|| kp.decl_of_method(resolved_mid))
        .and_then(|decl| {
            let kf = kp.index().function(decl)?;
            let class_tps = match kp.metadata(decl.class).map(|m| &m.metadata) {
                Some(KotlinMetadata::Class(c)) => Some(c.type_parameters.as_slice()),
                _ => None,
            };
            Some((class_tps, kf))
        })
        .or_else(|| {
            kp.library()
                .method(kc.target)
                .or_else(|| kp.library().method(resolved_mid))
                .and_then(|decl| {
                    let kf = kp.library().function(decl)?;
                    let class_tps = match kp.library().metadata(decl.class).map(|m| &m.metadata) {
                        Some(KotlinMetadata::Class(c)) => Some(c.type_parameters.as_slice()),
                        _ => None,
                    };
                    Some((class_tps, kf))
                })
        });

    if let Some((class_tps, kf)) = km_info {
        if !matches!(kf.return_type.classifier, KmClassifier::TypeParameter(_)) {
            if let Some(tid) = km_type_to_jvm_erased_tid(
                symbols,
                &kf.return_type,
                &kf.type_parameters,
                class_tps,
                0,
            ) {
                return Some(tid);
            }
        }
    }

    // 3. JVM generic signature `Continuation<? super T>` on `kc.target`'s last parameter
    //    (covers R8-renamed classes where `@Metadata` has pre-R8 names, external/library methods
    //    without `@Metadata`, and generic `suspend` calls with receiver/arg instantiation).
    if let Some(tid) = suspend_return_from_continuation_sig(low, kp, kc) {
        return Some(tid);
    }

    // 4. Fallback for generic `KmFunction` whose return type is a bounded type parameter `T : Bound`.
    if let Some((class_tps, kf)) = km_info {
        if matches!(kf.return_type.classifier, KmClassifier::TypeParameter(_)) {
            return km_type_to_jvm_erased_tid(
                symbols,
                &kf.return_type,
                &kf.type_parameters,
                class_tps,
                0,
            );
        }
    }

    None
}

fn km_type_to_jvm_desc(
    km: &KmType,
    fn_tps: &[KmTypeParameter],
    class_tps: Option<&[KmTypeParameter]>,
    depth: u8,
) -> Option<String> {
    if depth >= 8 {
        return None;
    }
    match &km.classifier {
        KmClassifier::Class(name) => match name.as_str() {
            "kotlin/Unit" => Some("Lkotlin/Unit;".to_owned()),
            "kotlin/Nothing" => None,
            "kotlin/Boolean" => Some("Ljava/lang/Boolean;".to_owned()),
            "kotlin/Byte" => Some("Ljava/lang/Byte;".to_owned()),
            "kotlin/Short" => Some("Ljava/lang/Short;".to_owned()),
            "kotlin/Char" => Some("Ljava/lang/Character;".to_owned()),
            "kotlin/Int" => Some("Ljava/lang/Integer;".to_owned()),
            "kotlin/Long" => Some("Ljava/lang/Long;".to_owned()),
            "kotlin/Float" => Some("Ljava/lang/Float;".to_owned()),
            "kotlin/Double" => Some("Ljava/lang/Double;".to_owned()),
            "kotlin/BooleanArray" => Some("[Z".to_owned()),
            "kotlin/ByteArray" => Some("[B".to_owned()),
            "kotlin/ShortArray" => Some("[S".to_owned()),
            "kotlin/CharArray" => Some("[C".to_owned()),
            "kotlin/IntArray" => Some("[I".to_owned()),
            "kotlin/LongArray" => Some("[J".to_owned()),
            "kotlin/FloatArray" => Some("[F".to_owned()),
            "kotlin/DoubleArray" => Some("[D".to_owned()),
            "kotlin/Array" => {
                let elem_desc = match km.arguments.first() {
                    Some(KmTypeProjection::Type { type_, .. }) => {
                        km_type_to_jvm_desc(type_, fn_tps, class_tps, depth + 1)
                            .unwrap_or_else(|| "Ljava/lang/Object;".to_owned())
                    }
                    _ => "Ljava/lang/Object;".to_owned(),
                };
                Some(format!("[{elem_desc}"))
            }
            "kotlin/Any" => Some("Ljava/lang/Object;".to_owned()),
            "kotlin/String" => Some("Ljava/lang/String;".to_owned()),
            "kotlin/CharSequence" => Some("Ljava/lang/CharSequence;".to_owned()),
            "kotlin/Throwable" => Some("Ljava/lang/Throwable;".to_owned()),
            "kotlin/Comparable" => Some("Ljava/lang/Comparable;".to_owned()),
            "kotlin/Cloneable" => Some("Ljava/lang/Cloneable;".to_owned()),
            "kotlin/Number" => Some("Ljava/lang/Number;".to_owned()),
            "kotlin/Enum" => Some("Ljava/lang/Enum;".to_owned()),
            "kotlin/Annotation" => Some("Ljava/lang/annotation/Annotation;".to_owned()),
            "kotlin/collections/Iterable" | "kotlin/collections/MutableIterable" => {
                Some("Ljava/lang/Iterable;".to_owned())
            }
            "kotlin/collections/Iterator" | "kotlin/collections/MutableIterator" => {
                Some("Ljava/util/Iterator;".to_owned())
            }
            "kotlin/collections/ListIterator" | "kotlin/collections/MutableListIterator" => {
                Some("Ljava/util/ListIterator;".to_owned())
            }
            "kotlin/collections/Collection" | "kotlin/collections/MutableCollection" => {
                Some("Ljava/util/Collection;".to_owned())
            }
            "kotlin/collections/List" | "kotlin/collections/MutableList" => {
                Some("Ljava/util/List;".to_owned())
            }
            "kotlin/collections/Set" | "kotlin/collections/MutableSet" => {
                Some("Ljava/util/Set;".to_owned())
            }
            "kotlin/collections/Map" | "kotlin/collections/MutableMap" => {
                Some("Ljava/util/Map;".to_owned())
            }
            "kotlin/collections/Map.Entry" | "kotlin/collections/MutableMap.MutableEntry" => {
                Some("Ljava/util/Map$Entry;".to_owned())
            }
            other => {
                if let Some(rest) = other.strip_prefix("kotlin/Function") {
                    if let Ok(n) = rest.parse::<usize>() {
                        return Some(format!("Lkotlin/jvm/functions/Function{n};"));
                    }
                }
                if let Some(rest) = other
                    .strip_prefix("kotlin/coroutines/SuspendFunction")
                    .or_else(|| other.strip_prefix("kotlin/SuspendFunction"))
                {
                    if let Ok(n) = rest.parse::<usize>() {
                        return Some(format!("Lkotlin/jvm/functions/Function{};", n + 1));
                    }
                }
                Some(dexrs_kotlin::class_descriptor(other))
            }
        },
        KmClassifier::TypeParameter(id) => {
            let tp = fn_tps
                .iter()
                .find(|t| t.id == *id)
                .or_else(|| class_tps.and_then(|tps| tps.iter().find(|t| t.id == *id)))?;
            match tp.upper_bounds.first() {
                Some(bound) => km_type_to_jvm_desc(bound, fn_tps, class_tps, depth + 1),
                None => Some("Ljava/lang/Object;".to_owned()),
            }
        }
        KmClassifier::TypeAlias(_) => None,
    }
}

fn km_type_to_jvm_erased_tid(
    symbols: &Symbols,
    km: &KmType,
    fn_tps: &[KmTypeParameter],
    class_tps: Option<&[KmTypeParameter]>,
    depth: u8,
) -> Option<TypeId> {
    let desc = km_type_to_jvm_desc(km, fn_tps, class_tps, depth)?;
    symbols.lookup_type(&desc)
}

fn suspend_sig_class_tid(symbols: &Symbols, sc: &SigClass) -> Option<TypeId> {
    let mut desc = String::with_capacity(32);
    desc.push('L');
    if !sc.package.is_empty() {
        desc.push_str(&sc.package);
        desc.push('/');
    }
    for (i, part) in sc.parts.iter().enumerate() {
        if i > 0 {
            desc.push('$');
        }
        desc.push_str(&part.name);
    }
    desc.push(';');
    symbols.lookup_type(&desc)
}

fn suspend_cached_method_sig(
    low: &MethodLowerer<'_, '_>,
    mid: MethodId,
    kind: InvokeKind,
) -> Option<(TypeId, Rc<MethodSignature>)> {
    let tag: u8 = match kind {
        InvokeKind::Virtual => 0,
        InvokeKind::Super => 1,
        InvokeKind::Direct => 2,
        InvokeKind::Static => 3,
        InvokeKind::Interface => 4,
        InvokeKind::Polymorphic => 5,
        InvokeKind::Custom => 6,
    };
    let key = (mid, tag);
    if let Some(hit) = low.cx.method_sig_cache.borrow().get(&key) {
        return hit.clone();
    }
    let resolved = low
        .cx
        .program
        .resolve_method_decl(mid, kind)
        .or_else(|| {
            let cls = low.cx.symbols().get_method(mid)?.class;
            low.cx.program.method_decl(mid).map(|d| (cls, d))
        })
        .and_then(|(decl_ty, decl)| {
            let sig = decl.signature?;
            let msig = parse_method(&sig).ok()?;
            Some((decl_ty, Rc::new(msig)))
        });
    low.cx
        .method_sig_cache
        .borrow_mut()
        .insert(key, resolved.clone());
    resolved
}

fn suspend_cached_class_sig(low: &MethodLowerer<'_, '_>, ty: TypeId) -> Option<Rc<ClassSignature>> {
    if let Some(hit) = low.cx.class_sig_cache.borrow().get(&ty) {
        return hit.clone();
    }
    let parsed = low
        .cx
        .program
        .class_decl(ty)
        .and_then(|d| d.signature)
        .and_then(|s| parse_class(&s).ok())
        .map(Rc::new);
    low.cx
        .class_sig_cache
        .borrow_mut()
        .insert(ty, parsed.clone());
    parsed
}

fn suspend_return_from_continuation_sig(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    kc: &KCall,
) -> Option<TypeId> {
    let symbols = low.cx.symbols();
    let (decl_ty, msig) = suspend_cached_method_sig(low, kc.target, kc.kind)?;
    let SigType::Class(cont_sc) = msig.params.last()? else {
        return None;
    };
    let cont_ty = suspend_sig_class_tid(symbols, cont_sc)?;
    let is_cont = symbols.type_desc(cont_ty) == "Lkotlin/coroutines/Continuation;"
        || kp
            .runtime()
            .types(RuntimeRole::Continuation)
            .contains(&cont_ty);
    if !is_cont {
        return None;
    }
    let ret_sig = match cont_sc.parts.last()?.args.first()? {
        SigTypeArg::Super(t) | SigTypeArg::Exact(t) | SigTypeArg::Extends(t) => t,
        SigTypeArg::Any => return Some(low.cx.program.object_type()),
    };

    let mut subst: BTreeMap<&str, TypeId> = BTreeMap::new();
    let csig = suspend_cached_class_sig(low, decl_ty);

    // Bind class-level type parameters from receiver's generic `JType` when receiver matches `decl_ty`.
    if let Some(csig) = csig.as_ref() {
        let recv_jty: Option<JType> = kc.recv.as_ref().map(|r| {
            if let ExprKind::Local(id) = r.kind {
                if let Some(ld) = low.local_decl(id) {
                    return ld.ty.clone();
                }
            }
            r.ty.clone()
        });
        if let Some(JType::Class { ty, args, .. }) = recv_jty {
            if ty == decl_ty {
                for (tp, arg) in csig.type_params.iter().zip(&args) {
                    let arg_jty = match arg {
                        JTypeArg::Type(t) | JTypeArg::Extends(t) | JTypeArg::Super(t) => Some(t),
                        JTypeArg::Any => None,
                    };
                    if let Some(tid) = arg_jty.and_then(|t| erase_jtype_in_scope(low, t)) {
                        subst.insert(&tp.name, tid);
                    }
                }
            }
        }
    }

    // Bind method-level type parameters from receiver (extension) or call arguments (including
    // `SuspendLambda` class signatures for `withContext` / `coroutineScope`-style builders).
    if !msig.type_params.is_empty() {
        let non_cont_params = msig
            .params
            .get(..msig.params.len().saturating_sub(1))
            .unwrap_or(&[]);
        let ext_shift =
            usize::from(kc.recv.is_some() && non_cont_params.len() == kc.args.len() + 1);
        if ext_shift == 1 {
            if let (Some(p_sig), Some(recv_e)) = (non_cont_params.first(), kc.recv.as_ref()) {
                bind_sig_var_from_expr(low, kp, p_sig, recv_e, &mut subst, 0);
            }
        }
        for ka in &kc.args {
            if let Some(p_sig) = non_cont_params.get(ext_shift + ka.param as usize) {
                bind_sig_var_from_expr(low, kp, p_sig, &ka.value, &mut subst, 0);
            }
        }
    }

    // Fallback to type-parameter upper bounds for any unbound type variable.
    for tp in &msig.type_params {
        if !subst.contains_key(tp.name.as_ref()) {
            let bound = tp
                .class_bound
                .as_ref()
                .or_else(|| tp.interface_bounds.first());
            if let Some(tid) = bound.and_then(|b| erase_sig_type_tid(symbols, b, &subst, 0)) {
                subst.insert(&tp.name, tid);
            }
        }
    }
    if let Some(csig) = csig.as_ref() {
        for tp in &csig.type_params {
            if !subst.contains_key(tp.name.as_ref()) {
                let bound = tp
                    .class_bound
                    .as_ref()
                    .or_else(|| tp.interface_bounds.first());
                if let Some(tid) = bound.and_then(|b| erase_sig_type_tid(symbols, b, &subst, 0)) {
                    subst.insert(&tp.name, tid);
                }
            }
        }
    }

    erase_sig_type_tid(symbols, ret_sig, &subst, 0)
}

fn bind_sig_var_from_expr<'s>(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    p_sig: &'s SigType,
    arg: &Expr,
    subst: &mut BTreeMap<&'s str, TypeId>,
    depth: u8,
) {
    if depth >= 6 {
        return;
    }
    let symbols = low.cx.symbols();
    // Suspend lambda passed to `withContext`/`coroutineScope`: read its `SuspendClass`'s
    // `FunctionN<..., Continuation<? super R>, Object>` interface signature from DEX ground truth.
    if let ExprKind::KLambda(lam) = &arg.kind {
        if let LambdaOrigin::SuspendClass(cid) = lam.origin {
            if let SigType::Class(p_sc) = p_sig {
                let lam_ty = low.cx.program.class_by_id(cid).ty;
                if let Some(lcsig) = suspend_cached_class_sig(low, lam_ty) {
                    for iface in &lcsig.interfaces {
                        if suspend_sig_class_tid(symbols, iface)
                            == suspend_sig_class_tid(symbols, p_sc)
                        {
                            let p_args = p_sc.parts.last().map_or(&[][..], |p| p.args.as_slice());
                            let a_args = iface.parts.last().map_or(&[][..], |p| p.args.as_slice());
                            for (pa, aa) in p_args.iter().zip(a_args) {
                                bind_sig_type_arg_pair(symbols, pa, aa, subst, depth + 1);
                            }
                            return;
                        }
                    }
                }
            }
        }
        return;
    }
    let arg_jty = if let ExprKind::Local(id) = arg.kind {
        low.local_decl(id)
            .map_or_else(|| arg.ty.clone(), |d| d.ty.clone())
    } else {
        arg.ty.clone()
    };
    let _ = kp;
    bind_sig_var_from_jtype(low, p_sig, &arg_jty, subst, depth);
}

fn bind_sig_type_arg_pair<'s>(
    symbols: &Symbols,
    p_arg: &'s SigTypeArg,
    a_arg: &SigTypeArg,
    subst: &mut BTreeMap<&'s str, TypeId>,
    depth: u8,
) {
    if depth >= 6 {
        return;
    }
    let (
        SigTypeArg::Exact(pt) | SigTypeArg::Extends(pt) | SigTypeArg::Super(pt),
        SigTypeArg::Exact(at) | SigTypeArg::Extends(at) | SigTypeArg::Super(at),
    ) = (p_arg, a_arg)
    else {
        return;
    };
    match (pt, at) {
        (SigType::TypeVar(name), concrete) => {
            if !subst.contains_key(name.as_ref()) {
                if let Some(tid) = erase_sig_type_tid(symbols, concrete, subst, 0) {
                    subst.insert(name.as_ref(), tid);
                }
            }
        }
        (SigType::Class(psc), SigType::Class(asc))
            if suspend_sig_class_tid(symbols, psc) == suspend_sig_class_tid(symbols, asc) =>
        {
            let p_args = psc.parts.last().map_or(&[][..], |p| p.args.as_slice());
            let a_args = asc.parts.last().map_or(&[][..], |p| p.args.as_slice());
            for (pa, aa) in p_args.iter().zip(a_args) {
                bind_sig_type_arg_pair(symbols, pa, aa, subst, depth + 1);
            }
        }
        _ => {}
    }
}

fn bind_sig_var_from_jtype<'s>(
    low: &MethodLowerer<'_, '_>,
    p_sig: &'s SigType,
    arg_jty: &JType,
    subst: &mut BTreeMap<&'s str, TypeId>,
    depth: u8,
) {
    if depth >= 6 {
        return;
    }
    let symbols = low.cx.symbols();
    match p_sig {
        SigType::TypeVar(name) => {
            if !subst.contains_key(name.as_ref()) {
                if let Some(tid) = erase_jtype_in_scope(low, arg_jty) {
                    subst.insert(name.as_ref(), tid);
                }
            }
        }
        SigType::Class(psc) => {
            if let JType::Class { ty, args, .. } = arg_jty {
                if suspend_sig_class_tid(symbols, psc) == Some(*ty) {
                    let p_args = psc.parts.last().map_or(&[][..], |p| p.args.as_slice());
                    for (pa, aa) in p_args.iter().zip(args) {
                        let (
                            SigTypeArg::Exact(pt) | SigTypeArg::Extends(pt) | SigTypeArg::Super(pt),
                            JTypeArg::Type(at) | JTypeArg::Extends(at) | JTypeArg::Super(at),
                        ) = (pa, aa)
                        else {
                            continue;
                        };
                        bind_sig_var_from_jtype(low, pt, at, subst, depth + 1);
                    }
                }
            }
        }
        SigType::Array { dims, elem } => {
            let mut cur = arg_jty;
            for _ in 0..*dims {
                let JType::Array(inner) = cur else {
                    return;
                };
                cur = inner;
            }
            bind_sig_var_from_jtype(low, elem, cur, subst, depth + 1);
        }
        SigType::Base(_) => {}
    }
}

fn erase_sig_type_tid(
    symbols: &Symbols,
    st: &SigType,
    subst: &BTreeMap<&str, TypeId>,
    depth: u8,
) -> Option<TypeId> {
    if depth >= 8 {
        return None;
    }
    match st {
        SigType::Base(p) => symbols.lookup_type(prim_desc(*p)),
        SigType::TypeVar(name) => subst.get(name.as_ref()).copied(),
        SigType::Class(sc) => suspend_sig_class_tid(symbols, sc),
        SigType::Array { dims, elem } => {
            let elem_tid = erase_sig_type_tid(symbols, elem, subst, depth + 1)?;
            let mut desc = String::with_capacity(usize::from(*dims) + 32);
            for _ in 0..*dims {
                desc.push('[');
            }
            desc.push_str(symbols.type_desc(elem_tid));
            symbols.lookup_type(&desc)
        }
    }
}

fn lower_knew<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kn: &'a KNew,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let tid =
        erase_jtype(symbols, &kn.ty).ok_or_else(|| Unverified::NoLowering("KNew type".into()))?;
    let obj = low
        .ssa
        .emit_val(TypeHint::Exact(tid), Some(tid), prov, fuel, |dst| {
            DraftOp::NewInstance { dst, ty: tid }
        })
        .map_err(ssa_to_unverified)?;

    let mut ctor_mid = kn.default.as_ref().map_or(kn.ctor, |d| d.stub);
    let mut proto_params: Vec<TypeId> = symbols
        .get_method(ctor_mid)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map_or_else(Vec::new, |p| p.params.to_vec());

    let mut argv = vec![obj];
    let mut cursor = 0usize;
    if let Some(outer) = &kn.outer {
        let ov = lower_expr(low, outer, true, fuel)?;
        argv.push(ov);
        cursor = 1;
    }
    if let Some(def) = &kn.default {
        let trailing = def.masks.len() + 1;
        let n_kparams = proto_params
            .len()
            .saturating_sub(cursor)
            .saturating_sub(trailing);
        for k_idx in 0..n_kparams {
            let p_tid = proto_params.get(cursor + k_idx).copied();
            if let Some(ka) = kn.args.iter().find(|a| a.param as usize == k_idx) {
                let v = if let Some(pt) = p_tid {
                    lower_call_arg_to_type_id(
                        low,
                        Some(kn.ctor),
                        InvokeKind::Direct,
                        cursor + k_idx,
                        &ka.value,
                        pt,
                        fuel,
                    )?
                } else {
                    lower_expr(low, &ka.value, true, fuel)?
                };
                argv.push(v);
            } else if let Some(pt) = p_tid {
                argv.push(zero_for_type_id(low, pt, prov, fuel)?);
            }
        }
        for &m in &def.masks {
            let mv = low
                .ssa
                .emit_const(
                    ConstValue::I32(m),
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            argv.push(mv);
        }
        let null_m = low
            .ssa
            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
            .map_err(ssa_to_unverified)?;
        argv.push(null_m);
    } else if cursor + kn.args.len() < proto_params.len() {
        // Kotlin `KNew` with omitted default args where `kn.default` was not populated:
        // find synthetic `<init>(P..., int..., DefaultConstructorMarker)V` (R8-aware!).
        let prefix_len = proto_params.len();
        let synth_ctor =
            find_default_ctor_stub(low.cx.program, low.cx.kotlin, tid, kn.ctor, &proto_params);
        if let Some((def_mid, n_masks)) = synth_ctor {
            ctor_mid = def_mid;
            let n_kparams = prefix_len.saturating_sub(cursor);
            let mut masks = vec![0i32; n_masks];
            for k_idx in 0..n_kparams {
                let p_tid = proto_params[cursor + k_idx];
                if let Some(ka) = kn.args.iter().find(|a| a.param as usize == k_idx) {
                    argv.push(lower_call_arg_to_type_id(
                        low,
                        Some(kn.ctor),
                        InvokeKind::Direct,
                        cursor + k_idx,
                        &ka.value,
                        p_tid,
                        fuel,
                    )?);
                } else {
                    if let Some(slot) = masks.get_mut(k_idx / 32) {
                        *slot |= 1i32.wrapping_shl((k_idx % 32) as u32);
                    }
                    argv.push(zero_for_type_id(low, p_tid, prov, fuel)?);
                }
            }
            for m in masks {
                let mv = low
                    .ssa
                    .emit_const(
                        ConstValue::I32(m),
                        TypeHint::Int32,
                        symbols.lookup_type("I"),
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                argv.push(mv);
            }
            let null_m = low
                .ssa
                .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
                .map_err(ssa_to_unverified)?;
            argv.push(null_m);
        } else {
            for (i, ka) in kn.args.iter().enumerate() {
                let v = if let Some(&pt) = proto_params.get(cursor + i) {
                    lower_call_arg_to_type_id(
                        low,
                        Some(kn.ctor),
                        InvokeKind::Direct,
                        cursor + i,
                        &ka.value,
                        pt,
                        fuel,
                    )?
                } else {
                    lower_expr(low, &ka.value, true, fuel)?
                };
                argv.push(v);
            }
        }
        let _ = &mut proto_params;
    } else {
        for (i, ka) in kn.args.iter().enumerate() {
            let v = if let Some(&pt) = proto_params.get(cursor + i) {
                lower_call_arg_to_type_id(
                    low,
                    Some(kn.ctor),
                    InvokeKind::Direct,
                    cursor + i,
                    &ka.value,
                    pt,
                    fuel,
                )?
            } else {
                lower_expr(low, &ka.value, true, fuel)?
            };
            argv.push(v);
        }
    }

    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(ctor_mid),
                args: argv,
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    let _ = res_ty;
    Ok(obj)
}

fn lower_klambda<'a>(
    low: &mut MethodLowerer<'a, '_>,
    _kp: &KotlinProgram,
    lam: &'a KLambda,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    // A composable lambda of a plain lambda class is created as any other: no factory call.
    if lam.composable && !matches!(lam.origin, LambdaOrigin::KotlinClass(_)) {
        let block_cid = match &lam.origin {
            LambdaOrigin::D8Class { class, .. }
            | LambdaOrigin::R8Group { class, .. }
            | LambdaOrigin::SuspendClass(class) => *class,
            _ => return Err(Unverified::NoLowering("composable lambda origin".into())),
        };
        let block_def = low
            .cx
            .program
            .get_class_by_id(block_cid)
            .ok_or_else(|| Unverified::NoLowering("composable lambda class".into()))?;
        let block_ty = block_def.ty;
        let cls_v = low
            .ssa
            .emit_const(ConstValue::Class(block_ty), TypeHint::Ref, None, prov, fuel)
            .map_err(ssa_to_unverified)?;
        let mut pseudo_args = vec![cls_v];
        // Collect captured values matching `block_def`'s `<init>` parameters (e.g. `Capturing$1(x)`).
        if let Some(ctor) = block_def.methods.iter().find(|m| {
            symbols
                .get_method(m.id)
                .and_then(|ms| symbols.get_string(ms.name))
                == Some("<init>")
        }) {
            let c_params: Vec<TypeId> = symbols
                .get_method(ctor.id)
                .and_then(|ms| symbols.get_proto(ms.proto))
                .map_or_else(Vec::new, |p| p.params.to_vec());
            if !c_params.is_empty() {
                let mut free_locals: Vec<dexrs_ast::LocalId> = Vec::new();
                let mut bound_locals: std::collections::BTreeSet<dexrs_ast::LocalId> =
                    lam.params.iter().map(|p| p.local).collect();
                collect_kblock_captures(&lam.body, &mut bound_locals, &mut free_locals, 0);
                let mut used_this = false;
                for &pt in &c_params {
                    if !used_this && pt == low.class.ty {
                        if let Some(tv) = low.this_val {
                            used_this = true;
                            pseudo_args.push(tv);
                            continue;
                        }
                    }
                    let picked = free_locals
                        .iter()
                        .copied()
                        .find(|&fl| {
                            low.local_decl(fl).and_then(|d| erase_jtype(symbols, &d.ty)) == Some(pt)
                        })
                        .or_else(|| free_locals.first().copied());
                    if let Some(fl) = picked {
                        if let Some(pos) = free_locals.iter().position(|&x| x == fl) {
                            free_locals.remove(pos);
                        }
                        let vk = low.var_of(fl);
                        pseudo_args.push(low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?);
                    } else {
                        pseudo_args.push(zero_for_type_id(low, pt, prov, fuel)?);
                    }
                }
            }
        }
        let em = low.ssa.add_extern(ExternMethod {
            class: low.cx.program.object_type(),
            name: PSEUDO_COMPOSABLE_LAMBDA.into(),
            descriptor: "()Ljava/lang/Object;".into(),
        });
        let tid = erase_jtype(symbols, res_ty);
        return low
            .ssa
            .emit_val(
                tid.map_or(TypeHint::Ref, TypeHint::Exact),
                tid,
                prov,
                fuel,
                |dst| DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Extern(em),
                    args: pseudo_args,
                },
            )
            .map_err(ssa_to_unverified);
    }

    match &lam.origin {
        LambdaOrigin::D8Class { class, .. }
        | LambdaOrigin::R8Group { class, .. }
        | LambdaOrigin::KotlinClass(class)
        | LambdaOrigin::SuspendClass(class) => {
            let r8_tag = match lam.origin {
                LambdaOrigin::R8Group {
                    id_param, id_value, ..
                } => Some((id_param as usize, id_value)),
                _ => None,
            };
            let def = low
                .cx
                .program
                .get_class_by_id(*class)
                .ok_or_else(|| Unverified::NoLowering("kotlin lambda class".into()))?;
            let ty = def.ty;
            // Stateless singleton (`INSTANCE` or R8-renamed `static final` field of type `ty`)
            // when not an R8 merged group or SuspendLambda.
            if r8_tag.is_none() && !matches!(lam.origin, LambdaOrigin::SuspendClass(_)) {
                let inst_f = def
                    .fields
                    .iter()
                    .find(|f| {
                        f.access.is_static()
                            && symbols.get_field(f.id).is_some_and(|fs| {
                                fs.ty == ty && symbols.get_string(fs.name) == Some("INSTANCE")
                            })
                    })
                    .or_else(|| {
                        def.fields.iter().find(|f| {
                            f.access.is_static()
                                && f.access.is_final()
                                && symbols.get_field(f.id).is_some_and(|fs| fs.ty == ty)
                        })
                    });
                if let Some(inst_f) = inst_f {
                    return low
                        .ssa
                        .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
                            DraftOp::StaticGet {
                                dst,
                                kind: ElemKind::Object,
                                field: FieldTarget::Field(inst_f.id),
                            }
                        })
                        .map_err(ssa_to_unverified);
                }
            }
            // Otherwise allocate `new C(captures.., [null])`, matching free captured locals in
            // `lam.body` against `C`'s constructor parameter types!
            let ctor_opt = def.methods.iter().find(|m| {
                symbols
                    .get_method(m.id)
                    .and_then(|ms| symbols.get_string(ms.name))
                    == Some("<init>")
            });
            let (ctor_target, params): (InvokeTarget, Vec<TypeId>) = if let Some(ctor) = ctor_opt {
                let ps = symbols
                    .get_method(ctor.id)
                    .and_then(|ms| symbols.get_proto(ms.proto))
                    .map_or_else(Vec::new, |p| p.params.to_vec());
                (InvokeTarget::Method(ctor.id), ps)
            } else if let Some(sup_ty) = low.cx.program.superclass(ty) {
                let t = crate::java::lookup_ctor(symbols, sup_ty, &[]).map_or_else(
                    || {
                        let em = low.ssa.add_extern(ExternMethod {
                            class: sup_ty,
                            name: "<init>".into(),
                            descriptor: "()V".into(),
                        });
                        InvokeTarget::Extern(em)
                    },
                    InvokeTarget::Method,
                );
                (t, Vec::new())
            } else {
                return Err(Unverified::NoLowering("kotlin lambda <init>".into()));
            };
            let obj = low
                .ssa
                .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
                    DraftOp::NewInstance { dst, ty }
                })
                .map_err(ssa_to_unverified)?;
            let mut free_locals: Vec<dexrs_ast::LocalId> = Vec::new();
            let mut bound_locals: std::collections::BTreeSet<dexrs_ast::LocalId> =
                lam.params.iter().map(|p| p.local).collect();
            collect_kblock_captures(&lam.body, &mut bound_locals, &mut free_locals, 0);
            let mut free_idx = 0usize;
            let mut used_this = false;
            let mut argv = vec![obj];
            for (pi, &pt) in params.iter().enumerate() {
                if let Some((tag_idx, tag_val)) = r8_tag {
                    if pi == tag_idx {
                        let tv = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(tag_val),
                                TypeHint::Int32,
                                Some(pt),
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        argv.push(tv);
                        continue;
                    }
                }
                // SuspendLambda's trailing Continuation param is always `null`.
                let is_suspend_cont = matches!(lam.origin, LambdaOrigin::SuspendClass(_))
                    && pi + 1 == params.len()
                    && low.cx.kotlin.is_some_and(|kp| {
                        kp.runtime().types(RuntimeRole::Continuation).contains(&pt)
                    });
                if is_suspend_cont {
                    argv.push(zero_for_type_id(low, pt, prov, fuel)?);
                    continue;
                }
                // Check if `this` matches the enclosing class capture.
                if !used_this && pt == low.class.ty {
                    if let Some(tv) = low.this_val {
                        used_this = true;
                        argv.push(tv);
                        continue;
                    }
                }
                // Match next free captured local whose erased type matches `pt` (or next free local).
                let mut picked: Option<dexrs_ast::LocalId> = None;
                for &fl in free_locals.get(free_idx..).unwrap_or_default() {
                    if low.local_decl(fl).and_then(|d| erase_jtype(symbols, &d.ty)) == Some(pt) {
                        picked = Some(fl);
                        break;
                    }
                }
                if picked.is_none() {
                    picked = free_locals.get(free_idx).copied();
                }
                if let Some(fl) = picked {
                    if let Some(pos) = free_locals.iter().position(|&x| x == fl) {
                        free_locals.remove(pos);
                    }
                    let vk = low.var_of(fl);
                    let fv = low.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?;
                    // Captured `var` unwrapped from `kotlin.jvm.internal.Ref$*Ref`: re-box into
                    // `new Ref$*Ref()` when the lambda constructor expects a `RefBoxes` type while
                    // the local holds the unwrapped primitive/reference value.
                    let is_ref_box =
                        low.cx.kotlin.is_some_and(|kp| {
                            kp.runtime().types(RuntimeRole::RefBoxes).contains(&pt)
                        }) && low.ssa.val_type(fv) != Some(pt);
                    if is_ref_box {
                        let ref_obj = low
                            .ssa
                            .emit_val(TypeHint::Exact(pt), Some(pt), prov, fuel, |dst| {
                                DraftOp::NewInstance { dst, ty: pt }
                            })
                            .map_err(ssa_to_unverified)?;
                        let init_t = lookup_ctor(symbols, pt, &[]).map_or_else(
                            || {
                                let em = low.ssa.add_extern(ExternMethod {
                                    class: pt,
                                    name: "<init>".into(),
                                    descriptor: "()V".into(),
                                });
                                InvokeTarget::Extern(em)
                            },
                            InvokeTarget::Method,
                        );
                        low.ssa
                            .emit(
                                DraftOp::Invoke {
                                    dst: None,
                                    kind: InvokeKind::Direct,
                                    target: init_t,
                                    args: vec![ref_obj],
                                },
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        if !low.ssa.is_zero_const(fv) {
                            let ref_field = low
                                .cx
                                .program
                                .class(pt)
                                .and_then(|cdef| {
                                    let mut inst_fields =
                                        cdef.fields.iter().filter(|f| !f.access.is_static());
                                    let first = inst_fields.next()?;
                                    inst_fields.next().is_none().then_some(first.id)
                                })
                                .or_else(|| {
                                    let elem_desc = match symbols.type_desc(pt) {
                                        "Lkotlin/jvm/internal/Ref$BooleanRef;" => "Z",
                                        "Lkotlin/jvm/internal/Ref$ByteRef;" => "B",
                                        "Lkotlin/jvm/internal/Ref$CharRef;" => "C",
                                        "Lkotlin/jvm/internal/Ref$ShortRef;" => "S",
                                        "Lkotlin/jvm/internal/Ref$IntRef;" => "I",
                                        "Lkotlin/jvm/internal/Ref$LongRef;" => "J",
                                        "Lkotlin/jvm/internal/Ref$FloatRef;" => "F",
                                        "Lkotlin/jvm/internal/Ref$DoubleRef;" => "D",
                                        _ => "Ljava/lang/Object;",
                                    };
                                    symbols.lookup_type(elem_desc).and_then(|elem_ty| {
                                        symbols.lookup_field(pt, "element", elem_ty)
                                    })
                                });
                            if let Some(fid) = ref_field {
                                let ek = field_elem_kind(symbols, fid);
                                low.ssa
                                    .emit(
                                        DraftOp::InstancePut {
                                            kind: ek,
                                            obj: ref_obj,
                                            field: fid,
                                            value: fv,
                                        },
                                        prov,
                                        fuel,
                                    )
                                    .map_err(ssa_to_unverified)?;
                            }
                        }
                        argv.push(ref_obj);
                    } else {
                        argv.push(fv);
                    }
                } else {
                    argv.push(zero_for_type_id(low, pt, prov, fuel)?);
                }
                let _ = &mut free_idx;
            }
            low.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: ctor_target,
                        args: argv,
                    },
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            Ok(obj)
        }
        LambdaOrigin::Impl(impl_m) => {
            let params: Vec<dexrs_ast::LocalId> = lam.params.iter().map(|p| p.local).collect();
            let _ = (&params, impl_m, PendingLambda::clone);
            Err(Unverified::NoLowering("kotlin lambda impl".into()))
        }
        LambdaOrigin::InvokeCustom(cs) => {
            let tid = erase_jtype(symbols, res_ty);
            low.ssa
                .emit_val(
                    tid.map_or(TypeHint::Ref, TypeHint::Exact),
                    tid,
                    prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Custom,
                        target: InvokeTarget::CallSite(*cs),
                        args: Vec::new(),
                    },
                )
                .map_err(ssa_to_unverified)
        }
    }
}

fn lower_callable_ref<'a>(
    low: &mut MethodLowerer<'a, '_>,
    recv: Option<&'a Expr>,
    _target: &RefTarget,
    origin: Option<dexrs_model::ClassId>,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let Some(cid) = origin else {
        return Err(Unverified::NoLowering("callable ref without origin".into()));
    };
    let def = low
        .cx
        .program
        .get_class_by_id(cid)
        .ok_or_else(|| Unverified::NoLowering("callable ref class".into()))?;
    let ty = def.ty;
    if recv.is_none() {
        if let Some(inst_f) = def.fields.iter().find(|f| {
            f.access.is_static()
                && symbols.get_field(f.id).is_some_and(|fs| {
                    fs.ty == ty && symbols.get_string(fs.name) == Some("INSTANCE")
                })
        }) {
            return low
                .ssa
                .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
                    DraftOp::StaticGet {
                        dst,
                        kind: ElemKind::Object,
                        field: FieldTarget::Field(inst_f.id),
                    }
                })
                .map_err(ssa_to_unverified);
        }
    }
    let obj = low
        .ssa
        .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
            DraftOp::NewInstance { dst, ty }
        })
        .map_err(ssa_to_unverified)?;
    let ctor = def
        .methods
        .iter()
        .find(|m| {
            symbols
                .get_method(m.id)
                .and_then(|ms| symbols.get_string(ms.name))
                == Some("<init>")
        })
        .ok_or_else(|| Unverified::NoLowering("callable ref <init>".into()))?;
    let mut argv = vec![obj];
    if let Some(r) = recv {
        argv.push(lower_expr(low, r, true, fuel)?);
    }
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(ctor.id),
                args: argv,
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    let _ = res_ty;
    Ok(obj)
}

// ---------------------------------------------------------------------------
// Properties, ObjectRef, CoroutineContext, Remember, BackingField, IsInitialized
// ---------------------------------------------------------------------------

/// Resolved property metadata across both same-unit ASTs and cross-unit `ProgramFacts`.
pub(crate) struct PropInfo {
    pub(crate) getter: Option<MethodId>,
    pub(crate) setter: Option<MethodId>,
    pub(crate) field: Option<FieldId>,
    pub(crate) lateinit: bool,
    pub(crate) name: String,
}

pub(crate) fn lookup_property_info(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    pid: PropertyId,
) -> Option<PropInfo> {
    if let Some(prop) = low
        .cx
        .class_by_id
        .get(&pid.class)
        .and_then(|cls| cls.kotlin.as_deref())
        .and_then(|kc| kc.properties.get(pid.index as usize))
    {
        return Some(PropInfo {
            getter: prop.getter,
            setter: prop.setter,
            field: prop.field,
            lateinit: prop.lateinit,
            name: prop.name.to_string(),
        });
    }
    let grp = kp
        .facts()
        .property_groups(pid.class)
        .get(pid.index as usize)?;
    let (lateinit, name) = kp
        .index()
        .metadata(pid.class)
        .and_then(|m| match &m.metadata {
            dexrs_kotlin::KotlinMetadata::Class(c) => c.properties.get(pid.index as usize),
            dexrs_kotlin::KotlinMetadata::FileFacade(p)
            | dexrs_kotlin::KotlinMetadata::MultiFileClassPart { package: p, .. } => {
                p.properties.get(pid.index as usize)
            }
            _ => None,
        })
        .map_or((false, String::new()), |kp_prop| {
            (kp_prop.flags.is_lateinit(), kp_prop.name.clone())
        });
    Some(PropInfo {
        getter: grp.getter,
        setter: grp.setter,
        field: grp.field,
        lateinit,
        name,
    })
}

/// Emits `CheckCast(owner_ty)` on `obj` when `obj`'s lowered SSA type is not already a subtype
/// of `owner_ty` (re-materialising smart casts stripped by `SmartCastPass`).
pub(crate) fn ensure_smart_cast_recv(
    low: &mut MethodLowerer<'_, '_>,
    obj: DraftVal,
    owner_ty: TypeId,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if let Some(cur_ty) = low.ssa.val_type(obj) {
        if cur_ty == owner_ty || low.cx.program.is_subtype(cur_ty, owner_ty) == Subtype::Yes {
            return Ok(obj);
        }
    }
    low.ssa
        .emit_val(
            TypeHint::Exact(owner_ty),
            Some(owner_ty),
            prov,
            fuel,
            |dst| DraftOp::CheckCast {
                dst,
                obj,
                ty: owner_ty,
            },
        )
        .map_err(ssa_to_unverified)
}

/// Resolves an interface/virtual property accessor `mid` against a concrete receiver type `recv_ty`,
/// returning `(InvokeKind, MethodId)`. Never emits `Virtual` on an interface method.
fn resolve_accessor_on_recv(
    program: &dexrs_model::Program<'_>,
    kp: Option<&KotlinProgram>,
    mid: MethodId,
    recv_ty: Option<TypeId>,
) -> (InvokeKind, MethodId) {
    let base_kind = invoke_kind_for(program, kp, mid, false);
    if base_kind != InvokeKind::Interface {
        return (base_kind, mid);
    }
    let Some(mut cur_ty) = recv_ty else {
        return (base_kind, mid);
    };
    let is_concrete = program
        .class_decl(cur_ty)
        .is_some_and(|cd| !cd.access.is_interface());
    if !is_concrete {
        return (base_kind, mid);
    }
    let symbols = program.symbols();
    let Some(ms) = symbols.get_method(mid) else {
        return (base_kind, mid);
    };
    let Some(mname) = symbols.get_string(ms.name) else {
        return (base_kind, mid);
    };
    let mut visited = 0usize;
    while visited < 64 {
        visited += 1;
        if let Some(found) = symbols.lookup_method(cur_ty, mname, ms.proto) {
            if program.method_def(found).is_some()
                || program
                    .class_decl(cur_ty)
                    .is_some_and(|cd| !cd.access.is_interface())
            {
                return (InvokeKind::Virtual, found);
            }
        }
        let Some(sup) = program.superclass(cur_ty) else {
            break;
        };
        if sup == cur_ty {
            break;
        }
        cur_ty = sup;
    }
    (base_kind, mid)
}

/// If `mid` is a static method on a `MultiFileClassPart` (`k = 5`), redirects it to the matching
/// static forwarder method on its `MultiFileClassFacade` (`k = 4`) when present in `symbols`.
fn resolve_multifile_facade_method(
    program: &dexrs_model::Program<'_>,
    kp: &KotlinProgram,
    mid: MethodId,
) -> MethodId {
    let symbols = program.symbols();
    let Some(ms) = symbols.get_method(mid) else {
        return mid;
    };
    let Some(cls) = program.class(ms.class) else {
        return mid;
    };
    let Some(meta) = kp.index().metadata(cls.id) else {
        return mid;
    };
    let dexrs_kotlin::KotlinMetadata::MultiFileClassPart {
        facade_class_name, ..
    } = &meta.metadata
    else {
        return mid;
    };
    let facade_desc = format!("L{facade_class_name};");
    if let (Some(fty), Some(mname)) = (
        symbols.lookup_type(&facade_desc),
        symbols.get_string(ms.name),
    ) {
        if let Some(fmid) = symbols.lookup_method(fty, mname, ms.proto) {
            return fmid;
        }
    }
    mid
}

/// Whether an `ObjectRef(obj_ty)` qualifier matches a static target declared on `target_cls`
/// (same class, subclass/supertype, companion, or outer/enclosing class).
fn object_ref_matches_static_owner(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    obj_ty: TypeId,
    target_cls: TypeId,
) -> bool {
    let program = low.cx.program;
    let related = |a: TypeId, b: TypeId| {
        a == b
            || program.is_subtype(a, b) == Subtype::Yes
            || program.is_subtype(b, a) == Subtype::Yes
    };
    if related(obj_ty, target_cls) {
        return true;
    }
    let outer_of = |ty: TypeId| -> Option<TypeId> {
        if let Some(cid) = program.class_id(ty) {
            if let Some(&outer_cid) = kp.facts().companions().get(&cid) {
                if let Some(outer_def) = program.get_class_by_id(outer_cid) {
                    return Some(outer_def.ty);
                }
            }
        }
        if let Some(dexrs_model::Enclosing::Class(et)) = program.class_decl(ty).map(|d| d.enclosing)
        {
            return Some(et);
        }
        None
    };
    if let Some(obj_outer) = outer_of(obj_ty) {
        if related(obj_outer, target_cls) {
            return true;
        }
    }
    if let Some(tgt_outer) = outer_of(target_cls) {
        if related(obj_ty, tgt_outer) {
            return true;
        }
    }
    let ast_companion_of = |outer_ty: TypeId| -> Option<TypeId> {
        let comp_cid = low
            .cx
            .class_by_ty
            .get(&outer_ty)
            .and_then(|c| c.kotlin.as_deref())
            .and_then(|kc| kc.companion)?;
        low.cx.class_by_id.get(&comp_cid).map(|c| c.ty)
    };
    if let Some(comp_ty) = ast_companion_of(obj_ty) {
        if related(comp_ty, target_cls) {
            return true;
        }
    }
    if let Some(comp_ty) = ast_companion_of(target_cls) {
        if related(obj_ty, comp_ty) {
            return true;
        }
    }
    if program.class_id(obj_ty).is_none() || program.class_id(target_cls).is_none() {
        let symbols = low.cx.symbols();
        let obj_desc = symbols.type_desc(obj_ty);
        let tgt_desc = symbols.type_desc(target_cls);
        let is_companion_desc = |outer: &str, inner: &str| {
            outer
                .strip_suffix(';')
                .and_then(|p| inner.strip_prefix(p))
                .is_some_and(|rest| rest == "$Companion;")
        };
        if is_companion_desc(obj_desc, tgt_desc) || is_companion_desc(tgt_desc, obj_desc) {
            return true;
        }
    }
    false
}

/// Reads a Kotlin or Java-getter property (`docs/VERIFY.md` §2.2).
/// Whether `prop` reads a static field or a 0-parameter `@JvmStatic` getter on a class matching
/// `obj_ty` (so an `ObjectRef(obj_ty)` qualifier such as `Dispatchers` in `Dispatchers.Main` is
/// purely syntactic and must NOT emit `sget Dispatchers.INSTANCE`).
fn prop_read_is_static_no_recv(
    low: &MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    obj_ty: TypeId,
    prop: &PropRef,
) -> bool {
    let symbols = low.cx.symbols();
    match prop {
        PropRef::JavaGetter { get, .. } => {
            let is_static = low
                .cx
                .program
                .method_def(*get)
                .and_then(|(c, i)| c.methods.get(i))
                .is_some_and(|d| d.access.is_static());
            let matches_sig_and_owner = symbols.get_method(*get).is_some_and(|ms| {
                object_ref_matches_static_owner(low, kp, obj_ty, ms.class)
                    && symbols
                        .get_proto(ms.proto)
                        .is_some_and(|pr| pr.params.is_empty())
            });
            is_static && matches_sig_and_owner
        }
        PropRef::Kotlin(pid) => lookup_property_info(low, kp, *pid).is_some_and(|p| {
            if let Some(getter) = p.getter {
                let is_static = low
                    .cx
                    .program
                    .method_def(getter)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_some_and(|d| d.access.is_static());
                let matches_sig_and_owner = symbols.get_method(getter).is_some_and(|ms| {
                    object_ref_matches_static_owner(low, kp, obj_ty, ms.class)
                        && symbols
                            .get_proto(ms.proto)
                            .is_some_and(|pr| pr.params.is_empty())
                });
                is_static && matches_sig_and_owner
            } else if let Some(fid) = p.field {
                let is_static = low
                    .cx
                    .program
                    .field_def(fid)
                    .and_then(|(c, i)| c.fields.get(i))
                    .is_some_and(|d| d.access.is_static());
                is_static
                    && symbols.get_field(fid).is_some_and(|fs| {
                        object_ref_matches_static_owner(low, kp, obj_ty, fs.class)
                    })
            } else {
                false
            }
        }),
    }
}

pub(crate) fn read_property(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    recv: Option<DraftVal>,
    prop: &PropRef,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    match prop {
        PropRef::JavaGetter { get, .. } => {
            let is_static = low
                .cx
                .program
                .method_def(*get)
                .and_then(|(c, i)| c.methods.get(i))
                .is_some_and(|d| d.access.is_static());
            let (kind, target_mid, argv) = if is_static {
                (InvokeKind::Static, *get, Vec::new())
            } else {
                let mut r = recv.or(low.this_val).ok_or_else(|| {
                    Unverified::NoLowering("property getter without receiver".into())
                })?;
                let recv_ty = low.ssa.val_type(r);
                let (k, t_mid) =
                    resolve_accessor_on_recv(low.cx.program, low.cx.kotlin, *get, recv_ty);
                if let Some(owner_ty) = symbols.get_method(t_mid).map(|ms| ms.class) {
                    r = ensure_smart_cast_recv(low, r, owner_ty, prov, fuel)?;
                }
                (k, t_mid, vec![r])
            };
            emit_invoke_result(
                low,
                kind,
                InvokeTarget::Method(target_mid),
                argv,
                res_ty,
                prov,
                true,
                fuel,
            )
        }
        PropRef::Kotlin(pid) => {
            let Some(p) = lookup_property_info(low, kp, *pid) else {
                return Err(Unverified::NoLowering("unknown kotlin property".into()));
            };
            if let Some(getter) = p.getter {
                let is_static = low
                    .cx
                    .program
                    .method_def(getter)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_some_and(|d| d.access.is_static());
                let (kind, target_mid, argv) = if is_static {
                    let target = resolve_multifile_facade_method(low.cx.program, kp, getter);
                    let takes_recv = symbols
                        .get_method(target)
                        .and_then(|ms| symbols.get_proto(ms.proto))
                        .is_some_and(|pr| pr.params.len() == 1);
                    let args = if takes_recv {
                        if let Some(r) = recv.or(low.this_val) {
                            vec![r]
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    };
                    (InvokeKind::Static, target, args)
                } else {
                    let mut r = recv.or(low.this_val).ok_or_else(|| {
                        Unverified::NoLowering("kotlin getter without receiver".into())
                    })?;
                    let recv_ty = low.ssa.val_type(r);
                    let (k, t_mid) =
                        resolve_accessor_on_recv(low.cx.program, low.cx.kotlin, getter, recv_ty);
                    if let Some(owner_ty) = symbols.get_method(t_mid).map(|ms| ms.class) {
                        r = ensure_smart_cast_recv(low, r, owner_ty, prov, fuel)?;
                    }
                    (k, t_mid, vec![r])
                };
                return emit_invoke_result(
                    low,
                    kind,
                    InvokeTarget::Method(target_mid),
                    argv,
                    res_ty,
                    prov,
                    true,
                    fuel,
                );
            }
            if let Some(fid) = p.field {
                let is_static = low
                    .cx
                    .program
                    .field_def(fid)
                    .and_then(|(c, i)| c.fields.get(i))
                    .is_some_and(|d| d.access.is_static());
                let ek = field_elem_kind(symbols, fid);
                let tid = erase_jtype(symbols, res_ty);
                let hint = type_hint_of_jtype(symbols, res_ty);
                let val = if is_static {
                    low.ssa
                        .emit_val(hint, tid, prov, fuel, |dst| DraftOp::StaticGet {
                            dst,
                            kind: ek,
                            field: FieldTarget::Field(fid),
                        })
                        .map_err(ssa_to_unverified)?
                } else {
                    let mut obj = recv.or(low.this_val).ok_or_else(|| {
                        Unverified::NoLowering("kotlin field read without receiver".into())
                    })?;
                    if let Some(owner_ty) = symbols.get_field(fid).map(|fs| fs.class) {
                        obj = ensure_smart_cast_recv(low, obj, owner_ty, prov, fuel)?;
                    }
                    low.ssa
                        .emit_val(hint, tid, prov, fuel, |dst| DraftOp::InstanceGet {
                            dst,
                            kind: ek,
                            obj,
                            field: fid,
                        })
                        .map_err(ssa_to_unverified)?
                };
                if p.lateinit {
                    return emit_lateinit_check(low, kp, val, &p.name, prov, fuel);
                }
                return Ok(val);
            }
            Err(Unverified::NoLowering(
                "kotlin property without getter or field".into(),
            ))
        }
    }
}

/// Writes a Kotlin or Java-setter property (`docs/VERIFY.md` §2.2).
pub(crate) fn write_property(
    low: &mut MethodLowerer<'_, '_>,
    recv: Option<DraftVal>,
    prop: &PropRef,
    val: DraftVal,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let symbols = low.cx.symbols();
    match prop {
        PropRef::JavaGetter {
            set: Some(setter), ..
        } => {
            let is_static = low
                .cx
                .program
                .method_def(*setter)
                .and_then(|(c, i)| c.methods.get(i))
                .is_some_and(|d| d.access.is_static());
            let kind = invoke_kind_for(low.cx.program, low.cx.kotlin, *setter, is_static);
            let argv = if is_static {
                vec![val]
            } else {
                vec![
                    recv.or(low.this_val).ok_or_else(|| {
                        Unverified::NoLowering("property setter without receiver".into())
                    })?,
                    val,
                ]
            };
            low.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind,
                        target: InvokeTarget::Method(*setter),
                        args: argv,
                    },
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)
        }
        PropRef::Kotlin(pid) => {
            let Some(kp) = low.cx.kotlin else {
                return Err(Unverified::NoLowering(
                    "kotlin property write without kotlin ctx".into(),
                ));
            };
            let Some(p) = lookup_property_info(low, kp, *pid) else {
                return Err(Unverified::NoLowering("unknown kotlin property".into()));
            };
            if let Some(setter) = p.setter {
                let is_static = low
                    .cx
                    .program
                    .method_def(setter)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_some_and(|d| d.access.is_static());
                let kind = invoke_kind_for(low.cx.program, low.cx.kotlin, setter, is_static);
                let argv = if is_static {
                    vec![val]
                } else {
                    vec![
                        recv.or(low.this_val).ok_or_else(|| {
                            Unverified::NoLowering("kotlin setter without receiver".into())
                        })?,
                        val,
                    ]
                };
                return low
                    .ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind,
                            target: InvokeTarget::Method(setter),
                            args: argv,
                        },
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified);
            }
            if let Some(fid) = p.field {
                let is_static = low
                    .cx
                    .program
                    .field_def(fid)
                    .and_then(|(c, i)| c.fields.get(i))
                    .is_some_and(|d| d.access.is_static());
                let ek = field_elem_kind(symbols, fid);
                if is_static {
                    return low
                        .ssa
                        .emit(
                            DraftOp::StaticPut {
                                kind: ek,
                                field: fid,
                                value: val,
                            },
                            prov,
                            fuel,
                        )
                        .map_err(ssa_to_unverified);
                }
                let obj = recv.or(low.this_val).ok_or_else(|| {
                    Unverified::NoLowering("kotlin field write without receiver".into())
                })?;
                return low
                    .ssa
                    .emit(
                        DraftOp::InstancePut {
                            kind: ek,
                            obj,
                            field: fid,
                            value: val,
                        },
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified);
            }
            Err(Unverified::NoLowering(
                "kotlin property without setter or field".into(),
            ))
        }
        PropRef::JavaGetter { set: None, .. } => Err(Unverified::NoLowering(
            "read-only JavaGetter property".into(),
        )),
    }
}

pub(crate) fn emit_lateinit_check(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    val: DraftVal,
    name: &str,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let ok_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let throw_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = low.ssa.fresh_temp();
    low.ssa.write_var(res_vk, val);
    low.ssa
        .terminate_if(Cond::Ne, val, None, ok_b, throw_b, prov)
        .map_err(ssa_to_unverified)?;
    low.ssa
        .seal_block(throw_b, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.switch_to(throw_b);
    let target = kp
        .runtime()
        .methods(RuntimeRole::ThrowUninitializedProperty)
        .first()
        .copied()
        .map_or_else(
            || {
                let cls = low
                    .cx
                    .symbols()
                    .lookup_type("Lkotlin/jvm/internal/Intrinsics;")
                    .unwrap_or_else(|| low.cx.program.object_type());
                let em = low.ssa.add_extern(ExternMethod {
                    class: cls,
                    name: "throwUninitializedPropertyAccessException".into(),
                    descriptor: "(Ljava/lang/String;)V".into(),
                });
                InvokeTarget::Extern(em)
            },
            InvokeTarget::Method,
        );
    let str_ty = low.cx.symbols().lookup_type("Ljava/lang/String;");
    let tid = low.ssa.add_str(name);
    let nv = low
        .ssa
        .emit_const(
            ConstValue::Text(tid),
            str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            str_ty,
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target,
                args: vec![nv],
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    let null_v = low
        .ssa
        .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
        .map_err(ssa_to_unverified)?;
    low.ssa.write_var(res_vk, null_v);
    low.ssa
        .terminate_goto(ok_b, prov)
        .map_err(ssa_to_unverified)?;

    low.ssa.seal_block(ok_b, fuel).map_err(ssa_to_unverified)?;
    low.ssa.switch_to(ok_b);
    low.ssa.read_var(res_vk, fuel).map_err(ssa_to_unverified)
}

fn lower_object_ref(
    low: &mut MethodLowerer<'_, '_>,
    ty: TypeId,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    // 1. Check for `RuntimeRole::Unit` field or literal `INSTANCE` static field on `ty`.
    if let Some(kp) = low.cx.kotlin {
        if kp.runtime().types(RuntimeRole::Unit).contains(&ty) {
            if let Some(&uf) = kp.runtime().fields(RuntimeRole::Unit).first() {
                return low
                    .ssa
                    .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
                        DraftOp::StaticGet {
                            dst,
                            kind: ElemKind::Object,
                            field: FieldTarget::Field(uf),
                        }
                    })
                    .map_err(ssa_to_unverified);
            }
        }
    }
    if let Some(def) = low.cx.program.class(ty) {
        if let Some(f) = def.fields.iter().find(|f| {
            f.access.is_static()
                && symbols.get_field(f.id).is_some_and(|fs| {
                    fs.ty == ty && symbols.get_string(fs.name) == Some("INSTANCE")
                })
        }) {
            return low
                .ssa
                .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
                    DraftOp::StaticGet {
                        dst,
                        kind: ElemKind::Object,
                        field: FieldTarget::Field(f.id),
                    }
                })
                .map_err(ssa_to_unverified);
        }
    }
    // 2. Companion object: either `ty` IS the companion class (static field on outer class) OR
    //    `ty` IS the outer class (static field `Companion` / companion-typed field on `ty`).
    if let Some(def) = low.cx.program.class(ty) {
        if let Some(kp) = low.cx.kotlin {
            if let Some(&outer_cid) = kp.facts().companions().get(&def.id) {
                if let Some(outer_def) = low.cx.program.get_class_by_id(outer_cid) {
                    if let Some(f) = outer_def.fields.iter().find(|f| {
                        f.access.is_static()
                            && symbols.get_field(f.id).is_some_and(|fs| fs.ty == ty)
                    }) {
                        return low
                            .ssa
                            .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
                                DraftOp::StaticGet {
                                    dst,
                                    kind: ElemKind::Object,
                                    field: FieldTarget::Field(f.id),
                                }
                            })
                            .map_err(ssa_to_unverified);
                    }
                }
            }
            // Reverse lookup: `ty` is the outer class that owns a companion class.
            if let Some((&comp_cid, _)) = kp
                .facts()
                .companions()
                .iter()
                .find(|&(_, &outer_cid)| outer_cid == def.id)
            {
                if let Some(comp_def) = low.cx.program.get_class_by_id(comp_cid) {
                    let comp_ty = comp_def.ty;
                    if let Some(f) = def.fields.iter().find(|f| {
                        f.access.is_static()
                            && symbols.get_field(f.id).is_some_and(|fs| fs.ty == comp_ty)
                    }) {
                        return low
                            .ssa
                            .emit_val(TypeHint::Exact(comp_ty), Some(comp_ty), prov, fuel, |dst| {
                                DraftOp::StaticGet {
                                    dst,
                                    kind: ElemKind::Object,
                                    field: FieldTarget::Field(f.id),
                                }
                            })
                            .map_err(ssa_to_unverified);
                    }
                }
            }
        }
        // Fallback for `Companion` field on `ty` even when companion fact is absent (e.g. R8).
        if let Some(f) = def.fields.iter().find(|f| {
            f.access.is_static()
                && symbols
                    .get_field(f.id)
                    .is_some_and(|fs| symbols.get_string(fs.name) == Some("Companion"))
        }) {
            let fty = symbols.get_field(f.id).map_or(ty, |fs| fs.ty);
            return low
                .ssa
                .emit_val(TypeHint::Exact(fty), Some(fty), prov, fuel, |dst| {
                    DraftOp::StaticGet {
                        dst,
                        kind: ElemKind::Object,
                        field: FieldTarget::Field(f.id),
                    }
                })
                .map_err(ssa_to_unverified);
        }
        // 2b. R8-renamed `INSTANCE` field on a Kotlin `object` / `data object` (checked AFTER
        //     companions so a class's `static final EMPTY: T` constant on a class with a companion
        //     is never mistaken for `INSTANCE`).
        let is_kotlin_object = low
            .cx
            .kotlin
            .is_some_and(|kp| kp.facts().objects().contains(&def.id));
        if is_kotlin_object {
            let mut self_finals = def.fields.iter().filter(|f| {
                f.access.is_static()
                    && f.access.is_final()
                    && symbols.get_field(f.id).is_some_and(|fs| fs.ty == ty)
            });
            if let Some(first) = self_finals.next() {
                if self_finals.next().is_none() {
                    return low
                        .ssa
                        .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
                            DraftOp::StaticGet {
                                dst,
                                kind: ElemKind::Object,
                                field: FieldTarget::Field(first.id),
                            }
                        })
                        .map_err(ssa_to_unverified);
                }
            }
        }
    }
    // 3. Fallback: external `INSTANCE` static field (e.g. `kotlin.Unit.INSTANCE` from stdlib).
    let ef = low.ssa.add_extern_field(dexrs_ir::ExternField {
        class: ty,
        name: "INSTANCE".into(),
        descriptor: symbols.type_desc(ty).into(),
    });
    low.ssa
        .emit_val(TypeHint::Exact(ty), Some(ty), prov, fuel, |dst| {
            DraftOp::StaticGet {
                dst,
                kind: ElemKind::Object,
                field: FieldTarget::Extern(ef),
            }
        })
        .map_err(ssa_to_unverified)
}

fn lower_coroutine_context(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let cont = low
        .cont_val
        .ok_or_else(|| Unverified::NoLowering("coroutineContext outside suspend fun".into()))?;
    let getter = kp
        .runtime()
        .continuation_context_getters()
        .first()
        .copied()
        .ok_or_else(|| Unverified::NoLowering("Continuation.getContext".into()))?;
    let ctx_ty = low
        .cx
        .symbols()
        .get_method(getter)
        .and_then(|ms| low.cx.symbols().get_proto(ms.proto))
        .map(|p| p.ret);
    let kind = invoke_kind_for(low.cx.program, low.cx.kotlin, getter, false);
    low.ssa
        .emit_val(
            ctx_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            ctx_ty,
            prov,
            fuel,
            |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind,
                target: InvokeTarget::Method(getter),
                args: vec![cont],
            },
        )
        .map_err(ssa_to_unverified)
}

fn lower_remember<'a>(
    low: &mut MethodLowerer<'a, '_>,
    keys: &'a [Expr],
    calc: &'a KBlock,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let mut kvals = Vec::with_capacity(keys.len());
    for k in keys {
        kvals.push(lower_expr(low, k, true, fuel)?);
    }
    let em = low.ssa.add_extern(ExternMethod {
        class: low.cx.program.object_type(),
        name: PSEUDO_REMEMBER_KEYS.into(),
        descriptor: "()V".into(),
    });
    low.ssa
        .emit(
            DraftOp::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target: InvokeTarget::Extern(em),
                args: kvals,
            },
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    let expected = need_value.then_some(res_ty);
    match lower_kblock(low, calc, expected, fuel)? {
        Some(v) => Ok(v),
        None => dummy_zero(low, res_ty, prov, fuel),
    }
}

fn read_backing_field(
    low: &mut MethodLowerer<'_, '_>,
    res_ty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let fid = low
        .backing_field
        .ok_or_else(|| Unverified::NoLowering("BackingField outside property accessor".into()))?;
    let symbols = low.cx.symbols();
    let ek = field_elem_kind(symbols, fid);
    let tid = erase_jtype(symbols, res_ty);
    let hint = type_hint_of_jtype(symbols, res_ty);
    if low.backing_is_static {
        low.ssa
            .emit_val(hint, tid, prov, fuel, |dst| DraftOp::StaticGet {
                dst,
                kind: ek,
                field: FieldTarget::Field(fid),
            })
            .map_err(ssa_to_unverified)
    } else {
        let obj = low
            .this_val
            .ok_or_else(|| Unverified::NoLowering("instance BackingField without this".into()))?;
        low.ssa
            .emit_val(hint, tid, prov, fuel, |dst| DraftOp::InstanceGet {
                dst,
                kind: ek,
                obj,
                field: fid,
            })
            .map_err(ssa_to_unverified)
    }
}

fn lower_is_initialized<'a>(
    low: &mut MethodLowerer<'a, '_>,
    recv: Option<&'a Expr>,
    prop: &PropRef,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let PropRef::Kotlin(pid) = prop else {
        return Err(Unverified::NoLowering(
            "IsInitialized on non-Kotlin prop".into(),
        ));
    };
    let Some(kp) = low.cx.kotlin else {
        return Err(Unverified::NoLowering(
            "IsInitialized without kotlin ctx".into(),
        ));
    };
    let Some(p) = lookup_property_info(low, kp, *pid) else {
        return Err(Unverified::NoLowering("IsInitialized unknown prop".into()));
    };
    let Some(fid) = p.field else {
        return Err(Unverified::NoLowering(
            "IsInitialized prop without field".into(),
        ));
    };
    let symbols = low.cx.symbols();
    let is_static = low
        .cx
        .program
        .field_def(fid)
        .and_then(|(c, i)| c.fields.get(i))
        .is_some_and(|d| d.access.is_static());
    let f_val = if is_static {
        low.ssa
            .emit_val(TypeHint::Ref, None, prov, fuel, |dst| DraftOp::StaticGet {
                dst,
                kind: ElemKind::Object,
                field: FieldTarget::Field(fid),
            })
            .map_err(ssa_to_unverified)?
    } else {
        let obj = match recv {
            Some(r) => lower_expr(low, r, true, fuel)?,
            None => low
                .this_val
                .ok_or_else(|| Unverified::NoLowering("IsInitialized without receiver".into()))?,
        };
        low.ssa
            .emit_val(TypeHint::Ref, None, prov, fuel, |dst| {
                DraftOp::InstanceGet {
                    dst,
                    kind: ElemKind::Object,
                    obj,
                    field: fid,
                }
            })
            .map_err(ssa_to_unverified)?
    };
    let t_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let f_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let j_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
    let res_vk = low.ssa.fresh_temp();
    low.ssa
        .terminate_if(Cond::Ne, f_val, None, t_b, f_b, prov)
        .map_err(ssa_to_unverified)?;
    low.ssa.seal_block(t_b, fuel).map_err(ssa_to_unverified)?;
    low.ssa.switch_to(t_b);
    let one = low
        .ssa
        .emit_const(
            ConstValue::I32(1),
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    low.ssa.write_var(res_vk, one);
    low.ssa
        .terminate_goto(j_b, prov)
        .map_err(ssa_to_unverified)?;
    low.ssa.seal_block(f_b, fuel).map_err(ssa_to_unverified)?;
    low.ssa.switch_to(f_b);
    let zero = low
        .ssa
        .emit_const(
            ConstValue::I32(0),
            TypeHint::Prim(Prim::Boolean),
            symbols.lookup_type("Z"),
            prov,
            fuel,
        )
        .map_err(ssa_to_unverified)?;
    low.ssa.write_var(res_vk, zero);
    low.ssa
        .terminate_goto(j_b, prov)
        .map_err(ssa_to_unverified)?;
    low.ssa.seal_block(j_b, fuel).map_err(ssa_to_unverified)?;
    low.ssa.switch_to(j_b);
    low.ssa.read_var(res_vk, fuel).map_err(ssa_to_unverified)
}

pub(crate) fn is_function_family_type(
    symbols: &dexrs_model::Symbols,
    kp: Option<&KotlinProgram>,
    ty: TypeId,
) -> bool {
    symbols
        .type_desc(ty)
        .starts_with("Lkotlin/jvm/functions/Function")
        || kp.is_some_and(|k| k.runtime().role_of_type(ty) == Some(RuntimeRole::FunctionFamily))
}

pub(crate) fn is_default_ctor_marker(
    symbols: &dexrs_model::Symbols,
    kp: Option<&KotlinProgram>,
    ty: TypeId,
) -> bool {
    symbols.type_desc(ty) == "Lkotlin/jvm/internal/DefaultConstructorMarker;"
        || kp.is_some_and(|k| {
            k.runtime().role_of_type(ty) == Some(RuntimeRole::DefaultConstructorMarker)
        })
}

/// Finds a synthetic `$default` constructor `<init>(prefix_params..., int..., DefaultConstructorMarker)V`
/// on `class_ty`, consulting both `kp.facts().default_stub` and R8-aware `DefaultConstructorMarker`
/// role matching. Returns `(stub_method_id, mask_count)`.
pub(crate) fn find_default_ctor_stub(
    program: &dexrs_model::Program<'_>,
    kp: Option<&KotlinProgram>,
    class_ty: TypeId,
    target_ctor: MethodId,
    prefix_params: &[TypeId],
) -> Option<(MethodId, usize)> {
    let symbols = program.symbols();
    let prefix_len = prefix_params.len();
    let int_ty = symbols.lookup_type("I");
    program.class(class_ty).and_then(|cdef| {
        cdef.methods.iter().find_map(|md| {
            if let Some(ds) = kp.and_then(|k| k.facts().default_stub(md.id)) {
                if ds.kind == dexrs_kotlin::DefaultStubKind::Constructor && ds.target == target_ctor
                {
                    return Some((md.id, ds.mask_count as usize));
                }
            }
            let ms = symbols.get_method(md.id)?;
            if symbols.get_string(ms.name) != Some("<init>") {
                return None;
            }
            let pr = symbols.get_proto(ms.proto)?;
            if pr.params.len() >= prefix_len + 2
                && pr.params.get(..prefix_len) == Some(prefix_params)
                && pr
                    .params
                    .get(prefix_len..pr.params.len() - 1)
                    .is_some_and(|ms_slice| {
                        ms_slice
                            .iter()
                            .all(|&t| Some(t) == int_ty || symbols.type_desc(t) == "I")
                    })
                && pr
                    .params
                    .last()
                    .is_some_and(|&last| is_default_ctor_marker(symbols, kp, last))
            {
                Some((md.id, pr.params.len() - prefix_len - 1))
            } else {
                None
            }
        })
    })
}

pub(crate) fn invoke_kind_for(
    program: &dexrs_model::Program<'_>,
    kp: Option<&KotlinProgram>,
    mid: MethodId,
    is_static: bool,
) -> InvokeKind {
    if is_static {
        return InvokeKind::Static;
    }
    if let Some((c, i)) = program.method_def(mid) {
        if c.access.is_interface() {
            return InvokeKind::Interface;
        }
        if let Some(d) = c.methods.get(i) {
            if d.access.is_private() {
                return InvokeKind::Direct;
            }
        }
    } else if let Some(ms) = program.symbols().get_method(mid) {
        if program
            .class_decl(ms.class)
            .is_some_and(|cd| cd.access.is_interface())
        {
            return InvokeKind::Interface;
        }
        if let Some(kp) = kp {
            if matches!(
                kp.runtime().role_of_type(ms.class),
                Some(
                    RuntimeRole::FunctionFamily | RuntimeRole::Continuation | RuntimeRole::Composer
                )
            ) {
                return InvokeKind::Interface;
            }
            if let Some(meta) = kp.library().metadata(ms.class) {
                if let dexrs_kotlin::KotlinMetadata::Class(kmc) = &meta.metadata {
                    if kmc.flags.kind() == Some(dexrs_kotlin::KmClassKind::Interface) {
                        return InvokeKind::Interface;
                    }
                }
            }
        }
        let desc = program.symbols().type_desc(ms.class);
        if matches!(
            desc,
            "Lkotlin/reflect/KProperty;"
                | "Lkotlin/reflect/KProperty0;"
                | "Lkotlin/reflect/KProperty1;"
                | "Lkotlin/reflect/KMutableProperty;"
                | "Lkotlin/reflect/KCallable;"
                | "Lkotlin/Lazy;"
                | "Lkotlin/properties/ReadOnlyProperty;"
                | "Lkotlin/properties/ReadWriteProperty;"
                | "Lkotlin/coroutines/Continuation;"
                | "Lkotlin/coroutines/CoroutineContext;"
                | "Ljava/lang/CharSequence;"
                | "Ljava/util/List;"
                | "Ljava/util/Map;"
                | "Ljava/util/Map$Entry;"
                | "Ljava/util/Set;"
                | "Ljava/util/Collection;"
                | "Ljava/lang/Iterable;"
                | "Ljava/util/Iterator;"
        ) {
            return InvokeKind::Interface;
        }
    }
    InvokeKind::Virtual
}

#[allow(clippy::too_many_arguments)]
fn emit_invoke_result(
    low: &mut MethodLowerer<'_, '_>,
    kind: InvokeKind,
    target: InvokeTarget,
    args: Vec<DraftVal>,
    res_ty: &JType,
    prov: Option<Provenance>,
    need_value: bool,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let is_void = match target {
        InvokeTarget::Method(m) => symbols
            .get_method(m)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .is_some_and(|p| symbols.prim(p.ret) == Some(Prim::Void)),
        _ => res_ty.is_void(),
    };
    if is_void || !need_value {
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind,
                    target,
                    args,
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        return dummy_zero(low, res_ty, prov, fuel);
    }
    let ret_tid = match target {
        InvokeTarget::Method(m) => symbols
            .get_method(m)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map(|p| p.ret),
        _ => erase_jtype(symbols, res_ty),
    };
    let hint = ret_tid.map_or_else(
        || type_hint_of_jtype(symbols, res_ty),
        |t| type_hint_of_type_id(symbols, t),
    );
    let val = low
        .ssa
        .emit_val(hint, ret_tid, prov, fuel, |dst| DraftOp::Invoke {
            dst: Some(dst),
            kind,
            target,
            args,
        })
        .map_err(ssa_to_unverified)?;
    // Avoid unused imports warning on `Subtype` / `FieldId` / `KNull` / `LambdaBody` / `elem_kind_of_type_id`.
    let _ = (
        Subtype::Yes,
        std::marker::PhantomData::<(FieldId, KNull, LambdaBody, PropertyAst)>,
        elem_kind_of_type_id,
    );
    Ok(val)
}

/// Parses a Kotlin `$WhenMappings.<clinit>` IR to extract `enum_field -> switch_key`.
fn parse_when_mapping_keys(
    cx: &crate::java::JavaUnitCx<'_>,
    map_class: dexrs_model::ClassId,
    map_field: FieldId,
) -> std::collections::BTreeMap<FieldId, i32> {
    let mut out = std::collections::BTreeMap::new();
    let symbols = cx.symbols();
    let Some(def) = cx.program.get_class_by_id(map_class) else {
        return out;
    };
    let Some(clinit) = def.methods.iter().find(|m| {
        symbols
            .get_method(m.id)
            .and_then(|ms| symbols.get_string(ms.name))
            == Some("<clinit>")
    }) else {
        return out;
    };
    let Some(ir) = (cx.reference)(clinit.id) else {
        return out;
    };
    // Find the array value stored into `map_field` (or created before storing into `map_field`).
    let mut const_ints: std::collections::BTreeMap<dexrs_ir::ValueId, i32> =
        std::collections::BTreeMap::new();
    let mut field_reads: std::collections::BTreeMap<dexrs_ir::ValueId, FieldId> =
        std::collections::BTreeMap::new();
    let mut ordinal_of: std::collections::BTreeMap<dexrs_ir::ValueId, FieldId> =
        std::collections::BTreeMap::new();
    let _ = map_field;
    for blk in &ir.blocks {
        for &iid in &blk.insts {
            let Some(inst) = ir.inst(iid) else { continue };
            match inst.op {
                dexrs_ir::Op::Const {
                    dst,
                    value: ConstValue::I32(k),
                } => {
                    const_ints.insert(dst, k);
                }
                dexrs_ir::Op::StaticGet {
                    dst,
                    field: FieldTarget::Field(f),
                    ..
                } => {
                    field_reads.insert(dst, f);
                }
                dexrs_ir::Op::Invoke {
                    dst: Some(dst),
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } if symbols
                    .get_method(m)
                    .and_then(|ms| symbols.get_string(ms.name))
                    == Some("ordinal") =>
                {
                    if let Some(&recv) = ir.operands_of(args).first() {
                        if let Some(&ef) = field_reads.get(&recv) {
                            ordinal_of.insert(dst, ef);
                        }
                    }
                }
                dexrs_ir::Op::ArrayPut { index, value, .. } => {
                    if let (Some(&ef), Some(&k)) = (ordinal_of.get(&index), const_ints.get(&value))
                    {
                        out.insert(ef, k);
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Collects free locals read inside a `KBlock` (excluding locals in `bound` or declared inside).
fn collect_kblock_captures(
    block: &KBlock,
    bound: &mut std::collections::BTreeSet<dexrs_ast::LocalId>,
    out: &mut Vec<dexrs_ast::LocalId>,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    for s in &block.stmts {
        collect_stmt_captures(s, bound, out, depth + 1);
    }
    if let Some(v) = &block.value {
        collect_expr_captures(v, bound, out, depth + 1);
    }
}

fn collect_stmt_captures(
    s: &Stmt,
    bound: &mut std::collections::BTreeSet<dexrs_ast::LocalId>,
    out: &mut Vec<dexrs_ast::LocalId>,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    match s {
        Stmt::Declare { local, init } => {
            if let Some(e) = init {
                collect_expr_captures(e, bound, out, depth + 1);
            }
            bound.insert(*local);
        }
        Stmt::ForEach {
            var, iter, body, ..
        }
        | Stmt::ForIn {
            var,
            range: iter,
            body,
            ..
        } => {
            collect_expr_captures(iter, bound, out, depth + 1);
            bound.insert(*var);
            for bs in body {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            for r in resources {
                if let Some(e) = &r.init {
                    collect_expr_captures(e, bound, out, depth + 1);
                }
                bound.insert(r.local);
            }
            for bs in body {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
            for c in catches {
                bound.insert(c.param);
                for bs in &c.body {
                    collect_stmt_captures(bs, bound, out, depth + 1);
                }
            }
            if let Some(f) = finally {
                for bs in f {
                    collect_stmt_captures(bs, bound, out, depth + 1);
                }
            }
        }
        Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Return(Some(e)) => {
            collect_expr_captures(e, bound, out, depth + 1);
        }
        Stmt::If { cond, then, else_ } => {
            collect_expr_captures(cond, bound, out, depth + 1);
            for bs in then {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
            for bs in else_ {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
        }
        Stmt::While { cond, body, .. } | Stmt::DoWhile { cond, body, .. } => {
            collect_expr_captures(cond, bound, out, depth + 1);
            for bs in body {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            for bs in init {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
            if let Some(c) = cond {
                collect_expr_captures(c, bound, out, depth + 1);
            }
            for u in update {
                collect_expr_captures(u, bound, out, depth + 1);
            }
            for bs in body {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
        }
        Stmt::Nested(xs) | Stmt::ComposeKey { body: xs, .. } => {
            for bs in xs {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
        }
        Stmt::Synchronized { lock, body } => {
            collect_expr_captures(lock, bound, out, depth + 1);
            for bs in body {
                collect_stmt_captures(bs, bound, out, depth + 1);
            }
        }
        Stmt::Labeled { stmt, .. } => collect_stmt_captures(stmt, bound, out, depth + 1),
        Stmt::Switch { subject, cases } => {
            collect_expr_captures(subject, bound, out, depth + 1);
            for c in cases {
                for bs in &c.body {
                    collect_stmt_captures(bs, bound, out, depth + 1);
                }
            }
        }
        _ => {}
    }
}

fn collect_expr_captures(
    e: &Expr,
    bound: &mut std::collections::BTreeSet<dexrs_ast::LocalId>,
    out: &mut Vec<dexrs_ast::LocalId>,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    match &e.kind {
        ExprKind::Local(id) => {
            if !bound.contains(id) && !out.contains(id) {
                out.push(*id);
            }
        }
        ExprKind::Binary { l, r, .. }
        | ExprKind::StructEq { l, r, .. }
        | ExprKind::Assign {
            target: l,
            value: r,
            ..
        }
        | ExprKind::ArrayIndex { arr: l, idx: r }
        | ExprKind::SafeCall { recv: l, call: r }
        | ExprKind::In { e: l, range: r, .. } => {
            collect_expr_captures(l, bound, out, depth + 1);
            collect_expr_captures(r, bound, out, depth + 1);
        }
        ExprKind::Unary { e: x, .. }
        | ExprKind::Cast { e: x, .. }
        | ExprKind::NotNullCast { e: x, .. }
        | ExprKind::SafeCast { e: x, .. }
        | ExprKind::NotNull(x)
        | ExprKind::InstanceOf { e: x, .. }
        | ExprKind::ArrayLength(x)
        | ExprKind::LocalDelegate(x)
        | ExprKind::Spread(x)
        | ExprKind::ComposeConsume { local: x, .. }
        | ExprKind::Field { obj: Some(x), .. }
        | ExprKind::PropertyRead { recv: Some(x), .. }
        | ExprKind::CallableRef { recv: Some(x), .. }
        | ExprKind::IsInitialized { recv: Some(x), .. } => {
            collect_expr_captures(x, bound, out, depth + 1);
        }
        ExprKind::Cond { c, t, e } => {
            collect_expr_captures(c, bound, out, depth + 1);
            collect_expr_captures(t, bound, out, depth + 1);
            collect_expr_captures(e, bound, out, depth + 1);
        }
        ExprKind::Call { recv, args, .. } | ExprKind::SynthCall { recv, args, .. } => {
            if let Some(r) = recv {
                collect_expr_captures(r, bound, out, depth + 1);
            }
            for a in args {
                collect_expr_captures(a, bound, out, depth + 1);
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &kc.recv {
                collect_expr_captures(r, bound, out, depth + 1);
            }
            for a in &kc.args {
                collect_expr_captures(&a.value, bound, out, depth + 1);
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                collect_expr_captures(o, bound, out, depth + 1);
            }
            for a in args {
                collect_expr_captures(a, bound, out, depth + 1);
            }
        }
        ExprKind::KNew(kn) => {
            if let Some(o) = &kn.outer {
                collect_expr_captures(o, bound, out, depth + 1);
            }
            for a in &kn.args {
                collect_expr_captures(&a.value, bound, out, depth + 1);
            }
        }
        ExprKind::KLambda(kl) => {
            for p in &kl.params {
                bound.insert(p.local);
            }
            collect_kblock_captures(&kl.body, bound, out, depth + 1);
        }
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(ex) = p {
                    collect_expr_captures(ex, bound, out, depth + 1);
                }
            }
        }
        ExprKind::Elvis { value, default } => {
            collect_expr_captures(value, bound, out, depth + 1);
            match &**default {
                ElvisDefault::Expr(x) | ElvisDefault::Throw(x) | ElvisDefault::Return(Some(x)) => {
                    collect_expr_captures(x, bound, out, depth + 1);
                }
                _ => {}
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            collect_expr_captures(cond, bound, out, depth + 1);
            collect_kblock_captures(then, bound, out, depth + 1);
            collect_kblock_captures(else_, bound, out, depth + 1);
        }
        ExprKind::Run(b) => collect_kblock_captures(b, bound, out, depth + 1),
        ExprKind::When(w) => {
            if let Some(s) = &w.subject {
                collect_expr_captures(&s.e, bound, out, depth + 1);
                if let Some(b) = s.binding {
                    bound.insert(b);
                }
            }
            for arm in &w.arms {
                for c in &arm.conds {
                    if let WhenCond::Value(x) | WhenCond::In { range: x, .. } = c {
                        collect_expr_captures(x, bound, out, depth + 1);
                    }
                }
                collect_kblock_captures(&arm.body, bound, out, depth + 1);
            }
            if let Some(el) = &w.else_ {
                collect_kblock_captures(el, bound, out, depth + 1);
            }
        }
        ExprKind::Range { from, to, step, .. } => {
            collect_expr_captures(from, bound, out, depth + 1);
            collect_expr_captures(to, bound, out, depth + 1);
            if let Some(st) = step {
                collect_expr_captures(st, bound, out, depth + 1);
            }
        }
        ExprKind::ArrayLit(xs) => {
            for x in xs {
                collect_expr_captures(x, bound, out, depth + 1);
            }
        }
        ExprKind::NewArray { dims, init, .. } => {
            for d in dims {
                collect_expr_captures(d, bound, out, depth + 1);
            }
            if let Some(xs) = init {
                for x in xs {
                    collect_expr_captures(x, bound, out, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// Emits `StaticGet(kotlin.Unit.INSTANCE)` returning its `DraftVal`.
pub(crate) fn emit_unit_instance(
    low: &mut MethodLowerer<'_, '_>,
    kp: &KotlinProgram,
    unit_ty: TypeId,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    if let Some(unit_field) = kp.runtime().fields(RuntimeRole::Unit).first().copied() {
        low.ssa
            .emit_val(TypeHint::Exact(unit_ty), Some(unit_ty), None, fuel, |dst| {
                DraftOp::StaticGet {
                    dst,
                    kind: ElemKind::Object,
                    field: FieldTarget::Field(unit_field),
                }
            })
            .map_err(ssa_to_unverified)
    } else {
        let ef = low.ssa.add_extern_field(dexrs_ir::ExternField {
            class: unit_ty,
            name: "INSTANCE".into(),
            descriptor: low.cx.symbols().type_desc(unit_ty).into(),
        });
        low.ssa
            .emit_val(TypeHint::Exact(unit_ty), Some(unit_ty), None, fuel, |dst| {
                DraftOp::StaticGet {
                    dst,
                    kind: ElemKind::Object,
                    field: FieldTarget::Extern(ef),
                }
            })
            .map_err(ssa_to_unverified)
    }
}

/// Emits the unused `sget Lkotlin/Result;->Companion:Lkotlin/Result$Companion;` that kotlinc emits
/// for `Result.success(x)` and `Result.failure(e)`.
fn emit_result_companion_get(
    low: &mut MethodLowerer<'_, '_>,
    res_ty: TypeId,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let symbols = low.cx.symbols();
    let comp_ty = symbols.lookup_type("Lkotlin/Result$Companion;");
    let field_target = low
        .cx
        .program
        .class(res_ty)
        .and_then(|d| {
            d.fields.iter().find(|f| {
                f.access.is_static()
                    && symbols
                        .get_field(f.id)
                        .is_some_and(|fs| symbols.get_string(fs.name) == Some("Companion"))
            })
        })
        .map_or_else(
            || {
                let ef = low.ssa.add_extern_field(dexrs_ir::ExternField {
                    class: res_ty,
                    name: "Companion".into(),
                    descriptor: "Lkotlin/Result$Companion;".into(),
                });
                FieldTarget::Extern(ef)
            },
            |f| FieldTarget::Field(f.id),
        );
    let _ = low
        .ssa
        .emit_val(
            comp_ty.map_or(TypeHint::Ref, TypeHint::Exact),
            comp_ty,
            prov,
            fuel,
            |dst| DraftOp::StaticGet {
                dst,
                kind: ElemKind::Object,
                field: field_target,
            },
        )
        .map_err(ssa_to_unverified)?;
    Ok(())
}

/// Active collection-builder receivers (`buildList` / `buildMap` / `buildSet`) during
/// `lower_kotlin_synth_call` so receiverless calls (`add`, `put`, `addAll`, ...) inside the
/// builder lambda lower directly to interface invokes on the builder instance.
struct BuilderRecvGuard;

thread_local! {
    static BUILDER_RECV_STACK: std::cell::RefCell<Vec<(TypeId, DraftVal)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl BuilderRecvGuard {
    fn push(iface_ty: TypeId, val: DraftVal) -> Self {
        BUILDER_RECV_STACK.with(|st| st.borrow_mut().push((iface_ty, val)));
        Self
    }
}

impl Drop for BuilderRecvGuard {
    fn drop(&mut self) {
        BUILDER_RECV_STACK.with(|st| {
            let _ = st.borrow_mut().pop();
        });
    }
}

/// Lowers Kotlin legalise's `ExprKind::SynthCall` rewrites (stdlib `$default` facades, `Result.success`,
/// `toString(radix)`, coroutine builders, `launch`, etc.) back to the underlying JVM method call.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_kotlin_synth_call<'a>(
    low: &mut MethodLowerer<'a, '_>,
    class: TypeId,
    name: &str,
    recv: Option<&'a Expr>,
    args: &'a [Expr],
    ret_jty: &JType,
    need_val: bool,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();

    // 0. Coroutine builders (`suspendCoroutine`, `suspendCancellableCoroutine`,
    //    `suspendCoroutineUninterceptedOrReturn`) — re-inlined as kotlinc compiles them (§6.1).
    if matches!(
        name,
        "kotlin.coroutines.suspendCoroutine"
            | "suspendCoroutine"
            | "kotlinx.coroutines.suspendCancellableCoroutine"
            | "suspendCancellableCoroutine"
            | "kotlin.coroutines.intrinsics.suspendCoroutineUninterceptedOrReturn"
            | "suspendCoroutineUninterceptedOrReturn"
    ) && args.len() == 1
    {
        if let (
            Some(kp),
            Some(Expr {
                kind: ExprKind::KLambda(lam),
                ..
            }),
        ) = (low.cx.kotlin, args.first())
        {
            return lower_coroutine_builder(low, kp, name, lam, ret_jty, prov, fuel);
        }
    }

    // 0a2. Collection builders (`buildList` / `buildMap` / `buildSet`) — lower back to
    //      `create{List,Map,Set}Builder([cap])`, inline lambda statements with implicit builder
    //      receiver, and `{Collections,Maps,Sets}Kt.build(b)`.
    if recv.is_none()
        && matches!(
            name,
            "kotlin.collections.buildList"
                | "kotlin.collections.buildMap"
                | "kotlin.collections.buildSet"
        )
        && matches!(args.len(), 1 | 2)
    {
        if let Some(Expr {
            kind: ExprKind::KLambda(lam),
            ..
        }) = args.last()
        {
            let (facade_desc, create_name, iface_desc) = match name {
                "kotlin.collections.buildList" => (
                    "Lkotlin/collections/CollectionsKt;",
                    "createListBuilder",
                    "Ljava/util/List;",
                ),
                "kotlin.collections.buildMap" => (
                    "Lkotlin/collections/MapsKt;",
                    "createMapBuilder",
                    "Ljava/util/Map;",
                ),
                _ => (
                    "Lkotlin/collections/SetsKt;",
                    "createSetBuilder",
                    "Ljava/util/Set;",
                ),
            };
            let cap_arg = (args.len() == 2).then(|| &args[0]);
            let create_proto = if cap_arg.is_some() {
                format!("(I){iface_desc}")
            } else {
                format!("(){iface_desc}")
            };
            let build_proto = format!("({iface_desc}){iface_desc}");
            if let (Some(f_ty), Some(iface_ty)) = (
                symbols.lookup_type(facade_desc),
                symbols.lookup_type(iface_desc),
            ) {
                let create_m = symbols
                    .lookup_proto_desc(&create_proto)
                    .and_then(|p| symbols.lookup_method(f_ty, create_name, p));
                let build_m = symbols
                    .lookup_proto_desc(&build_proto)
                    .and_then(|p| symbols.lookup_method(f_ty, "build", p));
                if let (Some(cm), Some(bm)) = (create_m, build_m) {
                    let mut cargs = Vec::new();
                    if let Some(ca) = cap_arg {
                        cargs.push(lower_expr_to_type(low, ca, &JType::INT, fuel)?);
                    }
                    let b_val = low
                        .ssa
                        .emit_val(
                            TypeHint::Exact(iface_ty),
                            Some(iface_ty),
                            prov,
                            fuel,
                            |dst| DraftOp::Invoke {
                                dst: Some(dst),
                                kind: InvokeKind::Static,
                                target: InvokeTarget::Method(cm),
                                args: cargs,
                            },
                        )
                        .map_err(ssa_to_unverified)?;
                    {
                        let _guard = BuilderRecvGuard::push(iface_ty, b_val);
                        low.lower_stmts(&lam.body.stmts, fuel)?;
                        if let Some(v) = &lam.body.value {
                            let _ = lower_expr(low, v, false, fuel)?;
                        }
                    }
                    return emit_invoke_result(
                        low,
                        InvokeKind::Static,
                        InvokeTarget::Method(bm),
                        vec![b_val],
                        ret_jty,
                        prov,
                        need_val,
                        fuel,
                    );
                }
            }
        }
    }

    // 0a3. Implicit-receiver collection-builder calls (`add`, `addAll`, `removeAt`, `put`, ...)
    //      inside an active `buildList` / `buildMap` / `buildSet` lambda. Only intercept
    //      unqualified builder-receiver calls (`!name.contains('.')` and `class` is the builder
    //      interface or the enclosing class — never an external `@JvmName` program facade class).
    if recv.is_none() && !name.contains('.') {
        let active_builder = BUILDER_RECV_STACK.with(|st| st.borrow().last().copied());
        if let Some((iface_ty, b_val)) = active_builder {
            if class == iface_ty || class == low.class.ty {
                let iface_desc = symbols.type_desc(iface_ty);
                let target_spec: Option<(&str, &str)> = match (iface_desc, name, args.len()) {
                    ("Ljava/util/List;" | "Ljava/util/Set;", "add", 1) => {
                        Some(("add", "(Ljava/lang/Object;)Z"))
                    }
                    ("Ljava/util/List;" | "Ljava/util/Set;", "remove", 1) => {
                        Some(("remove", "(Ljava/lang/Object;)Z"))
                    }
                    ("Ljava/util/List;", "removeAt", 1) => {
                        Some(("remove", "(I)Ljava/lang/Object;"))
                    }
                    ("Ljava/util/List;", "add", 2) => Some(("add", "(ILjava/lang/Object;)V")),
                    (
                        "Ljava/util/List;" | "Ljava/util/Set;",
                        "addAll" | "removeAll" | "retainAll",
                        1,
                    ) => Some((name, "(Ljava/util/Collection;)Z")),
                    ("Ljava/util/List;", "addAll", 2) => {
                        Some(("addAll", "(ILjava/util/Collection;)Z"))
                    }
                    ("Ljava/util/List;" | "Ljava/util/Map;" | "Ljava/util/Set;", "clear", 0) => {
                        Some(("clear", "()V"))
                    }
                    ("Ljava/util/List;", "set", 2) => {
                        Some(("set", "(ILjava/lang/Object;)Ljava/lang/Object;"))
                    }
                    ("Ljava/util/Map;", "put", 2) => Some((
                        "put",
                        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    )),
                    ("Ljava/util/Map;", "putAll", 1) => Some(("putAll", "(Ljava/util/Map;)V")),
                    ("Ljava/util/Map;", "remove", 1) => {
                        Some(("remove", "(Ljava/lang/Object;)Ljava/lang/Object;"))
                    }
                    _ => None,
                };
                if let Some((jvm_name, desc)) = target_spec {
                    if let Some(t) =
                        jdk_invoke_target(low.cx, &mut low.ssa, iface_desc, jvm_name, desc)
                    {
                        let obj_jty = JType::class(low.cx.program.object_type());
                        let mut argv = vec![b_val];
                        for (idx, a) in args.iter().enumerate() {
                            let v = if idx == 0 && desc.starts_with("(I") {
                                lower_expr_to_type(low, a, &JType::INT, fuel)?
                            } else {
                                lower_expr_to_type(low, a, &obj_jty, fuel)?
                            };
                            argv.push(v);
                        }
                        return emit_invoke_result(
                            low,
                            InvokeKind::Interface,
                            t,
                            argv,
                            ret_jty,
                            prov,
                            need_val,
                            fuel,
                        );
                    }
                }
            }
        }
    }

    // 0b. `kotlinx.coroutines.launch` -> `BuildersKt.launch$default(scope, null, null, block, 3, null)`.
    if let Some(recv_e) = recv {
        if name == "kotlinx.coroutines.launch" || name == "launch" {
            if let Some(bk) = symbols.lookup_type("Lkotlinx/coroutines/BuildersKt;") {
                let launch_default_sid = symbols.lookup_string("launch$default");
                let launch_match: Option<(MethodId, Vec<TypeId>)> =
                    launch_default_sid.and_then(|lsid| {
                        with_kotlin_method_index(low.cx.program, |idx| {
                            for &mid in idx.methods_of_class(bk) {
                                if let Some(ms) = symbols.get_method(mid) {
                                    if ms.name == lsid {
                                        let proto_params: Vec<TypeId> = symbols
                                            .get_proto(ms.proto)
                                            .map_or_else(Vec::new, |p| p.params.to_vec());
                                        if proto_params.len() == 6 {
                                            return Some((mid, proto_params));
                                        }
                                    }
                                }
                            }
                            None
                        })
                    });
                if let Some((mid, proto_params)) = launch_match {
                    let scope_v = lower_expr(low, recv_e, true, fuel)?;
                    let mut argv = vec![scope_v];
                    let mut mask = 0i32;
                    // Kotlin signature: `launch(context = Empty, start = DEFAULT, block)`.
                    let arity_ok = match args.len() {
                        1 => {
                            mask = 3;
                            argv.push(zero_for_type_id(low, proto_params[1], prov, fuel)?);
                            argv.push(zero_for_type_id(low, proto_params[2], prov, fuel)?);
                            argv.push(lower_expr_to_type_id(low, &args[0], proto_params[3], fuel)?);
                            true
                        }
                        2 => {
                            mask = 2;
                            argv.push(lower_expr_to_type_id(low, &args[0], proto_params[1], fuel)?);
                            argv.push(zero_for_type_id(low, proto_params[2], prov, fuel)?);
                            argv.push(lower_expr_to_type_id(low, &args[1], proto_params[3], fuel)?);
                            true
                        }
                        3 => {
                            argv.push(lower_expr_to_type_id(low, &args[0], proto_params[1], fuel)?);
                            argv.push(lower_expr_to_type_id(low, &args[1], proto_params[2], fuel)?);
                            argv.push(lower_expr_to_type_id(low, &args[2], proto_params[3], fuel)?);
                            true
                        }
                        _ => false,
                    };
                    if arity_ok {
                        let mv = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(mask),
                                TypeHint::Int32,
                                symbols.lookup_type("I"),
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        let nv = low
                            .ssa
                            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
                            .map_err(ssa_to_unverified)?;
                        argv.push(mv);
                        argv.push(nv);
                        return emit_invoke_result(
                            low,
                            InvokeKind::Static,
                            InvokeTarget::Method(mid),
                            argv,
                            ret_jty,
                            prov,
                            need_val,
                            fuel,
                        );
                    }
                }
            }
        }
    }

    // 1. `Result.success(x)` / `Result.failure(e)` / `Result.getOrThrow()`.
    if name == "success" && args.len() == 1 {
        if let Some(res_ty) = symbols.lookup_type("Lkotlin/Result;") {
            if let Some(proto) = symbols.lookup_proto_desc("(Ljava/lang/Object;)Ljava/lang/Object;")
            {
                if let Some(mid) = symbols.lookup_method(res_ty, "constructor-impl", proto) {
                    emit_result_companion_get(low, res_ty, prov, fuel)?;
                    let obj_ty = JType::class(low.cx.program.object_type());
                    let av = lower_expr_to_type(low, &args[0], &obj_ty, fuel)?;
                    return emit_invoke_result(
                        low,
                        InvokeKind::Static,
                        InvokeTarget::Method(mid),
                        vec![av],
                        ret_jty,
                        prov,
                        need_val,
                        fuel,
                    );
                }
            }
        }
    }
    if name == "failure" && args.len() == 1 {
        if let (Some(rkt_ty), Some(res_ty)) = (
            symbols.lookup_type("Lkotlin/ResultKt;"),
            symbols.lookup_type("Lkotlin/Result;"),
        ) {
            if let (Some(cf_pr), Some(ci_pr)) = (
                symbols.lookup_proto_desc("(Ljava/lang/Throwable;)Ljava/lang/Object;"),
                symbols.lookup_proto_desc("(Ljava/lang/Object;)Ljava/lang/Object;"),
            ) {
                if let (Some(cf_m), Some(ci_m)) = (
                    symbols.lookup_method(rkt_ty, "createFailure", cf_pr),
                    symbols.lookup_method(res_ty, "constructor-impl", ci_pr),
                ) {
                    emit_result_companion_get(low, res_ty, prov, fuel)?;
                    let av = lower_expr(low, &args[0], true, fuel)?;
                    let obj_ty = low.cx.program.object_type();
                    let fail = low
                        .ssa
                        .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), prov, fuel, |dst| {
                            DraftOp::Invoke {
                                dst: Some(dst),
                                kind: InvokeKind::Static,
                                target: InvokeTarget::Method(cf_m),
                                args: vec![av],
                            }
                        })
                        .map_err(ssa_to_unverified)?;
                    return emit_invoke_result(
                        low,
                        InvokeKind::Static,
                        InvokeTarget::Method(ci_m),
                        vec![fail],
                        ret_jty,
                        prov,
                        need_val,
                        fuel,
                    );
                }
            }
        }
    }
    if name == "getOrThrow" && recv.is_some() && args.is_empty() {
        if let Some(r_expr) = recv {
            let mut rv = lower_expr(low, r_expr, true, fuel)?;
            // If boxed `Result`, unbox via `Result.unbox-impl()`.
            if let Some(res_ty) = symbols.lookup_type("Lkotlin/Result;") {
                if erase_jtype(symbols, &r_expr.ty) == Some(res_ty) {
                    if let Some(pr) = symbols.lookup_proto_desc("()Ljava/lang/Object;") {
                        if let Some(unbox_m) = symbols.lookup_method(res_ty, "unbox-impl", pr) {
                            let obj_ty = low.cx.program.object_type();
                            rv = low
                                .ssa
                                .emit_val(
                                    TypeHint::Exact(obj_ty),
                                    Some(obj_ty),
                                    prov,
                                    fuel,
                                    |dst| DraftOp::Invoke {
                                        dst: Some(dst),
                                        kind: InvokeKind::Virtual,
                                        target: InvokeTarget::Method(unbox_m),
                                        args: vec![rv],
                                    },
                                )
                                .map_err(ssa_to_unverified)?;
                        }
                    }
                }
            }
            if let Some(kp) = low.cx.kotlin {
                if let Some(tof) = kp
                    .runtime()
                    .methods(RuntimeRole::ThrowOnFailure)
                    .first()
                    .copied()
                {
                    low.ssa
                        .emit(
                            DraftOp::Invoke {
                                dst: None,
                                kind: InvokeKind::Static,
                                target: InvokeTarget::Method(tof),
                                args: vec![rv],
                            },
                            prov,
                            fuel,
                        )
                        .map_err(ssa_to_unverified)?;
                    return Ok(rv);
                }
            }
        }
    }
    if name == "exceptionOrNull" && recv.is_some() && args.is_empty() {
        if let (Some(r_expr), Some(res_ty)) = (recv, symbols.lookup_type("Lkotlin/Result;")) {
            if let Some(pr) = symbols.lookup_proto_desc("(Ljava/lang/Object;)Ljava/lang/Throwable;")
            {
                if let Some(exc_m) = symbols.lookup_method(res_ty, "exceptionOrNull-impl", pr) {
                    let rv = lower_expr(low, r_expr, true, fuel)?;
                    return emit_invoke_result(
                        low,
                        InvokeKind::Static,
                        InvokeTarget::Method(exc_m),
                        vec![rv],
                        ret_jty,
                        prov,
                        need_val,
                        fuel,
                    );
                }
            }
        }
    }
    if matches!(name, "getOrNull" | "getOrDefault")
        && recv.is_some()
        && args.len() == usize::from(name == "getOrDefault")
    {
        if let (Some(r_expr), Some(res_ty)) = (recv, symbols.lookup_type("Lkotlin/Result;")) {
            if let Some(pr) = symbols.lookup_proto_desc("(Ljava/lang/Object;)Z") {
                if let Some(fail_m) = symbols.lookup_method(res_ty, "isFailure-impl", pr) {
                    let rv = lower_expr(low, r_expr, true, fuel)?;
                    let obj_ty = low.cx.program.object_type();
                    // Evaluate `defaultValue` eagerly BEFORE `isFailure-impl` (matching Kotlin's
                    // call-by-value semantics for `Result.getOrDefault(defaultValue)`).
                    // Use the local's current `LocalDecl.ty` when `args[0]` is a local, since
                    // legalise's boxing pass may have unboxed the local's `LocalDecl.ty` to a
                    // primitive while `args[0].ty` retained the boxed class type.
                    let eager_def = if name == "getOrDefault" {
                        let obj_jty = JType::class(obj_ty);
                        let raw_def = lower_expr(low, &args[0], true, fuel)?;
                        let actual_ty = match args[0].kind {
                            ExprKind::Local(l) => low
                                .local_decl(l)
                                .map_or_else(|| args[0].ty.clone(), |d| d.ty.clone()),
                            _ => args[0].ty.clone(),
                        };
                        Some(convert_value(
                            low,
                            raw_def,
                            &actual_ty,
                            &obj_jty,
                            args[0].prov,
                            fuel,
                        )?)
                    } else {
                        None
                    };
                    let is_fail = low
                        .ssa
                        .emit_val(
                            TypeHint::Int32,
                            symbols.lookup_type("Z"),
                            prov,
                            fuel,
                            |dst| DraftOp::Invoke {
                                dst: Some(dst),
                                kind: InvokeKind::Static,
                                target: InvokeTarget::Method(fail_m),
                                args: vec![rv],
                            },
                        )
                        .map_err(ssa_to_unverified)?;
                    let fail_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                    let merge_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                    let tmp_var = low.ssa.fresh_var(TypeHint::Exact(obj_ty), Some(obj_ty));
                    low.ssa.write_var(tmp_var, rv);
                    low.ssa
                        .terminate_if(Cond::Eq, is_fail, None, merge_b, fail_b, prov)
                        .map_err(ssa_to_unverified)?;
                    low.ssa
                        .seal_block(fail_b, fuel)
                        .map_err(ssa_to_unverified)?;

                    low.ssa.switch_to(fail_b);
                    let def_v = if let Some(dv) = eager_def {
                        dv
                    } else {
                        low.ssa
                            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
                            .map_err(ssa_to_unverified)?
                    };
                    low.ssa.write_var(tmp_var, def_v);
                    low.ssa
                        .terminate_goto(merge_b, prov)
                        .map_err(ssa_to_unverified)?;

                    low.ssa
                        .seal_block(merge_b, fuel)
                        .map_err(ssa_to_unverified)?;
                    low.ssa.switch_to(merge_b);
                    return low.ssa.read_var(tmp_var, fuel).map_err(ssa_to_unverified);
                }
            }
        }
    }

    // 1a2. `kotlin.ArithmeticException(msg)` -> `new ArithmeticException(msg)` (when the ctor
    //      is not in the DEX method table, `stdlib.rs` emits this `SynthCall` so `<init>` is
    //      always lowered via `jdk_invoke_target`).
    if name == "kotlin.ArithmeticException" && recv.is_none() && args.len() == 1 {
        if let Some(ae_ty) = symbols.lookup_type("Ljava/lang/ArithmeticException;") {
            if let Some(init_t) = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Ljava/lang/ArithmeticException;",
                "<init>",
                "(Ljava/lang/String;)V",
            ) {
                let obj = low
                    .ssa
                    .emit_val(TypeHint::Exact(ae_ty), Some(ae_ty), prov, fuel, |dst| {
                        DraftOp::NewInstance { dst, ty: ae_ty }
                    })
                    .map_err(ssa_to_unverified)?;
                let msg_v = lower_expr(low, &args[0], true, fuel)?;
                low.ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind: InvokeKind::Direct,
                            target: init_t,
                            args: vec![obj, msg_v],
                        },
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                return Ok(obj);
            }
        }
    }

    // 1b. `xs.sum()` -> `CollectionsKt.sumOfInt` / `SequencesKt.sumOfInt` etc.
    if name == "sum" && recv.is_some() && args.is_empty() {
        let mapped_name = match ret_jty {
            JType::Prim(Prim::Int) => Some("sumOfInt"),
            JType::Prim(Prim::Double) => Some("sumOfDouble"),
            JType::Prim(Prim::Long) => Some("sumOfLong"),
            JType::Prim(Prim::Float) => Some("sumOfFloat"),
            JType::Prim(Prim::Byte) => Some("sumOfByte"),
            JType::Prim(Prim::Short) => Some("sumOfShort"),
            _ => None,
        };
        if let (Some(mn), Some(r_expr)) = (mapped_name, recv) {
            let is_seq = erase_jtype(symbols, &r_expr.ty)
                .is_some_and(|rt| symbols.type_desc(rt) == "Lkotlin/sequences/Sequence;");
            let facade_desc = if is_seq {
                "Lkotlin/sequences/SequencesKt;"
            } else {
                "Lkotlin/collections/CollectionsKt;"
            };
            if let (Some(ck), Some(mn_sid)) =
                (symbols.lookup_type(facade_desc), symbols.lookup_string(mn))
            {
                let found_mid = with_kotlin_method_index(low.cx.program, |idx| {
                    idx.kotlin_facade_methods_named(mn_sid)
                        .iter()
                        .copied()
                        .find(|&mid| symbols.get_method(mid).is_some_and(|ms| ms.class == ck))
                });
                if let Some(mid) = found_mid {
                    let rv = lower_expr(low, r_expr, true, fuel)?;
                    return emit_invoke_result(
                        low,
                        InvokeKind::Static,
                        InvokeTarget::Method(mid),
                        vec![rv],
                        ret_jty,
                        prov,
                        need_val,
                        fuel,
                    );
                }
            }
        }
    }

    // 1b2. `kotlin.arrayOf<E>(e0, e1, ...)` -> `NewArray` + `ArrayPut` (matching `ArrayLit`).
    if name == "kotlin.arrayOf" && recv.is_none() {
        if let Some(arr_tid) = erase_jtype(symbols, ret_jty) {
            let elem_jty = match ret_jty {
                JType::Array(inner) => inner.as_ref().clone(),
                _ => JType::class(low.cx.program.object_type()),
            };
            let elem_kind = erase_jtype(symbols, &elem_jty)
                .map_or(ElemKind::Object, |et| elem_kind_of_type_id(symbols, et));
            let len_v = low
                .ssa
                .emit_const(
                    ConstValue::I32(i32::try_from(args.len()).unwrap_or(0)),
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            let arr_v = low
                .ssa
                .emit_val(TypeHint::Exact(arr_tid), Some(arr_tid), prov, fuel, |dst| {
                    DraftOp::NewArray {
                        dst,
                        ty: arr_tid,
                        len: len_v,
                    }
                })
                .map_err(ssa_to_unverified)?;
            for (idx, a) in args.iter().enumerate() {
                let idx_v = low
                    .ssa
                    .emit_const(
                        ConstValue::I32(i32::try_from(idx).unwrap_or(0)),
                        TypeHint::Int32,
                        symbols.lookup_type("I"),
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                let val_v = lower_expr_to_type(low, a, &elem_jty, fuel)?;
                low.ssa
                    .emit(
                        DraftOp::ArrayPut {
                            array: arr_v,
                            index: idx_v,
                            value: val_v,
                            kind: elem_kind,
                        },
                        prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
            }
            return Ok(arr_v);
        }
    }

    // 1b3. `s.uppercase(locale)` / `s.lowercase(locale)` -> `String.toUpperCase(Locale)` / `toLowerCase(Locale)`.
    if matches!(name, "uppercase" | "lowercase") && recv.is_some() && args.len() == 1 {
        if let Some(r_expr) = recv {
            let jvm_name = if name == "uppercase" {
                "toUpperCase"
            } else {
                "toLowerCase"
            };
            if let Some(t) = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Ljava/lang/String;",
                jvm_name,
                "(Ljava/util/Locale;)Ljava/lang/String;",
            ) {
                let rv = lower_expr(low, r_expr, true, fuel)?;
                let lv = lower_expr(low, &args[0], true, fuel)?;
                return emit_invoke_result(
                    low,
                    InvokeKind::Virtual,
                    t,
                    vec![rv, lv],
                    ret_jty,
                    prov,
                    need_val,
                    fuel,
                );
            }
        }
    }

    // 1b4. `p.copy(...)` on `kotlin.Pair` / `kotlin.Triple` -> `Pair.copy$default` / `Triple.copy$default`.
    if name == "copy" && recv.is_some() && matches!(args.len(), 2 | 3) {
        let cdesc = symbols.type_desc(class);
        if matches!(
            (cdesc, args.len()),
            ("Lkotlin/Pair;", 2) | ("Lkotlin/Triple;", 3)
        ) {
            if let Some(r_expr) = recv {
                let expected_getters: &[&str] = if args.len() == 2 {
                    &["getFirst", "getSecond"]
                } else {
                    &["getFirst", "getSecond", "getThird"]
                };
                let def_desc = if args.len() == 2 {
                    "(Lkotlin/Pair;Ljava/lang/Object;Ljava/lang/Object;ILjava/lang/Object;)Lkotlin/Pair;"
                } else {
                    "(Lkotlin/Triple;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;ILjava/lang/Object;)Lkotlin/Triple;"
                };
                if let Some(def_mid) = symbols
                    .lookup_proto_desc(def_desc)
                    .and_then(|pr| symbols.lookup_method(class, "copy$default", pr))
                {
                    let proto_params: Vec<TypeId> = symbols
                        .get_method(def_mid)
                        .and_then(|ms| symbols.get_proto(ms.proto))
                        .map_or_else(Vec::new, |p| p.params.to_vec());
                    if proto_params.len() == args.len() + 3 {
                        let rv = lower_expr_to_type_id(low, r_expr, proto_params[0], fuel)?;
                        let mut argv = vec![rv];
                        let mut mask = 0i32;
                        for (i, a) in args.iter().enumerate() {
                            let is_self_prop = matches!(
                                (&r_expr.kind, &a.kind),
                                (
                                    ExprKind::Local(rl),
                                    ExprKind::PropertyRead {
                                        recv: Some(pr_r),
                                        prop: PropRef::JavaGetter { get, .. },
                                    }
                                ) if matches!(pr_r.kind, ExprKind::Local(l2) if l2 == *rl)
                                    && symbols.get_method(*get).is_some_and(|ms| {
                                        ms.class == class
                                            && symbols.get_string(ms.name) == Some(expected_getters[i])
                                    })
                            );
                            if is_self_prop {
                                mask |= 1i32 << i;
                                argv.push(zero_for_type_id(low, proto_params[1 + i], prov, fuel)?);
                            } else {
                                argv.push(lower_expr_to_type_id(
                                    low,
                                    a,
                                    proto_params[1 + i],
                                    fuel,
                                )?);
                            }
                        }
                        let mask_v = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(mask),
                                TypeHint::Int32,
                                symbols.lookup_type("I"),
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        let null_v = low
                            .ssa
                            .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
                            .map_err(ssa_to_unverified)?;
                        argv.push(mask_v);
                        argv.push(null_v);
                        return emit_invoke_result(
                            low,
                            InvokeKind::Static,
                            InvokeTarget::Method(def_mid),
                            argv,
                            ret_jty,
                            prov,
                            need_val,
                            fuel,
                        );
                    }
                }
            }
        }
    }

    // 1c. `xs.count()` (collection/iterable count) -> `CollectionsKt.count(xs)` or `Collection.size()`.
    if name == "count" && recv.is_some() && args.is_empty() {
        if let Some(r_expr) = recv {
            let rv = lower_expr(low, r_expr, true, fuel)?;
            if let Some(ck) = symbols.lookup_type("Lkotlin/collections/CollectionsKt;") {
                if let Some(pr) = symbols.lookup_proto_desc("(Ljava/lang/Iterable;)I") {
                    if let Some(mid) = symbols.lookup_method(ck, "count", pr) {
                        return emit_invoke_result(
                            low,
                            InvokeKind::Static,
                            InvokeTarget::Method(mid),
                            vec![rv],
                            ret_jty,
                            prov,
                            need_val,
                            fuel,
                        );
                    }
                }
            }
            if let Some(t) = jdk_invoke_target(
                low.cx,
                &mut low.ssa,
                "Ljava/util/Collection;",
                "size",
                "()I",
            ) {
                return emit_invoke_result(
                    low,
                    InvokeKind::Interface,
                    t,
                    vec![rv],
                    ret_jty,
                    prov,
                    need_val,
                    fuel,
                );
            }
        }
    }

    // 2. `val.toString(radix)` -> `Integer.toString(val, CharsKt.checkRadix(radix))` or `Long.toString`.
    if name == "toString" && recv.is_some() && args.len() == 1 {
        if let Some(r_expr) = recv {
            let rv = lower_expr(low, r_expr, true, fuel)?;
            let rad_v = lower_expr_to_type(low, &args[0], &JType::INT, fuel)?;
            let checked_rad = if let Some(chk_cls) = symbols.lookup_type("Lkotlin/text/CharsKt;") {
                if let Some(pr) = symbols.lookup_proto_desc("(I)I") {
                    if let Some(chk_m) = symbols.lookup_method(chk_cls, "checkRadix", pr) {
                        low.ssa
                            .emit_val(
                                TypeHint::Int32,
                                symbols.lookup_type("I"),
                                prov,
                                fuel,
                                |dst| DraftOp::Invoke {
                                    dst: Some(dst),
                                    kind: InvokeKind::Static,
                                    target: InvokeTarget::Method(chk_m),
                                    args: vec![rad_v],
                                },
                            )
                            .map_err(ssa_to_unverified)?
                    } else {
                        rad_v
                    }
                } else {
                    rad_v
                }
            } else {
                rad_v
            };
            let (cls_desc, desc) = match &r_expr.ty {
                JType::Prim(Prim::Long) => ("Ljava/lang/Long;", "(JI)Ljava/lang/String;"),
                _ => ("Ljava/lang/Integer;", "(II)Ljava/lang/String;"),
            };
            if let Some(t) = jdk_invoke_target(low.cx, &mut low.ssa, cls_desc, "toString", desc) {
                return emit_invoke_result(
                    low,
                    InvokeKind::Static,
                    t,
                    vec![rv, checked_rad],
                    ret_jty,
                    prov,
                    need_val,
                    fuel,
                );
            }
        }
    }

    // 3. Stdlib extension `$default` / direct facade calls (`joinToString`, `startsWith`,
    //    `contains`, `trimMargin`, `indexOf`, `sum`, `count`, `toList`, etc.), plus `@JvmName`
    //    program facade calls (e.g. `long(...)` -> `ConcatKt.long`, `sum(...)` -> `SpecialKt.sumInts`).
    let simple_name = name.rsplit_once('.').map_or(name, |(_, s)| s);
    let alt_lambda_name = simple_name
        .contains("$lmb$")
        .then(|| simple_name.replace("$lmb$", "$lambda$"));
    let expected_arity = args.len() + usize::from(recv.is_some());
    let expected_ret = erase_jtype(symbols, ret_jty);
    let simple_sid = symbols.lookup_string(simple_name);
    let alt_sid = alt_lambda_name
        .as_deref()
        .and_then(|alt| symbols.lookup_string(alt));
    let (mut best_direct, best_default) = with_kotlin_method_index(low.cx.program, |idx| {
        let direct_matches = |mid: MethodId| -> bool {
            symbols
                .get_method(mid)
                .and_then(|ms| symbols.get_proto(ms.proto))
                .is_some_and(|pr| {
                    pr.params.len() == expected_arity && expected_ret.is_none_or(|rt| pr.ret == rt)
                })
        };

        // First matching direct call across `Lkotlin/`/`Lkotlinx/` facades and `class`, keeping
        // the exact smallest `MethodId` to match a linear scan of `0..symbols.method_count()`.
        let facade_direct = simple_sid.and_then(|sid| {
            idx.kotlin_facade_methods_named(sid)
                .iter()
                .copied()
                .find(|&mid| direct_matches(mid))
        });
        let class_direct = if simple_sid.is_some() || alt_sid.is_some() {
            idx.methods_of_class(class).iter().copied().find(|&mid| {
                symbols.get_method(mid).is_some_and(|ms| {
                    (simple_sid == Some(ms.name) || alt_sid == Some(ms.name)) && direct_matches(mid)
                })
            })
        } else {
            None
        };
        let direct = match (facade_direct, class_direct) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if direct.is_some() {
            return (direct, None);
        }

        // Only look up `{simple_name}$default` when no direct match was found.
        let def_name = format!("{simple_name}$default");
        let default = symbols.lookup_string(&def_name).and_then(|dsid| {
            let facade_def = idx.kotlin_facade_methods_named(dsid).first().copied();
            let class_def = idx
                .methods_of_class(class)
                .iter()
                .copied()
                .find(|&mid| symbols.get_method(mid).is_some_and(|ms| ms.name == dsid));
            match (facade_def, class_def) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        });
        (None, default)
    });
    if best_direct.is_none() && recv.is_none() {
        if let Some(kp) = low.cx.kotlin {
            if let Some(cid) = low.cx.program.class_id(class) {
                if let Some(cdef) = low.cx.program.get_class_by_id(cid) {
                    let expected_ret = erase_jtype(symbols, ret_jty);
                    let mut matches: Vec<MethodId> = Vec::new();
                    for md in &cdef.methods {
                        if !md.access.is_static() {
                            continue;
                        }
                        let Some(kf) = kp
                            .decl_of_method(md.id)
                            .and_then(|d| kp.index().function(d))
                        else {
                            continue;
                        };
                        if kf.name != simple_name || kf.receiver_parameter_type.is_some() {
                            continue;
                        }
                        let Some(pr) = symbols
                            .get_method(md.id)
                            .and_then(|ms| symbols.get_proto(ms.proto))
                        else {
                            continue;
                        };
                        if pr.params.len() != args.len() {
                            continue;
                        }
                        if expected_ret.is_some_and(|rt| pr.ret != rt) {
                            continue;
                        }
                        matches.push(md.id);
                    }
                    if matches.len() == 1 {
                        best_direct = Some(matches[0]);
                    }
                }
            }
        }
    }

    if let Some(mid) = best_direct {
        let proto_params: Vec<TypeId> = symbols
            .get_method(mid)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map_or_else(Vec::new, |p| p.params.to_vec());
        let mut argv = Vec::with_capacity(proto_params.len());
        let mut cursor = 0usize;
        if let Some(r_expr) = recv {
            let rv = if let Some(&pt) = proto_params.first() {
                lower_expr_to_type_id(low, r_expr, pt, fuel)?
            } else {
                lower_expr(low, r_expr, true, fuel)?
            };
            argv.push(rv);
            cursor = 1;
        }
        for (i, a) in args.iter().enumerate() {
            let av = if let Some(&pt) = proto_params.get(cursor + i) {
                lower_expr_to_type_id(low, a, pt, fuel)?
            } else {
                lower_expr(low, a, true, fuel)?
            };
            argv.push(av);
        }
        return emit_invoke_result(
            low,
            InvokeKind::Static,
            InvokeTarget::Method(mid),
            argv,
            ret_jty,
            prov,
            need_val,
            fuel,
        );
    }

    if let Some(mid) = best_default {
        let proto_params: Vec<TypeId> = symbols
            .get_method(mid)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map_or_else(Vec::new, |p| p.params.to_vec());
        if proto_params.len() >= 3 {
            let value_count = proto_params.len() - 3;
            let mut argv = Vec::with_capacity(proto_params.len());
            if let Some(r_expr) = recv {
                argv.push(lower_expr_to_type_id(low, r_expr, proto_params[0], fuel)?);
            }
            let cont_tys: Vec<TypeId> = low
                .cx
                .kotlin
                .map_or_else(Vec::new, |kp| kp.runtime().types(RuntimeRole::Continuation));
            let mut mask = 0i32;
            for i in 0..value_count {
                let p_tid = proto_params[1 + i];
                if cont_tys.contains(&p_tid) {
                    if let Some(cont) = low.cont_val {
                        argv.push(cont);
                        continue;
                    }
                }
                if let Some(a) = args.get(i) {
                    // For `joinToString`, legalise materialized the 5 default literals (", ", "",
                    // "", -1, "...") when a later argument (like `transform`) is present: turn
                    // those back into `$default` mask bits + zero placeholders!
                    let is_jts_default = name == "joinToString"
                        && match (i, &a.kind) {
                            (0, ExprKind::Lit(Literal::Str(s))) => s.to_string() == ", ",
                            (1 | 2, ExprKind::Lit(Literal::Str(s))) => s.units().is_empty(),
                            (3, ExprKind::Lit(Literal::Int(-1))) => true,
                            (4, ExprKind::Lit(Literal::Str(s))) => s.to_string() == "...",
                            _ => false,
                        };
                    if is_jts_default {
                        mask |= 1i32.wrapping_shl(i as u32);
                        argv.push(zero_for_type_id(low, p_tid, prov, fuel)?);
                    } else if let Some(comp_desc) = symbols
                        .type_desc(p_tid)
                        .strip_prefix('[')
                        .filter(|_| !matches!(a.ty, JType::Array(_)) && a.ty != JType::Null)
                    {
                        let comp_tid = symbols
                            .lookup_type(comp_desc)
                            .unwrap_or_else(|| low.cx.program.object_type());
                        let elem_v = lower_expr_to_type_id(low, a, comp_tid, fuel)?;
                        let one = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(1),
                                TypeHint::Int32,
                                symbols.lookup_type("I"),
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        let arr_v = low
                            .ssa
                            .emit_val(TypeHint::Exact(p_tid), Some(p_tid), prov, fuel, |dst| {
                                DraftOp::NewArray {
                                    dst,
                                    ty: p_tid,
                                    len: one,
                                }
                            })
                            .map_err(ssa_to_unverified)?;
                        let zero = low
                            .ssa
                            .emit_const(
                                ConstValue::I32(0),
                                TypeHint::Int32,
                                symbols.lookup_type("I"),
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        let ek = match comp_desc {
                            "Z" => ElemKind::Boolean,
                            "B" => ElemKind::Byte,
                            "C" => ElemKind::Char,
                            "S" => ElemKind::Short,
                            "I" | "F" => ElemKind::Int,
                            "J" | "D" => ElemKind::Wide,
                            _ => ElemKind::Object,
                        };
                        low.ssa
                            .emit(
                                DraftOp::ArrayPut {
                                    kind: ek,
                                    array: arr_v,
                                    index: zero,
                                    value: elem_v,
                                },
                                prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                        argv.push(arr_v);
                    } else {
                        argv.push(lower_expr_to_type_id(low, a, p_tid, fuel)?);
                    }
                } else {
                    mask |= 1i32.wrapping_shl(i as u32);
                    argv.push(zero_for_type_id(low, p_tid, prov, fuel)?);
                }
            }
            let mv = low
                .ssa
                .emit_const(
                    ConstValue::I32(mask),
                    TypeHint::Int32,
                    symbols.lookup_type("I"),
                    prov,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            let nv = low
                .ssa
                .emit_const(ConstValue::I32(0), TypeHint::Null, None, prov, fuel)
                .map_err(ssa_to_unverified)?;
            argv.push(mv);
            argv.push(nv);
            return emit_invoke_result(
                low,
                InvokeKind::Static,
                InvokeTarget::Method(mid),
                argv,
                ret_jty,
                prov,
                need_val,
                fuel,
            );
        }
    }

    Err(Unverified::NoLowering(format!("synth call: {name}").into()))
}

/// Re-inlines `suspendCoroutine`, `suspendCancellableCoroutine`, and
/// `suspendCoroutineUninterceptedOrReturn` (§6.1).
fn lower_coroutine_builder<'a>(
    low: &mut MethodLowerer<'a, '_>,
    kp: &KotlinProgram,
    name: &str,
    lam: &'a KLambda,
    ret_jty: &JType,
    prov: Option<Provenance>,
    fuel: &mut Fuel,
) -> Result<DraftVal, Unverified> {
    let symbols = low.cx.symbols();
    let runtime = kp.runtime();
    let cont = low
        .cont_val
        .ok_or_else(|| Unverified::NoLowering("coroutine builder outside suspend fun".into()))?;
    let obj_ty = low.cx.program.object_type();

    let res_val = if name.ends_with("suspendCoroutineUninterceptedOrReturn") {
        if let Some(p) = lam.params.first() {
            let pvk = low.var_of(p.local);
            low.ssa.write_var(pvk, cont);
        }
        let expected = Some(&JType::class(obj_ty));
        match lower_kblock(low, &lam.body, expected, fuel)? {
            Some(v) => v,
            None => dummy_zero(low, ret_jty, prov, fuel)?,
        }
    } else if name.ends_with("suspendCancellableCoroutine") {
        let kc = runtime
            .kotlinx_cancellable()
            .ok_or_else(|| Unverified::NoLowering("CancellableContinuationImpl roles".into()))?;
        let intercepted_m = runtime
            .intercepted()
            .ok_or_else(|| Unverified::NoLowering("IntrinsicsKt.intercepted".into()))?;
        let cci = low
            .ssa
            .emit_val(
                TypeHint::Exact(kc.impl_ty),
                Some(kc.impl_ty),
                prov,
                fuel,
                |dst| DraftOp::NewInstance {
                    dst,
                    ty: kc.impl_ty,
                },
            )
            .map_err(ssa_to_unverified)?;
        let inter = low
            .ssa
            .emit_val(TypeHint::Ref, None, prov, fuel, |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(intercepted_m),
                args: vec![cont],
            })
            .map_err(ssa_to_unverified)?;
        let one = low
            .ssa
            .emit_const(
                ConstValue::I32(1),
                TypeHint::Int32,
                symbols.lookup_type("I"),
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(kc.ctor),
                    args: vec![cci, inter, one],
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(kc.init_cancellability),
                    args: vec![cci],
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        if let Some(p) = lam.params.first() {
            let pvk = low.var_of(p.local);
            low.ssa.write_var(pvk, cci);
        }
        let prev_bc = low.builder_cont_val.replace(cci);
        let body_res = lower_kblock(low, &lam.body, None, fuel);
        low.builder_cont_val = prev_bc;
        let _ = body_res?;
        low.ssa
            .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), prov, fuel, |dst| {
                DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(kc.get_result),
                    args: vec![cci],
                }
            })
            .map_err(ssa_to_unverified)?
    } else {
        // `kotlin.coroutines.suspendCoroutine`
        let sc_ty = runtime
            .safe_continuation()
            .ok_or_else(|| Unverified::NoLowering("SafeContinuation".into()))?;
        let get_or_throw = runtime
            .safe_continuation_get_or_throw()
            .ok_or_else(|| Unverified::NoLowering("SafeContinuation.getOrThrow".into()))?;
        let intercepted_m = runtime
            .intercepted()
            .ok_or_else(|| Unverified::NoLowering("IntrinsicsKt.intercepted".into()))?;
        let sc = low
            .ssa
            .emit_val(TypeHint::Exact(sc_ty), Some(sc_ty), prov, fuel, |dst| {
                DraftOp::NewInstance { dst, ty: sc_ty }
            })
            .map_err(ssa_to_unverified)?;
        let inter = low
            .ssa
            .emit_val(TypeHint::Ref, None, prov, fuel, |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(intercepted_m),
                args: vec![cont],
            })
            .map_err(ssa_to_unverified)?;
        let sc_ctor = runtime
            .types(RuntimeRole::Continuation)
            .into_iter()
            .find_map(|ct| lookup_ctor(symbols, sc_ty, &[symbols.type_desc(ct)]))
            .or_else(|| lookup_ctor(symbols, sc_ty, &["Lkotlin/coroutines/Continuation;"]))
            .map_or_else(
                || {
                    let em = low.ssa.add_extern(ExternMethod {
                        class: sc_ty,
                        name: "<init>".into(),
                        descriptor: "(Lkotlin/coroutines/Continuation;)V".into(),
                    });
                    InvokeTarget::Extern(em)
                },
                InvokeTarget::Method,
            );
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: sc_ctor,
                    args: vec![sc, inter],
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        if let Some(p) = lam.params.first() {
            let pvk = low.var_of(p.local);
            low.ssa.write_var(pvk, sc);
        }
        let _ = lower_kblock(low, &lam.body, None, fuel)?;
        low.ssa
            .emit_val(TypeHint::Exact(obj_ty), Some(obj_ty), prov, fuel, |dst| {
                DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(get_or_throw),
                    args: vec![sc],
                }
            })
            .map_err(ssa_to_unverified)?
    };

    // Emit probe tail: `if (res == COROUTINE_SUSPENDED) DebugProbesKt.probeCoroutineSuspended(CONT)`.
    if let Some(probe_m) = runtime.probe_coroutine_suspended() {
        let sent_em = low.ssa.add_extern(ExternMethod {
            class: obj_ty,
            name: crate::canon::PSEUDO_COROUTINE_SUSPENDED.into(),
            descriptor: "()Ljava/lang/Object;".into(),
        });
        let sent = low
            .ssa
            .emit_val(TypeHint::Ref, None, prov, fuel, |dst| DraftOp::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Extern(sent_em),
                args: Vec::new(),
            })
            .map_err(ssa_to_unverified)?;
        let probe_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let done_b = low.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_if(Cond::Eq, res_val, Some(sent), probe_b, done_b, prov)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .seal_block(probe_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(probe_b);
        low.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(probe_m),
                    args: vec![cont],
                },
                prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        low.ssa
            .terminate_goto(done_b, prov)
            .map_err(ssa_to_unverified)?;
        low.ssa
            .seal_block(done_b, fuel)
            .map_err(ssa_to_unverified)?;
        low.ssa.switch_to(done_b);
    }

    Ok(res_val)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_container::Artifact;

    #[test]
    fn kotlin_method_index_matches_linear_scan_and_keys_by_instance_id() {
        let mut p1 = Program::new();
        p1.finish().unwrap();
        let mut p2 = Program::new();
        p2.finish().unwrap();
        assert_ne!(MethodIndexKey::of(&p1), MethodIndexKey::of(&p2));

        let path = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
        let artifact = Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut prog = Program::new();
        for entry in &entries {
            let dex = entry.open().unwrap();
            prog.add_dex(&entry.to_string(), dex, dexrs_model::Role::Primary)
                .unwrap();
        }
        prog.finish().unwrap();

        let symbols = prog.symbols();
        with_kotlin_method_index(&prog, |idx| {
            // Check exact match against linear scan for every type in `symbols`.
            for tid_idx in 0..symbols.type_count() {
                let ty = TypeId(tid_idx as u32);
                let expected: Vec<MethodId> = (0..symbols.method_count())
                    .map(|i| MethodId(i as u32))
                    .filter(|&mid| symbols.get_method(mid).is_some_and(|ms| ms.class == ty))
                    .collect();
                assert_eq!(idx.methods_of_class(ty), expected.as_slice());
            }

            // Check exact match for `Lkotlin/` + `Lkotlinx/` facade methods by name.
            for name in [
                "launch$default",
                "sumOfInt",
                "joinToString$default",
                "invoke",
            ] {
                let Some(sid) = symbols.lookup_string(name) else {
                    continue;
                };
                let expected: Vec<MethodId> = (0..symbols.method_count())
                    .map(|i| MethodId(i as u32))
                    .filter(|&mid| {
                        symbols.get_method(mid).is_some_and(|ms| {
                            let desc = symbols.type_desc(ms.class);
                            ms.name == sid
                                && (desc.starts_with("Lkotlin/") || desc.starts_with("Lkotlinx/"))
                        })
                    })
                    .collect();
                assert_eq!(idx.kotlin_facade_methods_named(sid), expected.as_slice());
            }
        });

        crate::canon::clear_canon_cache();
        TLS_KOTLIN_METHOD_INDEX.with(|cell| {
            assert!(cell.borrow().is_none());
        });
    }
}
