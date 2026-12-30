//! Explicit execution-environment boundary ([`VmEnv`]) separating the pure DEX SSA VM kernel
//! (`PureFoldEnv`, used by `dexrs-deobf`) from the stateful Android/packer sandbox runtime
//! (`SandboxEnv`, used by `dexrs eval` and `dexrs unpack`).
//!
//! Every environment-dependent hook in the interpreter (`eval/interp.rs`, `eval/dispatch.rs`)
//! routes through [`Evaluator`]'s `env_*` methods, which dispatch on `self.policy.mode` to
//! either [`PureFoldEnv`] (compile-time no-ops / strict fail-closed refusals — zero access to
//! VFS, mocks, wires, C2 sinks, `DeviceProfile`, or Android packer models) or [`SandboxEnv`].

use std::rc::Rc;

use dexrs_model::{FieldId, InvokeKind, TypeId};

use crate::eval::{Evaluator, MethodNames};
use crate::policy::EvalMode;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{EvalValue, Obj, ObjId};

/// Environment hooks consulted by the pure SSA VM kernel at well-defined extension points.
pub(crate) trait VmEnv {
    /// Pre-dispatch hook for method invocations (mocks, wires, host hooks, `Ldexrs/Vm;`,
    /// Android/packer models, APK context, silent logging).
    fn pre_invoke(
        ev: &mut Evaluator<'_, '_>,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>>;

    /// Handles `new-instance` for environment-constructible framework classes or session objects.
    fn on_new_instance(
        ev: &mut Evaluator<'_, '_>,
        ty: TypeId,
        desc: &str,
    ) -> Option<EvalResult<EvalValue>>;

    /// Pre-hook for `iget` on environment-modelled objects (including null check in sandbox).
    fn on_instance_get(
        ev: &mut Evaluator<'_, '_>,
        obj: &EvalValue,
        field: FieldId,
    ) -> Option<EvalResult<EvalValue>>;

    /// Pre-hook for `iput` on environment-modelled objects (including null check in sandbox).
    fn on_instance_put(
        ev: &mut Evaluator<'_, '_>,
        obj: &EvalValue,
        field: FieldId,
        val: EvalValue,
    ) -> Option<EvalResult<()>>;

    /// Pre-hook for `sput` on environment-modelled static fields (`Build.*`, etc.).
    fn on_static_put_framework(
        ev: &mut Evaluator<'_, '_>,
        field: FieldId,
        val: EvalValue,
    ) -> Option<EvalResult<()>>;

    /// Handles `sget` on a resolved program static field (mutable lazy-`<clinit>` store in
    /// `SandboxEnv`; `None` in `PureFoldEnv` so immutable `EvalFacts` runs).
    fn on_program_static_get(
        ev: &mut Evaluator<'_, '_>,
        decl: TypeId,
        field_id: FieldId,
        ty_desc: &str,
    ) -> Option<EvalResult<EvalValue>>;

    /// Handles `sput` on a resolved program static field.
    fn on_program_static_put(
        ev: &mut Evaluator<'_, '_>,
        decl: TypeId,
        field_id: FieldId,
        ty_desc: &str,
        val: EvalValue,
    ) -> Option<EvalResult<()>>;

    /// Additional subtype relations provided by the environment's framework models.
    fn is_subtype(sub: &str, sup: &str) -> bool;

    /// Lazy `<clinit>` hook for program classes (`Ok(())` no-op in `PureFoldEnv`).
    fn on_ensure_clinit(ev: &mut Evaluator<'_, '_>, class: TypeId) -> EvalResult<()>;

    /// Environment `Object.toString()` hook for environment-owned heap objects.
    fn on_object_to_string(ev: &mut Evaluator<'_, '_>, obj: ObjId)
    -> Option<EvalResult<Rc<[u16]>>>;

    /// Environment `Object.hashCode()` hook for environment-owned heap objects.
    fn on_object_hash_code(ev: &mut Evaluator<'_, '_>, obj: ObjId) -> Option<EvalResult<i32>>;

    /// Environment `Object.equals(Object)` hook for environment-owned heap objects.
    fn on_object_equals(
        ev: &mut Evaluator<'_, '_>,
        obj: ObjId,
        other: &EvalValue,
    ) -> Option<EvalResult<bool>>;
}

/// Strict, zero-state environment used by `EvalMode::PureFold` (`dexrs-deobf`).
///
/// Every sandbox extension point is a compile-time no-op, guaranteeing that automatic
/// deobfuscation can never observe VFS, mocks, `DeviceProfile`, unseeded `Random()`, or
/// Android packer approximations.
pub(crate) struct PureFoldEnv;

impl VmEnv for PureFoldEnv {
    #[inline]
    fn pre_invoke(
        _ev: &mut Evaluator<'_, '_>,
        _kind: InvokeKind,
        _names: &MethodNames,
        _args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        None
    }

    #[inline]
    fn on_new_instance(
        _ev: &mut Evaluator<'_, '_>,
        _ty: TypeId,
        _desc: &str,
    ) -> Option<EvalResult<EvalValue>> {
        None
    }

    #[inline]
    fn on_instance_get(
        _ev: &mut Evaluator<'_, '_>,
        _obj: &EvalValue,
        _field: FieldId,
    ) -> Option<EvalResult<EvalValue>> {
        None
    }

    #[inline]
    fn on_instance_put(
        _ev: &mut Evaluator<'_, '_>,
        _obj: &EvalValue,
        _field: FieldId,
        _val: EvalValue,
    ) -> Option<EvalResult<()>> {
        None
    }

    #[inline]
    fn on_static_put_framework(
        _ev: &mut Evaluator<'_, '_>,
        _field: FieldId,
        _val: EvalValue,
    ) -> Option<EvalResult<()>> {
        None
    }

    #[inline]
    fn on_program_static_get(
        _ev: &mut Evaluator<'_, '_>,
        _decl: TypeId,
        _field_id: FieldId,
        _ty_desc: &str,
    ) -> Option<EvalResult<EvalValue>> {
        None
    }

    #[inline]
    fn on_program_static_put(
        _ev: &mut Evaluator<'_, '_>,
        _decl: TypeId,
        _field_id: FieldId,
        _ty_desc: &str,
        _val: EvalValue,
    ) -> Option<EvalResult<()>> {
        None
    }

    #[inline]
    fn is_subtype(_sub: &str, _sup: &str) -> bool {
        false
    }

    #[inline]
    fn on_ensure_clinit(_ev: &mut Evaluator<'_, '_>, _class: TypeId) -> EvalResult<()> {
        Ok(())
    }

    #[inline]
    fn on_object_to_string(
        _ev: &mut Evaluator<'_, '_>,
        _obj: ObjId,
    ) -> Option<EvalResult<Rc<[u16]>>> {
        None
    }

    #[inline]
    fn on_object_hash_code(_ev: &mut Evaluator<'_, '_>, _obj: ObjId) -> Option<EvalResult<i32>> {
        None
    }

    #[inline]
    fn on_object_equals(
        _ev: &mut Evaluator<'_, '_>,
        _obj: ObjId,
        _other: &EvalValue,
    ) -> Option<EvalResult<bool>> {
        None
    }
}

/// Interactive, stateful Android/packer sandbox environment used by `EvalMode::Sandbox`.
pub(crate) struct SandboxEnv;

impl VmEnv for SandboxEnv {
    fn pre_invoke(
        ev: &mut Evaluator<'_, '_>,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if let Some(mocked) = ev.try_mock_call(kind, names, args) {
            return Some(mocked);
        }
        if let Some(wired) = ev.try_method_wire(kind, names, args) {
            return Some(wired);
        }
        if let Some(hooked) = ev.try_hook_host(kind, names, args) {
            return Some(hooked);
        }
        if let Some(bridge) = ev.try_dexrs_vm_bridge(kind, names, args) {
            return Some(bridge);
        }
        if let Some(android) = ev.try_android_sandbox_call(kind, names, args) {
            return Some(android);
        }
        if !matches!(kind, InvokeKind::Static | InvokeKind::Super) {
            if let Some(apk) = ev.try_apk_context_call(names, args) {
                return Some(apk);
            }
        }
        if let Some(logged) = ev.try_silent_logging_call(kind, names, args) {
            return Some(logged);
        }
        None
    }

    fn on_new_instance(
        ev: &mut Evaluator<'_, '_>,
        ty: TypeId,
        desc: &str,
    ) -> Option<EvalResult<EvalValue>> {
        // A class the registry defines is constructible if its definition says so. For any other
        // class the helper's whitelist decides when `<init>` runs.
        let owned = crate::registry::registry().get(desc).is_some();
        if !ev.replaces_ctor(desc, None) {
            // The constructors of an abstract class are for its subclasses.
            if owned && ev.is_abstract_or_interface_framework_class(desc) {
                let name = crate::eval::binary_name(desc);
                return Some(ev.throw_runtime(
                    "Ljava/lang/InstantiationError;",
                    name.as_deref(),
                    "new-instance of an abstract class",
                ));
            }
            if !crate::android_sandbox::is_constructible_android_class(desc) {
                if owned {
                    let detail =
                        Refusal::new(Reason::Unmodelled, "new-instance of a framework class")
                            .with_message(format!("new {desc}: no constructor is modelled"));
                    return Some(Err(detail));
                }
                if !ev.has_sandbox_session() {
                    return None;
                }
            }
        }
        let class = ev.class_name_for_env(ty);
        Some(ev.heap.alloc(Obj::Uninit(class)).map(EvalValue::Ref))
    }

    fn on_instance_get(
        ev: &mut Evaluator<'_, '_>,
        obj: &EvalValue,
        field: FieldId,
    ) -> Option<EvalResult<EvalValue>> {
        if obj.is_null() {
            return Some(ev.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "iget on null",
            ));
        }
        match ev.try_android_instance_get(obj, field) {
            Ok(Some(val)) => Some(Ok(val)),
            Ok(None) => None,
            Err(r) => Some(Err(r)),
        }
    }

    fn on_instance_put(
        ev: &mut Evaluator<'_, '_>,
        obj: &EvalValue,
        field: FieldId,
        val: EvalValue,
    ) -> Option<EvalResult<()>> {
        if obj.is_null() {
            return Some(ev.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "iput on null",
            ));
        }
        match ev.try_android_instance_put(obj, field, val) {
            Ok(true) => Some(Ok(())),
            Ok(false) => None,
            Err(r) => Some(Err(r)),
        }
    }

    fn on_static_put_framework(
        ev: &mut Evaluator<'_, '_>,
        field: FieldId,
        val: EvalValue,
    ) -> Option<EvalResult<()>> {
        if matches!(val, EvalValue::Par(_)) {
            return Some(refuse(Reason::Opaque, "parity value stored"));
        }
        match ev.try_android_static_put(field, val) {
            Ok(true) => Some(Ok(())),
            Ok(false) => None,
            Err(r) => Some(Err(r)),
        }
    }

    fn on_program_static_get(
        ev: &mut Evaluator<'_, '_>,
        decl: TypeId,
        field_id: FieldId,
        ty_desc: &str,
    ) -> Option<EvalResult<EvalValue>> {
        if let Err(r) = ev.ensure_clinit(decl) {
            return Some(Err(r));
        }
        if let Some(v) = ev
            .sandbox
            .as_ref()
            .and_then(|sb| sb.statics.get_mutable(field_id))
            .cloned()
        {
            return Some(Ok(v));
        }
        Some(Ok(crate::eval::default_value_of(ty_desc)))
    }

    fn on_program_static_put(
        ev: &mut Evaluator<'_, '_>,
        decl: TypeId,
        field_id: FieldId,
        ty_desc: &str,
        val: EvalValue,
    ) -> Option<EvalResult<()>> {
        if matches!(val, EvalValue::Par(_)) {
            return Some(refuse(Reason::Opaque, "parity value stored"));
        }
        let stored = if crate::value::is_reference(ty_desc) && val.is_null() {
            EvalValue::Null
        } else {
            val
        };
        if let Err(r) = ev.ensure_clinit(decl) {
            return Some(Err(r));
        }
        if let Some(sb) = &mut ev.sandbox {
            sb.statics.put_mutable(field_id, stored);
        }
        Some(Ok(()))
    }

    #[inline]
    fn is_subtype(sub: &str, sup: &str) -> bool {
        crate::android_sandbox::is_android_sandbox_subtype(sub, sup)
    }

    fn on_ensure_clinit(ev: &mut Evaluator<'_, '_>, class: TypeId) -> EvalResult<()> {
        ev.ensure_clinit(class)
    }

    fn on_object_to_string(
        ev: &mut Evaluator<'_, '_>,
        obj: ObjId,
    ) -> Option<EvalResult<Rc<[u16]>>> {
        ev.try_android_object_to_string(obj)
    }

    fn on_object_hash_code(ev: &mut Evaluator<'_, '_>, obj: ObjId) -> Option<EvalResult<i32>> {
        ev.try_android_object_hash_code(obj)
    }

    fn on_object_equals(
        ev: &mut Evaluator<'_, '_>,
        obj: ObjId,
        other: &EvalValue,
    ) -> Option<EvalResult<bool>> {
        ev.try_android_object_equals(obj, other)
    }
}

impl Evaluator<'_, '_> {
    pub(crate) fn env_pre_invoke(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::pre_invoke(self, kind, names, args),
            EvalMode::Sandbox => SandboxEnv::pre_invoke(self, kind, names, args),
        }
    }

    pub(crate) fn env_new_instance(
        &mut self,
        ty: TypeId,
        desc: &str,
    ) -> Option<EvalResult<EvalValue>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_new_instance(self, ty, desc),
            EvalMode::Sandbox => SandboxEnv::on_new_instance(self, ty, desc),
        }
    }

    pub(crate) fn env_instance_get(
        &mut self,
        obj: &EvalValue,
        field: FieldId,
    ) -> Option<EvalResult<EvalValue>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_instance_get(self, obj, field),
            EvalMode::Sandbox => SandboxEnv::on_instance_get(self, obj, field),
        }
    }

    pub(crate) fn env_instance_put(
        &mut self,
        obj: &EvalValue,
        field: FieldId,
        val: EvalValue,
    ) -> Option<EvalResult<()>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_instance_put(self, obj, field, val),
            EvalMode::Sandbox => SandboxEnv::on_instance_put(self, obj, field, val),
        }
    }

    pub(crate) fn env_static_put_framework(
        &mut self,
        field: FieldId,
        val: EvalValue,
    ) -> Option<EvalResult<()>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_static_put_framework(self, field, val),
            EvalMode::Sandbox => SandboxEnv::on_static_put_framework(self, field, val),
        }
    }

    pub(crate) fn env_program_static_get(
        &mut self,
        decl: TypeId,
        field_id: FieldId,
        ty_desc: &str,
    ) -> Option<EvalResult<EvalValue>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_program_static_get(self, decl, field_id, ty_desc),
            EvalMode::Sandbox => SandboxEnv::on_program_static_get(self, decl, field_id, ty_desc),
        }
    }

    pub(crate) fn env_program_static_put(
        &mut self,
        decl: TypeId,
        field_id: FieldId,
        ty_desc: &str,
        val: EvalValue,
    ) -> Option<EvalResult<()>> {
        match self.policy.mode {
            EvalMode::PureFold => {
                PureFoldEnv::on_program_static_put(self, decl, field_id, ty_desc, val)
            }
            EvalMode::Sandbox => {
                SandboxEnv::on_program_static_put(self, decl, field_id, ty_desc, val)
            }
        }
    }

    #[inline]
    pub(crate) fn env_is_subtype(&self, sub: &str, sup: &str) -> bool {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::is_subtype(sub, sup),
            EvalMode::Sandbox => SandboxEnv::is_subtype(sub, sup),
        }
    }

    #[inline]
    pub(crate) fn env_ensure_clinit(&mut self, class: TypeId) -> EvalResult<()> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_ensure_clinit(self, class),
            EvalMode::Sandbox => SandboxEnv::on_ensure_clinit(self, class),
        }
    }

    pub(crate) fn env_object_to_string(&mut self, obj: ObjId) -> Option<EvalResult<Rc<[u16]>>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_object_to_string(self, obj),
            EvalMode::Sandbox => SandboxEnv::on_object_to_string(self, obj),
        }
    }

    pub(crate) fn env_object_hash_code(&mut self, obj: ObjId) -> Option<EvalResult<i32>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_object_hash_code(self, obj),
            EvalMode::Sandbox => SandboxEnv::on_object_hash_code(self, obj),
        }
    }

    pub(crate) fn env_object_equals(
        &mut self,
        obj: ObjId,
        other: &EvalValue,
    ) -> Option<EvalResult<bool>> {
        match self.policy.mode {
            EvalMode::PureFold => PureFoldEnv::on_object_equals(self, obj, other),
            EvalMode::Sandbox => SandboxEnv::on_object_equals(self, obj, other),
        }
    }
}
