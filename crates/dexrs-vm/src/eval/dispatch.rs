//! Calls (`docs/DEOBF.md` §5.3): which body a call runs, program or JDK, and the JDK host.
//!
//! A program method with code is interpreted when it is static, private, final, a
//! constructor, declared by a final class, or called on a scratch object whose exact class
//! selects it; on an opaque receiver only under the same rule minus the last case. A JDK
//! member evaluates through the table of [`crate::jdk`], with receiver dispatch for the
//! members declared on `Object`, `CharSequence`, `Comparable`, `Number` and `Appendable`.

use std::rc::Rc;

use dexrs_model::{
    AccessFlags, ExternalKind, FieldId, InvokeKind, MethodId, Resolution, Role, TypeId,
};
use dexrs_plugin::WireValue;

use super::{Evaluator, Missing};
use crate::jdk::{self, Host, JdkMember};
use crate::options::DeobfOptions;
use crate::policy::{HookAction, HookCall, MemberKey};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::{MissingEnvKind, default_eval_of, unescape_java_unicode};
use crate::value::{
    ArrData, BoxKind, EvalValue, Heap, Obj, ObjId, Origin, ScratchObj, is_reference, wire_units,
};

/// The text of a method reference: its class, name and descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MethodNames {
    /// The class the reference names, a descriptor.
    pub class: Rc<str>,
    /// The name.
    pub name: Rc<str>,
    /// The method descriptor.
    pub desc: Rc<str>,
    /// The return type's descriptor.
    pub ret: Rc<str>,
    /// The parameter descriptors.
    pub params: Vec<Rc<str>>,
}

/// What a virtual call selects on a scratch object.
#[derive(Clone, Debug)]
pub(crate) enum Selected {
    /// A program method definition.
    Program(MethodId),
    /// Nothing in the program classes: the framework declaration on this class.
    Framework(Rc<str>),
}

/// The key of a cached selection: the class the search starts at, and the call's method and
/// kind (`None` for the `Object` member of that name and descriptor a JDK emulation calls
/// on a scratch object).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SelectKey {
    start: TypeId,
    call: Option<(MethodId, InvokeKind)>,
    name: Rc<str>,
    desc: Rc<str>,
}

/// A cached selection and the fuel its walk charged, which every use charges again (so
/// that the cache changes no fuel count).
pub(crate) type Selection = (Result<Selected, Refusal>, u64);

/// The resolved method a selection looks for overrides of (JVMS §5.4.6's mR).
#[derive(Clone, Copy, Debug)]
struct Target {
    /// The class that declares it.
    class: TypeId,
    /// Its access flags.
    access: AccessFlags,
    /// Whether its class is an interface.
    interface: bool,
    /// Its definition, when a program class declares it.
    def: Option<MethodId>,
}

/// The run-time class of a receiver heap object, as dispatch needs it.
enum Receiver {
    /// A scratch object of this program class.
    Scratch(Rc<str>),
    /// A `new-instance` whose constructor has not run.
    Uninit,
    /// A Protocol v2 remote handle inside an open `JdkSession`.
    Remote(Rc<str>),
    /// A modelled JDK object of this class (`is_exception` marks `Obj::Exception`).
    Jdk { class: Rc<str>, is_exception: bool },
}

impl Evaluator<'_, '_> {
    /// The text of method reference `m`, cached.
    pub(crate) fn names(&mut self, m: MethodId) -> EvalResult<Rc<MethodNames>> {
        if let Some(n) = self.names.get(&m) {
            return Ok(Rc::clone(n));
        }
        let s = self.cx.program.symbols();
        let sym = s
            .get_method(m)
            .ok_or(Refusal::new(Reason::Unmodelled, "method id"))?;
        let class: Rc<str> = Rc::from(s.type_desc(sym.class));
        let name: Rc<str> = Rc::from(s.get_string(sym.name).unwrap_or(""));
        let proto = s
            .get_proto(sym.proto)
            .ok_or(Refusal::new(Reason::Unmodelled, "proto id"))?;
        let ret: Rc<str> = Rc::from(s.type_desc(proto.ret));
        let params: Vec<Rc<str>> = proto
            .params
            .iter()
            .map(|&p| Rc::from(s.type_desc(p)))
            .collect();
        let desc: Rc<str> = Rc::from(s.proto_descriptor(sym.proto));
        let n = Rc::new(MethodNames {
            class,
            name,
            desc,
            ret,
            params,
        });
        self.names.insert(m, Rc::clone(&n));
        Ok(n)
    }

    /// Whether `ty` is a class of the program under analysis (a primary entry defines it).
    pub(crate) fn is_program_class(&self, ty: TypeId) -> bool {
        self.cx
            .program
            .class(ty)
            .is_some_and(|c| self.cx.program.role(c.dex) == Role::Primary)
    }

    /// The class that declares the method `m` resolves to with `kind`.
    pub(crate) fn declaring_class(&self, m: MethodId, kind: InvokeKind) -> Option<TypeId> {
        self.cx
            .program
            .resolve_method_decl(m, kind)
            .map(|(ty, _)| ty)
    }

    /// The device-range row (`docs/DEOBF.md` §11.1) static method `m` resolves to, with the
    /// class whose initialisation the call starts; `None` when `m` resolves to a program
    /// definition, does not resolve, or names no row.
    pub(crate) fn range_row(
        &mut self,
        m: MethodId,
    ) -> Option<(&'static jdk::ranges::DeviceRange, Option<TypeId>)> {
        let names = self.names(m).ok()?;
        // Most root calls name no getter: a cheap test before the resolution.
        if !jdk::ranges::RANGES
            .iter()
            .any(|r| r.name == &*names.name && r.descriptor == &*names.desc)
        {
            return None;
        }
        if !matches!(self.program_def(m, InvokeKind::Static), Ok(None)) {
            return None;
        }
        let declaring = self.declaring_class(m, InvokeKind::Static);
        let class = declaring.map_or_else(|| Rc::clone(&names.class), |t| Rc::from(self.desc(t)));
        let row = jdk::ranges::lookup(&class, &names.name, &names.desc)
            .or_else(|| jdk::ranges::lookup(&names.class, &names.name, &names.desc))?;
        let init = declaring.or_else(|| self.cx.program.symbols().lookup_type(&class));
        Some((row, init))
    }

    /// The program definition `m` resolves to with `kind`: its method id and access flags,
    /// with the declaring class; `Ok(None)` for a framework member; a refusal otherwise.
    fn program_def(
        &self,
        m: MethodId,
        kind: InvokeKind,
    ) -> EvalResult<Option<(MethodId, AccessFlags, TypeId, bool)>> {
        let p = self.cx.program;
        match p.resolve_method(m, kind) {
            Resolution::Defined { class, def }
            | Resolution::DefinedInSuper {
                found: class, def, ..
            } => {
                let cd = p
                    .get_class_by_id(class)
                    .ok_or(Refusal::new(Reason::Unmodelled, "class id"))?;
                let md = cd
                    .methods
                    .get(def)
                    .ok_or(Refusal::new(Reason::Unmodelled, "method def"))?;
                let has_code = md.code.is_some();
                Ok(Some((md.id, md.access, cd.ty, has_code)))
            }
            Resolution::External {
                kind: ExternalKind::Framework,
            } => Ok(None),
            Resolution::External { .. } => refuse(Reason::Unmodelled, "external method"),
            Resolution::Unresolved => refuse(Reason::Throws, "unresolved method"),
        }
    }

    /// Calls `m` with `kind` over `args` (the receiver first), within the current
    /// evaluation.
    pub(crate) fn invoke_inner(
        &mut self,
        kind: InvokeKind,
        m: MethodId,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "call depth");
        }
        let names = self.names(m)?;
        if names.params.len() + usize::from(kind != InvokeKind::Static) != args.len() {
            return refuse(Reason::Unmodelled, "argument count");
        }
        let trace_idx = self.trace_begin(&names, args);
        let res = self.invoke_dispatch(kind, m, &names, args);
        self.trace_end(trace_idx, &res);
        res
    }

    fn invoke_dispatch(
        &mut self,
        kind: InvokeKind,
        m: MethodId,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if self.policy.is_sandbox() {
            if let Some(mocked) = self.try_mock_call(names, args) {
                return mocked;
            }
            if let Some(wired) = self.try_method_wire(kind, names, args) {
                return wired;
            }
            if let Some(hooked) = self.try_hook_host(kind, names, args) {
                return hooked;
            }
            if let Some(bridge) = self.try_dexrs_vm_bridge(kind, names, args) {
                return bridge;
            }
            if kind != InvokeKind::Static {
                if let Some(apk) = self.try_apk_context_call(names, args) {
                    return apk;
                }
            }
            if let Some(logged) = self.try_silent_logging_call(kind, names, args) {
                return logged;
            }
        }
        if kind == InvokeKind::Super {
            if let Some(out) = self.invoke_super(m, names, args)? {
                return out;
            }
        }
        match kind {
            InvokeKind::Static | InvokeKind::Direct | InvokeKind::Super => {
                if kind != InvokeKind::Static {
                    let recv = args
                        .first()
                        .ok_or(Refusal::new(Reason::Unmodelled, "receiver"))?;
                    if recv.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "null receiver",
                        );
                    }
                }
                if &*names.class == "Ljava/lang/Object;" && &*names.name == "<init>" {
                    return self.object_init(args);
                }
                let prog_def = match self.program_def(m, kind) {
                    Ok(v) => v,
                    Err(r) => {
                        if matches!(r.reason, Reason::Unmodelled | Reason::Platform) {
                            self.record_missing_env(
                                MissingEnvKind::Method,
                                &names.class,
                                &names.name,
                                &names.desc,
                                r.to_string(),
                            );
                        }
                        return Err(r);
                    }
                };
                if let Some((def, access, class, has_code)) = prog_def {
                    if kind == InvokeKind::Static {
                        self.note_init(class);
                        if self.is_sandbox() {
                            self.ensure_clinit(class)?;
                        }
                    }
                    if let Some(EvalValue::Opaque(id)) =
                        args.first().filter(|_| kind != InvokeKind::Static)
                    {
                        self.note_receiver(*id);
                    }
                    self.interpret(def, access, has_code, args)
                } else {
                    // An instance direct/super call on a Protocol v2 remote handle delegates
                    // directly to the session.
                    if kind != InvokeKind::Static {
                        if let Some(EvalValue::Ref(id)) = args.first() {
                            if let Some(Obj::Remote { class: rc, .. }) = self.heap.get(*id) {
                                let rc = rc.clone();
                                return self.session_member(&rc, &names.name, &names.desc, args);
                            }
                        }
                    }
                    let class = self
                        .declaring_class(m, kind)
                        .map_or_else(|| Rc::clone(&names.class), |t| Rc::from(self.desc(t)));
                    if kind == InvokeKind::Static {
                        if let Some(t) = self.cx.program.symbols().lookup_type(&class) {
                            self.note_init(t);
                        }
                        // A device-range getter has no single value: inside an evaluation
                        // it stops it (§11.1; only a root call reports its range).
                        let ranged =
                            jdk::ranges::lookup(&class, &names.name, &names.desc).or_else(|| {
                                jdk::ranges::lookup(&names.class, &names.name, &names.desc)
                            });
                        if let Some(row) = ranged {
                            self.note_api(Some(row.api), Missing::Linkage)?;
                            return refuse(Reason::DeviceRange, row.name);
                        }
                    }
                    let row = jdk::lookup(&class, &names.name, &names.desc)
                        .or_else(|| jdk::lookup(&names.class, &names.name, &names.desc));
                    self.jdk_row(row, args, names)
                }
            }
            InvokeKind::Virtual | InvokeKind::Interface => self.dispatch(kind, m, names, args),
            InvokeKind::Polymorphic | InvokeKind::Custom => {
                self.record_missing_env(
                    MissingEnvKind::Method,
                    &names.class,
                    &names.name,
                    &names.desc,
                    "invoke-polymorphic or invoke-custom",
                );
                refuse(Reason::Unmodelled, "invoke-polymorphic or invoke-custom")
            }
        }
    }

    /// Resolves a textual [`MemberKey`] to a concrete program method definition.
    fn resolve_program_member(
        &self,
        key: &MemberKey,
    ) -> Option<(MethodId, AccessFlags, TypeId, bool)> {
        let p = self.cx.program;
        let s = p.symbols();
        let ty = s.lookup_type(&key.class)?;
        if !self.is_program_class(ty) {
            return None;
        }
        let name = s.lookup_string(&key.name)?;
        let proto = s.lookup_proto_desc(&key.descriptor)?;
        let mid = s.find_method(ty, name, proto)?;
        let (cd, idx) = p.method_def(mid)?;
        let md = cd.methods.get(idx)?;
        Some((md.id, md.access, cd.ty, md.code.is_some()))
    }

    /// Checks `policy.sandbox.method_wires` for a matching declarative redirect, guarded by
    /// `self.wired_active` so a replacement may call back into the original method.
    fn try_method_wire(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if self.policy.sandbox.method_wires.is_empty() {
            return None;
        }
        let exact_key = MemberKey {
            class: names.class.to_string(),
            name: names.name.to_string(),
            descriptor: names.desc.to_string(),
        };
        let matched = if let Some(repl) = self.policy.sandbox.method_wires.get(&exact_key) {
            Some((exact_key, repl.clone()))
        } else if matches!(kind, InvokeKind::Virtual | InvokeKind::Interface) {
            args.first()
                .and_then(|a| self.heap.runtime_desc(a))
                .filter(|rc| **rc != *names.class)
                .and_then(|rc| {
                    let rt_key = MemberKey {
                        class: rc.to_string(),
                        name: names.name.to_string(),
                        descriptor: names.desc.to_string(),
                    };
                    self.policy
                        .sandbox
                        .method_wires
                        .get(&rt_key)
                        .cloned()
                        .map(|repl| (rt_key, repl))
                })
        } else {
            None
        };
        let (target_key, repl_key) = matched?;
        if self.wired_active.contains(&target_key) {
            return None;
        }
        Some(self.run_method_wire(kind, names, args, target_key, &repl_key))
    }

    fn run_method_wire(
        &mut self,
        kind: InvokeKind,
        _names: &MethodNames,
        args: &[EvalValue],
        target_key: MemberKey,
        repl_key: &MemberKey,
    ) -> EvalResult<Option<EvalValue>> {
        if self.wired_active.len() >= self.policy.max_depth {
            return refuse(Reason::Depth, "method wire depth");
        }
        let Some((repl_id, repl_access, repl_class, repl_has_code)) =
            self.resolve_program_member(repl_key)
        else {
            return refuse(Reason::Unmodelled, "method wire replacement not found");
        };
        let Some((target_params, target_ret)) =
            dexrs_ir::split_method_descriptor(&target_key.descriptor)
        else {
            return refuse(Reason::Unmodelled, "method wire target descriptor");
        };
        let Some((repl_params, repl_ret)) = dexrs_ir::split_method_descriptor(&repl_key.descriptor)
        else {
            return refuse(Reason::Unmodelled, "method wire replacement descriptor");
        };
        if !wire_return_compatible(target_ret, repl_ret) {
            return refuse(Reason::Unmodelled, "method wire return type mismatch");
        }
        let target_is_void = target_ret == "V";
        let target_is_static = kind == InvokeKind::Static;
        let repl_is_static = repl_access.is_static();

        let call_args: &[EvalValue] = if repl_is_static {
            if target_is_static && args.len() == repl_params.len() {
                // Static `(A)R` -> static `(A)R`.
                if !target_params
                    .iter()
                    .zip(repl_params.iter())
                    .all(|(t, r)| wire_param_compatible(t, r))
                {
                    return refuse(Reason::Unmodelled, "method wire parameter type mismatch");
                }
                args
            } else if !target_is_static && args.len() == repl_params.len() {
                // Instance `(A)R` -> static `(Ltarget;A)R` with `this` as arg 0.
                let Some(first_param) = repl_params.first() else {
                    return refuse(Reason::Unmodelled, "method wire argument count mismatch");
                };
                if !is_ref_descriptor(first_param) {
                    return refuse(
                        Reason::Unmodelled,
                        "method wire receiver parameter type mismatch",
                    );
                }
                if !target_params
                    .iter()
                    .zip(repl_params.iter().skip(1))
                    .all(|(t, r)| wire_param_compatible(t, r))
                {
                    return refuse(Reason::Unmodelled, "method wire parameter type mismatch");
                }
                args
            } else if !target_is_static && args.len() == repl_params.len() + 1 {
                // Instance `(A)R` -> static `(A)R` dropping `this`.
                if !target_params
                    .iter()
                    .zip(repl_params.iter())
                    .all(|(t, r)| wire_param_compatible(t, r))
                {
                    return refuse(Reason::Unmodelled, "method wire parameter type mismatch");
                }
                args.get(1..).unwrap_or(&[])
            } else {
                return refuse(Reason::Unmodelled, "method wire argument count mismatch");
            }
        } else {
            if target_is_static || args.len() != repl_params.len() + 1 {
                return refuse(Reason::Unmodelled, "method wire argument count mismatch");
            }
            let Some(recv) = args.first() else {
                return refuse(Reason::Unmodelled, "method wire missing receiver");
            };
            if recv.is_null() {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "null receiver",
                );
            }
            if !matches!(
                recv,
                EvalValue::Ref(_) | EvalValue::Class(_) | EvalValue::Opaque(_)
            ) {
                return refuse(Reason::Unmodelled, "method wire receiver type mismatch");
            }
            if let Some(rc) = self.heap.runtime_desc(recv) {
                let compat = *rc == repl_key.class
                    || matches!(self.instance_of(recv, &repl_key.class), Ok(true))
                    || self
                        .cx
                        .program
                        .symbols()
                        .lookup_type(&rc)
                        .is_some_and(|sub| {
                            matches!(
                                self.cx.program.is_subtype(sub, repl_class),
                                dexrs_model::Subtype::Yes
                            )
                        });
                if !compat {
                    return refuse(Reason::Unmodelled, "method wire receiver type mismatch");
                }
            }
            if !target_params
                .iter()
                .zip(repl_params.iter())
                .all(|(t, r)| wire_param_compatible(t, r))
            {
                return refuse(Reason::Unmodelled, "method wire parameter type mismatch");
            }
            args
        };

        self.charge(1)?;
        self.wired_active.push(target_key);
        let out = (|| {
            if repl_is_static {
                self.note_init(repl_class);
                self.ensure_clinit(repl_class)?;
            }
            self.interpret(repl_id, repl_access, repl_has_code, call_args)
        })();
        self.wired_active.pop();
        match out {
            Ok(_) if target_is_void => Ok(None),
            other => other,
        }
    }

    fn is_wired_active(&self, kind: InvokeKind, names: &MethodNames, args: &[EvalValue]) -> bool {
        if self.wired_active.is_empty() {
            return false;
        }
        let runtime_class = matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
            .then(|| args.first().and_then(|a| self.heap.runtime_desc(a)))
            .flatten();
        self.wired_active.iter().any(|k| {
            k.name == *names.name
                && k.descriptor == *names.desc
                && (k.class == *names.class
                    || runtime_class.as_deref().is_some_and(|rc| k.class == rc))
        })
    }

    fn build_hook_call(
        &self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> HookCall {
        let is_static = kind == InvokeKind::Static;
        let mut wire_args = Vec::with_capacity(args.len());
        for (idx, val) in args.iter().enumerate() {
            let desc: &str = if !is_static && idx == 0 {
                &names.class
            } else {
                let param_idx = if is_static { idx } else { idx - 1 };
                names
                    .params
                    .get(param_idx)
                    .map_or("Ljava/lang/Object;", |s| &**s)
            };
            let exported = self.heap.export(val, desc).unwrap_or_else(|| {
                let ty = self
                    .opaque_type(val)
                    .map(str::to_owned)
                    .or_else(|| self.heap.runtime_desc(val).map(|r| r.to_string()))
                    .unwrap_or_else(|| desc.to_owned());
                WireValue::Unknown {
                    ty: ty.into_boxed_str(),
                    receiver: false,
                }
            });
            wire_args.push(exported);
        }
        HookCall {
            class: names.class.to_string(),
            name: names.name.to_string(),
            descriptor: names.desc.to_string(),
            is_static,
            args: wire_args,
        }
    }

    /// Consults `self.hook_host` before method dispatch in `EvalMode::Sandbox` (skipped while
    /// re-entering an actively wired target).
    fn try_hook_host(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        self.hook_host.as_ref()?;
        if self.is_wired_active(kind, names, args) {
            return None;
        }
        let call = self.build_hook_call(kind, names, args);
        if let Err(r) = self.charge(1) {
            return Some(Err(r));
        }
        let action = match self.hook_host.as_mut()?.on_call(&call) {
            Ok(a) => a,
            Err(r) => return Some(Err(r)),
        };
        match action {
            HookAction::Proceed => None,
            HookAction::Return(val) => Some(self.apply_hook_return(&names.ret, val)),
            HookAction::Throw { class, message } => {
                Some(self.throw_runtime(&class, message.as_deref(), "hook threw"))
            }
        }
    }

    fn apply_hook_return(
        &mut self,
        ret_desc: &str,
        value: Option<WireValue>,
    ) -> EvalResult<Option<EvalValue>> {
        if ret_desc == "V" {
            return Ok(None);
        }
        let Some(w) = value else {
            return refuse(Reason::Unmodelled, "hook returned void for non-void method");
        };
        self.charge(1u64.saturating_add(wire_units(&w) as u64))?;
        self.import(&w, Origin::Fresh).map(Some)
    }

    /// Sandbox-only `Ldexrs/Vm;` bridge intrinsics allowing `.java` overlays to invoke any
    /// program method or read/write any program field (including Unicode/confusable names,
    /// Java keywords, and `private` members) using pure-ASCII `\uXXXX` escapes.
    ///
    /// Never fires in [`EvalMode::PureFold`](crate::EvalMode::PureFold).
    fn try_dexrs_vm_bridge(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() || kind != InvokeKind::Static || &*names.class != "Ldexrs/Vm;" {
            return None;
        }
        let op: fn(&mut Self, &[EvalValue]) -> EvalResult<Option<EvalValue>> = match (
            &*names.name,
            &*names.desc,
        ) {
            (
                "callStatic",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;",
            ) => Self::vm_bridge_call_static,
            (
                "callVirtual",
                "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;",
            ) => Self::vm_bridge_call_virtual,
            (
                "callDirect",
                "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;",
            ) => Self::vm_bridge_call_direct,
            (
                "newInstance",
                "(Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;",
            ) => Self::vm_bridge_new_instance,
            (
                "getStatic",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;",
            ) => Self::vm_bridge_get_static,
            (
                "setStatic",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V",
            ) => Self::vm_bridge_set_static,
            (
                "getField",
                "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;",
            ) => Self::vm_bridge_get_field,
            (
                "setField",
                "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V",
            ) => Self::vm_bridge_set_field,
            _ => return None,
        };
        if self.depth() > self.policy.max_depth {
            return Some(refuse(Reason::Depth, "Ldexrs/Vm; call depth"));
        }
        self.reflect_depth += 1;
        let out = op(self, args);
        self.reflect_depth -= 1;
        Some(out)
    }

    fn vm_bridge_call_static(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(&self.vm_string_arg(args, 0, "classDesc")?);
        let method_name = self.vm_string_arg(args, 1, "methodName")?;
        let proto_desc = self.vm_string_arg(args, 2, "protoDesc")?;
        let varargs = args.get(3).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; argument count",
        ))?;
        let (params, ret) = dexrs_ir::split_method_descriptor(&proto_desc).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; invalid protoDesc",
        ))?;
        if method_name == "<clinit>" || method_name == "<init>" {
            return refuse(
                Reason::Unmodelled,
                "Ldexrs/Vm; cannot invoke <clinit> or <init> via callStatic",
            );
        }
        let (target_mid, _, _) = self.resolve_vm_program_method(
            &class_desc,
            &method_name,
            &proto_desc,
            true,
            None,
            false,
        )?;
        let unboxed = self.vm_unbox_varargs(varargs, &params)?;
        let out = self.invoke_inner(InvokeKind::Static, target_mid, &unboxed)?;
        self.vm_box_return(out, ret).map(Some)
    }

    fn vm_bridge_call_virtual(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.vm_bridge_call_instance(args, false)
    }

    fn vm_bridge_call_direct(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.vm_bridge_call_instance(args, true)
    }

    fn vm_bridge_call_instance(
        &mut self,
        args: &[EvalValue],
        direct: bool,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; missing receiver",
        ))?;
        if recv.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "Ldexrs/Vm; null receiver",
            );
        }
        let class_desc = normalize_class_desc(&self.vm_string_arg(args, 1, "classDesc")?);
        let method_name = self.vm_string_arg(args, 2, "methodName")?;
        let proto_desc = self.vm_string_arg(args, 3, "protoDesc")?;
        let varargs = args.get(4).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; argument count",
        ))?;
        let (params, ret) = dexrs_ir::split_method_descriptor(&proto_desc).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; invalid protoDesc",
        ))?;
        if method_name == "<init>" || method_name == "<clinit>" {
            return refuse(
                Reason::Unmodelled,
                "Ldexrs/Vm; use newInstance for <init> and do not invoke <clinit>",
            );
        }
        let (target_mid, decl_ty, is_interface) = self.resolve_vm_program_method(
            &class_desc,
            &method_name,
            &proto_desc,
            false,
            Some(direct),
            !direct,
        )?;
        let decl_desc = self.desc(decl_ty).to_owned();
        self.check_vm_receiver(&recv, &decl_desc)?;
        let unboxed = self.vm_unbox_varargs(varargs, &params)?;
        let mut full_args = Vec::with_capacity(1 + unboxed.len());
        full_args.push(recv);
        full_args.extend(unboxed);
        let invoke_kind = if direct {
            InvokeKind::Direct
        } else if is_interface {
            InvokeKind::Interface
        } else {
            InvokeKind::Virtual
        };
        let out = self.invoke_inner(invoke_kind, target_mid, &full_args)?;
        self.vm_box_return(out, ret).map(Some)
    }

    fn vm_bridge_new_instance(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(&self.vm_string_arg(args, 0, "classDesc")?);
        let ctor_proto = self.vm_string_arg(args, 1, "ctorProtoDesc")?;
        let varargs = args.get(2).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; argument count",
        ))?;
        let (params, ret) = dexrs_ir::split_method_descriptor(&ctor_proto).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; invalid ctorProtoDesc",
        ))?;
        if ret != "V" {
            return refuse(
                Reason::Unmodelled,
                "Ldexrs/Vm; constructor proto must return V",
            );
        }
        let (ctor_mid, ty, is_interface) =
            self.resolve_vm_program_method(&class_desc, "<init>", &ctor_proto, false, None, false)?;
        if is_interface
            || self
                .cx
                .program
                .class(ty)
                .is_some_and(dexrs_model::ClassDef::is_abstract)
        {
            return self.throw_runtime(
                "Ljava/lang/InstantiationError;",
                None,
                "InstantiationError",
            );
        }
        let unboxed = self.vm_unbox_varargs(varargs, &params)?;
        self.note_init(ty);
        self.ensure_clinit(ty)?;
        let class_rc: Rc<str> = Rc::from(self.desc(ty));
        let obj_id = self.heap.alloc(Obj::Scratch(ScratchObj {
            class: class_rc,
            fields: std::collections::BTreeMap::new(),
        }))?;
        let new_obj = EvalValue::Ref(obj_id);
        let mut full_args = Vec::with_capacity(1 + unboxed.len());
        full_args.push(new_obj.clone());
        full_args.extend(unboxed);
        self.invoke_inner(InvokeKind::Direct, ctor_mid, &full_args)?;
        Ok(Some(new_obj))
    }

    fn vm_bridge_get_static(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(&self.vm_string_arg(args, 0, "classDesc")?);
        let field_name = self.vm_string_arg(args, 1, "fieldName")?;
        let field_desc = self.vm_string_arg(args, 2, "fieldDesc")?;
        if let Some(mocked) = self.try_mock_field(&class_desc, &field_name, &field_desc) {
            let val = mocked?;
            return self.vm_box_value(val, &field_desc).map(Some);
        }
        let (fid, decl_ty) =
            self.resolve_vm_program_field(&class_desc, &field_name, &field_desc, true)?;
        let decl_desc = self.desc(decl_ty).to_owned();
        if decl_desc != class_desc {
            if let Some(mocked) = self.try_mock_field(&decl_desc, &field_name, &field_desc) {
                let val = mocked?;
                return self.vm_box_value(val, &field_desc).map(Some);
            }
        }
        self.note_init(decl_ty);
        self.ensure_clinit(decl_ty)?;
        let val = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.statics.get_mutable(fid))
            .cloned()
            .unwrap_or_else(|| default_eval_of(&field_desc));
        self.vm_box_value(val, &field_desc).map(Some)
    }

    fn vm_bridge_set_static(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(&self.vm_string_arg(args, 0, "classDesc")?);
        let field_name = self.vm_string_arg(args, 1, "fieldName")?;
        let field_desc = self.vm_string_arg(args, 2, "fieldDesc")?;
        let raw_val = args.get(3).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; argument count",
        ))?;
        let (fid, decl_ty) =
            self.resolve_vm_program_field(&class_desc, &field_name, &field_desc, true)?;
        let unboxed = self.vm_unbox_value(raw_val, &field_desc)?;
        self.note_init(decl_ty);
        self.ensure_clinit(decl_ty)?;
        let Some(sb) = &mut self.sandbox else {
            return refuse(Reason::Store, "Ldexrs/Vm;.setStatic requires sandbox state");
        };
        sb.statics.put_mutable(fid, unboxed);
        Ok(None)
    }

    fn vm_bridge_get_field(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; missing receiver",
        ))?;
        if recv.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "Ldexrs/Vm;.getField null receiver",
            );
        }
        let class_desc = normalize_class_desc(&self.vm_string_arg(args, 1, "classDesc")?);
        let field_name = self.vm_string_arg(args, 2, "fieldName")?;
        let field_desc = self.vm_string_arg(args, 3, "fieldDesc")?;
        let (fid, decl_ty) =
            self.resolve_vm_program_field(&class_desc, &field_name, &field_desc, false)?;
        let decl_desc = self.desc(decl_ty).to_owned();
        self.check_vm_receiver(&recv, &decl_desc)?;
        let EvalValue::Ref(id) = recv else {
            return refuse(
                Reason::Unmodelled,
                "Ldexrs/Vm;.getField requires a program instance",
            );
        };
        let val = match self.heap.get(id) {
            Some(Obj::Scratch(s)) => s
                .fields
                .get(&fid)
                .cloned()
                .unwrap_or_else(|| default_eval_of(&field_desc)),
            _ => {
                return refuse(
                    Reason::Unmodelled,
                    "Ldexrs/Vm;.getField requires a scratch program instance",
                );
            }
        };
        self.vm_box_value(val, &field_desc).map(Some)
    }

    fn vm_bridge_set_field(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; missing receiver",
        ))?;
        if recv.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "Ldexrs/Vm;.setField null receiver",
            );
        }
        let class_desc = normalize_class_desc(&self.vm_string_arg(args, 1, "classDesc")?);
        let field_name = self.vm_string_arg(args, 2, "fieldName")?;
        let field_desc = self.vm_string_arg(args, 3, "fieldDesc")?;
        let raw_val = args.get(4).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; argument count",
        ))?;
        let (fid, decl_ty) =
            self.resolve_vm_program_field(&class_desc, &field_name, &field_desc, false)?;
        let decl_desc = self.desc(decl_ty).to_owned();
        self.check_vm_receiver(&recv, &decl_desc)?;
        let unboxed = self.vm_unbox_value(raw_val, &field_desc)?;
        let EvalValue::Ref(id) = recv else {
            return refuse(
                Reason::Unmodelled,
                "Ldexrs/Vm;.setField requires a program instance",
            );
        };
        match self.heap.get_mut(id) {
            Some(Obj::Scratch(s)) => {
                s.fields.insert(fid, unboxed);
                Ok(None)
            }
            _ => refuse(
                Reason::Store,
                "Ldexrs/Vm;.setField requires a scratch program instance",
            ),
        }
    }

    fn vm_string_arg(
        &mut self,
        args: &[EvalValue],
        idx: usize,
        label: &'static str,
    ) -> EvalResult<String> {
        let v = args.get(idx).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; argument count",
        ))?;
        if v.is_null() {
            return self.throw_runtime("Ljava/lang/NullPointerException;", Some(label), label);
        }
        let Some(units) = self.heap.str_of(v)? else {
            return self.throw_runtime("Ljava/lang/NullPointerException;", Some(label), label);
        };
        self.charge(1u64.saturating_add(units.len() as u64))?;
        let raw = String::from_utf16(&units)
            .map_err(|_| Refusal::new(Reason::Unmodelled, "Ldexrs/Vm; invalid UTF-16 string"))?;
        unescape_java_unicode(&raw)
            .map_err(|_| Refusal::new(Reason::Unmodelled, "Ldexrs/Vm; malformed \\uXXXX escape"))
    }

    fn check_vm_receiver(&self, recv: &EvalValue, target_desc: &str) -> EvalResult<()> {
        match recv {
            EvalValue::Opaque(_) => {
                if self.opaque_type(recv) == Some(target_desc) || self.fits(recv, target_desc)? {
                    Ok(())
                } else {
                    refuse(Reason::Opaque, "Ldexrs/Vm; opaque receiver type mismatch")
                }
            }
            other => {
                if self.instance_of(other, target_desc)? {
                    Ok(())
                } else {
                    refuse(Reason::Unmodelled, "Ldexrs/Vm; receiver type mismatch")
                }
            }
        }
    }

    fn resolve_vm_program_method(
        &mut self,
        class_desc: &str,
        method_name: &str,
        proto_desc: &str,
        want_static: bool,
        want_direct: Option<bool>,
        allow_super: bool,
    ) -> EvalResult<(MethodId, TypeId, bool)> {
        let p = self.cx.program;
        let s = p.symbols();
        let ty = s
            .lookup_type(class_desc)
            .filter(|&t| self.is_program_class(t))
            .ok_or(Refusal::new(
                Reason::Unmodelled,
                "Ldexrs/Vm; class not found",
            ))?;
        let name_id = s.lookup_string(method_name).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; method not found",
        ))?;
        let proto_id = s.lookup_proto_desc(proto_desc).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; proto not found",
        ))?;

        let max_hops = if allow_super {
            crate::sandbox::MAX_SUPERCLASS_DEPTH
        } else {
            1
        };
        for c in std::iter::once(ty)
            .chain(p.superclass_chain(ty))
            .take(max_hops)
        {
            if !self.is_program_class(c) {
                break;
            }
            self.charge(1)?;
            if let Some(mid) = s.find_method(c, name_id, proto_id) {
                if let Some((cd, idx)) = p.method_def(mid) {
                    if cd.ty == c {
                        if let Some(md) = cd.methods.get(idx) {
                            if md.access.is_static() != want_static {
                                return refuse(
                                    Reason::Unmodelled,
                                    if want_static {
                                        "Ldexrs/Vm; method is not static"
                                    } else {
                                        "Ldexrs/Vm; method is static"
                                    },
                                );
                            }
                            if let Some(direct) = want_direct {
                                if direct && !md.access.is_private() {
                                    return refuse(
                                        Reason::Unmodelled,
                                        "Ldexrs/Vm; callDirect requires a private instance method",
                                    );
                                }
                                if !direct && md.access.is_private() {
                                    return refuse(
                                        Reason::Unmodelled,
                                        "Ldexrs/Vm; callVirtual cannot invoke a private method (use callDirect)",
                                    );
                                }
                            }
                            return Ok((md.id, cd.ty, cd.is_interface()));
                        }
                    }
                }
            }
        }
        refuse(Reason::Unmodelled, "Ldexrs/Vm; method not found")
    }

    fn resolve_vm_program_field(
        &mut self,
        class_desc: &str,
        field_name: &str,
        field_desc: &str,
        want_static: bool,
    ) -> EvalResult<(FieldId, TypeId)> {
        let p = self.cx.program;
        let s = p.symbols();
        let ty = s
            .lookup_type(class_desc)
            .filter(|&t| self.is_program_class(t))
            .ok_or(Refusal::new(
                Reason::Unmodelled,
                "Ldexrs/Vm; class not found",
            ))?;
        let name_id = s.lookup_string(field_name).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; field not found",
        ))?;
        let field_ty_id = s.lookup_type(field_desc).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; field type not found",
        ))?;

        for c in std::iter::once(ty)
            .chain(p.superclass_chain(ty))
            .take(crate::sandbox::MAX_SUPERCLASS_DEPTH)
        {
            if !self.is_program_class(c) {
                break;
            }
            self.charge(1)?;
            if let Some(fid) = s.find_field(c, name_id, field_ty_id) {
                if let Some((cd_id, def_idx)) = p.resolve_field_def(fid) {
                    if let Some(cd) = p.get_class_by_id(cd_id) {
                        if let Some(fd) = cd.fields.get(def_idx) {
                            if fd.is_static == want_static {
                                return Ok((fd.id, cd.ty));
                            }
                            return refuse(
                                Reason::Unmodelled,
                                if want_static {
                                    "Ldexrs/Vm; field is not static"
                                } else {
                                    "Ldexrs/Vm; field is static"
                                },
                            );
                        }
                    }
                }
            }
        }
        refuse(Reason::Unmodelled, "Ldexrs/Vm; field not found")
    }

    fn vm_unbox_varargs(
        &mut self,
        varargs: &EvalValue,
        params: &[&str],
    ) -> EvalResult<Vec<EvalValue>> {
        let len = match self.heap.array_of(varargs)? {
            None => 0,
            Some(a) => match &a.data {
                ArrData::L(items) => items.len(),
                _ => {
                    return refuse(Reason::Unmodelled, "Ldexrs/Vm; varargs must be Object[]");
                }
            },
        };
        self.charge(1u64.saturating_add(len as u64))?;
        if len != params.len() {
            return refuse(Reason::Unmodelled, "Ldexrs/Vm; argument count mismatch");
        }
        let items: Vec<EvalValue> = match self.heap.array_of(varargs)? {
            None => Vec::new(),
            Some(a) => match &a.data {
                ArrData::L(items) => items.clone(),
                _ => {
                    return refuse(Reason::Unmodelled, "Ldexrs/Vm; varargs must be Object[]");
                }
            },
        };
        let mut out = Vec::with_capacity(items.len());
        for (item, &param) in items.iter().zip(params) {
            out.push(self.vm_unbox_value(item, param)?);
        }
        Ok(out)
    }

    fn vm_unbox_value(&self, v: &EvalValue, want: &str) -> EvalResult<EvalValue> {
        if is_reference(want) {
            return match v {
                v if v.is_null() => Ok(EvalValue::Null),
                EvalValue::Opaque(_) => {
                    if self.opaque_type(v) == Some(want) || self.fits(v, want)? {
                        Ok(v.clone())
                    } else {
                        refuse(Reason::Opaque, "Ldexrs/Vm; opaque argument type mismatch")
                    }
                }
                other => {
                    if self.instance_of(other, want)? {
                        Ok(other.clone())
                    } else {
                        refuse(Reason::Unmodelled, "Ldexrs/Vm; reference type mismatch")
                    }
                }
            };
        }
        let (kind, bits) = match v {
            v if v.is_null() => {
                return refuse(Reason::Unmodelled, "Ldexrs/Vm; null for primitive argument");
            }
            EvalValue::Ref(id) => match self.heap.get(*id) {
                Some(Obj::Boxed(k, b)) => (*k, *b),
                _ => {
                    return refuse(Reason::Unmodelled, "Ldexrs/Vm; expected boxed primitive");
                }
            },
            EvalValue::Opaque(_) => {
                return refuse(Reason::Opaque, "Ldexrs/Vm; opaque primitive argument");
            }
            _ => return refuse(Reason::Unmodelled, "Ldexrs/Vm; primitive argument mismatch"),
        };
        unbox_vm_primitive(kind, bits, want).ok_or(Refusal::new(
            Reason::Unmodelled,
            "Ldexrs/Vm; primitive conversion mismatch",
        ))
    }

    fn vm_box_return(&mut self, out: Option<EvalValue>, ret: &str) -> EvalResult<EvalValue> {
        match out {
            None => Ok(EvalValue::Null),
            Some(v) => self.vm_box_value(v, ret),
        }
    }

    fn vm_box_value(&mut self, v: EvalValue, desc: &str) -> EvalResult<EvalValue> {
        let Some(kind) = BoxKind::of_prim(desc) else {
            return Ok(v);
        };
        let bits = match (&v, kind) {
            (EvalValue::I32(x), BoxKind::Boolean) => i64::from(*x != 0),
            (EvalValue::I32(x), BoxKind::Byte) => i64::from(*x as i8),
            (EvalValue::I32(x), BoxKind::Char) => i64::from(*x as u16),
            (EvalValue::I32(x), BoxKind::Short) => i64::from(*x as i16),
            (EvalValue::I32(x), BoxKind::Int) => i64::from(*x),
            (EvalValue::I32(x), BoxKind::Float) => i64::from(*x as u32),
            (EvalValue::I64(x), BoxKind::Long | BoxKind::Double) => *x,
            _ => return refuse(Reason::Unmodelled, "Ldexrs/Vm; primitive return mismatch"),
        };
        Ok(EvalValue::Ref(self.heap.alloc(Obj::Boxed(kind, bits))?))
    }

    /// Default silent stubs for `android.util.Log`, sandbox `System.out`/`System.err`
    /// (`PrintStream`), and `Throwable.printStackTrace()` in `EvalMode::Sandbox` when
    /// `policy.sandbox.silent_logging` is enabled. Never fires in `EvalMode::PureFold`.
    fn try_silent_logging_call(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.policy.is_sandbox() || !self.policy.sandbox.silent_logging {
            return None;
        }
        let class = &*names.class;
        let name = &*names.name;
        let desc = &*names.desc;
        let ret = &*names.ret;

        if kind == InvokeKind::Static && class == "Landroid/util/Log;" {
            if matches!(name, "v" | "d" | "i" | "w" | "e" | "wtf" | "println") && ret == "I" {
                return Some((|| {
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(0)))
                })());
            }
            if name == "isLoggable" && desc == "(Ljava/lang/String;I)Z" {
                return Some((|| {
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(0)))
                })());
            }
            if name == "getStackTraceString" && desc == "(Ljava/lang/Throwable;)Ljava/lang/String;"
            {
                return Some((|| {
                    self.charge(1)?;
                    self.heap.string(Vec::new()).map(Some)
                })());
            }
            return None;
        }

        if kind == InvokeKind::Static {
            return None;
        }

        let recv = args.first()?;
        if recv.is_null() {
            return None;
        }

        if class == "Ljava/io/PrintStream;"
            && matches!(name, "print" | "println" | "flush" | "printf" | "format")
            && self.is_sandbox_print_stream(recv)
        {
            if ret == "V" {
                return Some((|| {
                    self.charge(1)?;
                    Ok(None)
                })());
            }
            if ret == "Ljava/io/PrintStream;" {
                let recv_clone = recv.clone();
                return Some((|| {
                    self.charge(1)?;
                    Ok(Some(recv_clone))
                })());
            }
        }

        if name == "printStackTrace"
            && (desc == "()V"
                || (desc == "(Ljava/io/PrintStream;)V"
                    && args.get(1).is_some_and(|s| self.is_sandbox_print_stream(s))))
        {
            let is_throwable = class == "Ljava/lang/Throwable;"
                || jdk::is_exception_class(class)
                || matches!(
                    recv,
                    EvalValue::Ref(id) if matches!(self.heap.get(*id), Some(Obj::Exception { .. }))
                );
            if is_throwable {
                return Some((|| {
                    self.charge(1)?;
                    Ok(None)
                })());
            }
        }

        None
    }

    fn is_sandbox_print_stream(&self, recv: &EvalValue) -> bool {
        match recv {
            EvalValue::Ref(id) => matches!(
                self.heap.get(*id),
                Some(Obj::Scratch(s)) if &*s.class == "Ljava/io/PrintStream;"
            ),
            EvalValue::Opaque(_) => self.opaque_type(recv) == Some("Ljava/io/PrintStream;"),
            _ => false,
        }
    }

    /// The nesting of the current evaluation: the methods on [`stack`](Self::stack) and the
    /// reflective calls under way, bounded together by [`MAX_DEPTH`].
    pub(crate) fn depth(&self) -> usize {
        self.stack.len().saturating_add(self.reflect_depth)
    }

    /// `java.lang.Object.<init>`: a no-op; a `new Object()` becomes a scratch object of
    /// class `Object`.
    fn object_init(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        if let Some(EvalValue::Ref(id)) = args.first() {
            if let Some(obj) = self.heap.get_mut(*id) {
                if matches!(obj, Obj::Uninit(c) if &**c == "Ljava/lang/Object;") {
                    *obj = Obj::Scratch(crate::value::ScratchObj {
                        class: Rc::from("Ljava/lang/Object;"),
                        fields: std::collections::BTreeMap::new(),
                    });
                }
            }
        }
        self.note_api(Some(1), Missing::Linkage)?;
        Ok(None)
    }

    /// Records that opaque value `id` was used as a receiver (§5.1).
    pub(crate) fn note_receiver(&mut self, id: crate::value::OpaqueId) {
        if let Some(slot) = self.opaques.get(id.0 as usize).and_then(|o| o.slot) {
            if self.effects.receivers.insert(slot) {
                self.receiver_log.push(slot);
            }
        }
    }

    /// A virtual or interface call, dispatched on the receiver.
    fn dispatch(
        &mut self,
        kind: InvokeKind,
        m: MethodId,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "receiver"))?;
        match &recv {
            r if r.is_null() => {
                self.throw_runtime("Ljava/lang/NullPointerException;", None, "null receiver")
            }
            EvalValue::Opaque(id) => {
                let id = *id;
                // Interpreted only when dispatch does not depend on the receiver.
                match self.program_def(m, kind)? {
                    Some((def, access, class, has_code)) => {
                        let class_final = self
                            .cx
                            .program
                            .class(class)
                            .is_some_and(|c| c.access.is_final());
                        let fixed = access.is_private()
                            || access.is_final()
                            || access.contains(AccessFlags::CONSTRUCTOR)
                            || class_final;
                        if !fixed {
                            return refuse(Reason::Opaque, "overridable method on opaque receiver");
                        }
                        self.note_receiver(id);
                        self.interpret(def, access, has_code, args)
                    }
                    None => refuse(Reason::Opaque, "framework call on opaque receiver"),
                }
            }
            EvalValue::Ref(id) => {
                // Only the run-time class is read: the object itself is never copied.
                let receiver = match self.heap.get(*id) {
                    Some(Obj::Scratch(s)) => Receiver::Scratch(Rc::clone(&s.class)),
                    Some(Obj::Uninit(_)) => Receiver::Uninit,
                    Some(Obj::Remote { class, .. }) => Receiver::Remote(Rc::from(&**class)),
                    Some(Obj::Exception { class, .. }) => Receiver::Jdk {
                        class: Rc::from(&**class),
                        is_exception: true,
                    },
                    Some(other) => Receiver::Jdk {
                        class: other.class(),
                        is_exception: false,
                    },
                    None => return refuse(Reason::Unmodelled, "dangling"),
                };
                match receiver {
                    Receiver::Scratch(class) => {
                        let start = self
                            .cx
                            .program
                            .symbols()
                            .lookup_type(&class)
                            .ok_or(Refusal::new(Reason::Unmodelled, "scratch class"))?;
                        let key = SelectKey {
                            start,
                            call: Some((m, kind)),
                            name: Rc::clone(&names.name),
                            desc: Rc::clone(&names.desc),
                        };
                        let selected = self.select(key, |ev| ev.target(m, kind))?;
                        self.run_selected(selected, args, names)
                    }
                    Receiver::Uninit => {
                        refuse(Reason::Unmodelled, "call on an uninitialised object")
                    }
                    Receiver::Remote(runtime) => {
                        self.session_member(&runtime, &names.name, &names.desc, args)
                    }
                    Receiver::Jdk {
                        class: runtime,
                        is_exception,
                    } => {
                        if !(is_exception
                            && matches!(
                                &*names.class,
                                "Ljava/lang/Throwable;"
                                    | "Ljava/lang/Exception;"
                                    | "Ljava/lang/RuntimeException;"
                                    | "Ljava/lang/Error;"
                                    | "Ljava/lang/Object;"
                            ))
                        {
                            self.check_named_class(&runtime, &names.class)?;
                        }
                        if self.policy.is_sandbox() {
                            if let Some(res) = self.try_sandbox_member_reflection(
                                &runtime,
                                &names.name,
                                &names.desc,
                                args,
                            ) {
                                return res;
                            }
                        }
                        let row = jdk::lookup_dispatched(
                            &names.class,
                            &runtime,
                            &names.name,
                            &names.desc,
                            self.cx.opts.min_sdk,
                        )
                        .or_else(|| {
                            // A member a JDK supertype of the run-time class declares
                            // (`Method.setAccessible` is `AccessibleObject`'s).
                            jdk::jdk_supertypes(&runtime)
                                .iter()
                                .find_map(|sup| jdk::lookup(sup, &names.name, &names.desc))
                        })
                        .or_else(|| {
                            is_exception
                                .then(|| {
                                    jdk::lookup("Ljava/lang/Throwable;", &names.name, &names.desc)
                                })
                                .flatten()
                        })
                        .or_else(|| {
                            // Object's own members on any modelled object.
                            jdk::lookup("Ljava/lang/Object;", &names.name, &names.desc)
                        });
                        self.jdk_row(row, args, names)
                    }
                }
            }
            EvalValue::Class(_) => {
                // A member of `Class` (§8.1), or `Object`'s on a `Class` value.
                self.check_named_class("Ljava/lang/Class;", &names.class)?;
                if self.policy.is_sandbox() {
                    if let Some(res) =
                        self.try_sandbox_class_reflection(&names.name, &names.desc, args)
                    {
                        return res;
                    }
                }
                let row = jdk::lookup_dispatched(
                    &names.class,
                    "Ljava/lang/Class;",
                    &names.name,
                    &names.desc,
                    self.cx.opts.min_sdk,
                );
                self.jdk_row(row, args, names)
            }
            _ => refuse(Reason::Unmodelled, "call on a primitive"),
        }
    }

    /// The access flags and code presence of program method definition `def`.
    fn def_flags(&self, def: MethodId) -> EvalResult<(AccessFlags, bool)> {
        let (cd, i) = self
            .cx
            .program
            .method_def(def)
            .ok_or(Refusal::new(Reason::Unmodelled, "method def"))?;
        let md = cd
            .methods
            .get(i)
            .ok_or(Refusal::new(Reason::Unmodelled, "method def"))?;
        Ok((md.access, md.code.is_some()))
    }

    /// Runs what a selection chose: the program method, or the framework's row of the
    /// member on the class where the program classes end (`Object`'s as a fallback).
    fn run_selected(
        &mut self,
        selected: Selected,
        args: &[EvalValue],
        names: &MethodNames,
    ) -> EvalResult<Option<EvalValue>> {
        match selected {
            Selected::Program(def) => {
                let (access, has_code) = self.def_flags(def)?;
                self.interpret(def, access, has_code, args)
            }
            Selected::Framework(class) => {
                let row = jdk::lookup(&class, &names.name, &names.desc)
                    .or_else(|| {
                        jdk::jdk_supertypes(&class)
                            .iter()
                            .find_map(|sup| jdk::lookup(sup, &names.name, &names.desc))
                    })
                    .or_else(|| jdk::lookup("Ljava/lang/Object;", &names.name, &names.desc));
                self.jdk_row(row, args, names)
            }
        }
    }

    /// The method `m` resolves to with `kind` (JVMS §5.4.6's mR).
    fn target(&self, m: MethodId, kind: InvokeKind) -> EvalResult<Target> {
        let p = self.cx.program;
        if let Some((def, access, class, _)) = self.program_def(m, kind)? {
            return Ok(Target {
                class,
                access,
                interface: p
                    .class(class)
                    .is_some_and(dexrs_model::ClassDef::is_interface),
                def: Some(def),
            });
        }
        let (class, decl) = p
            .resolve_method_decl(m, kind)
            .ok_or(Refusal::new(Reason::Unmodelled, "framework method"))?;
        Ok(Target {
            class,
            access: decl.access,
            interface: p
                .class_decl(class)
                .is_some_and(|d| d.class_access.is_interface()),
            def: None,
        })
    }

    /// The method a virtual call selects from class `key.start` on (JVMS §5.4.6), cached
    /// for the evaluator's life; every use charges the walk that made it. `target` gives
    /// the resolved method on a miss.
    fn select(
        &mut self,
        key: SelectKey,
        target: impl FnOnce(&Self) -> EvalResult<Target>,
    ) -> EvalResult<Selected> {
        let (out, cost) = if let Some(hit) = self.selections.get(&key) {
            hit.clone()
        } else {
            let made = match target(self) {
                Ok(t) => self.select_walk(key.start, &t, &key.name, &key.desc),
                Err(r) => (Err(r), 1),
            };
            self.selections.insert(key, made.clone());
            made
        };
        self.charge(cost)?;
        out
    }

    /// JVMS §5.4.6 selection of an override of `target` from class `start` up, over the
    /// program classes, then the framework; the result and the classes and interfaces the
    /// walk visited (its fuel).
    ///
    /// A candidate is a non-static, non-private method of the same name and descriptor in a
    /// class of the chain below the target's class. It overrides the target (JVMS §5.4.5)
    /// when the target, or a candidate above it that overrides the target, is public or
    /// protected, or is package-private in the candidate's runtime package (the same package
    /// and the same side of the program/framework boundary); the selected method is the
    /// lowest candidate that overrides. Private methods are direct in DEX and never
    /// selected (except a private target itself). A candidate that does not override
    /// because of a package-private target is refused below API 16, where Dalvik's vtable
    /// let it override (`class_linker.cc` `LinkVirtualMethods` at android-9.0.0_r1: "Before
    /// Android 4.1, the package-private method `super_method` might have been incorrectly
    /// overridden").
    fn select_walk(&self, start: TypeId, target: &Target, name: &str, desc: &str) -> Selection {
        let p = self.cx.program;
        let s = p.symbols();
        let mut cost: u64 = 1;
        if target.access.is_private() {
            return (
                target
                    .def
                    .map(Selected::Program)
                    .ok_or(Refusal::new(Reason::Unmodelled, "private framework method")),
                cost,
            );
        }
        let lookup = s.lookup_string(name).zip(s.lookup_proto_desc(desc));
        // The candidates, lowest first.
        let mut candidates: Vec<(TypeId, MethodId, AccessFlags)> = Vec::new();
        let mut reached = false;
        let mut framework = None;
        for c in std::iter::once(start)
            .chain(p.superclass_chain(start))
            .take(4096)
        {
            cost += 1;
            if c == target.class {
                reached = true;
                break;
            }
            if !self.is_program_class(c) {
                framework = Some(c);
                break;
            }
            let Some(cd) = p.class(c) else {
                return (refuse(Reason::Unmodelled, "class"), cost);
            };
            let md = lookup
                .and_then(|(n, pr)| s.find_method(c, n, pr))
                .and_then(|id| p.method_def(id))
                .filter(|(def, _)| def.ty == c)
                .and_then(|(def, i)| def.methods.get(i));
            match md {
                Some(md) => {
                    if !md.access.is_static() && !md.access.is_private() {
                        candidates.push((c, md.id, md.access));
                    }
                }
                None if candidates.is_empty() => {
                    // A default method of the class's interfaces: not modelled.
                    if let Some((n, pr)) = lookup {
                        let (has, visited) = self.has_default(&cd.interfaces, n, pr);
                        cost += visited;
                        if has {
                            return (refuse(Reason::Unmodelled, "default method dispatch"), cost);
                        }
                    }
                }
                None => {}
            }
        }
        if !reached
            && !target.interface
            && (framework.is_none() || self.is_program_class(target.class))
        {
            return (
                refuse(Reason::Unmodelled, "receiver outside the resolved class"),
                cost,
            );
        }
        let same_package = |a: TypeId, b: TypeId| {
            self.is_program_class(a) == self.is_program_class(b)
                && package_of(self.desc(a)) == package_of(self.desc(b))
        };
        // Top-down: the overriders of the target, transitively.
        let mut overriders: Vec<(TypeId, AccessFlags)> = vec![(target.class, target.access)];
        let mut selected: Option<(MethodId, AccessFlags)> = None;
        let mut not_overriding = false;
        for &(c, id, access) in candidates.iter().rev() {
            let overrides = if target.interface {
                if !access.is_public() {
                    return (
                        refuse(Reason::Unmodelled, "non-public interface implementation"),
                        cost,
                    );
                }
                true
            } else {
                overriders
                    .iter()
                    .any(|&(x, xa)| xa.is_public() || xa.is_protected() || same_package(x, c))
            };
            if overrides {
                overriders.push((c, access));
                selected = Some((id, access));
            } else {
                not_overriding = true;
            }
        }
        if not_overriding && self.cx.opts.min_sdk < 16 {
            return (
                refuse(Reason::Platform, "package-private override below API 16"),
                cost,
            );
        }
        let out = match (selected, target.def, reached) {
            (Some((_, access)), ..) if access.is_abstract() => {
                refuse(Reason::Unmodelled, "abstract method")
            }
            (Some((id, _)), ..) => Ok(Selected::Program(id)),
            (None, Some(_), true) if target.access.is_abstract() => {
                refuse(Reason::Unmodelled, "abstract method")
            }
            (None, Some(def), true) => Ok(Selected::Program(def)),
            (None, None, true) => Ok(Selected::Framework(Rc::from(self.desc(target.class)))),
            (None, ..) => match framework {
                Some(f) if !target.interface => Ok(Selected::Framework(Rc::from(self.desc(f)))),
                _ => refuse(
                    Reason::Unmodelled,
                    "interface method without a class implementation",
                ),
            },
        };
        (out, cost)
    }

    /// `invoke-super` of a class method: selected from the direct superclass of the calling
    /// method's class, as ART does (`FindSuperMethodToCall`, `entrypoint_utils-inl.h` at
    /// android-9.0.0_r1), whatever class the reference names. `None` for a call of an
    /// interface's method (`I.super.m()`), which runs the resolved method itself.
    fn invoke_super(
        &mut self,
        m: MethodId,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalResult<Option<EvalValue>>>> {
        let p = self.cx.program;
        let named = p.symbols().get_method(m).map(|s| s.class);
        let named_interface = named.is_some_and(|t| {
            p.class_decl(t)
                .is_some_and(|d| d.class_access.is_interface())
        });
        if named_interface {
            return Ok(None);
        }
        let recv = args
            .first()
            .ok_or(Refusal::new(Reason::Unmodelled, "receiver"))?;
        if recv.is_null() {
            return self.throw_runtime("Ljava/lang/NullPointerException;", None, "null receiver");
        }
        if &*names.name == "<init>" {
            return Ok(None);
        }
        let caller = self
            .stack
            .last()
            .and_then(|&c| p.symbols().get_method(c))
            .map(|s| s.class)
            .ok_or(Refusal::new(Reason::Unmodelled, "calling method"))?;
        let Some(start) = p.superclass(caller) else {
            return refuse(Reason::Unmodelled, "superclass of the calling class");
        };
        if let Some(EvalValue::Opaque(id)) = args.first() {
            self.note_receiver(*id);
        }
        let key = SelectKey {
            start,
            call: Some((m, InvokeKind::Super)),
            name: Rc::clone(&names.name),
            desc: Rc::clone(&names.desc),
        };
        let selected = self.select(key, |ev| ev.target(m, InvokeKind::Super))?;
        Ok(Some(self.run_selected(selected, args, names)))
    }

    /// Whether program interface `i` (or a superinterface) declares a non-abstract method
    /// `name` with `proto`.
    /// Whether program interface one of `interfaces` (or a superinterface) declares a
    /// non-abstract method `name` with `proto`, and the interfaces visited.
    fn has_default(
        &self,
        interfaces: &[TypeId],
        name: dexrs_model::StringId,
        proto: dexrs_model::ProtoId,
    ) -> (bool, u64) {
        let p = self.cx.program;
        let s = p.symbols();
        let mut work = interfaces.to_vec();
        let mut seen = std::collections::BTreeSet::new();
        while let Some(t) = work.pop() {
            if !seen.insert(t) || seen.len() > 512 {
                continue;
            }
            if let Some(cd) = p.class(t) {
                let declared = s
                    .find_method(t, name, proto)
                    .and_then(|id| p.method_def(id))
                    .filter(|(def, _)| def.ty == t)
                    .and_then(|(def, i)| def.methods.get(i));
                if declared.is_some_and(|md| !md.access.is_abstract() && !md.access.is_static()) {
                    return (true, seen.len() as u64);
                }
                work.extend(cd.interfaces.iter().copied());
            }
        }
        (false, seen.len() as u64)
    }

    /// Interprets program method `def`.
    pub(crate) fn interpret(
        &mut self,
        def: MethodId,
        access: AccessFlags,
        has_code: bool,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if !has_code || access.intersects(AccessFlags::NATIVE.with(AccessFlags::ABSTRACT)) {
            if self.policy.is_sandbox() {
                if let Ok(names) = self.names(def) {
                    let (kind, reason) = if access.contains(AccessFlags::NATIVE) {
                        (
                            MissingEnvKind::NativeMethod,
                            "native method has no DEX implementation",
                        )
                    } else {
                        (MissingEnvKind::Method, "abstract or codeless method")
                    };
                    self.record_missing_env(kind, &names.class, &names.name, &names.desc, reason);
                }
            }
            return refuse(Reason::Unmodelled, "native or abstract method");
        }
        if access.contains(AccessFlags::DECLARED_SYNCHRONIZED)
            || access.contains(AccessFlags::SYNCHRONIZED)
        {
            // A synchronized method locks its receiver or class; on a scratch object or a
            // class whose monitor nobody else holds in an evaluation, that is a no-op.
        }
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "call depth");
        }
        let ir = self.body(def)?;
        self.stack.push(def);
        let out = self.run_body(&ir, args);
        self.stack.pop();
        out
    }

    /// Calls a JDK row (or refuses when there is none).
    fn jdk_row(
        &mut self,
        row: Option<&'static JdkMember>,
        args: &[EvalValue],
        names: &MethodNames,
    ) -> EvalResult<Option<EvalValue>> {
        let Some(row) = row else {
            self.note_api(None, Missing::Linkage)?;
            // In Sandbox mode with a Protocol v2 JdkSession, delegate external JDK calls not
            // handled in pure Rust directly to the session whitelist.
            if self.has_sandbox_session() {
                return self.session_member(&names.class, &names.name, &names.desc, args);
            }
            // A member without a row on a helper object: the helper's whitelist decides.
            let recipe = args.first().is_some_and(|a| self.is_recipe(a))
                && names.params.len() + 1 == args.len();
            if recipe {
                if let Some(runtime) = args.first().and_then(|a| self.heap.runtime_desc(a)) {
                    self.check_named_class(&runtime, &names.class)?;
                }
                let res = self.helper_member(&names.class, &names.name, &names.desc, args);
                if let Err(ref r) = res {
                    if matches!(
                        r.reason,
                        Reason::Unmodelled | Reason::HelperAbsent | Reason::Platform
                    ) {
                        self.record_missing_env(
                            MissingEnvKind::Method,
                            &names.class,
                            &names.name,
                            &names.desc,
                            r.to_string(),
                        );
                    }
                }
                return res;
            }
            self.record_missing_env(
                MissingEnvKind::Method,
                &names.class,
                &names.name,
                &names.desc,
                "unmodelled framework method",
            );
            return refuse(Reason::Unmodelled, "framework member");
        };
        let effective_api = if &*names.class == "Ljava/util/zip/Checksum;"
            && &*names.name == "update"
            && &*names.desc == "([B)V"
        {
            row.api.max(33)
        } else {
            row.api
        };
        self.note_api(Some(effective_api), Missing::Linkage)?;
        if args.iter().any(|a| matches!(a, EvalValue::Par(_))) {
            return refuse(Reason::Opaque, "parity value as a JDK argument");
        }
        let out = self.run_jdk_row(row, args);
        // The arrays the member wrote in place (a writable root argument's copy among them).
        let written = self.heap.take_written();
        self.effects.written_args.extend(written);
        if let Err(r) = out {
            if matches!(
                r.reason,
                Reason::Unmodelled | Reason::HelperAbsent | Reason::Platform
            ) {
                self.record_missing_env(
                    MissingEnvKind::Method,
                    &names.class,
                    &names.name,
                    &names.desc,
                    r.to_string(),
                );
            }
            if r.reason == Reason::Throws && self.pending_exception.is_none() {
                if let Some(exc_class) = jdk::classify_jdk_throw(row.class, row.name, r.detail) {
                    let stack = self.capture_stack();
                    if let Ok(id) = self.heap.alloc(Obj::Exception {
                        class: Box::from(exc_class),
                        message: Some(Box::from(r.detail)),
                        message_known: false,
                        cause: None,
                        stack,
                    }) {
                        self.pending_exception = Some(id);
                    }
                }
            }
            return Err(r);
        }
        out
    }

    /// That a call naming class `named` may run on a modelled JDK object of run-time class
    /// `runtime`: `named` is that class, `Object` or one of its JDK supertypes. A modelled JDK
    /// class implements no program interface, so an `invoke-interface` of one throws
    /// `IncompatibleClassChangeError` there (ART's verifier does not check interface
    /// receivers).
    ///
    /// # Errors
    ///
    /// [`Reason::Throws`] for a program interface, [`Reason::Unmodelled`] for any other
    /// class.
    fn check_named_class(&self, runtime: &str, named: &str) -> EvalResult<()> {
        if named == runtime || jdk::is_jdk_supertype(runtime, named) {
            return Ok(());
        }
        let program_interface = self
            .cx
            .program
            .symbols()
            .lookup_type(named)
            .filter(|&t| self.is_program_class(t))
            .and_then(|t| self.cx.program.class(t))
            .is_some_and(dexrs_model::ClassDef::is_interface);
        if program_interface {
            refuse(
                Reason::Throws,
                "IncompatibleClassChangeError: a program interface on a JDK object",
            )
        } else {
            refuse(
                Reason::Unmodelled,
                "a call naming another class on a JDK object",
            )
        }
    }

    /// Whether the initialisation of program class `ty` is guaranteed at the current point:
    /// a method of the class or of a subclass is running, or a simulation is initialising it
    /// (JLS §12.4.2 step 3).
    ///
    /// Each frame's superclass walk is charged, one unit per class visited.
    pub(crate) fn init_guaranteed(&mut self, ty: TypeId) -> EvalResult<bool> {
        if let Some(sim) = &self.sim {
            if sim.classes.contains(&ty) {
                return Ok(true);
            }
        }
        let p = self.cx.program;
        let mut visited: u64 = 0;
        let mut found = false;
        let mut classes: Vec<TypeId> = Vec::new();
        for &m in &self.stack {
            if let Some(s) = p.symbols().get_method(m) {
                if !classes.contains(&s.class) {
                    classes.push(s.class);
                }
            }
        }
        for class in classes {
            visited += 1;
            if class == ty {
                found = true;
                break;
            }
            for c in p.superclass_chain(class).take(4096) {
                visited += 1;
                if c == ty {
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        self.charge(visited)?;
        Ok(found)
    }

    /// Calls `obj`'s program override of `name` with `desc`, or `None` when the class
    /// does not override `Object`'s.
    fn program_override(
        &mut self,
        obj: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Override> {
        let class = match self.heap.get(obj) {
            Some(Obj::Scratch(s)) => Rc::clone(&s.class),
            _ => return refuse(Reason::Unmodelled, "not a scratch object"),
        };
        let p = self.cx.program;
        let start = p
            .symbols()
            .lookup_type(&class)
            .ok_or(Refusal::new(Reason::Unmodelled, "scratch class"))?;
        let key = SelectKey {
            start,
            call: None,
            name: Rc::from(name),
            desc: Rc::from(desc),
        };
        // `Object`'s public member is the resolved method.
        let object = Target {
            class: p.object_type(),
            access: AccessFlags::PUBLIC,
            interface: false,
            def: None,
        };
        match self.select(key, |_| Ok(object))? {
            Selected::Program(def) => {
                let (access, has_code) = self.def_flags(def)?;
                self.interpret(def, access, has_code, args)
                    .map(Override::Returned)
            }
            Selected::Framework(_) => Ok(Override::Inherited),
        }
    }
}

/// What a scratch object's own override of an `Object` member returned.
enum Override {
    /// The class does not override the member: `Object`'s applies.
    Inherited,
    /// The override returned this.
    Returned(Option<EvalValue>),
}

/// Whether a JVM field/parameter/return descriptor denotes a reference type (`L...;` or `[...`).
fn is_ref_descriptor(desc: &str) -> bool {
    desc.starts_with('L') || desc.starts_with('[')
}

/// Whether a method-wire parameter descriptor `repl` is type/width-compatible with target
/// parameter descriptor `target`: primitives require exact match (`I` vs `J`, `I` vs `L...;`
/// refused), references match any reference descriptor.
fn wire_param_compatible(target: &str, repl: &str) -> bool {
    if is_ref_descriptor(target) {
        is_ref_descriptor(repl)
    } else {
        target == repl
    }
}

/// Whether a method-wire replacement return descriptor `repl_ret` is compatible with target
/// return descriptor `target_ret`: `V` callers discard any return value; non-void callers
/// require exact primitive match or reference-to-reference match.
fn wire_return_compatible(target_ret: &str, repl_ret: &str) -> bool {
    if target_ret == "V" {
        true
    } else if repl_ret == "V" {
        false
    } else if is_ref_descriptor(target_ret) {
        is_ref_descriptor(repl_ret)
    } else {
        target_ret == repl_ret
    }
}

/// Normalizes a `Ldexrs/Vm;` class descriptor: descriptors already shaped `L...;` are used as-is;
/// dotted or slash-separated class names (`vdc.xf.ml.Vo`) are converted to `Lvdc/xf/ml/Vo;`.
fn normalize_class_desc(raw: &str) -> String {
    if raw.starts_with('L') && raw.ends_with(';') && raw.len() >= 3 {
        raw.to_owned()
    } else {
        let internal = raw.replace('.', "/");
        format!("L{internal};")
    }
}

/// Unboxes a [`Obj::Boxed`] value `(kind, bits)` to primitive descriptor `want`, applying
/// standard JLS §5.1.2 widening conversions.
#[allow(
    clippy::cast_precision_loss,
    reason = "JLS §5.1.2 widening to float/double rounds to nearest, as Rust's casts do"
)]
fn unbox_vm_primitive(kind: BoxKind, bits: i64, want: &str) -> Option<EvalValue> {
    let from = kind.prim();
    if from == want {
        return Some(match kind {
            BoxKind::Boolean => EvalValue::I32(i32::from(bits != 0)),
            BoxKind::Byte => EvalValue::I32(i32::from(bits as i8)),
            BoxKind::Char => EvalValue::I32(i32::from(bits as u16)),
            BoxKind::Short => EvalValue::I32(i32::from(bits as i16)),
            BoxKind::Int => EvalValue::I32(bits as i32),
            BoxKind::Float => EvalValue::I32(bits as u32 as i32),
            BoxKind::Long | BoxKind::Double => EvalValue::I64(bits),
        });
    }
    let int_like = matches!(
        kind,
        BoxKind::Byte | BoxKind::Short | BoxKind::Char | BoxKind::Int
    );
    let widens = match from {
        "B" => matches!(want, "S" | "I" | "J" | "F" | "D"),
        "S" | "C" => matches!(want, "I" | "J" | "F" | "D"),
        "I" => matches!(want, "J" | "F" | "D"),
        "J" => matches!(want, "F" | "D"),
        "F" => want == "D",
        _ => false,
    };
    if !widens {
        return None;
    }
    Some(match want {
        "S" | "I" => EvalValue::I32(bits as i32),
        "J" => EvalValue::I64(bits),
        "F" if int_like => EvalValue::I32((bits as i32 as f32).to_bits() as i32),
        "F" => EvalValue::I32((bits as f32).to_bits() as i32),
        "D" if int_like => EvalValue::I64(f64::from(bits as i32).to_bits() as i64),
        "D" if kind == BoxKind::Long => EvalValue::I64((bits as f64).to_bits() as i64),
        "D" => EvalValue::I64(f64::from(f32::from_bits(bits as u32)).to_bits() as i64),
        _ => return None,
    })
}

/// The package of a class descriptor (`La/b/C;` is `a/b`).
fn package_of(desc: &str) -> &str {
    let body = desc.trim_start_matches('[');
    let body = body.strip_prefix('L').unwrap_or(body);
    body.rfind('/').map_or("", |i| &body[..i])
}

impl Host for Evaluator<'_, '_> {
    fn heap(&self) -> &Heap {
        &self.heap
    }

    fn heap_mut(&mut self) -> &mut Heap {
        &mut self.heap
    }

    fn opts(&self) -> &DeobfOptions {
        self.cx.opts
    }

    fn charge(&mut self, units: u64) -> EvalResult<()> {
        Evaluator::charge(self, units)
    }

    fn program_to_string(&mut self, obj: ObjId) -> EvalResult<Rc<[u16]>> {
        match self.program_override(
            obj,
            "toString",
            "()Ljava/lang/String;",
            &[EvalValue::Ref(obj)],
        )? {
            Override::Returned(Some(v)) => self
                .heap
                .str_of(&v)?
                .ok_or(Refusal::new(Reason::Unmodelled, "toString returned null")),
            Override::Returned(None) => refuse(Reason::Unmodelled, "toString returned nothing"),
            Override::Inherited => refuse(Reason::Identity, "Object.toString"),
        }
    }

    fn program_hash_code(&mut self, obj: ObjId) -> EvalResult<i32> {
        match self.program_override(obj, "hashCode", "()I", &[EvalValue::Ref(obj)])? {
            Override::Returned(Some(EvalValue::I32(h))) => Ok(h),
            Override::Returned(_) => refuse(Reason::Unmodelled, "hashCode result"),
            Override::Inherited => refuse(Reason::Identity, "Object.hashCode"),
        }
    }

    fn recipe_to_string(&mut self, obj: ObjId) -> EvalResult<Rc<[u16]>> {
        let class = self
            .heap
            .get(obj)
            .map(Obj::class)
            .ok_or(Refusal::new(Reason::Unmodelled, "dangling"))?;
        let v = self
            .helper_member(
                &class,
                "toString",
                "()Ljava/lang/String;",
                &[EvalValue::Ref(obj)],
            )?
            .ok_or(Refusal::new(
                Reason::Unmodelled,
                "toString returned nothing",
            ))?;
        self.heap
            .str_of(&v)?
            .ok_or(Refusal::new(Reason::Unmodelled, "toString returned null"))
    }

    fn recipe_equals(&mut self, obj: ObjId, other: &EvalValue) -> EvalResult<bool> {
        let class = self
            .heap
            .get(obj)
            .map(Obj::class)
            .ok_or(Refusal::new(Reason::Unmodelled, "dangling"))?;
        let args = [EvalValue::Ref(obj), other.clone()];
        match self.helper_member(&class, "equals", "(Ljava/lang/Object;)Z", &args)? {
            Some(EvalValue::I32(b)) => Ok(b != 0),
            _ => refuse(Reason::Unmodelled, "equals result"),
        }
    }

    fn program_equals(&mut self, obj: ObjId, other: &EvalValue) -> EvalResult<bool> {
        let args = [EvalValue::Ref(obj), other.clone()];
        match self.program_override(obj, "equals", "(Ljava/lang/Object;)Z", &args)? {
            Override::Returned(Some(EvalValue::I32(b))) => Ok(b != 0),
            Override::Returned(_) => refuse(Reason::Unmodelled, "equals result"),
            Override::Inherited => match other {
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "equals with opaque"),
                EvalValue::Ref(o) => Ok(*o == obj),
                _ => Ok(false),
            },
        }
    }

    fn is_sandbox(&self) -> bool {
        self.policy.is_sandbox()
    }

    fn allow_stack_trace(&self) -> bool {
        self.policy.allow_synthetic_stack_trace
            && (self.policy.is_sandbox() || self.caller_frame.is_some())
    }

    fn capture_stack(&self) -> Vec<crate::stack::StackFrame> {
        Evaluator::capture_stack(self)
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_class_desc, package_of};

    #[test]
    fn packages_of_descriptors() {
        assert_eq!(package_of("La/b/C;"), "a/b");
        assert_eq!(package_of("LC;"), "");
        assert_eq!(package_of("[La/C;"), "a");
    }

    #[test]
    fn normalizes_vm_class_descriptors() {
        assert_eq!(normalize_class_desc("Lvdc/xf/ml/Vo;"), "Lvdc/xf/ml/Vo;");
        assert_eq!(normalize_class_desc("vdc.xf.ml.Vo"), "Lvdc/xf/ml/Vo;");
        assert_eq!(normalize_class_desc("LA;"), "LA;");
        assert_eq!(normalize_class_desc("Vo"), "LVo;");
    }
}
