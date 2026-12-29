//! Generic types in the sandbox: the `java.lang.reflect.Type` objects reflection makes from the
//! `Signature` annotations of the DEX files and the signatures of the class set.
//!
//! They follow libcore's `libcore.reflect.*Impl`, not the JDK: a type without arguments of its
//! own is its class, whatever its outer class has, and an array in a signature is always a
//! `GenericArrayType`, `String[]` and `int[]` too. As there, the classes and variables a type
//! names are looked up when they are asked for.

use std::rc::Rc;

use dexrs_model::Enclosing;
use dexrs_types::signature::{
    self, ClassSignature, MethodSignature, SigClass, SigType, SigTypeArg, SigTypeParam,
};

use super::Evaluator;
use super::reflective::{binary_name, type_name};
use crate::android_sandbox::{AndroidObj, is_known_sandbox_class, sandbox_class_identity_hash};
use crate::jdk;
use crate::reflect::{ReflectField, ReflectMethod, ReflectOrigin};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::MissingEnvKind;
use crate::value::{ArrData, EvalValue, MemberHandle};

const OBJECT: &str = "Ljava/lang/Object;";
const TYPES: &str = "[Ljava/lang/reflect/Type;";

/// How many scopes a type variable is looked for in.
const MAX_SCOPES: usize = 64;

/// The state of a `ParameterizedType`, `GenericArrayType`, `WildcardType` or `TypeVariable`.
#[derive(Clone, Debug)]
pub(crate) struct GenericType {
    form: Form,
    /// The class or method whose signature this is from, where its type variables are looked up.
    scope: Enclosing,
}

#[derive(Clone, Debug)]
enum Form {
    /// The last part has arguments.
    Parameterized(SigClass),
    /// The component type.
    Array(SigType),
    /// Never `Exact`.
    Wildcard(SigTypeArg),
    Variable(Box<str>),
}

impl GenericType {
    fn class(&self) -> &'static str {
        match self.form {
            Form::Parameterized(_) => "Llibcore/reflect/ParameterizedTypeImpl;",
            Form::Array(_) => "Llibcore/reflect/GenericArrayTypeImpl;",
            Form::Wildcard(_) => "Llibcore/reflect/WildcardTypeImpl;",
            Form::Variable(_) => "Llibcore/reflect/TypeVariableImpl;",
        }
    }

    /// The interface of the type and the getters `equals` and `hashCode` read, in the order
    /// `hashCode` does.
    fn getters(&self) -> (&'static str, &'static [(&'static str, &'static str)]) {
        const TYPE: &str = "()Ljava/lang/reflect/Type;";
        const LIST: &str = "()[Ljava/lang/reflect/Type;";
        match self.form {
            Form::Parameterized(_) => (
                "Ljava/lang/reflect/ParameterizedType;",
                &[
                    ("getRawType", TYPE),
                    ("getOwnerType", TYPE),
                    ("getActualTypeArguments", LIST),
                ],
            ),
            Form::Array(_) => (
                "Ljava/lang/reflect/GenericArrayType;",
                &[("getGenericComponentType", TYPE)],
            ),
            Form::Wildcard(_) => (
                "Ljava/lang/reflect/WildcardType;",
                &[("getLowerBounds", LIST), ("getUpperBounds", LIST)],
            ),
            Form::Variable(_) => (
                "Ljava/lang/reflect/TypeVariable;",
                &[
                    ("getName", "()Ljava/lang/String;"),
                    (
                        "getGenericDeclaration",
                        "()Ljava/lang/reflect/GenericDeclaration;",
                    ),
                ],
            ),
        }
    }

    /// `toString()` and `getTypeName()`: `java.util.Map<java.lang.String, ? extends T[]>`.
    fn text(&self) -> String {
        match &self.form {
            Form::Parameterized(c) => class_text(c),
            Form::Array(t) => type_text(t) + "[]",
            Form::Wildcard(a) => arg_text(a),
            Form::Variable(name) => name.to_string(),
        }
    }
}

/// The descriptor of the class `c` names, without the arguments.
fn descriptor(c: &SigClass) -> String {
    let names: Vec<&str> = c.parts.iter().map(|p| &*p.name).collect();
    let sep = if c.package.is_empty() { "" } else { "/" };
    format!("L{}{sep}{};", c.package, names.join("$"))
}

/// The type arguments of `c`, without those of the classes it is nested in.
fn own_args(c: &SigClass) -> &[SigTypeArg] {
    c.parts.last().map_or(&[], |p| &p.args)
}

fn class_text(c: &SigClass) -> String {
    let name = type_name(&descriptor(c));
    let args: Vec<String> = own_args(c).iter().map(arg_text).collect();
    if args.is_empty() {
        return name;
    }
    format!("{name}<{}>", args.join(", "))
}

fn type_text(t: &SigType) -> String {
    match t {
        SigType::Base(_) => type_name(&t.to_string()),
        SigType::Class(c) => class_text(c),
        SigType::TypeVar(name) => name.to_string(),
        SigType::Array { dims, elem } => type_text(elem) + &"[]".repeat(usize::from(*dims)),
    }
}

fn arg_text(a: &SigTypeArg) -> String {
    match a {
        SigTypeArg::Any => "?".into(),
        SigTypeArg::Exact(t) => type_text(t),
        SigTypeArg::Extends(SigType::Class(c)) if descriptor(c) == OBJECT => "?".into(),
        SigTypeArg::Extends(t) => format!("? extends {}", type_text(t)),
        SigTypeArg::Super(t) => format!("? super {}", type_text(t)),
    }
}

fn object_class() -> EvalValue {
    EvalValue::Class(Rc::from(OBJECT))
}

impl Evaluator<'_, '_> {
    /// Reads signature `text` with `parse`.
    fn parse_signature<T>(
        &mut self,
        text: &str,
        parse: fn(&str) -> dexrs_types::Result<T>,
    ) -> EvalResult<T> {
        self.charge(text.len() as u64)?;
        let bad = Refusal::new(Reason::Reflection, "a malformed generic signature");
        parse(text).map_err(|_| bad)
    }

    fn class_signature(&mut self, class: &str) -> EvalResult<Option<(Enclosing, ClassSignature)>> {
        let p = self.cx.program;
        let decl = p
            .symbols()
            .lookup_type(class)
            .and_then(|ty| Some((ty, p.class_decl(ty)?)));
        let Some((ty, decl)) = decl else {
            if class.starts_with('L') {
                return refuse(Reason::Reflection, "generic signature of an unknown class");
            }
            return Ok(None);
        };
        let Some(text) = decl.signature else {
            return Ok(None);
        };
        let sig = self.parse_signature(&text, signature::parse_class)?;
        Ok(Some((Enclosing::Class(ty), sig)))
    }

    fn method_signature(
        &mut self,
        m: &ReflectMethod,
    ) -> EvalResult<Option<(Enclosing, MethodSignature)>> {
        let decl =
            m.id.and_then(|id| Some((id, self.cx.program.method_decl(id)?)));
        let Some((id, decl)) = decl else {
            return refuse(Reason::Reflection, "generic signature of an unknown method");
        };
        let Some(text) = decl.signature else {
            return Ok(None);
        };
        let sig = self.parse_signature(&text, signature::parse_method)?;
        Ok(Some((Enclosing::Method(id), sig)))
    }

    /// The class of descriptor `desc`, which a signature names and may not be there.
    fn signature_class(&mut self, desc: &str) -> EvalResult<EvalValue> {
        let p = self.cx.program;
        let ty = p.symbols().lookup_type(desc);
        if ty.is_some_and(|ty| p.class(ty).is_some())
            || p.framework().is_some_and(|f| f.find(desc).is_some())
            || is_known_sandbox_class(desc)
            || jdk::class_api(desc).is_some()
        {
            return Ok(EvalValue::Class(Rc::from(desc)));
        }
        let name = binary_name(desc).unwrap_or_default();
        self.record_missing_env(
            MissingEnvKind::Method,
            desc,
            "forName",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            format!(
                "class `{name}` of a generic signature is not defined, listed, or modelled: threw TypeNotPresentException"
            ),
        );
        let message = format!("Type {name} not present");
        self.throw_java("Ljava/lang/TypeNotPresentException;", Some(&message))
    }

    fn generic_object(&mut self, form: Form, scope: Enclosing) -> EvalResult<EvalValue> {
        let g = GenericType { form, scope };
        self.alloc_android_obj(g.class(), AndroidObj::GenericType(Rc::new(g)))
    }

    /// The `Type` of `t`, a part of a signature of `scope`: a `Class` or an object.
    fn type_value(&mut self, t: &SigType, scope: Enclosing) -> EvalResult<EvalValue> {
        self.charge(1 + t.to_string().len() as u64)?;
        let form = match t {
            SigType::Base(_) => return Ok(EvalValue::Class(Rc::from(t.to_string()))),
            SigType::Class(c) if own_args(c).is_empty() => {
                return self.signature_class(&descriptor(c));
            }
            SigType::Class(c) => Form::Parameterized(c.clone()),
            SigType::TypeVar(name) => Form::Variable(name.clone()),
            SigType::Array { dims: 0 | 1, elem } => Form::Array((**elem).clone()),
            SigType::Array { dims, elem } => Form::Array(SigType::Array {
                dims: dims - 1,
                elem: elem.clone(),
            }),
        };
        self.generic_object(form, scope)
    }

    fn type_array<'t>(
        &mut self,
        types: impl IntoIterator<Item = &'t SigType>,
        scope: Enclosing,
    ) -> EvalResult<Option<EvalValue>> {
        let types: EvalResult<Vec<_>> = types
            .into_iter()
            .map(|t| self.type_value(t, scope))
            .collect();
        jdk::new_array(self, TYPES, ArrData::L(types?))
    }

    /// `getTypeParameters()` of the declaration `scope` with type parameters `params`.
    fn variable_array(
        &mut self,
        params: Vec<SigTypeParam>,
        scope: Enclosing,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(params.len() as u64)?;
        let vars: EvalResult<Vec<_>> = params
            .into_iter()
            .map(|t| self.generic_object(Form::Variable(t.name), scope))
            .collect();
        jdk::new_array(self, "[Ljava/lang/reflect/TypeVariable;", ArrData::L(vars?))
    }

    /// `Class.getGenericSuperclass()`.
    pub(super) fn generic_superclass(&mut self, class: &str) -> EvalResult<EvalValue> {
        let plain = self.superclass_of(class)?;
        if plain.is_null() {
            return Ok(plain);
        }
        match self.class_signature(class)? {
            Some((scope, sig)) => self.type_value(&SigType::Class(sig.superclass), scope),
            None => Ok(plain),
        }
    }

    /// `Class.getGenericInterfaces()`.
    pub(super) fn generic_interfaces(&mut self, class: &str) -> EvalResult<Option<EvalValue>> {
        if let Some((scope, sig)) = self.class_signature(class)? {
            let types: Vec<_> = sig.interfaces.into_iter().map(SigType::Class).collect();
            return self.type_array(&types, scope);
        }
        let list = self.interfaces_of(class)?;
        self.charge(list.len() as u64)?;
        jdk::new_array(self, TYPES, ArrData::L(list))
    }

    /// `Class.getTypeParameters()`.
    pub(super) fn class_type_parameters(&mut self, class: &str) -> EvalResult<Option<EvalValue>> {
        let (scope, params) = match self.class_signature(class)? {
            Some((scope, sig)) => (scope, sig.type_params),
            None => (Enclosing::None, Vec::new()),
        };
        self.variable_array(params, scope)
    }

    /// `Class.getDeclaringClass()`, or `getEnclosingClass()` which local and anonymous classes
    /// have too.
    pub(super) fn outer_class(&self, class: &str, declaring: bool) -> EvalResult<EvalValue> {
        let p = self.cx.program;
        let s = p.symbols();
        let Some(decl) = s.lookup_type(class).and_then(|ty| p.class_decl(ty)) else {
            if class.starts_with('L') && class.contains('$') {
                return refuse(Reason::Reflection, "outer class of an unknown class");
            }
            return Ok(EvalValue::Null);
        };
        let outer = match decl.enclosing {
            // An anonymous class has no name and is not declared by a class.
            Enclosing::Class(ty) if !declaring || decl.simple_name.is_some() => Some(ty),
            Enclosing::Method(m) if !declaring => s.get_method(m).map(|m| m.class),
            _ => None,
        };
        Ok(outer.map_or(EvalValue::Null, |ty| {
            EvalValue::Class(Rc::from(self.desc(ty)))
        }))
    }

    /// `Field.getGenericType()`.
    pub(super) fn field_generic_type(&mut self, f: &ReflectField) -> EvalResult<EvalValue> {
        let Some(decl) = f.id.and_then(|id| self.cx.program.field_decl(id)) else {
            return refuse(Reason::Reflection, "generic signature of an unknown field");
        };
        match decl.signature {
            Some(text) => {
                let t = self.parse_signature(&text, signature::parse_field)?;
                self.type_value(&t, Enclosing::Class(f.declaring))
            }
            None => Ok(EvalValue::Class(Rc::from(&*f.ty))),
        }
    }

    /// `getGenericReturnType`, `getGenericParameterTypes` or `getTypeParameters` of a method or
    /// constructor.
    pub(super) fn method_generic_types(
        &mut self,
        m: &ReflectMethod,
        which: &str,
    ) -> EvalResult<Option<EvalValue>> {
        let class_of = |desc: &str| EvalValue::Class(Rc::from(desc));
        let sig = self.method_signature(m)?;
        match (which, sig) {
            ("getGenericReturnType", None) => Ok(Some(class_of(m.ret()))),
            ("getGenericReturnType", Some((scope, sig))) => match sig.ret {
                Some(t) => self.type_value(&t, scope).map(Some),
                None => Ok(Some(class_of("V"))),
            },
            ("getGenericParameterTypes", None) => {
                let params: Vec<_> = m.params().into_iter().map(class_of).collect();
                self.charge(params.len() as u64)?;
                jdk::new_array(self, TYPES, ArrData::L(params))
            }
            ("getGenericParameterTypes", Some((scope, sig))) => self.type_array(&sig.params, scope),
            (_, None) => self.variable_array(Vec::new(), Enclosing::None),
            (_, Some((scope, sig))) => self.variable_array(sig.type_params, scope),
        }
    }

    /// The declaration of type variable `name` used in `scope`: the innermost class or method
    /// around it that has such a type parameter.
    fn resolve_variable(
        &mut self,
        name: &str,
        mut scope: Enclosing,
    ) -> EvalResult<(Enclosing, SigTypeParam)> {
        let p = self.cx.program;
        for _ in 0..MAX_SCOPES {
            self.charge(1)?;
            let (params, outer) = match scope {
                Enclosing::None => break,
                Enclosing::Class(ty) => {
                    let Some(decl) = p.class_decl(ty) else { break };
                    let params = match decl.signature {
                        Some(t) => {
                            self.parse_signature(&t, signature::parse_class)?
                                .type_params
                        }
                        None => Vec::new(),
                    };
                    (params, decl.enclosing)
                }
                Enclosing::Method(m) => {
                    let Some(sym) = p.symbols().get_method(m) else {
                        break;
                    };
                    let params = match p.method_decl(m).and_then(|d| d.signature) {
                        Some(t) => {
                            self.parse_signature(&t, signature::parse_method)?
                                .type_params
                        }
                        None => Vec::new(),
                    };
                    (params, Enclosing::Class(sym.class))
                }
            };
            if let Some(param) = params.into_iter().find(|t| &*t.name == name) {
                return Ok((scope, param));
            }
            scope = outer;
        }
        refuse(Reason::Reflection, "a type variable without a declaration")
    }

    /// The `Class`, `Method` or `Constructor` object of `scope`.
    fn declaration(&mut self, scope: Enclosing) -> EvalResult<Option<EvalValue>> {
        let p = self.cx.program;
        let s = p.symbols();
        let unknown = Refusal::new(Reason::Reflection, "a generic declaration");
        let id = match scope {
            Enclosing::None => return Err(unknown),
            Enclosing::Class(ty) => return Ok(Some(EvalValue::Class(Rc::from(self.desc(ty))))),
            Enclosing::Method(id) => id,
        };
        let sym = s.get_method(id).ok_or(unknown)?;
        let name = s.get_string(sym.name).ok_or(unknown)?;
        let m = ReflectMethod {
            declaring: sym.class,
            home: sym.class,
            name: name.into(),
            descriptor: s.proto_descriptor(sym.proto).into(),
            access: p.method_decl(id).ok_or(unknown)?.access,
            origin: if self.is_program_class(sym.class) {
                ReflectOrigin::Program
            } else {
                ReflectOrigin::Framework
            },
            id: Some(id),
        };
        self.handle(if name == "<init>" {
            MemberHandle::Constructor(m)
        } else {
            MemberHandle::Method(m)
        })
    }

    /// A member of generic type `g` besides those of `Object`.
    pub(crate) fn generic_type_member(
        &mut self,
        g: &GenericType,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if (name, desc) == ("getTypeName", "()Ljava/lang/String;") {
            return Some(self.alloc_str(&g.text()).map(Some));
        }
        let (_, getters) = g.getters();
        let bounds = matches!(g.form, Form::Variable(_))
            && (name, desc) == ("getBounds", "()[Ljava/lang/reflect/Type;");
        (bounds || getters.contains(&(name, desc))).then(|| self.generic_type_part(g, name))
    }

    /// What getter `name` of `g` returns.
    fn generic_type_part(&mut self, g: &GenericType, name: &str) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let scope = g.scope;
        match (&g.form, name) {
            (Form::Parameterized(c), "getRawType") => {
                self.signature_class(&descriptor(c)).map(Some)
            }
            (Form::Parameterized(c), "getOwnerType") => {
                let mut outer = c.clone();
                outer.parts.pop();
                if outer.parts.is_empty() {
                    return self.outer_class(&descriptor(c), true).map(Some);
                }
                self.type_value(&SigType::Class(outer), scope).map(Some)
            }
            (Form::Parameterized(c), _) => {
                let mut args = Vec::with_capacity(own_args(c).len());
                for a in own_args(c) {
                    args.push(match a {
                        SigTypeArg::Exact(t) => self.type_value(t, scope)?,
                        a => {
                            self.charge(a.to_string().len() as u64)?;
                            self.generic_object(Form::Wildcard(a.clone()), scope)?
                        }
                    });
                }
                jdk::new_array(self, TYPES, ArrData::L(args))
            }
            (Form::Array(t), _) => self.type_value(t, scope).map(Some),
            (Form::Wildcard(SigTypeArg::Super(t)), "getLowerBounds")
            | (Form::Wildcard(SigTypeArg::Extends(t)), "getUpperBounds") => {
                self.type_array([t], scope)
            }
            (Form::Wildcard(_), "getLowerBounds") => {
                jdk::new_array(self, TYPES, ArrData::L(Vec::new()))
            }
            (Form::Wildcard(_), _) => jdk::new_array(self, TYPES, ArrData::L(vec![object_class()])),
            (Form::Variable(var), "getName") => self.alloc_str(var).map(Some),
            (Form::Variable(var), "getBounds") => {
                let (scope, param) = self.resolve_variable(var, scope)?;
                let bounds = param.class_bound.iter().chain(&param.interface_bounds);
                if bounds.clone().next().is_none() {
                    return jdk::new_array(self, TYPES, ArrData::L(vec![object_class()]));
                }
                self.type_array(bounds, scope)
            }
            (Form::Variable(var), _) => {
                let (scope, _) = self.resolve_variable(var, scope)?;
                self.declaration(scope)
            }
        }
    }

    /// `equals` of a generic type: with any object of the same interface whose getters return
    /// equal values, an app's own included.
    pub(crate) fn generic_type_equals(
        &mut self,
        g: &GenericType,
        other: &EvalValue,
    ) -> EvalResult<bool> {
        self.charge(1)?;
        let theirs = match self.android_obj(other) {
            Some(AndroidObj::GenericType(o)) => Some(Rc::clone(o)),
            _ => None,
        };
        match (&g.form, theirs.as_deref()) {
            // `Method.equals` is not modelled.
            (
                Form::Variable(a),
                Some(GenericType {
                    form: Form::Variable(b),
                    scope,
                }),
            ) => {
                return Ok(a == b
                    && self.resolve_variable(a, g.scope)?.0
                        == self.resolve_variable(b, *scope)?.0);
            }
            (_, Some(o)) if o.class() != g.class() => return Ok(false),
            (_, Some(_)) => {}
            (_, None) => {
                if other.is_null() || matches!(other, EvalValue::Class(_)) {
                    return Ok(false);
                }
                if !self.instance_of(other, g.getters().0)? {
                    return Ok(false);
                }
            }
        }
        let class = self.heap.runtime_desc(other).unwrap_or_default();
        for (name, desc) in g.getters().1 {
            let mine = self.generic_type_part(g, name)?;
            let args = [other.clone()];
            let theirs = self.nested(|ev| ev.dispatch_member(&class, name, desc, false, &args))?;
            let missing = Refusal::new(Reason::Unmodelled, "a part of a generic type");
            let pair = [mine.ok_or(missing)?, theirs.ok_or(missing)?];
            let desc = "(Ljava/lang/Object;Ljava/lang/Object;)Z";
            let same = self.nested(|ev| {
                ev.dispatch_member("Ljava/util/Objects;", "deepEquals", desc, true, &pair)
            })?;
            if same != Some(EvalValue::I32(1)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `hashCode` of a generic type.
    pub(crate) fn generic_type_hash(&mut self, g: &GenericType) -> EvalResult<i32> {
        self.charge(1)?;
        let hash_of = |text: &str| jdk::java_hash(&text.encode_utf16().collect::<Vec<_>>());
        if let Form::Variable(name) = &g.form {
            let p = self.cx.program;
            let s = p.symbols();
            let of_declaration = match self.resolve_variable(name, g.scope)?.0 {
                Enclosing::Class(ty) => sandbox_class_identity_hash(self.desc(ty)),
                Enclosing::Method(m) => {
                    let sym = s
                        .get_method(m)
                        .ok_or(Refusal::new(Reason::Reflection, "a generic declaration"))?;
                    let class = hash_of(&binary_name(self.desc(sym.class)).unwrap_or_default());
                    // `Constructor.hashCode` is that of the class name alone.
                    match s.get_string(sym.name) {
                        Some("<init>") | None => class,
                        Some(name) => class ^ hash_of(name),
                    }
                }
                Enclosing::None => 0,
            };
            return Ok(hash_of(name).wrapping_mul(31).wrapping_add(of_declaration));
        }
        let mut hash = 0i32;
        for (name, _) in g.getters().1 {
            let part = self
                .generic_type_part(g, name)?
                .ok_or(Refusal::new(Reason::Unmodelled, "a part of a generic type"))?;
            // The hash of a list of one is 31 more than that of its element.
            let of_list = self.deep("deepHashCode", "I", part)?;
            let part = of_list.as_i32().unwrap_or(0).wrapping_sub(31);
            hash = hash.wrapping_mul(31).wrapping_add(part);
        }
        Ok(hash)
    }

    pub(crate) fn generic_type_text(&mut self, g: &GenericType) -> EvalResult<Rc<[u16]>> {
        let units: Vec<u16> = g.text().encode_utf16().collect();
        self.charge(1 + units.len() as u64)?;
        Ok(Rc::from(units))
    }
}
