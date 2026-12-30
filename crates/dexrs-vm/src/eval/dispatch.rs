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
use dexrs_plugin::{BuildStep, MemberRef, WireValue};

use super::{Evaluator, Missing};
use crate::jdk::{self, Host, JdkMember};
use crate::options::DeobfOptions;
use crate::policy::{HookAction, HookCall, JniVmView, MemberKey, NativeCall};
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

impl MethodNames {
    /// The names of a call given as text, `None` for a malformed descriptor.
    fn parse(class: &str, name: &str, desc: &str) -> Option<Self> {
        let (params, ret) = dexrs_ir::split_method_descriptor(desc)?;
        Some(Self {
            class: Rc::from(class),
            name: Rc::from(name),
            desc: Rc::from(desc),
            ret: Rc::from(ret),
            params: params.iter().map(|&p| Rc::from(p)).collect(),
        })
    }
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

    /// Whether `ty` is defined by a re-loaded stage-2 payload (an entry labelled with
    /// [`crate::STAGE2_DEX_LABEL_PREFIX`]): such a class is visible to reflective lookups only
    /// through the dynamic `ClassLoader` that captured it, as in ART.
    pub(crate) fn is_stage2_class(&self, ty: TypeId) -> bool {
        let p = self.cx.program;
        p.class(ty)
            .and_then(|c| p.dex_info(c.dex))
            .is_some_and(|i| i.name.starts_with(crate::STAGE2_DEX_LABEL_PREFIX))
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
            Resolution::Unresolved => {
                if self.is_sandbox() {
                    if matches!(kind, InvokeKind::Virtual | InvokeKind::Interface) {
                        if let Resolution::Defined { class, def } =
                            p.resolve_method(m, InvokeKind::Direct)
                        {
                            if let Some(md) =
                                p.get_class_by_id(class).and_then(|cd| cd.methods.get(def))
                            {
                                if md.access.contains(AccessFlags::PRIVATE) {
                                    return refuse(
                                        Reason::Throws,
                                        "private method cannot be invoked via invoke-virtual (use invoke-direct or dexrs.Vm.callDirect)",
                                    );
                                }
                            }
                        }
                        if matches!(
                            p.resolve_method(m, InvokeKind::Static),
                            Resolution::Defined { .. } | Resolution::DefinedInSuper { .. }
                        ) {
                            return refuse(
                                Reason::Throws,
                                "static method cannot be invoked via invoke-virtual (use invoke-static or dexrs.Vm.callStatic)",
                            );
                        }
                    } else if matches!(kind, InvokeKind::Static)
                        && (matches!(
                            p.resolve_method(m, InvokeKind::Virtual),
                            Resolution::Defined { .. } | Resolution::DefinedInSuper { .. }
                        ) || matches!(
                            p.resolve_method(m, InvokeKind::Direct),
                            Resolution::Defined { .. }
                        ))
                    {
                        return refuse(
                            Reason::Throws,
                            "instance method cannot be invoked via invoke-static (use invoke-virtual/invoke-direct or dexrs.Vm)",
                        );
                    }
                }
                refuse(Reason::Throws, "unresolved method")
            }
        }
    }

    /// Whether `(kind, m, names, args)` targets a program or overlay DEX method rather than a
    /// JDK/Android framework method.
    pub(crate) fn is_program_call(
        &self,
        kind: InvokeKind,
        m: MethodId,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> bool {
        let p = self.cx.program;
        match p.resolve_method(m, kind) {
            Resolution::Defined { .. } | Resolution::DefinedInSuper { .. } => return true,
            Resolution::External { .. } | Resolution::Unresolved => {}
        }
        if matches!(kind, InvokeKind::Virtual | InvokeKind::Interface) {
            if let Some(rc) = args.first().and_then(|a| self.heap.runtime_desc(a)) {
                let s = p.symbols();
                if let (Some(ty), Some(name_id), Some(proto_id)) = (
                    s.lookup_type(&rc),
                    s.lookup_string(&names.name),
                    s.lookup_proto_desc(&names.desc),
                ) {
                    for cur in std::iter::once(ty)
                        .chain(p.superclass_chain(ty))
                        .take(crate::sandbox::MAX_SUPERCLASS_DEPTH)
                    {
                        if !self.is_program_class(cur) {
                            break;
                        }
                        if let Some(mid) = s.find_method(cur, name_id, proto_id) {
                            if p.method_def(mid).is_some() {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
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
        let trace_idx = self.trace_begin(kind, Some(m), &names, args);
        let res = self.invoke_dispatch(kind, m, &names, args);
        if res.as_ref().is_err_and(Refusal::is_coop_trampoline) {
            if let Some(crate::sched::CoopSignal::PushFrame(ref mut frame)) = self.coop_signal {
                frame.trace_idx = trace_idx;
                if !self.policy.sandbox.capture_calls.is_empty() {
                    frame.capture_meta = Some((Rc::clone(&names), args.to_vec()));
                }
            }
            return res;
        }
        self.trace_end(trace_idx, &res);
        if let Ok(ref ret_opt) = res {
            self.maybe_capture_call(&names, args, ret_opt.as_ref());
        }
        res
    }

    fn invoke_dispatch(
        &mut self,
        kind: InvokeKind,
        m: MethodId,
        names: &Rc<MethodNames>,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if let Some(res) = self.env_pre_invoke(kind, names, args) {
            return res;
        }
        let after = self.after_hook_call(kind, names, args);
        let res = self.invoke_dispatch_body(kind, m, names, args);
        if res.as_ref().is_err_and(Refusal::is_coop_trampoline) {
            if let Some(crate::sched::CoopSignal::PushFrame(ref mut frame)) = self.coop_signal {
                if let Some(call) = after {
                    frame.after_hook = Some((Rc::clone(names), call));
                }
            }
            return res;
        }
        self.run_after_hook(after, names, res)
    }

    /// The call to hand to the script's after-call hook once it has run, if the script wants it.
    fn after_hook_call(
        &self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<HookCall> {
        let wants = self
            .hook_host
            .as_ref()
            .is_some_and(|h| h.wants_after_call(&names.class, &names.name, &names.desc))
            && !self.is_wired_active(kind, names, args);
        wants.then(|| self.build_hook_call(kind, names, args))
    }

    /// Lets the script's after-call hook see and replace the result `res` of the call `after`.
    pub(crate) fn run_after_hook(
        &mut self,
        after: Option<HookCall>,
        names: &MethodNames,
        res: EvalResult<Option<EvalValue>>,
    ) -> EvalResult<Option<EvalValue>> {
        let (Ok(ret_opt), Some(call)) = (&res, after) else {
            return res;
        };
        let ret_wire = ret_opt.as_ref().map(|v| {
            self.heap.export(v, &names.ret).unwrap_or_else(|| {
                let ty = self.opaque_type(v).unwrap_or(&names.ret);
                WireValue::Unknown {
                    ty: Box::from(ty),
                    receiver: false,
                }
            })
        });
        let updated = match self.hook_host.as_mut() {
            Some(host) => host.after_call(&call, ret_wire)?,
            None => return res,
        };
        if &*names.ret == "V" {
            return Ok(None);
        }
        match updated {
            Some(WireValue::Unknown { .. }) => res,
            other => self.apply_hook_return(&names.ret, other),
        }
    }

    /// What the analyst put in place of a framework call that no bytecode instruction makes
    /// (native code's, a reflective one, one of a framework model): a mock, a wire or a hook,
    /// in the order [`env_pre_invoke`](Self::env_pre_invoke) asks for them.
    fn intercept_framework_call(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if let Some(mocked) = self.try_mock_call(kind, names, args) {
            return Some(mocked);
        }
        if let Some(wired) = self.try_method_wire(kind, names, args) {
            return Some(wired);
        }
        self.try_hook_host(kind, names, args)
    }

    fn invoke_dispatch_body(
        &mut self,
        kind: InvokeKind,
        m: MethodId,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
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
                        self.env_ensure_clinit(class)?;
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
                        // A static method of a modelled framework class, called through a
                        // subclass in the program.
                        if let Some(parent) = self
                            .framework_superclass_of(&names.class)
                            .filter(|_| self.is_sandbox())
                        {
                            let inherited = Rc::new(MethodNames {
                                class: parent.into(),
                                ..names.clone()
                            });
                            if let Some(res) = self.env_pre_invoke(kind, &inherited, args) {
                                return res;
                            }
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
    pub(crate) fn try_method_wire(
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
        if out.as_ref().is_err_and(Refusal::is_coop_trampoline) {
            if let Some(crate::sched::CoopSignal::PushFrame(ref mut frame)) = self.coop_signal {
                frame.pop_wired_active = true;
                frame.discard_return = target_is_void;
                return out;
            }
        }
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
    pub(crate) fn try_hook_host(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let host = self.hook_host.as_ref()?;
        if !host.wants_call(&names.class, &names.name, &names.desc) {
            return None;
        }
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
    pub(crate) fn try_dexrs_vm_bridge(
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
        let out = self
            .without_trampoline(|ev| ev.invoke_inner(InvokeKind::Static, target_mid, &unboxed))?;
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
        let out =
            self.without_trampoline(|ev| ev.invoke_inner(invoke_kind, target_mid, &full_args))?;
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
        self.without_trampoline(|ev| ev.invoke_inner(InvokeKind::Direct, ctor_mid, &full_args))?;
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

    /// Walks program superclasses starting at `class_desc` and returns the first non-program
    /// (framework/JDK) superclass descriptor, if any.
    pub(crate) fn framework_superclass_of(&self, class_desc: &str) -> Option<String> {
        let p = self.cx.program;
        let ty = p.symbols().lookup_type(class_desc)?;
        if !self.is_program_class(ty) {
            return None;
        }
        for sup in p
            .superclass_chain(ty)
            .take(crate::sandbox::MAX_SUPERCLASS_DEPTH)
        {
            if !self.is_program_class(sup) {
                return Some(self.desc(sup).to_owned());
            }
        }
        None
    }

    /// Checks whether non-null, non-opaque `val` is assignable to reference descriptor
    /// `target_desc`, including program subclasses of sandbox-modelled Android framework classes.
    fn check_ref_assignable(&self, val: &EvalValue, target_desc: &str) -> EvalResult<bool> {
        match self.instance_of(val, target_desc) {
            Ok(true) => Ok(true),
            Ok(false) => Ok(false),
            Err(r) if self.is_sandbox() => {
                if let Some(rc) = self.heap.runtime_desc(val) {
                    if let Some(fw) = self.framework_superclass_of(&rc) {
                        if fw == target_desc
                            || crate::android_sandbox::is_android_sandbox_subtype(&fw, target_desc)
                            || jdk::is_jdk_supertype(&fw, target_desc)
                        {
                            return Ok(true);
                        }
                    }
                }
                Err(r)
            }
            Err(r) => Err(r),
        }
    }

    fn check_vm_receiver(&self, recv: &EvalValue, target_desc: &str) -> EvalResult<()> {
        match recv {
            EvalValue::Opaque(_) => {
                if self.opaque_type(recv).is_some_and(|have| {
                    have == target_desc
                        || (self.is_sandbox()
                            && crate::android_sandbox::is_android_sandbox_subtype(
                                have,
                                target_desc,
                            ))
                        || self.framework_superclass_of(have).is_some_and(|fw| {
                            fw == target_desc
                                || (self.is_sandbox()
                                    && crate::android_sandbox::is_android_sandbox_subtype(
                                        &fw,
                                        target_desc,
                                    ))
                                || jdk::is_jdk_supertype(&fw, target_desc)
                        })
                }) || self.fits(recv, target_desc)?
                {
                    Ok(())
                } else {
                    refuse(Reason::Opaque, "Ldexrs/Vm; opaque receiver type mismatch")
                }
            }
            other => {
                if self.check_ref_assignable(other, target_desc)? {
                    Ok(())
                } else {
                    refuse(Reason::Unmodelled, "Ldexrs/Vm; receiver type mismatch")
                }
            }
        }
    }

    /// Validates that a JNI [`WireValue`] and its imported [`EvalValue`] match the expected JVM
    /// type descriptor `want` (primitive kind/width or reference assignability).
    fn check_jni_value_type(
        &self,
        wire: &WireValue,
        val: &EvalValue,
        want: &str,
    ) -> EvalResult<()> {
        if is_reference(want) {
            if matches!(
                wire,
                WireValue::Boolean(_)
                    | WireValue::Byte(_)
                    | WireValue::Short(_)
                    | WireValue::Char(_)
                    | WireValue::Int(_)
                    | WireValue::Long(_)
                    | WireValue::Float(_)
                    | WireValue::Double(_)
            ) {
                return refuse(
                    Reason::Unmodelled,
                    "JNI primitive passed for reference type",
                );
            }
            return match val {
                v if v.is_null() => Ok(()),
                EvalValue::Opaque(_) => {
                    if self.opaque_type(val).is_some_and(|have| {
                        have == want
                            || (self.is_sandbox()
                                && crate::android_sandbox::is_android_sandbox_subtype(have, want))
                            || self.framework_superclass_of(have).is_some_and(|fw| {
                                fw == want
                                    || (self.is_sandbox()
                                        && crate::android_sandbox::is_android_sandbox_subtype(
                                            &fw, want,
                                        ))
                                    || jdk::is_jdk_supertype(&fw, want)
                            })
                    }) || self.fits(val, want)?
                    {
                        Ok(())
                    } else {
                        refuse(Reason::Opaque, "JNI opaque reference type mismatch")
                    }
                }
                other => {
                    if self.check_ref_assignable(other, want)? {
                        Ok(())
                    } else {
                        refuse(Reason::Unmodelled, "JNI reference type mismatch")
                    }
                }
            };
        }

        let wire_ok = match want {
            "Z" => matches!(wire, WireValue::Boolean(_)),
            "B" => matches!(wire, WireValue::Byte(_)),
            "S" => matches!(wire, WireValue::Short(_)),
            "C" => matches!(wire, WireValue::Char(_)),
            "I" => matches!(wire, WireValue::Int(_)),
            "F" => matches!(wire, WireValue::Float(_)),
            "J" => matches!(wire, WireValue::Long(_)),
            "D" => matches!(wire, WireValue::Double(_)),
            _ => return refuse(Reason::Unmodelled, "JNI unknown primitive descriptor"),
        };
        if !wire_ok {
            return refuse(Reason::Unmodelled, "JNI primitive type mismatch");
        }
        let width_ok = match want {
            "Z" | "B" | "S" | "C" | "I" | "F" => matches!(val, EvalValue::I32(_)),
            "J" | "D" => matches!(val, EvalValue::I64(_)),
            _ => false,
        };
        if !width_ok {
            return refuse(Reason::Unmodelled, "JNI primitive width mismatch");
        }
        Ok(())
    }

    pub(crate) fn resolve_vm_program_method(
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

    pub(crate) fn resolve_vm_program_field(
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

    pub(super) fn vm_box_value(&mut self, v: EvalValue, desc: &str) -> EvalResult<EvalValue> {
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
        self.heap.boxed(kind, bits)
    }

    /// Default silent stubs for `android.util.Log`, sandbox `System.out`/`System.err`
    /// (`PrintStream`), and `Throwable.printStackTrace()` in `EvalMode::Sandbox` when
    /// `policy.sandbox.silent_logging` is enabled. Never fires in `EvalMode::PureFold`.
    pub(crate) fn try_silent_logging_call(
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
                            if let Some(res) =
                                self.try_object_monitor_call(&recv, &names.name, &names.desc, args)
                            {
                                return res;
                            }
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
                            self.effective_opts().min_sdk,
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
            EvalValue::Class(cls) => {
                // A member of `Class` (§8.1), or `Object`'s on a `Class` value.
                self.check_named_class("Ljava/lang/Class;", &names.class)?;
                // `Class` objects are canonical per descriptor (one per loader, and the
                // evaluator models one loader per name): `equals` is identity, which is
                // descriptor equality, on every release.
                if &*names.name == "equals" && &*names.desc == "(Ljava/lang/Object;)Z" {
                    let eq = matches!(args.get(1), Some(EvalValue::Class(o)) if o == cls);
                    self.charge(1)?;
                    return Ok(Some(EvalValue::I32(i32::from(eq))));
                }
                if self.policy.is_sandbox() {
                    if let Some(res) =
                        self.try_object_monitor_call(&recv, &names.name, &names.desc, args)
                    {
                        return res;
                    }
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
                    self.effective_opts().min_sdk,
                )
                .or_else(|| jdk::lookup("Ljava/lang/Object;", &names.name, &names.desc));
                self.jdk_row(row, args, names)
            }
            _ => refuse(Reason::Unmodelled, "call on a primitive"),
        }
    }

    /// The access flags and code presence of program method definition `def`.
    pub(crate) fn def_flags(&self, def: MethodId) -> EvalResult<(AccessFlags, bool)> {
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
                if let Some(recv) = args.first() {
                    if let Some(res) =
                        self.try_object_monitor_call(recv, &names.name, &names.desc, args)
                    {
                        return res;
                    }
                }
                if let Some(android) = self.try_android_framework_inherited(&class, names, args) {
                    return android;
                }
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
        // The interfaces of the classes walked, for a default method.
        let mut interfaces: Vec<TypeId> = Vec::new();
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
                None if self.is_sandbox() => interfaces.extend(cd.interfaces.iter()),
                None if candidates.is_empty() => {
                    // A default method of the class's interfaces: folding does not model it.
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
        if not_overriding && self.effective_opts().min_sdk < 16 {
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
            (None, ..) if target.interface && !interfaces.is_empty() => {
                let (out, visited) = self.default_method(&interfaces, target, framework, lookup);
                cost += visited;
                out
            }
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

    /// The default method a call of interface method `target` runs on a class that implements
    /// `interfaces` and has no method of its own for it: the one maximally specific method of
    /// the superinterfaces, if it has a body (JVMS §5.4.6 step 3). Also the interfaces visited.
    fn default_method(
        &self,
        interfaces: &[TypeId],
        target: &Target,
        framework: Option<TypeId>,
        lookup: Option<(dexrs_model::StringId, dexrs_model::ProtoId)>,
    ) -> (EvalResult<Selected>, u64) {
        let p = self.cx.program;
        let s = p.symbols();
        let mut work = interfaces.to_vec();
        let mut seen = std::collections::BTreeSet::new();
        let mut declared: Vec<(TypeId, MethodId, AccessFlags)> = Vec::new();
        while let Some(t) = work.pop() {
            if seen.len() >= 512 {
                return (refuse(Reason::Depth, "superinterfaces"), 512);
            }
            let Some(cd) = p.class(t).filter(|_| seen.insert(t)) else {
                continue;
            };
            let md = lookup
                .and_then(|(n, pr)| s.find_method(t, n, pr))
                .and_then(|id| p.method_def(id))
                .filter(|(def, _)| def.ty == t)
                .and_then(|(def, i)| def.methods.get(i))
                .filter(|md| !md.access.is_static() && !md.access.is_private());
            declared.extend(md.map(|md| (t, md.id, md.access)));
            work.extend(cd.interfaces.iter().copied());
        }
        let below = |a, b| a != b && matches!(p.is_subtype(a, b), dexrs_model::Subtype::Yes);
        let mut specific = declared
            .iter()
            .filter(|(t, ..)| !declared.iter().any(|(other, ..)| below(*other, *t)))
            .filter(|(.., access)| !access.is_abstract());
        let out = match (specific.next(), specific.next()) {
            (Some(&(t, id, _)), None) if t == target.class || below(t, target.class) => {
                // A framework superclass may have the method, which would win.
                if framework.is_none_or(|f| f == p.object_type()) {
                    Ok(Selected::Program(id))
                } else {
                    refuse(
                        Reason::Unmodelled,
                        "default method below a framework superclass",
                    )
                }
            }
            (Some(_), _) => refuse(Reason::Unmodelled, "conflicting default methods"),
            (None, _) => refuse(
                Reason::Unmodelled,
                "interface method without a class implementation",
            ),
        };
        (out, seen.len() as u64)
    }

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
            if self.is_sandbox()
                && access.contains(AccessFlags::NATIVE)
                && self.jni_bridge.is_some()
            {
                return self.dispatch_jni_native(def, access, args);
            }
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
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "call depth");
        }
        if self.allow_trampoline && self.is_sandbox() {
            let sync_monitor = if access.contains(AccessFlags::DECLARED_SYNCHRONIZED)
                || access.contains(AccessFlags::SYNCHRONIZED)
            {
                let key = if access.is_static() {
                    self.cx
                        .program
                        .method_def(def)
                        .map(|(cd, _)| crate::sched::MonitorKey::Class(cd.ty))
                } else {
                    match args.first() {
                        Some(EvalValue::Ref(id)) => Some(crate::sched::MonitorKey::Object(*id)),
                        Some(EvalValue::Class(desc)) => self
                            .cx
                            .program
                            .symbols()
                            .lookup_type(desc)
                            .map(crate::sched::MonitorKey::Class),
                        _ => None,
                    }
                };
                if let Some(k) = key {
                    let tid = self.current_java_tid();
                    let already = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.sched.threads.get_mut(&tid))
                        .and_then(|t| t.pre_acquired_sync.take())
                        == Some(k);
                    if !already {
                        let acquired = self.sandbox.as_mut().is_none_or(|sb| {
                            sb.sched.monitor_enter(
                                k,
                                tid,
                                crate::sched::MonitorWaitKind::SyncInvoke,
                            )
                        });
                        if !acquired {
                            self.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                                reason: crate::sched::WaitReason::Monitor {
                                    key: k,
                                    kind: crate::sched::MonitorWaitKind::SyncInvoke,
                                },
                                retry_inst: true,
                            });
                            return Err(Refusal::coop_trampoline());
                        }
                    }
                    Some(k)
                } else {
                    None
                }
            } else {
                None
            };
            let ir = self.body(def)?;
            let ret_is_ref = crate::value::is_reference(&self.names(def)?.ret);
            let regs = self.frame_pool.pop().unwrap_or_default();
            let frame =
                crate::sched::EvalFrame::new(def, ir, ret_is_ref, args, regs, sync_monitor)?;
            self.coop_signal = Some(crate::sched::CoopSignal::PushFrame(Box::new(frame)));
            return Err(Refusal::coop_trampoline());
        }
        if access.contains(AccessFlags::DECLARED_SYNCHRONIZED)
            || access.contains(AccessFlags::SYNCHRONIZED)
        {
            // A synchronized method locks its receiver or class; on a scratch object or a
            // class whose monitor nobody else holds in an evaluation, that is a no-op.
        }
        let ir = self.body(def)?;
        self.stack.push(def);
        let out = if let Some(res) = self.try_run_fast_scalar(def, &ir, args) {
            res
        } else {
            self.run_body(&ir, args)
        };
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
            return Err(
                Refusal::new(Reason::Unmodelled, "framework member").with_message(format!(
                    "{}->{}{} is not modelled",
                    names.class, names.name, names.desc
                )),
            );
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
                // The framework method that asks goes on with the result, so it cannot leave
                // the call to the scheduler.
                self.without_trampoline(|ev| ev.interpret(def, access, has_code, args))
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
    if raw.starts_with('[') {
        raw.replace('.', "/")
    } else if raw.starts_with('L') && raw.ends_with(';') && raw.len() >= 3 {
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
        self.effective_opts()
    }

    fn charge(&mut self, units: u64) -> EvalResult<()> {
        Evaluator::charge(self, units)
    }

    fn object_text(&self, obj: ObjId) -> Option<String> {
        match self.heap.get(obj)? {
            Obj::Member { handle, .. } => Some(self.member_text(handle)),
            array @ Obj::Array(_) => Some(crate::android_sandbox::sandbox_identity_string(
                &array.class(),
                obj,
            )),
            _ => None,
        }
    }

    fn class_text(&self, class: &str) -> Option<String> {
        if !self.is_sandbox() {
            return None;
        }
        let name = super::reflective::binary_name(class)?;
        if class.starts_with('[') {
            return Some(format!("class {name}"));
        }
        if !class.starts_with('L') {
            return Some(name);
        }
        let program = self.cx.program;
        let decl = program.class_decl(program.symbols().lookup_type(class)?)?;
        let kind = if decl.class_access.is_interface() {
            "interface"
        } else {
            "class"
        };
        Some(format!("{kind} {name}"))
    }

    fn charset_class(&self) -> Option<&'static str> {
        // It moved with Android 11 (`external/icu` @ android-11.0.0_r1).
        self.is_sandbox().then(|| match self.app_install_sdk_int() {
            30.. => "Lcom/android/icu/charset/CharsetICU;",
            _ => "Ljava/nio/charset/CharsetICU;",
        })
    }

    fn char_buffer(&self, obj: ObjId) -> Option<Rc<[u16]>> {
        self.char_buffer_text(obj)
    }

    fn program_to_string(&mut self, obj: ObjId) -> EvalResult<Rc<[u16]>> {
        if let Some(res) = self.env_object_to_string(obj) {
            return res;
        }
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
            Override::Inherited if self.is_sandbox() => {
                let class = self.heap.get(obj).map(Obj::class).unwrap_or_default();
                let text = crate::android_sandbox::sandbox_identity_string(&class, obj);
                Ok(text.encode_utf16().collect())
            }
            Override::Inherited => refuse(Reason::Identity, "Object.toString"),
        }
    }

    fn program_hash_code(&mut self, obj: ObjId) -> EvalResult<i32> {
        if let Some(res) = self.env_object_hash_code(obj) {
            return res;
        }
        match self.program_override(obj, "hashCode", "()I", &[EvalValue::Ref(obj)])? {
            Override::Returned(Some(EvalValue::I32(h))) => Ok(h),
            Override::Returned(_) => refuse(Reason::Unmodelled, "hashCode result"),
            Override::Inherited if self.is_sandbox() => {
                Ok(crate::android_sandbox::sandbox_identity_hash(obj))
            }
            Override::Inherited => refuse(Reason::Identity, "Object.hashCode"),
        }
    }

    fn recipe_to_string(&mut self, obj: ObjId) -> EvalResult<Rc<[u16]>> {
        let class = self
            .heap
            .get(obj)
            .map(Obj::class)
            .ok_or(Refusal::new(Reason::Unmodelled, "dangling"))?;
        let (name, desc, args) = ("toString", "()Ljava/lang/String;", [EvalValue::Ref(obj)]);
        let v = if matches!(self.heap.get(obj), Some(Obj::Remote { .. })) {
            self.session_member(&class, name, desc, &args)?
        } else {
            self.helper_member(&class, name, desc, &args)?
        };
        let v = v.ok_or(Refusal::new(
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
        if let Some(res) = self.env_object_equals(obj, other) {
            return res;
        }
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

    fn default_locale(&self) -> Option<Rc<str>> {
        let set = &self.sandbox.as_ref()?.android.locale;
        match set {
            Some(EvalValue::Ref(id)) => match self.heap.get(*id) {
                Some(Obj::Locale(tag)) => Some(Rc::clone(tag)),
                _ => None,
            },
            _ => Some(Rc::from(
                self.policy.sandbox.device.locale().replace('-', "_"),
            )),
        }
    }

    fn allow_stack_trace(&self) -> bool {
        self.policy.allow_synthetic_stack_trace
            && (self.policy.is_sandbox() || self.caller_frame.is_some())
    }

    fn capture_stack(&self) -> Vec<crate::stack::StackFrame> {
        Evaluator::capture_stack(self)
    }
}

const JNI_REF_CLASS: &str = "Ldexrs/JniRef;";
const JNI_REF_METHOD: &str = "ref";
const JNI_REF_DESC: &str = "(I)Ljava/lang/Object;";
const JNI_ARRAY_METHOD: &str = "array";
const JNI_ARRAY_DESC: &str = "(ILjava/lang/Object;)Ljava/lang/Object;";
const JNI_DIRECT_BUF_METHOD: &str = "directBuffer";
const JNI_DIRECT_BUF_DESC: &str = "([B)Ljava/nio/ByteBuffer;";
const JNI_REGION_REF_METHOD: &str = "regionRef";
const JNI_REGION_REF_DESC: &str = "(IIIIZ)Ljava/nio/ByteBuffer;";

/// Unwraps a `JniRef.array(obj_id, prim_array)` sentinel back to `(obj_id, inner_array)`.
fn unwrap_jni_array(w: &WireValue) -> Option<(u32, &WireValue)> {
    let WireValue::Object { build, .. } = w else {
        return None;
    };
    let [step] = build.as_slice() else {
        return None;
    };
    if &*step.member.class == JNI_REF_CLASS
        && &*step.member.name == JNI_ARRAY_METHOD
        && &*step.member.descriptor == JNI_ARRAY_DESC
    {
        if let [WireValue::Int(raw_id), inner] = step.args.as_slice() {
            return Some((*raw_id as u32, inner));
        }
    }
    None
}

/// Unwraps a `JniRef.regionRef(id, off, len, epoch, read_only)` sentinel.
fn unwrap_jni_region_ref(w: &WireValue) -> Option<(u32, usize, usize, u32, bool)> {
    let WireValue::Object { build, .. } = w else {
        return None;
    };
    let [step] = build.as_slice() else {
        return None;
    };
    if &*step.member.class == JNI_REF_CLASS
        && &*step.member.name == JNI_REGION_REF_METHOD
        && &*step.member.descriptor == JNI_REGION_REF_DESC
    {
        if let [
            WireValue::Int(id),
            WireValue::Int(off),
            WireValue::Int(len),
            WireValue::Int(epoch),
            WireValue::Boolean(read_only),
        ] = step.args.as_slice()
        {
            return Some((
                *id as u32,
                usize::try_from(*off).ok()?,
                usize::try_from(*len).ok()?,
                *epoch as u32,
                *read_only,
            ));
        }
    }
    None
}

/// Fuel cost for marshaling a value across the JNI bridge: bulk `byte[]` transfers (such as
/// in-memory DEXes, assets, or decrypted blobs) charge 1 fuel per 256 bytes so multi-MiB payloads
/// succeed under default fuel budgets while still scaling linearly with size.
fn jni_wire_fuel(w: &WireValue) -> u64 {
    if let Some((_, inner)) = unwrap_jni_array(w) {
        return jni_wire_fuel(inner);
    }
    if unwrap_jni_region_ref(w).is_some() {
        return 1;
    }
    match w {
        WireValue::Array(dexrs_plugin::WireArray::Byte(xs)) => (xs.len() as u64).div_ceil(256),
        _ => wire_units(w) as u64,
    }
}

/// Whether `w` is, or holds, a value only [`Evaluator::import_from_jni`] can import: a reference
/// to a live object, a bridged primitive array, or a direct buffer / shared region.
fn is_jni_ref_wire(w: &WireValue) -> bool {
    match w {
        WireValue::Object { build, .. } => matches!(
            build.as_slice(),
            [step]
                if &*step.member.class == JNI_REF_CLASS
                    && matches!(
                        (&*step.member.name, &*step.member.descriptor),
                        (JNI_REF_METHOD, JNI_REF_DESC)
                            | (JNI_ARRAY_METHOD, JNI_ARRAY_DESC)
                            | (JNI_DIRECT_BUF_METHOD, JNI_DIRECT_BUF_DESC)
                            | (JNI_REGION_REF_METHOD, JNI_REGION_REF_DESC)
                    )
        ),
        WireValue::Array(dexrs_plugin::WireArray::Ref { items, .. }) => {
            items.iter().any(is_jni_ref_wire)
        }
        _ => false,
    }
}

impl Evaluator<'_, '_> {
    /// Routes an `ACC_NATIVE` program method invocation to the attached [`JniBridgeHost`]
    /// in `EvalMode::Sandbox`, passing `self` as [`JniVmView`] for synchronous re-entrant
    /// Java callbacks.
    fn dispatch_jni_native(
        &mut self,
        def: MethodId,
        access: AccessFlags,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "native call depth");
        }
        let names = self.names(def)?;
        let is_static = access.is_static();
        let mut wire_args = Vec::with_capacity(args.len());
        let mut units: u64 = 1;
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
            let w = self.export_for_jni(val, desc);
            self.watch_jni_arrays(&w);
            units = units.saturating_add(jni_wire_fuel(&w));
            wire_args.push(w);
        }
        self.charge(units)?;

        let call = NativeCall {
            class: names.class.to_string(),
            name: names.name.to_string(),
            descriptor: names.desc.to_string(),
            is_static,
            args: wire_args,
        };

        if self.jni_bridge_depth >= crate::policy::MAX_JNI_REENTRY_DEPTH {
            return refuse(Reason::Depth, "nested native JNI re-entry depth exceeded");
        }
        let Some(bridge) = self.jni_bridge else {
            return refuse(Reason::Unmodelled, "native method without JNI bridge");
        };
        let saved_tramp = self.allow_trampoline;
        self.allow_trampoline = false;
        self.jni_bridge_depth += 1;
        self.stack.push(def);
        let res = bridge.call_native_ex(&call, self);
        self.stack.pop();
        self.jni_bridge_depth -= 1;
        self.allow_trampoline = saved_tramp;
        if let Some(sb) = &mut self.sandbox {
            sb.sched.native_may_have_work = true;
        }
        self.check_bridge_stall()?;

        let outcome = res?;
        for (idx, updated) in &outcome.mutated_args {
            if let Some(EvalValue::Ref(id)) = args.get(*idx) {
                self.charge(jni_wire_fuel(updated))?;
                self.write_back_array(*id, call.args.get(*idx), updated);
            }
        }

        if let Some((exc_cls, exc_msg)) = outcome.thrown_exception {
            let msg_opt = (!exc_msg.is_empty()).then_some(exc_msg.as_str());
            return self.throw_runtime(&exc_cls, msg_opt, "native JNI exception");
        }

        self.pending_exception = None;
        if &*names.ret == "V" {
            return Ok(None);
        }
        let Some(w) = outcome.value else {
            return refuse(
                Reason::Unmodelled,
                "JNI bridge returned void for non-void native method",
            );
        };
        self.import_from_jni(&w).map(Some)
    }

    /// Copies elements native code changed in an array argument over the live array using a
    /// 3-way merge against `sent`, so nested Java callbacks' edits to disjoint indices are never
    /// clobbered on native return. An array never changes length, so an update of another length
    /// (or element type) is ignored.
    fn write_back_array(&mut self, id: ObjId, sent: Option<&WireValue>, updated: &WireValue) {
        fn merge<T: Copy + PartialEq>(dst: &mut [T], sent: Option<&[T]>, src: &[T]) {
            if dst.len() != src.len() {
                return;
            }
            if let Some(old) = sent.filter(|o| o.len() == src.len()) {
                for ((d, &o), &s) in dst.iter_mut().zip(old).zip(src) {
                    if s != o {
                        *d = s;
                    }
                }
            } else {
                dst.copy_from_slice(src);
            }
        }
        use dexrs_plugin::WireArray as W;
        let updated = unwrap_jni_array(updated).map_or(updated, |(_, inner)| inner);
        let sent = sent.map(|s| unwrap_jni_array(s).map_or(s, |(_, inner)| inner));
        let (Some(Obj::Array(arr)), WireValue::Array(updated)) = (self.heap.get_mut(id), updated)
        else {
            return;
        };
        let sent_arr = match sent {
            Some(WireValue::Array(a)) => Some(a),
            _ => None,
        };
        match (&mut arr.data, updated) {
            (ArrData::Z(dst), W::Boolean(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Boolean(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            (ArrData::B(dst), W::Byte(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Byte(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            (ArrData::S(dst), W::Short(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Short(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            (ArrData::C(dst), W::Char(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Char(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            (ArrData::I(dst), W::Int(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Int(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            (ArrData::J(dst), W::Long(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Long(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            (ArrData::F(dst), W::Float(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Float(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            (ArrData::D(dst), W::Double(src)) => merge(
                dst,
                match sent_arr {
                    Some(W::Double(o)) => Some(o.as_slice()),
                    _ => None,
                },
                src,
            ),
            _ => {}
        }
    }

    /// Records which of the arrays native code passed (`wires`, imported as `vals`) Java changed,
    /// for [`JniVmView::take_mutated_args`]: primitive arrays and `String[]`, whose elements
    /// compare by value.
    fn note_mutated_args(&mut self, wires: &[WireValue], vals: &[EvalValue]) {
        fn compares_by_value(w: &WireValue) -> bool {
            if unwrap_jni_array(w).is_some() {
                return true;
            }
            match w {
                WireValue::Array(dexrs_plugin::WireArray::Ref { ty, .. }) => {
                    &**ty == "[Ljava/lang/String;"
                }
                WireValue::Array(_) => true,
                _ => false,
            }
        }
        let mut mutations = Vec::new();
        for (idx, (w, v)) in wires.iter().zip(vals).enumerate() {
            if !compares_by_value(w) {
                continue;
            }
            let now = self.export_for_jni(v, &w.type_descriptor());
            if now != *w {
                mutations.push((idx, now));
            }
        }
        self.last_jni_mutations = mutations;
    }

    fn watch_jni_arrays(&mut self, w: &WireValue) {
        if let Some((arr_id, _)) = unwrap_jni_array(w) {
            self.heap.watch_array(ObjId(arr_id));
            return;
        }
        if let WireValue::Array(dexrs_plugin::WireArray::Ref { items, .. }) = w {
            for item in items {
                self.watch_jni_arrays(item);
            }
        }
    }

    pub(crate) fn export_for_jni(&mut self, val: &EvalValue, desc: &str) -> WireValue {
        self.export_for_jni_depth(val, desc, 0)
    }

    fn export_for_jni_depth(&mut self, val: &EvalValue, desc: &str, depth: usize) -> WireValue {
        let bridged = self
            .jni_bridge
            .is_some_and(crate::policy::JniBridgeHost::supports_bridged_memory);
        if bridged {
            if let EvalValue::Ref(id) = val {
                if let Some((arr_id, full_len, byte_off, byte_len, view_ro)) =
                    self.direct_buffer_info(*id)
                {
                    if let Some(sb) = self.sandbox.as_mut() {
                        // Underlying allocateDirect memory remains writable even when exported
                        // through an asReadOnlyBuffer() view; keep view_ro on the sentinel only.
                        if let Ok(region_id) = sb.regions.bind_vm_array(
                            arr_id,
                            full_len,
                            false,
                            crate::region::RegionBacking::DirectBytes,
                        ) {
                            sb.regions.mark_jni_exported(region_id);
                            let epoch = sb.regions.session_epoch;
                            self.heap.watch_region_array(arr_id);
                            return WireValue::Object {
                                ty: Box::from("Ljava/nio/ByteBuffer;"),
                                build: vec![BuildStep {
                                    member: MemberRef::new(
                                        JNI_REF_CLASS,
                                        JNI_REGION_REF_METHOD,
                                        JNI_REGION_REF_DESC,
                                    ),
                                    args: vec![
                                        WireValue::Int(region_id as i32),
                                        WireValue::Int(byte_off as i32),
                                        WireValue::Int(byte_len as i32),
                                        WireValue::Int(epoch as i32),
                                        WireValue::Boolean(view_ro),
                                    ],
                                }],
                            };
                        }
                    }
                }
            }
        }
        if let Some(w) = self.heap.export(val, desc) {
            if bridged {
                if let (EvalValue::Ref(id), WireValue::Array(arr)) = (val, &w) {
                    if !matches!(arr, dexrs_plugin::WireArray::Ref { .. }) {
                        let ty: Box<str> = Box::from(w.type_descriptor());
                        return WireValue::Object {
                            ty,
                            build: vec![BuildStep {
                                member: MemberRef::new(
                                    JNI_REF_CLASS,
                                    JNI_ARRAY_METHOD,
                                    JNI_ARRAY_DESC,
                                ),
                                args: vec![WireValue::Int(id.0 as i32), w],
                            }],
                        };
                    }
                }
            }
            return w;
        }
        if let EvalValue::Ref(id) = val {
            let ref_array = if depth < 4 {
                if let Some(Obj::Array(arr)) = self.heap.get(*id) {
                    if let ArrData::L(items) = &arr.data {
                        if items.len() <= 4_096 {
                            arr.ty.strip_prefix('[').map(|component| {
                                (arr.ty.clone(), component.to_owned(), items.clone())
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((arr_ty, component, items)) = ref_array {
                let mut exported_items = Vec::with_capacity(items.len());
                for item in &items {
                    if item.is_null() {
                        exported_items.push(WireValue::Null(Box::from(component.as_str())));
                    } else {
                        let item_desc = self
                            .heap
                            .runtime_desc(item)
                            .map_or_else(|| component.clone(), |s| s.to_string());
                        exported_items.push(self.export_for_jni_depth(item, &item_desc, depth + 1));
                    }
                }
                return WireValue::Array(dexrs_plugin::WireArray::Ref {
                    ty: Box::from(&*arr_ty),
                    items: exported_items,
                });
            }
            if let Some(obj) = self.heap.get(*id) {
                let ty: Box<str> = Box::from(&*obj.class());
                return WireValue::Object {
                    ty,
                    build: vec![BuildStep {
                        member: MemberRef::new(JNI_REF_CLASS, JNI_REF_METHOD, JNI_REF_DESC),
                        args: vec![WireValue::Int(id.0 as i32)],
                    }],
                };
            }
        }
        let ty = self
            .opaque_type(val)
            .map(str::to_owned)
            .or_else(|| self.heap.runtime_desc(val).map(|r| r.to_string()))
            .unwrap_or_else(|| desc.to_owned());
        WireValue::Unknown {
            ty: ty.into_boxed_str(),
            receiver: false,
        }
    }

    fn import_from_jni(&mut self, w: &WireValue) -> EvalResult<EvalValue> {
        if let WireValue::Object { build, .. } = w {
            if let [step] = build.as_slice() {
                if &*step.member.class == JNI_REF_CLASS
                    && &*step.member.name == JNI_REF_METHOD
                    && &*step.member.descriptor == JNI_REF_DESC
                {
                    if let [WireValue::Int(raw_id)] = step.args.as_slice() {
                        let id = ObjId(*raw_id as u32);
                        if self.heap.get(id).is_some() {
                            self.charge(1)?;
                            return Ok(EvalValue::Ref(id));
                        }
                        return refuse(Reason::Unmodelled, "dangling JNI object reference");
                    }
                }
                if &*step.member.class == JNI_REF_CLASS
                    && &*step.member.name == JNI_ARRAY_METHOD
                    && &*step.member.descriptor == JNI_ARRAY_DESC
                {
                    if let [WireValue::Int(raw_id), inner] = step.args.as_slice() {
                        let id = ObjId(*raw_id as u32);
                        if matches!(self.heap.get(id), Some(Obj::Array(_))) {
                            self.charge(1u64.saturating_add(jni_wire_fuel(inner)))?;
                            self.heap.watch_array(id);
                            self.write_back_array(id, None, inner);
                            return Ok(EvalValue::Ref(id));
                        }
                        return refuse(Reason::Unmodelled, "dangling JNI array reference");
                    }
                }
                if &*step.member.class == JNI_REF_CLASS
                    && &*step.member.name == JNI_REGION_REF_METHOD
                    && &*step.member.descriptor == JNI_REGION_REF_DESC
                {
                    if let Some((region_id, off, len, epoch, read_only)) = unwrap_jni_region_ref(w)
                    {
                        let current_epoch = self
                            .sandbox
                            .as_ref()
                            .map_or(0, |sb| sb.regions.session_epoch);
                        if epoch != current_epoch {
                            return refuse(Reason::Unmodelled, "stale bridge region epoch");
                        }
                        self.charge(1)?;
                        return self.new_region_direct_buffer(region_id, off, len, read_only);
                    }
                }
                if &*step.member.class == JNI_REF_CLASS
                    && &*step.member.name == JNI_DIRECT_BUF_METHOD
                    && &*step.member.descriptor == JNI_DIRECT_BUF_DESC
                {
                    if let [bytes @ WireValue::Array(dexrs_plugin::WireArray::Byte(raw))] =
                        step.args.as_slice()
                    {
                        self.charge(1u64.saturating_add(jni_wire_fuel(bytes)))?;
                        let raw: Vec<u8> = raw.iter().map(|&b| b as u8).collect();
                        return self.new_external_direct_buffer(&raw);
                    }
                }
            }
        }
        if let WireValue::Array(dexrs_plugin::WireArray::Ref { ty, items }) = w {
            if items.iter().any(is_jni_ref_wire) {
                self.charge(1u64.saturating_add(items.len() as u64))?;
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.import_from_jni(item)?);
                }
                return self.heap.array(ty, ArrData::L(out));
            }
        }
        self.charge(1u64.saturating_add(jni_wire_fuel(w)))?;
        self.import(w, Origin::Fresh)
    }

    /// Dispatches a framework method or constructor call in `EvalMode::Sandbox` through mocks,
    /// wires, hooks, Android sandbox models, APK context hooks, silent logging, pure-Rust JDK tables, and
    /// `JdkSession` fallback.
    pub(crate) fn sandbox_dispatch_framework(
        &mut self,
        class_desc: &str,
        fw_class: Option<&str>,
        name: &str,
        descriptor: &str,
        kind: InvokeKind,
        eval_args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let orig_names = MethodNames::parse(class_desc, name, descriptor).ok_or(Refusal::new(
            Reason::Unmodelled,
            "framework method descriptor",
        ))?;
        if let Some(res) = self.intercept_framework_call(kind, &orig_names, eval_args) {
            return res;
        }
        let after = self.after_hook_call(kind, &orig_names, eval_args);
        let fw_names = match fw_class {
            Some(class) => MethodNames {
                class: Rc::from(class),
                ..orig_names
            },
            None => orig_names,
        };
        if fw_class.is_some() {
            if let Some(res) = self.intercept_framework_call(kind, &fw_names, eval_args) {
                return res;
            }
        }
        let res = self.framework_models(kind, &fw_names, eval_args);
        self.run_after_hook(after, &fw_names, res)
    }

    /// The models of a framework member, once nothing the analyst set replaces it.
    fn framework_models(
        &mut self,
        kind: InvokeKind,
        fw_names: &MethodNames,
        eval_args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let effective_class = &*fw_names.class;
        let (name, descriptor) = (&*fw_names.name, &*fw_names.desc);
        if let Some(res) = self.try_android_sandbox_call(kind, fw_names, eval_args) {
            return res;
        }
        if kind != InvokeKind::Static {
            if let Some(res) = self.try_apk_context_call(fw_names, eval_args) {
                return res;
            }
        }
        if let Some(res) = self.try_silent_logging_call(kind, fw_names, eval_args) {
            return res;
        }
        // A reflective `Method.invoke` of a `Class` member on a `Class` receiver: the same
        // sandbox class-reflection models a direct call reaches.
        if kind != InvokeKind::Static
            && effective_class == "Ljava/lang/Class;"
            && matches!(eval_args.first(), Some(EvalValue::Class(_)))
        {
            if let Some(res) = self.try_sandbox_class_reflection(name, descriptor, eval_args) {
                return res;
            }
        }
        let row = if kind == InvokeKind::Static {
            jdk::lookup(effective_class, name, descriptor).or_else(|| {
                jdk::jdk_supertypes(effective_class)
                    .iter()
                    .find_map(|sup| jdk::lookup(sup, name, descriptor))
            })
        } else {
            let runtime = eval_args
                .first()
                .and_then(|a| self.heap.runtime_desc(a))
                .unwrap_or_else(|| Rc::from(effective_class));
            jdk::lookup_dispatched(
                effective_class,
                &runtime,
                name,
                descriptor,
                self.effective_opts().min_sdk,
            )
            .or_else(|| jdk::lookup(effective_class, name, descriptor))
            .or_else(|| {
                jdk::jdk_supertypes(&runtime)
                    .iter()
                    .find_map(|sup| jdk::lookup(sup, name, descriptor))
            })
            .or_else(|| {
                jdk::jdk_supertypes(effective_class)
                    .iter()
                    .find_map(|sup| jdk::lookup(sup, name, descriptor))
            })
            .or_else(|| jdk::lookup("Ljava/lang/Object;", name, descriptor))
        };
        self.jdk_row(row, eval_args, fw_names)
    }

    /// A framework member called on class `class_desc`, whose framework superclass is `fw_class`
    /// when it is a program class. A call `native` code makes is traced and captured.
    fn jni_dispatch_framework(
        &mut self,
        (class_desc, fw_class): (&str, Option<&str>),
        name: &str,
        descriptor: &str,
        is_static: bool,
        eval_args: &[EvalValue],
        native: bool,
    ) -> EvalResult<Option<EvalValue>> {
        let kind = if is_static {
            InvokeKind::Static
        } else if name == "<init>" {
            InvokeKind::Direct
        } else {
            InvokeKind::Virtual
        };
        let names = native
            .then(|| MethodNames::parse(class_desc, name, descriptor))
            .flatten();
        let Some(names) = names else {
            return self.sandbox_dispatch_framework(
                class_desc, fw_class, name, descriptor, kind, eval_args,
            );
        };
        let traced = self.trace_begin(kind, None, &names, eval_args);
        let res = self
            .sandbox_dispatch_framework(class_desc, fw_class, name, descriptor, kind, eval_args);
        self.trace_end(traced, &res);
        if let Ok(ret) = &res {
            self.maybe_capture_call(&names, eval_args, ret.as_ref());
        }
        res
    }

    /// Calls member `name` with `descriptor` of `class_desc` over `eval_args` (the receiver
    /// first) for a framework model: the program's method when the class, or a program
    /// superclass, has one, else the framework's.
    pub(crate) fn dispatch_member(
        &mut self,
        class_desc: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        eval_args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.dispatch_member_for(class_desc, name, descriptor, is_static, eval_args, false)
    }

    /// [`dispatch_member`](Self::dispatch_member), or the same call by `native` code, which
    /// the trace and the captures record as they do one of the bytecode.
    fn dispatch_member_for(
        &mut self,
        class_desc: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        eval_args: &[EvalValue],
        native: bool,
    ) -> EvalResult<Option<EvalValue>> {
        let is_prog = self
            .cx
            .program
            .symbols()
            .lookup_type(class_desc)
            .is_some_and(|t| self.is_program_class(t));

        if is_prog {
            match self
                .resolve_vm_program_method(class_desc, name, descriptor, is_static, None, true)
            {
                Ok((mid, decl_ty, is_interface)) => {
                    let kind = if is_static {
                        InvokeKind::Static
                    } else if name == "<init>" {
                        InvokeKind::Direct
                    } else {
                        let is_private = self
                            .cx
                            .program
                            .method_def(mid)
                            .and_then(|(cd, idx)| cd.methods.get(idx))
                            .is_some_and(|md| md.access.is_private());
                        if is_private {
                            InvokeKind::Direct
                        } else if is_interface {
                            InvokeKind::Interface
                        } else {
                            InvokeKind::Virtual
                        }
                    };
                    if is_static {
                        self.note_init(decl_ty);
                        self.ensure_clinit(decl_ty)?;
                    }
                    self.invoke_inner(kind, mid, eval_args)
                }
                Err(r)
                    if r.reason != Reason::Unmodelled
                        || matches!(
                            r.detail,
                            "Ldexrs/Vm; method is not static" | "Ldexrs/Vm; method is static"
                        ) =>
                {
                    Err(r)
                }
                Err(r) => {
                    if let Some(fw) = self.framework_superclass_of(class_desc) {
                        self.jni_dispatch_framework(
                            (class_desc, Some(&fw)),
                            name,
                            descriptor,
                            is_static,
                            eval_args,
                            native,
                        )
                    } else {
                        Err(r)
                    }
                }
            }
        } else {
            let kind = if is_static {
                InvokeKind::Static
            } else if name == "<init>" {
                InvokeKind::Direct
            } else {
                InvokeKind::Virtual
            };
            // Check if the method exists in the program symbol table first.
            let existing_mid = {
                let s = self.cx.program.symbols();
                s.lookup_type(class_desc)
                    .zip(s.lookup_string(name))
                    .zip(s.lookup_proto_desc(descriptor))
                    .and_then(|((t, n), p)| s.find_method(t, n, p))
            };
            if let Some(mid) = existing_mid {
                self.invoke_inner(kind, mid, eval_args)
            } else {
                self.jni_dispatch_framework(
                    (class_desc, None),
                    name,
                    descriptor,
                    is_static,
                    eval_args,
                    native,
                )
            }
        }
    }

    fn jni_call_method_inner(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        args: &[WireValue],
    ) -> Result<Option<WireValue>, Refusal> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(class);
        let (params, ret) = dexrs_ir::split_method_descriptor(descriptor)
            .ok_or(Refusal::new(Reason::Unmodelled, "JNI method descriptor"))?;
        let expected_len = params.len() + usize::from(!is_static);
        if args.len() != expected_len {
            return refuse(Reason::Unmodelled, "JNI method argument count mismatch");
        }
        let mut eval_args = Vec::with_capacity(args.len());
        for w in args {
            eval_args.push(self.import_from_jni(w)?);
        }

        if is_static {
            for ((wire, val), &param) in args.iter().zip(&eval_args).zip(&params) {
                self.check_jni_value_type(wire, val, param)?;
            }
        } else {
            let recv = eval_args
                .first()
                .ok_or(Refusal::new(Reason::Unmodelled, "JNI missing receiver"))?;
            if recv.is_null() {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "JNI call_method null receiver",
                );
            }
            self.check_vm_receiver(recv, &class_desc)?;
            for ((wire, val), &param) in args
                .iter()
                .skip(1)
                .zip(eval_args.iter().skip(1))
                .zip(&params)
            {
                self.check_jni_value_type(wire, val, param)?;
            }
        }

        let out = self.invoke_jni_callback(|ev| {
            ev.dispatch_member_for(&class_desc, name, descriptor, is_static, &eval_args, true)
        });
        self.note_mutated_args(args, &eval_args);
        let out = out?;

        if ret == "V" {
            return Ok(None);
        }
        let Some(val) = out else {
            return Ok(None);
        };
        Ok(Some(self.export_for_jni(&val, ret)))
    }

    fn jni_new_object_inner(
        &mut self,
        class: &str,
        ctor_descriptor: &str,
        args: &[WireValue],
    ) -> Result<WireValue, Refusal> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(class);
        let (params, ret) = dexrs_ir::split_method_descriptor(ctor_descriptor).ok_or(
            Refusal::new(Reason::Unmodelled, "JNI constructor descriptor"),
        )?;
        if ret != "V" || args.len() != params.len() {
            return refuse(Reason::Unmodelled, "JNI constructor signature mismatch");
        }
        let mut eval_args = Vec::with_capacity(args.len() + 1);
        for w in args {
            eval_args.push(self.import_from_jni(w)?);
        }
        for ((wire, val), &param) in args.iter().zip(&eval_args).zip(&params) {
            self.check_jni_value_type(wire, val, param)?;
        }

        let is_prog = self
            .cx
            .program
            .symbols()
            .lookup_type(&class_desc)
            .is_some_and(|t| self.is_program_class(t));

        if is_prog {
            let (ctor_mid, ty, is_interface) = self.resolve_vm_program_method(
                &class_desc,
                "<init>",
                ctor_descriptor,
                false,
                None,
                false,
            )?;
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
            self.note_init(ty);
            self.ensure_clinit(ty)?;
            let class_rc: Rc<str> = Rc::from(self.desc(ty));
            let obj_id = self.heap.alloc(Obj::Scratch(ScratchObj {
                class: class_rc,
                fields: std::collections::BTreeMap::new(),
            }))?;
            let new_obj = EvalValue::Ref(obj_id);
            let mut full_args = Vec::with_capacity(1 + eval_args.len());
            full_args.push(new_obj.clone());
            full_args.extend(eval_args);
            let res = self.invoke_jni_callback(|ev| {
                ev.invoke_inner(InvokeKind::Direct, ctor_mid, &full_args)
            });
            self.note_mutated_args(args, full_args.get(1..).unwrap_or_default());
            res?;
            return Ok(self.export_for_jni(&new_obj, &class_desc));
        }

        let obj_id = self
            .heap
            .alloc(Obj::Uninit(Rc::from(class_desc.as_str())))?;
        let new_obj = EvalValue::Ref(obj_id);
        let mut full_args = Vec::with_capacity(1 + eval_args.len());
        full_args.push(new_obj.clone());
        full_args.extend(eval_args.iter().cloned());
        let synth_names = MethodNames {
            class: Rc::from(class_desc.as_str()),
            name: Rc::from("<init>"),
            desc: Rc::from(ctor_descriptor),
            ret: Rc::from("V"),
            params: params.iter().map(|&p| Rc::from(p)).collect(),
        };
        if let Some(res) =
            self.intercept_framework_call(InvokeKind::Direct, &synth_names, &full_args)
        {
            self.note_mutated_args(args, full_args.get(1..).unwrap_or_default());
            res?;
            return Ok(self.export_for_jni(&new_obj, &class_desc));
        }
        if crate::registry::registry().get(&class_desc).is_some()
            && self.is_abstract_or_interface_framework_class(&class_desc)
        {
            return self.throw_runtime(
                "Ljava/lang/InstantiationError;",
                None,
                "InstantiationError",
            );
        }
        if crate::android_sandbox::is_constructible_android_class(&class_desc) {
            if let Some(res) =
                self.try_android_sandbox_call(InvokeKind::Direct, &synth_names, &full_args)
            {
                self.note_mutated_args(args, full_args.get(1..).unwrap_or_default());
                res?;
                return Ok(self.export_for_jni(&new_obj, &class_desc));
            }
        }

        // Any other modelled class (`StringBuilder`, `Integer`), as `new-instance` and `<init>` run.
        if jdk::class_api(&class_desc).is_some()
            && !self.is_abstract_or_interface_framework_class(&class_desc)
        {
            self.framework_models(InvokeKind::Direct, &synth_names, &full_args)?;
            if !matches!(self.heap.get(obj_id), Some(Obj::Uninit(_))) {
                return Ok(self.export_for_jni(&new_obj, &class_desc));
            }
        }

        refuse(Reason::Unmodelled, "JNI new_object unsupported class")
    }

    fn jni_get_field_inner(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        receiver: Option<&WireValue>,
    ) -> Result<WireValue, Refusal> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(class);
        if is_static {
            if let Some(mocked) = self.try_mock_field(&class_desc, name, descriptor) {
                let val = mocked?;
                return Ok(self.export_for_jni(&val, descriptor));
            }
            if let Some(android) = self.try_android_static_field(&class_desc, name, descriptor) {
                let val = android?;
                return Ok(self.export_for_jni(&val, descriptor));
            }
            let (fid, decl_ty) =
                self.resolve_vm_program_field(&class_desc, name, descriptor, true)?;
            self.note_init(decl_ty);
            self.ensure_clinit(decl_ty)?;
            let val = self
                .sandbox
                .as_ref()
                .and_then(|sb| sb.statics.get_mutable(fid))
                .cloned()
                .unwrap_or_else(|| default_eval_of(descriptor));
            return Ok(self.export_for_jni(&val, descriptor));
        }

        let Some(recv_wire) = receiver else {
            return refuse(Reason::Unmodelled, "JNI get_field missing receiver");
        };
        let recv = self.import_from_jni(recv_wire)?;
        if recv.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "JNI get_field null receiver",
            );
        }
        match self.resolve_vm_program_field(&class_desc, name, descriptor, false) {
            Ok((fid, decl_ty)) => {
                let decl_desc = self.desc(decl_ty).to_owned();
                self.check_vm_receiver(&recv, &decl_desc)?;
                let EvalValue::Ref(id) = recv else {
                    return refuse(Reason::Unmodelled, "JNI get_field non-object receiver");
                };
                let val = match self.heap.get(id) {
                    Some(Obj::Scratch(s)) => s
                        .fields
                        .get(&fid)
                        .cloned()
                        .unwrap_or_else(|| default_eval_of(descriptor)),
                    _ => return refuse(Reason::Unmodelled, "JNI get_field non-scratch receiver"),
                };
                Ok(self.export_for_jni(&val, descriptor))
            }
            Err(err) => {
                if !self.is_sandbox()
                    || err.reason != Reason::Unmodelled
                    || err.detail == "Ldexrs/Vm; field is static"
                {
                    return Err(err);
                }
                self.check_vm_receiver(&recv, &class_desc)?;
                if let Some(val) =
                    self.try_android_instance_get_by_name(&recv, &class_desc, name, descriptor)?
                {
                    return Ok(self.export_for_jni(&val, descriptor));
                }
                Err(err)
            }
        }
    }

    fn jni_set_field_inner(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        receiver: Option<&WireValue>,
        value: &WireValue,
    ) -> Result<(), Refusal> {
        self.charge(1)?;
        let class_desc = normalize_class_desc(class);
        let eval_val = self.import_from_jni(value)?;
        self.check_jni_value_type(value, &eval_val, descriptor)?;
        let stored = if is_reference(descriptor) && eval_val.is_null() {
            EvalValue::Null
        } else {
            eval_val
        };
        if is_static {
            if self.try_android_static_put_by_name(&class_desc, name, descriptor, stored.clone())? {
                return Ok(());
            }
            let (fid, decl_ty) =
                self.resolve_vm_program_field(&class_desc, name, descriptor, true)?;
            self.note_init(decl_ty);
            self.ensure_clinit(decl_ty)?;
            let Some(sb) = &mut self.sandbox else {
                return refuse(Reason::Store, "JNI set_field requires sandbox state");
            };
            sb.statics.put_mutable(fid, stored);
            return Ok(());
        }

        let Some(recv_wire) = receiver else {
            return refuse(Reason::Unmodelled, "JNI set_field missing receiver");
        };
        let recv = self.import_from_jni(recv_wire)?;
        if recv.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "JNI set_field null receiver",
            );
        }
        match self.resolve_vm_program_field(&class_desc, name, descriptor, false) {
            Ok((fid, decl_ty)) => {
                let decl_desc = self.desc(decl_ty).to_owned();
                self.check_vm_receiver(&recv, &decl_desc)?;
                let EvalValue::Ref(id) = recv else {
                    return refuse(Reason::Unmodelled, "JNI set_field non-object receiver");
                };
                match self.heap.get_mut(id) {
                    Some(Obj::Scratch(s)) => {
                        s.fields.insert(fid, stored);
                        Ok(())
                    }
                    _ => refuse(Reason::Store, "JNI set_field non-scratch receiver"),
                }
            }
            Err(err) => {
                if !self.is_sandbox()
                    || err.reason != Reason::Unmodelled
                    || err.detail == "Ldexrs/Vm; field is static"
                {
                    return Err(err);
                }
                self.check_vm_receiver(&recv, &class_desc)?;
                if self.try_android_instance_put_by_name(
                    &recv,
                    &class_desc,
                    name,
                    descriptor,
                    stored,
                )? {
                    return Ok(());
                }
                Err(err)
            }
        }
    }
    fn capture_jni_exception<T>(&mut self, out: &Result<T, Refusal>) {
        self.last_jni_exception = None;
        if let Err(r) = out {
            if r.reason == Reason::Throws {
                if let Some(exc_id) = self.pending_exception {
                    if let Some(info) = self.heap.exception_info(exc_id) {
                        self.last_jni_exception = Some((
                            String::from(info.class),
                            info.message.map(String::from).unwrap_or_default(),
                        ));
                        return;
                    }
                }
                let msg = r.detail.to_owned();
                self.last_jni_exception = Some(("Ljava/lang/RuntimeException;".to_owned(), msg));
            }
        }
    }
}

impl JniVmView for Evaluator<'_, '_> {
    fn report_native_deadlock(&mut self, dump: &str) {
        self.thread_stall("native deadlock", Some(dump));
    }

    fn call_method(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        args: &[WireValue],
    ) -> Result<Option<WireValue>, Refusal> {
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "JNI callback depth");
        }
        let saved_exc = self.pending_exception.take();
        self.last_jni_mutations.clear();
        self.reflect_depth += 1;
        let out = self.jni_call_method_inner(class, name, descriptor, is_static, args);
        self.reflect_depth -= 1;
        if let Ok(Some(w)) = &out {
            self.watch_jni_arrays(w);
        }
        self.capture_jni_exception(&out);
        self.pending_exception = saved_exc;
        out
    }

    fn get_field(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        receiver: Option<&WireValue>,
    ) -> Result<WireValue, Refusal> {
        let saved_exc = self.pending_exception.take();
        let out = self.jni_get_field_inner(class, name, descriptor, is_static, receiver);
        if let Ok(w) = &out {
            self.watch_jni_arrays(w);
        }
        self.capture_jni_exception(&out);
        self.pending_exception = saved_exc;
        out
    }

    fn set_field(
        &mut self,
        class: &str,
        name: &str,
        descriptor: &str,
        is_static: bool,
        receiver: Option<&WireValue>,
        value: &WireValue,
    ) -> Result<(), Refusal> {
        let saved_exc = self.pending_exception.take();
        let out = self.jni_set_field_inner(class, name, descriptor, is_static, receiver, value);
        self.capture_jni_exception(&out);
        self.pending_exception = saved_exc;
        out
    }

    fn new_object(
        &mut self,
        class: &str,
        ctor_descriptor: &str,
        args: &[WireValue],
    ) -> Result<WireValue, Refusal> {
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "JNI new_object depth");
        }
        let saved_exc = self.pending_exception.take();
        self.last_jni_mutations.clear();
        self.reflect_depth += 1;
        let out = self.jni_new_object_inner(class, ctor_descriptor, args);
        self.reflect_depth -= 1;
        self.capture_jni_exception(&out);
        self.pending_exception = saved_exc;
        out
    }

    fn take_last_exception(&mut self) -> Option<(String, String)> {
        self.last_jni_exception.take()
    }

    fn take_mutated_args(&mut self) -> Vec<(usize, WireValue)> {
        std::mem::take(&mut self.last_jni_mutations)
    }

    fn set_native_caller_tid(&mut self, tid: Option<u32>) {
        let Some(sb) = &mut self.sandbox else {
            return;
        };
        let Some(native_tid) = tid else {
            if let Some(previous) = sb.sched.native_callers.pop() {
                sb.android.running_thread = previous;
            }
            return;
        };
        sb.sched
            .native_callers
            .push(sb.android.running_thread.clone());
        if native_tid == crate::device::APP_PID as u32 {
            return;
        }
        let existing = sb.sched.native_tid_threads.get(&native_tid).cloned();
        let obj = if let Some(v) = existing {
            v
        } else if let Ok(v) = self.alloc_native_worker_thread(native_tid) {
            if let Some(sb) = &mut self.sandbox {
                sb.sched.native_tid_threads.insert(native_tid, v.clone());
            }
            v
        } else {
            return;
        };
        if let Some(sb) = &mut self.sandbox {
            sb.android.running_thread = Some(obj);
        }
    }

    fn has_class(&self, class: &str) -> bool {
        let class_desc = normalize_class_desc(class);
        let p = self.cx.program;
        if let Some(ty) = p.symbols().lookup_type(&class_desc) {
            if self.is_program_class(ty) || p.class_decl(ty).is_some() {
                return true;
            }
        }
        crate::android_sandbox::is_known_sandbox_class(&class_desc)
            || jdk::class_api(&class_desc).is_some()
    }

    fn vfs_files(&self) -> Vec<(String, Vec<u8>)> {
        self.sandbox
            .as_ref()
            .map(|sb| sb.vfs.snapshot_files())
            .unwrap_or_default()
    }

    fn vfs_read(&self, path: &str) -> Option<Vec<u8>> {
        let bytes = self.sandbox.as_ref()?.vfs.read_rc(path)?;
        Some(bytes.to_vec())
    }

    fn native_library_path(&self, file_name: &str) -> Option<String> {
        self.installed_library(file_name)
    }

    fn vfs_generation(&self) -> u64 {
        self.sandbox.as_ref().map_or(0, |sb| sb.vfs.generation())
    }

    fn vfs_import(&mut self, path: &str, bytes: &[u8]) -> bool {
        self.sandbox
            .as_mut()
            .is_some_and(|sb| sb.vfs.write_bytes(path, bytes, false).is_ok())
    }

    fn vfs_rw_root(&self) -> Option<&std::path::Path> {
        self.sandbox.as_ref().and_then(|sb| sb.vfs.rw_root())
    }

    fn vfs_whiteouts(&self) -> Vec<String> {
        self.sandbox
            .as_ref()
            .map(|sb| sb.vfs.whiteouts().iter().cloned().collect())
            .unwrap_or_default()
    }

    fn vfs_open_fds(&self) -> Vec<(i32, String, Vec<u8>)> {
        let Some(sb) = self.sandbox.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (&fd, (orig_path, snap)) in &sb.android.open_fds {
            // Files of the device itself, such as `/proc/self/maps`, are not the app's to share.
            if let Some(bytes) = snap.as_ref().filter(|_| !crate::is_env_path(orig_path)) {
                out.push((fd, orig_path.clone(), bytes.to_vec()));
            }
        }
        out
    }

    fn superclass_of(&self, class: &str) -> Option<Option<String>> {
        let desc = normalize_class_desc(class);
        match Evaluator::superclass_of(self, &desc) {
            Ok(EvalValue::Class(sup)) => Some(Some(sup.to_string())),
            Ok(EvalValue::Null) => Some(None),
            _ => None,
        }
    }

    fn is_assignable_from(&self, sub: &str, sup: &str) -> Option<bool> {
        let sub_desc = normalize_class_desc(sub);
        let sup_desc = normalize_class_desc(sup);
        if sub_desc == sup_desc || sup_desc == "Ljava/lang/Object;" {
            return Some(true);
        }
        if sub_desc.starts_with('[') {
            return self.array_subtype(&sub_desc, &sup_desc).ok();
        }
        self.subtype(&sub_desc, &sup_desc).ok()
    }

    fn is_instance_of(&self, obj: &WireValue, target_class: &str) -> Option<bool> {
        let target = normalize_class_desc(target_class);
        if matches!(obj, WireValue::Null(_)) || target == "Ljava/lang/Object;" {
            return Some(true);
        }
        if let WireValue::Object { build, .. } = obj {
            if let [step] = build.as_slice() {
                if &*step.member.class == JNI_REF_CLASS
                    && &*step.member.name == JNI_REF_METHOD
                    && &*step.member.descriptor == JNI_REF_DESC
                {
                    if let [WireValue::Int(raw_id)] = step.args.as_slice() {
                        return self
                            .instance_of(&EvalValue::Ref(ObjId(*raw_id as u32)), &target)
                            .ok();
                    }
                }
            }
        }
        if let Some((_, inner)) = unwrap_jni_array(obj) {
            return self.array_subtype(&inner.type_descriptor(), &target).ok();
        }
        if unwrap_jni_region_ref(obj).is_some() {
            return self.subtype("Ljava/nio/DirectByteBuffer;", &target).ok();
        }
        match obj {
            WireValue::Class(_) => self.jdk_instance_of("Ljava/lang/Class;", &target).ok(),
            WireValue::String(_) => self.jdk_instance_of("Ljava/lang/String;", &target).ok(),
            WireValue::Array(_) => self.array_subtype(&obj.type_descriptor(), &target).ok(),
            _ => self.subtype(&obj.type_descriptor(), &target).ok(),
        }
    }

    fn take_dirty_bridged_arrays(&mut self) -> Vec<(u32, WireValue)> {
        let dirty = self.heap.take_dirty_watched_arrays();
        if dirty.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(dirty.len());
        for id in dirty {
            if let Some(Obj::Array(arr)) = self.heap.get(id) {
                if matches!(arr.data, ArrData::L(_)) {
                    continue;
                }
                let ty = arr.ty.to_string();
                if let Some(w) = self.heap.export(&EvalValue::Ref(id), &ty) {
                    out.push((id.0, w));
                }
            }
        }
        out
    }

    fn apply_bridged_array_update(&mut self, obj_id: u32, updated: &WireValue) {
        let id = ObjId(obj_id);
        let updated = unwrap_jni_array(updated).map_or(updated, |(_, inner)| inner);
        if matches!(self.heap.get(id), Some(Obj::Array(_))) {
            let _ = self.charge(jni_wire_fuel(updated));
            self.write_back_array(id, None, updated);
        }
    }

    fn take_dirty_regions(&mut self) -> Vec<crate::region::DirtyRegionSpan> {
        let dirty_arrays = self.heap.take_dirty_region_arrays();
        let Some(sb) = self.sandbox.as_mut() else {
            return Vec::new();
        };
        for arr_id in dirty_arrays {
            sb.regions.mark_dirty_full(arr_id);
        }
        let mut pending = Vec::new();
        for (&id, entry) in sb.regions.iter_mut() {
            if !entry.jni_exported
                || entry.detached
                || (entry.bound_on_native && entry.generation == entry.synced_generation)
            {
                continue;
            }
            let is_new = !entry.bound_on_native;
            let ranges = if is_new {
                if entry.len > 0 {
                    vec![(0, entry.len)]
                } else {
                    Vec::new()
                }
            } else {
                std::mem::take(&mut entry.dirty_ranges)
            };
            entry.dirty_ranges.clear();
            entry.bound_on_native = true;
            entry.synced_generation = entry.generation;
            pending.push((
                id,
                entry.backing_array,
                entry.len,
                entry.read_only,
                is_new,
                ranges,
            ));
        }
        let mut out = Vec::with_capacity(pending.len());
        for (id, backing_array, len, read_only, is_new, ranges) in pending {
            let spans = if let Some(Obj::Array(arr)) = self.heap.get(backing_array) {
                if let ArrData::B(bytes) = &arr.data {
                    ranges
                        .into_iter()
                        .filter_map(|(s, e)| {
                            let end = e.min(bytes.len());
                            let start = s.min(end);
                            (start < end || is_new).then(|| {
                                let slice = bytes.get(start..end).unwrap_or_default();
                                (start, slice.iter().map(|&b| b as u8).collect())
                            })
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            out.push(crate::region::DirtyRegionSpan {
                id,
                len,
                read_only,
                is_new,
                spans,
            });
        }
        out
    }

    fn apply_region_deltas(&mut self, deltas: &[crate::region::NativeRegionDelta]) {
        if deltas.is_empty() {
            return;
        }
        for delta in deltas {
            let (backing_array, mapped_file) = {
                let Some(sb) = self.sandbox.as_mut() else {
                    return;
                };
                if delta.detached {
                    sb.regions.mark_detached(delta.id);
                    continue;
                }
                let Some(entry) = sb.regions.get(delta.id) else {
                    continue;
                };
                if entry.detached {
                    continue;
                }
                let mf = match &entry.backing {
                    crate::region::RegionBacking::MappedFile { path, file_offset } => {
                        Some((path.clone(), *file_offset))
                    }
                    crate::region::RegionBacking::DirectBytes => None,
                };
                (entry.backing_array, mf)
            };
            // Write directly via `heap.get_mut` so native deltas are never echoed back as Java
            // mutations.
            if let Some(Obj::Array(arr)) = self.heap.get_mut(backing_array) {
                if let ArrData::B(dst) = &mut arr.data {
                    for (off, bytes) in &delta.spans {
                        let end = off.saturating_add(bytes.len()).min(dst.len());
                        if *off < end {
                            let count = end - *off;
                            if let (Some(dst_slice), Some(src_slice)) =
                                (dst.get_mut(*off..end), bytes.get(..count))
                            {
                                for (d, &s) in dst_slice.iter_mut().zip(src_slice) {
                                    *d = s as i8;
                                }
                            }
                        }
                    }
                }
            }
            // Mirror native direct-buffer writes to `SandboxVfs` for `MappedFile` regions without
            // echoing back to native (`synced_generation` stays equal to `generation`).
            if let Some((path, file_offset)) = mapped_file {
                if let Some(sb) = self.sandbox.as_mut() {
                    for (off, bytes) in &delta.spans {
                        let _ = sb.vfs.write_at(&path, file_offset as usize + *off, bytes);
                    }
                }
            }
        }
    }

    fn register_native_region(&mut self, region_id: u32, bytes: &[u8]) -> Result<(), Refusal> {
        let already = self
            .sandbox
            .as_ref()
            .is_some_and(|sb| sb.regions.get(region_id).is_some());
        if already {
            return Ok(());
        }
        let arr_val = self.new_bytes(bytes)?;
        let EvalValue::Ref(arr_id) = arr_val else {
            return Err(Refusal::new(
                Reason::Unmodelled,
                "native region array failed",
            ));
        };
        self.heap.watch_region_array(arr_id);
        let Some(sb) = self.sandbox.as_mut() else {
            return Err(Refusal::new(
                Reason::Unmodelled,
                "native region without sandbox",
            ));
        };
        sb.regions
            .register_native_region(region_id, arr_id, None, bytes.len())
    }

    fn reset_regions(&mut self) {
        self.heap.clear_region_arrays();
        self.heap.clear_watched_arrays();
        if let Some(sb) = self.sandbox.as_mut() {
            sb.regions.reset();
        }
    }

    fn flush_mapped_files(&mut self) {
        self.flush_mapped_files_for_path(None);
    }

    fn reload_mapped_files(&mut self) {
        Evaluator::reload_mapped_files(self);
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
