//! Calls (`docs/DEOBF.md` §5.3): which body a call runs, program or JDK, and the JDK host.
//!
//! A program method with code is interpreted when it is static, private, final, a
//! constructor, declared by a final class, or called on a scratch object whose exact class
//! selects it; on an opaque receiver only under the same rule minus the last case. A JDK
//! member evaluates through the table of [`crate::jdk`], with receiver dispatch for the
//! members declared on `Object`, `CharSequence`, `Comparable`, `Number` and `Appendable`.

use std::rc::Rc;

use dexrs_model::{AccessFlags, ExternalKind, InvokeKind, MethodId, Resolution, Role, TypeId};

use super::{Evaluator, Missing};
use crate::jdk::{self, Host, JdkMember};
use crate::options::DeobfOptions;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{EvalValue, Heap, Obj, ObjId};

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
        if self.is_sandbox() {
            if let Some(mocked) = self.try_mock_call(names, args) {
                return mocked;
            }
            if kind != InvokeKind::Static {
                if let Some(apk) = self.try_apk_context_call(names, args) {
                    return apk;
                }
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
                if let Some((def, access, class, has_code)) = self.program_def(m, kind)? {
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
                refuse(Reason::Unmodelled, "invoke-polymorphic or invoke-custom")
            }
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
                        let row = jdk::lookup_dispatched(
                            &names.class,
                            &runtime,
                            &names.name,
                            &names.desc,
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
                let row = jdk::lookup_dispatched(
                    &names.class,
                    "Ljava/lang/Class;",
                    &names.name,
                    &names.desc,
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
                return self.helper_member(&names.class, &names.name, &names.desc, args);
            }
            return refuse(Reason::Unmodelled, "framework member");
        };
        self.note_api(Some(row.api), Missing::Linkage)?;
        if args.iter().any(|a| matches!(a, EvalValue::Par(_))) {
            return refuse(Reason::Opaque, "parity value as a JDK argument");
        }
        let out = self.run_jdk_row(row, args);
        // The arrays the member wrote in place (a writable root argument's copy among them).
        let written = self.heap.take_written();
        self.effects.written_args.extend(written);
        if let Err(r) = out {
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
    use super::package_of;

    #[test]
    fn packages_of_descriptors() {
        assert_eq!(package_of("La/b/C;"), "a/b");
        assert_eq!(package_of("LC;"), "");
        assert_eq!(package_of("[La/C;"), "a");
    }
}
