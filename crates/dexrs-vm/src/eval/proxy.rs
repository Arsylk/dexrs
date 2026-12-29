//! `java.lang.reflect.Proxy`: classes made at run time that hand every interface call to an
//! `InvocationHandler`.
//!
//! A proxy class belongs to its list of interfaces; the class loader is not part of its
//! identity, as a class name denotes one class here. Its members follow ART: the handler gets
//! the most specific declaration of the interface method, or `Object`'s for `equals`,
//! `hashCode` and `toString`, and the same `Method` object on each call.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_model::{AccessFlags, MethodId, Subtype, TypeId};

use super::Evaluator;
use super::reflective::{binary_name, type_name, unbox_to};
use crate::android_sandbox::AndroidObj;
use crate::reflect::{ReflectMethod, ReflectOrigin};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::registry::support::{IAE, NPE};
use crate::sandbox::MissingEnvKind;
use crate::value::{ArrData, EvalValue, MemberHandle, Obj, ObjId, is_reference};

const OBJECT: &str = "Ljava/lang/Object;";
const PROXY: &str = "Ljava/lang/reflect/Proxy;";
const INVOKE: &str =
    "(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;";

/// A proxy class made in this session.
#[derive(Clone, Debug)]
pub(crate) struct ProxyClass {
    interfaces: Rc<[Rc<str>]>,
    /// The methods called so far, by name and descriptor.
    methods: BTreeMap<(Rc<str>, Rc<str>), ProxyMethod>,
}

#[derive(Clone, Debug)]
struct ProxyMethod {
    /// The `Method` the handler gets.
    method: EvalValue,
    /// What each interface that declares the method lets it throw, `None` if not known.
    throws: Option<Rc<[Box<[TypeId]>]>>,
}

/// A declaration of an interface method.
struct Declared {
    class: TypeId,
    id: Option<MethodId>,
    access: AccessFlags,
    origin: ReflectOrigin,
    throws: Box<[TypeId]>,
}

impl Evaluator<'_, '_> {
    fn proxy_class(&self, class: &str) -> Option<&ProxyClass> {
        self.sandbox.as_ref()?.android.proxy_classes.get(class)
    }

    /// The interfaces of `class` in the order of its list, if it is a proxy class.
    pub(crate) fn proxy_interfaces(&self, class: &str) -> Option<Rc<[Rc<str>]>> {
        self.proxy_class(class).map(|c| Rc::clone(&c.interfaces))
    }

    /// Whether `sub` is a subtype of `sup` when one of them is a proxy class, else `None`.
    pub(super) fn proxy_subtype(&self, sub: &str, sup: &str) -> Option<EvalResult<bool>> {
        if sub == sup {
            return None;
        }
        let Some(class) = self.proxy_class(sub) else {
            return self.proxy_class(sup).map(|_| Ok(false));
        };
        if matches!(sup, OBJECT | PROXY | "Ljava/io/Serializable;") {
            return Some(Ok(true));
        }
        let mut out = Ok(false);
        for interface in class.interfaces.iter() {
            match self.subtype(interface, sup) {
                Ok(true) => return Some(Ok(true)),
                Ok(false) => {}
                Err(r) => out = Err(r),
            }
        }
        Some(out)
    }

    /// `Proxy.getProxyClass(loader, interfaces)`: the class of `interfaces`, a `Class[]`.
    pub(crate) fn proxy_class_for(&mut self, interfaces: &EvalValue) -> EvalResult<Rc<str>> {
        let items = match self.heap.array_of(interfaces)?.map(|a| &a.data) {
            Some(ArrData::L(items)) => items.clone(),
            Some(_) => return refuse(Reason::Unmodelled, "Class[]"),
            None => return self.throw_java(NPE, None),
        };
        self.charge(1 + items.len() as u64)?;
        let p = self.cx.program;
        let mut list: Vec<Rc<str>> = Vec::with_capacity(items.len());
        let mut seen = BTreeSet::new();
        let mut package: Option<String> = None;
        for i in 0..items.len() {
            let class = self.class_descriptor(&items, i)?;
            let name = binary_name(&class).unwrap_or_default();
            let decl = p
                .symbols()
                .lookup_type(&class)
                .and_then(|t| p.class_decl(t));
            let (interface, public) = match &decl {
                Some(d) => (d.class_access.is_interface(), d.access.is_public()),
                None if !class.starts_with('L') => (false, true),
                None => match crate::registry::registry().get(&class) {
                    Some(def) => (def.superclass.is_none() && &*class != OBJECT, true),
                    None => return refuse(Reason::Unmodelled, "a proxy of an unknown class"),
                },
            };
            if !interface {
                return self.throw_java(IAE, Some(&format!("{name} is not an interface")));
            }
            if !seen.insert(Rc::clone(&class)) {
                return self.throw_java(IAE, Some(&format!("repeated interface: {name}")));
            }
            if !public {
                let own = class.rfind('/').and_then(|i| class.get(1..=i));
                let own = own.unwrap_or_default();
                if package.as_deref().is_some_and(|other| other != own) {
                    let text = "non-public interfaces from different packages";
                    return self.throw_java(IAE, Some(text));
                }
                package = Some(own.to_owned());
            }
            list.push(class);
        }
        let Some(sb) = &mut self.sandbox else {
            return refuse(Reason::Unmodelled, "Proxy");
        };
        let classes = &mut sb.android.proxy_classes;
        let count = classes.len();
        let known = classes.iter().find(|(_, c)| *c.interfaces == *list);
        let class = if let Some((class, _)) = known {
            Rc::clone(class)
        } else {
            let class: Rc<str> = format!("L{}$Proxy{count};", package.unwrap_or_default()).into();
            let made = ProxyClass {
                interfaces: list.into(),
                methods: BTreeMap::new(),
            };
            classes.insert(Rc::clone(&class), made);
            class
        };
        self.charge(count as u64)?;
        Ok(class)
    }

    /// `Proxy.newProxyInstance(loader, interfaces, handler)`.
    pub(crate) fn new_proxy(
        &mut self,
        interfaces: &EvalValue,
        handler: EvalValue,
    ) -> EvalResult<EvalValue> {
        self.object_id(&handler)?;
        let class = self.proxy_class_for(interfaces)?;
        self.alloc_android_obj(&class, AndroidObj::Proxy(handler))
    }

    /// The handler of `v`, if it is a proxy.
    pub(crate) fn proxy_handler(&self, v: &EvalValue) -> Option<EvalValue> {
        match self.android_obj(v)? {
            AndroidObj::Proxy(handler) => Some(handler.clone()),
            _ => None,
        }
    }

    /// A virtual call on `args[0]`, if it is a proxy and the member is not a final one of
    /// `Object`: the handler's `invoke`. `class` is the class the call names.
    pub(crate) fn try_proxy_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let this = args.first()?;
        let handler = self.proxy_handler(this)?;
        if name == "getClass" && desc == "()Ljava/lang/Class;" {
            return None;
        }
        if let Some(res) = self.try_object_monitor_call(this, name, desc, args) {
            return Some(res);
        }
        Some(self.proxy_call(&handler, class, name, desc, args))
    }

    fn proxy_call(
        &mut self,
        handler: &EvalValue,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let bad = Refusal::new(Reason::Unmodelled, "a call on a proxy");
        let (this, rest) = args.split_first().ok_or(bad)?;
        let (params, ret) = dexrs_ir::split_method_descriptor(desc).ok_or(bad)?;
        let member = self.proxy_method(this, class, name, desc)?;
        self.charge(1 + params.len() as u64)?;
        let mut boxed = Vec::with_capacity(params.len());
        for (v, param) in rest.iter().zip(&params) {
            boxed.push(match v {
                v if !is_reference(param) => self.vm_box_value(v.clone(), param)?,
                v if v.is_null() => EvalValue::Null,
                v => v.clone(),
            });
        }
        // As on ART, a method without parameters gets no array.
        let array = if boxed.is_empty() {
            EvalValue::Null
        } else {
            self.heap.array("[Ljava/lang/Object;", ArrData::L(boxed))?
        };
        let call = [this.clone(), member.method, array];
        match self.java_call(handler, "invoke", INVOKE, &call) {
            Ok(_) if ret == "V" => Ok(None),
            Ok(out) => self.proxy_result(&out.ok_or(bad)?, ret).map(Some),
            Err(r) if r.reason == Reason::Throws => {
                Err(self.proxy_throw(r, member.throws.as_deref())?)
            }
            Err(r) => Err(r),
        }
    }

    /// What the handler returned, as type `ret` of the method.
    fn proxy_result(&mut self, v: &EvalValue, ret: &str) -> EvalResult<EvalValue> {
        let reference = is_reference(ret);
        if v.is_null() {
            if reference {
                return Ok(EvalValue::Null);
            }
            let ret = type_name(ret);
            let text = format!("Expected to unbox a '{ret}' primitive type but was returned null");
            return self.throw_java(NPE, Some(&text));
        }
        let out = if reference {
            self.fits(v, ret)?.then(|| v.clone())
        } else {
            match v {
                EvalValue::Opaque(_) => return refuse(Reason::Opaque, "opaque proxy result"),
                EvalValue::Ref(id) => match self.heap.get(*id) {
                    Some(Obj::Boxed(kind, bits)) => unbox_to(*kind, *bits, ret, false),
                    _ => None,
                },
                _ => None,
            }
        };
        if let Some(out) = out {
            return Ok(out);
        }
        let have = self.heap.runtime_desc(v).unwrap_or_default();
        let (have, ret) = (type_name(&have), type_name(ret));
        let text = format!("Couldn't convert result of type {have} to {ret}");
        self.throw_java("Ljava/lang/ClassCastException;", Some(&text))
    }

    /// The exception a proxy throws for one of its handler (`thrown`): a checked one the method
    /// does not declare is wrapped.
    fn proxy_throw(
        &mut self,
        thrown: Refusal,
        throws: Option<&[Box<[TypeId]>]>,
    ) -> EvalResult<Refusal> {
        let Some(id) = self.pending_exception else {
            return Ok(thrown);
        };
        let class = self.heap.get(id).map(Obj::class).unwrap_or_default();
        for unchecked in ["Ljava/lang/RuntimeException;", "Ljava/lang/Error;"] {
            if self.exception_matches_desc(&class, unchecked)? {
                return Ok(thrown);
            }
        }
        let Some(throws) = throws else {
            return refuse(Reason::Unmodelled, "the exceptions of a hidden interface");
        };
        let mut declared = !throws.is_empty();
        for list in throws {
            let mut any = false;
            for &ty in list {
                any = any || self.exception_matches_id(id, ty)?;
            }
            declared &= any;
        }
        if declared {
            return Ok(thrown);
        }
        let stack = self.capture_stack();
        let wrapper = "Ljava/lang/reflect/UndeclaredThrowableException;";
        self.pending_exception = Some(self.heap.alloc(Obj::Exception {
            class: wrapper.into(),
            message: None,
            message_known: true,
            cause: Some(id),
            stack,
        })?);
        Ok(Refusal::new(Reason::Throws, "UndeclaredThrowableException"))
    }

    /// The method a call of `name` `desc` through `named` on proxy `this` stands for.
    fn proxy_method(
        &mut self,
        this: &EvalValue,
        named: &str,
        name: &str,
        desc: &str,
    ) -> EvalResult<ProxyMethod> {
        let class = self.heap.runtime_desc(this).unwrap_or_default();
        let key = (Rc::from(name), Rc::from(desc));
        let lost = Refusal::new(Reason::Unmodelled, "the class of a proxy");
        let of = self.proxy_class(&class).ok_or(lost)?;
        if let Some(known) = of.methods.get(&key) {
            return Ok(known.clone());
        }
        let interfaces = Rc::clone(&of.interfaces);
        let found = self.resolve_proxy_method(&interfaces, named, name, desc)?;
        let sb = self.sandbox.as_mut().ok_or(lost)?;
        let of = sb.android.proxy_classes.get_mut(&class).ok_or(lost)?;
        of.methods.insert(key, found.clone());
        Ok(found)
    }

    fn resolve_proxy_method(
        &mut self,
        interfaces: &[Rc<str>],
        named: &str,
        name: &str,
        desc: &str,
    ) -> EvalResult<ProxyMethod> {
        let p = self.cx.program;
        let of_object = matches!(
            (name, desc),
            ("equals", "(Ljava/lang/Object;)Z")
                | ("hashCode", "()I")
                | ("toString", "()Ljava/lang/String;")
        );
        let mut found = Vec::new();
        if of_object {
            found.extend(self.declared_method(p.object_type(), name, desc));
        } else {
            for ty in self.all_interfaces(interfaces)? {
                found.extend(self.declared_method(ty, name, desc));
            }
        }
        // The first one that no other overrides.
        let below = |a, b| a != b && matches!(p.is_subtype(a, b), Subtype::Yes);
        let first = found
            .iter()
            .find(|m| !found.iter().any(|other| below(other.class, m.class)));
        if let Some(m) = first {
            let handle = MemberHandle::Method(ReflectMethod {
                declaring: m.class,
                home: m.class,
                name: name.into(),
                descriptor: desc.into(),
                access: m.access,
                origin: m.origin,
                id: m.id,
            });
            let method = self.handle(handle)?.unwrap_or(EvalValue::Null);
            let throws = found.into_iter().map(|m| m.throws).collect();
            return Ok(ProxyMethod {
                method,
                throws: Some(throws),
            });
        }
        // An interface only the registry has, such as a hidden one.
        let hidden = p
            .symbols()
            .lookup_type(named)
            .and_then(|t| p.class_decl(t))
            .is_none()
            && interfaces.iter().any(|i| &**i == named);
        if !of_object && !hidden {
            let why = "a proxy has no such interface method";
            self.record_missing_env(MissingEnvKind::Method, named, name, desc, why);
            return refuse(Reason::Unmodelled, why);
        }
        let method = self.alloc_android_obj(
            "Ljava/lang/reflect/Method;",
            AndroidObj::FrameworkMethod {
                class: if of_object { OBJECT } else { named }.to_owned(),
                name: name.to_owned(),
                desc: desc.to_owned(),
                is_static: false,
                accessible: false,
            },
        )?;
        let throws = of_object.then(|| Rc::from(Vec::new()));
        Ok(ProxyMethod { method, throws })
    }

    /// The instance method `name` `desc` that `ty` itself declares.
    fn declared_method(&self, ty: TypeId, name: &str, desc: &str) -> Option<Declared> {
        let p = self.cx.program;
        let s = p.symbols();
        let (id, decl, origin) = if p.class(ty).is_some() {
            let id = s.find_method(ty, s.lookup_string(name)?, s.lookup_proto_desc(desc)?)?;
            p.method_def(id).filter(|(def, _)| def.ty == ty)?;
            (Some(id), p.method_decl(id)?, ReflectOrigin::Program)
        } else {
            let methods = p.framework_methods(ty, name);
            let m = methods.into_iter().find(|m| &*m.descriptor == desc)?;
            (m.id, m.decl, ReflectOrigin::Framework)
        };
        (decl.access.is_public() && !decl.access.is_static()).then_some(Declared {
            class: ty,
            id,
            access: decl.access,
            origin,
            throws: decl.throws,
        })
    }

    /// `interfaces` and their superinterfaces, each after its own, as ART collects them.
    fn all_interfaces(&mut self, interfaces: &[Rc<str>]) -> EvalResult<Vec<TypeId>> {
        let p = self.cx.program;
        let s = p.symbols();
        let listed = interfaces.iter().filter_map(|i| s.lookup_type(i));
        let mut work: Vec<(TypeId, bool)> = listed.map(|t| (t, false)).collect();
        work.reverse();
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        while let Some((ty, supers_done)) = work.pop() {
            if supers_done {
                out.push(ty);
                continue;
            }
            if !seen.insert(ty) {
                continue;
            }
            self.charge(1)?;
            work.push((ty, true));
            if let Some(d) = p.class_decl(ty) {
                work.extend(d.interfaces.iter().rev().map(|&t| (t, false)));
            }
        }
        Ok(out)
    }

    /// Calls `Object` member `name` of proxy `id` for the framework.
    pub(crate) fn proxy_object_member(
        &mut self,
        id: ObjId,
        name: &str,
        desc: &str,
        rest: &[EvalValue],
    ) -> Option<EvalResult<EvalValue>> {
        let mut args = vec![EvalValue::Ref(id)];
        args.extend_from_slice(rest);
        let out = self.try_proxy_call(OBJECT, name, desc, &args)?;
        Some(out.map(|v| v.unwrap_or(EvalValue::Null)))
    }
}
