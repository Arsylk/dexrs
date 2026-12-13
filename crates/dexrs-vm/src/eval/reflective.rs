//! Evaluating reflection (`docs/DEOBF.md` §8.1, the evaluation half): `Class.forName`, the
//! member lookups, `setAccessible`, `Method.invoke`, `Constructor.newInstance` and `Field.get*`
//! over the members [`crate::reflect`] resolves, and the plain queries of `Class`, `Method`,
//! `Constructor` and `Field` (names, declaring classes, parameter and return types).
//!
//! A lookup gives a handle ([`Obj::Member`]) holding the resolved member and whether
//! `setAccessible(true)` ran on it; an evaluation follows one path, so the flag the call reads
//! is the one that path set. Every check of §8.1 that fails refuses, never read as the
//! exception the original throws:
//!
//! 1. Unless `setAccessible(true)` ran on the handle, the member is accessible from the class
//!    of the method holding the call by §8.2 (2) ([`crate::reflect::accessible`]); that ART and
//!    Dalvik grant at least that is §3.6 P11, and while P11 is not confirmed (its fallback)
//!    the access rule refuses unless `setAccessible(true)` ran, and `setAccessible` refuses.
//! 2. For an instance member the receiver is proven non-null and an instance of the declaring
//!    class, and the body is chosen as §5.3 chooses it (virtual dispatch on the receiver); an
//!    opaque receiver refuses. A static member ignores the receiver and initialises its class
//!    as `invoke-static` does.
//! 3. The argument array is `null`, empty, or an array of the evaluation (§5.5 knows a local
//!    one), of the parameter count, each element converting to its parameter: a reference
//!    when it is an instance of the parameter type or `null`; a primitive from a box by
//!    unboxing and widening (§3.6 P17; on P17's fallback, only its own wrapper type), never
//!    from `null`.
//! 4. A throw of the target refuses, as every throw does.
//!
//! `Constructor.newInstance` applies (1) and (3), refuses an abstract class, and builds a
//! scratch object (§5.2) or a modelled framework object (§3.2) before running the constructor.
//! `Field.get*` applies (1) and (2) and reads a static as `static-get` does (§5.2), an
//! instance field only of a scratch object. `Field.set*` refuses. With
//! `fold-reflective-bridges` off nothing reflective is evaluated.

use std::collections::BTreeSet;
use std::rc::Rc;

use dexrs_model::{AccessFlags, InvokeKind, TypeId};

use super::{Evaluator, Missing};
use crate::jdk::{self, JdkMember};
use crate::reflect::{
    self, LookupScope, ReflectField, ReflectMethod, ReflectOrigin, ReflectRefusal,
};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::MissingEnvKind;
use crate::value::{ArrData, BoxKind, EvalValue, MemberHandle, Obj, is_reference};

/// The refusal of a resolution: the fuel, or why the lookup failed.
fn refusal(r: ReflectRefusal) -> Refusal {
    match r {
        ReflectRefusal::Budget => Refusal::budget(),
        other => Refusal::new(Reason::Reflection, other.name()),
    }
}

/// The binary name `Class.getName()` returns for descriptor `desc`: `java.lang.String`, `[I`,
/// `[Ljava.lang.String;`, `int`.
fn binary_name(desc: &str) -> Option<String> {
    Some(match desc {
        "Z" => "boolean".into(),
        "B" => "byte".into(),
        "C" => "char".into(),
        "S" => "short".into(),
        "I" => "int".into(),
        "J" => "long".into(),
        "F" => "float".into(),
        "D" => "double".into(),
        "V" => "void".into(),
        d if d.starts_with('[') => d.replace('/', "."),
        d => d.strip_prefix('L')?.strip_suffix(';')?.replace('/', "."),
    })
}

/// The bits of the box of a primitive evaluator value of type `desc` (§5.1's box form).
fn box_bits(v: &EvalValue, desc: &str) -> Option<(BoxKind, i64)> {
    let kind = BoxKind::of_prim(desc)?;
    let bits = match (v, kind) {
        (EvalValue::I32(x), BoxKind::Boolean) => i64::from(*x != 0),
        (EvalValue::I32(x), BoxKind::Char) => i64::from(*x as u16),
        (EvalValue::I32(x), BoxKind::Float) => i64::from(*x as u32),
        (EvalValue::I32(x), BoxKind::Byte | BoxKind::Short | BoxKind::Int) => i64::from(*x),
        (EvalValue::I64(x), BoxKind::Long | BoxKind::Double) => *x,
        _ => return None,
    };
    Some((kind, bits))
}

/// The value of a box of `kind` holding `bits` converted to primitive type `want` by
/// unboxing and widening (JLS §5.1.2), or with `exact` only by its own type; `None` when it
/// does not convert (`IllegalArgumentException` in the original).
#[allow(
    clippy::cast_precision_loss,
    reason = "JLS §5.1.2's widening to float and double rounds to nearest, as Rust's casts do"
)]
fn unbox_to(kind: BoxKind, bits: i64, want: &str, exact: bool) -> Option<EvalValue> {
    let from = kind.prim();
    if from == want {
        return Some(match kind {
            BoxKind::Long | BoxKind::Double => EvalValue::I64(bits),
            BoxKind::Float => EvalValue::I32(bits as u32 as i32),
            _ => EvalValue::I32(bits as i32),
        });
    }
    if exact {
        return None;
    }
    // The integral source value, or the float's.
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

/// Whether §3.6 row `id` holds from `min_sdk` on, as `platform::ROWS` records it (a row not
/// recorded is on its fallback).
fn row_holds(id: &str, min_sdk: u32) -> bool {
    crate::platform::ROWS
        .iter()
        .any(|r| r.id == id && r.confirmed && u32::from(r.from_api) <= min_sdk)
}

impl Evaluator<'_, '_> {
    /// Whether §3.6 row `id` holds for this run (or a test assumes it).
    fn platform(&self, id: &'static str) -> bool {
        !self.helper.denied.contains(&id)
            && (self.helper.assumed.contains(&id) || row_holds(id, self.cx.opts.min_sdk))
    }

    /// Assumes §3.6 row `id` does not hold (its fallback), for tests of the fallbacks.
    #[cfg(test)]
    pub(crate) fn deny_platform(&mut self, id: &'static str) {
        self.helper.denied.push(id);
    }

    /// Assumes §3.6 row `id` holds, for tests of the rules that rest on it.
    #[cfg(test)]
    pub(crate) fn assume_platform(&mut self, id: &'static str) {
        self.helper.assumed.push(id);
    }

    /// Runs a reflection row (`Home::Reflection`) over `args`, the receiver first.
    ///
    /// Each reflective call under way counts, with the methods on the evaluator's stack,
    /// against [`MAX_DEPTH`]: a `Method.invoke` whose target is `Method.invoke` (on a
    /// self-referential argument array) re-enters here without interpreting a body, and
    /// would otherwise recurse without bound.
    pub(crate) fn reflect_row(
        &mut self,
        row: &'static JdkMember,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if !self.cx.opts.fold_reflective_bridges {
            return refuse(Reason::Reflection, "fold-reflective-bridges is off");
        }
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "reflective call depth");
        }
        self.reflect_depth += 1;
        let out = self.reflect_inner(row, args);
        self.reflect_depth -= 1;
        out
    }

    /// The body of [`reflect_row`](Self::reflect_row), one reflective nesting level deep.
    fn reflect_inner(
        &mut self,
        row: &'static JdkMember,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        // One unit, and one per element of every string or array argument (§3.3).
        let units = args
            .iter()
            .map(|a| jdk::content_len(&self.heap, a) as u64)
            .fold(1u64, u64::saturating_add);
        self.charge(units)?;
        match (row.class, row.name) {
            ("Ljava/lang/Class;", "forName") if args.len() == 1 => self.for_name(args),
            ("Ljava/lang/Class;", "getMethod" | "getDeclaredMethod") => {
                let scope = scope_of(row.name);
                let class = Self::class_arg(args, 0)?;
                let name = self.name_arg(args, 1)?;
                let params = self.class_array(args.get(2))?;
                let params: Vec<&str> = params.iter().map(|p| &**p).collect();
                let p = self.cx.program;
                let m = reflect::find_method(p, &class, &name, &params, scope, &mut self.fuel)
                    .map_err(refusal)?;
                self.note_member_api(&m.name, &m.descriptor, m.home)?;
                self.handle(MemberHandle::Method(m))
            }
            ("Ljava/lang/Class;", "getConstructor" | "getDeclaredConstructor") => {
                let scope = scope_of(row.name);
                let class = Self::class_arg(args, 0)?;
                let params = self.class_array(args.get(1))?;
                let params: Vec<&str> = params.iter().map(|p| &**p).collect();
                let p = self.cx.program;
                let m = reflect::find_constructor(p, &class, &params, scope, &mut self.fuel)
                    .map_err(refusal)?;
                self.note_member_api(&m.name, &m.descriptor, m.home)?;
                self.handle(MemberHandle::Constructor(m))
            }
            ("Ljava/lang/Class;", "getField" | "getDeclaredField") => {
                let scope = scope_of(row.name);
                let class = Self::class_arg(args, 0)?;
                let name = self.name_arg(args, 1)?;
                let p = self.cx.program;
                let f = reflect::find_field(p, &class, &name, scope, &mut self.fuel)
                    .map_err(refusal)?;
                self.note_member_api(&f.name, &f.ty, f.home)?;
                self.handle(MemberHandle::Field(f))
            }
            ("Ljava/lang/Class;", "getName") => {
                let class = Self::class_arg(args, 0)?;
                let name =
                    binary_name(&class).ok_or(Refusal::new(Reason::Unmodelled, "class name"))?;
                let units: Vec<u16> = name.encode_utf16().collect();
                jdk::new_string(self, units)
            }
            ("Ljava/lang/Class;", "isArray") => {
                let class = Self::class_arg(args, 0)?;
                Ok(Some(EvalValue::I32(i32::from(class.starts_with('[')))))
            }
            ("Ljava/lang/Class;", "isPrimitive") => {
                let class = Self::class_arg(args, 0)?;
                Ok(Some(EvalValue::I32(i32::from(class.len() == 1))))
            }
            ("Ljava/lang/Class;", "isLocalClass" | "isAnonymousClass" | "isMemberClass") => {
                let class = Self::class_arg(args, 0)?;
                let ans = self.class_nesting_predicate(&class, row.name)?;
                Ok(Some(EvalValue::I32(i32::from(ans))))
            }
            ("Ljava/lang/Class;", "getComponentType") => {
                let class = Self::class_arg(args, 0)?;
                Ok(Some(match class.strip_prefix('[') {
                    Some(c) => EvalValue::Class(Rc::from(c)),
                    None => EvalValue::Null,
                }))
            }
            ("Ljava/lang/reflect/AccessibleObject;", "setAccessible") => self.set_accessible(args),
            ("Ljava/lang/reflect/AccessibleObject;", "isAccessible") => {
                let (_, accessible) = self.member_arg(args)?;
                Ok(Some(EvalValue::I32(i32::from(accessible))))
            }
            ("Ljava/lang/reflect/Method;", "invoke") => self.method_invoke(args),
            ("Ljava/lang/reflect/Constructor;", "newInstance") => self.new_instance_of(args),
            ("Ljava/lang/reflect/Field;", "get" | "getInt" | "getLong" | "getBoolean") => {
                self.field_get(row.name, args)
            }
            ("Ljava/lang/reflect/Field;", "set") => {
                refuse(Reason::Reflection, "Field.set (DEOBF §8.1)")
            }
            (_, "getName") => {
                let (h, _) = self.member_arg(args)?;
                let name = match &h {
                    MemberHandle::Method(m) => m.name.to_string(),
                    MemberHandle::Field(f) => f.name.to_string(),
                    MemberHandle::Constructor(c) => {
                        binary_name(self.desc(c.declaring)).unwrap_or_default()
                    }
                };
                let units: Vec<u16> = name.encode_utf16().collect();
                jdk::new_string(self, units)
            }
            (_, "getDeclaringClass") => {
                let (h, _) = self.member_arg(args)?;
                let ty = match &h {
                    MemberHandle::Method(m) | MemberHandle::Constructor(m) => m.declaring,
                    MemberHandle::Field(f) => f.declaring,
                };
                Ok(Some(EvalValue::Class(Rc::from(self.desc(ty)))))
            }
            (_, "getReturnType") => match self.member_arg(args)?.0 {
                MemberHandle::Method(m) => Ok(Some(EvalValue::Class(Rc::from(m.ret())))),
                _ => refuse(Reason::Unmodelled, "getReturnType"),
            },
            (_, "getType") => match self.member_arg(args)?.0 {
                MemberHandle::Field(f) => Ok(Some(EvalValue::Class(Rc::from(&*f.ty)))),
                _ => refuse(Reason::Unmodelled, "getType"),
            },
            (_, "getParameterTypes" | "getParameterCount") => {
                let (h, _) = self.member_arg(args)?;
                let (MemberHandle::Method(m) | MemberHandle::Constructor(m)) = &h else {
                    return refuse(Reason::Unmodelled, row.name);
                };
                let params: Vec<EvalValue> = m
                    .params()
                    .into_iter()
                    .map(|p| EvalValue::Class(Rc::from(p)))
                    .collect();
                if row.name == "getParameterCount" {
                    return Ok(Some(EvalValue::I32(params.len() as i32)));
                }
                jdk::new_array(self, "[Ljava/lang/Class;", ArrData::L(params))
            }
            (_, "getModifiers") if self.policy.is_sandbox() => {
                let (h, _) = self.member_arg(args)?;
                Ok(Some(EvalValue::I32(member_modifiers(&h))))
            }
            (_, "isVarArgs") => match self.member_arg(args)?.0 {
                MemberHandle::Method(m) => Ok(Some(EvalValue::I32(i32::from(
                    m.access.contains(AccessFlags::VARARGS),
                )))),
                _ => refuse(Reason::Unmodelled, "isVarArgs"),
            },
            _ => refuse(Reason::Reflection, row.name),
        }
    }

    /// Records the API level of the framework member `name` `desc` of class `home` (§3.1,
    /// §3.6 P16), whose lookup fails on an older release ([`Evaluator::note_api`]); a
    /// program member names none.
    fn note_member_api(&mut self, name: &str, desc: &str, home: TypeId) -> EvalResult<()> {
        if self.is_program_class(home) {
            return Ok(());
        }
        let class = self.desc(home);
        let api = jdk::lookup(class, name, desc)
            .map(|r| r.api)
            .or_else(|| (name == "<init>").then(|| jdk::class_api(class)).flatten());
        self.note_api(api, Missing::Lookup)
    }

    /// A new handle object.
    fn handle(&mut self, handle: MemberHandle) -> EvalResult<Option<EvalValue>> {
        let id = self.heap.alloc(Obj::Member {
            handle,
            accessible: false,
        })?;
        Ok(Some(EvalValue::Ref(id)))
    }

    /// Evaluates `Class.isLocalClass`, `isAnonymousClass`, or `isMemberClass` for descriptor
    /// `class` when its nesting kind is known exactly from the primitive/array rule, from the
    /// program/framework declaration, or from a known top-level JDK class in [`jdk::CLASSES`].
    fn class_nesting_predicate(&self, class: &str, name: &str) -> EvalResult<bool> {
        // Primitives and arrays are never local, anonymous, or member classes.
        if class.len() == 1 || class.starts_with('[') {
            return Ok(false);
        }
        let p = self.cx.program;
        if let Some(ty) = p.symbols().lookup_type(class) {
            if let Some(decl) = p.class_decl(ty) {
                let is_framework = p.class(ty).is_none();
                if !decl.nested && matches!(decl.enclosing, dexrs_model::Enclosing::None) {
                    return Ok(false);
                }
                if decl.nested && decl.simple_name.is_none() {
                    return Ok(name == "isAnonymousClass");
                }
                if decl.nested
                    && matches!(decl.enclosing, dexrs_model::Enclosing::Method(_))
                    && decl.simple_name.is_some()
                {
                    return Ok(name == "isLocalClass");
                }
                if let dexrs_model::Enclosing::Class(outer) = decl.enclosing {
                    if decl.nested && decl.simple_name.is_some() {
                        // In classfiles (framework classset), InnerClasses.outer is only present
                        // for member classes (JVMS §4.7.6); in DEX, EnclosingClass may also mark a
                        // class declared inside an initializer, so require MemberClasses
                        // confirmation.
                        let confirmed_member = is_framework
                            || p.class_decl(outer)
                                .is_some_and(|o| o.member_classes.contains(&ty));
                        if confirmed_member {
                            return Ok(name == "isMemberClass");
                        }
                    }
                }
                return refuse(Reason::Reflection, "ambiguous class nesting");
            }
        }
        // Without a framework class set loaded, known top-level classes in `jdk::CLASSES`
        // (no `$` nesting separator) are top-level JDK/Android classes.
        if jdk::class_api(class).is_some() && !class.contains('$') {
            return Ok(false);
        }
        refuse(Reason::Reflection, "unknown class nesting")
    }

    /// `Class.forName(name)` with a constant name: the class it denotes; a program class's
    /// initialisation is among the path's effects, as for `invoke-static` (§7.1 (c)).
    fn for_name(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        let name = self.name_arg(args, 0)?;
        let p = self.cx.program;
        let c = reflect::class_for_name(p, &name).map_err(refusal)?;
        match (c.kind, c.ty) {
            (reflect::ReflectClassKind::Program, Some(ty)) => {
                self.note_init(ty);
            }
            (reflect::ReflectClassKind::Framework, Some(ty)) => {
                self.note_init(ty);
                let api = jdk::class_api(&c.desc);
                self.note_api(api, Missing::Lookup)?;
            }
            _ => {}
        }
        Ok(Some(EvalValue::Class(Rc::from(&*c.desc))))
    }

    /// Argument `i` as a `Class` value's descriptor; `null` throws in the original.
    fn class_arg(args: &[EvalValue], i: usize) -> EvalResult<Rc<str>> {
        match args.get(i) {
            Some(EvalValue::Class(c)) => Ok(Rc::clone(c)),
            Some(v) if v.is_null() => refuse(Reason::Throws, "null Class"),
            Some(EvalValue::Opaque(_)) => refuse(Reason::Opaque, "opaque Class"),
            _ => refuse(Reason::Unmodelled, "not a Class"),
        }
    }

    /// Argument `i` as a non-null string's code units.
    fn name_arg(&self, args: &[EvalValue], i: usize) -> EvalResult<Rc<[u16]>> {
        let v = args
            .get(i)
            .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
        self.heap
            .str_of(v)?
            .ok_or(Refusal::new(Reason::Throws, "null name"))
    }

    /// A `Class[]` argument as parameter descriptors: `null` or empty for no parameters.
    fn class_array(&self, v: Option<&EvalValue>) -> EvalResult<Vec<Rc<str>>> {
        let Some(v) = v else {
            return refuse(Reason::Unmodelled, "argument count");
        };
        let Some(a) = self.heap.array_of(v)? else {
            return Ok(Vec::new());
        };
        let ArrData::L(items) = &a.data else {
            return refuse(Reason::Unmodelled, "not a Class[]");
        };
        items
            .iter()
            .map(|e| match e {
                EvalValue::Class(c) => Ok(Rc::clone(c)),
                EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque parameter type"),
                e if e.is_null() => refuse(Reason::Reflection, "null parameter type"),
                _ => refuse(Reason::Unmodelled, "not a Class"),
            })
            .collect()
    }

    /// The receiver of a handle member: the handle and its access flag.
    fn member_arg(&self, args: &[EvalValue]) -> EvalResult<(MemberHandle, bool)> {
        match args.first() {
            Some(EvalValue::Ref(id)) => match self.heap.get(*id) {
                Some(Obj::Member { handle, accessible }) => Ok((handle.clone(), *accessible)),
                _ => refuse(Reason::Unmodelled, "not a reflective handle"),
            },
            Some(v) if v.is_null() => refuse(Reason::Throws, "null handle"),
            Some(EvalValue::Opaque(_)) => refuse(Reason::Opaque, "opaque handle"),
            _ => refuse(Reason::Unmodelled, "not a reflective handle"),
        }
    }

    /// `setAccessible(flag)` on a handle: recorded on it (§8.1), when §3.6 P11 confirms that
    /// it succeeds on a program member, or, on a framework member, when P19 confirms that it
    /// succeeds there and has no other effect (every member but a constructor of `Class`,
    /// `Method` or `Field`); otherwise it refuses.
    fn set_accessible(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        let (handle, _) = self.member_arg(args)?;
        let flag = match args.get(1) {
            Some(EvalValue::I32(b)) => *b != 0,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "opaque flag"),
            _ => return refuse(Reason::Unmodelled, "setAccessible argument"),
        };
        if !self.platform("P11") {
            return refuse(
                Reason::Platform,
                "setAccessible (DEOBF §3.6 P11 on its fallback)",
            );
        }
        let program = match &handle {
            MemberHandle::Method(m) | MemberHandle::Constructor(m) => {
                m.origin == reflect::ReflectOrigin::Program
            }
            MemberHandle::Field(f) => f.origin == reflect::ReflectOrigin::Program,
        };
        if !program && flag && !self.framework_accessible(&handle) {
            return refuse(Reason::Reflection, "setAccessible on a framework member");
        }
        if let Some(EvalValue::Ref(id)) = args.first() {
            if let Some(Obj::Member { accessible, .. }) = self.heap.get_mut(*id) {
                *accessible = flag;
            }
        }
        Ok(None)
    }

    /// Whether `setAccessible(true)` succeeds on framework member `handle` with no effect but
    /// the handle's flag, on every release from `min-sdk` on (§3.6 P19): any member but a
    /// constructor of `Class`, `Method` or `Field`.
    fn framework_accessible(&self, handle: &MemberHandle) -> bool {
        if !self.platform("P19") {
            return false;
        }
        match handle {
            MemberHandle::Constructor(c) => !matches!(
                self.desc(c.declaring),
                "Ljava/lang/Class;" | "Ljava/lang/reflect/Method;" | "Ljava/lang/reflect/Field;"
            ),
            MemberHandle::Method(_) | MemberHandle::Field(_) => true,
        }
    }

    /// The class of the method whose code holds the reflective call.
    fn referring_class(&self) -> EvalResult<TypeId> {
        self.stack
            .last()
            .and_then(|&m| self.cx.program.symbols().get_method(m))
            .map(|s| s.class)
            .ok_or(Refusal::new(Reason::Unmodelled, "calling method"))
    }

    /// The program class of a scratch receiver, for the protected-access rule.
    fn receiver_type(&self, v: &EvalValue) -> Option<TypeId> {
        match v {
            EvalValue::Ref(id) => match self.heap.get(*id) {
                Some(Obj::Scratch(s)) => self.cx.program.symbols().lookup_type(&s.class),
                _ => None,
            },
            _ => None,
        }
    }

    /// Check (1) of §8.1.
    fn check_access(
        &self,
        accessible: bool,
        declaring: TypeId,
        home: TypeId,
        access: AccessFlags,
        receiver: Option<TypeId>,
    ) -> EvalResult<()> {
        if accessible {
            return Ok(());
        }
        if !self.platform("P11") {
            return refuse(
                Reason::Platform,
                "reflective access without setAccessible (DEOBF §3.6 P11 on its fallback)",
            );
        }
        let referring = self.referring_class()?;
        if reflect::accessible(
            self.cx.program,
            declaring,
            home,
            access,
            referring,
            receiver,
        ) {
            Ok(())
        } else {
            refuse(Reason::Throws, "IllegalAccessException")
        }
    }

    /// Check (2) of §8.1 for an instance member of `declaring`: the receiver.
    fn check_receiver(&mut self, recv: &EvalValue, declaring: TypeId) -> EvalResult<()> {
        match recv {
            r if r.is_null() => refuse(Reason::Throws, "NullPointerException: null receiver"),
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque reflective receiver"),
            r => {
                let desc = self.desc(declaring);
                if self.instance_of(r, desc)? {
                    Ok(())
                } else {
                    refuse(Reason::Throws, "IllegalArgumentException: wrong receiver")
                }
            }
        }
    }

    /// Check (3) of §8.1: the elements of the argument array converted to `params`.
    fn convert_args(&self, array: &EvalValue, params: &[&str]) -> EvalResult<Vec<EvalValue>> {
        let items: Vec<EvalValue> = match self.heap.array_of(array)? {
            None => Vec::new(),
            Some(a) => match &a.data {
                ArrData::L(items) => items.clone(),
                _ => return refuse(Reason::Throws, "IllegalArgumentException: not an Object[]"),
            },
        };
        if items.len() != params.len() {
            return refuse(Reason::Throws, "IllegalArgumentException: argument count");
        }
        let exact = !self.platform("P17");
        let mut out = Vec::with_capacity(items.len());
        for (e, p) in items.iter().zip(params) {
            if is_reference(p) {
                match e {
                    e if e.is_null() => out.push(EvalValue::Null),
                    // An opaque value may be passed to a callee (§5.1) where the parameter's
                    // type is `Object` or a supertype of an enforced static type it stands for
                    // (`opaque_fits`): `Method.invoke`'s check passes it whatever it is (`null`
                    // or an instance of that type).
                    EvalValue::Opaque(_) if self.fits(e, p)? => out.push(e.clone()),
                    EvalValue::Opaque(_) => return refuse(Reason::Opaque, "opaque argument"),
                    e if self.instance_of(e, p)? => out.push(e.clone()),
                    _ => return refuse(Reason::Throws, "IllegalArgumentException: argument type"),
                }
                continue;
            }
            let (kind, bits) = match e {
                e if e.is_null() => {
                    return refuse(Reason::Throws, "IllegalArgumentException: null primitive");
                }
                EvalValue::Ref(id) => match self.heap.get(*id) {
                    Some(Obj::Boxed(k, b)) => (*k, *b),
                    _ => {
                        return refuse(Reason::Throws, "IllegalArgumentException: argument type");
                    }
                },
                EvalValue::Opaque(_) => return refuse(Reason::Opaque, "opaque argument"),
                _ => return refuse(Reason::Unmodelled, "argument"),
            };
            match unbox_to(kind, bits, p, exact) {
                Some(v) => out.push(v),
                None if exact => {
                    return refuse(
                        Reason::Platform,
                        "a widening argument conversion (DEOBF §3.6 P17 on its fallback)",
                    );
                }
                None => return refuse(Reason::Throws, "IllegalArgumentException: conversion"),
            }
        }
        Ok(out)
    }

    /// The invoke kind of a call of `m`: from its declaration.
    fn kind_of(&self, m: &ReflectMethod) -> InvokeKind {
        if m.is_static() {
            InvokeKind::Static
        } else if m.access.is_private() || m.is_constructor() {
            InvokeKind::Direct
        } else if self
            .cx
            .program
            .class_decl(m.declaring)
            .is_some_and(|d| d.class_access.is_interface())
        {
            InvokeKind::Interface
        } else {
            InvokeKind::Virtual
        }
    }

    /// Calls resolved method `m` with `kind` over `args` (the receiver first): its program
    /// definition, or the framework member's row.
    fn call_member(
        &mut self,
        m: &ReflectMethod,
        kind: InvokeKind,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        if let Some(id) = m.id {
            return self.invoke_inner(kind, id, args);
        }
        // A framework member the program does not reference: its row, dispatched on the
        // receiver's class for an instance member.
        let class = self.desc(m.home);
        let row = match args.first().filter(|_| kind != InvokeKind::Static) {
            Some(recv) => {
                let runtime = self
                    .heap
                    .runtime_desc(recv)
                    .ok_or(Refusal::new(Reason::Unmodelled, "receiver class"))?;
                jdk::lookup_dispatched(
                    class,
                    &runtime,
                    &m.name,
                    &m.descriptor,
                    self.cx.opts.min_sdk,
                )
            }
            None => jdk::lookup(class, &m.name, &m.descriptor),
        };
        // The lookup that returned the handle recorded what the member's absence throws.
        let Some(row) = row else {
            self.note_api(None, Missing::Nothing)?;
            self.record_missing_env(
                MissingEnvKind::Method,
                class,
                &m.name,
                &m.descriptor,
                "unmodelled framework method",
            );
            return refuse(Reason::Unmodelled, "framework member");
        };
        self.note_api(Some(row.api), Missing::Nothing)?;
        if kind == InvokeKind::Static {
            self.note_init(m.declaring);
        }
        let out = self.run_jdk_row(row, args);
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

    /// Wraps a pending callee exception in `java.lang.reflect.InvocationTargetException`
    /// as `Method.invoke` and `Constructor.newInstance` do on ART and the JVM.
    fn wrap_invocation_target_exception(&mut self, r: Refusal) -> Refusal {
        if r.reason == Reason::Throws {
            if let Some(inner) = self.pending_exception.take() {
                let stack = self.capture_stack();
                return match self.heap.alloc(Obj::Exception {
                    class: Box::from("Ljava/lang/reflect/InvocationTargetException;"),
                    message: None,
                    message_known: false,
                    cause: Some(inner),
                    stack,
                }) {
                    Ok(ite) => {
                        self.pending_exception = Some(ite);
                        Refusal::new(Reason::Throws, "InvocationTargetException")
                    }
                    Err(size_err) => size_err,
                };
            }
        }
        r
    }

    /// `Method.invoke(receiver, args)` (§8.1 (1) to (4)).
    fn method_invoke(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        let (handle, accessible) = self.member_arg(args)?;
        let MemberHandle::Method(m) = handle else {
            return refuse(Reason::Unmodelled, "invoke on another handle");
        };
        let recv = args
            .get(1)
            .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
        let array = args
            .get(2)
            .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
        let receiver = if m.is_static() {
            None
        } else {
            self.receiver_type(recv)
        };
        self.check_access(accessible, m.declaring, m.home, m.access, receiver)?;
        let mut call = Vec::new();
        if !m.is_static() {
            self.check_receiver(recv, m.declaring)?;
            // `Method.invoke` initialises the declaring class of an instance target too
            // (ART's `InvokeMethod` runs `EnsureInitialized` before it checks the receiver,
            // §8.2 (3), decision D2 of plugin run P4c): a class initialisation the evaluated
            // path starts, which §7.1 (b) judges at the removed call's site. A static
            // target's is recorded where the call is made (`call_member`, the interpreter).
            self.note_init(m.declaring);
            call.push(recv.clone());
        }
        let params = m.params();
        call.extend(self.convert_args(array, &params)?);
        let kind = self.kind_of(&m);
        let out = self
            .call_member(&m, kind, &call)
            .map_err(|r| self.wrap_invocation_target_exception(r))?;
        let ret = m.ret();
        match out {
            None => Ok(Some(EvalValue::Null)),
            Some(v) if ret.len() == 1 => {
                let (k, bits) =
                    box_bits(&v, ret).ok_or(Refusal::new(Reason::Unmodelled, "result kind"))?;
                Ok(Some(EvalValue::Ref(self.heap.alloc(Obj::Boxed(k, bits))?)))
            }
            Some(v) => Ok(Some(v)),
        }
    }

    /// `Constructor.newInstance(args)` (§8.1: checks (1) and (3), an abstract class refused).
    fn new_instance_of(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        let (handle, accessible) = self.member_arg(args)?;
        let MemberHandle::Constructor(c) = handle else {
            return refuse(Reason::Unmodelled, "newInstance on another handle");
        };
        let array = args
            .get(1)
            .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
        self.check_access(accessible, c.declaring, c.home, c.access, None)?;
        let abstract_class = self
            .cx
            .program
            .class_decl(c.declaring)
            .is_some_and(|d| d.class_access.is_abstract() || d.class_access.is_interface());
        if abstract_class {
            return refuse(Reason::Throws, "InstantiationException: abstract class");
        }
        let params = c.params();
        let rest = self.convert_args(array, &params)?;
        let obj = self.new_instance(c.declaring)?;
        let mut call = vec![obj.clone()];
        call.extend(rest);
        self.call_member(&c, InvokeKind::Direct, &call)
            .map_err(|r| self.wrap_invocation_target_exception(r))?;
        Ok(Some(obj))
    }

    /// `Field.get`, `getInt`, `getLong`, `getBoolean` (§8.1: checks (1) and (2)).
    fn field_get(&mut self, which: &str, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        let (handle, accessible) = self.member_arg(args)?;
        let MemberHandle::Field(f) = handle else {
            return refuse(Reason::Unmodelled, "get on another handle");
        };
        let recv = args
            .get(1)
            .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
        let receiver = if f.is_static() {
            None
        } else {
            self.receiver_type(recv)
        };
        self.check_access(accessible, f.declaring, f.home, f.access, receiver)?;
        let Some(id) = f.id else {
            let kind = if f.is_static() {
                MissingEnvKind::StaticField
            } else {
                MissingEnvKind::InstanceField
            };
            let class = self.desc(f.declaring).to_owned();
            self.record_missing_env(
                kind,
                &class,
                &f.name,
                &f.ty,
                "field outside the program's references",
            );
            return refuse(Reason::Unmodelled, "field outside the program's references");
        };
        let v = if f.is_static() {
            let site = *self
                .stack
                .last()
                .ok_or(Refusal::new(Reason::Unmodelled, "calling method"))?;
            self.static_get(site, id)?
        } else {
            self.check_receiver(recv, f.declaring)?;
            self.instance_get(recv, id, &f.ty)?
        };
        let ty: &str = &f.ty;
        // The getters widen as the JDK specifies; `get` boxes a primitive.
        let widened = match (which, ty) {
            ("get", t) if t.len() == 1 => {
                let (k, bits) =
                    box_bits(&v, t).ok_or(Refusal::new(Reason::Unmodelled, "field value"))?;
                return Ok(Some(EvalValue::Ref(self.heap.alloc(Obj::Boxed(k, bits))?)));
            }
            ("get", _) => return Ok(Some(v)),
            ("getInt", "B" | "S" | "C" | "I") | ("getBoolean", "Z") | ("getLong", "J") => v,
            ("getLong", "B" | "S" | "C" | "I") => match v {
                EvalValue::I32(x) => EvalValue::I64(i64::from(x)),
                _ => return refuse(Reason::Unmodelled, "field value"),
            },
            _ => return refuse(Reason::Throws, "IllegalArgumentException: field type"),
        };
        Ok(Some(widened))
    }

    /// Read-only program reflection on `java.lang.Class` in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox):
    /// `getDeclaredMethods`, `getMethods`, `getDeclaredFields`, `getFields`.
    ///
    /// Returns `None` when not in sandbox mode, when the signature does not match, or when
    /// the receiver names a non-program framework class (allowing fallback to `JdkSession` or
    /// standard refusal).
    pub(crate) fn try_sandbox_class_reflection(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.policy.is_sandbox() {
            return None;
        }
        let is_methods = match (name, desc) {
            ("getDeclaredMethods" | "getMethods", "()[Ljava/lang/reflect/Method;") => true,
            ("getDeclaredFields" | "getFields", "()[Ljava/lang/reflect/Field;") => false,
            _ => return None,
        };
        let class_desc = match Self::class_arg(args, 0) {
            Ok(c) => c,
            Err(r) => return Some(Err(r)),
        };
        let ty = self.cx.program.symbols().lookup_type(&class_desc)?;
        if !self.is_program_class(ty) || self.cx.program.class(ty).is_none() {
            return None;
        }
        if self.depth() > self.policy.max_depth {
            return Some(refuse(Reason::Depth, "reflective call depth"));
        }
        let public_only = !name.starts_with("getDeclared");
        self.reflect_depth += 1;
        let out = if is_methods {
            self.sandbox_class_methods(ty, public_only)
        } else {
            self.sandbox_class_fields(ty, public_only)
        };
        self.reflect_depth -= 1;
        Some(out)
    }

    /// Read-only member metadata queries on `java.lang.reflect.Field` / `Method` / `Constructor`
    /// in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox) for members not listed in the pure-fold
    /// JDK table (`Field.getDeclaringClass`, `Field.getModifiers`, `Method.getModifiers`,
    /// `Constructor.getModifiers`).
    pub(crate) fn try_sandbox_member_reflection(
        &mut self,
        runtime: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.policy.is_sandbox() {
            return None;
        }
        match (runtime, name, desc) {
            ("Ljava/lang/reflect/Field;", "getDeclaringClass", "()Ljava/lang/Class;") => {
                Some((|| {
                    self.charge(1)?;
                    let (h, _) = self.member_arg(args)?;
                    let MemberHandle::Field(f) = h else {
                        return refuse(Reason::Unmodelled, "getDeclaringClass");
                    };
                    Ok(Some(EvalValue::Class(Rc::from(self.desc(f.declaring)))))
                })())
            }
            (
                "Ljava/lang/reflect/Field;"
                | "Ljava/lang/reflect/Method;"
                | "Ljava/lang/reflect/Constructor;",
                "getModifiers",
                "()I",
            ) => Some((|| {
                self.charge(1)?;
                let (h, _) = self.member_arg(args)?;
                Ok(Some(EvalValue::I32(member_modifiers(&h))))
            })()),
            _ => None,
        }
    }

    /// Collects program classes to inspect for `getDeclared*` (just `[ty]`) or `get*`
    /// (`ty`, its program superclass chain, and any implemented program interfaces, bounded by
    /// `MAX_SUPERCLASS_DEPTH`).
    fn collect_program_hierarchy(
        &mut self,
        ty: TypeId,
        include_supers: bool,
    ) -> EvalResult<Vec<TypeId>> {
        if !include_supers {
            self.charge(1)?;
            return Ok(vec![ty]);
        }
        let max_classes = crate::sandbox::MAX_SUPERCLASS_DEPTH;
        let mut ordered = Vec::new();
        let mut seen = BTreeSet::new();
        let mut pending_ifaces: Vec<TypeId> = Vec::new();
        let p = self.cx.program;
        for c in std::iter::once(ty).chain(p.superclass_chain(ty)) {
            if ordered.len() >= max_classes || !self.is_program_class(c) || !seen.insert(c) {
                break;
            }
            self.charge(1)?;
            ordered.push(c);
            if let Some(cd) = p.class(c) {
                pending_ifaces.extend(cd.interfaces.iter().copied());
            }
        }
        let mut idx = 0;
        while idx < pending_ifaces.len() && ordered.len() < max_classes {
            let Some(&iface) = pending_ifaces.get(idx) else {
                break;
            };
            idx += 1;
            if !self.is_program_class(iface) || !seen.insert(iface) {
                continue;
            }
            self.charge(1)?;
            ordered.push(iface);
            if let Some(cd) = p.class(iface) {
                pending_ifaces.extend(cd.interfaces.iter().copied());
            }
        }
        Ok(ordered)
    }

    fn sandbox_class_methods(
        &mut self,
        ty: TypeId,
        public_only: bool,
    ) -> EvalResult<Option<EvalValue>> {
        let classes = self.collect_program_hierarchy(ty, public_only)?;
        let p = self.cx.program;
        let s = p.symbols();
        let mut seen_sigs: BTreeSet<(Box<str>, Box<str>)> = BTreeSet::new();
        let mut methods: Vec<ReflectMethod> = Vec::new();
        for c in classes {
            let Some(cd) = p.class(c) else {
                continue;
            };
            let home = if cd.access.is_public() { cd.ty } else { ty };
            for md in &cd.methods {
                self.charge(1)?;
                if public_only && !md.access.is_public() {
                    continue;
                }
                if public_only && c != ty && cd.is_interface() && md.access.is_static() {
                    continue;
                }
                let Some(sym) = s.get_method(md.id) else {
                    continue;
                };
                let Some(name) = s.get_string(sym.name) else {
                    continue;
                };
                if name == "<init>" || name == "<clinit>" {
                    continue;
                }
                let desc = s.proto_descriptor(sym.proto);
                let name_box: Box<str> = Box::from(name);
                let desc_box: Box<str> = Box::from(desc);
                if public_only && !seen_sigs.insert((name_box.clone(), desc_box.clone())) {
                    continue;
                }
                methods.push(ReflectMethod {
                    declaring: cd.ty,
                    home,
                    name: name_box,
                    descriptor: desc_box,
                    access: md.access,
                    origin: ReflectOrigin::Program,
                    id: Some(md.id),
                });
            }
        }
        let mut handles = Vec::with_capacity(methods.len());
        for m in methods {
            let id = self.heap.alloc(Obj::Member {
                handle: MemberHandle::Method(m),
                accessible: false,
            })?;
            handles.push(EvalValue::Ref(id));
        }
        jdk::new_array(self, "[Ljava/lang/reflect/Method;", ArrData::L(handles))
    }

    fn sandbox_class_fields(
        &mut self,
        ty: TypeId,
        public_only: bool,
    ) -> EvalResult<Option<EvalValue>> {
        let classes = self.collect_program_hierarchy(ty, public_only)?;
        let p = self.cx.program;
        let s = p.symbols();
        let mut seen_fields: BTreeSet<(TypeId, Box<str>)> = BTreeSet::new();
        let mut fields: Vec<ReflectField> = Vec::new();
        for c in classes {
            let Some(cd) = p.class(c) else {
                continue;
            };
            let home = if cd.access.is_public() { cd.ty } else { ty };
            for fd in &cd.fields {
                self.charge(1)?;
                if public_only && !fd.access.is_public() {
                    continue;
                }
                let Some(fs) = s.get_field(fd.id) else {
                    continue;
                };
                let Some(name) = s.get_string(fs.name) else {
                    continue;
                };
                let field_ty = s.type_desc(fs.ty);
                let name_box: Box<str> = Box::from(name);
                if public_only && !seen_fields.insert((cd.ty, name_box.clone())) {
                    continue;
                }
                fields.push(ReflectField {
                    declaring: cd.ty,
                    home,
                    name: name_box,
                    ty: Box::from(field_ty),
                    access: fd.access,
                    origin: ReflectOrigin::Program,
                    id: Some(fd.id),
                });
            }
        }
        let mut handles = Vec::with_capacity(fields.len());
        for f in fields {
            let id = self.heap.alloc(Obj::Member {
                handle: MemberHandle::Field(f),
                accessible: false,
            })?;
            handles.push(EvalValue::Ref(id));
        }
        jdk::new_array(self, "[Ljava/lang/reflect/Field;", ArrData::L(handles))
    }
}

/// Converts DEX `AccessFlags` of a reflective handle to `java.lang.reflect.Modifier` bits.
fn member_modifiers(handle: &MemberHandle) -> i32 {
    match handle {
        MemberHandle::Method(m) | MemberHandle::Constructor(m) => {
            let mut bits = m.access.0 & 0xFFFF;
            if m.access.contains(AccessFlags::DECLARED_SYNCHRONIZED) {
                bits |= AccessFlags::SYNCHRONIZED.0;
            }
            bits as i32
        }
        MemberHandle::Field(f) => (f.access.0 & 0xFFFF) as i32,
    }
}

/// The lookup scope of `getX` (public) or `getDeclaredX` (declared).
fn scope_of(name: &str) -> LookupScope {
    if name.starts_with("getDeclared") {
        LookupScope::Declared
    } else {
        LookupScope::Public
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_names_of_descriptors() {
        assert_eq!(
            binary_name("Ljava/lang/String;").unwrap(),
            "java.lang.String"
        );
        assert_eq!(binary_name("La/B$C;").unwrap(), "a.B$C");
        assert_eq!(binary_name("[I").unwrap(), "[I");
        assert_eq!(
            binary_name("[[Ljava/lang/String;").unwrap(),
            "[[Ljava.lang.String;"
        );
        assert_eq!(binary_name("I").unwrap(), "int");
        assert_eq!(binary_name("X"), None);
    }

    #[test]
    #[allow(clippy::cast_precision_loss, reason = "the expected rounding")]
    fn unboxing_and_widening() {
        // Own type always converts.
        assert_eq!(
            unbox_to(BoxKind::Int, 7, "I", true),
            Some(EvalValue::I32(7))
        );
        // Widening only without `exact` (P17).
        assert_eq!(unbox_to(BoxKind::Int, 7, "J", true), None);
        assert_eq!(
            unbox_to(BoxKind::Int, -7, "J", false),
            Some(EvalValue::I64(-7))
        );
        assert_eq!(
            unbox_to(BoxKind::Byte, -1, "D", false),
            Some(EvalValue::I64((-1.0f64).to_bits() as i64))
        );
        assert_eq!(
            unbox_to(BoxKind::Float, i64::from(1.5f32.to_bits()), "D", false),
            Some(EvalValue::I64(1.5f64.to_bits() as i64))
        );
        assert_eq!(
            unbox_to(BoxKind::Long, 1 << 40, "F", false),
            Some(EvalValue::I32(((1i64 << 40) as f32).to_bits() as i32))
        );
        // Narrowing and boolean never convert.
        assert_eq!(unbox_to(BoxKind::Long, 1, "I", false), None);
        assert_eq!(unbox_to(BoxKind::Boolean, 1, "I", false), None);
        assert_eq!(unbox_to(BoxKind::Char, 65, "S", false), None);
        assert_eq!(
            unbox_to(BoxKind::Char, 65, "I", false),
            Some(EvalValue::I32(65))
        );
    }

    #[test]
    fn boxes_of_primitives() {
        assert_eq!(
            box_bits(&EvalValue::I32(1), "Z"),
            Some((BoxKind::Boolean, 1))
        );
        assert_eq!(
            box_bits(&EvalValue::I32(-1), "C"),
            Some((BoxKind::Char, 0xffff))
        );
        assert_eq!(
            box_bits(&EvalValue::I32(-1), "B"),
            Some((BoxKind::Byte, -1))
        );
        assert_eq!(
            box_bits(&EvalValue::I32(-1), "F"),
            Some((BoxKind::Float, 0xffff_ffff))
        );
        assert_eq!(box_bits(&EvalValue::I64(5), "J"), Some((BoxKind::Long, 5)));
        assert_eq!(box_bits(&EvalValue::I64(5), "I"), None);
        assert!(!row_holds("P999", 37));
    }
}
