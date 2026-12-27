//! Statement, control-flow, and method-level Java AST lowering (`docs/VERIFY.md` §2.1).

use std::collections::BTreeMap;

use dexrs_ast::{
    CaseLabel, ClassAst, CtorKind, Expr, ExprKind, HideKind, JClassKind, JType, LabelId,
    LambdaBody, Literal, LocalDecl, LocalId, LocalRole, MethodAst, MethodKind, Provenance, Stmt,
    TryResource,
};
use dexrs_ir::{
    BinOp, Cond, ConstValue, ElemKind, Fuel, InvokeKind, InvokeTarget, NumKind, TypeHint,
};
use dexrs_model::{FieldId, MethodId, Prim, Symbols, TypeId};

use super::expr::{lower_cond, lower_expr, lower_expr_to_type};
use super::{
    JavaUnitCx, PendingLambda, elem_kind_of_jtype, erase_jtype, field_elem_kind, jdk_invoke_target,
    lookup_ctor, ssa_to_unverified, type_hint_of_jtype, type_hint_of_type_id,
};
use crate::Unverified;
use crate::ssa::{ActiveCatch, DraftBlock, DraftOp, DraftVal, LoweredMethod, SsaBuilder, VarKey};

/// Maximum AST recursion depth during Java lowering before returning `Unverified::Budget`.
const MAX_LOWER_DEPTH: u16 = 256;

/// One active `finally`, `synchronized`, or try-with-resources cleanup frame on the lowering stack.
#[derive(Clone)]
pub(crate) enum CleanupFrame<'a> {
    /// A `synchronized` monitor lock held in `lock_var` (must emit `MonitorExit` on every exit).
    Monitor {
        lock_var: VarKey,
        prov: Option<Provenance>,
        /// `try_stack` depth OUTSIDE this `synchronized` block's monitor handler.
        try_depth: usize,
    },
    /// A `try { ... } finally { stmts }` frame (must inline `stmts` on every normal/jump exit).
    Finally {
        stmts: &'a [Stmt],
        /// `try_stack` depth OUTSIDE this `try`'s `finally` handler.
        try_depth: usize,
    },
    /// A try-with-resources resource frame (must emit normal-exit `r.close()` on early exits).
    Resource {
        var: VarKey,
        is_new: bool,
        close_target: InvokeTarget,
        close_kind: InvokeKind,
        /// `try_stack` depth OUTSIDE this resource's exception-close catch-all handler.
        try_depth: usize,
    },
}

/// Active `break` / `continue` targets on the control-flow stack.
#[derive(Clone)]
pub(crate) struct JumpTarget {
    pub(crate) label: Option<LabelId>,
    pub(crate) break_target: DraftBlock,
    pub(crate) continue_target: Option<DraftBlock>,
    /// Depth of `cleanup_stack` outside this construct (cleanups above this depth run before
    /// jumping to `break_target` or `continue_target`).
    pub(crate) cleanup_depth: usize,
    /// Whether an unlabeled `break` targets this frame (loops and switches, NOT labeled blocks).
    pub(crate) is_loop_or_switch: bool,
    /// Whether an unlabeled `continue` targets this frame (loops only).
    pub(crate) is_loop: bool,
}

/// Mutable state for lowering a single Java method body.
/// Resolved helper methods for a Kotlin `val/var x by delegate` local (`LocalDelegatedPropertyPass`).
#[derive(Clone, Debug)]
pub(crate) struct LocalDelegateInfo {
    pub(crate) getter: Option<MethodId>,
    pub(crate) setter: Option<MethodId>,
    pub(crate) val_ty: JType,
}

pub(crate) struct MethodLowerer<'a, 'b> {
    pub(crate) cx: &'a JavaUnitCx<'a>,
    pub(crate) class: &'a ClassAst,
    pub(crate) ret_ty: JType,
    pub(crate) locals: &'a [LocalDecl],
    pub(crate) ssa: SsaBuilder,
    pub(crate) this_val: Option<DraftVal>,
    /// For enum constructors, the hidden `(String name, int ordinal)` parameter values.
    pub(crate) enum_ctor_params: Option<(DraftVal, DraftVal)>,
    /// Dropped `CtorParams` stores to emit right before `super(..)` / `this(..)`.
    pub(crate) pending_ctor_stores: Vec<(FieldId, DraftVal)>,
    /// Folded instance field initialisers to emit right after `super(..)`.
    pub(crate) pending_field_inits: Vec<FieldId>,
    /// Compact record canonical constructor: component fields to store from params at method end.
    pub(crate) compact_record_stores: Vec<(FieldId, VarKey)>,
    /// Active `finally` and `synchronized` frames (innermost last).
    pub(crate) cleanup_stack: Vec<CleanupFrame<'a>>,
    /// Active loop / switch / labeled statement targets (innermost last).
    pub(crate) jump_stack: Vec<JumpTarget>,
    /// Pending lambda bodies discovered inside this method.
    pub(crate) lambda_tasks: &'b mut Vec<PendingLambda<'a>>,
    /// Maps a local of an enclosing method (captured via `LocalRole::Captured(outer_id)`) to the
    /// field on `this` holding it, when lowering an inner/local/anonymous class method.
    pub(crate) captured_map: BTreeMap<LocalId, FieldId>,
    /// Optional local remap when inlining a `SynthMethodAst` helper (`dexrs$pre`, `dexrs$arg`,
    /// `dexrs$clinit`, `dexrs$super$`) or lambda body!
    pub(crate) synth_local_vars: Option<BTreeMap<LocalId, VarKey>>,
    /// When inside an inlined `SynthMethodAst` that returns a value, the target block & var to
    /// store the return value into instead of emitting `Terminator::Return`.
    pub(crate) inline_return: Option<(Option<VarKey>, DraftBlock)>,
    /// Current AST lowering recursion depth (bounded by [`MAX_LOWER_DEPTH`]).
    pub(crate) depth: u16,
    /// Kotlin lowering state (`docs/VERIFY.md` §2.2).
    pub(crate) is_suspend: bool,
    pub(crate) is_composable: bool,
    pub(crate) cont_val: Option<DraftVal>,
    pub(crate) compose_val: Option<DraftVal>,
    pub(crate) backing_field: Option<FieldId>,
    pub(crate) backing_is_static: bool,
    pub(crate) in_tail_return: bool,
    pub(crate) builder_cont_val: Option<DraftVal>,
    pub(crate) local_delegates: BTreeMap<LocalId, LocalDelegateInfo>,
    pub(crate) non_null_locals: std::collections::BTreeSet<LocalId>,
}

impl<'a, 'b> MethodLowerer<'a, 'b> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_kotlin(
        cx: &'a JavaUnitCx<'a>,
        class: &'a ClassAst,
        ret_ty: JType,
        locals: &'a [LocalDecl],
        ssa: SsaBuilder,
        this_val: Option<DraftVal>,
        enum_ctor_params: Option<(DraftVal, DraftVal)>,
        lambda_tasks: &'b mut Vec<PendingLambda<'a>>,
    ) -> Self {
        Self {
            cx,
            class,
            ret_ty,
            locals,
            ssa,
            this_val,
            enum_ctor_params,
            pending_ctor_stores: Vec::new(),
            pending_field_inits: Vec::new(),
            compact_record_stores: Vec::new(),
            cleanup_stack: Vec::new(),
            jump_stack: Vec::new(),
            lambda_tasks,
            captured_map: BTreeMap::new(),
            synth_local_vars: None,
            inline_return: None,
            depth: 0,
            is_suspend: false,
            is_composable: false,
            cont_val: None,
            compose_val: None,
            backing_field: None,
            backing_is_static: false,
            in_tail_return: false,
            builder_cont_val: None,
            local_delegates: BTreeMap::new(),
            non_null_locals: std::collections::BTreeSet::new(),
        }
    }
}

impl<'a> MethodLowerer<'a, '_> {
    /// The object a `synchronized` method locks: `this`, or the class of a static method.
    fn method_lock(&mut self, fuel: &mut Fuel) -> Option<DraftVal> {
        if self.this_val.is_some() {
            return self.this_val;
        }
        let cls_ty = self.cx.symbols().lookup_type("Ljava/lang/Class;");
        self.ssa
            .emit_const(
                ConstValue::Class(self.class.ty),
                cls_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                cls_ty,
                None,
                fuel,
            )
            .ok()
    }

    /// Lowers the body of a `synchronized` method as d8 writes one: `monitor-enter lock`, the
    /// `body` (which completes with `implicit_return` when it falls through) with the monitor
    /// released on each way out, and a handler that releases it and rethrows.
    fn lower_under_method_lock(
        &mut self,
        lock: DraftVal,
        fuel: &mut Fuel,
        body: impl FnOnce(&mut Self, &mut Fuel) -> Result<(), Unverified>,
        implicit_return: impl FnOnce(&mut Self, &mut Fuel) -> Result<(), Unverified>,
    ) -> Result<(), Unverified> {
        let lock_ty = self.ssa.val_type(lock);
        let lock_var = self
            .ssa
            .fresh_var(lock_ty.map_or(TypeHint::Ref, TypeHint::Exact), lock_ty);
        self.ssa.write_var(lock_var, lock);
        self.ssa
            .emit(DraftOp::MonitorEnter { obj: lock }, None, fuel)
            .map_err(ssa_to_unverified)?;
        let outer_try_depth = self.ssa.try_depth();
        let mon_handler = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        self.ssa.push_try(vec![ActiveCatch {
            ty: None,
            handler: mon_handler,
        }]);
        self.cleanup_stack.push(CleanupFrame::Monitor {
            lock_var,
            prov: None,
            try_depth: outer_try_depth,
        });

        body(self, fuel)?;

        self.cleanup_stack.pop();
        self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
        if self.ssa.current_block().is_some() {
            let lv_end = self
                .ssa
                .read_var(lock_var, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .emit(DraftOp::MonitorExit { obj: lv_end }, None, fuel)
                .map_err(ssa_to_unverified)?;
            implicit_return(self, fuel)?;
        }

        self.ssa
            .seal_block(mon_handler, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(mon_handler);
        let throwable = self.cx.program.throwable_type();
        let exc_v = self
            .ssa
            .emit_exception(
                mon_handler,
                TypeHint::Exact(throwable),
                Some(throwable),
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let lv_h = self
            .ssa
            .read_var(lock_var, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa
            .emit(DraftOp::MonitorExit { obj: lv_h }, None, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa
            .terminate_throw(exc_v, None, fuel)
            .map_err(ssa_to_unverified)
    }

    /// Guards recursive lowering calls with [`MAX_LOWER_DEPTH`], always decrementing on exit.
    pub(crate) fn with_depth<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, Unverified>,
    ) -> Result<T, Unverified> {
        if self.depth >= MAX_LOWER_DEPTH {
            return Err(Unverified::Budget);
        }
        self.depth += 1;
        let res = f(self);
        self.depth -= 1;
        res
    }

    pub(crate) fn var_of(&self, local: LocalId) -> VarKey {
        if let Some(map) = &self.synth_local_vars {
            if let Some(&vk) = map.get(&local) {
                return vk;
            }
        }
        VarKey(local.0)
    }

    pub(crate) fn local_decl(&self, local: LocalId) -> Option<&'a LocalDecl> {
        self.locals.get(local.index())
    }

    /// Emits normal-exit `if (r != null) r.close();` (or unconditional `r.close();` if `is_new`).
    fn emit_normal_resource_close(
        &mut self,
        var: VarKey,
        is_new: bool,
        close_target: InvokeTarget,
        close_kind: InvokeKind,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let rv = self.ssa.read_var(var, fuel).map_err(ssa_to_unverified)?;
        if is_new {
            self.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: close_kind,
                        target: close_target,
                        args: vec![rv],
                    },
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
        } else {
            let close_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let after_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            self.ssa
                .terminate_if(Cond::Ne, rv, None, close_b, after_b, None)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .seal_block(close_b, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa.switch_to(close_b);
            self.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: close_kind,
                        target: close_target,
                        args: vec![rv],
                    },
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            self.ssa
                .terminate_goto(after_b, None)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .seal_block(after_b, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa.switch_to(after_b);
        }
        Ok(())
    }

    /// Runs cleanup frames from `self.cleanup_stack.len()` down to `target_depth` (innermost
    /// first), popping one frame at a time so outer cleanup frames stay intact if an inner
    /// `finally` completes abruptly via `break`/`continue`/`return`/`throw`, and temporarily
    /// truncating `try_stack` to each frame's outer depth!
    pub(crate) fn run_cleanups(
        &mut self,
        target_depth: usize,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let mut popped_frames: Vec<CleanupFrame<'a>> = Vec::new();
        let mut saved_tries: Vec<Vec<Vec<ActiveCatch>>> = Vec::new();
        let res = (|| -> Result<(), Unverified> {
            while self.cleanup_stack.len() > target_depth {
                if self.ssa.current_block().is_none() {
                    break;
                }
                let Some(frame) = self.cleanup_stack.pop() else {
                    break;
                };
                popped_frames.push(frame.clone());
                match frame {
                    CleanupFrame::Monitor {
                        lock_var,
                        prov,
                        try_depth,
                    } => {
                        let s = self
                            .ssa
                            .truncate_try_to(try_depth, fuel)
                            .map_err(ssa_to_unverified)?;
                        saved_tries.push(s);
                        let obj = self
                            .ssa
                            .read_var(lock_var, fuel)
                            .map_err(ssa_to_unverified)?;
                        self.ssa
                            .emit(DraftOp::MonitorExit { obj }, prov, fuel)
                            .map_err(ssa_to_unverified)?;
                    }
                    CleanupFrame::Finally { stmts, try_depth } => {
                        let s = self
                            .ssa
                            .truncate_try_to(try_depth, fuel)
                            .map_err(ssa_to_unverified)?;
                        saved_tries.push(s);
                        self.lower_stmts(stmts, fuel)?;
                    }
                    CleanupFrame::Resource {
                        var,
                        is_new,
                        close_target,
                        close_kind,
                        try_depth,
                    } => {
                        let s = self
                            .ssa
                            .truncate_try_to(try_depth, fuel)
                            .map_err(ssa_to_unverified)?;
                        saved_tries.push(s);
                        self.emit_normal_resource_close(
                            var,
                            is_new,
                            close_target,
                            close_kind,
                            fuel,
                        )?;
                    }
                }
            }
            Ok(())
        })();
        for s in saved_tries.into_iter().rev() {
            self.ssa.restore_try(s);
        }
        for frame in popped_frames.into_iter().rev() {
            self.cleanup_stack.push(frame);
        }
        res
    }

    pub(crate) fn lower_stmts(
        &mut self,
        stmts: &'a [Stmt],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        for stmt in stmts {
            if self.ssa.current_block().is_none() {
                break;
            }
            self.lower_stmt(stmt, fuel)?;
        }
        Ok(())
    }

    pub(crate) fn lower_stmt(&mut self, stmt: &'a Stmt, fuel: &mut Fuel) -> Result<(), Unverified> {
        self.with_depth(|this| this.lower_stmt_inner(stmt, fuel))
    }

    fn lower_stmt_inner(&mut self, stmt: &'a Stmt, fuel: &mut Fuel) -> Result<(), Unverified> {
        fuel.consume(1).map_err(|_| Unverified::Budget)?;
        if self.ssa.current_block().is_none() {
            return Ok(());
        }
        match stmt {
            Stmt::Comment(_) | Stmt::LocalClass(_) => Ok(()),
            Stmt::Nested(stmts) => self.lower_stmts(stmts, fuel),
            Stmt::Expr(e) => {
                // Check for `dexrs$init(C.class);` (unused `NewInstance` of `C`).
                if let ExprKind::SynthCall { name, args, .. } = &e.kind {
                    if &**name == "dexrs$init" {
                        if let Some(Expr {
                            kind: ExprKind::ClassLit(ty),
                            ..
                        }) = args.first()
                        {
                            if let Some(tid) = erase_jtype(self.cx.symbols(), ty) {
                                self.ssa
                                    .emit_val(
                                        TypeHint::Exact(tid),
                                        Some(tid),
                                        e.prov,
                                        fuel,
                                        |dst| DraftOp::NewInstance { dst, ty: tid },
                                    )
                                    .map_err(ssa_to_unverified)?;
                                return Ok(());
                            }
                        }
                    }
                }
                let _ = lower_expr(self, e, false, fuel)?;
                Ok(())
            }
            Stmt::Declare { local, init } => {
                if let Some(init_expr) = init {
                    if let (Some(kp), ExprKind::LocalDelegate(inner)) =
                        (self.cx.kotlin, &init_expr.kind)
                    {
                        let mut del_v = lower_expr(self, inner, true, fuel)?;
                        let del_ty = self.ssa.val_type(del_v);
                        let val_ty = init_expr.ty.clone();
                        let val_tid = erase_jtype(self.cx.symbols(), &val_ty);
                        let cur_mid = self.ssa.method_id();
                        let symbols = self.cx.symbols();
                        let mut getter = None;
                        let mut setter = None;
                        let mut helper_param_ty = None;
                        for mem in &self.class.members {
                            let dexrs_ast::MemberAst::Method(hm) = mem else {
                                continue;
                            };
                            let is_local_del_helper = hm.hidden.as_ref().is_some_and(|h| {
                                h.absorbed_by == Some(dexrs_ast::MemberKey::Method(cur_mid))
                                    && matches!(
                                        h.why,
                                        dexrs_ast::HideKind::Kotlin(
                                            dexrs_ast::KotlinHide::Delegate(pid)
                                        ) if pid.index == u32::MAX
                                    )
                            });
                            if !is_local_del_helper {
                                continue;
                            }
                            let Some(pr) = symbols
                                .get_method(hm.id)
                                .and_then(|ms| symbols.get_proto(ms.proto))
                            else {
                                continue;
                            };
                            let Some(&p0) = pr.params.first() else {
                                continue;
                            };
                            let p0_desc = symbols.type_desc(p0);
                            let compat = del_ty.is_none_or(|dt| {
                                dt == p0
                                    || self.cx.program.is_subtype(dt, p0)
                                        == dexrs_model::Subtype::Yes
                                    || kp.library().class_file_subtype(dt, p0_desc)
                                    || self.cx.program.superclass(dt).is_some_and(|s| {
                                        s == p0 || kp.library().class_file_subtype(s, p0_desc)
                                    })
                            });
                            if !compat {
                                continue;
                            }
                            if pr.params.len() == 1 && val_tid.is_none_or(|vt| pr.ret == vt) {
                                getter = Some(hm.id);
                                helper_param_ty = Some(p0);
                            } else if pr.params.len() == 2
                                && val_tid.is_none_or(|vt| pr.params.get(1).copied() == Some(vt))
                            {
                                setter = Some(hm.id);
                                helper_param_ty = Some(p0);
                            }
                        }
                        if let Some(p0) = helper_param_ty {
                            if del_ty != Some(p0) {
                                del_v = self
                                    .ssa
                                    .emit_val(
                                        TypeHint::Exact(p0),
                                        Some(p0),
                                        init_expr.prov,
                                        fuel,
                                        |dst| DraftOp::CheckCast {
                                            dst,
                                            obj: del_v,
                                            ty: p0,
                                        },
                                    )
                                    .map_err(ssa_to_unverified)?;
                            }
                        }
                        let vk = self.var_of(*local);
                        self.ssa.write_var(vk, del_v);
                        self.local_delegates.insert(
                            *local,
                            LocalDelegateInfo {
                                getter,
                                setter,
                                val_ty,
                            },
                        );
                        return Ok(());
                    }
                    let decl_ty = self
                        .local_decl(*local)
                        .map_or_else(|| init_expr.ty.clone(), |d| d.ty.clone());
                    let init_is_nn = self.cx.kotlin.is_some_and(|kp| {
                        crate::kotlin::expr::expr_is_kotlin_non_null(self, kp, init_expr)
                    });
                    let kotlin_explicit_any = self.cx.kotlin.is_some()
                        && init_expr.ty.is_reference()
                        && decl_ty.class_id() == Some(self.cx.program.object_type())
                        && self.local_decl(*local).is_some_and(|d| {
                            d.kotlin.as_ref().is_some_and(|k| {
                                k.explicit_type
                                    && k.ty.ty.class_id() == Some(self.cx.program.object_type())
                                    && k.ty.fun_type.is_none()
                            })
                        });
                    let val = if kotlin_explicit_any {
                        super::expr::lower_expr_no_erasure(self, init_expr, fuel)?
                    } else {
                        lower_expr_to_type(self, init_expr, &decl_ty, fuel)?
                    };
                    if init_is_nn {
                        self.non_null_locals.insert(*local);
                    }
                    // §2.2: explicit non-null type on a Kotlin local (`val x: T = e`) regenerates
                    // `checkNotNullExpressionValue` (canonicalised to `NullCheck(val)` by §3.10).
                    if let Some(kp) = self.cx.kotlin {
                        let is_platform_source = match &init_expr.kind {
                            ExprKind::Call {
                                target: InvokeTarget::Method(mid),
                                ..
                            } => {
                                let is_kotlin_callee =
                                    self.cx.symbols().get_method(*mid).is_some_and(|ms| {
                                        let d = self.cx.symbols().type_desc(ms.class);
                                        // `Reflection`, `Intrinsics` and their neighbours are
                                        // Java sources of the stdlib: no `@Metadata`.
                                        let is_java_runtime = d
                                            .starts_with("Lkotlin/jvm/internal/")
                                            && self
                                                .cx
                                                .program
                                                .class(ms.class)
                                                .is_some_and(|c| !kp.is_kotlin_class(c.id));
                                        (d.starts_with("Lkotlin/") && !is_java_runtime)
                                            || d.starts_with("Lkotlinx/")
                                            || (d == "Ljava/util/Iterator;"
                                                && self.cx.symbols().get_string(ms.name)
                                                    == Some("next"))
                                            || self
                                                .cx
                                                .program
                                                .class(ms.class)
                                                .is_some_and(|c| kp.is_kotlin_class(c.id))
                                    });
                                !is_kotlin_callee
                            }
                            ExprKind::Field { field, .. } => {
                                let is_kotlin_owner =
                                    self.cx.symbols().get_field(*field).is_some_and(|fs| {
                                        let d = self.cx.symbols().type_desc(fs.class);
                                        d.starts_with("Lkotlin/")
                                            || d.starts_with("Lkotlinx/")
                                            || self
                                                .cx
                                                .program
                                                .class(fs.class)
                                                .is_some_and(|c| kp.is_kotlin_class(c.id))
                                    });
                                !is_kotlin_owner
                            }
                            ExprKind::SynthCall { .. }
                            | ExprKind::PropertyRead {
                                prop: dexrs_ast::PropRef::JavaGetter { .. },
                                ..
                            } => true,
                            _ => false,
                        };
                        let needs_check = self.local_decl(*local).is_some_and(|d| {
                            !matches!(d.ty, JType::Prim(_))
                                && d.kotlin.as_ref().is_some_and(|k| {
                                    k.explicit_type && k.ty.null() == dexrs_ast::KNull::NotNull
                                })
                        }) && is_platform_source;
                        if needs_check {
                            crate::kotlin::expr::emit_check_not_null(
                                self,
                                kp,
                                val,
                                init_expr.prov,
                                fuel,
                            )?;
                        }
                    }
                    let vk = self.var_of(*local);
                    self.ssa.write_var(vk, val);
                }
                Ok(())
            }
            Stmt::If { cond, then, else_ } => {
                // Legalise's dead guard `if (false) { throw (X) null; }` compiles to nothing!
                if matches!(cond.kind, ExprKind::Lit(Literal::Bool(false))) && else_.is_empty() {
                    return Ok(());
                }
                let then_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                let else_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                let join_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

                lower_cond(self, cond, then_b, else_b, fuel)?;
                self.ssa
                    .seal_block(then_b, fuel)
                    .map_err(ssa_to_unverified)?;
                self.ssa
                    .seal_block(else_b, fuel)
                    .map_err(ssa_to_unverified)?;

                self.ssa.switch_to(then_b);
                self.lower_stmts(then, fuel)?;
                let then_falls = self.ssa.current_block().is_some();
                if then_falls {
                    self.ssa
                        .terminate_goto(join_b, None)
                        .map_err(ssa_to_unverified)?;
                }

                self.ssa.switch_to(else_b);
                self.lower_stmts(else_, fuel)?;
                let else_falls = self.ssa.current_block().is_some();
                if else_falls {
                    self.ssa
                        .terminate_goto(join_b, None)
                        .map_err(ssa_to_unverified)?;
                }

                self.ssa
                    .seal_block(join_b, fuel)
                    .map_err(ssa_to_unverified)?;
                if then_falls || else_falls {
                    self.ssa.switch_to(join_b);
                } else {
                    self.ssa.set_unreachable();
                }
                Ok(())
            }
            Stmt::While { cond, body, label } => self.lower_while(*label, cond, body, fuel),
            Stmt::DoWhile { body, cond, label } => self.lower_do_while(*label, body, cond, fuel),
            Stmt::For {
                init,
                cond,
                update,
                body,
                label,
            } => self.lower_for(*label, init, cond.as_ref(), update, body, fuel),
            Stmt::ForEach {
                var,
                iter,
                body,
                label,
            } => self.lower_for_each(*label, *var, iter, body, fuel),
            Stmt::Switch { subject, cases } => self.lower_switch(subject, cases, fuel),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => self.lower_try(resources, body, catches, finally.as_deref(), fuel),
            Stmt::Synchronized { lock, body } => self.lower_synchronized(lock, body, fuel),
            Stmt::CtorCall {
                kind,
                outer,
                ctor,
                args,
                ..
            } => self.lower_ctor_call(*kind, outer.as_ref(), *ctor, args, fuel),
            Stmt::Return(expr_opt) => self.lower_return(expr_opt.as_ref(), fuel),
            Stmt::Throw(expr) => {
                // `throw dexrs$sneaky(e)` -> `throw e` (§2.1).
                let actual = match &expr.kind {
                    ExprKind::SynthCall {
                        name,
                        recv: None,
                        args,
                        ..
                    } if &**name == "dexrs$sneaky" && args.len() == 1 => {
                        args.first().unwrap_or(expr)
                    }
                    _ => expr,
                };
                let v = lower_expr(self, actual, true, fuel)?;
                self.ssa
                    .terminate_throw(v, expr.prov, fuel)
                    .map_err(ssa_to_unverified)?;
                Ok(())
            }
            Stmt::Assert { cond, message } => self.lower_assert(cond, message.as_ref(), fuel),
            Stmt::Break(label) => self.lower_break(*label, fuel),
            Stmt::Continue(label) => self.lower_continue(*label, fuel),
            Stmt::Labeled { label, stmt } => self.lower_labeled(*label, stmt, fuel),
            Stmt::Monitor { enter, obj } => {
                let v = lower_expr(self, obj, true, fuel)?;
                let op = if *enter {
                    DraftOp::MonitorEnter { obj: v }
                } else {
                    DraftOp::MonitorExit { obj: v }
                };
                self.ssa.emit(op, obj.prov, fuel).map_err(ssa_to_unverified)
            }
            Stmt::ForIn {
                var,
                range,
                body,
                label,
            } if self.cx.kotlin.is_some() => {
                crate::kotlin::stmt::lower_for_in(self, *var, range, body, *label, fuel)
            }
            Stmt::ComposeKey { keys, body } if self.cx.kotlin.is_some() => {
                crate::kotlin::stmt::lower_compose_key(self, keys, body, fuel)
            }
            Stmt::ForIn { .. } => Err(Unverified::NoLowering("kotlin: for-in".into())),
            Stmt::ComposeKey { .. } => Err(Unverified::NoLowering("kotlin: compose key".into())),
        }
    }

    fn lower_while(
        &mut self,
        label: Option<LabelId>,
        cond: &'a Expr,
        body: &'a [Stmt],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let header = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let body_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let exit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

        self.ssa
            .terminate_goto(header, None)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(header);

        let is_const_true = matches!(cond.kind, ExprKind::Lit(Literal::Bool(true)));
        if is_const_true {
            self.ssa
                .terminate_goto(body_b, None)
                .map_err(ssa_to_unverified)?;
        } else {
            lower_cond(self, cond, body_b, exit_b, fuel)?;
        }
        self.ssa
            .seal_block(body_b, fuel)
            .map_err(ssa_to_unverified)?;

        self.jump_stack.push(JumpTarget {
            label,
            break_target: exit_b,
            continue_target: Some(header),
            cleanup_depth: self.cleanup_stack.len(),
            is_loop_or_switch: true,
            is_loop: true,
        });
        self.ssa.switch_to(body_b);
        self.lower_stmts(body, fuel)?;
        if self.ssa.current_block().is_some() {
            self.ssa
                .terminate_goto(header, None)
                .map_err(ssa_to_unverified)?;
        }
        self.jump_stack.pop();

        self.ssa
            .seal_block(header, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa
            .seal_block(exit_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(exit_b);
        Ok(())
    }

    fn lower_do_while(
        &mut self,
        label: Option<LabelId>,
        body: &'a [Stmt],
        cond: &'a Expr,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let body_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let cond_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let exit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

        self.ssa
            .terminate_goto(body_b, None)
            .map_err(ssa_to_unverified)?;
        self.jump_stack.push(JumpTarget {
            label,
            break_target: exit_b,
            continue_target: Some(cond_b),
            cleanup_depth: self.cleanup_stack.len(),
            is_loop_or_switch: true,
            is_loop: true,
        });

        self.ssa.switch_to(body_b);
        self.lower_stmts(body, fuel)?;
        if self.ssa.current_block().is_some() {
            self.ssa
                .terminate_goto(cond_b, None)
                .map_err(ssa_to_unverified)?;
        }
        self.jump_stack.pop();

        self.ssa
            .seal_block(cond_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(cond_b);
        lower_cond(self, cond, body_b, exit_b, fuel)?;

        self.ssa
            .seal_block(body_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa
            .seal_block(exit_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(exit_b);
        Ok(())
    }

    fn lower_for(
        &mut self,
        label: Option<LabelId>,
        init: &'a [Stmt],
        cond: Option<&'a Expr>,
        update: &'a [Expr],
        body: &'a [Stmt],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        self.lower_stmts(init, fuel)?;
        if self.ssa.current_block().is_none() {
            return Ok(());
        }
        let header = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let body_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let update_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let exit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

        self.ssa
            .terminate_goto(header, None)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(header);
        match cond {
            Some(c) if !matches!(c.kind, ExprKind::Lit(Literal::Bool(true))) => {
                lower_cond(self, c, body_b, exit_b, fuel)?;
            }
            _ => {
                self.ssa
                    .terminate_goto(body_b, None)
                    .map_err(ssa_to_unverified)?;
            }
        }
        self.ssa
            .seal_block(body_b, fuel)
            .map_err(ssa_to_unverified)?;

        self.jump_stack.push(JumpTarget {
            label,
            break_target: exit_b,
            continue_target: Some(update_b),
            cleanup_depth: self.cleanup_stack.len(),
            is_loop_or_switch: true,
            is_loop: true,
        });
        self.ssa.switch_to(body_b);
        self.lower_stmts(body, fuel)?;
        if self.ssa.current_block().is_some() {
            self.ssa
                .terminate_goto(update_b, None)
                .map_err(ssa_to_unverified)?;
        }
        self.jump_stack.pop();

        self.ssa
            .seal_block(update_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(update_b);
        for u in update {
            let _ = lower_expr(self, u, false, fuel)?;
        }
        if self.ssa.current_block().is_some() {
            self.ssa
                .terminate_goto(header, None)
                .map_err(ssa_to_unverified)?;
        }

        self.ssa
            .seal_block(header, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa
            .seal_block(exit_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(exit_b);
        Ok(())
    }

    fn lower_for_each(
        &mut self,
        label: Option<LabelId>,
        var: LocalId,
        iter: &'a Expr,
        body: &'a [Stmt],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let iter_val = lower_expr(self, iter, true, fuel)?;
        let var_decl_ty = self.local_decl(var).map_or_else(
            || JType::class(self.cx.program.object_type()),
            |d| d.ty.clone(),
        );
        let vk = self.var_of(var);

        if let JType::Array(elem_ty) = &iter.ty {
            // Array enhanced-for:
            //   len = arr.length; i = 0;
            //   while (i < len) { var = arr[i]; body; i = i + 1; }
            let len_v = self
                .ssa
                .emit_val(TypeHint::Prim(Prim::Int), None, iter.prov, fuel, |dst| {
                    DraftOp::ArrayLength {
                        dst,
                        array: iter_val,
                    }
                })
                .map_err(ssa_to_unverified)?;
            let idx_var = self.ssa.fresh_var(TypeHint::Prim(Prim::Int), None);
            let zero = self
                .ssa
                .emit_const(
                    ConstValue::I32(0),
                    TypeHint::Prim(Prim::Int),
                    None,
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            self.ssa.write_var(idx_var, zero);

            let header = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let body_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let step_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let exit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

            self.ssa
                .terminate_goto(header, None)
                .map_err(ssa_to_unverified)?;
            self.ssa.switch_to(header);
            let cur_i = self
                .ssa
                .read_var(idx_var, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .terminate_if(Cond::Lt, cur_i, Some(len_v), body_b, exit_b, None)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .seal_block(body_b, fuel)
                .map_err(ssa_to_unverified)?;

            self.ssa.switch_to(body_b);
            let cur_i2 = self
                .ssa
                .read_var(idx_var, fuel)
                .map_err(ssa_to_unverified)?;
            let ek = elem_kind_of_jtype(elem_ty);
            let et_id = erase_jtype(self.cx.symbols(), elem_ty);
            let ehint = type_hint_of_jtype(self.cx.symbols(), elem_ty);
            let elem_val = self
                .ssa
                .emit_val(ehint, et_id, iter.prov, fuel, |dst| DraftOp::ArrayGet {
                    dst,
                    kind: ek,
                    array: iter_val,
                    index: cur_i2,
                })
                .map_err(ssa_to_unverified)?;
            let conv =
                super::expr::convert_value(self, elem_val, elem_ty, &var_decl_ty, iter.prov, fuel)?;
            self.ssa.write_var(vk, conv);

            self.jump_stack.push(JumpTarget {
                label,
                break_target: exit_b,
                continue_target: Some(step_b),
                cleanup_depth: self.cleanup_stack.len(),
                is_loop_or_switch: true,
                is_loop: true,
            });
            self.lower_stmts(body, fuel)?;
            if self.ssa.current_block().is_some() {
                self.ssa
                    .terminate_goto(step_b, None)
                    .map_err(ssa_to_unverified)?;
            }
            self.jump_stack.pop();

            self.ssa
                .seal_block(step_b, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa.switch_to(step_b);
            let cur_i3 = self
                .ssa
                .read_var(idx_var, fuel)
                .map_err(ssa_to_unverified)?;
            let one = self
                .ssa
                .emit_const(
                    ConstValue::I32(1),
                    TypeHint::Prim(Prim::Int),
                    None,
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            let next_i = self
                .ssa
                .emit_val(TypeHint::Prim(Prim::Int), None, None, fuel, |dst| {
                    DraftOp::Binary {
                        dst,
                        op: BinOp::Add,
                        kind: NumKind::Int,
                        lhs: cur_i3,
                        rhs: one,
                    }
                })
                .map_err(ssa_to_unverified)?;
            self.ssa.write_var(idx_var, next_i);
            self.ssa
                .terminate_goto(header, None)
                .map_err(ssa_to_unverified)?;

            self.ssa
                .seal_block(header, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .seal_block(exit_b, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa.switch_to(exit_b);
            Ok(())
        } else {
            // Iterable enhanced-for:
            //   Iterator it = iter.iterator();
            //   while (it.hasNext()) { var = (T) it.next(); body; }
            let iter_cls = erase_jtype(self.cx.symbols(), &iter.ty);
            let is_iface = iter_cls.is_some_and(|t| {
                self.cx
                    .program
                    .class(t)
                    .is_some_and(|c| c.access.is_interface())
                    || self.cx.symbols().type_desc(t) == "Ljava/lang/Iterable;"
                    || self.cx.symbols().type_desc(t) == "Ljava/util/List;"
                    || self.cx.symbols().type_desc(t) == "Ljava/util/Set;"
                    || self.cx.symbols().type_desc(t) == "Ljava/util/Collection;"
            });
            let (it_target, it_kind) = iter_cls
                .and_then(|cls| {
                    let proto = self
                        .cx
                        .symbols()
                        .lookup_proto_desc("()Ljava/util/Iterator;")?;
                    let mid = self.cx.symbols().lookup_method(cls, "iterator", proto)?;
                    let k = if is_iface {
                        InvokeKind::Interface
                    } else {
                        InvokeKind::Virtual
                    };
                    Some((InvokeTarget::Method(mid), k))
                })
                .or_else(|| {
                    jdk_invoke_target(
                        self.cx,
                        &mut self.ssa,
                        "Ljava/lang/Iterable;",
                        "iterator",
                        "()Ljava/util/Iterator;",
                    )
                    .map(|t| (t, InvokeKind::Interface))
                })
                .ok_or_else(|| Unverified::NoLowering("Iterable.iterator".into()))?;
            let it_ty = self.cx.symbols().lookup_type("Ljava/util/Iterator;");
            let it_val = self
                .ssa
                .emit_val(
                    it_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                    it_ty,
                    iter.prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: it_kind,
                        target: it_target,
                        args: vec![iter_val],
                    },
                )
                .map_err(ssa_to_unverified)?;

            let has_next_target = jdk_invoke_target(
                self.cx,
                &mut self.ssa,
                "Ljava/util/Iterator;",
                "hasNext",
                "()Z",
            )
            .ok_or_else(|| Unverified::NoLowering("Iterator.hasNext".into()))?;
            let next_target = jdk_invoke_target(
                self.cx,
                &mut self.ssa,
                "Ljava/util/Iterator;",
                "next",
                "()Ljava/lang/Object;",
            )
            .ok_or_else(|| Unverified::NoLowering("Iterator.next".into()))?;

            let header = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let body_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let exit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

            self.ssa
                .terminate_goto(header, None)
                .map_err(ssa_to_unverified)?;
            self.ssa.switch_to(header);
            let hn = self
                .ssa
                .emit_val(
                    TypeHint::Prim(Prim::Boolean),
                    None,
                    iter.prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Interface,
                        target: has_next_target,
                        args: vec![it_val],
                    },
                )
                .map_err(ssa_to_unverified)?;
            self.ssa
                .terminate_if(Cond::Ne, hn, None, body_b, exit_b, None)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .seal_block(body_b, fuel)
                .map_err(ssa_to_unverified)?;

            self.ssa.switch_to(body_b);
            let obj_ty = self.cx.program.object_type();
            let raw_next = self
                .ssa
                .emit_val(
                    TypeHint::Exact(obj_ty),
                    Some(obj_ty),
                    iter.prov,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Interface,
                        target: next_target,
                        args: vec![it_val],
                    },
                )
                .map_err(ssa_to_unverified)?;
            let conv = if var_decl_ty.is_reference() {
                super::expr::maybe_erasure_cast(
                    self,
                    raw_next,
                    Some(obj_ty),
                    &var_decl_ty,
                    iter.prov,
                    fuel,
                )?
            } else if let JType::Prim(tp) = var_decl_ty {
                // JLS §14.14.2: enhanced-for over `Iterable<Box>` casts `Iterator.next()` to the
                // box class and unboxes it.
                let box_jty = self
                    .cx
                    .symbols()
                    .lookup_type(super::expr::box_desc(tp))
                    .map_or_else(|| JType::class(obj_ty), JType::class);
                let cast_box = super::expr::maybe_erasure_cast(
                    self,
                    raw_next,
                    Some(obj_ty),
                    &box_jty,
                    iter.prov,
                    fuel,
                )?;
                super::expr::convert_value(self, cast_box, &box_jty, &var_decl_ty, iter.prov, fuel)?
            } else {
                raw_next
            };
            self.ssa.write_var(vk, conv);

            self.jump_stack.push(JumpTarget {
                label,
                break_target: exit_b,
                continue_target: Some(header),
                cleanup_depth: self.cleanup_stack.len(),
                is_loop_or_switch: true,
                is_loop: true,
            });
            self.lower_stmts(body, fuel)?;
            if self.ssa.current_block().is_some() {
                self.ssa
                    .terminate_goto(header, None)
                    .map_err(ssa_to_unverified)?;
            }
            self.jump_stack.pop();

            self.ssa
                .seal_block(header, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .seal_block(exit_b, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa.switch_to(exit_b);
            Ok(())
        }
    }

    fn lower_switch(
        &mut self,
        subject: &'a Expr,
        cases: &'a [dexrs_ast::Case],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let is_string = subject
            .ty
            .class_id()
            .is_some_and(|t| self.cx.symbols().type_desc(t) == "Ljava/lang/String;");
        let is_enum = cases
            .iter()
            .any(|c| c.labels.iter().any(|l| matches!(l, CaseLabel::Enum(_))));
        if is_string {
            return self.lower_string_switch(subject, cases, fuel);
        }
        if is_enum {
            return self.lower_enum_switch(subject, cases, fuel);
        }

        // Integer / char / byte / short switch.
        let key = lower_expr_to_type(self, subject, &JType::INT, fuel)?;
        self.lower_int_switch_dispatch(
            key,
            cases,
            |lbl| match lbl {
                CaseLabel::Lit(Literal::Int(v)) => Some(*v),
                CaseLabel::Lit(Literal::Char(c)) => Some(i32::from(*c)),
                CaseLabel::Lit(Literal::Byte(b)) => Some(i32::from(*b)),
                CaseLabel::Lit(Literal::Short(s)) => Some(i32::from(*s)),
                _ => None,
            },
            subject.prov,
            fuel,
        )
    }

    fn lower_enum_switch(
        &mut self,
        subject: &'a Expr,
        cases: &'a [dexrs_ast::Case],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let subj_v = lower_expr(self, subject, true, fuel)?;
        let enum_ty = erase_jtype(self.cx.symbols(), &subject.ty)
            .ok_or_else(|| Unverified::NoLowering("enum switch type".into()))?;
        let ord_target = self
            .cx
            .symbols()
            .lookup_proto_desc("()I")
            .and_then(|p| self.cx.symbols().lookup_method(enum_ty, "ordinal", p))
            .map(InvokeTarget::Method)
            .or_else(|| {
                jdk_invoke_target(self.cx, &mut self.ssa, "Ljava/lang/Enum;", "ordinal", "()I")
            })
            .ok_or_else(|| Unverified::NoLowering("Enum.ordinal".into()))?;
        // Check if a `$SwitchMap` hidden class exists in the unit for `enum_ty`.
        // Note: javac and kotlinc load `$SwitchMap` (`StaticGet`) BEFORE calling `e.ordinal()`!
        if let Some((map_field, key_by_enum)) = find_switch_map(self.cx, enum_ty, fuel)? {
            let int_arr = self.cx.symbols().lookup_type("[I");
            let arr_v = self
                .ssa
                .emit_val(
                    int_arr.map_or(TypeHint::Ref, TypeHint::Exact),
                    int_arr,
                    subject.prov,
                    fuel,
                    |dst| DraftOp::StaticGet {
                        dst,
                        kind: ElemKind::Object,
                        field: dexrs_ir::FieldTarget::Field(map_field),
                    },
                )
                .map_err(ssa_to_unverified)?;
            let ord_v = self
                .ssa
                .emit_val(TypeHint::Prim(Prim::Int), None, subject.prov, fuel, |dst| {
                    DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Virtual,
                        target: ord_target,
                        args: vec![subj_v],
                    }
                })
                .map_err(ssa_to_unverified)?;
            let mapped_v = self
                .ssa
                .emit_val(TypeHint::Prim(Prim::Int), None, subject.prov, fuel, |dst| {
                    DraftOp::ArrayGet {
                        dst,
                        kind: ElemKind::Int,
                        array: arr_v,
                        index: ord_v,
                    }
                })
                .map_err(ssa_to_unverified)?;
            return self.lower_int_switch_dispatch(
                mapped_v,
                cases,
                |lbl| match lbl {
                    CaseLabel::Enum(f) => key_by_enum.get(f).copied(),
                    CaseLabel::Lit(_) => None,
                },
                subject.prov,
                fuel,
            );
        }

        // Ordinal form (`switch (e.ordinal())`).
        let ord_v = self
            .ssa
            .emit_val(TypeHint::Prim(Prim::Int), None, subject.prov, fuel, |dst| {
                DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: ord_target,
                    args: vec![subj_v],
                }
            })
            .map_err(ssa_to_unverified)?;
        let ordinals = enum_ordinals(self.cx, enum_ty, fuel)?;
        self.lower_int_switch_dispatch(
            ord_v,
            cases,
            |lbl| match lbl {
                CaseLabel::Enum(f) => ordinals.get(f).copied(),
                CaseLabel::Lit(_) => None,
            },
            subject.prov,
            fuel,
        )
    }

    fn lower_string_switch(
        &mut self,
        subject: &'a Expr,
        cases: &'a [dexrs_ast::Case],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        // javac two-switch expansion:
        //   int idx = -1;
        //   switch (s.hashCode()) {
        //     case H: if (s.equals("a")) { idx = 0; } break; ...
        //   }
        //   switch (idx) { case 0: ... }
        let s_val = lower_expr(self, subject, true, fuel)?;
        let hash_target = jdk_invoke_target(
            self.cx,
            &mut self.ssa,
            "Ljava/lang/String;",
            "hashCode",
            "()I",
        )
        .ok_or_else(|| Unverified::NoLowering("String.hashCode".into()))?;
        let eq_target = jdk_invoke_target(
            self.cx,
            &mut self.ssa,
            "Ljava/lang/String;",
            "equals",
            "(Ljava/lang/Object;)Z",
        )
        .ok_or_else(|| Unverified::NoLowering("String.equals".into()))?;

        let hash_v = self
            .ssa
            .emit_val(TypeHint::Prim(Prim::Int), None, subject.prov, fuel, |dst| {
                DraftOp::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: hash_target,
                    args: vec![s_val],
                }
            })
            .map_err(ssa_to_unverified)?;

        let idx_var = self.ssa.fresh_var(TypeHint::Prim(Prim::Int), None);
        let neg1 = self
            .ssa
            .emit_const(
                ConstValue::I32(-1),
                TypeHint::Prim(Prim::Int),
                None,
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        self.ssa.write_var(idx_var, neg1);

        // Collect all string literals grouped by Java hashCode, assigning indices 0..N.
        let mut by_hash: BTreeMap<i32, Vec<(dexrs_ast::JString, i32)>> = BTreeMap::new();
        let mut lit_idx_map: BTreeMap<dexrs_ast::JString, i32> = BTreeMap::new();
        let mut next_idx = 0i32;
        for c in cases {
            for lbl in &c.labels {
                if let CaseLabel::Lit(Literal::Str(js)) = lbl {
                    let id = *lit_idx_map.entry(js.clone()).or_insert_with(|| {
                        let cur = next_idx;
                        next_idx += 1;
                        cur
                    });
                    let h = java_string_hash(js.units());
                    by_hash.entry(h).or_default().push((js.clone(), id));
                }
            }
        }

        let after_hash = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let mut hash_cases = Vec::with_capacity(by_hash.len());
        let mut hash_blocks = Vec::with_capacity(by_hash.len());
        for (&h, entries) in &by_hash {
            let hb = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            hash_cases.push((h, hb));
            hash_blocks.push((hb, entries.clone()));
        }
        self.ssa
            .terminate_switch(hash_v, hash_cases, after_hash, subject.prov)
            .map_err(ssa_to_unverified)?;

        let str_ty = self.cx.symbols().lookup_type("Ljava/lang/String;");
        for (hb, entries) in hash_blocks {
            self.ssa.seal_block(hb, fuel).map_err(ssa_to_unverified)?;
            self.ssa.switch_to(hb);
            for (js, id) in entries {
                let text_id = self.ssa.add_text(js.units());
                let lit_v = self
                    .ssa
                    .emit_const(
                        ConstValue::Text(text_id),
                        str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                        str_ty,
                        subject.prov,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                let eq = self
                    .ssa
                    .emit_val(
                        TypeHint::Prim(Prim::Boolean),
                        None,
                        subject.prov,
                        fuel,
                        |dst| DraftOp::Invoke {
                            dst: Some(dst),
                            kind: InvokeKind::Virtual,
                            target: eq_target,
                            args: vec![s_val, lit_v],
                        },
                    )
                    .map_err(ssa_to_unverified)?;
                let hit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                let miss_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                self.ssa
                    .terminate_if(Cond::Ne, eq, None, hit_b, miss_b, subject.prov)
                    .map_err(ssa_to_unverified)?;
                self.ssa
                    .seal_block(hit_b, fuel)
                    .map_err(ssa_to_unverified)?;
                self.ssa
                    .seal_block(miss_b, fuel)
                    .map_err(ssa_to_unverified)?;
                self.ssa.switch_to(hit_b);
                let id_v = self
                    .ssa
                    .emit_const(
                        ConstValue::I32(id),
                        TypeHint::Prim(Prim::Int),
                        None,
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                self.ssa.write_var(idx_var, id_v);
                self.ssa
                    .terminate_goto(after_hash, None)
                    .map_err(ssa_to_unverified)?;
                self.ssa.switch_to(miss_b);
            }
            if self.ssa.current_block().is_some() {
                self.ssa
                    .terminate_goto(after_hash, None)
                    .map_err(ssa_to_unverified)?;
            }
        }

        self.ssa
            .seal_block(after_hash, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(after_hash);
        let idx_v = self
            .ssa
            .read_var(idx_var, fuel)
            .map_err(ssa_to_unverified)?;
        self.lower_int_switch_dispatch(
            idx_v,
            cases,
            |lbl| match lbl {
                CaseLabel::Lit(Literal::Str(js)) => lit_idx_map.get(js).copied(),
                _ => None,
            },
            subject.prov,
            fuel,
        )
    }

    fn lower_int_switch_dispatch(
        &mut self,
        key: DraftVal,
        cases: &'a [dexrs_ast::Case],
        label_key: impl Fn(&CaseLabel) -> Option<i32>,
        prov: Option<Provenance>,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let exit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let mut case_blocks = Vec::with_capacity(cases.len());
        for _ in cases {
            case_blocks.push(self.ssa.new_block(fuel).map_err(ssa_to_unverified)?);
        }
        let mut switch_cases = Vec::new();
        let mut default_b = exit_b;
        for (&target, case) in case_blocks.iter().zip(cases) {
            for lbl in &case.labels {
                let k = label_key(lbl)
                    .ok_or_else(|| Unverified::NoLowering("switch case label".into()))?;
                switch_cases.push((k, target));
            }
            if case.is_default {
                default_b = target;
            }
        }
        self.ssa
            .terminate_switch(key, switch_cases, default_b, prov)
            .map_err(ssa_to_unverified)?;

        self.jump_stack.push(JumpTarget {
            label: None,
            break_target: exit_b,
            continue_target: None,
            cleanup_depth: self.cleanup_stack.len(),
            is_loop_or_switch: true,
            is_loop: false,
        });
        for (ci, (&cb, case)) in case_blocks.iter().zip(cases).enumerate() {
            self.ssa.seal_block(cb, fuel).map_err(ssa_to_unverified)?;
            self.ssa.switch_to(cb);
            self.lower_stmts(&case.body, fuel)?;
            if self.ssa.current_block().is_some() {
                let next_target = case_blocks.get(ci + 1).copied().unwrap_or(exit_b);
                self.ssa
                    .terminate_goto(next_target, None)
                    .map_err(ssa_to_unverified)?;
            }
        }
        self.jump_stack.pop();

        self.ssa
            .seal_block(exit_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(exit_b);
        Ok(())
    }

    fn lower_try(
        &mut self,
        resources: &'a [TryResource],
        body: &'a [Stmt],
        catches: &'a [dexrs_ast::CatchClause],
        finally: Option<&'a [Stmt]>,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        if !resources.is_empty() {
            return self.lower_try_with_resources(resources, body, catches, finally, fuel);
        }

        // Legalise's undeclarable checked-exception wrapper (`legalise/sneaky.rs`):
        // `try { body } catch (E1 | E2 e) { throw dexrs$sneaky(e); }` rethrows the exact
        // exception object unchanged and introduces no runtime catch handler in bytecode.
        if finally.is_none() {
            if let [only] = catches {
                if is_sneaky_rethrow_catch(self.cx.symbols(), only) {
                    return self.lower_stmts(body, fuel);
                }
            }
        }

        let join_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

        // If there is a `finally`, create its catch-all handler (covering body AND catches!).
        let finally_handler = if finally.is_some() {
            Some(self.ssa.new_block(fuel).map_err(ssa_to_unverified)?)
        } else {
            None
        };

        let outer_try_depth = self.ssa.try_depth();
        if let Some(f_stmts) = finally {
            self.cleanup_stack.push(CleanupFrame::Finally {
                stmts: f_stmts,
                try_depth: outer_try_depth,
            });
        }
        if let Some(fh) = finally_handler {
            self.ssa.push_try(vec![ActiveCatch {
                ty: None,
                handler: fh,
            }]);
        }

        // Create handler blocks for each `catch` clause.
        let mut catch_blocks = Vec::with_capacity(catches.len());
        let mut active_catches = Vec::new();
        for clause in catches {
            let hb = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            catch_blocks.push(hb);
            for ty in &clause.types {
                let tid = erase_jtype(self.cx.symbols(), ty);
                active_catches.push(ActiveCatch {
                    ty: tid,
                    handler: hb,
                });
            }
        }

        let pushed_catches = !active_catches.is_empty();
        if pushed_catches {
            self.ssa.push_try(active_catches);
        }
        self.lower_stmts(body, fuel)?;
        if pushed_catches {
            self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
        }

        // Normal exit from `try` body: run `finally` outside the finally catch-all handler!
        let body_falls = self.ssa.current_block().is_some();
        if body_falls {
            if finally_handler.is_some() {
                self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
            }
            if let Some(f_stmts) = finally {
                self.cleanup_stack.pop();
                self.lower_stmts(f_stmts, fuel)?;
                self.cleanup_stack.push(CleanupFrame::Finally {
                    stmts: f_stmts,
                    try_depth: outer_try_depth,
                });
            }
            if self.ssa.current_block().is_some() {
                self.ssa
                    .terminate_goto(join_b, None)
                    .map_err(ssa_to_unverified)?;
            }
            if let Some(fh) = finally_handler {
                self.ssa.push_try(vec![ActiveCatch {
                    ty: None,
                    handler: fh,
                }]);
            }
        }

        // Lower each catch clause (still covered by `finally_handler` if present!).
        let mut any_falls = body_falls;
        for (clause, hb) in catches.iter().zip(catch_blocks) {
            self.ssa.seal_block(hb, fuel).map_err(ssa_to_unverified)?;
            self.ssa.switch_to(hb);
            let exc_ty = if let [only] = clause.types.as_slice() {
                erase_jtype(self.cx.symbols(), only)
            } else {
                Some(self.cx.program.throwable_type())
            };
            let exc_hint = exc_ty.map_or(TypeHint::Ref, TypeHint::Exact);
            let exc_v = self
                .ssa
                .emit_exception(hb, exc_hint, exc_ty, None, fuel)
                .map_err(ssa_to_unverified)?;
            let pvk = self.var_of(clause.param);
            self.ssa.write_var_in(hb, pvk, exc_v);
            self.lower_stmts(&clause.body, fuel)?;
            if self.ssa.current_block().is_some() {
                if finally_handler.is_some() {
                    self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
                }
                if let Some(f_stmts) = finally {
                    self.cleanup_stack.pop();
                    self.lower_stmts(f_stmts, fuel)?;
                    self.cleanup_stack.push(CleanupFrame::Finally {
                        stmts: f_stmts,
                        try_depth: outer_try_depth,
                    });
                }
                if self.ssa.current_block().is_some() {
                    any_falls = true;
                    self.ssa
                        .terminate_goto(join_b, None)
                        .map_err(ssa_to_unverified)?;
                }
                if let Some(fh) = finally_handler {
                    self.ssa.push_try(vec![ActiveCatch {
                        ty: None,
                        handler: fh,
                    }]);
                }
            }
        }

        // Pop `finally` catch-all handler & frame, and lower `finally_handler` (catch-all + rethrow).
        if finally_handler.is_some() {
            self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
        }
        if finally.is_some() {
            self.cleanup_stack.pop();
        }
        if let (Some(fh), Some(f_stmts)) = (finally_handler, finally) {
            self.ssa.seal_block(fh, fuel).map_err(ssa_to_unverified)?;
            self.ssa.switch_to(fh);
            let throwable = self.cx.program.throwable_type();
            let exc_v = self
                .ssa
                .emit_exception(fh, TypeHint::Exact(throwable), Some(throwable), None, fuel)
                .map_err(ssa_to_unverified)?;
            self.lower_stmts(f_stmts, fuel)?;
            if self.ssa.current_block().is_some() {
                self.ssa
                    .terminate_throw(exc_v, None, fuel)
                    .map_err(ssa_to_unverified)?;
            }
        }

        self.ssa
            .seal_block(join_b, fuel)
            .map_err(ssa_to_unverified)?;
        if any_falls {
            self.ssa.switch_to(join_b);
        } else {
            self.ssa.set_unreachable();
        }
        Ok(())
    }

    fn lower_try_with_resources(
        &mut self,
        resources: &'a [TryResource],
        body: &'a [Stmt],
        catches: &'a [dexrs_ast::CatchClause],
        finally: Option<&'a [Stmt]>,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        // Outer catch/finally wraps the nested resources (`JLS §14.20.3`).
        if !catches.is_empty() || finally.is_some() {
            // Lower `try (resources) { body }` inside an outer `try { ... } catch ... finally ...`.
            let join_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            let finally_handler = if finally.is_some() {
                Some(self.ssa.new_block(fuel).map_err(ssa_to_unverified)?)
            } else {
                None
            };
            let outer_try_depth = self.ssa.try_depth();
            if let Some(f_stmts) = finally {
                self.cleanup_stack.push(CleanupFrame::Finally {
                    stmts: f_stmts,
                    try_depth: outer_try_depth,
                });
            }
            if let Some(fh) = finally_handler {
                self.ssa.push_try(vec![ActiveCatch {
                    ty: None,
                    handler: fh,
                }]);
            }
            let mut catch_blocks = Vec::with_capacity(catches.len());
            let mut active_catches = Vec::new();
            for clause in catches {
                let hb = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                catch_blocks.push(hb);
                for ty in &clause.types {
                    active_catches.push(ActiveCatch {
                        ty: erase_jtype(self.cx.symbols(), ty),
                        handler: hb,
                    });
                }
            }
            let pushed_catches = !active_catches.is_empty();
            if pushed_catches {
                self.ssa.push_try(active_catches);
            }
            self.lower_resources_nested(resources, body, fuel)?;
            if pushed_catches {
                self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
            }
            let mut any_falls = self.ssa.current_block().is_some();
            if any_falls {
                if finally_handler.is_some() {
                    self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
                }
                if let Some(f_stmts) = finally {
                    self.cleanup_stack.pop();
                    self.lower_stmts(f_stmts, fuel)?;
                    self.cleanup_stack.push(CleanupFrame::Finally {
                        stmts: f_stmts,
                        try_depth: outer_try_depth,
                    });
                }
                if self.ssa.current_block().is_some() {
                    self.ssa
                        .terminate_goto(join_b, None)
                        .map_err(ssa_to_unverified)?;
                }
                if let Some(fh) = finally_handler {
                    self.ssa.push_try(vec![ActiveCatch {
                        ty: None,
                        handler: fh,
                    }]);
                }
            }
            for (clause, hb) in catches.iter().zip(catch_blocks) {
                self.ssa.seal_block(hb, fuel).map_err(ssa_to_unverified)?;
                self.ssa.switch_to(hb);
                let exc_ty = if let [only] = clause.types.as_slice() {
                    erase_jtype(self.cx.symbols(), only)
                } else {
                    Some(self.cx.program.throwable_type())
                };
                let exc_v = self
                    .ssa
                    .emit_exception(
                        hb,
                        exc_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                        exc_ty,
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                self.ssa.write_var_in(hb, self.var_of(clause.param), exc_v);
                self.lower_stmts(&clause.body, fuel)?;
                if self.ssa.current_block().is_some() {
                    if finally_handler.is_some() {
                        self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
                    }
                    if let Some(f_stmts) = finally {
                        self.cleanup_stack.pop();
                        self.lower_stmts(f_stmts, fuel)?;
                        self.cleanup_stack.push(CleanupFrame::Finally {
                            stmts: f_stmts,
                            try_depth: outer_try_depth,
                        });
                    }
                    if self.ssa.current_block().is_some() {
                        any_falls = true;
                        self.ssa
                            .terminate_goto(join_b, None)
                            .map_err(ssa_to_unverified)?;
                    }
                    if let Some(fh) = finally_handler {
                        self.ssa.push_try(vec![ActiveCatch {
                            ty: None,
                            handler: fh,
                        }]);
                    }
                }
            }
            if finally_handler.is_some() {
                self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
            }
            if finally.is_some() {
                self.cleanup_stack.pop();
            }
            if let (Some(fh), Some(f_stmts)) = (finally_handler, finally) {
                self.ssa.seal_block(fh, fuel).map_err(ssa_to_unverified)?;
                self.ssa.switch_to(fh);
                let throwable = self.cx.program.throwable_type();
                let exc_v = self
                    .ssa
                    .emit_exception(fh, TypeHint::Exact(throwable), Some(throwable), None, fuel)
                    .map_err(ssa_to_unverified)?;
                self.lower_stmts(f_stmts, fuel)?;
                if self.ssa.current_block().is_some() {
                    self.ssa
                        .terminate_throw(exc_v, None, fuel)
                        .map_err(ssa_to_unverified)?;
                }
            }
            self.ssa
                .seal_block(join_b, fuel)
                .map_err(ssa_to_unverified)?;
            if any_falls {
                self.ssa.switch_to(join_b);
            } else {
                self.ssa.set_unreachable();
            }
            return Ok(());
        }
        self.lower_resources_nested(resources, body, fuel)
    }

    fn lower_resources_nested(
        &mut self,
        resources: &'a [TryResource],
        body: &'a [Stmt],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        self.with_depth(|this| this.lower_resources_nested_inner(resources, body, fuel))
    }

    fn lower_resources_nested_inner(
        &mut self,
        resources: &'a [TryResource],
        body: &'a [Stmt],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let Some((first, rest)) = resources.split_first() else {
            return self.lower_stmts(body, fuel);
        };
        let r_vk = self.var_of(first.local);
        let is_new = first
            .init
            .as_ref()
            .is_some_and(|e| matches!(e.kind, ExprKind::New { .. }));
        if let Some(init_e) = &first.init {
            let decl_ty = self
                .local_decl(first.local)
                .map_or_else(|| init_e.ty.clone(), |d| d.ty.clone());
            let v = lower_expr_to_type(self, init_e, &decl_ty, fuel)?;
            self.ssa.write_var(r_vk, v);
        }
        let r_ty = self
            .local_decl(first.local)
            .and_then(|d| erase_jtype(self.cx.symbols(), &d.ty));
        let (close_target, close_kind) = r_ty
            .and_then(|cls| {
                let p = self.cx.symbols().lookup_proto_desc("()V")?;
                let mid = self.cx.symbols().lookup_method(cls, "close", p)?;
                let is_iface = self
                    .cx
                    .program
                    .class(cls)
                    .is_some_and(|c| c.access.is_interface())
                    || self.cx.symbols().type_desc(cls) == "Ljava/lang/AutoCloseable;"
                    || self.cx.symbols().type_desc(cls) == "Ljava/io/Closeable;";
                Some((
                    InvokeTarget::Method(mid),
                    if is_iface {
                        InvokeKind::Interface
                    } else {
                        InvokeKind::Virtual
                    },
                ))
            })
            .or_else(|| {
                jdk_invoke_target(
                    self.cx,
                    &mut self.ssa,
                    "Ljava/lang/AutoCloseable;",
                    "close",
                    "()V",
                )
                .map(|t| (t, InvokeKind::Interface))
            })
            .ok_or_else(|| Unverified::NoLowering("AutoCloseable.close".into()))?;
        let add_suppressed = jdk_invoke_target(
            self.cx,
            &mut self.ssa,
            "Ljava/lang/Throwable;",
            "addSuppressed",
            "(Ljava/lang/Throwable;)V",
        )
        .ok_or_else(|| Unverified::NoLowering("Throwable.addSuppressed".into()))?;

        let throwable = self.cx.program.throwable_type();
        let outer_try_depth = self.ssa.try_depth();
        let catch_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        self.ssa.push_try(vec![ActiveCatch {
            ty: None,
            handler: catch_b,
        }]);
        self.cleanup_stack.push(CleanupFrame::Resource {
            var: r_vk,
            is_new,
            close_target,
            close_kind,
            try_depth: outer_try_depth,
        });
        self.lower_resources_nested(rest, body, fuel)?;
        self.cleanup_stack.pop();
        self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;

        // Normal close: `if (r != null) { r.close(); }` (without null check if `r = new ...`).
        let normal_end = self.ssa.current_block();
        let after_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        if normal_end.is_some() {
            let rv = self.ssa.read_var(r_vk, fuel).map_err(ssa_to_unverified)?;
            if is_new {
                self.ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind: close_kind,
                            target: close_target,
                            args: vec![rv],
                        },
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                self.ssa
                    .terminate_goto(after_b, None)
                    .map_err(ssa_to_unverified)?;
            } else {
                let close_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                self.ssa
                    .terminate_if(Cond::Ne, rv, None, close_b, after_b, None)
                    .map_err(ssa_to_unverified)?;
                self.ssa
                    .seal_block(close_b, fuel)
                    .map_err(ssa_to_unverified)?;
                self.ssa.switch_to(close_b);
                self.ssa
                    .emit(
                        DraftOp::Invoke {
                            dst: None,
                            kind: close_kind,
                            target: close_target,
                            args: vec![rv],
                        },
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                self.ssa
                    .terminate_goto(after_b, None)
                    .map_err(ssa_to_unverified)?;
            }
        }

        // Exception close: `catch (Throwable t) { if (r != null) try { r.close(); } catch (Throwable t2) { t.addSuppressed(t2); } throw t; }`
        self.ssa
            .seal_block(catch_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(catch_b);
        let prim_t = self
            .ssa
            .emit_exception(
                catch_b,
                TypeHint::Exact(throwable),
                Some(throwable),
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let rv = self.ssa.read_var(r_vk, fuel).map_err(ssa_to_unverified)?;
        let rethrow_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let close_try_b = if is_new {
            catch_b
        } else {
            let b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
            self.ssa
                .terminate_if(Cond::Ne, rv, None, b, rethrow_b, None)
                .map_err(ssa_to_unverified)?;
            self.ssa.seal_block(b, fuel).map_err(ssa_to_unverified)?;
            self.ssa.switch_to(b);
            b
        };
        let _ = close_try_b;
        let sup_catch_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        self.ssa.push_try(vec![ActiveCatch {
            ty: None,
            handler: sup_catch_b,
        }]);
        self.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: close_kind,
                    target: close_target,
                    args: vec![rv],
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;
        self.ssa
            .terminate_goto(rethrow_b, None)
            .map_err(ssa_to_unverified)?;

        self.ssa
            .seal_block(sup_catch_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(sup_catch_b);
        let sup_t = self
            .ssa
            .emit_exception(
                sup_catch_b,
                TypeHint::Exact(throwable),
                Some(throwable),
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        self.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Virtual,
                    target: add_suppressed,
                    args: vec![prim_t, sup_t],
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        self.ssa
            .terminate_goto(rethrow_b, None)
            .map_err(ssa_to_unverified)?;

        self.ssa
            .seal_block(rethrow_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(rethrow_b);
        self.ssa
            .terminate_throw(prim_t, None, fuel)
            .map_err(ssa_to_unverified)?;

        self.ssa
            .seal_block(after_b, fuel)
            .map_err(ssa_to_unverified)?;
        if normal_end.is_some() {
            self.ssa.switch_to(after_b);
        } else {
            self.ssa.set_unreachable();
        }
        Ok(())
    }

    fn lower_synchronized(
        &mut self,
        lock: &'a Expr,
        body: &'a [Stmt],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let lock_val = lower_expr(self, lock, true, fuel)?;
        let lock_ty = erase_jtype(self.cx.symbols(), &lock.ty);
        let lock_var = self
            .ssa
            .fresh_var(lock_ty.map_or(TypeHint::Ref, TypeHint::Exact), lock_ty);
        self.ssa.write_var(lock_var, lock_val);
        self.ssa
            .emit(DraftOp::MonitorEnter { obj: lock_val }, lock.prov, fuel)
            .map_err(ssa_to_unverified)?;

        let outer_try_depth = self.ssa.try_depth();
        let mon_handler = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        self.ssa.push_try(vec![ActiveCatch {
            ty: None,
            handler: mon_handler,
        }]);
        self.cleanup_stack.push(CleanupFrame::Monitor {
            lock_var,
            prov: lock.prov,
            try_depth: outer_try_depth,
        });

        self.lower_stmts(body, fuel)?;

        self.cleanup_stack.pop();
        self.ssa.pop_try(fuel).map_err(ssa_to_unverified)?;

        if self.ssa.current_block().is_some() {
            let lv = self
                .ssa
                .read_var(lock_var, fuel)
                .map_err(ssa_to_unverified)?;
            self.ssa
                .emit(DraftOp::MonitorExit { obj: lv }, lock.prov, fuel)
                .map_err(ssa_to_unverified)?;
        }
        let normal_cont = self.ssa.current_block();

        // Monitor catch-all handler: `e = exception; monitor-exit lock; throw e`.
        self.ssa
            .seal_block(mon_handler, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(mon_handler);
        let throwable = self.cx.program.throwable_type();
        let exc_v = self
            .ssa
            .emit_exception(
                mon_handler,
                TypeHint::Exact(throwable),
                Some(throwable),
                lock.prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let lv_h = self
            .ssa
            .read_var(lock_var, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa
            .emit(DraftOp::MonitorExit { obj: lv_h }, lock.prov, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa
            .terminate_throw(exc_v, lock.prov, fuel)
            .map_err(ssa_to_unverified)?;

        if let Some(nc) = normal_cont {
            self.ssa.switch_to(nc);
        } else {
            self.ssa.set_unreachable();
        }
        Ok(())
    }

    fn lower_ctor_call(
        &mut self,
        kind: CtorKind,
        outer: Option<&'a Expr>,
        ctor: Option<MethodId>,
        args: &'a [Expr],
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let this_v = self
            .this_val
            .ok_or_else(|| Unverified::NoLowering("CtorCall without this".into()))?;

        // 1. Emit dropped `CtorParams` stores (`this.this$0 = p0; this.val$x = p1;`) BEFORE `super(..)`
        //    (only for `super(..)` calls; `this(..)` delegates those parameters instead!).
        let pending_stores = std::mem::take(&mut self.pending_ctor_stores);
        if kind == CtorKind::Super {
            for (field, val) in &pending_stores {
                let ek = field_elem_kind(self.cx.symbols(), *field);
                self.ssa
                    .emit(
                        DraftOp::InstancePut {
                            kind: ek,
                            obj: this_v,
                            field: *field,
                            value: *val,
                        },
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
            }
        }

        // 2. Build arguments list: `this`, optional `outer` (or `this(..)` forwarded dropped params),
        //    optional enum `(name, ordinal)`, and explicit `args`.
        let mut call_args = vec![this_v];
        if let Some(o) = outer {
            let ov = lower_expr(self, o, true, fuel)?;
            call_args.push(ov);
        }
        if let Some((ename, eord)) = self.enum_ctor_params {
            call_args.push(ename);
            call_args.push(eord);
        }
        // Resolve target constructor method id.
        let target_ctor = ctor.or_else(|| {
            let cls_ty = match kind {
                CtorKind::This => self.class.ty,
                CtorKind::Super => self
                    .cx
                    .program
                    .superclass(self.class.ty)
                    .unwrap_or_else(|| self.cx.program.object_type()),
            };
            let mut descs: Vec<&str> = Vec::new();
            if self.enum_ctor_params.is_some() {
                descs.push("Ljava/lang/String;");
                descs.push("I");
            }
            for a in args {
                if let Some(t) = erase_jtype(self.cx.symbols(), &a.ty) {
                    descs.push(self.cx.symbols().type_desc(t));
                }
            }
            lookup_ctor(self.cx.symbols(), cls_ty, &descs)
        });

        let param_types: Vec<TypeId> = target_ctor
            .and_then(|mid| self.cx.symbols().get_method(mid))
            .and_then(|ms| self.cx.symbols().get_proto(ms.proto))
            .map(|pr| pr.params.to_vec())
            .unwrap_or_default();

        // If `this(..)` calls another constructor of the same class that has `CtorParams` folds,
        // weave in the forwarded dropped parameter values at their JVM parameter positions!
        // For an enum `super(name, ordinal)` call, `enums.rs` already supplied `(ename, eord)`
        // above while keeping the original `args` in the implicit `CtorCall` — do not duplicate
        // them! For an enum-constant anonymous body subclass (whose superclass is the enum itself),
        // `super(name, ordinal, extra...)` keeps the explicit arguments!
        let explicit_args: &[Expr] = if self.enum_ctor_params.is_some()
            && kind == CtorKind::Super
            && self.class.kind == JClassKind::Enum
        {
            &[]
        } else {
            args
        };
        let mut explicit_vals = Vec::with_capacity(explicit_args.len());
        for (i, a) in explicit_args.iter().enumerate() {
            let target_param_idx = call_args.len() - 1 + i;
            let val = if let Some(&pt) = param_types.get(target_param_idx) {
                super::expr::lower_expr_to_type_id(self, a, pt, fuel)?
            } else {
                lower_expr(self, a, true, fuel)?
            };
            explicit_vals.push(val);
        }

        if kind == CtorKind::This {
            if let Some(target_mid) = target_ctor {
                if let Some((dropped, stores)) = self.cx.ctor_folds.get(&target_mid) {
                    let total_jvm = param_types.len();
                    let mut exp_iter = explicit_vals.into_iter();
                    for jvm_i in 0..total_jvm {
                        if let Some(d_pos) = dropped.iter().position(|&d| d as usize == jvm_i) {
                            let target_field = stores.get(d_pos).copied();
                            if let Some((_, val)) = pending_stores
                                .iter()
                                .find(|(f, _)| Some(*f) == target_field)
                            {
                                call_args.push(*val);
                            } else if let Some(v) = exp_iter.next() {
                                call_args.push(v);
                            }
                        } else if let Some(v) = exp_iter.next() {
                            call_args.push(v);
                        }
                    }
                    call_args.extend(exp_iter);
                } else {
                    call_args.extend(explicit_vals);
                }
            } else {
                call_args.extend(explicit_vals);
            }
        } else {
            call_args.extend(explicit_vals);
        }

        if let Some(mid) = target_ctor {
            self.ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(mid),
                        args: call_args,
                    },
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
        }

        // 3. After `super(..)`, emit any folded instance field initialisers (`JavaFold::FieldInit`).
        if kind == CtorKind::Super {
            let inits = std::mem::take(&mut self.pending_field_inits);
            for fid in inits {
                if let Some((_, field_ast)) = self.cx.field_by_id.get(&fid) {
                    if let Some(init_e) = &field_ast.init {
                        let fty = self.cx.symbols().get_field(fid).map(|f| f.ty);
                        let val = if let Some(t) = fty {
                            super::expr::lower_expr_to_type_id(self, init_e, t, fuel)?
                        } else {
                            lower_expr(self, init_e, true, fuel)?
                        };
                        let ek = field_elem_kind(self.cx.symbols(), fid);
                        self.ssa
                            .emit(
                                DraftOp::InstancePut {
                                    kind: ek,
                                    obj: this_v,
                                    field: fid,
                                    value: val,
                                },
                                init_e.prov,
                                fuel,
                            )
                            .map_err(ssa_to_unverified)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn lower_return(
        &mut self,
        expr_opt: Option<&'a Expr>,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let ret_ty = self.ret_ty.clone();
        let ret_val = match expr_opt {
            Some(e) => {
                let is_suspend_tail = self.is_suspend
                    && matches!(&e.kind, ExprKind::KCall(kc) if kc.suspend)
                    && self.cleanup_stack.is_empty();
                let prev = self.in_tail_return;
                if is_suspend_tail {
                    self.in_tail_return = true;
                }
                let res = if !self.is_suspend
                    && self.cx.kotlin.is_none()
                    && e.ty.is_reference()
                    && matches!(
                        &ret_ty,
                        JType::Class { ty, args, .. }
                            if *ty == self.cx.program.object_type() && args.is_empty()
                    ) {
                    super::expr::lower_expr_no_erasure(self, e, fuel)
                } else {
                    lower_expr_to_type(self, e, &ret_ty, fuel)
                };
                self.in_tail_return = prev;
                Some(res?)
            }
            None => {
                // In a `suspend fun` returning `Unit`, the JVM return type is `Object` and
                // kotlinc returns `Unit.INSTANCE`.
                if self.is_suspend && ret_ty.is_void() {
                    if let Some(kp) = self.cx.kotlin {
                        if let Some(unit_ty) = kp
                            .runtime()
                            .types(dexrs_kotlin::RuntimeRole::Unit)
                            .first()
                            .copied()
                        {
                            Some(crate::kotlin::expr::emit_unit_instance(
                                self, kp, unit_ty, fuel,
                            )?)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        };
        // If we are inside an inlined `SynthMethodAst`, store into `inline_return` and goto its
        // continuation block!
        if let Some((ret_var, cont_b)) = self.inline_return {
            if let (Some(vk), Some(v)) = (ret_var, ret_val) {
                self.ssa.write_var(vk, v);
            }
            self.run_cleanups(0, fuel)?;
            if self.ssa.current_block().is_some() {
                self.ssa
                    .terminate_goto(cont_b, expr_opt.and_then(|e| e.prov))
                    .map_err(ssa_to_unverified)?;
            }
            return Ok(());
        }
        // Save return value in a temp before running finally / monitor cleanups!
        let saved_var = if let Some(v) = ret_val {
            if self.cleanup_stack.is_empty() {
                None
            } else {
                let hint = self.ssa.val_hint(v);
                let ty = self.ssa.val_type(v);
                let tmp = self.ssa.fresh_var(hint, ty);
                self.ssa.write_var(tmp, v);
                Some(tmp)
            }
        } else {
            None
        };
        if !self.cleanup_stack.is_empty() {
            self.run_cleanups(0, fuel)?;
        }
        if self.ssa.current_block().is_some() {
            let final_v = match (saved_var, ret_val) {
                (Some(tmp), _) => Some(self.ssa.read_var(tmp, fuel).map_err(ssa_to_unverified)?),
                (None, v) => v,
            };
            self.ssa
                .terminate_return(final_v, expr_opt.and_then(|e| e.prov))
                .map_err(ssa_to_unverified)?;
        }
        Ok(())
    }

    fn lower_assert(
        &mut self,
        cond: &'a Expr,
        message: Option<&'a Expr>,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        // javac expands `assert cond : msg;` to:
        //   if (!$assertionsDisabled && !cond) throw new AssertionError(msg);
        let assert_field = find_assertions_disabled_field(self.cx, self.class);
        let ok_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let check_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
        let fail_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;

        if let Some(af) = assert_field {
            let disabled = self
                .ssa
                .emit_val(
                    TypeHint::Prim(Prim::Boolean),
                    None,
                    cond.prov,
                    fuel,
                    |dst| DraftOp::StaticGet {
                        dst,
                        kind: ElemKind::Boolean,
                        field: dexrs_ir::FieldTarget::Field(af),
                    },
                )
                .map_err(ssa_to_unverified)?;
            self.ssa
                .terminate_if(Cond::Ne, disabled, None, ok_b, check_b, cond.prov)
                .map_err(ssa_to_unverified)?;
        } else {
            self.ssa
                .terminate_goto(check_b, cond.prov)
                .map_err(ssa_to_unverified)?;
        }
        self.ssa
            .seal_block(check_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(check_b);
        lower_cond(self, cond, ok_b, fail_b, fuel)?;

        self.ssa
            .seal_block(fail_b, fuel)
            .map_err(ssa_to_unverified)?;
        self.ssa.switch_to(fail_b);
        let err_ty = self
            .cx
            .symbols()
            .lookup_type("Ljava/lang/AssertionError;")
            .ok_or_else(|| Unverified::NoLowering("AssertionError".into()))?;
        let obj = self
            .ssa
            .emit_val(
                TypeHint::Exact(err_ty),
                Some(err_ty),
                cond.prov,
                fuel,
                |dst| DraftOp::NewInstance { dst, ty: err_ty },
            )
            .map_err(ssa_to_unverified)?;
        let (ctor_desc, ctor_args) = if let Some(msg) = message {
            let (desc, target_ty) = match &msg.ty {
                JType::Prim(Prim::Boolean) => ("(Z)V", JType::BOOLEAN),
                JType::Prim(Prim::Char) => ("(C)V", JType::CHAR),
                JType::Prim(Prim::Byte | Prim::Short | Prim::Int) => ("(I)V", JType::INT),
                JType::Prim(Prim::Long) => ("(J)V", JType::LONG),
                JType::Prim(Prim::Float) => ("(F)V", JType::FLOAT),
                JType::Prim(Prim::Double) => ("(D)V", JType::DOUBLE),
                _ => (
                    "(Ljava/lang/Object;)V",
                    JType::class(self.cx.program.object_type()),
                ),
            };
            let mv = lower_expr_to_type(self, msg, &target_ty, fuel)?;
            (desc, vec![obj, mv])
        } else {
            ("()V", vec![obj])
        };
        let ctor_target = jdk_invoke_target(
            self.cx,
            &mut self.ssa,
            "Ljava/lang/AssertionError;",
            "<init>",
            ctor_desc,
        )
        .ok_or_else(|| Unverified::NoLowering("AssertionError.<init>".into()))?;
        self.ssa
            .emit(
                DraftOp::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: ctor_target,
                    args: ctor_args,
                },
                cond.prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        self.ssa
            .terminate_throw(obj, cond.prov, fuel)
            .map_err(ssa_to_unverified)?;

        self.ssa.seal_block(ok_b, fuel).map_err(ssa_to_unverified)?;
        self.ssa.switch_to(ok_b);
        Ok(())
    }

    pub(crate) fn lower_break(
        &mut self,
        label: Option<LabelId>,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let target = match label {
            Some(l) => self
                .jump_stack
                .iter()
                .rev()
                .find(|t| t.label == Some(l))
                .cloned(),
            None => self
                .jump_stack
                .iter()
                .rev()
                .find(|t| t.is_loop_or_switch)
                .cloned(),
        }
        .ok_or_else(|| Unverified::NoLowering("break target".into()))?;
        self.run_cleanups(target.cleanup_depth, fuel)?;
        if self.ssa.current_block().is_some() {
            self.ssa
                .terminate_goto(target.break_target, None)
                .map_err(ssa_to_unverified)?;
        }
        Ok(())
    }

    pub(crate) fn lower_continue(
        &mut self,
        label: Option<LabelId>,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        let target = match label {
            Some(l) => self
                .jump_stack
                .iter()
                .rev()
                .find(|t| t.label == Some(l) && t.continue_target.is_some())
                .cloned(),
            None => self
                .jump_stack
                .iter()
                .rev()
                .find(|t| t.is_loop && t.continue_target.is_some())
                .cloned(),
        }
        .ok_or_else(|| Unverified::NoLowering("continue target".into()))?;
        let Some(cont_b) = target.continue_target else {
            return Err(Unverified::NoLowering("continue target".into()));
        };
        self.run_cleanups(target.cleanup_depth, fuel)?;
        if self.ssa.current_block().is_some() {
            self.ssa
                .terminate_goto(cont_b, None)
                .map_err(ssa_to_unverified)?;
        }
        Ok(())
    }

    fn lower_labeled(
        &mut self,
        label: LabelId,
        stmt: &'a Stmt,
        fuel: &mut Fuel,
    ) -> Result<(), Unverified> {
        // Attach label directly to loops so `continue label;` works!
        match stmt {
            Stmt::While { cond, body, .. } => self.lower_while(Some(label), cond, body, fuel),
            Stmt::DoWhile { body, cond, .. } => self.lower_do_while(Some(label), body, cond, fuel),
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => self.lower_for(Some(label), init, cond.as_ref(), update, body, fuel),
            Stmt::ForEach {
                var, iter, body, ..
            } => self.lower_for_each(Some(label), *var, iter, body, fuel),
            _ => {
                let exit_b = self.ssa.new_block(fuel).map_err(ssa_to_unverified)?;
                self.jump_stack.push(JumpTarget {
                    label: Some(label),
                    break_target: exit_b,
                    continue_target: None,
                    cleanup_depth: self.cleanup_stack.len(),
                    is_loop_or_switch: false,
                    is_loop: false,
                });
                self.lower_stmt(stmt, fuel)?;
                self.jump_stack.pop();
                if self.ssa.current_block().is_some() {
                    self.ssa
                        .terminate_goto(exit_b, None)
                        .map_err(ssa_to_unverified)?;
                }
                self.ssa
                    .seal_block(exit_b, fuel)
                    .map_err(ssa_to_unverified)?;
                self.ssa.switch_to(exit_b);
                Ok(())
            }
        }
    }
}

/// Lowers one regular Java [`MethodAst`] (constructor, static init, instance, or static method).
pub(crate) fn lower_method<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    if m.kind == MethodKind::StaticInit {
        return lower_clinit_from_class(cx, class, m, true, lambda_tasks, fuel);
    }

    let symbols = cx.symbols();
    let first_temp = m.body.locals.len() as u32 + 16;
    let mut ssa = SsaBuilder::new(m.id, first_temp);

    // Register local variable hints.
    for (i, decl) in m.body.locals.iter().enumerate() {
        let tid = erase_jtype(symbols, &decl.ty);
        let hint = type_hint_of_jtype(symbols, &decl.ty);
        ssa.set_var_hint(VarKey(i as u32), hint, tid);
    }

    // Add `this` parameter for instance methods / constructors.
    let this_val = if m.kind.is_static() {
        None
    } else {
        Some(ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)))
    };

    // Add JVM parameters, accounting for enum hidden `(String, int)` and inner/anon `CtorParams`.
    let proto_params: Vec<TypeId> = symbols
        .get_method(m.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map(|pr| pr.params.to_vec())
        .unwrap_or_default();

    let mut enum_ctor_params = None;
    let mut pending_ctor_stores: Vec<(FieldId, DraftVal)> = Vec::new();
    let entry = DraftBlock(0);

    let is_enum_or_const_subclass = class.kind == JClassKind::Enum
        || cx.program.superclass(class.ty).is_some_and(|st| {
            cx.class_by_ty
                .get(&st)
                .is_some_and(|sc| sc.kind == JClassKind::Enum)
                || cx
                    .program
                    .class_decl(st)
                    .is_some_and(|sd| sd.access.is_enum())
        });
    let has_enum_hidden_prefix = is_enum_or_const_subclass
        && m.kind == MethodKind::Constructor
        && m.params.len() + 2 == proto_params.len()
        && proto_params
            .first()
            .is_some_and(|&p0| symbols.type_desc(p0) == "Ljava/lang/String;")
        && proto_params
            .get(1)
            .is_some_and(|&p1| symbols.prim(p1) == Some(Prim::Int));

    if let Some(&(name, ordinal)) = cx.enum_ctors.get(&m.id) {
        // R8 moved or removed the name and ordinal: the kept `Enum(String, int)` call reads
        // them through its own arguments, whose variables the dropped parameters define.
        let passed = m.body.stmts.iter().find_map(|s| match s {
            Stmt::CtorCall { args, .. } => Some(args.as_slice()),
            _ => None,
        });
        let var = |k: usize| match passed.and_then(|a| a.get(k)).map(|e| &e.kind) {
            Some(ExprKind::Local(l)) => Some(*l),
            _ => None,
        };
        let mut ast_iter = m.params.iter();
        for (jvm_i, &pty) in proto_params.iter().enumerate() {
            let pv = ssa.add_param(type_hint_of_type_id(symbols, pty), Some(pty));
            let at = u32::try_from(jvm_i).ok();
            let local = if at.is_some() && at == name {
                var(0)
            } else if at.is_some() && at == ordinal {
                var(1)
            } else {
                ast_iter.next().map(|jp| jp.local)
            };
            if let Some(l) = local {
                ssa.write_var_in(entry, VarKey(l.0), pv);
            }
        }
    } else if has_enum_hidden_prefix {
        if let (Some(&p0), Some(&p1)) = (proto_params.first(), proto_params.get(1)) {
            let p_name = ssa.add_param(type_hint_of_type_id(symbols, p0), Some(p0));
            let p_ord = ssa.add_param(type_hint_of_type_id(symbols, p1), Some(p1));
            enum_ctor_params = Some((p_name, p_ord));
            for (i, jp) in m.params.iter().enumerate() {
                let pty = proto_params.get(i + 2).copied();
                let hint = pty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
                let pv = ssa.add_param(hint, pty);
                ssa.write_var_in(entry, VarKey(jp.local.0), pv);
            }
        }
    } else if let Some((dropped, stores)) = cx.ctor_folds.get(&m.id) {
        let mut ast_iter = m.params.iter();
        for (jvm_i, &pty) in proto_params.iter().enumerate() {
            let hint = type_hint_of_type_id(symbols, pty);
            let pv = ssa.add_param(hint, Some(pty));
            if let Some(d_pos) = dropped.iter().position(|&d| d as usize == jvm_i) {
                if let Some(&fid) = stores.get(d_pos) {
                    pending_ctor_stores.push((fid, pv));
                }
            } else if let Some(jp) = ast_iter.next() {
                ssa.write_var_in(entry, VarKey(jp.local.0), pv);
            }
        }
    } else {
        let mut narrowed_params: Vec<(LocalId, DraftVal, TypeId)> = Vec::new();
        let may_have_narrowed_params =
            m.kind != MethodKind::Constructor && (m.access.is_bridge() || !m.kind.is_static());
        for (i, jp) in m.params.iter().enumerate() {
            let pty = proto_params.get(i).copied().or_else(|| {
                m.body
                    .local(jp.local)
                    .and_then(|d| erase_jtype(symbols, &d.ty))
            });
            let hint = pty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            let pv = ssa.add_param(hint, pty);
            if may_have_narrowed_params {
                if let (Some(bp), Some(decl)) =
                    (proto_params.get(i).copied(), m.body.local(jp.local))
                {
                    if let Some(tp) = erase_jtype_in_method_scope(cx, class, m, &decl.ty) {
                        if tp != bp
                            && symbols.prim(tp).is_none()
                            && symbols.prim(bp).is_none()
                            && cx.program.is_subtype(tp, bp) == dexrs_model::Subtype::Yes
                        {
                            narrowed_params.push((jp.local, pv, tp));
                            continue;
                        }
                    }
                }
            }
            ssa.write_var_in(entry, VarKey(jp.local.0), pv);
        }
        // Emit implicit bridge entry `CheckCast` for parameters narrowed by `supertypes.rs`
        // (e.g. `compare(T, T)` printed for R8-merged `compare(Object, Object)`).
        for (local, pv, tp) in narrowed_params {
            let cast_v = ssa
                .emit_val(TypeHint::Exact(tp), Some(tp), None, fuel, |dst| {
                    DraftOp::CheckCast {
                        dst,
                        obj: pv,
                        ty: tp,
                    }
                })
                .map_err(ssa_to_unverified)?;
            ssa.write_var_in(entry, VarKey(local.0), cast_v);
        }
    }

    // Map captured locals (`LocalRole::Captured(outer_l)`) to synthetic capture fields on `class`.
    let captured_map = build_captured_map(cx, class, &m.body.locals);

    let pending_field_inits = cx.field_inits_for.get(&m.id).cloned().unwrap_or_default();

    let compact_record_stores = if m.compact && class.kind == JClassKind::Record {
        class
            .record_components
            .iter()
            .zip(&m.params)
            .map(|(comp, p)| (comp.field, VarKey(p.local.0)))
            .collect()
    } else {
        Vec::new()
    };

    let mut lowerer = MethodLowerer {
        cx,
        class,
        ret_ty: m.ret.clone(),
        locals: &m.body.locals,
        ssa,
        this_val,
        enum_ctor_params,
        pending_ctor_stores,
        pending_field_inits,
        compact_record_stores,
        cleanup_stack: Vec::new(),
        jump_stack: Vec::new(),
        lambda_tasks,
        captured_map,
        synth_local_vars: None,
        inline_return: None,
        depth: 0,
        is_suspend: false,
        is_composable: false,
        cont_val: None,
        compose_val: None,
        backing_field: None,
        backing_is_static: false,
        in_tail_return: false,
        builder_cont_val: None,
        local_delegates: BTreeMap::new(),
        non_null_locals: std::collections::BTreeSet::new(),
    };

    // Compact record constructor starts with implicit `super()` if not already in `stmts`.
    if m.compact
        && !m
            .body
            .stmts
            .iter()
            .any(|s| matches!(s, Stmt::CtorCall { .. }))
    {
        lowerer.lower_ctor_call(CtorKind::Super, None, None, &[], fuel)?;
    }

    // `ACC_DECLARED_SYNCHRONIZED` methods whose d8 bytecode wraps the method entry in an explicit
    // `monitor-enter(this)` / `monitor-enter(C.class)` (`dexrs-structure::finish::unwrap_method_lock`
    // strips that outer `synchronized (this)` / `synchronized (C.class)` block and sets
    // `ACC_DECLARED_SYNCHRONIZED`): wrap body lowering in a monitor region ONLY when `ref(m)`'s
    // entry starts with that method-lock `MonitorEnter` (never when only an inner `synchronized`
    // block exists!).
    if m.access.is_declared_synchronized() {
        let has_explicit_mon = (cx.reference)(m.id).is_some_and(|ref_ir| {
            entry_has_method_lock(&ref_ir, class.ty, this_val.is_some(), &m.body.stmts)
        });
        if has_explicit_mon {
            if let Some(lv) = lowerer.method_lock(fuel) {
                lowerer.lower_under_method_lock(
                    lv,
                    fuel,
                    |low, fuel| low.lower_stmts(&m.body.stmts, fuel),
                    |low, _| {
                        low.ssa
                            .terminate_return(None, None)
                            .map_err(ssa_to_unverified)
                    },
                )?;
                return lowerer.ssa.finish(fuel).map_err(ssa_to_unverified);
            }
        }
    }

    let stmts = cx.branched_calls.get(&m.id).unwrap_or(&m.body.stmts);
    lowerer.lower_stmts(stmts, fuel)?;

    // Compact record constructor appends `this.c = c;` for each component before returning.
    if lowerer.ssa.current_block().is_some() && !lowerer.compact_record_stores.is_empty() {
        let stores = std::mem::take(&mut lowerer.compact_record_stores);
        if let Some(tv) = lowerer.this_val {
            for (fid, vk) in stores {
                let pv = lowerer.ssa.read_var(vk, fuel).map_err(ssa_to_unverified)?;
                let ek = field_elem_kind(cx.symbols(), fid);
                lowerer
                    .ssa
                    .emit(
                        DraftOp::InstancePut {
                            kind: ek,
                            obj: tv,
                            field: fid,
                            value: pv,
                        },
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
            }
        }
    }

    // Implicit `return;` at end of void method / constructor.
    if lowerer.ssa.current_block().is_some() {
        lowerer
            .ssa
            .terminate_return(None, None)
            .map_err(ssa_to_unverified)?;
    }

    lowerer.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Lowers a Kotlin printed method (`docs/VERIFY.md` §2.2), adding any trailing JVM parameters
/// (`Continuation`, `Composer`, `$changed`, `$default`), emitting Kotlin entry checks/markers,
/// lowering the body, and handling `Unit` implicit returns.
pub(crate) fn lower_method_kotlin<'a>(
    cx: &'a JavaUnitCx<'a>,
    kp: &dexrs_kotlin::KotlinProgram,
    class: &'a ClassAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    if m.kind == MethodKind::StaticInit {
        return lower_clinit_from_class(cx, class, m, true, lambda_tasks, fuel);
    }

    let symbols = cx.symbols();
    let first_temp = m.body.locals.len() as u32 + 16;
    let mut ssa = SsaBuilder::new(m.id, first_temp);
    for (i, decl) in m.body.locals.iter().enumerate() {
        let tid = erase_jtype(symbols, &decl.ty);
        let hint = type_hint_of_jtype(symbols, &decl.ty);
        ssa.set_var_hint(VarKey(i as u32), hint, tid);
    }

    let this_val = if m.kind.is_static() {
        None
    } else {
        Some(ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty)))
    };

    let proto_params: Vec<TypeId> = symbols
        .get_method(m.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map(|pr| pr.params.to_vec())
        .unwrap_or_default();

    let entry = DraftBlock(0);
    let mut all_param_vals: Vec<DraftVal> = Vec::with_capacity(proto_params.len() + 1);
    if let Some(tv) = this_val {
        all_param_vals.push(tv);
    }

    // Bind `m.params` (and extension receiver if recorded in `m.kotlin`), then add any remaining
    // trailing JVM params (`Continuation`, `Composer`, `$changed`, `$default`).
    let mut enum_ctor_params = None;
    let is_enum_or_const_subclass = class.kind == JClassKind::Enum
        || class
            .kotlin
            .as_deref()
            .is_some_and(|kc| kc.kind == dexrs_ast::KClassKind::Enum)
        || cx.program.superclass(class.ty).is_some_and(|st| {
            cx.class_by_ty
                .get(&st)
                .is_some_and(|sc| sc.kind == JClassKind::Enum)
                || cx
                    .program
                    .class_decl(st)
                    .is_some_and(|sd| sd.access.is_enum())
        });
    let has_enum_hidden_prefix = is_enum_or_const_subclass
        && m.kind == MethodKind::Constructor
        && proto_params.len() >= 2
        && proto_params
            .first()
            .is_some_and(|&p0| symbols.type_desc(p0) == "Ljava/lang/String;")
        && proto_params
            .get(1)
            .is_some_and(|&p1| symbols.prim(p1) == Some(Prim::Int));

    let mut pending_ctor_stores: Vec<(FieldId, DraftVal)> = Vec::new();
    let mut bound_count = 0usize;
    if has_enum_hidden_prefix {
        if let (Some(&p0), Some(&p1)) = (proto_params.first(), proto_params.get(1)) {
            let p_name = ssa.add_param(type_hint_of_type_id(symbols, p0), Some(p0));
            let p_ord = ssa.add_param(type_hint_of_type_id(symbols, p1), Some(p1));
            all_param_vals.push(p_name);
            all_param_vals.push(p_ord);
            enum_ctor_params = Some((p_name, p_ord));
            bound_count = 2;
        }
        for (i, jp) in m.params.iter().enumerate() {
            let pty = proto_params.get(2 + i).copied();
            let hint = pty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            let pv = ssa.add_param(hint, pty);
            ssa.write_var_in(entry, VarKey(jp.local.0), pv);
            all_param_vals.push(pv);
            bound_count += 1;
        }
    } else if let Some((dropped, stores)) = cx.ctor_folds.get(&m.id) {
        let mut ast_iter = m.params.iter();
        for (jvm_i, &pty) in proto_params.iter().enumerate() {
            let hint = type_hint_of_type_id(symbols, pty);
            let pv = ssa.add_param(hint, Some(pty));
            all_param_vals.push(pv);
            if let Some(d_pos) = dropped.iter().position(|&d| d as usize == jvm_i) {
                if let Some(&fid) = stores.get(d_pos) {
                    pending_ctor_stores.push((fid, pv));
                }
            } else if let Some(jp) = ast_iter.next() {
                ssa.write_var_in(entry, VarKey(jp.local.0), pv);
            }
            bound_count += 1;
        }
    } else if let Some(kd) = m.kotlin.as_deref() {
        if let Some(rl) = kd.receiver_local {
            if let Some(&pty) = proto_params.get(bound_count) {
                let pv = ssa.add_param(type_hint_of_type_id(symbols, pty), Some(pty));
                ssa.write_var_in(entry, VarKey(rl.0), pv);
                all_param_vals.push(pv);
                bound_count += 1;
            }
        }
        // An override whose class names the type argument of a parameter erased to `Object`
        // (`object : FlowCollector<Foo> { override fun emit(value: Foo) }`): kotlinc's bridge
        // casts it on entry.
        let named_arg = |tp: TypeId| {
            kd.modifiers.flags.contains(dexrs_ast::KFlags::OVERRIDE)
                && class.kotlin.is_none()
                && class.interfaces.iter().any(|i| {
                    matches!(i, JType::Class { args, .. } if args.iter().any(|a| {
                        matches!(a, dexrs_ast::JTypeArg::Type(t)
                            if erase_jtype(symbols, t) == Some(tp))
                    }))
                })
        };
        let mut narrowed_params: Vec<(LocalId, DraftVal, TypeId)> = Vec::new();
        for kp_param in &kd.params {
            let pty = proto_params.get(bound_count).copied().or_else(|| {
                m.body
                    .local(kp_param.local)
                    .and_then(|d| erase_jtype(symbols, &d.ty))
            });
            let hint = pty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            let pv = ssa.add_param(hint, pty);
            all_param_vals.push(pv);
            bound_count += 1;
            let printed = erase_jtype(symbols, &kp_param.ty.ty)
                .filter(|&t| pty == Some(cx.program.object_type()) && pty != Some(t));
            match printed {
                Some(tp) if kp_param.ty.ty.is_reference() && named_arg(tp) => {
                    narrowed_params.push((kp_param.local, pv, tp));
                }
                _ => ssa.write_var_in(entry, VarKey(kp_param.local.0), pv),
            }
        }
        for (local, pv, tp) in narrowed_params {
            let cast_v = ssa
                .emit_val(TypeHint::Exact(tp), Some(tp), None, fuel, |dst| {
                    DraftOp::CheckCast {
                        dst,
                        obj: pv,
                        ty: tp,
                    }
                })
                .map_err(ssa_to_unverified)?;
            ssa.write_var_in(entry, VarKey(local.0), cast_v);
        }
    } else {
        let mut narrowed_params: Vec<(LocalId, DraftVal, TypeId)> = Vec::new();
        let may_have_narrowed_params = m.kind != MethodKind::Constructor && m.access.is_bridge();
        for (i, jp) in m.params.iter().enumerate() {
            let pty = proto_params.get(i).copied().or_else(|| {
                m.body
                    .local(jp.local)
                    .and_then(|d| erase_jtype(symbols, &d.ty))
            });
            let hint = pty.map_or(TypeHint::Unknown, |t| type_hint_of_type_id(symbols, t));
            let pv = ssa.add_param(hint, pty);
            if may_have_narrowed_params {
                if let (Some(bp), Some(decl)) =
                    (proto_params.get(i).copied(), m.body.local(jp.local))
                {
                    if let Some(tp) = erase_jtype_in_method_scope(cx, class, m, &decl.ty) {
                        let param_used = stmts_use_local(&m.body.stmts, jp.local, 0);
                        let skip_number_box = is_numeric_box_desc(symbols.type_desc(tp))
                            && stmts_cast_local_to_number(symbols, &m.body.stmts, jp.local, 0);
                        if param_used
                            && !skip_number_box
                            && tp != bp
                            && symbols.prim(tp).is_none()
                            && symbols.prim(bp).is_none()
                            && cx.program.is_subtype(tp, bp) == dexrs_model::Subtype::Yes
                        {
                            narrowed_params.push((jp.local, pv, tp));
                            all_param_vals.push(pv);
                            bound_count += 1;
                            continue;
                        }
                    }
                }
            }
            ssa.write_var_in(entry, VarKey(jp.local.0), pv);
            all_param_vals.push(pv);
            bound_count += 1;
        }
        // Emit implicit bridge entry `CheckCast` for parameters narrowed by `supertypes.rs`
        // (matching `lower_method` for Java bridges, e.g. `invoke(Object, Object)` narrowed to
        // `invoke(Foo, Bar)` after `generic casts` elides the redundant cast).
        for (local, pv, tp) in narrowed_params {
            let cast_v = ssa
                .emit_val(TypeHint::Exact(tp), Some(tp), None, fuel, |dst| {
                    DraftOp::CheckCast {
                        dst,
                        obj: pv,
                        ty: tp,
                    }
                })
                .map_err(ssa_to_unverified)?;
            ssa.write_var_in(entry, VarKey(local.0), cast_v);
        }
    }
    while let Some(&pty) = proto_params.get(bound_count) {
        let pv = ssa.add_param(type_hint_of_type_id(symbols, pty), Some(pty));
        all_param_vals.push(pv);
        bound_count += 1;
    }

    let captured_map = build_captured_map(cx, class, &m.body.locals);
    let pending_field_inits = cx.field_inits_for.get(&m.id).cloned().unwrap_or_default();

    let mut lowerer = MethodLowerer {
        cx,
        class,
        ret_ty: m.ret.clone(),
        locals: &m.body.locals,
        ssa,
        this_val,
        enum_ctor_params,
        pending_ctor_stores,
        pending_field_inits,
        compact_record_stores: Vec::new(),
        cleanup_stack: Vec::new(),
        jump_stack: Vec::new(),
        lambda_tasks,
        captured_map,
        synth_local_vars: None,
        inline_return: None,
        depth: 0,
        is_suspend: false,
        is_composable: false,
        cont_val: None,
        compose_val: None,
        backing_field: None,
        backing_is_static: false,
        in_tail_return: false,
        builder_cont_val: None,
        local_delegates: BTreeMap::new(),
        non_null_locals: std::collections::BTreeSet::new(),
    };

    let body = |low: &mut MethodLowerer<'a, '_>, fuel: &mut Fuel| {
        crate::kotlin::stmt::emit_kotlin_entry(low, kp, class, m, &all_param_vals, fuel)?;
        low.lower_stmts(&m.body.stmts, fuel)
    };
    let implicit_return = |low: &mut MethodLowerer<'a, '_>, fuel: &mut Fuel| {
        let jvm_ret = symbols
            .get_method(m.id)
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map(|pr| pr.ret);
        let unit_ty = kp
            .runtime()
            .types(dexrs_kotlin::RuntimeRole::Unit)
            .first()
            .copied();
        let needs_unit = (jvm_ret.is_some() && jvm_ret == unit_ty)
            || (low.is_suspend
                && m.kotlin
                    .as_deref()
                    .map_or_else(|| m.ret.is_void(), |kd| kd.ret.ty.is_void()));
        match unit_ty {
            Some(ut) if needs_unit => crate::kotlin::stmt::emit_unit_return(low, kp, ut, fuel),
            _ => low
                .ssa
                .terminate_return(None, None)
                .map_err(ssa_to_unverified),
        }
    };

    // d8 replaces the `ACC_SYNCHRONIZED` a printed `@Synchronized` compiles to by the monitor
    // instructions, so the parameter checks run under the lock.
    let prints_synchronized = m.kotlin.as_deref().map_or_else(
        || m.access.is_declared_synchronized(),
        |kd| {
            kd.modifiers
                .jvm
                .contains(&dexrs_ast::JvmAnnotation::Synchronized)
        },
    );
    let lock = if prints_synchronized {
        lowerer.method_lock(fuel)
    } else {
        None
    };
    if let Some(lock) = lock {
        lowerer.lower_under_method_lock(lock, fuel, body, implicit_return)?;
    } else {
        body(&mut lowerer, fuel)?;
        if lowerer.ssa.current_block().is_some() {
            implicit_return(&mut lowerer, fuel)?;
        }
    }

    lowerer.ssa.finish(fuel).map_err(ssa_to_unverified)
}

fn is_numeric_box_desc(desc: &str) -> bool {
    matches!(
        desc,
        "Ljava/lang/Byte;"
            | "Ljava/lang/Short;"
            | "Ljava/lang/Integer;"
            | "Ljava/lang/Long;"
            | "Ljava/lang/Float;"
            | "Ljava/lang/Double;"
    )
}

fn stmts_use_local(stmts: &[Stmt], local: LocalId, depth: u8) -> bool {
    if depth >= 8 {
        return true;
    }
    for s in stmts {
        let hit = match s {
            Stmt::Expr(e)
            | Stmt::Return(Some(e))
            | Stmt::Throw(e)
            | Stmt::Declare { init: Some(e), .. } => expr_uses_local(e, local, depth + 1),
            Stmt::Labeled { stmt, .. } => {
                stmts_use_local(std::slice::from_ref(stmt), local, depth + 1)
            }
            Stmt::If { cond, then, else_ } => {
                expr_uses_local(cond, local, depth + 1)
                    || stmts_use_local(then, local, depth + 1)
                    || stmts_use_local(else_, local, depth + 1)
            }
            Stmt::While { cond, body, .. } | Stmt::DoWhile { cond, body, .. } => {
                expr_uses_local(cond, local, depth + 1) || stmts_use_local(body, local, depth + 1)
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                stmts_use_local(body, local, depth + 1)
                    || catches
                        .iter()
                        .any(|c| stmts_use_local(&c.body, local, depth + 1))
                    || finally
                        .as_deref()
                        .is_some_and(|f| stmts_use_local(f, local, depth + 1))
            }
            Stmt::Return(None) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Comment(_) => false,
            _ => true,
        };
        if hit {
            return true;
        }
    }
    false
}

fn expr_uses_local(expr: &Expr, local: LocalId, depth: u8) -> bool {
    if depth >= 12 {
        return true;
    }
    match &expr.kind {
        ExprKind::Local(l) => *l == local,
        ExprKind::Lit(_) | ExprKind::This | ExprKind::ClassLit(_) => false,
        ExprKind::Cast { e, .. }
        | ExprKind::NotNull(e)
        | ExprKind::Unary { e, .. }
        | ExprKind::ArrayLength(e)
        | ExprKind::InstanceOf { e, .. } => expr_uses_local(e, local, depth + 1),
        ExprKind::Field { obj, .. } => obj
            .as_deref()
            .is_some_and(|o| expr_uses_local(o, local, depth + 1)),
        ExprKind::ArrayIndex { arr, idx } => {
            expr_uses_local(arr, local, depth + 1) || expr_uses_local(idx, local, depth + 1)
        }
        ExprKind::Call { recv, args, .. } => {
            recv.as_deref()
                .is_some_and(|r| expr_uses_local(r, local, depth + 1))
                || args.iter().any(|a| expr_uses_local(a, local, depth + 1))
        }
        ExprKind::KCall(kc) => {
            kc.recv
                .as_ref()
                .is_some_and(|r| expr_uses_local(r, local, depth + 1))
                || kc
                    .args
                    .iter()
                    .any(|a| expr_uses_local(&a.value, local, depth + 1))
        }
        ExprKind::New { args, .. } => args.iter().any(|a| expr_uses_local(a, local, depth + 1)),
        ExprKind::KNew(kn) => kn
            .args
            .iter()
            .any(|a| expr_uses_local(&a.value, local, depth + 1)),
        ExprKind::Assign { target, value, .. } => {
            expr_uses_local(target, local, depth + 1) || expr_uses_local(value, local, depth + 1)
        }
        ExprKind::Binary { l, r, .. } => {
            expr_uses_local(l, local, depth + 1) || expr_uses_local(r, local, depth + 1)
        }
        ExprKind::Cond { c, t, e } => {
            expr_uses_local(c, local, depth + 1)
                || expr_uses_local(t, local, depth + 1)
                || expr_uses_local(e, local, depth + 1)
        }
        _ => true,
    }
}

fn stmts_cast_local_to_number(
    symbols: &dexrs_model::Symbols,
    stmts: &[Stmt],
    local: LocalId,
    depth: u8,
) -> bool {
    if depth >= 8 {
        return false;
    }
    for s in stmts {
        let hit = match s {
            Stmt::Expr(e)
            | Stmt::Return(Some(e))
            | Stmt::Throw(e)
            | Stmt::Declare { init: Some(e), .. } => {
                expr_casts_local_to_number(symbols, e, local, depth + 1)
            }
            Stmt::Labeled { stmt, .. } => {
                stmts_cast_local_to_number(symbols, std::slice::from_ref(stmt), local, depth + 1)
            }
            Stmt::If { cond, then, else_ } => {
                expr_casts_local_to_number(symbols, cond, local, depth + 1)
                    || stmts_cast_local_to_number(symbols, then, local, depth + 1)
                    || stmts_cast_local_to_number(symbols, else_, local, depth + 1)
            }
            Stmt::While { cond, body, .. } | Stmt::DoWhile { cond, body, .. } => {
                expr_casts_local_to_number(symbols, cond, local, depth + 1)
                    || stmts_cast_local_to_number(symbols, body, local, depth + 1)
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                stmts_cast_local_to_number(symbols, body, local, depth + 1)
                    || catches
                        .iter()
                        .any(|c| stmts_cast_local_to_number(symbols, &c.body, local, depth + 1))
                    || finally
                        .as_deref()
                        .is_some_and(|f| stmts_cast_local_to_number(symbols, f, local, depth + 1))
            }
            _ => false,
        };
        if hit {
            return true;
        }
    }
    false
}

fn expr_casts_local_to_number(
    symbols: &dexrs_model::Symbols,
    expr: &Expr,
    local: LocalId,
    depth: u8,
) -> bool {
    if depth >= 12 {
        return false;
    }
    match &expr.kind {
        ExprKind::Cast { ty, e } => {
            if erase_jtype(symbols, ty)
                .is_some_and(|t| symbols.type_desc(t) == "Ljava/lang/Number;")
                && matches!(e.kind, ExprKind::Local(l) if l == local)
            {
                return true;
            }
            expr_casts_local_to_number(symbols, e, local, depth + 1)
        }
        ExprKind::Call { recv, args, .. } => {
            recv.as_deref()
                .is_some_and(|r| expr_casts_local_to_number(symbols, r, local, depth + 1))
                || args
                    .iter()
                    .any(|a| expr_casts_local_to_number(symbols, a, local, depth + 1))
        }
        ExprKind::KCall(kc) => {
            kc.recv
                .as_ref()
                .is_some_and(|r| expr_casts_local_to_number(symbols, r, local, depth + 1))
                || kc
                    .args
                    .iter()
                    .any(|a| expr_casts_local_to_number(symbols, &a.value, local, depth + 1))
        }
        ExprKind::NotNull(e) | ExprKind::Unary { e, .. } => {
            expr_casts_local_to_number(symbols, e, local, depth + 1)
        }
        ExprKind::New { args, .. } => args
            .iter()
            .any(|a| expr_casts_local_to_number(symbols, a, local, depth + 1)),
        ExprKind::KNew(kn) => kn
            .args
            .iter()
            .any(|a| expr_casts_local_to_number(symbols, &a.value, local, depth + 1)),
        ExprKind::Assign { target, value, .. } => {
            expr_casts_local_to_number(symbols, target, local, depth + 1)
                || expr_casts_local_to_number(symbols, value, local, depth + 1)
        }
        ExprKind::Binary { l, r, .. } => {
            expr_casts_local_to_number(symbols, l, local, depth + 1)
                || expr_casts_local_to_number(symbols, r, local, depth + 1)
        }
        ExprKind::Cond { c, t, e } => {
            expr_casts_local_to_number(symbols, c, local, depth + 1)
                || expr_casts_local_to_number(symbols, t, local, depth + 1)
                || expr_casts_local_to_number(symbols, e, local, depth + 1)
        }
        _ => false,
    }
}

/// Returns `true` iff `ref_ir`'s entry block begins (ignoring `Const`/`Phi` setup) with an
/// explicit `MonitorEnter` on `this` (instance method) or `Const(Class(class_ty))` (static
/// method) AND that lock was stripped from `stmts` (not already present as a printed outer
/// `Stmt::Synchronized` on the same lock).
fn entry_has_method_lock(
    ref_ir: &dexrs_ir::MethodIr,
    class_ty: TypeId,
    is_instance: bool,
    stmts: &[Stmt],
) -> bool {
    let Some(entry_blk) = ref_ir.block(ref_ir.entry) else {
        return false;
    };
    let this_p = is_instance
        .then(|| ref_ir.params.first().copied())
        .flatten();
    let is_method_lock_obj = |obj: dexrs_ir::ValueId| -> bool {
        if is_instance {
            this_p == Some(obj)
        } else {
            ref_ir.value(obj).is_some_and(|v| {
                if let dexrs_ir::Def::Inst(iid) = v.def {
                    ref_ir.inst(iid).is_some_and(|inst| {
                        matches!(
                            inst.op,
                            dexrs_ir::Op::Const {
                                value: ConstValue::Class(t),
                                ..
                            } if t == class_ty
                        )
                    })
                } else {
                    false
                }
            })
        }
    };
    let mut entry_mon_count = 0usize;
    let mut first_eff_is_method_lock = false;
    let mut seen_eff = false;
    for &iid in &entry_blk.insts {
        let Some(inst) = ref_ir.inst(iid) else {
            continue;
        };
        match inst.op {
            dexrs_ir::Op::Const { .. } | dexrs_ir::Op::Phi { .. } => {}
            dexrs_ir::Op::MonitorEnter { obj } => {
                if is_method_lock_obj(obj) {
                    entry_mon_count += 1;
                    if !seen_eff {
                        first_eff_is_method_lock = true;
                    }
                }
                seen_eff = true;
            }
            _ => {
                seen_eff = true;
            }
        }
    }
    if !first_eff_is_method_lock {
        return false;
    }
    // If the printed body itself starts with an explicit `synchronized (this)` /
    // `synchronized (C.class)`, only add an outer wrapper if `ref_ir` had a second nested lock.
    let printed_starts_with_same_lock = matches!(
        stmts.first(),
        Some(Stmt::Synchronized { lock, .. })
            if (is_instance && matches!(lock.kind, ExprKind::This))
                || (!is_instance && matches!(&lock.kind, ExprKind::ClassLit(t) if t.class_id() == Some(class_ty)))
    );
    !printed_starts_with_same_lock || entry_mon_count >= 2
}

/// Regenerates a hidden default constructor strictly from the printed class declaration (`super()`,
/// any folded `CtorParams` stores, any folded instance `FieldInit`s, and `return;`), without
/// reading hidden `m.body.stmts` (`docs/VERIFY.md` §5.2).
pub(crate) fn lower_default_ctor_from_decl<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    if m.kind != MethodKind::Constructor || !m.params.is_empty() {
        return Err(Unverified::NoLowering(
            "hidden: non-default constructor".into(),
        ));
    }
    let symbols = cx.symbols();
    let mut ssa = SsaBuilder::new(m.id, 16);
    let this_v = ssa.add_param(TypeHint::Exact(class.ty), Some(class.ty));
    let proto_params: Vec<TypeId> = symbols
        .get_method(m.id)
        .and_then(|ms| symbols.get_proto(ms.proto))
        .map(|pr| pr.params.to_vec())
        .unwrap_or_default();

    let mut enum_ctor_params = None;
    let mut pending_ctor_stores: Vec<(FieldId, DraftVal)> = Vec::new();
    let is_enum_or_sub = class.kind == JClassKind::Enum
        || cx.program.superclass(class.ty).is_some_and(|st| {
            cx.class_by_ty
                .get(&st)
                .is_some_and(|sc| sc.kind == JClassKind::Enum)
                || cx
                    .program
                    .class_decl(st)
                    .is_some_and(|sd| sd.access.is_enum())
        });
    if is_enum_or_sub
        && proto_params.len() == 2
        && proto_params
            .first()
            .is_some_and(|&p0| symbols.type_desc(p0) == "Ljava/lang/String;")
        && proto_params
            .get(1)
            .is_some_and(|&p1| symbols.prim(p1) == Some(Prim::Int))
    {
        if let (Some(&p0), Some(&p1)) = (proto_params.first(), proto_params.get(1)) {
            let p_name = ssa.add_param(type_hint_of_type_id(symbols, p0), Some(p0));
            let p_ord = ssa.add_param(type_hint_of_type_id(symbols, p1), Some(p1));
            enum_ctor_params = Some((p_name, p_ord));
        }
    } else if let Some((dropped, stores)) = cx.ctor_folds.get(&m.id) {
        if dropped.len() != proto_params.len() {
            return Err(Unverified::NoLowering(
                "hidden: default constructor arity mismatch".into(),
            ));
        }
        for (jvm_i, &pty) in proto_params.iter().enumerate() {
            let pv = ssa.add_param(type_hint_of_type_id(symbols, pty), Some(pty));
            if let Some(d_pos) = dropped.iter().position(|&d| d as usize == jvm_i) {
                if let Some(&fid) = stores.get(d_pos) {
                    pending_ctor_stores.push((fid, pv));
                }
            }
        }
    } else if !proto_params.is_empty() {
        return Err(Unverified::NoLowering(
            "hidden: default constructor unexpected params".into(),
        ));
    }

    let pending_field_inits = cx.field_inits_for.get(&m.id).cloned().unwrap_or_default();
    let mut lowerer = MethodLowerer {
        cx,
        class,
        ret_ty: JType::VOID,
        locals: &[],
        ssa,
        this_val: Some(this_v),
        enum_ctor_params,
        pending_ctor_stores,
        pending_field_inits,
        compact_record_stores: Vec::new(),
        cleanup_stack: Vec::new(),
        jump_stack: Vec::new(),
        lambda_tasks,
        captured_map: BTreeMap::new(),
        synth_local_vars: None,
        inline_return: None,
        depth: 0,
        is_suspend: false,
        is_composable: false,
        cont_val: None,
        compose_val: None,
        backing_field: None,
        backing_is_static: false,
        in_tail_return: false,
        builder_cont_val: None,
        local_delegates: BTreeMap::new(),
        non_null_locals: std::collections::BTreeSet::new(),
    };
    lowerer.lower_ctor_call(CtorKind::Super, None, None, &[], fuel)?;
    if lowerer.ssa.current_block().is_some() {
        lowerer
            .ssa
            .terminate_return(None, None)
            .map_err(ssa_to_unverified)?;
    }
    lowerer.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Lowers `<clinit>` by unfolding:
/// 1. Enum constants (`class.enum_constants_in_order()` + `$VALUES` array store)
/// 2. `$assertionsDisabled` static field init (if hidden)
/// 3. Folded static field initialisers (`JavaFold::FieldInit` in declaration order)
/// 4. Remaining `static { ... }` statements from `m.body.stmts` (ONLY when `include_body_stmts`
///    is `true`, i.e. for printed `<clinit>`; hidden regenerated `<clinit>` never reads hidden
///    `m.body.stmts`!)
pub(crate) fn lower_clinit_from_class<'a>(
    cx: &'a JavaUnitCx<'a>,
    class: &'a ClassAst,
    m: &'a MethodAst,
    include_body_stmts: bool,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let first_temp = m.body.locals.len() as u32 + 16;
    let mut ssa = SsaBuilder::new(m.id, first_temp);
    for (i, decl) in m.body.locals.iter().enumerate() {
        let tid = erase_jtype(symbols, &decl.ty);
        let hint = type_hint_of_jtype(symbols, &decl.ty);
        ssa.set_var_hint(VarKey(i as u32), hint, tid);
    }

    let mut lowerer = MethodLowerer {
        cx,
        class,
        ret_ty: JType::VOID,
        locals: &m.body.locals,
        ssa,
        this_val: None,
        enum_ctor_params: None,
        pending_ctor_stores: Vec::new(),
        pending_field_inits: Vec::new(),
        compact_record_stores: Vec::new(),
        cleanup_stack: Vec::new(),
        jump_stack: Vec::new(),
        lambda_tasks,
        captured_map: BTreeMap::new(),
        synth_local_vars: None,
        inline_return: None,
        depth: 0,
        is_suspend: false,
        is_composable: false,
        cont_val: None,
        compose_val: None,
        backing_field: None,
        backing_is_static: false,
        in_tail_return: false,
        builder_cont_val: None,
        local_delegates: BTreeMap::new(),
        non_null_locals: std::collections::BTreeSet::new(),
    };

    // 1. Enum constants + `$VALUES` array store (for ALL `enum` classes, including empty enums!).
    if class.kind == JClassKind::Enum {
        lower_enum_clinit_prefix(&mut lowerer, class, fuel)?;
    }

    let kept_array = cx.enum_arrays.get(&class.id).copied();

    // 2. Folded static field initialisers in declaration order (`field_inits_for`, plus any
    //    hidden `$assertionsDisabled` field with an initialiser).
    let folded_fields: Vec<FieldId> = cx.field_inits_for.get(&m.id).cloned().unwrap_or_default();
    for f in class.fields() {
        let is_folded = folded_fields.contains(&f.id);
        let is_assert = f
            .hidden
            .as_ref()
            .is_some_and(|h| matches!(h.why, HideKind::AssertionsDisabled));
        if !(is_folded || is_assert) {
            continue;
        }
        let Some(init_e) = &f.init else { continue };
        // The array of an enum's constants: the prefix stored it.
        if kept_array == Some(f.id) && calls_values(init_e) {
            continue;
        }
        let fty = symbols.get_field(f.id).map(|fs| fs.ty);
        let val = if let Some(t) = fty {
            super::expr::lower_expr_to_type_id(&mut lowerer, init_e, t, fuel)?
        } else {
            lower_expr(&mut lowerer, init_e, true, fuel)?
        };
        let ek = field_elem_kind(symbols, f.id);
        lowerer
            .ssa
            .emit(
                DraftOp::StaticPut {
                    kind: ek,
                    field: f.id,
                    value: val,
                },
                init_e.prov,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }

    // 3. Remaining statements in `<clinit>` body (only when `<clinit>` is printed!).
    if include_body_stmts {
        let stores_array = |s: &Stmt| match s {
            Stmt::Expr(Expr {
                kind: ExprKind::Assign { target, value, .. },
                ..
            }) => {
                matches!(target.kind, ExprKind::Field { obj: None, field } if Some(field) == kept_array)
                    && calls_values(value)
            }
            _ => false,
        };
        let stmts = match m.body.stmts.split_first() {
            Some((first, rest)) if stores_array(first) => rest,
            _ => &m.body.stmts,
        };
        lowerer.lower_stmts(stmts, fuel)?;
    }

    if lowerer.ssa.current_block().is_some() {
        lowerer
            .ssa
            .terminate_return(None, None)
            .map_err(ssa_to_unverified)?;
    }
    lowerer.ssa.finish(fuel).map_err(ssa_to_unverified)
}

/// Whether `e` calls the `values()` javac declares in an enum.
fn calls_values(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::SynthCall { name, args, recv: None, .. }
        if &**name == "values" && args.is_empty())
}

fn stmts_build_array(stmts: &[Stmt]) -> bool {
    let mut exprs: Vec<&Expr> = Vec::new();
    let mut stack: Vec<&[Stmt]> = vec![stmts];
    while let Some(list) = stack.pop() {
        for s in list {
            super::push_stmt_exprs(s, &mut exprs);
            for child in s.child_lists() {
                stack.push(child);
            }
        }
    }
    while let Some(e) = exprs.pop() {
        if matches!(
            e.kind,
            ExprKind::NewArray { .. } | ExprKind::ArrayLit { .. }
        ) {
            return true;
        }
        super::push_expr_children(e, &mut exprs);
    }
    false
}

/// Checks that the literal name and ordinal constructor `ctor`, or the one it delegates to,
/// passes to `Enum(String, int)` in place of its parameters are those of the constant `name`
/// at `ordinal`, which the printed constant has.
fn check_fixed_name_and_ordinal(
    cx: &JavaUnitCx<'_>,
    ctor: MethodId,
    name: &str,
    ordinal: usize,
) -> Result<(), Unverified> {
    let other = || Unverified::NoLowering("enum constructor of another constant".into());
    let mut at = ctor;
    for _ in 0..8 {
        let Some((_, m)) = cx.method_by_id.get(&at) else {
            return Ok(());
        };
        let call = m.body.stmts.iter().find_map(|s| match s {
            Stmt::CtorCall {
                kind, ctor, args, ..
            } => Some((*kind, *ctor, args)),
            _ => None,
        });
        match call {
            Some((CtorKind::This, Some(next), _)) => at = next,
            Some((CtorKind::Super, _, args)) if cx.enum_ctors.contains_key(&at) => {
                let mut passed = args.iter().map(|a| {
                    let mut a = a;
                    while let ExprKind::Cast { e, .. } = &a.kind {
                        a = e;
                    }
                    &a.kind
                });
                let named = match passed.next() {
                    Some(ExprKind::Lit(Literal::Str(n))) => n.to_string_lossy() == name,
                    Some(ExprKind::Local(_)) => true,
                    _ => false,
                };
                let at = match passed.next() {
                    Some(ExprKind::Lit(Literal::Int(n))) => i64::from(*n),
                    Some(ExprKind::Lit(Literal::Short(n))) => i64::from(*n),
                    Some(ExprKind::Lit(Literal::Byte(n))) => i64::from(*n),
                    Some(ExprKind::Lit(Literal::Char(n))) => i64::from(*n),
                    Some(ExprKind::Local(_)) => ordinal as i64,
                    _ => return Err(other()),
                };
                return if named && at == ordinal as i64 {
                    Ok(())
                } else {
                    Err(other())
                };
            }
            _ => return Ok(()),
        }
    }
    Err(other())
}

fn lower_enum_clinit_prefix<'a>(
    lowerer: &mut MethodLowerer<'a, '_>,
    class: &'a ClassAst,
    fuel: &mut Fuel,
) -> Result<(), Unverified> {
    let symbols = lowerer.cx.symbols();
    let folds = lowerer
        .cx
        .enum_folds
        .get(&class.id)
        .map_or(&[][..], Vec::as_slice);
    let str_ty = symbols.lookup_type("Ljava/lang/String;");
    let mut created_vals = Vec::new();
    for (ord, ec) in class.enum_constants_in_order().enumerate() {
        let field_opt = ec.field();
        let name_str: String = if let Some(fid) = field_opt {
            if let Some(aliases) = lowerer.cx.aliases {
                aliases.field_name(symbols, fid).to_owned()
            } else {
                symbols
                    .get_field(fid)
                    .and_then(|fs| symbols.get_string(fs.name))
                    .unwrap_or("")
                    .to_owned()
            }
        } else {
            ec.name().unwrap_or("").to_owned()
        };
        let ctor_opt = field_opt.and_then(|fid| {
            folds
                .iter()
                .find(|&&(f, _)| f == fid)
                .map(|&(_, ctor)| ctor)
        });
        let alloc_ty = ec
            .body()
            .and_then(|cid| lowerer.cx.class_by_id.get(&cid))
            .map_or(class.ty, |c| c.ty);
        let obj = lowerer
            .ssa
            .emit_val(
                TypeHint::Exact(alloc_ty),
                Some(alloc_ty),
                None,
                fuel,
                |dst| DraftOp::NewInstance { dst, ty: alloc_ty },
            )
            .map_err(ssa_to_unverified)?;

        let name_units: Vec<u16> = name_str.encode_utf16().collect();
        let tid = lowerer.ssa.add_text(&name_units);
        let name_v = lowerer
            .ssa
            .emit_const(
                ConstValue::Text(tid),
                str_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                str_ty,
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
        let ord_v = lowerer
            .ssa
            .emit_const(
                ConstValue::I32(ord as i32),
                TypeHint::Prim(Prim::Int),
                None,
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;

        let mut call_args = vec![obj];
        let ctor_params: Vec<TypeId> = ctor_opt
            .and_then(|mid| symbols.get_method(mid))
            .and_then(|ms| symbols.get_proto(ms.proto))
            .map(|pr| pr.params.to_vec())
            .unwrap_or_default();
        // The name and ordinal go where the constructor takes them (`JavaFold::EnumCtor`).
        let (name_at, ord_at) = ctor_opt
            .and_then(|mid| lowerer.cx.enum_ctors.get(&mid))
            .copied()
            .unwrap_or((Some(0), Some(1)));
        if let Some(mid) = ctor_opt {
            check_fixed_name_and_ordinal(lowerer.cx, mid, &name_str, ord)?;
        }
        let implicit = |i: usize| match u32::try_from(i).ok() {
            at @ Some(_) if at == name_at => Some(name_v),
            at @ Some(_) if at == ord_at => Some(ord_v),
            _ => None,
        };
        for a in ec.args() {
            while let Some(v) = implicit(call_args.len() - 1) {
                call_args.push(v);
            }
            let v = if let Some(&pt) = ctor_params.get(call_args.len() - 1) {
                super::expr::lower_expr_to_type_id(lowerer, a, pt, fuel)?
            } else {
                lower_expr(lowerer, a, true, fuel)?
            };
            call_args.push(v);
        }
        while let Some(v) = implicit(call_args.len() - 1) {
            call_args.push(v);
        }
        let is_callable = |mid: MethodId| -> bool {
            alloc_ty == class.ty
                || lowerer
                    .cx
                    .program
                    .method_def(mid)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_none_or(|md| !md.access.is_private())
        };
        let target_ctor = ctor_opt
            .filter(|&mid| {
                symbols.get_method(mid).map(|ms| ms.class) == Some(alloc_ty) && is_callable(mid)
            })
            .or_else(|| {
                let want = 2 + ec.args().len();
                // When `alloc_ty` is an anonymous enum-constant subclass (`alloc_ty != class.ty`),
                // `class`'s `<clinit>` cannot invoke a `private` constructor on `alloc_ty` directly:
                // javac emits a package-private synthetic `AccessConstructor` with an extra trailing
                // marker token parameter (e.g. `Enums-IA`), and R8 may fold all args into `()V`.
                let mut descs = vec!["Ljava/lang/String;", "I"];
                for a in ec.args() {
                    if let Some(t) = erase_jtype(symbols, &a.ty) {
                        descs.push(symbols.type_desc(t));
                    }
                }
                lookup_ctor(symbols, alloc_ty, &descs)
                    .filter(|&mid| is_callable(mid))
                    .or_else(|| {
                        lowerer.cx.program.class(alloc_ty).and_then(|cd| {
                            let find_arity = |arity: usize, check_last_ref: bool| {
                                cd.methods.iter().find_map(|md| {
                                    if !is_callable(md.id) {
                                        return None;
                                    }
                                    let ms = symbols.get_method(md.id)?;
                                    if symbols.get_string(ms.name) != Some("<init>") {
                                        return None;
                                    }
                                    let pr = symbols.get_proto(ms.proto)?;
                                    if pr.params.len() != arity {
                                        return None;
                                    }
                                    if check_last_ref
                                        && pr
                                            .params
                                            .last()
                                            .is_none_or(|&t| symbols.prim(t).is_some())
                                    {
                                        return None;
                                    }
                                    Some(md.id)
                                })
                            };
                            find_arity(want, false)
                                .or_else(|| find_arity(want + 1, true))
                                .or_else(|| find_arity(0, false))
                        })
                    })
            });
        if let Some(mid) = target_ctor {
            let full_params = symbols
                .get_method(mid)
                .and_then(|ms| symbols.get_proto(ms.proto))
                .map(|pr| pr.params.to_vec())
                .unwrap_or_default();
            if full_params.is_empty() {
                // R8 folded `(name, ord, args...)` into a 0-arg subclass constructor `()V`.
                call_args.truncate(1);
            } else if full_params.len() == 2 + ec.args().len() + 1
                && call_args.len() == 1 + 2 + ec.args().len()
                && full_params
                    .last()
                    .is_some_and(|&t| symbols.prim(t).is_none())
            {
                let null_v = lowerer
                    .ssa
                    .emit_const(ConstValue::I32(0), TypeHint::Null, None, None, fuel)
                    .map_err(ssa_to_unverified)?;
                call_args.push(null_v);
            }
            lowerer
                .ssa
                .emit(
                    DraftOp::Invoke {
                        dst: None,
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(mid),
                        args: call_args,
                    },
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
        }
        if let Some(fid) = field_opt {
            lowerer
                .ssa
                .emit(
                    DraftOp::StaticPut {
                        kind: ElemKind::Object,
                        field: fid,
                        value: obj,
                    },
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
        }
        created_vals.push((field_opt, obj));
    }

    // Store `$VALUES` array (either via `$values()` hidden method or direct array creation).
    let arr_ty = symbols.array_of(class.ty);
    let kept = lowerer.cx.enum_arrays.get(&class.id);
    let values_field = class.fields().find(|f| {
        (kept == Some(&f.id)
            || f.hidden
                .as_ref()
                .is_some_and(|h| matches!(h.why, HideKind::EnumSupport)))
            && symbols
                .get_field(f.id)
                .is_some_and(|fs| Some(fs.ty) == arr_ty)
    });
    if let Some(vf) = values_field {
        // Check if `$values()` static helper exists (javac 17 / kotlinc generates `$values()`,
        // which R8 may rename to e.g. `a()`). Distinguish it from `values()` (which clones
        // `$VALUES`) by checking for `$values` or an AST body containing `NewArray`/`ArrayInit`.
        let is_values_helper_candidate = |hm: &&MethodAst| -> bool {
            hm.hidden
                .as_ref()
                .is_some_and(|h| matches!(h.why, HideKind::EnumSupport))
                && hm.kind == MethodKind::Static
                && hm.params.is_empty()
                && symbols
                    .get_method(hm.id)
                    .and_then(|ms| symbols.get_proto(ms.proto))
                    .is_some_and(|pr| Some(pr.ret) == arr_ty)
        };
        let values_helper = class
            .methods()
            .find(|hm| {
                is_values_helper_candidate(hm)
                    && symbols
                        .get_method(hm.id)
                        .and_then(|ms| symbols.get_string(ms.name))
                        == Some("$values")
            })
            .or_else(|| {
                class.methods().find(|hm| {
                    is_values_helper_candidate(hm)
                        && symbols
                            .get_method(hm.id)
                            .and_then(|ms| symbols.get_string(ms.name))
                            != Some("values")
                        && stmts_build_array(&hm.body.stmts)
                })
            });
        let arr_val = if let Some(vh) = values_helper {
            lowerer
                .ssa
                .emit_val(
                    arr_ty.map_or(TypeHint::Ref, TypeHint::Exact),
                    arr_ty,
                    None,
                    fuel,
                    |dst| DraftOp::Invoke {
                        dst: Some(dst),
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(vh.id),
                        args: Vec::new(),
                    },
                )
                .map_err(ssa_to_unverified)?
        } else if let Some(at) = arr_ty {
            let len_v = lowerer
                .ssa
                .emit_const(
                    ConstValue::I32(created_vals.len() as i32),
                    TypeHint::Prim(Prim::Int),
                    None,
                    None,
                    fuel,
                )
                .map_err(ssa_to_unverified)?;
            let arr = lowerer
                .ssa
                .emit_val(TypeHint::Exact(at), Some(at), None, fuel, |dst| {
                    DraftOp::NewArray {
                        dst,
                        ty: at,
                        len: len_v,
                    }
                })
                .map_err(ssa_to_unverified)?;
            for (idx, (f_opt, obj)) in created_vals.iter().enumerate() {
                let elem_v = if let Some(fid) = f_opt {
                    // Check if R8/javac re-reads the field or uses the local; actually `StaticGet`
                    // vs `obj`: in R8 `new E[n]; a[0] = e0`, in javac `$values()` reads `StaticGet`.
                    let _ = fid;
                    *obj
                } else {
                    *obj
                };
                let idx_v = lowerer
                    .ssa
                    .emit_const(
                        ConstValue::I32(idx as i32),
                        TypeHint::Prim(Prim::Int),
                        None,
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
                lowerer
                    .ssa
                    .emit(
                        DraftOp::ArrayPut {
                            kind: ElemKind::Object,
                            array: arr,
                            index: idx_v,
                            value: elem_v,
                        },
                        None,
                        fuel,
                    )
                    .map_err(ssa_to_unverified)?;
            }
            arr
        } else {
            return Ok(());
        };
        lowerer
            .ssa
            .emit(
                DraftOp::StaticPut {
                    kind: ElemKind::Object,
                    field: vf.id,
                    value: arr_val,
                },
                None,
                fuel,
            )
            .map_err(ssa_to_unverified)?;
    }
    Ok(())
}

/// Lowers an inlined Java lambda body back into its implementation method (`docs/VERIFY.md` §2.1).
pub(crate) fn lower_lambda_impl<'a>(
    cx: &'a JavaUnitCx<'a>,
    task: &PendingLambda<'a>,
    lambda_tasks: &mut Vec<PendingLambda<'a>>,
    fuel: &mut Fuel,
) -> Result<LoweredMethod, Unverified> {
    let symbols = cx.symbols();
    let msym = symbols
        .get_method(task.impl_method)
        .ok_or_else(|| Unverified::NoLowering("lambda impl method".into()))?;
    let proto = symbols
        .get_proto(msym.proto)
        .ok_or_else(|| Unverified::NoLowering("lambda impl proto".into()))?;
    let is_static = cx
        .program
        .method_def(task.impl_method)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| d.access.is_static());

    let first_temp = task.enclosing_locals.len() as u32 + 16;
    let mut ssa = SsaBuilder::new(task.impl_method, first_temp);
    for (i, decl) in task.enclosing_locals.iter().enumerate() {
        let tid = erase_jtype(symbols, &decl.ty);
        let hint = type_hint_of_jtype(symbols, &decl.ty);
        ssa.set_var_hint(VarKey(i as u32), hint, tid);
    }

    let n_cap = task.captured_locals.len();
    let is_d8_sam = !is_static && msym.class != task.enclosing_class.ty;
    let static_captures_this = is_static
        && proto.params.len() == 1 + n_cap + task.params.len()
        && proto.params.first().copied() == Some(task.enclosing_class.ty);
    let mut this_val = if is_static {
        None
    } else {
        Some(ssa.add_param(TypeHint::Exact(msym.class), Some(msym.class)))
    };

    let entry = DraftBlock(0);
    let mut captured_map: BTreeMap<LocalId, FieldId> = BTreeMap::new();
    if is_d8_sam {
        // Synthetic d8 lambda class SAM method: `proto.params` are the lambda's own `params`,
        // and captured locals live in the synthetic class's instance fields on `this`.
        for (i, &pty) in proto.params.iter().enumerate() {
            let hint = type_hint_of_type_id(symbols, pty);
            let pv = ssa.add_param(hint, Some(pty));
            if let Some(&lp) = task.params.get(i) {
                ssa.write_var_in(entry, VarKey(lp.0), pv);
            }
        }
        if let Some(cls_def) = cx
            .program
            .class_id(msym.class)
            .map(|id| cx.program.class_by_id(id))
        {
            let inst_fields: Vec<FieldId> = cls_def
                .fields
                .iter()
                .filter(|f| !f.access.is_static())
                .map(|f| f.id)
                .collect();
            let skip = usize::from(inst_fields.len() == task.captured_locals.len() + 1);
            for (&cap_l, &fid) in task
                .captured_locals
                .iter()
                .zip(inst_fields.iter().skip(skip))
            {
                captured_map.insert(cap_l, fid);
            }
        }
    } else {
        // Leading parameters are optional captured `this` (for static d8 synthetic methods),
        // then captured locals, followed by the lambda's own `params`.
        let this_offset = usize::from(static_captures_this);
        for (i, &pty) in proto.params.iter().enumerate() {
            let hint = type_hint_of_type_id(symbols, pty);
            let pv = ssa.add_param(hint, Some(pty));
            if static_captures_this && i == 0 {
                this_val = Some(pv);
            } else if i < this_offset + n_cap {
                if let Some(&cap_l) = task.captured_locals.get(i - this_offset) {
                    ssa.write_var_in(entry, VarKey(cap_l.0), pv);
                }
            } else if let Some(&lp) = task.params.get(i - this_offset - n_cap) {
                ssa.write_var_in(entry, VarKey(lp.0), pv);
            }
        }
    }

    let ret_ty = match symbols.prim(proto.ret) {
        Some(p) => JType::Prim(p),
        None => JType::class(proto.ret),
    };

    let mut lowerer = MethodLowerer {
        cx,
        class: task.enclosing_class,
        ret_ty: ret_ty.clone(),
        locals: task.enclosing_locals,
        ssa,
        this_val,
        enum_ctor_params: None,
        pending_ctor_stores: Vec::new(),
        pending_field_inits: Vec::new(),
        compact_record_stores: Vec::new(),
        cleanup_stack: Vec::new(),
        jump_stack: Vec::new(),
        lambda_tasks,
        captured_map,
        synth_local_vars: None,
        inline_return: None,
        depth: 0,
        is_suspend: false,
        is_composable: false,
        cont_val: None,
        compose_val: None,
        backing_field: None,
        backing_is_static: false,
        in_tail_return: false,
        builder_cont_val: None,
        local_delegates: BTreeMap::new(),
        non_null_locals: std::collections::BTreeSet::new(),
    };

    match task.body {
        LambdaBody::Expr(e) => {
            if ret_ty.is_void() {
                let _ = lower_expr(&mut lowerer, e, false, fuel)?;
                if lowerer.ssa.current_block().is_some() {
                    lowerer
                        .ssa
                        .terminate_return(None, e.prov)
                        .map_err(ssa_to_unverified)?;
                }
            } else {
                let v = lower_expr_to_type(&mut lowerer, e, &ret_ty, fuel)?;
                if lowerer.ssa.current_block().is_some() {
                    lowerer
                        .ssa
                        .terminate_return(Some(v), e.prov)
                        .map_err(ssa_to_unverified)?;
                }
            }
        }
        LambdaBody::Block(stmts) => {
            lowerer.lower_stmts(stmts, fuel)?;
            if lowerer.ssa.current_block().is_some() {
                lowerer
                    .ssa
                    .terminate_return(None, None)
                    .map_err(ssa_to_unverified)?;
            }
        }
    }

    lowerer.ssa.finish(fuel).map_err(ssa_to_unverified)
}

fn build_captured_map(
    cx: &JavaUnitCx<'_>,
    class: &ClassAst,
    locals: &[LocalDecl],
) -> BTreeMap<LocalId, FieldId> {
    let mut map = BTreeMap::new();
    // Collect synthetic capture fields (hidden `InnerClassField` excluding `outer_field`).
    let outer_fid = cx.outer_field.get(&class.id).map(|&(f, _)| f);
    let cap_fields: Vec<FieldId> = class
        .fields()
        .filter(|f| {
            Some(f.id) != outer_fid
                && f.hidden
                    .as_ref()
                    .is_some_and(|h| matches!(h.why, HideKind::InnerClassField))
        })
        .map(|f| f.id)
        .collect();
    // Match `LocalRole::Captured(_)` locals by type/order (or name hint when available).
    let mut used = vec![false; cap_fields.len()];
    for (i, decl) in locals.iter().enumerate() {
        if !matches!(decl.role, LocalRole::Captured(_)) {
            continue;
        }
        let lty = erase_jtype(cx.symbols(), &decl.ty);
        let field_ty = |fid: FieldId| cx.symbols().get_field(fid).map(|fs| fs.ty);
        let find = |fits: &dyn Fn(TypeId) -> bool| {
            cap_fields.iter().enumerate().find(|&(idx, &fid)| {
                !used.get(idx).copied().unwrap_or(true) && field_ty(fid).is_some_and(fits)
            })
        };
        // The variable prints with its own type, which may be a subclass of the field's.
        let below =
            |ty| lty.is_some_and(|l| cx.program.is_subtype(l, ty) == dexrs_model::Subtype::Yes);
        if let Some((pos, &fid)) = find(&|ty| Some(ty) == lty).or_else(|| find(&below)) {
            if let Some(u) = used.get_mut(pos) {
                *u = true;
            }
            map.insert(LocalId(i as u32), fid);
        }
    }
    map
}

/// Returns `true` iff `clause` is legalise's undeclarable checked-exception rethrow wrapper:
/// `catch (E1 | E2 e) { throw dexrs$sneaky(e); }` (allowing at most a widening cast to
/// `java.lang.Throwable` or `java.lang.Object`, never narrowing casts or receiver calls).
fn is_sneaky_rethrow_catch(symbols: &Symbols, clause: &dexrs_ast::CatchClause) -> bool {
    let [Stmt::Throw(expr)] = clause.body.as_slice() else {
        return false;
    };
    let ExprKind::SynthCall {
        name, recv, args, ..
    } = &expr.kind
    else {
        return false;
    };
    if recv.is_some() || &**name != "dexrs$sneaky" {
        return false;
    }
    let [first] = args.as_slice() else {
        return false;
    };
    let target = match &first.kind {
        ExprKind::Cast {
            ty: JType::Class { ty: tid, .. },
            e,
        } if matches!(
            symbols.type_desc(*tid),
            "Ljava/lang/Throwable;" | "Ljava/lang/Object;"
        ) =>
        {
            e.as_ref()
        }
        _ => first,
    };
    matches!(target.kind, ExprKind::Local(id) if id == clause.param)
}

/// Erases `ty` resolving `TypeVar` bounds from `class`, `m`, and `cx`, and `Wildcard` upper
/// bounds, bounded to depth 16 to avoid stack overflow on cyclic signatures.
fn erase_jtype_in_method_scope(
    cx: &JavaUnitCx<'_>,
    class: &ClassAst,
    m: &MethodAst,
    ty: &JType,
) -> Option<TypeId> {
    fn go(
        cx: &JavaUnitCx<'_>,
        class: &ClassAst,
        m: &MethodAst,
        ty: &JType,
        depth: u8,
    ) -> Option<TypeId> {
        if depth >= 16 {
            return Some(cx.program.object_type());
        }
        match ty {
            JType::TypeVar { owner, index, .. } => {
                let bound = match *owner {
                    dexrs_ast::JTypeVarOwner::Class(cls_ty) => {
                        if cls_ty == class.ty {
                            class
                                .type_params
                                .get(usize::from(*index))
                                .and_then(|tp| tp.bounds.first())
                        } else {
                            cx.class_by_ty
                                .get(&cls_ty)
                                .and_then(|c| c.type_params.get(usize::from(*index)))
                                .and_then(|tp| tp.bounds.first())
                        }
                    }
                    dexrs_ast::JTypeVarOwner::Method(mid) => {
                        if mid == m.id {
                            m.type_params
                                .get(usize::from(*index))
                                .and_then(|tp| tp.bounds.first())
                        } else {
                            cx.method_by_id
                                .get(&mid)
                                .and_then(|(_, om)| om.type_params.get(usize::from(*index)))
                                .and_then(|tp| tp.bounds.first())
                        }
                    }
                    dexrs_ast::JTypeVarOwner::Synth => None,
                };
                match bound {
                    Some(b) => go(cx, class, m, b, depth + 1),
                    None => Some(cx.program.object_type()),
                }
            }
            JType::Wildcard(arg) => match &**arg {
                dexrs_ast::JTypeArg::Extends(b) | dexrs_ast::JTypeArg::Type(b) => {
                    go(cx, class, m, b, depth + 1)
                }
                dexrs_ast::JTypeArg::Any | dexrs_ast::JTypeArg::Super(_) => {
                    Some(cx.program.object_type())
                }
            },
            _ => erase_jtype(cx.symbols(), ty),
        }
    }
    go(cx, class, m, ty, 0)
}

fn find_assertions_disabled_field(cx: &JavaUnitCx<'_>, class: &ClassAst) -> Option<FieldId> {
    for f in class.fields() {
        if f.hidden
            .as_ref()
            .is_some_and(|h| matches!(h.why, HideKind::AssertionsDisabled))
        {
            return Some(f.id);
        }
        if let Some(fs) = cx.symbols().get_field(f.id) {
            if cx.symbols().get_string(fs.name) == Some("$assertionsDisabled") {
                return Some(f.id);
            }
        }
    }
    None
}

fn java_string_hash(units: &[u16]) -> i32 {
    units
        .iter()
        .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// Inspects hidden `$SwitchMap` classes in the unit (cached on `cx` and fueled) to see if one
/// maps constants of `enum_ty`.
pub(crate) fn find_switch_map(
    cx: &JavaUnitCx<'_>,
    enum_ty: TypeId,
    fuel: &mut Fuel,
) -> Result<Option<super::SwitchMapEntry>, Unverified> {
    if let Some(cached) = cx.switch_map_cache.borrow().get(&enum_ty) {
        return Ok(cached.clone());
    }
    let symbols = cx.symbols();
    let Some(int_arr) = symbols.lookup_type("[I") else {
        cx.switch_map_cache.borrow_mut().insert(enum_ty, None);
        return Ok(None);
    };
    let is_switch_map_holder = |c: &ClassAst| -> bool {
        if c.hidden
            .as_ref()
            .is_some_and(|h| matches!(h.why, HideKind::Pass("enum switch")))
        {
            return true;
        }
        // A `$WhenMappings` / `$SwitchMap` class holding maps for multiple enums cannot be
        // hidden when some maps are still used by non-switch code (e.g. if-else chains).
        c.access.is_synthetic()
            && c.fields()
                .any(|f| symbols.get_field(f.id).map(|fs| fs.ty) == Some(int_arr))
    };
    let mut result = None;
    for pass in [true, false] {
        'outer: for c in &cx.unit.classes {
            fuel.consume(1).map_err(|_| Unverified::Budget)?;
            let is_hidden_map = c
                .hidden
                .as_ref()
                .is_some_and(|h| matches!(h.why, HideKind::Pass("enum switch")));
            if pass {
                if !is_hidden_map {
                    continue;
                }
            } else if is_hidden_map || !is_switch_map_holder(c) {
                continue;
            }
            let Some(clinit) = c.methods().find(|m| m.kind == MethodKind::StaticInit) else {
                continue;
            };
            let Some(ir) = (cx.reference)(clinit.id) else {
                continue;
            };
            // Parse `map[E.CONST.ordinal()] = K` from `<clinit>` IR.
            for f in c.fields() {
                if symbols.get_field(f.id).map(|fs| fs.ty) != Some(int_arr) {
                    continue;
                }
                let mut mapping = BTreeMap::new();
                let mut static_enum_field: BTreeMap<dexrs_ir::ValueId, FieldId> = BTreeMap::new();
                let mut ordinal_of_field: BTreeMap<dexrs_ir::ValueId, FieldId> = BTreeMap::new();
                let mut const_int: BTreeMap<dexrs_ir::ValueId, i32> = BTreeMap::new();
                let mut arr_vals = std::collections::BTreeSet::new();
                for inst in &ir.insts {
                    fuel.consume(1).map_err(|_| Unverified::Budget)?;
                    match inst.op {
                        dexrs_ir::Op::Const {
                            dst,
                            value: ConstValue::I32(k),
                        } => {
                            const_int.insert(dst, k);
                        }
                        dexrs_ir::Op::StaticGet {
                            dst,
                            field: dexrs_ir::FieldTarget::Field(fid),
                            ..
                        } => {
                            if fid == f.id {
                                arr_vals.insert(dst);
                            } else if symbols.get_field(fid).map(|fs| fs.class) == Some(enum_ty) {
                                static_enum_field.insert(dst, fid);
                            }
                        }
                        dexrs_ir::Op::StaticPut { field, value, .. } if field == f.id => {
                            arr_vals.insert(value);
                        }
                        _ => {}
                    }
                }
                for inst in &ir.insts {
                    fuel.consume(1).map_err(|_| Unverified::Budget)?;
                    match inst.op {
                        dexrs_ir::Op::Invoke {
                            dst: Some(dst),
                            target: InvokeTarget::Method(mid),
                            args,
                            ..
                        } => {
                            if symbols
                                .get_method(mid)
                                .and_then(|ms| symbols.get_string(ms.name))
                                == Some("ordinal")
                            {
                                if let Some(&recv) = ir.operands_of(args).first() {
                                    if let Some(&ef) = static_enum_field.get(&recv) {
                                        ordinal_of_field.insert(dst, ef);
                                    }
                                }
                            }
                        }
                        dexrs_ir::Op::ArrayPut {
                            array,
                            index,
                            value,
                            ..
                        } if arr_vals.contains(&array) => {
                            if let (Some(&ef), Some(&k)) =
                                (ordinal_of_field.get(&index), const_int.get(&value))
                            {
                                mapping.insert(ef, k);
                            }
                        }
                        _ => {}
                    }
                }
                if !mapping.is_empty() {
                    result = Some((f.id, mapping));
                    break 'outer;
                }
            }
        }
        if result.is_some() {
            break;
        }
    }
    cx.switch_map_cache
        .borrow_mut()
        .insert(enum_ty, result.clone());
    Ok(result)
}

/// Returns the ordinal of every `ACC_ENUM` field of `enum_ty` (cached on `cx` and fueled).
pub(crate) fn enum_ordinals(
    cx: &JavaUnitCx<'_>,
    enum_ty: TypeId,
    fuel: &mut Fuel,
) -> Result<BTreeMap<FieldId, i32>, Unverified> {
    if let Some(cached) = cx.enum_ordinals_cache.borrow().get(&enum_ty) {
        return Ok(cached.clone());
    }
    let mut out = BTreeMap::new();
    // Fast path: if `enum_ty` is in this unit, read `enum_constants_in_order()`.
    if let Some(c) = cx.class_by_ty.get(&enum_ty) {
        if c.enum_constant_count() > 0 {
            for (ord, ec) in c.enum_constants_in_order().enumerate() {
                fuel.consume(1).map_err(|_| Unverified::Budget)?;
                if let Some(fid) = ec.field() {
                    out.insert(fid, ord as i32);
                }
            }
            cx.enum_ordinals_cache
                .borrow_mut()
                .insert(enum_ty, out.clone());
            return Ok(out);
        }
    }
    // Otherwise read `<clinit>` of `enum_ty` via `reference`.
    if let Some(cd) = cx.program.class(enum_ty) {
        if let Some(clinit) = cd.methods.iter().find(|m| {
            cx.symbols()
                .get_method(m.id)
                .and_then(|s| cx.symbols().get_string(s.name))
                == Some("<clinit>")
        }) {
            if let Some(ir) = (cx.reference)(clinit.id) {
                let mut const_i: BTreeMap<dexrs_ir::ValueId, i32> = BTreeMap::new();
                let mut obj_ord: BTreeMap<dexrs_ir::ValueId, i32> = BTreeMap::new();
                for inst in &ir.insts {
                    fuel.consume(1).map_err(|_| Unverified::Budget)?;
                    match inst.op {
                        dexrs_ir::Op::Const {
                            dst,
                            value: ConstValue::I32(k),
                        } => {
                            const_i.insert(dst, k);
                        }
                        dexrs_ir::Op::Invoke {
                            target: InvokeTarget::Method(mid),
                            args,
                            ..
                        } => {
                            if cx
                                .symbols()
                                .get_method(mid)
                                .and_then(|s| cx.symbols().get_string(s.name))
                                == Some("<init>")
                            {
                                let a = ir.operands_of(args);
                                if let (Some(&this_v), Some(&ord_v)) = (a.first(), a.get(2)) {
                                    if let Some(&k) = const_i.get(&ord_v) {
                                        obj_ord.insert(this_v, k);
                                    }
                                }
                            }
                        }
                        dexrs_ir::Op::StaticPut { field, value, .. } => {
                            if let Some(&k) = obj_ord.get(&value) {
                                out.insert(field, k);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    cx.enum_ordinals_cache
        .borrow_mut()
        .insert(enum_ty, out.clone());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::CatchClause;
    use dexrs_model::Program;

    #[test]
    fn sneaky_rethrow_catch_rejects_narrowing_cast_and_receiver() {
        let fw = dexrs_decompile::embedded_framework().expect("embedded framework");
        let mut prog = Program::new();
        prog.set_framework(&fw).unwrap();
        prog.finish().unwrap();
        let symbols = prog.symbols();
        let throwable_ty = symbols.lookup_type("Ljava/lang/Throwable;").unwrap();
        let io_exc_ty = symbols.lookup_type("Ljava/io/IOException;").unwrap();
        let rt_exc_ty = symbols.lookup_type("Ljava/lang/RuntimeException;").unwrap();
        let throwable_jt = JType::class(throwable_ty);
        let io_exc_jt = JType::class(io_exc_ty);
        let rt_exc_jt = JType::class(rt_exc_ty);
        let param = LocalId(0);

        let make_clause = |recv: Option<Box<Expr>>, arg: Expr| CatchClause {
            types: vec![throwable_jt.clone()],
            param,
            body: vec![Stmt::Throw(Expr::synth(
                ExprKind::SynthCall {
                    class: throwable_ty,
                    name: "dexrs$sneaky".into(),
                    recv,
                    type_args: vec![],
                    args: vec![arg],
                },
                rt_exc_jt.clone(),
            ))],
        };

        // Direct `catch (Throwable e) { throw dexrs$sneaky(e); }` IS unwrapped.
        let direct = make_clause(None, Expr::local(param, throwable_jt.clone()));
        assert!(is_sneaky_rethrow_catch(symbols, &direct));

        // Widening cast `catch (Throwable e) { throw dexrs$sneaky((Throwable) e); }` IS unwrapped.
        let widening = make_clause(
            None,
            Expr::synth(
                ExprKind::Cast {
                    ty: throwable_jt.clone(),
                    e: Box::new(Expr::local(param, throwable_jt.clone())),
                },
                throwable_jt.clone(),
            ),
        );
        assert!(is_sneaky_rethrow_catch(symbols, &widening));

        // Narrowing cast `catch (Throwable e) { throw dexrs$sneaky((IOException) e); }` MUST NOT
        // be unwrapped (it can throw ClassCastException on non-IOException).
        let narrowing = make_clause(
            None,
            Expr::synth(
                ExprKind::Cast {
                    ty: io_exc_jt.clone(),
                    e: Box::new(Expr::local(param, throwable_jt.clone())),
                },
                io_exc_jt,
            ),
        );
        assert!(
            !is_sneaky_rethrow_catch(symbols, &narrowing),
            "narrowing cast inside dexrs$sneaky must not be unwrapped"
        );

        // Non-static call with receiver `recv.dexrs$sneaky(e)` MUST NOT be unwrapped.
        let with_recv = make_clause(
            Some(Box::new(Expr::local(LocalId(1), throwable_jt.clone()))),
            Expr::local(param, throwable_jt.clone()),
        );
        assert!(
            !is_sneaky_rethrow_catch(symbols, &with_recv),
            "SynthCall with receiver must not be treated as dexrs$sneaky"
        );
    }
}
