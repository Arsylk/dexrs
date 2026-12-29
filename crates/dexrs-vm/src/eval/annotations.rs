//! `AnnotatedElement` in the sandbox: the runtime annotations the DEX files give classes,
//! fields, methods and constructors, and the objects reflection returns for them.
//!
//! An annotation object reads its elements when they are asked for: the value in the DEX file,
//! else the default of the annotation type. What the class of such an object is (a `Proxy`) is
//! not modelled.

use std::rc::Rc;

use dexrs_model::{Annotated, ProgramAnnotation, ProgramValue, TypeId};

use super::Evaluator;
use super::reflective::{binary_name, is_boot_namespace};
use crate::android_sandbox::AndroidObj;
use crate::jdk;
use crate::reflect::ReflectOrigin;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::scalar_value;
use crate::value::{ArrData, EvalValue, MemberHandle, Obj, is_reference};

/// How many values `v` holds, itself included.
fn value_count(v: &ProgramValue) -> u64 {
    match v {
        ProgramValue::Array(items) => 1 + items.iter().map(value_count).sum::<u64>(),
        ProgramValue::Annotation(a) => {
            1 + a.elements.iter().map(|(_, v)| value_count(v)).sum::<u64>()
        }
        _ => 1,
    }
}

impl Evaluator<'_, '_> {
    /// The members of `AnnotatedElement` on a `Class`, `Field`, `Method` or `Constructor`.
    pub(crate) fn annotated_element_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let all = match (name, desc) {
            (
                "getAnnotations" | "getDeclaredAnnotations",
                "()[Ljava/lang/annotation/Annotation;",
            ) => true,
            (
                "getAnnotation" | "getDeclaredAnnotation",
                "(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;",
            )
            | ("isAnnotationPresent", "(Ljava/lang/Class;)Z") => false,
            _ => return None,
        };
        Some(self.annotated_element(name, all, args))
    }

    fn annotated_element(
        &mut self,
        name: &str,
        all: bool,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let asks = name == "isAnnotationPresent";
        let is_class = matches!(args.first(), Some(EvalValue::Class(_)));
        if !all && args.get(1).is_some_and(EvalValue::is_null) {
            let message = (asks && is_class).then_some("annotationClass == null");
            return self.throw_java("Ljava/lang/NullPointerException;", message);
        }
        let wanted = if all {
            None
        } else {
            Some(Self::class_arg(args, 1)?)
        };
        let inherited = is_class && !name.starts_with("getDeclared");
        let found = self.annotations_of(args, wanted.as_deref(), inherited)?;
        let p = self.cx.program;
        let s = p.symbols();
        if let Some(wanted) = wanted {
            let ty = s.lookup_type(&wanted);
            let present = found.into_iter().find(|(t, _)| Some(*t) == ty);
            return match present {
                _ if asks => Ok(Some(EvalValue::boolean(present.is_some()))),
                Some((ty, on)) => self.annotation_on(on, ty).map(Some),
                None => Ok(Some(EvalValue::Null)),
            };
        }
        let mut items = Vec::with_capacity(found.len());
        for (ty, on) in found {
            // The runtime leaves out an annotation whose type is not there.
            let boot = || binary_name(s.type_desc(ty)).is_some_and(|n| is_boot_namespace(&n));
            if p.class(ty).is_some() || boot() {
                items.push(self.annotation_on(on, ty)?);
            }
        }
        jdk::new_array(
            self,
            "[Ljava/lang/annotation/Annotation;",
            ArrData::L(items),
        )
    }

    /// The runtime annotations of the class or member `args` starts with, each with what it is
    /// on: that, or for the `@Inherited` ones of a class, if `inherited`, a superclass. Those of
    /// the framework are not known: refuses, unless only an app's annotation is `wanted`, which
    /// nothing in the framework has.
    fn annotations_of(
        &mut self,
        args: &[EvalValue],
        wanted: Option<&str>,
        inherited: bool,
    ) -> EvalResult<Vec<(TypeId, Annotated)>> {
        self.charge(1)?;
        let p = self.cx.program;
        let s = p.symbols();
        let in_dex = |desc: &str| s.lookup_type(desc).filter(|&ty| p.class(ty).is_some());
        let on = match args.first() {
            Some(EvalValue::Class(c)) if !c.starts_with('L') => return Ok(Vec::new()),
            Some(EvalValue::Class(c)) => in_dex(c).map(Annotated::Class),
            Some(EvalValue::Ref(id)) => match self.heap.get(*id) {
                Some(Obj::Member { handle, .. }) => match handle {
                    MemberHandle::Method(m) | MemberHandle::Constructor(m) => {
                        let id = m.id.filter(|_| m.origin == ReflectOrigin::Program);
                        id.map(Annotated::Method)
                    }
                    MemberHandle::Field(f) => {
                        let id = f.id.filter(|_| f.origin == ReflectOrigin::Program);
                        id.map(Annotated::Field)
                    }
                },
                // A member only the sandbox's framework models know.
                _ => None,
            },
            _ => return refuse(Reason::Opaque, "annotations of an unknown element"),
        };
        let Some(on) = on else {
            return match wanted.and_then(in_dex) {
                Some(_) => Ok(Vec::new()),
                None => refuse(Reason::Unmodelled, "annotations of a framework element"),
            };
        };
        let unreadable = Refusal::new(Reason::Unmodelled, "annotations of this element");
        let own = p.runtime_annotations(on).ok_or(unreadable)?;
        self.charge(own.len() as u64)?;
        let mut found: Vec<_> = own.into_iter().map(|a| (a, on)).collect();
        let marker = s.lookup_type("Ljava/lang/annotation/Inherited;");
        let mut next = match on {
            Annotated::Class(ty) if inherited => p.class(ty).and_then(|c| c.superclass),
            _ => None,
        };
        while let Some((ty, def)) = next.and_then(|ty| Some((ty, p.class(ty)?))) {
            let on = Annotated::Class(ty);
            let own = p.runtime_annotations(on).ok_or(unreadable)?;
            self.charge(1 + own.len() as u64)?;
            for a in own {
                // The framework has no `@Inherited` annotation.
                let passed_on = p
                    .runtime_annotations(Annotated::Class(a))
                    .is_some_and(|of| marker.is_some_and(|m| of.contains(&m)));
                if passed_on && !found.iter().any(|(f, _)| *f == a) {
                    found.push((a, on));
                }
            }
            next = def.superclass;
        }
        Ok(found)
    }

    /// The object of the annotation of type `ty` on `on`.
    fn annotation_on(&mut self, on: Annotated, ty: TypeId) -> EvalResult<EvalValue> {
        let a = self
            .cx
            .program
            .runtime_annotation(on, ty)
            .ok_or(Refusal::new(Reason::Unmodelled, "an unreadable annotation"))?;
        self.charge(a.elements.iter().map(|(_, v)| value_count(v)).sum())?;
        self.annotation_object(a)
    }

    fn annotation_object(&mut self, a: ProgramAnnotation) -> EvalResult<EvalValue> {
        self.charge(1)?;
        let class = self.desc(a.ty);
        self.alloc_android_obj(class, AndroidObj::Annotation(Rc::new(a)))
    }

    /// A member of annotation object `a` besides those of `Object`.
    pub(crate) fn annotation_member(
        &mut self,
        a: &ProgramAnnotation,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("annotationType", "()Ljava/lang/Class;") => {
                let class = EvalValue::Class(Rc::from(self.desc(a.ty)));
                Some(self.charge(1).map(|()| Some(class)))
            }
            ("getClass", "()Ljava/lang/Class;") => {
                Some(refuse(Reason::Unmodelled, "getClass of an annotation"))
            }
            _ => {
                let ret = desc.strip_prefix("()")?;
                self.annotation_element(a, name, ret)
                    .transpose()
                    .map(|v| v.map(Some))
            }
        }
    }

    /// Element `name` of type `ret` of annotation `a`, `None` if its type has none.
    fn annotation_element(
        &mut self,
        a: &ProgramAnnotation,
        name: &str,
        ret: &str,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1 + a.elements.len() as u64)?;
        let p = self.cx.program;
        let s = p.symbols();
        let Some(id) = s.lookup_string(name) else {
            return Ok(None);
        };
        if let Some((_, v)) = a.elements.iter().find(|(n, _)| *n == id) {
            return self.annotation_value(ret, v).map(Some);
        }
        let decl = s
            .lookup_proto_desc(&format!("(){ret}"))
            .and_then(|proto| p.method_decl(s.find_method(a.ty, id, proto)?));
        match decl.map(|d| d.annotation_default) {
            None => Ok(None),
            Some(Some(v)) => {
                self.charge(value_count(&v))?;
                self.annotation_value(ret, &v).map(Some)
            }
            Some(None) => refuse(Reason::Unmodelled, "an annotation element without a value"),
        }
    }

    /// Element value `v` as an object or primitive of type `desc`; every read makes a new array.
    fn annotation_value(&mut self, desc: &str, v: &ProgramValue) -> EvalResult<EvalValue> {
        let mismatch = Refusal::new(Reason::Unmodelled, "an annotation element of another type");
        let p = self.cx.program;
        let s = p.symbols();
        match v {
            ProgramValue::Array(items) => {
                self.charge(items.len() as u64)?;
                let element = desc.strip_prefix('[').ok_or(mismatch)?;
                let mut data = ArrData::zeroed(desc, items.len()).ok_or(mismatch)?;
                for (i, item) in items.iter().enumerate() {
                    let item = self.annotation_value(element, item)?;
                    if !data.set(i, item) {
                        return Err(mismatch);
                    }
                }
                jdk::new_array(self, desc, data)?.ok_or(mismatch)
            }
            ProgramValue::Enum(f) => {
                if s.get_field(*f).is_none_or(|f| s.type_desc(f.ty) != desc) {
                    return Err(mismatch);
                }
                let site = *self.stack.last().ok_or(mismatch)?;
                match self.static_get(site, *f)? {
                    v @ EvalValue::Ref(_) => Ok(v),
                    _ => refuse(Reason::Unmodelled, "an enum constant of an annotation"),
                }
            }
            ProgramValue::Annotation(a) if s.type_desc(a.ty) == desc => {
                self.annotation_object((**a).clone())
            }
            ProgramValue::Null => Err(mismatch),
            v => scalar_value(self, desc, v)?.ok_or(mismatch),
        }
    }

    /// The elements of annotation `a` in the order its type declares them, each with its name;
    /// the primitives boxed.
    fn annotation_elements(
        &mut self,
        a: &ProgramAnnotation,
    ) -> EvalResult<Vec<(String, EvalValue)>> {
        let p = self.cx.program;
        let s = p.symbols();
        let Some(class) = p.class(a.ty) else {
            return refuse(Reason::Unmodelled, "elements of a framework annotation");
        };
        let mut out = Vec::new();
        for m in class.methods.iter().filter(|m| m.access.is_abstract()) {
            let parts = s.get_method(m.id).and_then(|sym| {
                let ret = s.type_desc(s.get_proto(sym.proto)?.ret);
                Some((s.get_string(sym.name)?, ret))
            });
            let (name, ret) = parts.ok_or(Refusal::new(Reason::Unmodelled, "element name"))?;
            let Some(v) = self.annotation_element(a, name, ret)? else {
                return refuse(Reason::Unmodelled, "an annotation element");
            };
            let v = if is_reference(ret) {
                v
            } else {
                self.vm_box_value(v, ret)?
            };
            out.push((name.to_owned(), v));
        }
        Ok(out)
    }

    /// `Arrays.name(new Object[] {v})`, which goes into `v` if it is an array.
    pub(super) fn deep(&mut self, name: &str, ret: &str, v: EvalValue) -> EvalResult<EvalValue> {
        let array = self
            .heap
            .array("[Ljava/lang/Object;", ArrData::L(vec![v]))?;
        let desc = format!("([Ljava/lang/Object;){ret}");
        self.nested(|ev| ev.dispatch_member("Ljava/util/Arrays;", name, &desc, true, &[array]))?
            .ok_or(Refusal::new(Reason::Unmodelled, "Arrays result"))
    }

    /// `Annotation.equals`: the same type and equal elements.
    pub(crate) fn annotation_equals(
        &mut self,
        a: &ProgramAnnotation,
        other: &EvalValue,
    ) -> EvalResult<bool> {
        self.charge(1)?;
        if matches!(other, EvalValue::Opaque(_)) {
            return refuse(Reason::Opaque, "equals with opaque");
        }
        let b = match self.android_obj(other) {
            Some(AndroidObj::Annotation(b)) if b.ty == a.ty => Rc::clone(b),
            _ => return Ok(false),
        };
        let (xs, ys) = (self.annotation_elements(a)?, self.annotation_elements(&b)?);
        for ((_, x), (_, y)) in xs.into_iter().zip(ys) {
            let desc = "(Ljava/lang/Object;Ljava/lang/Object;)Z";
            let same = self.nested(|ev| {
                ev.dispatch_member("Ljava/util/Objects;", "deepEquals", desc, true, &[x, y])
            })?;
            if same != Some(EvalValue::I32(1)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `Annotation.hashCode`: the sum of `127 * name.hashCode() ^ value.hashCode()`.
    pub(crate) fn annotation_hash(&mut self, a: &ProgramAnnotation) -> EvalResult<i32> {
        self.charge(1)?;
        let mut sum = 0i32;
        for (name, v) in self.annotation_elements(a)? {
            let units: Vec<u16> = name.encode_utf16().collect();
            // The hash of a list of one is 31 more than that of its element.
            let of_list = self.deep("deepHashCode", "I", v)?;
            let hash = of_list.as_i32().unwrap_or(0).wrapping_sub(31);
            sum = sum.wrapping_add(jdk::java_hash(&units).wrapping_mul(127) ^ hash);
        }
        Ok(sum)
    }

    /// `Annotation.toString`: `@pkg.Type(name=value, list=[a, b])`.
    pub(crate) fn annotation_text(&mut self, a: &ProgramAnnotation) -> EvalResult<Rc<[u16]>> {
        self.charge(1)?;
        let name = binary_name(self.desc(a.ty)).unwrap_or_default();
        let mut out: Vec<u16> = format!("@{name}(").encode_utf16().collect();
        for (i, (name, v)) in self.annotation_elements(a)?.into_iter().enumerate() {
            let sep = if i == 0 { "" } else { ", " };
            out.extend(format!("{sep}{name}=").encode_utf16());
            let list = self.deep("deepToString", "Ljava/lang/String;", v)?;
            let units = self.units_of(&list)?;
            // Without the brackets of the list of one.
            out.extend(units.get(1..units.len().saturating_sub(1)).unwrap_or(&[]));
        }
        out.push(u16::from(b')'));
        Ok(Rc::from(out))
    }
}
