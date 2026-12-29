//! Small framework classes that apps use while they start: atomic arrays, `ClassValue`, the
//! property getters of the boxes, and Android's value classes and registrations.

use std::rc::Rc;

use super::ClassDef;
use super::NativeHandle;
use super::builtins::make_native;
use super::support::{Handled, IAE, IOOBE, NPE, arg, int, long, ret_bool, ret_int, void, with};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, BoxKind, EvalValue, Obj, ObjId};

// ---------------------------------------------------------------------------
// java.util.concurrent.atomic arrays
// ---------------------------------------------------------------------------

/// `AtomicReferenceArray`, `AtomicIntegerArray` and `AtomicLongArray`.
#[derive(Debug)]
pub struct AtomicArray {
    class: &'static str,
    items: Vec<EvalValue>,
}

native_object!(AtomicArray, s => s.class);

fn atomic_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
    class: &'static str,
    zero: &EvalValue,
) -> EvalResult<()> {
    let items = if desc == "(I)V" {
        let n = int(args, 1)?;
        let Ok(n) = usize::try_from(n) else {
            return ev.throw_java(
                "Ljava/lang/NegativeArraySizeException;",
                Some(&n.to_string()),
            );
        };
        if n > dexrs_plugin::limits::limits().collection_items {
            return refuse(Reason::Budget, "atomic array length");
        }
        vec![zero.clone(); n]
    } else {
        let a = arg(args, 1);
        ev.array_len(&a)?;
        match ev.heap.array_of(&a)?.map(|a| &a.data) {
            Some(ArrData::L(v)) => v.clone(),
            Some(ArrData::I(v)) => v.iter().map(|&n| EvalValue::I32(n)).collect(),
            Some(ArrData::J(v)) => v.iter().map(|&n| EvalValue::I64(n)).collect(),
            _ => return refuse(Reason::Unmodelled, "atomic array elements"),
        }
    };
    ev.charge(1 + items.len() as u64 / 8)?;
    ev.init_native_obj(recv, make_native(AtomicArray { class, items }))
}

/// Whether `compareAndSet` finds what it expects.
fn same(a: &EvalValue, b: &EvalValue) -> bool {
    match (a, b) {
        (EvalValue::I32(a), EvalValue::I32(b)) => a == b,
        (EvalValue::I64(a), EvalValue::I64(b)) => a == b,
        (a, b) => super::builtins::same_reference(a, b),
    }
}

fn atomic_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let len = with::<AtomicArray, _>(h, |a| a.items.len())?;
    if name == "length" {
        return ret_int(len as i32);
    }
    let i = int(args, 1)?;
    let Some(at) = usize::try_from(i).ok().filter(|&i| i < len) else {
        return ev.throw_java(IOOBE, Some(&format!("index {i}")));
    };
    let get = with::<AtomicArray, _>(h, |a| a.items.get(at).cloned())?.unwrap_or(EvalValue::Null);
    let add = |by: i64| match &get {
        EvalValue::I64(n) => EvalValue::I64(n.wrapping_add(by)),
        n => EvalValue::I32(n.as_i32().unwrap_or(0).wrapping_add(by as i32)),
    };
    let by = |i: usize| match args.get(i) {
        Some(EvalValue::I64(n)) => *n,
        other => i64::from(other.and_then(EvalValue::as_i32).unwrap_or(0)),
    };
    let (new, out) = match name {
        "get" | "getAcquire" | "getPlain" | "getOpaque" => return Ok(Some(get)),
        "set" | "lazySet" | "setRelease" | "setPlain" | "setOpaque" => {
            (args.get(2).cloned().unwrap_or(EvalValue::Null), None)
        }
        "getAndSet" => (args.get(2).cloned().unwrap_or(EvalValue::Null), Some(get)),
        "getAndIncrement" => (add(1), Some(get.clone())),
        "getAndDecrement" => (add(-1), Some(get.clone())),
        "getAndAdd" => (add(by(2)), Some(get.clone())),
        "incrementAndGet" => (add(1), Some(add(1))),
        "decrementAndGet" => (add(-1), Some(add(-1))),
        "addAndGet" => (add(by(2)), Some(add(by(2)))),
        // `compareAndSet` and its weak forms
        _ => {
            if !same(&get, args.get(2).unwrap_or(&EvalValue::Null)) {
                return ret_bool(false);
            }
            (
                args.get(3).cloned().unwrap_or(EvalValue::Null),
                Some(EvalValue::boolean(true)),
            )
        }
    };
    with::<AtomicArray, _>(h, |a| {
        if let Some(slot) = a.items.get_mut(at) {
            *slot = new;
        }
    })?;
    Ok(out)
}

class! {
    ATOMIC_REFERENCE_ARRAY = "Ljava/util/concurrent/atomic/AtomicReferenceArray;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;"];
    new "(I)V" => |ev, recv, d, a| atomic_init(ev, recv, d, a, ATOMIC_REFERENCE_ARRAY.desc, &EvalValue::Null);
    new "([Ljava/lang/Object;)V" => |ev, recv, d, a| atomic_init(ev, recv, d, a, ATOMIC_REFERENCE_ARRAY.desc, &EvalValue::Null);
    fn "length" "()I" => atomic_call;
    fn "get" | "getAcquire" | "getPlain" | "getOpaque" "(I)Ljava/lang/Object;" => atomic_call;
    fn "set" | "lazySet" | "setRelease" | "setPlain" | "setOpaque" "(ILjava/lang/Object;)V" => atomic_call;
    fn "getAndSet" "(ILjava/lang/Object;)Ljava/lang/Object;" => atomic_call;
    fn "compareAndSet" | "weakCompareAndSet" "(ILjava/lang/Object;Ljava/lang/Object;)Z" => atomic_call;
}

class! {
    ATOMIC_INTEGER_ARRAY = "Ljava/util/concurrent/atomic/AtomicIntegerArray;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;"];
    new "(I)V" => |ev, recv, d, a| atomic_init(ev, recv, d, a, ATOMIC_INTEGER_ARRAY.desc, &EvalValue::I32(0));
    new "([I)V" => |ev, recv, d, a| atomic_init(ev, recv, d, a, ATOMIC_INTEGER_ARRAY.desc, &EvalValue::I32(0));
    fn "length" "()I" => atomic_call;
    fn "get" | "getAndIncrement" | "getAndDecrement" | "incrementAndGet" | "decrementAndGet" "(I)I" => atomic_call;
    fn "set" | "lazySet" "(II)V" => atomic_call;
    fn "getAndSet" | "getAndAdd" | "addAndGet" "(II)I" => atomic_call;
    fn "compareAndSet" | "weakCompareAndSet" "(III)Z" => atomic_call;
}

class! {
    ATOMIC_LONG_ARRAY = "Ljava/util/concurrent/atomic/AtomicLongArray;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;"];
    new "(I)V" => |ev, recv, d, a| atomic_init(ev, recv, d, a, ATOMIC_LONG_ARRAY.desc, &EvalValue::I64(0));
    new "([J)V" => |ev, recv, d, a| atomic_init(ev, recv, d, a, ATOMIC_LONG_ARRAY.desc, &EvalValue::I64(0));
    fn "length" "()I" => atomic_call;
    fn "get" | "getAndIncrement" | "getAndDecrement" | "incrementAndGet" | "decrementAndGet" "(I)J" => atomic_call;
    fn "set" | "lazySet" "(IJ)V" => atomic_call;
    fn "getAndSet" | "getAndAdd" | "addAndGet" "(IJ)J" => atomic_call;
    fn "compareAndSet" | "weakCompareAndSet" "(IJJ)Z" => atomic_call;
}

// ---------------------------------------------------------------------------
// Long.getLong, Integer.getInteger, Boolean.getBoolean
// ---------------------------------------------------------------------------

/// `Long.decode` and `Integer.decode`, `None` where they throw.
fn decode(text: &str) -> Option<i64> {
    let (negative, digits) = match text.as_bytes().first()? {
        b'-' => (true, text.get(1..)?),
        b'+' => (false, text.get(1..)?),
        _ => (false, text),
    };
    let (radix, digits) = if let Some(d) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        (16, d)
    } else if let Some(d) = digits.strip_prefix('#') {
        (16, d)
    } else if digits.len() > 1 && digits.starts_with('0') {
        (8, digits.get(1..)?)
    } else {
        (10, digits)
    };
    if digits.starts_with(['-', '+']) {
        return None;
    }
    let n = i128::from_str_radix(digits, radix).ok()?;
    i64::try_from(if negative { -n } else { n }).ok()
}

/// `getLong(name[, default])` and the like: the value of a system property.
fn property_number(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let name = arg(args, 0);
    let empty = !name.is_null() && ev.units_of(&name)?.is_empty();
    let value = if name.is_null() || empty {
        EvalValue::Null
    } else {
        let get = "(Ljava/lang/String;)Ljava/lang/String;";
        ev.nested(|ev| ev.dispatch_member("Ljava/lang/System;", "getProperty", get, true, &[name]))?
            .unwrap_or(EvalValue::Null)
    };
    let text = if value.is_null() {
        None
    } else {
        Some(String::from_utf16_lossy(&ev.units_of(&value)?))
    };
    if class == "Ljava/lang/Boolean;" {
        return ret_bool(text.is_some_and(|t| t.eq_ignore_ascii_case("true")));
    }
    let long_class = class == "Ljava/lang/Long;";
    let number = text
        .and_then(|t| decode(&t))
        .filter(|n| long_class || i32::try_from(*n).is_ok())
        .or(match args.get(1) {
            Some(EvalValue::I64(n)) => Some(*n),
            Some(EvalValue::I32(n)) if desc.starts_with("(Ljava/lang/String;I)") => {
                Some(i64::from(*n))
            }
            _ => None,
        });
    match number {
        Some(n) => {
            let kind = if long_class {
                BoxKind::Long
            } else {
                BoxKind::Int
            };
            Ok(Some(EvalValue::Ref(ev.heap.alloc(Obj::Boxed(kind, n))?)))
        }
        None => Ok(Some(arg(args, 1))),
    }
}

/// A box's deprecated constructor: the value its `valueOf` gives, in a new object.
pub(super) fn box_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let id = ev.object_id(recv)?;
    let class = match ev.heap.get(id) {
        Some(Obj::Uninit(class)) => Rc::clone(class),
        _ => return refuse(Reason::Unmodelled, "constructor receiver"),
    };
    let mut value = args.get(1).cloned().unwrap_or(EvalValue::Null);
    let mut params = desc.strip_suffix('V').unwrap_or(desc);
    if params == "(Ljava/lang/String;)" {
        // `Float` and `Double` throw a `NullPointerException`, and `Boolean` is false.
        let parses = matches!(
            &*class,
            "Ljava/lang/Integer;" | "Ljava/lang/Long;" | "Ljava/lang/Short;" | "Ljava/lang/Byte;"
        );
        if parses && value.is_null() {
            return ev.throw_java("Ljava/lang/NumberFormatException;", None);
        }
    } else if params == "(D)" && &*class == "Ljava/lang/Float;" {
        let wide = f64::from_bits(long(args, 1)? as u64);
        value = EvalValue::float(crate::eval::arith::canon_f32(wide as f32));
        params = "(F)";
    }
    let of = format!("{params}{class}");
    let boxed = ev.nested(|ev| ev.dispatch_member(&class, "valueOf", &of, true, &[value]))?;
    let bits = match boxed {
        Some(EvalValue::Ref(b)) => match ev.heap.get(b) {
            Some(Obj::Boxed(kind, bits)) => Some((*kind, *bits)),
            _ => None,
        },
        _ => None,
    };
    match (bits, ev.heap.get_mut(id)) {
        (Some((kind, bits)), Some(slot)) => {
            *slot = Obj::Boxed(kind, bits);
            Ok(())
        }
        _ => refuse(Reason::Unmodelled, "box constructor"),
    }
}

class! {
    DOUBLE = "Ljava/lang/Double;" extends "Ljava/lang/Number;" implements ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"];
    new "(D)V" => box_init;
    new "(Ljava/lang/String;)V" => box_init;
}

class! {
    FLOAT = "Ljava/lang/Float;" extends "Ljava/lang/Number;" implements ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"];
    new "(F)V" => box_init;
    new "(D)V" => box_init;
    new "(Ljava/lang/String;)V" => box_init;
}

class! {
    SHORT = "Ljava/lang/Short;" extends "Ljava/lang/Number;" implements ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"];
    new "(S)V" => box_init;
    new "(Ljava/lang/String;)V" => box_init;
}

class! {
    BYTE = "Ljava/lang/Byte;" extends "Ljava/lang/Number;" implements ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"];
    new "(B)V" => box_init;
    new "(Ljava/lang/String;)V" => box_init;
}

class! {
    LONG = "Ljava/lang/Long;" extends "Ljava/lang/Number;" implements ["Ljava/lang/Comparable;"];
    new "(J)V" => box_init;
    new "(Ljava/lang/String;)V" => box_init;
    static "getLong" "(Ljava/lang/String;)Ljava/lang/Long;" => property_number;
    static "getLong" "(Ljava/lang/String;J)Ljava/lang/Long;" => property_number;
    static "getLong" "(Ljava/lang/String;Ljava/lang/Long;)Ljava/lang/Long;" => property_number;
}

class! {
    INTEGER = "Ljava/lang/Integer;" extends "Ljava/lang/Number;" implements ["Ljava/lang/Comparable;"];
    new "(I)V" => box_init;
    new "(Ljava/lang/String;)V" => box_init;
    static "getInteger" "(Ljava/lang/String;)Ljava/lang/Integer;" => property_number;
    static "getInteger" "(Ljava/lang/String;I)Ljava/lang/Integer;" => property_number;
    static "getInteger" "(Ljava/lang/String;Ljava/lang/Integer;)Ljava/lang/Integer;" => property_number;
}

class! {
    BOOLEAN = "Ljava/lang/Boolean;" extends "Ljava/lang/Object;" implements ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"];
    new "(Z)V" => box_init;
    new "(Ljava/lang/String;)V" => box_init;
    static "getBoolean" "(Ljava/lang/String;)Z" => property_number;
}

class! {
    CHARSET = "Ljava/nio/charset/Charset;" extends "Ljava/lang/Object;" implements ["Ljava/lang/Comparable;"];
    // Always UTF-8 on Android.
    static "defaultCharset" "()Ljava/nio/charset/Charset;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let id = ev.heap.alloc(Obj::Charset(crate::value::CharsetKind::Utf8))?;
        Ok(Some(EvalValue::Ref(id)))
    };
}

// ---------------------------------------------------------------------------
// ClassValue
// ---------------------------------------------------------------------------

/// `ClassValue`: what `computeValue` gave for each class.
#[derive(Debug, Default)]
pub struct ClassValueObj(Vec<(Rc<str>, EvalValue)>);

native_object!(ClassValueObj, _s => "Ljava/lang/ClassValue;");

class! {
    CLASS_VALUE = "Ljava/lang/ClassValue;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(ClassValueObj::default()))
    };
    fn "get" "(Ljava/lang/Class;)Ljava/lang/Object;" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let EvalValue::Class(class) = arg(args, 1) else {
            return ev.throw_java(NPE, None);
        };
        let known = |v: &mut ClassValueObj| v.0.iter().find(|e| e.0 == class).map(|e| e.1.clone());
        if let Some(value) = with::<ClassValueObj, _>(h, known)? {
            return Ok(Some(value));
        }
        let compute = "(Ljava/lang/Class;)Ljava/lang/Object;";
        let of = EvalValue::Class(Rc::clone(&class));
        let value = ev
            .java_call(&EvalValue::Ref(id), "computeValue", compute, &[of])?
            .unwrap_or(EvalValue::Null);
        with::<ClassValueObj, _>(h, |v| v.0.push((class, value.clone())))?;
        Ok(Some(value))
    };
    fn "remove" "(Ljava/lang/Class;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        if let EvalValue::Class(class) = arg(args, 1) {
            with::<ClassValueObj, _>(h, |v| v.0.retain(|e| e.0 != class))?;
        }
        void()
    };
}

// ---------------------------------------------------------------------------
// android.net
// ---------------------------------------------------------------------------

/// `NetworkRequest` and its builder: nothing reads what is requested, since no network changes.
#[derive(Debug)]
pub struct Request(&'static str);

native_object!(Request, s => s.0);

class! {
    NETWORK_REQUEST = "Landroid/net/NetworkRequest;" extends "Ljava/lang/Object;" implements ["Landroid/os/Parcelable;"];
}

class! {
    NETWORK_REQUEST_BUILDER = "Landroid/net/NetworkRequest$Builder;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Request(NETWORK_REQUEST_BUILDER.desc)))
    };
    fn "addCapability" | "removeCapability" | "addTransportType" | "removeTransportType"
        "(I)Landroid/net/NetworkRequest$Builder;" => |ev, id, _, _, _, _| {
        ev.charge(1)?;
        Ok(Some(EvalValue::Ref(id)))
    };
    fn "clearCapabilities" "()Landroid/net/NetworkRequest$Builder;" => |ev, id, _, _, _, _| {
        ev.charge(1)?;
        Ok(Some(EvalValue::Ref(id)))
    };
    fn "build" "()Landroid/net/NetworkRequest;" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Request(NETWORK_REQUEST.desc))).map(Some)
    };
}

class! {
    /// For what apps derive from it. `ConnectivityManager` never calls it: the network stays.
    NETWORK_CALLBACK = "Landroid/net/ConnectivityManager$NetworkCallback;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, _, _, _| ev.charge(1);
    new "(I)V" => |ev, _, _, _| ev.charge(1);
}

// ---------------------------------------------------------------------------
// android.content, android.os, android.app
// ---------------------------------------------------------------------------

/// `IntentFilter`: its actions, categories and data schemes.
#[derive(Debug, Default)]
pub struct Filter {
    actions: Vec<String>,
    categories: Vec<String>,
    schemes: Vec<String>,
    priority: i32,
}

native_object!(Filter, _s => "Landroid/content/IntentFilter;");

fn filter_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if desc.starts_with("(Ljava/lang/String;)") {
        let text = String::from_utf16_lossy(&ev.units_of(&arg(args, 1))?);
        return with::<Filter, _>(h, |f| {
            let list = if name.ends_with("Action") {
                &mut f.actions
            } else if name.ends_with("Category") {
                &mut f.categories
            } else {
                &mut f.schemes
            };
            let known = list.contains(&text);
            if name.starts_with("has") {
                return Some(EvalValue::boolean(known));
            }
            if !known {
                list.push(text);
            }
            None
        });
    }
    match name {
        "getAction" => {
            let i = int(args, 1)?;
            let action =
                with::<Filter, _>(h, |f| f.actions.get(usize::try_from(i).ok()?).cloned())?;
            match action {
                Some(a) => ev.alloc_str(&a).map(Some),
                None => ev.throw_java("Ljava/lang/ArrayIndexOutOfBoundsException;", None),
            }
        }
        "setPriority" => {
            let n = int(args, 1)?;
            with::<Filter, _>(h, |f| f.priority = n)?;
            void()
        }
        "countActions" => ret_int(with::<Filter, _>(h, |f| f.actions.len())? as i32),
        "countCategories" => ret_int(with::<Filter, _>(h, |f| f.categories.len())? as i32),
        _ => ret_int(with::<Filter, _>(h, |f| f.priority)?),
    }
}

class! {
    INTENT_FILTER = "Landroid/content/IntentFilter;" extends "Ljava/lang/Object;" implements ["Landroid/os/Parcelable;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Filter::default()))
    };
    new "(Ljava/lang/String;)V" => |ev, recv, _, args| {
        let action = String::from_utf16_lossy(&ev.units_of(&arg(args, 1))?);
        ev.init_native_obj(recv, make_native(Filter { actions: vec![action], ..Filter::default() }))
    };
    fn "addAction" | "addCategory" | "addDataScheme" "(Ljava/lang/String;)V" => filter_call;
    fn "hasAction" | "hasCategory" | "hasDataScheme" "(Ljava/lang/String;)Z" => filter_call;
    fn "getAction" "(I)Ljava/lang/String;" => filter_call;
    fn "countActions" | "countCategories" | "getPriority" "()I" => filter_call;
    fn "setPriority" "(I)V" => filter_call;
}

/// `ResultReceiver`, whose subclass takes the result.
#[derive(Debug)]
pub struct Receiver;

native_object!(Receiver, _s => "Landroid/os/ResultReceiver;");

class! {
    RESULT_RECEIVER = "Landroid/os/ResultReceiver;" extends "Ljava/lang/Object;" implements ["Landroid/os/Parcelable;"];
    new "(Landroid/os/Handler;)V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Receiver))
    };
    fn "send" "(ILandroid/os/Bundle;)V" => |ev, id, _, _, _, args| {
        let rest = args.get(1..).unwrap_or(&[]).to_vec();
        ev.java_call(&EvalValue::Ref(id), "onReceiveResult", "(ILandroid/os/Bundle;)V", &rest)
    };
    fn "onReceiveResult" "(ILandroid/os/Bundle;)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
}

/// `FileObserver`: no other process changes files, so it has no events.
#[derive(Debug)]
pub struct Observer;

native_object!(Observer, _s => "Landroid/os/FileObserver;");

fn observer_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    _: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    ev.init_native_obj(recv, make_native(Observer))
}

class! {
    FILE_OBSERVER = "Landroid/os/FileObserver;" extends "Ljava/lang/Object;" implements [];
    new "(Ljava/lang/String;)V" => observer_init;
    new "(Ljava/lang/String;I)V" => observer_init;
    new "(Ljava/io/File;)V" => observer_init;
    new "(Ljava/io/File;I)V" => observer_init;
    fn "startWatching" | "stopWatching" | "finalize" "()V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
}

/// `NotificationChannel`; `NotificationManager` keeps the ones an app creates.
#[derive(Clone, Debug)]
pub struct Channel {
    pub(crate) id: String,
    name: EvalValue,
    importance: i32,
    description: EvalValue,
}

native_object!(Channel, _s => "Landroid/app/NotificationChannel;");

class! {
    NOTIFICATION_CHANNEL = "Landroid/app/NotificationChannel;" extends "Ljava/lang/Object;" implements ["Landroid/os/Parcelable;"];
    new "(Ljava/lang/String;Ljava/lang/CharSequence;I)V" => |ev, recv, _, args| {
        let id = String::from_utf16_lossy(&ev.units_of(&arg(args, 1))?);
        let importance = int(args, 3)?;
        ev.init_native_obj(recv, make_native(Channel {
            id,
            name: arg(args, 2),
            importance,
            description: EvalValue::Null,
        }))
    };
    fn "getId" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        let id = with::<Channel, _>(h, |c| c.id.clone())?;
        ev.alloc_str(&id).map(Some)
    };
    fn "getName" "()Ljava/lang/CharSequence;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        Ok(Some(with::<Channel, _>(h, |c| c.name.clone())?))
    };
    fn "getDescription" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        Ok(Some(with::<Channel, _>(h, |c| c.description.clone())?))
    };
    fn "getImportance" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Channel, _>(h, |c| c.importance)?)
    };
    fn "setDescription" "(Ljava/lang/String;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        with::<Channel, _>(h, |c| c.description = arg(args, 1))?;
        void()
    };
    fn "setImportance" "(I)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let n = int(args, 1)?;
        with::<Channel, _>(h, |c| c.importance = n)?;
        void()
    };
    fn "setShowBadge" | "enableLights" | "enableVibration" | "setBypassDnd" "(Z)V" => channel_setting;
    fn "setLightColor" | "setLockscreenVisibility" "(I)V" => channel_setting;
    fn "setVibrationPattern" "([J)V" => channel_setting;
    fn "setGroup" "(Ljava/lang/String;)V" => channel_setting;
    fn "setSound" "(Landroid/net/Uri;Landroid/media/AudioAttributes;)V" => channel_setting;
}

/// `PowerManager.WakeLock`. Nothing here sleeps, so it only keeps the counts.
#[derive(Debug)]
pub struct WakeLock {
    tag: String,
    counted: bool,
    held: bool,
    /// Acquired and not released, by a call or by a timeout.
    internal: i32,
    /// Acquired and not released by a call.
    external: i32,
    /// When the `acquire(long)` calls time out, in uptime.
    timeouts: Vec<i64>,
}

native_object!(WakeLock, _s => "Landroid/os/PowerManager$WakeLock;");

impl WakeLock {
    fn acquire(&mut self) {
        self.internal = self.internal.saturating_add(1);
        self.external = self.external.saturating_add(1);
        if !self.counted || self.internal == 1 {
            self.timeouts.clear();
            self.held = true;
        }
    }

    fn release(&mut self, timeout: bool) {
        self.internal = (self.internal - 1).max(0);
        if !timeout {
            self.external = self.external.saturating_sub(1);
        }
        if !self.counted || self.internal == 0 {
            self.timeouts.clear();
            self.held = false;
        }
    }

    /// Lets the timeouts up to `now` happen.
    fn expire(&mut self, now: i64) {
        while let Some(i) = self.timeouts.iter().position(|&at| at <= now) {
            self.timeouts.swap_remove(i);
            self.release(true);
        }
    }
}

fn wake_lock(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let now = ev.sandbox.as_ref().map_or(0, |sb| sb.clock.uptime_ms());
    let pending = with::<WakeLock, _>(h, |w| w.timeouts.len())?;
    ev.charge(1 + pending as u64)?;
    with::<WakeLock, _>(h, |w| w.expire(now))?;
    match name {
        "isHeld" => return ret_bool(with::<WakeLock, _>(h, |w| w.held)?),
        "setReferenceCounted" => {
            let on = int(args, 1)? != 0;
            with::<WakeLock, _>(h, |w| w.counted = on)?;
        }
        "acquire" => {
            let timeout = if desc == "(J)V" {
                Some(now.saturating_add(long(args, 1)?.max(0)))
            } else {
                None
            };
            with::<WakeLock, _>(h, |w| {
                w.acquire();
                w.timeouts.extend(timeout);
            })?;
        }
        _ => {
            let missing = with::<WakeLock, _>(h, |w| {
                w.release(false);
                (w.counted && w.external < 0).then(|| w.tag.clone())
            })?;
            if let Some(tag) = missing {
                let msg = format!("WakeLock under-locked {tag}");
                return ev.throw_java("Ljava/lang/RuntimeException;", Some(&msg));
            }
        }
    }
    void()
}

class! {
    WAKE_LOCK = "Landroid/os/PowerManager$WakeLock;" extends "Ljava/lang/Object;" implements [];
    fn "acquire" | "release" "()V" => wake_lock;
    fn "acquire" "(J)V" => wake_lock;
    fn "release" "(I)V" => wake_lock;
    fn "setReferenceCounted" "(Z)V" => wake_lock;
    fn "isHeld" "()Z" => wake_lock;
    fn "toString" "()Ljava/lang/String;" => |_, _, _, _, _, _| {
        refuse(Reason::Unmodelled, "WakeLock.toString")
    };
}

/// How a notification looks and sounds, which nothing here shows.
fn channel_setting(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    void()
}

impl Evaluator<'_, '_> {
    /// `PowerManager.newWakeLock(level, tag)`.
    pub(crate) fn new_wake_lock(&mut self, args: &[EvalValue]) -> Handled {
        self.charge(1)?;
        // The levels from PARTIAL_WAKE_LOCK to DRAW_WAKE_LOCK; the high half holds flags.
        if !matches!(
            int(args, 1)? & 0xffff,
            0x01 | 0x06 | 0x0a | 0x1a | 0x20 | 0x40 | 0x80
        ) {
            return self.throw_java(IAE, Some("Must specify a valid wake lock level."));
        }
        let Some(tag) = self.read_str_opt(&arg(args, 2))? else {
            return self.throw_java(IAE, Some("The tag must not be null."));
        };
        self.alloc_native(make_native(WakeLock {
            tag,
            counted: true,
            held: false,
            internal: 0,
            external: 0,
            timeouts: Vec::new(),
        }))
        .map(Some)
    }

    /// `NotificationManager.setNotificationDelegate(delegate)`: a package that is not
    /// installed changes nothing.
    pub(crate) fn set_notification_delegate(&mut self, delegate: &EvalValue) -> Handled {
        self.charge(1)?;
        let delegate = self.read_str_opt(delegate)?;
        if let Some(sb) = &mut self.sandbox {
            let own = sb.apk_ctx.and_then(|c| c.package_name());
            let installed = |d: &String| own.is_none_or(|own| own == d);
            if delegate.as_ref().is_none_or(installed) {
                sb.android.notification_delegate = delegate;
            }
        }
        void()
    }

    /// The members of `NotificationManager` about channels.
    pub(crate) fn notification_channel_call(
        &mut self,
        name: &str,
        args: &[EvalValue],
    ) -> Option<Handled> {
        let work: fn(&mut Self, &EvalValue) -> Handled = match name {
            "createNotificationChannel" => |ev, a| {
                let Some(h) = ev.native_of::<Channel>(a) else {
                    return refuse(Reason::Unmodelled, "notification channel");
                };
                let id = with::<Channel, _>(&h, |c| c.id.clone())?;
                if let Some(sb) = &mut ev.sandbox {
                    // An existing channel keeps what the user may have set.
                    sb.android.channels.entry(id).or_insert_with(|| a.clone());
                }
                void()
            },
            "createNotificationChannels" => |ev, a| {
                for c in ev.coll_items(a)? {
                    ev.notification_channel_call(
                        "createNotificationChannel",
                        &[EvalValue::Null, c],
                    )
                    .unwrap_or_else(void)?;
                }
                void()
            },
            "getNotificationChannel" | "deleteNotificationChannel" => {
                let delete = name.starts_with("delete");
                let id = args.get(1)?.clone();
                return Some((|| {
                    let id = String::from_utf16_lossy(&self.units_of(&id)?);
                    let Some(sb) = &mut self.sandbox else {
                        return Ok(Some(EvalValue::Null));
                    };
                    if delete {
                        sb.android.channels.remove(&id);
                        return void();
                    }
                    Ok(Some(
                        sb.android
                            .channels
                            .get(&id)
                            .cloned()
                            .unwrap_or(EvalValue::Null),
                    ))
                })());
            }
            "getNotificationChannels" => |ev, _| {
                let all = ev.sandbox.as_ref().map_or_else(Vec::new, |sb| {
                    sb.android.channels.values().cloned().collect()
                });
                ev.new_list(all).map(Some)
            },
            _ => return None,
        };
        Some(self.charge(1).and_then(|()| work(self, &arg(args, 1))))
    }

    /// `SharedPreferences.getAll()`.
    pub(crate) fn all_preferences(&mut self, file: &str) -> Handled {
        use crate::android_sandbox::PrefValue;
        let entries = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.prefs.get(file).cloned())
            .unwrap_or_default();
        let map = self.java_new("Ljava/util/HashMap;", "()V", &[])?;
        for (key, value) in entries {
            let key = self.alloc_str(&key)?;
            let mut boxed =
                |kind, bits| self.heap.alloc(Obj::Boxed(kind, bits)).map(EvalValue::Ref);
            let value = match value {
                PrefValue::Int(n) => boxed(BoxKind::Int, i64::from(n))?,
                PrefValue::Long(n) => boxed(BoxKind::Long, n)?,
                PrefValue::Float(bits) => boxed(BoxKind::Float, i64::from(bits))?,
                PrefValue::Bool(b) => boxed(BoxKind::Boolean, i64::from(b))?,
                PrefValue::String(s) => self.alloc_str(&s)?,
                PrefValue::StringSet(items) => {
                    let set = self.java_new("Ljava/util/HashSet;", "()V", &[])?;
                    for item in items {
                        let item = self.alloc_str(&item)?;
                        self.java_call(&set, "add", "(Ljava/lang/Object;)Z", &[item])?;
                    }
                    set
                }
            };
            let h = self.map_of_mut(&map)?;
            self.map_put(&h, key, value)?;
        }
        Ok(Some(map))
    }
}

/// `ServiceInfo`, `ActivityInfo` or `ProviderInfo` of a component in the manifest.
#[derive(Debug)]
pub struct ComponentInfo {
    class: &'static str,
    of: dexrs_plugin::EvalManifestComponent,
    /// The bundle, if the caller asked for it and there is something in it.
    meta_data: EvalValue,
}

native_object!(ComponentInfo, s => s.class);

const NAME_NOT_FOUND: &str = "Landroid/content/pm/PackageManager$NameNotFoundException;";

fn component_field(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    name: &str,
    _: &str,
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let (of, meta_data) = with::<ComponentInfo, _>(h, |c| (c.of.clone(), c.meta_data.clone()))?;
    let package = ev.effective_package_name();
    let text = match name {
        "metaData" => return Ok(Some(meta_data)),
        "exported" => return Ok(Some(EvalValue::boolean(of.exported))),
        "enabled" => return Ok(Some(EvalValue::boolean(ev.component_enabled(&of)?))),
        "applicationInfo" => {
            let info = ev.app_info_of(&package)?;
            return Ok(Some(info));
        }
        "name" => Some(of.name),
        "packageName" => Some(package),
        "processName" => Some(match of.process {
            Some(p) if p.starts_with(':') => format!("{package}{p}"),
            Some(p) => p,
            None => package,
        }),
        "authority" => of.authorities,
        // `permission`, and the two a provider can also set apart
        _ => of.permission,
    };
    match text {
        Some(t) => ev.alloc_str(&t).map(Some),
        None => Ok(Some(EvalValue::Null)),
    }
}

class! {
    COMPONENT_INFO = "Landroid/content/pm/ComponentInfo;" extends "Landroid/content/pm/PackageItemInfo;" implements [];
    iget "name" "Ljava/lang/String;" => component_field;
    iget "packageName" "Ljava/lang/String;" => component_field;
    iget "processName" "Ljava/lang/String;" => component_field;
    iget "metaData" "Landroid/os/Bundle;" => component_field;
    iget "exported" "Z" => component_field;
    iget "enabled" "Z" => component_field;
    iget "applicationInfo" "Landroid/content/pm/ApplicationInfo;" => component_field;
}

class! {
    SERVICE_INFO = "Landroid/content/pm/ServiceInfo;" extends "Landroid/content/pm/ComponentInfo;" implements ["Landroid/os/Parcelable;"];
    iget "permission" "Ljava/lang/String;" => component_field;
}

class! {
    ACTIVITY_INFO = "Landroid/content/pm/ActivityInfo;" extends "Landroid/content/pm/ComponentInfo;" implements ["Landroid/os/Parcelable;"];
    iget "permission" "Ljava/lang/String;" => component_field;
}

class! {
    PROVIDER_INFO = "Landroid/content/pm/ProviderInfo;" extends "Landroid/content/pm/ComponentInfo;" implements ["Landroid/os/Parcelable;"];
    iget "authority" "Ljava/lang/String;" => component_field;
    iget "readPermission" "Ljava/lang/String;" => component_field;
    iget "writePermission" "Ljava/lang/String;" => component_field;
}

impl Evaluator<'_, '_> {
    /// `PackageManager.getServiceInfo(component, flags)` and its siblings.
    pub(crate) fn component_info(
        &mut self,
        member: &str,
        component: &EvalValue,
        flags: &EvalValue,
    ) -> Handled {
        const GET_META_DATA: i64 = 0x80;
        const MATCH_DISABLED_COMPONENTS: i64 = 0x200;
        self.charge(1)?;
        self.object_id(component)?;
        let Some((package, class)) = self.component_name_of(component) else {
            return refuse(Reason::Unmodelled, "component name");
        };
        let flags = match flags {
            EvalValue::Ref(_) => self.package_manager_flags(flags).unwrap_or(GET_META_DATA),
            other => i64::from(other.as_i32().unwrap_or(0)),
        };
        let (kinds, info): (&[&str], _) = match member {
            "getServiceInfo" => (&["service"], SERVICE_INFO.desc),
            "getReceiverInfo" => (&["receiver"], ACTIVITY_INFO.desc),
            "getProviderInfo" => (&["provider"], PROVIDER_INFO.desc),
            _ => (&["activity", "activity-alias"], ACTIVITY_INFO.desc),
        };
        let declared = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .map_or_else(Vec::new, dexrs_plugin::EvalApkContext::manifest_components);
        let own = package == self.effective_package_name();
        let found = declared
            .into_iter()
            .find(|c| own && kinds.contains(&c.kind) && c.name == class);
        let found = match found {
            Some(of)
                if flags & MATCH_DISABLED_COMPONENTS != 0 || self.component_enabled(&of)? =>
            {
                Some(of)
            }
            _ => None,
        };
        let Some(of) = found else {
            let message = format!("ComponentInfo{{{package}/{class}}}");
            return self.throw_java(NAME_NOT_FOUND, Some(&message));
        };
        let meta_data = if flags & GET_META_DATA == 0 || of.meta_data.is_empty() {
            EvalValue::Null
        } else {
            self.meta_bundle(of.meta_data.clone())?
        };
        self.alloc_native(make_native(ComponentInfo {
            class: info,
            of,
            meta_data,
        }))
        .map(Some)
    }

    /// Whether the manifest has the component switched on.
    fn component_enabled(&mut self, of: &dexrs_plugin::EvalManifestComponent) -> EvalResult<bool> {
        match of.enabled {
            dexrs_plugin::EvalMetaValue::Resource(id) => {
                match self.resource(id).and_then(|r| r.value).as_deref() {
                    Some("true") => Ok(true),
                    Some("false") => Ok(false),
                    _ => refuse(Reason::Unmodelled, "android:enabled resource"),
                }
            }
            dexrs_plugin::EvalMetaValue::Bool(on) => Ok(on),
            _ => Ok(true),
        }
    }

    /// `Bundle.keySet()`, in the order of the `ArrayMap` a bundle holds its values in.
    pub(crate) fn bundle_keys(&mut self, keys: Vec<String>) -> EvalResult<EvalValue> {
        let mut keys: Vec<(i32, Vec<u16>)> = keys
            .into_iter()
            .map(|k| k.encode_utf16().collect::<Vec<_>>())
            .map(|k| (crate::jdk::java_hash(&k), k))
            .collect();
        keys.sort_by_key(|(hash, _)| *hash);
        let set = self.java_new("Ljava/util/LinkedHashSet;", "()V", &[])?;
        for (_, key) in keys {
            let key = self.alloc_str(&String::from_utf16_lossy(&key))?;
            self.java_call(&set, "add", "(Ljava/lang/Object;)Z", &[key])?;
        }
        Ok(set)
    }

    /// The `Bundle` of a manifest's `<meta-data>` entries.
    pub(crate) fn meta_bundle(
        &mut self,
        entries: Vec<(String, dexrs_plugin::EvalMetaValue)>,
    ) -> EvalResult<EvalValue> {
        use dexrs_plugin::EvalMetaValue as Meta;
        let mut map = std::collections::BTreeMap::new();
        for (name, value) in entries {
            self.charge(1)?;
            let value = match value {
                // `PackageParser` reads the resource, once.
                Meta::Resource(id) => match self
                    .resource(id)
                    .and_then(|r| Some((r.type_name, r.value?)))
                {
                    Some((ty, text)) => match (ty.as_str(), text.as_str()) {
                        ("bool", b) => Meta::Bool(b == "true"),
                        ("integer" | "color", n) => {
                            let hex = n.strip_prefix("0x").or_else(|| n.strip_prefix('#'));
                            let n = match hex {
                                Some(h) => u32::from_str_radix(h, 16).map(|n| n as i32).ok(),
                                None => n.parse().ok(),
                            };
                            match n {
                                Some(n) => Meta::Int(n),
                                None => continue,
                            }
                        }
                        _ => Meta::Text(text),
                    },
                    None => continue,
                },
                value => value,
            };
            let mut boxed =
                |kind, bits| self.heap.alloc(Obj::Boxed(kind, bits)).map(EvalValue::Ref);
            let value = match value {
                Meta::Int(n) => boxed(BoxKind::Int, i64::from(n))?,
                Meta::Float(bits) => boxed(BoxKind::Float, i64::from(bits))?,
                Meta::Bool(b) => boxed(BoxKind::Boolean, i64::from(b))?,
                Meta::Text(text) => self.alloc_str(&text)?,
                Meta::Resource(_) => continue,
            };
            map.insert(name, value);
        }
        self.alloc_android_obj("Landroid/os/Bundle;", AndroidObj::Bundle(map))
    }
}

/// `Settings.Secure.getUriFor(name)` and its siblings.
fn settings_uri(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let name = String::from_utf16_lossy(&ev.units_of(&arg(args, 0))?);
    let table = if class.contains("Secure") {
        "secure"
    } else if class.contains("Global") {
        "global"
    } else {
        "system"
    };
    ev.alloc_android_obj(
        "Landroid/net/Uri;",
        AndroidObj::Uri(format!("content://settings/{table}/{name}")),
    )
    .map(Some)
}

class! {
    SETTINGS_SECURE = "Landroid/provider/Settings$Secure;" extends "Landroid/provider/Settings$NameValueTable;" implements [];
    static "getUriFor" "(Ljava/lang/String;)Landroid/net/Uri;" => settings_uri;
}

class! {
    SETTINGS_GLOBAL = "Landroid/provider/Settings$Global;" extends "Landroid/provider/Settings$NameValueTable;" implements [];
    static "getUriFor" "(Ljava/lang/String;)Landroid/net/Uri;" => settings_uri;
}

class! {
    SETTINGS_SYSTEM = "Landroid/provider/Settings$System;" extends "Landroid/provider/Settings$NameValueTable;" implements [];
    static "getUriFor" "(Ljava/lang/String;)Landroid/net/Uri;" => settings_uri;
}

class! {
    PREFERENCE_MANAGER = "Landroid/preference/PreferenceManager;" extends "Ljava/lang/Object;" implements [];
    static "getDefaultSharedPreferences" "(Landroid/content/Context;)Landroid/content/SharedPreferences;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let file = format!("{}_preferences", ev.effective_package_name());
        ev.alloc_android_obj("Landroid/content/SharedPreferences;", AndroidObj::SharedPrefs(file)).map(Some)
    };
    static "getDefaultSharedPreferencesName" "(Landroid/content/Context;)Ljava/lang/String;" => |ev, _, _, _, _| {
        let file = format!("{}_preferences", ev.effective_package_name());
        ev.alloc_str(&file).map(Some)
    };
}

class! {
    WEB_VIEW = "Landroid/webkit/WebView;" extends "Landroid/widget/AbsoluteLayout;" implements [];
    static "setDataDirectorySuffix" "(Ljava/lang/String;)V" => |ev, _, _, _, args| {
        if ev.units_of(&arg(args, 0))?.contains(&u16::from(b'/')) {
            return ev.throw_java(IAE, Some("Suffix contains a path separator"));
        }
        void()
    };
}

/// The app-op of each runtime permission.
const PERMISSION_OPS: &[(&str, &str)] = &[
    ("ACCESS_COARSE_LOCATION", "coarse_location"),
    ("ACCESS_FINE_LOCATION", "fine_location"),
    ("READ_CONTACTS", "read_contacts"),
    ("WRITE_CONTACTS", "write_contacts"),
    ("READ_CALL_LOG", "read_call_log"),
    ("WRITE_CALL_LOG", "write_call_log"),
    ("READ_CALENDAR", "read_calendar"),
    ("WRITE_CALENDAR", "write_calendar"),
    ("CALL_PHONE", "call_phone"),
    ("READ_SMS", "read_sms"),
    ("RECEIVE_SMS", "receive_sms"),
    ("RECEIVE_MMS", "receive_mms"),
    ("RECEIVE_WAP_PUSH", "receive_wap_push"),
    ("SEND_SMS", "send_sms"),
    ("CAMERA", "camera"),
    ("RECORD_AUDIO", "record_audio"),
    ("READ_PHONE_STATE", "read_phone_state"),
    ("READ_PHONE_NUMBERS", "read_phone_numbers"),
    ("ADD_VOICEMAIL", "add_voicemail"),
    ("USE_SIP", "use_sip"),
    ("PROCESS_OUTGOING_CALLS", "process_outgoing_calls"),
    ("BODY_SENSORS", "body_sensors"),
    ("READ_EXTERNAL_STORAGE", "read_external_storage"),
    ("WRITE_EXTERNAL_STORAGE", "write_external_storage"),
    ("SYSTEM_ALERT_WINDOW", "system_alert_window"),
    ("WRITE_SETTINGS", "write_settings"),
    ("PACKAGE_USAGE_STATS", "get_usage_stats"),
    ("REQUEST_INSTALL_PACKAGES", "request_install_packages"),
];

/// The permissions Android 14 grants at install to every app that asks for them, without their
/// `android.permission.` (`core/res/AndroidManifest.xml` @ android-14.0.0_r1).
const NORMAL_PERMISSIONS: &str = "\
    ACCESS_LOCATION_EXTRA_COMMANDS ACCESS_NETWORK_STATE ACCESS_NOTIFICATION_POLICY \
    ACCESS_WIFI_STATE AUTHENTICATE_ACCOUNTS BLUETOOTH BLUETOOTH_ADMIN BROADCAST_STICKY \
    CALL_COMPANION_APP CHANGE_NETWORK_STATE CHANGE_WIFI_MULTICAST_STATE CHANGE_WIFI_STATE \
    CREDENTIAL_MANAGER_QUERY_CANDIDATE_CREDENTIALS CREDENTIAL_MANAGER_SET_ALLOWED_PROVIDERS \
    CREDENTIAL_MANAGER_SET_ORIGIN DELIVER_COMPANION_MESSAGES DETECT_SCREEN_CAPTURE \
    DISABLE_KEYGUARD ENFORCE_UPDATE_OWNERSHIP EXPAND_STATUS_BAR FLASHLIGHT FOREGROUND_SERVICE \
    FOREGROUND_SERVICE_CAMERA FOREGROUND_SERVICE_CONNECTED_DEVICE FOREGROUND_SERVICE_DATA_SYNC \
    FOREGROUND_SERVICE_FILE_MANAGEMENT FOREGROUND_SERVICE_HEALTH FOREGROUND_SERVICE_LOCATION \
    FOREGROUND_SERVICE_MEDIA_PLAYBACK FOREGROUND_SERVICE_MEDIA_PROJECTION \
    FOREGROUND_SERVICE_MICROPHONE FOREGROUND_SERVICE_PHONE_CALL \
    FOREGROUND_SERVICE_REMOTE_MESSAGING FOREGROUND_SERVICE_SPECIAL_USE \
    FOREGROUND_SERVICE_SYSTEM_EXEMPTED GET_PACKAGE_SIZE GET_TASKS HIDE_OVERLAY_WINDOWS \
    HIGH_SAMPLING_RATE_SENSORS INTERNET KILL_BACKGROUND_PROCESSES MANAGE_ACCOUNTS \
    MANAGE_OWN_CALLS MODIFY_AUDIO_SETTINGS NFC NFC_PREFERRED_PAYMENT_INFO \
    NFC_TRANSACTION_EVENT PERSISTENT_ACTIVITY QUERY_ALL_PACKAGES READ_BASIC_PHONE_STATE \
    READ_INSTALL_SESSIONS READ_NEARBY_STREAMING_POLICY READ_PROFILE READ_SOCIAL_STREAM \
    READ_SYNC_SETTINGS READ_SYNC_STATS READ_USER_DICTIONARY RECEIVE_BOOT_COMPLETED \
    REORDER_TASKS REQUEST_COMPANION_PROFILE_GLASSES REQUEST_COMPANION_PROFILE_WATCH \
    REQUEST_COMPANION_RUN_IN_BACKGROUND \
    REQUEST_COMPANION_START_FOREGROUND_SERVICES_FROM_BACKGROUND \
    REQUEST_COMPANION_USE_DATA_IN_BACKGROUND REQUEST_DELETE_PACKAGES \
    REQUEST_IGNORE_BATTERY_OPTIMIZATIONS REQUEST_OBSERVE_COMPANION_DEVICE_PRESENCE \
    REQUEST_PASSWORD_COMPLEXITY RESTART_PACKAGES RUN_USER_INITIATED_JOBS SET_WALLPAPER \
    SET_WALLPAPER_HINTS SUBSCRIBED_FEEDS_READ SUBSCRIBED_FEEDS_WRITE TRANSMIT_IR \
    UPDATE_PACKAGES_WITHOUT_USER_ACTION USE_BIOMETRIC USE_CREDENTIALS USE_EXACT_ALARM \
    USE_FINGERPRINT USE_FULL_SCREEN_INTENT VIBRATE WAKE_LOCK WRITE_PROFILE WRITE_SMS \
    WRITE_SOCIAL_STREAM WRITE_SYNC_SETTINGS WRITE_USER_DICTIONARY";

impl Evaluator<'_, '_> {
    /// `Context.checkSelfPermission(permission)`, right after an install: the app has what its
    /// manifest asks for, except the permissions that the user or the system has to give.
    pub(crate) fn check_own_permission(&mut self, permission: &EvalValue) -> Handled {
        self.charge(1)?;
        let Some(name) = self.read_str_opt(permission)? else {
            return self.throw_java(IAE, Some("permission is null"));
        };
        let requested = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(dexrs_plugin::EvalApkContext::requested_permissions);
        let Some(requested) = requested else {
            return refuse(Reason::Unmodelled, "permissions without a manifest");
        };
        self.charge(requested.len() as u64)?;
        let own = format!("{}.", self.effective_package_name());
        let normal = match name.strip_prefix("android.permission.") {
            Some(short) => NORMAL_PERMISSIONS.split(' ').any(|n| n == short),
            // The app's own, or of an app that is not installed.
            None => name.starts_with(&own),
        };
        // PERMISSION_GRANTED or PERMISSION_DENIED
        ret_int(if normal && requested.contains(&name) {
            0
        } else {
            -1
        })
    }
}

class! {
    APP_OPS_MANAGER = "Landroid/app/AppOpsManager;" extends "Ljava/lang/Object;" implements [];
    static "permissionToOp" "(Ljava/lang/String;)Ljava/lang/String;" => |ev, _, _, _, args| {
        let permission = String::from_utf16_lossy(&ev.units_of(&arg(args, 0))?);
        let Some(name) = permission.strip_prefix("android.permission.") else {
            return Ok(Some(EvalValue::Null));
        };
        match PERMISSION_OPS.iter().find(|p| p.0 == name) {
            Some((_, op)) => ev.alloc_str(&format!("android:{op}")).map(Some),
            // Permissions granted at install have none.
            None if matches!(name, "INTERNET" | "ACCESS_NETWORK_STATE" | "ACCESS_WIFI_STATE" | "WAKE_LOCK"
                | "VIBRATE" | "RECEIVE_BOOT_COMPLETED" | "FOREGROUND_SERVICE") => Ok(Some(EvalValue::Null)),
            None => refuse(Reason::Unmodelled, "AppOpsManager.permissionToOp of this permission"),
        }
    };
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// `Configuration` of the device profile, an upright phone by day, or an app's own.
#[derive(Clone, Debug)]
pub struct Config {
    /// `new Configuration()`: every value is undefined, which is 0.
    empty: bool,
    /// What `setLocale` set, `null` included; without it the device's locale.
    locale: Option<EvalValue>,
    /// -1 is undefined.
    layout_direction: i32,
}

impl Config {
    const DEVICE: Self = Self {
        empty: false,
        locale: None,
        layout_direction: 0,
    };
}

native_object!(Config, _s => "Landroid/content/res/Configuration;");

fn config_locale(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> Handled {
    match with::<Config, _>(h, |c| c.locale.clone())? {
        Some(set) => Ok(Some(set)),
        None => ev.device_locale(),
    }
}

fn config_field(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    name: &str,
    _: &str,
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let (width, height, dpi) = ev.policy.sandbox.device.screen();
    let dp = |px: u16| EvalValue::I32(i32::from(px) * 160 / i32::from(dpi.max(1)));
    let empty = with::<Config, _>(h, |c| c.empty)?;
    Ok(Some(match name {
        "locale" => return config_locale(ev, h),
        "fontScale" => EvalValue::float(if empty { 0.0 } else { 1.0 }),
        _ if empty => EvalValue::I32(0),
        // ORIENTATION_PORTRAIT, UI_MODE_TYPE_NORMAL | UI_MODE_NIGHT_NO
        "orientation" => EvalValue::I32(1),
        "uiMode" => EvalValue::I32(0x11),
        "densityDpi" => EvalValue::I32(i32::from(dpi)),
        "screenWidthDp" | "smallestScreenWidthDp" => dp(width),
        _ => dp(height),
    }))
}

class! {
    CONFIGURATION = "Landroid/content/res/Configuration;" extends "Ljava/lang/Object;"
        implements ["Landroid/os/Parcelable;", "Ljava/lang/Comparable;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        let config = Config { empty: true, locale: Some(EvalValue::Null), layout_direction: -1 };
        ev.init_native_obj(recv, make_native(config))
    };
    new "(Landroid/content/res/Configuration;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let from = arg(args, 1);
        if from.is_null() {
            return ev.throw_java(NPE, None);
        }
        let Some(h) = ev.native_of::<Config>(&from) else {
            return refuse(Reason::Unmodelled, "Configuration argument");
        };
        let config = with::<Config, _>(&h, |c| c.clone())?;
        ev.init_native_obj(recv, make_native(config))
    };
    iget "locale" "Ljava/util/Locale;" => config_field;
    iget "fontScale" "F" => config_field;
    iget "orientation" "I" => config_field;
    iget "uiMode" "I" => config_field;
    iget "densityDpi" "I" => config_field;
    iget "screenWidthDp" "I" => config_field;
    iget "screenHeightDp" "I" => config_field;
    iget "smallestScreenWidthDp" "I" => config_field;
    fn "getLocales" "()Landroid/os/LocaleList;" => |ev, _, h, _, _, _| {
        let locale = config_field(ev, h, "locale", "")?.unwrap_or(EvalValue::Null);
        let locales = if locale.is_null() { Vec::new() } else { vec![locale] };
        ev.alloc_native(make_native(Locales(locales))).map(Some)
    };
    fn "setLocale" "(Ljava/util/Locale;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let locale = arg(args, 1);
        with::<Config, _>(h, |c| {
            c.locale = Some(locale);
            c.layout_direction = 0;
        })?;
        void()
    };
    fn "getLayoutDirection" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Config, _>(h, |c| c.layout_direction)?)
    };
    fn "isNightModeActive" "()Z" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        ret_bool(false)
    };
}

/// `LocaleList`: the locales, most wanted first.
#[derive(Debug)]
pub struct Locales(Vec<EvalValue>);

native_object!(Locales, _s => "Landroid/os/LocaleList;");

impl Evaluator<'_, '_> {
    /// The list a static getter of `LocaleList` gives.
    pub(crate) fn locale_list(&mut self, getter: &str) -> Handled {
        if getter == "getEmptyLocaleList" {
            self.charge(1)?;
            return self
                .alloc_native(make_native(Locales(Vec::new())))
                .map(Some);
        }
        locale_list(self)
    }
}

fn locale_list(ev: &mut Evaluator<'_, '_>) -> Handled {
    let now = ev.locale_now()?.unwrap_or(EvalValue::Null);
    ev.alloc_native(make_native(Locales(vec![now]))).map(Some)
}

class! {
    LOCALE_LIST = "Landroid/os/LocaleList;" extends "Ljava/lang/Object;" implements ["Landroid/os/Parcelable;"];
    new "([Ljava/util/Locale;)V" => |ev, recv, _, args| {
        let a = arg(args, 1);
        ev.array_len(&a)?;
        let list = match ev.heap.array_of(&a)?.map(|a| &a.data) {
            Some(ArrData::L(v)) => v.clone(),
            _ => return refuse(Reason::Unmodelled, "LocaleList array"),
        };
        ev.init_native_obj(recv, make_native(Locales(list)))
    };
    static "getDefault" | "getAdjustedDefault" "()Landroid/os/LocaleList;" => |ev, _, _, _, _| locale_list(ev);
    static "getEmptyLocaleList" "()Landroid/os/LocaleList;" => |ev, _, _, _, _| ev.locale_list("getEmptyLocaleList");
    fn "get" "(I)Ljava/util/Locale;" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let i = int(args, 1)?;
        let locale = with::<Locales, _>(h, |l| l.0.get(usize::try_from(i).ok()?).cloned())?;
        Ok(Some(locale.unwrap_or(EvalValue::Null)))
    };
    fn "size" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Locales, _>(h, |l| l.0.len())? as i32)
    };
    fn "isEmpty" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Locales, _>(h, |l| l.0.is_empty())?)
    };
    fn "toLanguageTags" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        let mut out = Vec::new();
        for locale in with::<Locales, _>(h, |l| l.0.clone())? {
            let tag = ev
                .java_call(&locale, "toLanguageTag", "()Ljava/lang/String;", &[])?
                .unwrap_or(EvalValue::Null);
            if !out.is_empty() {
                out.push(u16::from(b','));
            }
            out.extend_from_slice(&ev.units_of(&tag)?);
        }
        ev.new_units(out).map(Some)
    };
}

/// `StrictMode.ThreadPolicy` and `VmPolicy` with their builders: nothing here is slow enough to
/// report.
#[derive(Debug)]
pub struct Policy(&'static str);

native_object!(Policy, s => s.0);

const THREAD_POLICY: &str = "Landroid/os/StrictMode$ThreadPolicy;";
const VM_POLICY: &str = "Landroid/os/StrictMode$VmPolicy;";

fn thread_policy(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    desc: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let class = if desc.ends_with("VmPolicy;") {
        VM_POLICY
    } else {
        THREAD_POLICY
    };
    ev.alloc_native(make_native(Policy(class))).map(Some)
}

class! {
    STRICT_MODE = "Landroid/os/StrictMode;" extends "Ljava/lang/Object;" implements [];
    static "getThreadPolicy" | "allowThreadDiskReads" | "allowThreadDiskWrites" "()Landroid/os/StrictMode$ThreadPolicy;" => thread_policy;
    static "getVmPolicy" "()Landroid/os/StrictMode$VmPolicy;" => thread_policy;
    static "setThreadPolicy" "(Landroid/os/StrictMode$ThreadPolicy;)V" => |ev, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    static "setVmPolicy" "(Landroid/os/StrictMode$VmPolicy;)V" => |ev, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
}

fn policy_builder(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    Ok(Some(EvalValue::Ref(id)))
}

class! {
    THREAD_POLICY_BUILDER = "Landroid/os/StrictMode$ThreadPolicy$Builder;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Policy(THREAD_POLICY_BUILDER.desc)))
    };
    new "(Landroid/os/StrictMode$ThreadPolicy;)V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Policy(THREAD_POLICY_BUILDER.desc)))
    };
    fn "detectAll" | "permitAll" | "penaltyLog" | "penaltyDeath" | "penaltyDialog" | "penaltyDropBox"
        | "penaltyFlashScreen" | "penaltyDeathOnNetwork" | "detectDiskReads" | "detectDiskWrites"
        | "detectNetwork" | "detectUnbufferedIo" | "permitUnbufferedIo" | "detectExplicitGc"
        | "permitExplicitGc" | "permitResourceMismatches" | "detectCustomSlowCalls" | "detectResourceMismatches" | "permitDiskReads"
        | "permitDiskWrites" | "permitNetwork" | "permitCustomSlowCalls"
        "()Landroid/os/StrictMode$ThreadPolicy$Builder;" => policy_builder;
    fn "build" "()Landroid/os/StrictMode$ThreadPolicy;" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Policy(THREAD_POLICY))).map(Some)
    };
}

class! {
    VM_POLICY_BUILDER = "Landroid/os/StrictMode$VmPolicy$Builder;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Policy(VM_POLICY_BUILDER.desc)))
    };
    new "(Landroid/os/StrictMode$VmPolicy;)V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Policy(VM_POLICY_BUILDER.desc)))
    };
    fn "detectAll" | "penaltyLog" | "penaltyDeath" | "penaltyDropBox" | "detectActivityLeaks"
        | "detectLeakedClosableObjects" | "detectLeakedSqlLiteObjects" | "detectFileUriExposure"
        | "detectLeakedRegistrationObjects" | "detectCleartextNetwork" | "detectNonSdkApiUsage"
        | "permitNonSdkApiUsage"
        "()Landroid/os/StrictMode$VmPolicy$Builder;" => policy_builder;
    fn "build" "()Landroid/os/StrictMode$VmPolicy;" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Policy(VM_POLICY))).map(Some)
    };
}

// ---------------------------------------------------------------------------
// StatFs
// ---------------------------------------------------------------------------

/// `StatFs` of `/data`, which shared storage is on too.
#[derive(Debug)]
pub struct DataSpace;

native_object!(DataSpace, _s => "Landroid/os/StatFs;");

/// The size of a block, and how many there are, are free, and are free for apps: what runidbg
/// tells native code.
const DATA_BLOCK: i64 = 4096;
const DATA_BLOCKS: i64 = 28_835_840;
const DATA_FREE: i64 = 17_301_504;
const DATA_AVAILABLE: i64 = 17_268_736;

fn stat_fs(ev: &mut Evaluator<'_, '_>, path: &EvalValue) -> EvalResult<()> {
    ev.charge(1)?;
    let Some(raw) = ev.read_str_opt(path)? else {
        return ev.throw_java(NPE, None);
    };
    if !ev.file_exists(&raw) {
        return ev.throw_java(IAE, Some(&format!("Invalid path: {raw}")));
    }
    let path = ev.resolve_vfs_path(&raw);
    let on_data = ["/data", "/storage/emulated", "/sdcard"]
        .iter()
        .filter_map(|root| path.strip_prefix(root))
        .any(|rest| rest.is_empty() || rest.starts_with('/'));
    if on_data {
        Ok(())
    } else {
        refuse(Reason::Unmodelled, "StatFs of another file system")
    }
}

fn space_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    name: &str,
    desc: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let n = match name.trim_end_matches("Long") {
        "getBlockSize" => DATA_BLOCK,
        "getBlockCount" => DATA_BLOCKS,
        "getFreeBlocks" => DATA_FREE,
        "getAvailableBlocks" => DATA_AVAILABLE,
        "getTotalBytes" => DATA_BLOCKS * DATA_BLOCK,
        "getFreeBytes" => DATA_FREE * DATA_BLOCK,
        _ => DATA_AVAILABLE * DATA_BLOCK,
    };
    Ok(Some(if desc == "()I" {
        EvalValue::I32(n as i32)
    } else {
        EvalValue::I64(n)
    }))
}

class! {
    STAT_FS = "Landroid/os/StatFs;" extends "Ljava/lang/Object;" implements [];
    new "(Ljava/lang/String;)V" => |ev, recv, _, args| {
        stat_fs(ev, &arg(args, 1))?;
        ev.init_native_obj(recv, make_native(DataSpace))
    };
    fn "restat" "(Ljava/lang/String;)V" => |ev, _, _, _, _, args| {
        stat_fs(ev, &arg(args, 1))?;
        void()
    };
    fn "getBlockSize" | "getBlockCount" | "getFreeBlocks" | "getAvailableBlocks" "()I"
        => space_call;
    fn "getBlockSizeLong" | "getBlockCountLong" | "getFreeBlocksLong" | "getAvailableBlocksLong"
        | "getTotalBytes" | "getFreeBytes" | "getAvailableBytes" "()J" => space_call;
}

class! {
    TRACE = "Landroid/os/Trace;" extends "Ljava/lang/Object;" implements [];
    static "beginSection" "(Ljava/lang/String;)V" => |ev, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    static "endSection" "()V" => |ev, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    static "isEnabled" "()Z" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ret_bool(false)
    };
}

class! {
    /// Without a current context, as when an app starts, `glGetString` has nothing to tell.
    GLES20 = "Landroid/opengl/GLES20;" extends "Ljava/lang/Object;" implements [];
    static "glGetString" "(I)Ljava/lang/String;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        Ok(Some(EvalValue::Null))
    };
}

/// `Resources.getSystem()`: the device's configuration and screen, without the app's resources.
#[derive(Debug)]
pub struct SystemResources;

native_object!(SystemResources, _s => "Landroid/content/res/Resources;");

class! {
    RESOURCES = "Landroid/content/res/Resources;" extends "Ljava/lang/Object;" implements [];
    static "getSystem" "()Landroid/content/res/Resources;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let known = ev.sandbox.as_ref().and_then(|sb| sb.android.system_resources.clone());
        if known.is_some() {
            return Ok(known);
        }
        let system = ev.alloc_native(make_native(SystemResources))?;
        if let Some(sb) = &mut ev.sandbox {
            sb.android.system_resources = Some(system.clone());
        }
        Ok(Some(system))
    };
}

/// The app's `Resources` with a configuration of their own, from `createConfigurationContext`.
#[derive(Debug)]
pub struct ConfiguredResources {
    /// The one `Configuration` object `getConfiguration` returns.
    config: EvalValue,
}

native_object!(ConfiguredResources, _s => "Landroid/content/res/Resources;");

/// The app's `Resources` with the device's configuration and what `overrides` sets, as
/// `Configuration.updateFrom` merges them. Later changes of `overrides` have no effect.
pub(crate) fn configured_resources(
    ev: &mut Evaluator<'_, '_>,
    overrides: &EvalValue,
) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let Some(h) = ev.native_of::<Config>(overrides) else {
        return refuse(Reason::Unmodelled, "Configuration argument");
    };
    // An app can set nothing else: every other value is undefined or the device's.
    let config = with::<Config, _>(&h, |c| Config {
        empty: false,
        locale: c.locale.clone().filter(|l| !l.is_null()),
        layout_direction: c.layout_direction.max(0),
    })?;
    let config = ev.alloc_native(make_native(config))?;
    ev.alloc_native(make_native(ConfiguredResources { config }))
}

/// The locale `Resources` object `recv` formats strings with: its configuration's, not
/// `Locale.getDefault()`.
pub(crate) fn resources_locale(ev: &mut Evaluator<'_, '_>, recv: &EvalValue) -> Handled {
    let config = configuration(ev, recv)?.unwrap_or(EvalValue::Null);
    match ev.native_of::<Config>(&config) {
        Some(h) => config_locale(ev, &h),
        None => refuse(Reason::Unmodelled, "Configuration of Resources"),
    }
}

/// `getConfiguration()` of `Resources` object `recv`.
pub(crate) fn configuration(ev: &mut Evaluator<'_, '_>, recv: &EvalValue) -> Handled {
    ev.charge(1)?;
    if let Some(h) = ev.native_of::<ConfiguredResources>(recv) {
        return with::<ConfiguredResources, _>(&h, |r| r.config.clone()).map(Some);
    }
    ev.alloc_native(make_native(Config::DEVICE)).map(Some)
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &ATOMIC_REFERENCE_ARRAY,
    &ATOMIC_INTEGER_ARRAY,
    &ATOMIC_LONG_ARRAY,
    &DOUBLE,
    &FLOAT,
    &SHORT,
    &BYTE,
    &LONG,
    &INTEGER,
    &BOOLEAN,
    &CHARSET,
    &CLASS_VALUE,
    &NETWORK_REQUEST,
    &NETWORK_REQUEST_BUILDER,
    &NETWORK_CALLBACK,
    &INTENT_FILTER,
    &RESULT_RECEIVER,
    &FILE_OBSERVER,
    &NOTIFICATION_CHANNEL,
    &WAKE_LOCK,
    &SETTINGS_SECURE,
    &SETTINGS_GLOBAL,
    &SETTINGS_SYSTEM,
    &PREFERENCE_MANAGER,
    &WEB_VIEW,
    &APP_OPS_MANAGER,
    &COMPONENT_INFO,
    &SERVICE_INFO,
    &ACTIVITY_INFO,
    &PROVIDER_INFO,
    &RESOURCES,
    &CONFIGURATION,
    &LOCALE_LIST,
    &STRICT_MODE,
    &THREAD_POLICY_BUILDER,
    &VM_POLICY_BUILDER,
    &GLES20,
    &STAT_FS,
    &TRACE,
];
