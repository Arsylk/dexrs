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
use crate::android_sandbox::AndroidObj;
use crate::jdk::{self, Host, JdkMember};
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
pub(crate) fn binary_name(desc: &str) -> Option<String> {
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
pub(super) fn unbox_to(kind: BoxKind, bits: i64, want: &str, exact: bool) -> Option<EvalValue> {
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
                match reflect::find_method(p, &class, &name, &params, scope, &mut self.fuel) {
                    Ok(m) => {
                        self.note_member_api(&m.name, &m.descriptor, m.home)?;
                        self.handle(MemberHandle::Method(m))
                    }
                    Err(e) if self.is_sandbox() && !self.is_program_desc(&class) => {
                        let name_str = String::from_utf16_lossy(&name);
                        if let Some((desc, is_static)) =
                            self.resolve_sandbox_framework_method_sig(&class, &name_str, &params)
                        {
                            return self
                                .alloc_android_obj(
                                    "Ljava/lang/reflect/Method;",
                                    AndroidObj::FrameworkMethod {
                                        class: class.to_string(),
                                        name: name_str,
                                        desc,
                                        is_static,
                                        accessible: false,
                                    },
                                )
                                .map(Some);
                        }
                        // The method is not in our model of this (non-program) framework class.
                        // A device would resolve the real method; refusing hard would abort
                        // anti-tamper probes that wrap the lookup in `try { ... } catch
                        // (Throwable)` (e.g. `ActivityThread.getProcessName`). Raise the
                        // catchable `NoSuchMethodException` that `getDeclaredMethod` throws for
                        // a method a class lacks, so such probes take their guarded fallback,
                        // and record the gap so the assumption stays visible.
                        if e == ReflectRefusal::UnknownClass {
                            self.record_missing_env(
                                crate::sandbox::MissingEnvKind::Method,
                                &class,
                                &name_str,
                                &format!("({})", params.concat()),
                                "reflective lookup on unmodelled framework class: threw NoSuchMethodException",
                            );
                            return self.throw_runtime(
                                "Ljava/lang/NoSuchMethodException;",
                                Some(&format!("{class}.{name_str}")),
                                "reflect method on unmodelled framework class",
                            );
                        }
                        Err(refusal(e))
                    }
                    Err(ReflectRefusal::NotFound) if self.is_sandbox() => {
                        let name = String::from_utf16_lossy(&name);
                        if scope == LookupScope::Public {
                            self.note_inherited_miss(&class, &name, &params);
                        }
                        self.no_such_method(&class, &name, &params)
                    }
                    Err(e) => Err(refusal(e)),
                }
            }
            ("Ljava/lang/Class;", "getConstructor" | "getDeclaredConstructor") => {
                let scope = scope_of(row.name);
                let class = Self::class_arg(args, 0)?;
                let params = self.class_array(args.get(1))?;
                let params: Vec<&str> = params.iter().map(|p| &**p).collect();
                let p = self.cx.program;
                match reflect::find_constructor(p, &class, &params, scope, &mut self.fuel) {
                    Ok(m) => {
                        self.note_member_api(&m.name, &m.descriptor, m.home)?;
                        self.handle(MemberHandle::Constructor(m))
                    }
                    // An interface, a primitive or an array class has no constructor, and an
                    // app class only those its DEX entry lists.
                    Err(e)
                        if self.is_sandbox()
                            && (e == ReflectRefusal::NoMembers
                                || e == ReflectRefusal::NotFound
                                    && self.is_program_desc(&class)) =>
                    {
                        self.no_such_method(&class, "<init>", &params)
                    }
                    Err(e) if self.is_sandbox() && !self.is_program_desc(&class) => {
                        if scope == LookupScope::Public
                            && reflect::find_constructor(
                                p,
                                &class,
                                &params,
                                LookupScope::Declared,
                                &mut self.fuel,
                            )
                            .is_ok()
                        {
                            // The class set lists it, but not as public.
                            return self.no_such_method(&class, "<init>", &params);
                        }
                        if let Some(desc) = self.resolve_sandbox_framework_ctor_sig(&class, &params)
                        {
                            return self
                                .alloc_android_obj(
                                    "Ljava/lang/reflect/Constructor;",
                                    AndroidObj::FrameworkCtor {
                                        class: class.to_string(),
                                        desc,
                                        accessible: false,
                                    },
                                )
                                .map(Some);
                        }
                        Err(refusal(e))
                    }
                    Err(e) => Err(refusal(e)),
                }
            }
            ("Ljava/lang/Class;", "getField" | "getDeclaredField") => {
                let scope = scope_of(row.name);
                let class = Self::class_arg(args, 0)?;
                let name = self.name_arg(args, 1)?;
                let p = self.cx.program;
                match reflect::find_field(p, &class, &name, scope, &mut self.fuel) {
                    Ok(f) => {
                        self.note_member_api(&f.name, &f.ty, f.home)?;
                        self.handle(MemberHandle::Field(f))
                    }
                    Err(e) if self.is_sandbox() && !self.is_program_desc(&class) => {
                        let name_str = String::from_utf16_lossy(&name);
                        if let Some((ty, is_static)) =
                            self.resolve_sandbox_framework_field_sig(&class, &name_str)
                        {
                            return self
                                .alloc_android_obj(
                                    "Ljava/lang/reflect/Field;",
                                    AndroidObj::FrameworkField {
                                        class: class.to_string(),
                                        name: name_str,
                                        ty,
                                        is_static,
                                        accessible: false,
                                    },
                                )
                                .map(Some);
                        }
                        Err(refusal(e))
                    }
                    Err(ReflectRefusal::NotFound) if self.is_sandbox() => {
                        let mut message = String::from_utf16_lossy(&name);
                        if scope == LookupScope::Declared {
                            message = format!("No field {message} in class {class}");
                        }
                        self.throw_java("Ljava/lang/NoSuchFieldException;", Some(&message))
                    }
                    Err(e) => Err(refusal(e)),
                }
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
                if self.is_sandbox() {
                    self.field_set("set", args)
                } else {
                    refuse(Reason::Reflection, "Field.set (DEOBF §8.1)")
                }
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
            ("Ljava/lang/Class;", "isEnum") if self.is_sandbox() => {
                let c = Self::class_arg(args, 0)?;
                let is_enum = self
                    .cx
                    .program
                    .symbols()
                    .lookup_type(&c)
                    .and_then(|ty| self.cx.program.class_decl(ty))
                    .is_some_and(|d| d.access.is_enum());
                Ok(Some(EvalValue::I32(i32::from(is_enum))))
            }
            ("Ljava/lang/Class;", "isAnnotation") if self.is_sandbox() => {
                let c = Self::class_arg(args, 0)?;
                let is_ann = self
                    .cx
                    .program
                    .symbols()
                    .lookup_type(&c)
                    .and_then(|ty| self.cx.program.class_decl(ty))
                    .is_some_and(|d| d.access.is_annotation());
                Ok(Some(EvalValue::I32(i32::from(is_ann))))
            }
            ("Ljava/lang/Class;", _)
                if self.is_sandbox()
                    && matches!(
                        row.name,
                        "isArray"
                            | "isPrimitive"
                            | "isInterface"
                            | "isSynthetic"
                            | "getModifiers"
                            | "getAnnotations"
                            | "getDeclaredAnnotations"
                            | "getSigners"
                            | "getTypeParameters"
                            | "getEnclosingMethod"
                            | "getEnclosingConstructor"
                            | "getEnclosingClass"
                            | "getTypeName"
                            | "getDeclaredClasses"
                            | "getClasses"
                            | "getInterfaces"
                            | "getDeclaredConstructors"
                            | "getConstructors"
                            | "getEnumConstants"
                            | "getGenericSuperclass"
                            | "getPackage"
                            | "getProtectionDomain"
                            | "getSimpleName"
                    ) =>
            {
                if let Some(res) = self.try_sandbox_class_reflection(row.name, row.descriptor, args)
                {
                    res
                } else {
                    refuse(Reason::Reflection, row.name)
                }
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
            // Deprecated `Class.newInstance()`: the nullary constructor, as
            // `getDeclaredConstructor().newInstance()` but with its checked exceptions thrown
            // directly (no `InvocationTargetException` wrapping). Sandbox mode, program classes.
            ("Ljava/lang/Class;", "newInstance") if self.is_sandbox() => {
                let class = Self::class_arg(args, 0)?;
                let p = self.cx.program;
                let c = match reflect::find_constructor(
                    p,
                    &class,
                    &[],
                    LookupScope::Declared,
                    &mut self.fuel,
                ) {
                    Ok(c) => c,
                    Err(e) => {
                        let why = match e {
                            ReflectRefusal::NoMembers => "cannot be instantiated",
                            ReflectRefusal::NotFound if self.is_program_desc(&class) => {
                                "has no zero argument constructor"
                            }
                            _ => return Err(refusal(e)),
                        };
                        let name = binary_name(&class).unwrap_or_default();
                        return self.throw_java(
                            "Ljava/lang/InstantiationException;",
                            Some(&format!("java.lang.Class<{name}> {why}")),
                        );
                    }
                };
                self.note_member_api(&c.name, &c.descriptor, c.home)?;
                self.check_access(false, c.declaring, c.home, c.access, None)?;
                let abstract_class = p
                    .class_decl(c.declaring)
                    .is_some_and(|d| d.class_access.is_abstract() || d.class_access.is_interface());
                if abstract_class {
                    return self.throw_runtime(
                        "Ljava/lang/InstantiationException;",
                        Some(&class),
                        "InstantiationException: abstract class",
                    );
                }
                let obj = self.new_instance(c.declaring)?;
                self.call_member(&c, InvokeKind::Direct, std::slice::from_ref(&obj))?;
                Ok(Some(obj))
            }
            // `Class.isInstance(o)`: the `instance-of` check on the class's type (`false` for
            // `null`); a primitive class is never an instance's class.
            ("Ljava/lang/Class;", "isInstance") => {
                let class = Self::class_arg(args, 0)?;
                let o = args
                    .get(1)
                    .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
                if o.is_null() || class.len() == 1 {
                    return Ok(Some(EvalValue::I32(0)));
                }
                let b = self.instance_of(o, &class)?;
                Ok(Some(EvalValue::I32(i32::from(b))))
            }
            ("Ljava/lang/Class;", "isAssignableFrom") if self.is_sandbox() => {
                if args.get(1).is_some_and(EvalValue::is_null) {
                    return self.throw_java("Ljava/lang/NullPointerException;", None);
                }
                let (sup, sub) = (Self::class_arg(args, 0)?, Self::class_arg(args, 1)?);
                let yes = if sup == sub {
                    true
                } else if sup.len() == 1 || sub.len() == 1 {
                    false
                } else if &*sup == "Ljava/lang/Object;" {
                    true
                } else if sub.starts_with('[') {
                    self.array_subtype(&sub, &sup)?
                } else if self
                    .cx
                    .program
                    .symbols()
                    .lookup_type(&sub)
                    .is_some_and(|ty| self.is_program_class(ty))
                {
                    self.subtype(&sub, &sup)?
                } else {
                    self.jdk_instance_of(&sub, &sup)?
                };
                Ok(Some(EvalValue::boolean(yes)))
            }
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
    pub(super) fn handle(&mut self, handle: MemberHandle) -> EvalResult<Option<EvalValue>> {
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
        match reflect::class_for_name(p, &name) {
            Ok(c) if c.ty.is_some_and(|ty| self.is_stage2_class(ty)) => {
                if let Some(loader) = self.merged_app_loader()? {
                    return self.for_name_in(args, &loader);
                }
                // Defined only by a dynamic loader: the caller's own loader cannot see it.
                let binary = String::from_utf16_lossy(&name);
                self.throw_runtime(
                    "Ljava/lang/ClassNotFoundException;",
                    Some(&binary),
                    "ClassNotFoundException (stage-2 class outside its loader)",
                )
            }
            Ok(c) => {
                match (c.kind, c.ty) {
                    (reflect::ReflectClassKind::Program, Some(ty)) => {
                        self.note_init(ty);
                        if self.is_sandbox() {
                            self.ensure_clinit(ty)?;
                        }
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
            Err(ReflectRefusal::UnknownClass) if self.is_sandbox() => {
                let raw =
                    String::from_utf16(&name).map_err(|_| refusal(ReflectRefusal::BadName))?;
                let desc = if raw.starts_with('[') {
                    raw.replace('.', "/")
                } else {
                    format!("L{};", raw.replace('.', "/"))
                };
                if crate::android_sandbox::is_known_sandbox_class(&desc)
                    || jdk::class_api(&desc).is_some()
                {
                    return Ok(Some(EvalValue::Class(Rc::from(desc))));
                }
                // A class only a captured stage-2 payload defines: the caller's loader (the app
                // loader) cannot see it, as in ART.
                if self.captured_payload_defines(&raw)? {
                    if let Some(loader) = self.merged_app_loader()? {
                        return self.for_name_in(args, &loader);
                    }
                    return self.throw_runtime(
                        "Ljava/lang/ClassNotFoundException;",
                        Some(&raw),
                        "ClassNotFoundException (stage-2 class outside its loader)",
                    );
                }
                // A boot-class-path namespace the embedded class set does not list (hidden or
                // OEM classes such as `com.android.org.conscrypt.*`, which anti-tamper scans
                // probe): answered as the device without it would, with `ClassNotFoundException`,
                // and recorded so the assumption is visible.
                if is_boot_namespace(&raw) {
                    self.record_missing_env(
                        crate::sandbox::MissingEnvKind::Method,
                        &desc,
                        "forName",
                        "(Ljava/lang/String;)Ljava/lang/Class;",
                        format!(
                            "boot class `{raw}` is not in the class set: answered ClassNotFoundException"
                        ),
                    );
                    return self.throw_runtime(
                        "Ljava/lang/ClassNotFoundException;",
                        Some(&raw),
                        "ClassNotFoundException (boot class not in the class set)",
                    );
                }
                // Any other unresolved class: `Class.forName` of a class that cannot be found
                // throws `ClassNotFoundException` on a device, so raise that catchable
                // exception rather than a hard refusal. Packers probe optional runtime classes
                // (e.g. `com.jg.bh.ReportsTime`) inside `try { ... } catch` and rely on it.
                // Recorded so a class we merely failed to model stays visible.
                self.record_missing_env(
                    crate::sandbox::MissingEnvKind::Method,
                    &desc,
                    "forName",
                    "(Ljava/lang/String;)Ljava/lang/Class;",
                    format!(
                        "class `{raw}` is not defined, listed, or modelled: answered ClassNotFoundException"
                    ),
                );
                self.throw_runtime(
                    "Ljava/lang/ClassNotFoundException;",
                    Some(&raw),
                    "ClassNotFoundException (class not in the program or class set)",
                )
            }
            Err(e) => Err(refusal(e)),
        }
    }

    /// `Class.forName(name)` through `loader`, which holds dynamic payloads.
    fn for_name_in(
        &mut self,
        args: &[EvalValue],
        loader: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let name = args.first().cloned().unwrap_or(EvalValue::Null);
        self.handle_class_for_name_3(&name, &EvalValue::boolean(true), Some(loader))
    }

    fn is_program_desc(&self, desc: &str) -> bool {
        self.cx
            .program
            .symbols()
            .lookup_type(desc)
            .is_some_and(|ty| self.is_program_class(ty))
    }

    /// Argument `i` as a `Class` value's descriptor; `null` throws in the original.
    pub(super) fn class_arg(args: &[EvalValue], i: usize) -> EvalResult<Rc<str>> {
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

    /// Records that `class`, an app's, was asked for a public method nothing it inherits from
    /// lists, when a framework superclass may have it hidden.
    fn note_inherited_miss(&mut self, class: &str, name: &str, params: &[&str]) {
        let p = self.cx.program;
        let hidden = p.symbols().lookup_type(class).is_some_and(|ty| {
            p.superclass_chain(ty)
                .any(|t| !self.is_program_class(t) && self.desc(t) != "Ljava/lang/Object;")
        });
        if hidden {
            self.record_missing_env(
                MissingEnvKind::Method,
                class,
                name,
                &format!("({})", params.concat()),
                "not in the class or the known members of its framework superclass: threw NoSuchMethodException",
            );
        }
    }

    /// Throws what the lookups of a method do for one `class` does not have (libcore
    /// `Class.getMethod` and `getConstructor0`, whose `name` is `<init>`).
    fn no_such_method<T>(&mut self, class: &str, name: &str, params: &[&str]) -> EvalResult<T> {
        let params: Vec<String> = params
            .iter()
            .map(|p| {
                self.class_text(p)
                    .unwrap_or_else(|| format!("class {}", binary_name(p).unwrap_or_default()))
            })
            .collect();
        let class = binary_name(class).unwrap_or_default();
        let message = format!("{class}.{name} [{}]", params.join(", "));
        self.throw_java("Ljava/lang/NoSuchMethodException;", Some(&message))
    }

    /// A `Class[]` argument as parameter descriptors: `null` or empty for no parameters. In the
    /// sandbox a `null` element throws, as the member lookups do.
    fn class_array(&mut self, v: Option<&EvalValue>) -> EvalResult<Vec<Rc<str>>> {
        let Some(v) = v else {
            return refuse(Reason::Unmodelled, "argument count");
        };
        let Some(a) = self.heap.array_of(v)? else {
            return Ok(Vec::new());
        };
        let ArrData::L(items) = &a.data else {
            return refuse(Reason::Unmodelled, "not a Class[]");
        };
        if self.is_sandbox() && items.iter().any(EvalValue::is_null) {
            return self.throw_java(
                "Ljava/lang/NoSuchMethodException;",
                Some("parameter type is null"),
            );
        }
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
            return self.without_trampoline(|ev| ev.invoke_inner(kind, id, args));
        }
        // A framework member the program does not reference: in Sandbox mode dispatch through
        // the full sandbox framework pipeline (mocks, Android models, APK context, logging, JDK,
        // and JdkSession); in PureFold keep strict JDK table dispatch only.
        let class = self.desc(m.home).to_owned();
        if self.is_sandbox() {
            if kind == InvokeKind::Static {
                self.note_init(m.declaring);
            }
            return self.without_trampoline(|ev| {
                ev.sandbox_dispatch_framework(&class, None, &m.name, &m.descriptor, kind, args)
            });
        }
        let row = match args.first().filter(|_| kind != InvokeKind::Static) {
            Some(recv) => {
                let runtime = self
                    .heap
                    .runtime_desc(recv)
                    .ok_or(Refusal::new(Reason::Unmodelled, "receiver class"))?;
                jdk::lookup_dispatched(
                    &class,
                    &runtime,
                    &m.name,
                    &m.descriptor,
                    self.cx.opts.min_sdk,
                )
            }
            None => jdk::lookup(&class, &m.name, &m.descriptor),
        };
        // The lookup that returned the handle recorded what the member's absence throws.
        let Some(row) = row else {
            self.note_api(None, Missing::Nothing)?;
            self.record_missing_env(
                MissingEnvKind::Method,
                &class,
                &m.name,
                &m.descriptor,
                "unmodelled framework method",
            );
            return Err(
                Refusal::new(Reason::Unmodelled, "framework member").with_message(format!(
                    "{}->{}{} is not modelled (reflective call)",
                    class, m.name, m.descriptor
                )),
            );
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

    /// Populates `self.pending_exception` for a `Reason::Throws` refusal when not already set,
    /// using [`jdk::classify_jdk_throw`], so sandbox `try-catch` handlers catch reflective
    /// exceptions and uncaught throws report `EvalStatus::Threw`.
    pub(crate) fn ensure_pending_exception(
        &mut self,
        class: &str,
        name: &str,
        res: EvalResult<Option<EvalValue>>,
    ) -> EvalResult<Option<EvalValue>> {
        if let Err(ref r) = res {
            if r.reason == Reason::Throws && self.pending_exception.is_none() {
                if let Some(exc_class) = jdk::classify_jdk_throw(class, name, r.detail) {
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
        }
        res
    }

    /// Checks whether non-null receiver `recv` is assignable to framework target descriptor
    /// `target_class` in sandbox reflection (`Method.invoke`).
    fn is_framework_receiver_assignable(
        &self,
        recv: &EvalValue,
        target_class: &str,
    ) -> EvalResult<bool> {
        if target_class == "Ljava/lang/Object;" {
            return Ok(!matches!(
                recv,
                EvalValue::I32(_) | EvalValue::I64(_) | EvalValue::Par(_)
            ));
        }
        if matches!(recv, EvalValue::Opaque(_)) {
            if self.opaque_type(recv).is_some_and(|have| {
                have == target_class
                    || crate::android_sandbox::is_android_sandbox_subtype(have, target_class)
                    || jdk::is_jdk_supertype(have, target_class)
                    || self.framework_hierarchy_subtype(have, target_class)
            }) || self.fits(recv, target_class)?
            {
                return Ok(true);
            }
            return refuse(Reason::Opaque, "opaque reflective receiver");
        }
        if matches!(self.instance_of(recv, target_class), Ok(true)) {
            return Ok(true);
        }
        let Some(rc) = self.heap.runtime_desc(recv) else {
            return Ok(false);
        };
        if &*rc == target_class
            || crate::android_sandbox::is_android_sandbox_subtype(&rc, target_class)
            || jdk::is_jdk_supertype(&rc, target_class)
            || self.framework_hierarchy_subtype(&rc, target_class)
        {
            return Ok(true);
        }
        if let Some(fw) = self.framework_superclass_of(&rc) {
            if fw == target_class
                || crate::android_sandbox::is_android_sandbox_subtype(&fw, target_class)
                || jdk::is_jdk_supertype(&fw, target_class)
                || self.framework_hierarchy_subtype(&fw, target_class)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn framework_hierarchy_subtype(&self, sub: &str, sup: &str) -> bool {
        if sub == sup {
            return true;
        }
        let Some(fw) = self.cx.program.framework() else {
            return false;
        };
        let mut work = vec![sub];
        let mut seen = BTreeSet::new();
        while let Some(cur) = work.pop() {
            if !seen.insert(cur) || seen.len() > 64 {
                continue;
            }
            let Some(sc) = fw.find(cur) else {
                continue;
            };
            if let Some(parent) = sc.superclass() {
                if parent == sup {
                    return true;
                }
                work.push(parent);
            }
            for iface in sc.interfaces() {
                if iface == sup {
                    return true;
                }
                work.push(iface);
            }
        }
        false
    }

    pub(crate) fn is_abstract_or_interface_framework_class(&self, class: &str) -> bool {
        if let Some(fw) = self.cx.program.framework() {
            if let Some(sc) = fw.find(class) {
                let flags = AccessFlags(sc.access());
                return flags.is_abstract() || flags.is_interface();
            }
        }
        if let Some(ty) = self.cx.program.symbols().lookup_type(class) {
            if let Some(d) = self.cx.program.class_decl(ty) {
                return d.class_access.is_abstract() || d.class_access.is_interface();
            }
        }
        matches!(
            class,
            "Ljava/lang/ClassLoader;"
                | "Landroid/content/Context;"
                | "Landroid/content/pm/PackageManager;"
                | "Landroid/content/ContentResolver;"
                | "Landroid/content/SharedPreferences;"
                | "Landroid/content/SharedPreferences$Editor;"
                | "Landroid/os/BaseBundle;"
                | "Landroid/net/Uri;"
                | "Ljava/io/InputStream;"
                | "Ljava/io/OutputStream;"
                | "Ljava/io/Reader;"
                | "Ljava/io/Writer;"
                | "Ljava/io/Closeable;"
                | "Ljava/io/Flushable;"
                | "Ljava/lang/AutoCloseable;"
                | "Ljava/lang/Runnable;"
                | "Ljava/lang/Number;"
                | "Ljava/lang/CharSequence;"
                | "Ljava/lang/Comparable;"
                | "Ljava/nio/Buffer;"
                | "Ljava/nio/ByteBuffer;"
                | "Ljava/nio/CharBuffer;"
                | "Ljava/nio/charset/Charset;"
                | "Ljava/security/MessageDigest;"
                | "Ljavax/crypto/Cipher;"
                | "Ljavax/crypto/Mac;"
                | "Ljava/util/List;"
                | "Ljava/util/Map;"
                | "Ljava/util/Set;"
                | "Ljava/util/Collection;"
                | "Ljava/util/Iterator;"
                | "Ljava/util/Map$Entry;"
        )
    }

    /// Invokes a sandbox-only reflective `AndroidObj::FrameworkMethod` handle (`EvalMode::Sandbox`
    /// only), unpacking `Object[]` arguments, dispatching through the sandbox framework pipeline,
    /// wrapping thrown exceptions in `InvocationTargetException`, and boxing primitive returns.
    pub(crate) fn sandbox_framework_method_invoke(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        is_static: bool,
        recv: &EvalValue,
        array: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        if !self.is_sandbox() {
            return refuse(Reason::Reflection, "framework reflective invoke");
        }
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "reflective call depth");
        }
        self.charge(1)?;
        let (params, ret) = dexrs_ir::split_method_descriptor(desc).ok_or(Refusal::new(
            Reason::Unmodelled,
            "framework method descriptor",
        ))?;
        let mut call = Vec::with_capacity(params.len() + usize::from(!is_static));
        let kind = if is_static {
            InvokeKind::Static
        } else {
            if recv.is_null() {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "null reflective receiver",
                );
            }
            if !self.is_framework_receiver_assignable(recv, class)? {
                return self.throw_runtime(
                    "Ljava/lang/IllegalArgumentException;",
                    Some("object is not an instance of declaring class"),
                    "IllegalArgumentException: wrong receiver",
                );
            }
            call.push(recv.clone());
            InvokeKind::Virtual
        };
        let converted = match self.convert_args(array, &params) {
            Ok(v) => v,
            Err(r) => {
                return self.ensure_pending_exception(
                    "Ljava/lang/reflect/Method;",
                    "invoke",
                    Err(r),
                );
            }
        };
        call.extend(converted);
        // A program subclass overriding the framework method (a custom `ClassLoader`'s
        // `loadClass`, `findClass`, ...): `Method.invoke` dispatches virtually, as in ART.
        if !is_static {
            if let Some(def) = self.program_virtual_override(recv, name, desc)? {
                self.reflect_depth += 1;
                let (access, has_code) = self.def_flags(def)?;
                let out = self
                    .without_trampoline(|ev| ev.interpret(def, access, has_code, &call))
                    .map_err(|r| self.wrap_invocation_target_exception(r));
                self.reflect_depth -= 1;
                return box_reflective_result(self, out?, ret);
            }
        }
        self.reflect_depth += 1;
        let out = self
            .without_trampoline(|ev| {
                ev.sandbox_dispatch_framework(class, None, name, desc, kind, &call)
            })
            .map_err(|r| self.wrap_invocation_target_exception(r));
        self.reflect_depth -= 1;
        box_reflective_result(self, out?, ret)
    }

    /// The program method a virtual call of framework method `name desc` on `recv` selects,
    /// when `recv` is a program object whose class (or a program superclass) overrides it.
    fn program_virtual_override(
        &mut self,
        recv: &EvalValue,
        name: &str,
        desc: &str,
    ) -> EvalResult<Option<dexrs_model::MethodId>> {
        let EvalValue::Ref(id) = recv else {
            return Ok(None);
        };
        let class = match self.heap.get(*id) {
            Some(Obj::Scratch(s)) => Rc::clone(&s.class),
            _ => return Ok(None),
        };
        let p = self.cx.program;
        let s = p.symbols();
        let (Some(n), Some(pr), Some(mut cur)) = (
            s.lookup_string(name),
            s.lookup_proto_desc(desc),
            s.lookup_type(&class),
        ) else {
            return Ok(None);
        };
        for _ in 0..64 {
            self.charge(1)?;
            if !self.is_program_class(cur) {
                return Ok(None);
            }
            if let Some(mid) = s.find_method(cur, n, pr) {
                if let Some((cd, idx)) = p.method_def(mid) {
                    if cd.methods.get(idx).is_some_and(|md| md.code.is_some()) {
                        return Ok(Some(mid));
                    }
                }
            }
            let Some(sup) = p.superclass(cur) else {
                return Ok(None);
            };
            cur = sup;
        }
        Ok(None)
    }

    /// Invokes a sandbox-only reflective `AndroidObj::FrameworkCtor` handle (`EvalMode::Sandbox`
    /// only), allocating `Obj::Uninit`, unpacking `Object[]` arguments, and running `<init>`.
    pub(crate) fn sandbox_framework_ctor_new_instance(
        &mut self,
        class: &str,
        desc: &str,
        array: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        if !self.is_sandbox() {
            return refuse(Reason::Reflection, "framework reflective newInstance");
        }
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "reflective call depth");
        }
        self.charge(1)?;
        if self.is_abstract_or_interface_framework_class(class) {
            return self.throw_runtime(
                "Ljava/lang/InstantiationException;",
                Some(class),
                "InstantiationException: abstract class",
            );
        }
        let (params, _) = dexrs_ir::split_method_descriptor(desc).ok_or(Refusal::new(
            Reason::Unmodelled,
            "framework ctor descriptor",
        ))?;
        let rest = match self.convert_args(array, &params) {
            Ok(v) => v,
            Err(r) => {
                return self.ensure_pending_exception(
                    "Ljava/lang/reflect/Constructor;",
                    "newInstance",
                    Err(r),
                );
            }
        };
        let obj_id = self.heap.alloc(Obj::Uninit(Rc::from(class)))?;
        let obj = EvalValue::Ref(obj_id);
        let mut call = Vec::with_capacity(1 + rest.len());
        call.push(obj.clone());
        call.extend(rest);
        self.reflect_depth += 1;
        let res = self
            .sandbox_dispatch_framework(class, None, "<init>", desc, InvokeKind::Direct, &call)
            .map_err(|r| self.wrap_invocation_target_exception(r));
        self.reflect_depth -= 1;
        res?;
        Ok(Some(obj))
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

    /// `Field.get`, `getInt`, `getLong`, `getBoolean`, etc. (§8.1: checks (1) and (2)).
    #[allow(
        clippy::cast_precision_loss,
        reason = "JLS §5.1.2 widening to float/double rounds to nearest, as Rust's casts do"
    )]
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
        let v = if let Some(id) = f.id {
            if f.is_static() {
                let site = *self
                    .stack
                    .last()
                    .ok_or(Refusal::new(Reason::Unmodelled, "calling method"))?;
                self.static_get(site, id)?
            } else {
                self.check_receiver(recv, f.declaring)?;
                self.instance_get(recv, id, &f.ty)?
            }
        } else if self.is_sandbox() {
            let class = self.desc(f.declaring).to_owned();
            if f.is_static() {
                if let Some(mocked) = self.try_mock_field(&class, &f.name, &f.ty) {
                    mocked?
                } else if let Some(row) = jdk::lookup(&class, &f.name, &f.ty) {
                    if let Some(imp) = row.imp {
                        imp(self, row, &[])?
                            .ok_or(Refusal::new(Reason::Unmodelled, "framework static field"))?
                    } else {
                        self.record_missing_env(
                            MissingEnvKind::StaticField,
                            &class,
                            &f.name,
                            &f.ty,
                            "field outside the program's references",
                        );
                        return refuse(
                            Reason::Unmodelled,
                            "field outside the program's references",
                        );
                    }
                } else {
                    self.record_missing_env(
                        MissingEnvKind::StaticField,
                        &class,
                        &f.name,
                        &f.ty,
                        "field outside the program's references",
                    );
                    return refuse(Reason::Unmodelled, "field outside the program's references");
                }
            } else {
                self.check_receiver(recv, f.declaring)?;
                if let Some(val) =
                    self.try_android_instance_get_by_name(recv, &class, &f.name, &f.ty)?
                {
                    val
                } else {
                    self.record_missing_env(
                        MissingEnvKind::InstanceField,
                        &class,
                        &f.name,
                        &f.ty,
                        "field outside the program's references",
                    );
                    return refuse(Reason::Unmodelled, "field outside the program's references");
                }
            }
        } else {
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
        let ty: &str = &f.ty;
        // The getters widen as the JDK specifies; `get` boxes a primitive.
        let widened = match (which, ty) {
            ("get", t) if t.len() == 1 => {
                let (k, bits) =
                    box_bits(&v, t).ok_or(Refusal::new(Reason::Unmodelled, "field value"))?;
                return Ok(Some(EvalValue::Ref(self.heap.alloc(Obj::Boxed(k, bits))?)));
            }
            ("get", _) => return Ok(Some(v)),
            ("getBoolean", "Z")
            | ("getByte", "B")
            | ("getChar", "C")
            | ("getShort", "B" | "S")
            | ("getInt", "B" | "S" | "C" | "I")
            | ("getLong", "J")
            | ("getFloat", "F")
            | ("getDouble", "D") => v,
            ("getLong", "B" | "S" | "C" | "I") => match v {
                EvalValue::I32(x) => EvalValue::I64(i64::from(x)),
                _ => return refuse(Reason::Unmodelled, "field value"),
            },
            ("getFloat", "B" | "S" | "C" | "I") => match v {
                EvalValue::I32(x) => EvalValue::float(x as f32),
                _ => return refuse(Reason::Unmodelled, "field value"),
            },
            ("getFloat", "J") => match v {
                EvalValue::I64(x) => EvalValue::float(x as f32),
                _ => return refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "B" | "S" | "C" | "I") => match v {
                EvalValue::I32(x) => EvalValue::double(f64::from(x)),
                _ => return refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "J") => match v {
                EvalValue::I64(x) => EvalValue::double(x as f64),
                _ => return refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "F") => match v {
                EvalValue::I32(bits) => EvalValue::double(f64::from(f32::from_bits(bits as u32))),
                _ => return refuse(Reason::Unmodelled, "field value"),
            },
            _ => return refuse(Reason::Throws, "IllegalArgumentException: field type"),
        };
        Ok(Some(widened))
    }

    /// `Field.set`, `setBoolean`, `setByte`, `setShort`, `setChar`, `setInt`, `setLong`,
    /// `setFloat`, `setDouble` in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox) only.
    fn field_set(&mut self, which: &str, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        if !self.is_sandbox() {
            return refuse(Reason::Reflection, "Field.set (DEOBF §8.1)");
        }
        let (handle, accessible) = self.member_arg(args)?;
        let MemberHandle::Field(f) = handle else {
            return refuse(Reason::Unmodelled, "set on another handle");
        };
        let recv = args
            .get(1)
            .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
        let raw_val = args
            .get(2)
            .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
        let receiver = if f.is_static() {
            None
        } else {
            self.receiver_type(recv)
        };
        self.check_access(accessible, f.declaring, f.home, f.access, receiver)?;
        if !f.is_static() {
            self.check_receiver(recv, f.declaring)?;
        }
        if f.access.is_final() && !accessible {
            return self.throw_runtime(
                "Ljava/lang/IllegalAccessException;",
                Some("cannot set final field without setAccessible(true)"),
                "IllegalAccessException: final field",
            );
        }
        let Some(fid) = f.id else {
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

        let converted = if which == "set" {
            if is_reference(&f.ty) {
                match raw_val {
                    v if v.is_null() => EvalValue::Null,
                    EvalValue::Opaque(_) if self.fits(raw_val, &f.ty)? => raw_val.clone(),
                    EvalValue::Opaque(_) => {
                        return refuse(Reason::Opaque, "opaque Field.set value");
                    }
                    v if self.instance_of(v, &f.ty)? => v.clone(),
                    _ => {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Field.set reference type mismatch"),
                            "IllegalArgumentException",
                        );
                    }
                }
            } else {
                let (kind, bits) = match raw_val {
                    v if v.is_null() => {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("null for primitive field"),
                            "IllegalArgumentException",
                        );
                    }
                    EvalValue::Ref(id) => match self.heap.get(*id) {
                        Some(Obj::Boxed(k, b)) => (*k, *b),
                        _ => {
                            return self.throw_runtime(
                                "Ljava/lang/IllegalArgumentException;",
                                Some("expected boxed primitive"),
                                "IllegalArgumentException",
                            );
                        }
                    },
                    EvalValue::Opaque(_) => {
                        return refuse(Reason::Opaque, "opaque Field.set value");
                    }
                    _ => return refuse(Reason::Unmodelled, "Field.set value"),
                };
                match unbox_to(kind, bits, &f.ty, false) {
                    Some(v) => v,
                    None => {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Field.set primitive conversion mismatch"),
                            "IllegalArgumentException",
                        );
                    }
                }
            }
        } else {
            let (src_kind, bits) = match (which, raw_val) {
                ("setBoolean", EvalValue::I32(x)) => (BoxKind::Boolean, i64::from(*x != 0)),
                ("setByte", EvalValue::I32(x)) => (BoxKind::Byte, i64::from(*x as i8)),
                ("setShort", EvalValue::I32(x)) => (BoxKind::Short, i64::from(*x as i16)),
                ("setChar", EvalValue::I32(x)) => (BoxKind::Char, i64::from(*x as u16)),
                ("setInt", EvalValue::I32(x)) => (BoxKind::Int, i64::from(*x)),
                ("setFloat", EvalValue::I32(x)) => (BoxKind::Float, i64::from(*x as u32)),
                ("setLong", EvalValue::I64(x)) => (BoxKind::Long, *x),
                ("setDouble", EvalValue::I64(x)) => (BoxKind::Double, *x),
                _ => return refuse(Reason::Unmodelled, "Field.set* argument"),
            };
            match unbox_to(src_kind, bits, &f.ty, false) {
                Some(v) => v,
                None => {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("Field.set* primitive conversion mismatch"),
                        "IllegalArgumentException",
                    );
                }
            }
        };

        if f.is_static() {
            self.note_init(f.declaring);
            self.ensure_clinit(f.declaring)?;
            if let Some(sb) = &mut self.sandbox {
                sb.statics.put_mutable(fid, converted);
            }
        } else {
            self.instance_put(recv, fid, &f.ty, converted)?;
        }
        Ok(None)
    }

    /// Sandbox-only `java.lang.Class` reflection methods (`getClassLoader`, `getResourceAsStream`,
    /// `getDeclaredMethods`, `getMethods`, `getDeclaredFields`, `getFields`).
    ///
    /// Returns `None` when not in sandbox mode, when the signature does not match, or when
    /// a `getDeclared*`/`get*` receiver names a non-program framework class.
    pub(crate) fn try_sandbox_class_reflection(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() {
            return None;
        }
        if name == "getClassLoader" && desc == "()Ljava/lang/ClassLoader;" {
            let res = (|| {
                self.charge(1)?;
                let _ = Self::class_arg(args, 0)?;
                self.alloc_android_obj(
                    "Ljava/lang/ClassLoader;",
                    AndroidObj::ClassLoader {
                        captured_dex: false,
                    },
                )
                .map(Some)
            })();
            return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
        }
        if name == "getSimpleName" && desc == "()Ljava/lang/String;" {
            return Some((|| {
                self.charge(1)?;
                let class = Self::class_arg(args, 0)?;
                let element = class.trim_start_matches('[');
                let mut simple = match element {
                    "I" => "int".to_owned(),
                    "J" => "long".to_owned(),
                    "B" => "byte".to_owned(),
                    "C" => "char".to_owned(),
                    "S" => "short".to_owned(),
                    "Z" => "boolean".to_owned(),
                    "F" => "float".to_owned(),
                    "D" => "double".to_owned(),
                    "V" => "void".to_owned(),
                    _ => {
                        let p = self.cx.program;
                        let decl = p
                            .symbols()
                            .lookup_type(element)
                            .and_then(|t| p.class_decl(t));
                        match decl {
                            // The name of a member or local class; an anonymous one has none.
                            Some(d) if d.nested => {
                                d.simple_name.map_or(String::new(), String::from)
                            }
                            // Without an `InnerClass` annotation ART strips the package only.
                            _ => {
                                let name = jdk::stack::binary_class_name(element);
                                let start = name.rfind('.').map_or(0, |i| i + 1);
                                name.get(start..).unwrap_or("").to_owned()
                            }
                        }
                    }
                };
                for _ in element.len()..class.len() {
                    simple.push_str("[]");
                }
                self.alloc_str(&simple).map(Some)
            })());
        }
        if name == "getResource" && desc == "(Ljava/lang/String;)Ljava/net/URL;" {
            let res = (|| {
                self.charge(1)?;
                let class_desc = Self::class_arg(args, 0)?;
                let arg = args
                    .get(1)
                    .ok_or(Refusal::new(Reason::Unmodelled, "getResource arg"))?;
                let Some(units) = self.heap.str_of(arg)? else {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "Class.getResource(null)",
                    );
                };
                self.charge(units.len() as u64)?;
                let raw = String::from_utf16_lossy(&units);
                self.resource_url(&raw, Some(&class_desc))
            })();
            return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
        }
        if name == "getResourceAsStream" && desc == "(Ljava/lang/String;)Ljava/io/InputStream;" {
            let res = (|| {
                self.charge(1)?;
                let class_desc = Self::class_arg(args, 0)?;
                let arg = args
                    .get(1)
                    .ok_or(Refusal::new(Reason::Unmodelled, "getResourceAsStream arg"))?;
                if arg.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "Class.getResourceAsStream(null)",
                    );
                }
                let Some(units) = self.heap.str_of(arg)? else {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "Class.getResourceAsStream(null)",
                    );
                };
                self.charge(units.len() as u64)?;
                let raw = String::from_utf16_lossy(&units);
                self.open_resource_stream(&raw, Some(&class_desc))
            })();
            return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
        }
        if name == "cast" && desc == "(Ljava/lang/Object;)Ljava/lang/Object;" {
            let res = (|| {
                self.charge(1)?;
                let class = Self::class_arg(args, 0)?;
                let o = args
                    .get(1)
                    .ok_or(Refusal::new(Reason::Unmodelled, "argument count"))?;
                if o.is_null() {
                    return Ok(Some(EvalValue::Null));
                }
                if class.len() != 1 && self.instance_of(o, &class)? {
                    return Ok(Some(o.clone()));
                }
                let from = self.heap.runtime_desc(o).unwrap_or_default();
                let msg = format!(
                    "Cannot cast {} to {}",
                    binary_name(&from).unwrap_or_default(),
                    binary_name(&class).unwrap_or_default()
                );
                self.throw_java("Ljava/lang/ClassCastException;", Some(&msg))
            })();
            return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
        }
        if let Some(res) = self.annotated_element_call(name, desc, args) {
            return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
        }
        match (name, desc) {
            ("isRecord", "()Z") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    let p = self.cx.program;
                    let ty = p.symbols().lookup_type(&c);
                    Ok(Some(EvalValue::boolean(
                        ty.is_some_and(|ty| p.is_record(ty)),
                    )))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getSigners" | "getEnumConstants", "()[Ljava/lang/Object;")
            | ("getProtectionDomain", "()Ljava/security/ProtectionDomain;") => {
                let res = (|| {
                    let _ = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    Ok(Some(EvalValue::Null))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getPackage", "()Ljava/lang/Package;") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    crate::registry::lang::package_of(self, &c).map(Some)
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getDeclaredClasses" | "getClasses", "()[Ljava/lang/Class;") => {
                let res = (|| {
                    let _ = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    jdk::new_array(self, "[Ljava/lang/Class;", ArrData::L(Vec::new()))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            (
                "getDeclaredConstructors" | "getConstructors",
                "()[Ljava/lang/reflect/Constructor;",
            ) => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    self.sandbox_class_constructors(&c, name == "getConstructors")
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getSuperclass", "()Ljava/lang/Class;")
            | ("getGenericSuperclass", "()Ljava/lang/reflect/Type;") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    if name == "getGenericSuperclass" {
                        return self.generic_superclass(&c).map(Some);
                    }
                    self.superclass_of(&c).map(Some)
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getInterfaces", "()[Ljava/lang/Class;")
            | ("getGenericInterfaces", "()[Ljava/lang/reflect/Type;") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    if name == "getGenericInterfaces" {
                        return self.generic_interfaces(&c);
                    }
                    let list = self.interfaces_of(&c)?;
                    self.charge(list.len() as u64)?;
                    jdk::new_array(self, "[Ljava/lang/Class;", ArrData::L(list))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getTypeParameters", "()[Ljava/lang/reflect/TypeVariable;") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    self.class_type_parameters(&c)
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getEnclosingClass" | "getDeclaringClass", "()Ljava/lang/Class;") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    self.outer_class(&c, name == "getDeclaringClass").map(Some)
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getTypeName", "()Ljava/lang/String;") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    self.alloc_str(&type_name(&c)).map(Some)
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getEnclosingMethod", "()Ljava/lang/reflect/Method;")
            | ("getEnclosingConstructor", "()Ljava/lang/reflect/Constructor;") => {
                let res = (|| {
                    let _ = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    Ok(Some(EvalValue::Null))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("getModifiers", "()I") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    let p = self.cx.program;
                    let element = c.trim_start_matches('[');
                    let mut bits = if element.len() == 1 {
                        0x0411
                    } else {
                        p.symbols()
                            .lookup_type(element)
                            .and_then(|ty| p.class_decl(ty))
                            .map_or(0x0001, |d| i32::from(d.access.bits() as u16))
                    };
                    if element.len() < c.len() {
                        // An array type is final and abstract, and never an interface.
                        if bits & 0x0200 != 0 {
                            bits &= !0x0208;
                        }
                        bits |= 0x0410;
                    }
                    Ok(Some(EvalValue::I32(bits)))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("isArray", "()Z") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(i32::from(c.starts_with('[')))))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("isPrimitive", "()Z") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(i32::from(
                        c.len() == 1 && !c.starts_with('L') && !c.starts_with('['),
                    ))))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("isInterface", "()Z") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    let is_iface = self
                        .cx
                        .program
                        .symbols()
                        .lookup_type(&c)
                        .and_then(|ty| self.cx.program.class_decl(ty))
                        .is_some_and(|d| d.access.is_interface());
                    Ok(Some(EvalValue::I32(i32::from(is_iface))))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            ("isSynthetic", "()Z") => {
                let res = (|| {
                    let c = Self::class_arg(args, 0)?;
                    self.charge(1)?;
                    let is_syn = self
                        .cx
                        .program
                        .symbols()
                        .lookup_type(&c)
                        .and_then(|ty| self.cx.program.class_decl(ty))
                        .is_some_and(|d| d.access.is_synthetic());
                    Ok(Some(EvalValue::I32(i32::from(is_syn))))
                })();
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, res));
            }
            _ => {}
        }
        let is_methods = match (name, desc) {
            ("getDeclaredMethods" | "getMethods", "()[Ljava/lang/reflect/Method;") => true,
            ("getDeclaredFields" | "getFields", "()[Ljava/lang/reflect/Field;") => false,
            _ => return None,
        };
        let class_desc = match Self::class_arg(args, 0) {
            Ok(c) => c,
            Err(r) => {
                return Some(self.ensure_pending_exception("Ljava/lang/Class;", name, Err(r)));
            }
        };
        let Some(ty) = self
            .cx
            .program
            .symbols()
            .lookup_type(&class_desc)
            .filter(|&t| self.is_program_class(t) && self.cx.program.class(t).is_some())
        else {
            let elem = if is_methods {
                "[Ljava/lang/reflect/Method;"
            } else {
                "[Ljava/lang/reflect/Field;"
            };
            let res = self
                .charge(1)
                .and_then(|()| jdk::new_array(self, elem, ArrData::L(Vec::new())));
            return Some(res);
        };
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

    /// Sandbox-only member reflection on `java.lang.reflect.Field` / `Method` / `Constructor`
    /// for members not listed in the pure-fold JDK table (`Field.getDeclaringClass`,
    /// `getModifiers` and `isSynthetic` of all three, `Field.set*`, typed primitive `Field.get*`, the generic types and the annotations).
    pub(crate) fn try_sandbox_member_reflection(
        &mut self,
        runtime: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() {
            return None;
        }
        if runtime.starts_with("Ljava/lang/reflect/") {
            if let Some(res) = self.annotated_element_call(name, desc, args) {
                return Some(res);
            }
        }
        let res = match (runtime, name, desc) {
            ("Ljava/lang/reflect/Field;", "getDeclaringClass", "()Ljava/lang/Class;") => (|| {
                self.charge(1)?;
                let (h, _) = self.member_arg(args)?;
                let MemberHandle::Field(f) = h else {
                    return refuse(Reason::Unmodelled, "getDeclaringClass");
                };
                Ok(Some(EvalValue::Class(Rc::from(self.desc(f.declaring)))))
            })(
            ),
            (
                "Ljava/lang/reflect/Field;"
                | "Ljava/lang/reflect/Method;"
                | "Ljava/lang/reflect/Constructor;",
                "getModifiers",
                "()I",
            ) => (|| {
                self.charge(1)?;
                let (h, _) = self.member_arg(args)?;
                Ok(Some(EvalValue::I32(member_modifiers(&h))))
            })(),
            (
                "Ljava/lang/reflect/Field;"
                | "Ljava/lang/reflect/Method;"
                | "Ljava/lang/reflect/Constructor;",
                "isSynthetic",
                "()Z",
            ) => (|| {
                self.charge(1)?;
                let (h, _) = self.member_arg(args)?;
                let synthetic = AccessFlags(member_modifiers(&h) as u32).is_synthetic();
                Ok(Some(EvalValue::boolean(synthetic)))
            })(),
            ("Ljava/lang/reflect/Field;", "getGenericType", "()Ljava/lang/reflect/Type;") => {
                (|| {
                    self.charge(1)?;
                    let MemberHandle::Field(f) = self.member_arg(args)?.0 else {
                        return refuse(Reason::Unmodelled, "getGenericType");
                    };
                    self.field_generic_type(&f).map(Some)
                })()
            }
            (
                "Ljava/lang/reflect/Method;" | "Ljava/lang/reflect/Constructor;",
                "getGenericParameterTypes",
                "()[Ljava/lang/reflect/Type;",
            )
            | (
                "Ljava/lang/reflect/Method;" | "Ljava/lang/reflect/Constructor;",
                "getTypeParameters",
                "()[Ljava/lang/reflect/TypeVariable;",
            )
            | (
                "Ljava/lang/reflect/Method;",
                "getGenericReturnType",
                "()Ljava/lang/reflect/Type;",
            ) => (|| {
                self.charge(1)?;
                let (MemberHandle::Method(m) | MemberHandle::Constructor(m)) =
                    self.member_arg(args)?.0
                else {
                    return refuse(Reason::Unmodelled, "generic types of a method");
                };
                self.method_generic_types(&m, name)
            })(),
            ("Ljava/lang/reflect/Field;", "setBoolean", "(Ljava/lang/Object;Z)V")
            | ("Ljava/lang/reflect/Field;", "setByte", "(Ljava/lang/Object;B)V")
            | ("Ljava/lang/reflect/Field;", "setShort", "(Ljava/lang/Object;S)V")
            | ("Ljava/lang/reflect/Field;", "setChar", "(Ljava/lang/Object;C)V")
            | ("Ljava/lang/reflect/Field;", "setInt", "(Ljava/lang/Object;I)V")
            | ("Ljava/lang/reflect/Field;", "setLong", "(Ljava/lang/Object;J)V")
            | ("Ljava/lang/reflect/Field;", "setFloat", "(Ljava/lang/Object;F)V")
            | ("Ljava/lang/reflect/Field;", "setDouble", "(Ljava/lang/Object;D)V") => {
                let which = name.to_owned();
                self.charge(1).and_then(|()| self.field_set(&which, args))
            }
            ("Ljava/lang/reflect/Field;", "getByte", "(Ljava/lang/Object;)B")
            | ("Ljava/lang/reflect/Field;", "getShort", "(Ljava/lang/Object;)S")
            | ("Ljava/lang/reflect/Field;", "getChar", "(Ljava/lang/Object;)C")
            | ("Ljava/lang/reflect/Field;", "getFloat", "(Ljava/lang/Object;)F")
            | ("Ljava/lang/reflect/Field;", "getDouble", "(Ljava/lang/Object;)D") => {
                let which = name.to_owned();
                self.charge(1).and_then(|()| self.field_get(&which, args))
            }
            _ => return None,
        };
        Some(self.ensure_pending_exception(runtime, name, res))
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

    /// `Class.getSuperclass()` of `class`: `null` for `Object`, an interface and a primitive
    /// class, `Object` for an array class.
    pub(super) fn superclass_of(&self, class: &str) -> EvalResult<EvalValue> {
        const OBJECT: &str = "Ljava/lang/Object;";
        if class == OBJECT || class.len() == 1 {
            return Ok(EvalValue::Null);
        }
        if class.starts_with('[') {
            return Ok(EvalValue::Class(Rc::from(OBJECT)));
        }
        let p = self.cx.program;
        let class_of = |desc: &str| EvalValue::Class(Rc::from(desc));
        if let Some(d) = p.symbols().lookup_type(class).and_then(|t| p.class_decl(t)) {
            return match d.superclass {
                _ if d.class_access.is_interface() => Ok(EvalValue::Null),
                Some(t) => Ok(class_of(self.desc(t))),
                None => refuse(Reason::Reflection, "superclass of an unknown class"),
            };
        }
        if self.proxy_interfaces(class).is_some() {
            return Ok(class_of("Ljava/lang/reflect/Proxy;"));
        }
        // A class the class set does not list, such as a hidden one.
        match crate::registry::registry().get(class) {
            Some(def) => Ok(def.superclass.map_or(EvalValue::Null, class_of)),
            None => refuse(Reason::Reflection, "superclass of an unknown class"),
        }
    }

    /// `Class.getInterfaces()` of `class`: an app's in the order its DEX file lists them, a
    /// framework class's in that of the SDK stubs, which sort them by simple name.
    pub(super) fn interfaces_of(&self, class: &str) -> EvalResult<Vec<EvalValue>> {
        let class_of = |desc: &str| EvalValue::Class(Rc::from(desc));
        if class.len() == 1 {
            return Ok(Vec::new());
        }
        if class.starts_with('[') {
            return Ok(["Ljava/lang/Cloneable;", "Ljava/io/Serializable;"]
                .map(class_of)
                .to_vec());
        }
        if let Some(list) = self.proxy_interfaces(class) {
            return Ok(list.iter().map(|i| class_of(i)).collect());
        }
        let p = self.cx.program;
        // The registry mixes other supertypes in, so it cannot tell the interfaces.
        match p.symbols().lookup_type(class).and_then(|t| p.class_decl(t)) {
            Some(d) => Ok(d
                .interfaces
                .iter()
                .map(|&t| class_of(self.desc(t)))
                .collect()),
            None => refuse(Reason::Reflection, "interfaces of an unknown class"),
        }
    }

    /// `getDeclaredConstructors()`, or with `public_only` `getConstructors()`, of `class`; none
    /// of a framework class.
    fn sandbox_class_constructors(
        &mut self,
        class: &str,
        public_only: bool,
    ) -> EvalResult<Option<EvalValue>> {
        let p = self.cx.program;
        let s = p.symbols();
        let def = s
            .lookup_type(class)
            .filter(|&t| self.is_program_class(t))
            .and_then(|t| p.class(t));
        let mut handles = Vec::new();
        for md in def.iter().flat_map(|cd| &cd.methods) {
            self.charge(1)?;
            let Some(sym) = s.get_method(md.id) else {
                continue;
            };
            if s.get_string(sym.name) != Some("<init>") || public_only && !md.access.is_public() {
                continue;
            }
            let id = self.heap.alloc(Obj::Member {
                handle: MemberHandle::Constructor(ReflectMethod {
                    declaring: sym.class,
                    home: sym.class,
                    name: "<init>".into(),
                    descriptor: s.proto_descriptor(sym.proto).into(),
                    access: md.access,
                    origin: ReflectOrigin::Program,
                    id: Some(md.id),
                }),
                accessible: false,
            })?;
            handles.push(EvalValue::Ref(id));
        }
        jdk::new_array(
            self,
            "[Ljava/lang/reflect/Constructor;",
            ArrData::L(handles),
        )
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

impl Evaluator<'_, '_> {
    /// `toString()` of a reflected member, without the `throws` clause of one that declares
    /// exceptions.
    pub(crate) fn member_text(&self, handle: &MemberHandle) -> String {
        let bits = member_modifiers(handle);
        let (mask, class, rest) = match handle {
            MemberHandle::Field(f) => {
                let name = format!("{} {{}}.{}", type_name(&f.ty), f.name);
                (0x00df, f.declaring, name)
            }
            MemberHandle::Method(m) | MemberHandle::Constructor(m) => {
                let (params, ret) =
                    dexrs_ir::split_method_descriptor(&m.descriptor).unwrap_or_default();
                let params: Vec<String> = params.iter().map(|p| type_name(p)).collect();
                let params = params.join(",");
                if &*m.name == "<init>" {
                    (0x0007, m.declaring, format!("{{}}({params})"))
                } else {
                    let text = format!("{} {{}}.{}({params})", type_name(ret), m.name);
                    (0x0d3f, m.declaring, text)
                }
            }
        };
        let mut out = String::new();
        // The order `Modifier.toString` writes them in.
        for (bit, word) in [
            (0x0001, "public "),
            (0x0004, "protected "),
            (0x0002, "private "),
            (0x0400, "abstract "),
            (0x0008, "static "),
            (0x0010, "final "),
            (0x0080, "transient "),
            (0x0040, "volatile "),
            (0x0020, "synchronized "),
            (0x0100, "native "),
            (0x0800, "strictfp "),
        ] {
            if bits & mask & bit != 0 {
                out.push_str(word);
            }
        }
        out + &rest.replacen("{}", &type_name(self.desc(class)), 1)
    }
}

/// `Class.getTypeName()` of a descriptor: `int[]`, `java.lang.String`.
pub(super) fn type_name(desc: &str) -> String {
    let element = desc.trim_start_matches('[');
    let name = match element {
        "V" => "void",
        "Z" => "boolean",
        "B" => "byte",
        "C" => "char",
        "S" => "short",
        "I" => "int",
        "J" => "long",
        "F" => "float",
        "D" => "double",
        class => class
            .strip_prefix('L')
            .and_then(|c| c.strip_suffix(';'))
            .unwrap_or(class),
    };
    name.replace('/', ".") + &"[]".repeat(desc.len() - element.len())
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

/// Whether binary name `name` is in a namespace only the boot class path defines (an app
/// cannot define classes there), so a class the class set does not list is absent from the
/// device's boot class path as far as the sandbox models it.
pub(super) fn is_boot_namespace(name: &str) -> bool {
    const BOOT: &[&str] = &[
        "android.",
        "com.android.",
        "dalvik.",
        "java.",
        "javax.",
        "libcore.",
        "sun.",
        "org.apache.harmony.",
    ];
    BOOT.iter().any(|p| name.starts_with(p))
}

/// `Method.invoke`'s result: `null` for `void`, a boxed primitive, or the reference itself.
fn box_reflective_result(
    ev: &mut Evaluator<'_, '_>,
    out: Option<EvalValue>,
    ret: &str,
) -> EvalResult<Option<EvalValue>> {
    match out {
        None => Ok(Some(EvalValue::Null)),
        Some(v) if ret.len() == 1 => {
            let (k, bits) =
                box_bits(&v, ret).ok_or(Refusal::new(Reason::Unmodelled, "result kind"))?;
            Ok(Some(EvalValue::Ref(ev.heap.alloc(Obj::Boxed(k, bits))?)))
        }
        Some(v) => Ok(Some(v)),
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
