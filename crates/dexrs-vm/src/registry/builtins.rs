//! Built-in [`ClassDef`] registrations for standard Java/Android runtime classes.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use super::{
    ClassDef, CtorDef, InstanceFieldDef, InstanceMethodDef, NativeHandle, NativeObject,
    StaticFieldDef, StaticMethodDef,
};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, Obj, ObjId};

pub static ALL_CLASSES: &[&ClassDef] = &[
    &ATOMIC_REFERENCE,
    &ATOMIC_BOOLEAN,
    &ATOMIC_INTEGER,
    &ATOMIC_LONG,
    &STRING_TOKENIZER,
    &BYTE_ORDER,
    &LOCALE,
    &KEY_STORE,
    &STRUCT_STAT,
    &STRUCT_TIMESPEC,
    &CHM_KEY_SET_VIEW,
    &UNMODIFIABLE_RA_LIST,
    &MESSAGE_DIGEST_DELEGATE,
    &RANDOM_ACCESS_FILE_TYPE,
    &FILE_CHANNEL_TYPE,
    &FILE_LOCK_TYPE,
    &GZIP_INPUT_STREAM_TYPE,
];

fn downcast_ref<T: NativeObject>(h: &NativeHandle) -> Option<std::cell::Ref<'_, T>> {
    std::cell::Ref::filter_map(h.borrow(), |o| o.as_any().downcast_ref::<T>()).ok()
}

fn downcast_mut<T: NativeObject>(h: &NativeHandle) -> Option<std::cell::RefMut<'_, T>> {
    std::cell::RefMut::filter_map(h.borrow_mut(), |o| o.as_any_mut().downcast_mut::<T>()).ok()
}

pub fn make_native<T: NativeObject>(obj: T) -> NativeHandle {
    Rc::new(RefCell::new(obj))
}

// ============================================================================
// java.util.concurrent.atomic.AtomicReference
// ============================================================================

#[derive(Debug)]
pub struct AtomicReferenceObj {
    pub value: EvalValue,
}

impl NativeObject for AtomicReferenceObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/util/concurrent/atomic/AtomicReference;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn atomic_ref_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let initial = if desc == "(Ljava/lang/Object;)V" {
        args.get(1).cloned().unwrap_or(EvalValue::Null)
    } else {
        EvalValue::Null
    };
    ev.init_native_obj(recv, make_native(AtomicReferenceObj { value: initial }))
}

fn atomic_ref_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let obj = downcast_ref::<AtomicReferenceObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicReference"))?;
    Ok(Some(obj.value.clone()))
}

fn atomic_ref_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let mut obj = downcast_mut::<AtomicReferenceObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicReference"))?;
    obj.value = args.get(1).cloned().unwrap_or(EvalValue::Null);
    Ok(None)
}

fn atomic_ref_get_and_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let mut obj = downcast_mut::<AtomicReferenceObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicReference"))?;
    let prev = std::mem::replace(
        &mut obj.value,
        args.get(1).cloned().unwrap_or(EvalValue::Null),
    );
    Ok(Some(prev))
}

fn atomic_ref_cas(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let expect = args.get(1).cloned().unwrap_or(EvalValue::Null);
    let update = args.get(2).cloned().unwrap_or(EvalValue::Null);
    let mut obj = downcast_mut::<AtomicReferenceObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicReference"))?;
    let matched = match (&obj.value, &expect) {
        (EvalValue::Null, EvalValue::Null) => true,
        (EvalValue::Ref(a), EvalValue::Ref(b)) => a == b,
        _ => false,
    };
    if matched {
        obj.value = update;
    }
    Ok(Some(EvalValue::boolean(matched)))
}

pub static ATOMIC_REFERENCE: ClassDef = ClassDef {
    desc: "Ljava/util/concurrent/atomic/AtomicReference;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &["Ljava/io/Serializable;"],
    constructible: true,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[
        CtorDef {
            desc: "()V",
            handler: atomic_ref_init,
        },
        CtorDef {
            desc: "(Ljava/lang/Object;)V",
            handler: atomic_ref_init,
        },
    ],
    static_methods: &[],
    instance_methods: &[
        InstanceMethodDef {
            name: "get",
            desc: "()Ljava/lang/Object;",
            handler: atomic_ref_get,
        },
        InstanceMethodDef {
            name: "getOpaque",
            desc: "()Ljava/lang/Object;",
            handler: atomic_ref_get,
        },
        InstanceMethodDef {
            name: "getAcquire",
            desc: "()Ljava/lang/Object;",
            handler: atomic_ref_get,
        },
        InstanceMethodDef {
            name: "getPlain",
            desc: "()Ljava/lang/Object;",
            handler: atomic_ref_get,
        },
        InstanceMethodDef {
            name: "set",
            desc: "(Ljava/lang/Object;)V",
            handler: atomic_ref_set,
        },
        InstanceMethodDef {
            name: "lazySet",
            desc: "(Ljava/lang/Object;)V",
            handler: atomic_ref_set,
        },
        InstanceMethodDef {
            name: "setOpaque",
            desc: "(Ljava/lang/Object;)V",
            handler: atomic_ref_set,
        },
        InstanceMethodDef {
            name: "setRelease",
            desc: "(Ljava/lang/Object;)V",
            handler: atomic_ref_set,
        },
        InstanceMethodDef {
            name: "setPlain",
            desc: "(Ljava/lang/Object;)V",
            handler: atomic_ref_set,
        },
        InstanceMethodDef {
            name: "getAndSet",
            desc: "(Ljava/lang/Object;)Ljava/lang/Object;",
            handler: atomic_ref_get_and_set,
        },
        InstanceMethodDef {
            name: "compareAndSet",
            desc: "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            handler: atomic_ref_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSet",
            desc: "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            handler: atomic_ref_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetPlain",
            desc: "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            handler: atomic_ref_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetAcquire",
            desc: "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            handler: atomic_ref_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetRelease",
            desc: "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            handler: atomic_ref_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetVolatile",
            desc: "(Ljava/lang/Object;Ljava/lang/Object;)Z",
            handler: atomic_ref_cas,
        },
    ],
};

// ============================================================================
// java.util.concurrent.atomic.AtomicBoolean
// ============================================================================

#[derive(Debug)]
pub struct AtomicBooleanObj {
    pub value: bool,
}

impl NativeObject for AtomicBooleanObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/util/concurrent/atomic/AtomicBoolean;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn to_java_string(&self) -> Option<String> {
        Some(if self.value { "true" } else { "false" }.to_owned())
    }
}

fn atomic_bool_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let initial = if desc == "(Z)V" {
        match args.get(1) {
            Some(EvalValue::I32(v)) => *v != 0,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "AtomicBoolean.<init>"),
            _ => return refuse(Reason::Unmodelled, "AtomicBoolean.<init>"),
        }
    } else {
        false
    };
    ev.init_native_obj(recv, make_native(AtomicBooleanObj { value: initial }))
}

fn atomic_bool_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let v = downcast_ref::<AtomicBooleanObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicBoolean"))?
        .value;
    Ok(Some(EvalValue::boolean(v)))
}

fn atomic_bool_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let v = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0) != 0;
    downcast_mut::<AtomicBooleanObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicBoolean"))?
        .value = v;
    Ok(None)
}

fn atomic_bool_get_and_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let v = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0) != 0;
    let mut obj = downcast_mut::<AtomicBooleanObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicBoolean"))?;
    let prev = obj.value;
    obj.value = v;
    Ok(Some(EvalValue::boolean(prev)))
}

fn atomic_bool_cas(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let expect = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0) != 0;
    let update = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0) != 0;
    let mut obj = downcast_mut::<AtomicBooleanObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicBoolean"))?;
    let matched = obj.value == expect;
    if matched {
        obj.value = update;
    }
    Ok(Some(EvalValue::boolean(matched)))
}

fn native_to_string(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let s = h.borrow().to_java_string().unwrap_or_default();
    ev.alloc_str(&s).map(Some)
}

pub static ATOMIC_BOOLEAN: ClassDef = ClassDef {
    desc: "Ljava/util/concurrent/atomic/AtomicBoolean;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &["Ljava/io/Serializable;"],
    constructible: true,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[
        CtorDef {
            desc: "()V",
            handler: atomic_bool_init,
        },
        CtorDef {
            desc: "(Z)V",
            handler: atomic_bool_init,
        },
    ],
    static_methods: &[],
    instance_methods: &[
        InstanceMethodDef {
            name: "get",
            desc: "()Z",
            handler: atomic_bool_get,
        },
        InstanceMethodDef {
            name: "getOpaque",
            desc: "()Z",
            handler: atomic_bool_get,
        },
        InstanceMethodDef {
            name: "getAcquire",
            desc: "()Z",
            handler: atomic_bool_get,
        },
        InstanceMethodDef {
            name: "getPlain",
            desc: "()Z",
            handler: atomic_bool_get,
        },
        InstanceMethodDef {
            name: "set",
            desc: "(Z)V",
            handler: atomic_bool_set,
        },
        InstanceMethodDef {
            name: "lazySet",
            desc: "(Z)V",
            handler: atomic_bool_set,
        },
        InstanceMethodDef {
            name: "setOpaque",
            desc: "(Z)V",
            handler: atomic_bool_set,
        },
        InstanceMethodDef {
            name: "setRelease",
            desc: "(Z)V",
            handler: atomic_bool_set,
        },
        InstanceMethodDef {
            name: "setPlain",
            desc: "(Z)V",
            handler: atomic_bool_set,
        },
        InstanceMethodDef {
            name: "getAndSet",
            desc: "(Z)Z",
            handler: atomic_bool_get_and_set,
        },
        InstanceMethodDef {
            name: "compareAndSet",
            desc: "(ZZ)Z",
            handler: atomic_bool_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSet",
            desc: "(ZZ)Z",
            handler: atomic_bool_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetPlain",
            desc: "(ZZ)Z",
            handler: atomic_bool_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetAcquire",
            desc: "(ZZ)Z",
            handler: atomic_bool_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetRelease",
            desc: "(ZZ)Z",
            handler: atomic_bool_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetVolatile",
            desc: "(ZZ)Z",
            handler: atomic_bool_cas,
        },
        InstanceMethodDef {
            name: "toString",
            desc: "()Ljava/lang/String;",
            handler: native_to_string,
        },
    ],
};

// ============================================================================
// java.util.concurrent.atomic.AtomicInteger
// ============================================================================

#[derive(Debug)]
pub struct AtomicIntegerObj {
    pub value: i32,
}

impl NativeObject for AtomicIntegerObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/util/concurrent/atomic/AtomicInteger;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn to_java_string(&self) -> Option<String> {
        Some(self.value.to_string())
    }
}

fn atomic_int_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let initial = if desc == "(I)V" {
        match args.get(1) {
            Some(EvalValue::I32(v)) => *v,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "AtomicInteger.<init>"),
            _ => return refuse(Reason::Unmodelled, "AtomicInteger.<init>"),
        }
    } else {
        0
    };
    ev.init_native_obj(recv, make_native(AtomicIntegerObj { value: initial }))
}

fn atomic_int_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let v = downcast_ref::<AtomicIntegerObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicInteger"))?
        .value;
    Ok(Some(if desc == "()J" {
        EvalValue::I64(i64::from(v))
    } else {
        EvalValue::I32(v)
    }))
}

fn atomic_int_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let v = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0);
    downcast_mut::<AtomicIntegerObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicInteger"))?
        .value = v;
    Ok(None)
}

fn atomic_int_get_and_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let v = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0);
    let mut obj = downcast_mut::<AtomicIntegerObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicInteger"))?;
    let prev = obj.value;
    obj.value = v;
    Ok(Some(EvalValue::I32(prev)))
}

fn atomic_int_add(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let delta = if name.contains("Increment") || name.contains("increment") {
        1
    } else if name.contains("Decrement") || name.contains("decrement") {
        -1
    } else {
        args.get(1).and_then(EvalValue::as_i32).unwrap_or(0)
    };
    let ret_prev = name.starts_with("getAnd");
    let mut obj = downcast_mut::<AtomicIntegerObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicInteger"))?;
    let prev = obj.value;
    let next = prev.wrapping_add(delta);
    obj.value = next;
    Ok(Some(EvalValue::I32(if ret_prev { prev } else { next })))
}

fn atomic_int_cas(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let expect = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0);
    let update = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
    let mut obj = downcast_mut::<AtomicIntegerObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicInteger"))?;
    let matched = obj.value == expect;
    if matched {
        obj.value = update;
    }
    Ok(Some(EvalValue::boolean(matched)))
}

pub static ATOMIC_INTEGER: ClassDef = ClassDef {
    desc: "Ljava/util/concurrent/atomic/AtomicInteger;",
    superclass: Some("Ljava/lang/Number;"),
    interfaces: &["Ljava/io/Serializable;"],
    constructible: true,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[
        CtorDef {
            desc: "()V",
            handler: atomic_int_init,
        },
        CtorDef {
            desc: "(I)V",
            handler: atomic_int_init,
        },
    ],
    static_methods: &[],
    instance_methods: &[
        InstanceMethodDef {
            name: "get",
            desc: "()I",
            handler: atomic_int_get,
        },
        InstanceMethodDef {
            name: "getOpaque",
            desc: "()I",
            handler: atomic_int_get,
        },
        InstanceMethodDef {
            name: "getAcquire",
            desc: "()I",
            handler: atomic_int_get,
        },
        InstanceMethodDef {
            name: "getPlain",
            desc: "()I",
            handler: atomic_int_get,
        },
        InstanceMethodDef {
            name: "intValue",
            desc: "()I",
            handler: atomic_int_get,
        },
        InstanceMethodDef {
            name: "longValue",
            desc: "()J",
            handler: atomic_int_get,
        },
        InstanceMethodDef {
            name: "set",
            desc: "(I)V",
            handler: atomic_int_set,
        },
        InstanceMethodDef {
            name: "lazySet",
            desc: "(I)V",
            handler: atomic_int_set,
        },
        InstanceMethodDef {
            name: "setOpaque",
            desc: "(I)V",
            handler: atomic_int_set,
        },
        InstanceMethodDef {
            name: "setRelease",
            desc: "(I)V",
            handler: atomic_int_set,
        },
        InstanceMethodDef {
            name: "setPlain",
            desc: "(I)V",
            handler: atomic_int_set,
        },
        InstanceMethodDef {
            name: "getAndSet",
            desc: "(I)I",
            handler: atomic_int_get_and_set,
        },
        InstanceMethodDef {
            name: "getAndIncrement",
            desc: "()I",
            handler: atomic_int_add,
        },
        InstanceMethodDef {
            name: "incrementAndGet",
            desc: "()I",
            handler: atomic_int_add,
        },
        InstanceMethodDef {
            name: "getAndDecrement",
            desc: "()I",
            handler: atomic_int_add,
        },
        InstanceMethodDef {
            name: "decrementAndGet",
            desc: "()I",
            handler: atomic_int_add,
        },
        InstanceMethodDef {
            name: "getAndAdd",
            desc: "(I)I",
            handler: atomic_int_add,
        },
        InstanceMethodDef {
            name: "addAndGet",
            desc: "(I)I",
            handler: atomic_int_add,
        },
        InstanceMethodDef {
            name: "compareAndSet",
            desc: "(II)Z",
            handler: atomic_int_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSet",
            desc: "(II)Z",
            handler: atomic_int_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetPlain",
            desc: "(II)Z",
            handler: atomic_int_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetAcquire",
            desc: "(II)Z",
            handler: atomic_int_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetRelease",
            desc: "(II)Z",
            handler: atomic_int_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetVolatile",
            desc: "(II)Z",
            handler: atomic_int_cas,
        },
        InstanceMethodDef {
            name: "toString",
            desc: "()Ljava/lang/String;",
            handler: native_to_string,
        },
    ],
};

// ============================================================================
// java.util.concurrent.atomic.AtomicLong
// ============================================================================

#[derive(Debug)]
pub struct AtomicLongObj {
    pub value: i64,
}

impl NativeObject for AtomicLongObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/util/concurrent/atomic/AtomicLong;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn to_java_string(&self) -> Option<String> {
        Some(self.value.to_string())
    }
}

fn atomic_long_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let initial = if desc == "(J)V" {
        match args.get(1) {
            Some(EvalValue::I64(v)) => *v,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "AtomicLong.<init>"),
            _ => return refuse(Reason::Unmodelled, "AtomicLong.<init>"),
        }
    } else {
        0
    };
    ev.init_native_obj(recv, make_native(AtomicLongObj { value: initial }))
}

fn atomic_long_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let v = downcast_ref::<AtomicLongObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicLong"))?
        .value;
    Ok(Some(if desc == "()I" {
        EvalValue::I32(v as i32)
    } else {
        EvalValue::I64(v)
    }))
}

fn atomic_long_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let Some(EvalValue::I64(v)) = args.get(1) else {
        return refuse(Reason::Unmodelled, "AtomicLong.set");
    };
    let v = *v;
    downcast_mut::<AtomicLongObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicLong"))?
        .value = v;
    Ok(None)
}

fn atomic_long_get_and_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let Some(EvalValue::I64(v)) = args.get(1) else {
        return refuse(Reason::Unmodelled, "AtomicLong.getAndSet");
    };
    let v = *v;
    let mut obj = downcast_mut::<AtomicLongObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicLong"))?;
    let prev = obj.value;
    obj.value = v;
    Ok(Some(EvalValue::I64(prev)))
}

fn atomic_long_add(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let delta = if name.contains("Increment") || name.contains("increment") {
        1i64
    } else if name.contains("Decrement") || name.contains("decrement") {
        -1i64
    } else if let Some(EvalValue::I64(d)) = args.get(1) {
        *d
    } else {
        return refuse(Reason::Unmodelled, "AtomicLong.add");
    };
    let ret_prev = name.starts_with("getAnd");
    let mut obj = downcast_mut::<AtomicLongObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicLong"))?;
    let prev = obj.value;
    let next = prev.wrapping_add(delta);
    obj.value = next;
    Ok(Some(EvalValue::I64(if ret_prev { prev } else { next })))
}

fn atomic_long_cas(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let (Some(EvalValue::I64(expect)), Some(EvalValue::I64(update))) = (args.get(1), args.get(2))
    else {
        return refuse(Reason::Unmodelled, "AtomicLong.compareAndSet");
    };
    let mut obj = downcast_mut::<AtomicLongObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not AtomicLong"))?;
    let matched = obj.value == *expect;
    if matched {
        obj.value = *update;
    }
    Ok(Some(EvalValue::boolean(matched)))
}

pub static ATOMIC_LONG: ClassDef = ClassDef {
    desc: "Ljava/util/concurrent/atomic/AtomicLong;",
    superclass: Some("Ljava/lang/Number;"),
    interfaces: &["Ljava/io/Serializable;"],
    constructible: true,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[
        CtorDef {
            desc: "()V",
            handler: atomic_long_init,
        },
        CtorDef {
            desc: "(J)V",
            handler: atomic_long_init,
        },
    ],
    static_methods: &[],
    instance_methods: &[
        InstanceMethodDef {
            name: "get",
            desc: "()J",
            handler: atomic_long_get,
        },
        InstanceMethodDef {
            name: "getOpaque",
            desc: "()J",
            handler: atomic_long_get,
        },
        InstanceMethodDef {
            name: "getAcquire",
            desc: "()J",
            handler: atomic_long_get,
        },
        InstanceMethodDef {
            name: "getPlain",
            desc: "()J",
            handler: atomic_long_get,
        },
        InstanceMethodDef {
            name: "longValue",
            desc: "()J",
            handler: atomic_long_get,
        },
        InstanceMethodDef {
            name: "intValue",
            desc: "()I",
            handler: atomic_long_get,
        },
        InstanceMethodDef {
            name: "set",
            desc: "(J)V",
            handler: atomic_long_set,
        },
        InstanceMethodDef {
            name: "lazySet",
            desc: "(J)V",
            handler: atomic_long_set,
        },
        InstanceMethodDef {
            name: "setOpaque",
            desc: "(J)V",
            handler: atomic_long_set,
        },
        InstanceMethodDef {
            name: "setRelease",
            desc: "(J)V",
            handler: atomic_long_set,
        },
        InstanceMethodDef {
            name: "setPlain",
            desc: "(J)V",
            handler: atomic_long_set,
        },
        InstanceMethodDef {
            name: "getAndSet",
            desc: "(J)J",
            handler: atomic_long_get_and_set,
        },
        InstanceMethodDef {
            name: "getAndIncrement",
            desc: "()J",
            handler: atomic_long_add,
        },
        InstanceMethodDef {
            name: "incrementAndGet",
            desc: "()J",
            handler: atomic_long_add,
        },
        InstanceMethodDef {
            name: "getAndDecrement",
            desc: "()J",
            handler: atomic_long_add,
        },
        InstanceMethodDef {
            name: "decrementAndGet",
            desc: "()J",
            handler: atomic_long_add,
        },
        InstanceMethodDef {
            name: "getAndAdd",
            desc: "(J)J",
            handler: atomic_long_add,
        },
        InstanceMethodDef {
            name: "addAndGet",
            desc: "(J)J",
            handler: atomic_long_add,
        },
        InstanceMethodDef {
            name: "compareAndSet",
            desc: "(JJ)Z",
            handler: atomic_long_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSet",
            desc: "(JJ)Z",
            handler: atomic_long_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetPlain",
            desc: "(JJ)Z",
            handler: atomic_long_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetAcquire",
            desc: "(JJ)Z",
            handler: atomic_long_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetRelease",
            desc: "(JJ)Z",
            handler: atomic_long_cas,
        },
        InstanceMethodDef {
            name: "weakCompareAndSetVolatile",
            desc: "(JJ)Z",
            handler: atomic_long_cas,
        },
        InstanceMethodDef {
            name: "toString",
            desc: "()Ljava/lang/String;",
            handler: native_to_string,
        },
    ],
};

// ============================================================================
// java.util.StringTokenizer
// ============================================================================

#[derive(Debug)]
pub struct StringTokenizerObj {
    pub text: Vec<u16>,
    pub delims: Vec<u16>,
    pub return_delims: bool,
    pub pos: usize,
}

impl NativeObject for StringTokenizerObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/util/StringTokenizer;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn st_skip(text: &[u16], delims: &[u16], return_delims: bool, mut pos: usize) -> usize {
    if return_delims {
        return pos;
    }
    while let Some(ch) = text.get(pos) {
        if !delims.contains(ch) {
            break;
        }
        pos += 1;
    }
    pos
}

fn st_scan(text: &[u16], delims: &[u16], return_delims: bool, start: usize) -> usize {
    let Some(first) = text.get(start) else {
        return start;
    };
    if return_delims && delims.contains(first) {
        return start + 1;
    }
    let mut pos = start;
    while let Some(ch) = text.get(pos) {
        if delims.contains(ch) {
            break;
        }
        pos += 1;
    }
    pos
}

fn st_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let text_val = args.get(1).cloned().unwrap_or(EvalValue::Null);
    let text = match ev.heap.str_of(&text_val) {
        Ok(Some(u)) => u.to_vec(),
        Ok(None) => {
            return ev.throw_runtime::<()>(
                "Ljava/lang/NullPointerException;",
                None,
                "StringTokenizer(null)",
            );
        }
        Err(_) => return refuse(Reason::Opaque, "StringTokenizer opaque text"),
    };
    let (delims, return_delims) = match desc {
        "(Ljava/lang/String;)V" => (" \t\n\r\x0C".encode_utf16().collect::<Vec<u16>>(), false),
        "(Ljava/lang/String;Ljava/lang/String;)V" => {
            let d = match ev.heap.str_of(args.get(2).unwrap_or(&EvalValue::Null)) {
                Ok(Some(u)) => u.to_vec(),
                Ok(None) => Vec::new(),
                Err(_) => return refuse(Reason::Opaque, "StringTokenizer opaque delims"),
            };
            (d, false)
        }
        "(Ljava/lang/String;Ljava/lang/String;Z)V" => {
            let d = match ev.heap.str_of(args.get(2).unwrap_or(&EvalValue::Null)) {
                Ok(Some(u)) => u.to_vec(),
                Ok(None) => Vec::new(),
                Err(_) => return refuse(Reason::Opaque, "StringTokenizer opaque delims"),
            };
            let rd = args.get(3).and_then(EvalValue::as_i32).unwrap_or(0) != 0;
            (d, rd)
        }
        _ => return refuse(Reason::Unmodelled, "StringTokenizer.<init>"),
    };
    ev.init_native_obj(
        recv,
        make_native(StringTokenizerObj {
            text,
            delims,
            return_delims,
            pos: 0,
        }),
    )
}

fn st_has_more(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let obj = downcast_ref::<StringTokenizerObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not StringTokenizer"))?;
    let has = st_skip(&obj.text, &obj.delims, obj.return_delims, obj.pos) < obj.text.len();
    Ok(Some(EvalValue::boolean(has)))
}

fn st_next(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let new_delims = if desc == "(Ljava/lang/String;)Ljava/lang/String;" {
        match ev.heap.str_of(args.get(1).unwrap_or(&EvalValue::Null)) {
            Ok(Some(u)) => Some(u.to_vec()),
            Ok(None) => Some(Vec::new()),
            Err(_) => return refuse(Reason::Opaque, "StringTokenizer opaque delims"),
        }
    } else {
        None
    };
    let tok = {
        let mut obj = downcast_mut::<StringTokenizerObj>(h).ok_or_else(|| {
            crate::refusal::Refusal::new(Reason::Unmodelled, "not StringTokenizer")
        })?;
        if let Some(nd) = new_delims {
            obj.delims = nd;
        }
        let start = st_skip(&obj.text, &obj.delims, obj.return_delims, obj.pos);
        if start >= obj.text.len() {
            obj.pos = start;
            None
        } else {
            let end = st_scan(&obj.text, &obj.delims, obj.return_delims, start);
            obj.pos = end;
            obj.text.get(start..end).map(<[u16]>::to_vec)
        }
    };
    match tok {
        Some(units) => {
            let id = ev.heap.alloc(Obj::Str(Rc::from(units)))?;
            Ok(Some(EvalValue::Ref(id)))
        }
        None => ev.throw_runtime(
            "Ljava/util/NoSuchElementException;",
            None,
            "StringTokenizer.nextToken",
        ),
    }
}

fn st_count(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let obj = downcast_ref::<StringTokenizerObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not StringTokenizer"))?;
    let mut cur = obj.pos;
    let mut n: i32 = 0;
    while cur < obj.text.len() {
        cur = st_skip(&obj.text, &obj.delims, obj.return_delims, cur);
        if cur >= obj.text.len() {
            break;
        }
        cur = st_scan(&obj.text, &obj.delims, obj.return_delims, cur);
        n = n.saturating_add(1);
    }
    Ok(Some(EvalValue::I32(n)))
}

pub static STRING_TOKENIZER: ClassDef = ClassDef {
    desc: "Ljava/util/StringTokenizer;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &["Ljava/util/Enumeration;"],
    constructible: true,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[
        CtorDef {
            desc: "(Ljava/lang/String;)V",
            handler: st_init,
        },
        CtorDef {
            desc: "(Ljava/lang/String;Ljava/lang/String;)V",
            handler: st_init,
        },
        CtorDef {
            desc: "(Ljava/lang/String;Ljava/lang/String;Z)V",
            handler: st_init,
        },
    ],
    static_methods: &[],
    instance_methods: &[
        InstanceMethodDef {
            name: "hasMoreTokens",
            desc: "()Z",
            handler: st_has_more,
        },
        InstanceMethodDef {
            name: "hasMoreElements",
            desc: "()Z",
            handler: st_has_more,
        },
        InstanceMethodDef {
            name: "nextToken",
            desc: "()Ljava/lang/String;",
            handler: st_next,
        },
        InstanceMethodDef {
            name: "nextToken",
            desc: "(Ljava/lang/String;)Ljava/lang/String;",
            handler: st_next,
        },
        InstanceMethodDef {
            name: "nextElement",
            desc: "()Ljava/lang/Object;",
            handler: st_next,
        },
        InstanceMethodDef {
            name: "countTokens",
            desc: "()I",
            handler: st_count,
        },
    ],
};

// ============================================================================
// java.nio.ByteOrder
// ============================================================================

#[derive(Debug)]
pub struct ByteOrderObj {
    pub little_endian: bool,
}

impl NativeObject for ByteOrderObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/nio/ByteOrder;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn to_java_string(&self) -> Option<String> {
        Some(
            if self.little_endian {
                "LITTLE_ENDIAN"
            } else {
                "BIG_ENDIAN"
            }
            .to_owned(),
        )
    }
}

fn bo_sget(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    ev.byte_order_singleton(name == "LITTLE_ENDIAN")
}

fn bo_native_order(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    ev.byte_order_singleton(true).map(Some)
}

pub static BYTE_ORDER: ClassDef = ClassDef {
    desc: "Ljava/nio/ByteOrder;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &[],
    constructible: false,
    static_fields: &[
        StaticFieldDef {
            name: "LITTLE_ENDIAN",
            ty: "Ljava/nio/ByteOrder;",
            handler: bo_sget,
        },
        StaticFieldDef {
            name: "BIG_ENDIAN",
            ty: "Ljava/nio/ByteOrder;",
            handler: bo_sget,
        },
    ],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[StaticMethodDef {
        name: "nativeOrder",
        desc: "()Ljava/nio/ByteOrder;",
        handler: bo_native_order,
    }],
    instance_methods: &[InstanceMethodDef {
        name: "toString",
        desc: "()Ljava/lang/String;",
        handler: native_to_string,
    }],
};

// ============================================================================
// java.util.Locale
// ============================================================================

#[derive(Debug)]
pub struct LocaleObj {
    pub language: String,
    pub country: String,
}

impl NativeObject for LocaleObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/util/Locale;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn to_java_string(&self) -> Option<String> {
        Some(if self.country.is_empty() {
            self.language.clone()
        } else {
            format!("{}_{}", self.language, self.country)
        })
    }
    fn java_equals(&self, other: &dyn NativeObject) -> Option<bool> {
        other
            .as_any()
            .downcast_ref::<LocaleObj>()
            .map(|o| self.language == o.language && self.country == o.country)
    }
}

fn locale_sget(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let (language, country) = match name {
        "US" => ("en", "US"),
        "ENGLISH" => ("en", ""),
        _ => ("", ""),
    };
    ev.alloc_native(make_native(LocaleObj {
        language: language.to_owned(),
        country: country.to_owned(),
    }))
}

fn locale_get_default(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    ev.alloc_native(make_native(LocaleObj {
        language: "en".to_owned(),
        country: "US".to_owned(),
    }))
    .map(Some)
}

fn locale_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let lang = ev.read_str_req(args.get(1).unwrap_or(&EvalValue::Null), "Locale(null)")?;
    let country = if desc == "(Ljava/lang/String;)V" {
        String::new()
    } else {
        ev.read_str_req(args.get(2).unwrap_or(&EvalValue::Null), "Locale(null)")?
    };
    ev.init_native_obj(
        recv,
        make_native(LocaleObj {
            language: lang.to_ascii_lowercase(),
            country: country.to_ascii_uppercase(),
        }),
    )
}

fn locale_member(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let s = {
        let obj = downcast_ref::<LocaleObj>(h)
            .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not Locale"))?;
        match name {
            "getLanguage" => obj.language.clone(),
            "getCountry" => obj.country.clone(),
            "toLanguageTag" => {
                if obj.language.is_empty() {
                    "und".to_owned()
                } else if obj.country.is_empty() {
                    obj.language.clone()
                } else {
                    format!("{}-{}", obj.language, obj.country)
                }
            }
            _ => obj.to_java_string().unwrap_or_default(),
        }
    };
    ev.alloc_str(&s).map(Some)
}

pub static LOCALE: ClassDef = ClassDef {
    desc: "Ljava/util/Locale;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &["Ljava/lang/Cloneable;", "Ljava/io/Serializable;"],
    constructible: true,
    static_fields: &[
        StaticFieldDef {
            name: "US",
            ty: "Ljava/util/Locale;",
            handler: locale_sget,
        },
        StaticFieldDef {
            name: "ENGLISH",
            ty: "Ljava/util/Locale;",
            handler: locale_sget,
        },
        StaticFieldDef {
            name: "ROOT",
            ty: "Ljava/util/Locale;",
            handler: locale_sget,
        },
    ],
    instance_fields: &[],
    ctors: &[
        CtorDef {
            desc: "(Ljava/lang/String;)V",
            handler: locale_init,
        },
        CtorDef {
            desc: "(Ljava/lang/String;Ljava/lang/String;)V",
            handler: locale_init,
        },
        CtorDef {
            desc: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            handler: locale_init,
        },
    ],
    static_methods: &[StaticMethodDef {
        name: "getDefault",
        desc: "()Ljava/util/Locale;",
        handler: locale_get_default,
    }],
    instance_methods: &[
        InstanceMethodDef {
            name: "getLanguage",
            desc: "()Ljava/lang/String;",
            handler: locale_member,
        },
        InstanceMethodDef {
            name: "getCountry",
            desc: "()Ljava/lang/String;",
            handler: locale_member,
        },
        InstanceMethodDef {
            name: "toString",
            desc: "()Ljava/lang/String;",
            handler: locale_member,
        },
        InstanceMethodDef {
            name: "toLanguageTag",
            desc: "()Ljava/lang/String;",
            handler: locale_member,
        },
    ],
};

// ============================================================================
// java.security.KeyStore
// ============================================================================

#[derive(Debug)]
pub struct KeyStoreObj {
    pub kind: String,
    pub loaded: bool,
}

impl NativeObject for KeyStoreObj {
    fn class_desc(&self) -> &'static str {
        "Ljava/security/KeyStore;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn ks_get_instance(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let kind = ev.read_str_req(
        args.first().unwrap_or(&EvalValue::Null),
        "KeyStore.getInstance(null)",
    )?;
    ev.alloc_native(make_native(KeyStoreObj {
        kind,
        loaded: false,
    }))
    .map(Some)
}

fn ks_load(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    if let Some(mut obj) = downcast_mut::<KeyStoreObj>(h) {
        obj.loaded = true;
    }
    Ok(None)
}

fn ks_false(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    Ok(Some(EvalValue::boolean(false)))
}

fn ks_null(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    Ok(Some(EvalValue::Null))
}

fn ks_void(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    Ok(None)
}

fn ks_zero(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    Ok(Some(EvalValue::I32(0)))
}

fn ks_aliases(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    ev.alloc_android_obj(
        "Ljava/util/Enumeration;",
        AndroidObj::StringEnumeration {
            items: Rc::from([] as [String; 0]),
            idx: 0,
        },
    )
    .map(Some)
}

fn ks_get_type(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let kind = downcast_ref::<KeyStoreObj>(h)
        .map_or_else(|| "AndroidKeyStore".to_owned(), |o| o.kind.clone());
    ev.alloc_str(&kind).map(Some)
}

pub static KEY_STORE: ClassDef = ClassDef {
    desc: "Ljava/security/KeyStore;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &[],
    constructible: false,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[
        StaticMethodDef {
            name: "getInstance",
            desc: "(Ljava/lang/String;)Ljava/security/KeyStore;",
            handler: ks_get_instance,
        },
        StaticMethodDef {
            name: "getInstance",
            desc: "(Ljava/lang/String;Ljava/lang/String;)Ljava/security/KeyStore;",
            handler: ks_get_instance,
        },
    ],
    instance_methods: &[
        InstanceMethodDef {
            name: "load",
            desc: "(Ljava/io/InputStream;[C)V",
            handler: ks_load,
        },
        InstanceMethodDef {
            name: "load",
            desc: "(Ljava/security/KeyStore$LoadStoreParameter;)V",
            handler: ks_load,
        },
        InstanceMethodDef {
            name: "containsAlias",
            desc: "(Ljava/lang/String;)Z",
            handler: ks_false,
        },
        InstanceMethodDef {
            name: "isKeyEntry",
            desc: "(Ljava/lang/String;)Z",
            handler: ks_false,
        },
        InstanceMethodDef {
            name: "isCertificateEntry",
            desc: "(Ljava/lang/String;)Z",
            handler: ks_false,
        },
        InstanceMethodDef {
            name: "getKey",
            desc: "(Ljava/lang/String;[C)Ljava/security/Key;",
            handler: ks_null,
        },
        InstanceMethodDef {
            name: "getCertificate",
            desc: "(Ljava/lang/String;)Ljava/security/cert/Certificate;",
            handler: ks_null,
        },
        InstanceMethodDef {
            name: "getEntry",
            desc: "(Ljava/lang/String;Ljava/security/KeyStore$ProtectionParameter;)Ljava/security/KeyStore$Entry;",
            handler: ks_null,
        },
        InstanceMethodDef {
            name: "deleteEntry",
            desc: "(Ljava/lang/String;)V",
            handler: ks_void,
        },
        InstanceMethodDef {
            name: "aliases",
            desc: "()Ljava/util/Enumeration;",
            handler: ks_aliases,
        },
        InstanceMethodDef {
            name: "size",
            desc: "()I",
            handler: ks_zero,
        },
        InstanceMethodDef {
            name: "getType",
            desc: "()Ljava/lang/String;",
            handler: ks_get_type,
        },
    ],
};

// ============================================================================
// android.system.StructStat & android.system.StructTimespec
// ============================================================================

#[derive(Debug)]
pub struct StructStatObj {
    pub size: i64,
    pub mode: i32,
    pub mtime: i64,
    pub uid: i32,
    pub gid: i32,
    pub ino: i64,
    pub dev: i64,
}

impl NativeObject for StructStatObj {
    fn class_desc(&self) -> &'static str {
        "Landroid/system/StructStat;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Debug)]
pub struct StructTimespecObj {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}

impl NativeObject for StructTimespecObj {
    fn class_desc(&self) -> &'static str {
        "Landroid/system/StructTimespec;"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn stat_iget(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    name: &str,
    _: &str,
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let (size, mode, mtime, uid, gid, ino, dev) = {
        let s = downcast_ref::<StructStatObj>(h)
            .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not StructStat"))?;
        (s.size, s.mode, s.mtime, s.uid, s.gid, s.ino, s.dev)
    };
    match name {
        "st_size" => Ok(Some(EvalValue::I64(size))),
        "st_mode" => Ok(Some(EvalValue::I32(mode))),
        "st_mtime" | "st_atime" | "st_ctime" => Ok(Some(EvalValue::I64(mtime))),
        "st_uid" => Ok(Some(EvalValue::I32(uid))),
        "st_gid" => Ok(Some(EvalValue::I32(gid))),
        "st_ino" => Ok(Some(EvalValue::I64(ino))),
        "st_dev" => Ok(Some(EvalValue::I64(dev))),
        "st_mtim" | "st_atim" | "st_ctim" => ev
            .alloc_native(make_native(StructTimespecObj {
                tv_sec: mtime,
                tv_nsec: 0,
            }))
            .map(Some),
        _ => Ok(None),
    }
}

fn timespec_iget(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    name: &str,
    _: &str,
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let s = downcast_ref::<StructTimespecObj>(h)
        .ok_or_else(|| crate::refusal::Refusal::new(Reason::Unmodelled, "not StructTimespec"))?;
    match name {
        "tv_sec" => Ok(Some(EvalValue::I64(s.tv_sec))),
        "tv_nsec" => Ok(Some(EvalValue::I64(s.tv_nsec))),
        _ => Ok(None),
    }
}

pub static STRUCT_STAT: ClassDef = ClassDef {
    desc: "Landroid/system/StructStat;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &[],
    constructible: false,
    static_fields: &[],
    instance_fields: &[
        InstanceFieldDef {
            name: "st_size",
            ty: "J",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_mode",
            ty: "I",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_mtime",
            ty: "J",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_atime",
            ty: "J",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_ctime",
            ty: "J",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_uid",
            ty: "I",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_gid",
            ty: "I",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_ino",
            ty: "J",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_dev",
            ty: "J",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_mtim",
            ty: "Landroid/system/StructTimespec;",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_atim",
            ty: "Landroid/system/StructTimespec;",
            handler: stat_iget,
        },
        InstanceFieldDef {
            name: "st_ctim",
            ty: "Landroid/system/StructTimespec;",
            handler: stat_iget,
        },
    ],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

pub static STRUCT_TIMESPEC: ClassDef = ClassDef {
    desc: "Landroid/system/StructTimespec;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &["Ljava/lang/Comparable;"],
    constructible: false,
    static_fields: &[],
    instance_fields: &[
        InstanceFieldDef {
            name: "tv_sec",
            ty: "J",
            handler: timespec_iget,
        },
        InstanceFieldDef {
            name: "tv_nsec",
            ty: "J",
            handler: timespec_iget,
        },
    ],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

// ============================================================================
// Pure type-hierarchy registrations (zero boilerplate)
// ============================================================================

pub static CHM_KEY_SET_VIEW: ClassDef = ClassDef {
    desc: "Ljava/util/concurrent/ConcurrentHashMap$KeySetView;",
    superclass: Some("Ljava/util/AbstractSet;"),
    interfaces: &[
        "Ljava/util/AbstractCollection;",
        "Ljava/util/Set;",
        "Ljava/util/Collection;",
        "Ljava/lang/Iterable;",
        "Ljava/io/Serializable;",
    ],
    constructible: false,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

pub static UNMODIFIABLE_RA_LIST: ClassDef = ClassDef {
    desc: "Ljava/util/Collections$UnmodifiableRandomAccessList;",
    superclass: Some("Ljava/util/AbstractList;"),
    interfaces: &[
        "Ljava/util/AbstractCollection;",
        "Ljava/util/List;",
        "Ljava/util/Collection;",
        "Ljava/lang/Iterable;",
        "Ljava/util/RandomAccess;",
        "Ljava/io/Serializable;",
    ],
    constructible: false,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

pub static MESSAGE_DIGEST_DELEGATE: ClassDef = ClassDef {
    desc: "Ljava/security/MessageDigest$Delegate;",
    superclass: Some("Ljava/security/MessageDigest;"),
    interfaces: &["Ljava/security/MessageDigestSpi;"],
    constructible: false,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

pub static RANDOM_ACCESS_FILE_TYPE: ClassDef = ClassDef {
    desc: "Ljava/io/RandomAccessFile;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &[
        "Ljava/io/DataOutput;",
        "Ljava/io/DataInput;",
        "Ljava/io/Closeable;",
        "Ljava/lang/AutoCloseable;",
    ],
    constructible: true,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

pub static FILE_CHANNEL_TYPE: ClassDef = ClassDef {
    desc: "Ljava/nio/channels/FileChannel;",
    superclass: Some("Ljava/nio/channels/spi/AbstractInterruptibleChannel;"),
    interfaces: &[
        "Ljava/nio/channels/SeekableByteChannel;",
        "Ljava/nio/channels/ByteChannel;",
        "Ljava/nio/channels/ReadableByteChannel;",
        "Ljava/nio/channels/WritableByteChannel;",
        "Ljava/nio/channels/GatheringByteChannel;",
        "Ljava/nio/channels/ScatteringByteChannel;",
        "Ljava/nio/channels/InterruptibleChannel;",
        "Ljava/nio/channels/Channel;",
        "Ljava/io/Closeable;",
        "Ljava/lang/AutoCloseable;",
    ],
    constructible: false,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

pub static FILE_LOCK_TYPE: ClassDef = ClassDef {
    desc: "Ljava/nio/channels/FileLock;",
    superclass: Some("Ljava/lang/Object;"),
    interfaces: &["Ljava/lang/AutoCloseable;"],
    constructible: false,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};

pub static GZIP_INPUT_STREAM_TYPE: ClassDef = ClassDef {
    desc: "Ljava/util/zip/GZIPInputStream;",
    superclass: Some("Ljava/util/zip/InflaterInputStream;"),
    interfaces: &[
        "Ljava/io/FilterInputStream;",
        "Ljava/io/InputStream;",
        "Ljava/io/Closeable;",
        "Ljava/lang/AutoCloseable;",
    ],
    constructible: true,
    static_fields: &[],
    instance_fields: &[],
    ctors: &[],
    static_methods: &[],
    instance_methods: &[],
};
