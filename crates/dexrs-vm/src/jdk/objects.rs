//! `java.util.Objects` and the members of `java.lang.Object` dispatched on the receiver
//! (`docs/DEOBF.md` §3.2 "`java.util.Objects`" and "Calls the evaluator always models";
//! the plugin's `ObjectsHandler` and `ObjectHandler`).

use std::rc::Rc;

use super::{Host, JdkMember, arg, equals, hash_code, int, new_string, ok_bool, ok_int, to_string};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

/// Whether `v` is proven non-null: a heap object or a class value.
fn non_null(v: &EvalValue) -> EvalResult<bool> {
    match v {
        v if v.is_null() => Ok(false),
        EvalValue::Ref(_) | EvalValue::Class(_) => Ok(true),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "nullness of opaque"),
        _ => refuse(Reason::Unmodelled, "not a reference"),
    }
}

/// The `Objects` members whose home is Rust.
pub(crate) fn objects_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match m.name {
        "equals" => {
            let (a, b) = (arg(args, 0)?.clone(), arg(args, 1)?.clone());
            if a == b && !matches!(a, EvalValue::Opaque(_)) {
                return ok_bool(true);
            }
            if !non_null(&a)? {
                return ok_bool(b.is_null());
            }
            ok_bool(equals(host, &a, &b)?)
        }
        "deepEquals" => {
            let (a, b) = (arg(args, 0)?.clone(), arg(args, 1)?.clone());
            if a == b && !matches!(a, EvalValue::Opaque(_)) {
                return ok_bool(true);
            }
            if !non_null(&a)? || !non_null(&b)? {
                return ok_bool(false);
            }
            let both = (
                host.heap().array_of(&a).ok().flatten().is_some(),
                host.heap().array_of(&b).ok().flatten().is_some(),
            );
            if both.0 && both.1 {
                let row = super::lookup(
                    "Ljava/util/Arrays;",
                    "deepEquals",
                    "([Ljava/lang/Object;[Ljava/lang/Object;)Z",
                )
                .ok_or(crate::refusal::Refusal::new(
                    Reason::Unmodelled,
                    "Arrays.deepEquals",
                ))?;
                return super::arrays::arrays_member(host, row, &[a, b]);
            }
            ok_bool(equals(host, &a, &b)?)
        }
        "hashCode" => {
            let v = arg(args, 0)?.clone();
            if !non_null(&v)? {
                return ok_int(0);
            }
            ok_int(hash_code(host, &v)?)
        }
        "hash" => {
            let items = match host.heap().array_of(arg(args, 0)?)? {
                None => return ok_int(0),
                Some(a) => match &a.data {
                    ArrData::L(v) => v.clone(),
                    _ => return refuse(Reason::Unmodelled, "hash elements"),
                },
            };
            let mut h = 1i32;
            for e in &items {
                // `Arrays.hashCode(Object[])`: each element charges what its hash reads.
                host.charge(1u64.saturating_add(super::content_len(host.heap(), e) as u64))?;
                let eh = if non_null(e)? { hash_code(host, e)? } else { 0 };
                h = h.wrapping_mul(31).wrapping_add(eh);
            }
            ok_int(h)
        }
        "isNull" => ok_bool(!non_null(arg(args, 0)?)?),
        "nonNull" => ok_bool(non_null(arg(args, 0)?)?),
        "requireNonNull" => {
            let v = arg(args, 0)?.clone();
            if !non_null(&v)? {
                return refuse(Reason::Throws, "requireNonNull(null)");
            }
            Ok(Some(v))
        }
        "requireNonNullElse" => {
            let v = arg(args, 0)?.clone();
            if non_null(&v)? {
                return Ok(Some(v));
            }
            let e = arg(args, 1)?.clone();
            if !non_null(&e)? {
                return refuse(Reason::Throws, "requireNonNullElse(null, null)");
            }
            Ok(Some(e))
        }
        "checkIndex" => {
            let (i, n) = (int(args, 0)?, int(args, 1)?);
            if i < 0 || n < 0 || i >= n {
                return refuse(Reason::Throws, "checkIndex");
            }
            ok_int(i)
        }
        "checkFromToIndex" => {
            let (from, to, n) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            if from < 0 || from > to || to > n {
                return refuse(Reason::Throws, "checkFromToIndex");
            }
            ok_int(from)
        }
        "checkFromIndexSize" => {
            let (from, size, n) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            if (n | from | size) < 0 || size > n - from {
                return refuse(Reason::Throws, "checkFromIndexSize");
            }
            ok_int(from)
        }
        "toString" => {
            let v = arg(args, 0)?.clone();
            if m.descriptor.contains(";Ljava/lang/String;)") && !non_null(&v)? {
                return Ok(Some(arg(args, 1)?.clone()));
            }
            // `String.valueOf(o)`: a string is returned itself.
            if let EvalValue::Ref(id) = &v {
                if matches!(host.heap().get(*id), Some(Obj::Str(_))) {
                    return Ok(Some(v));
                }
            }
            let s = to_string(host, &v)?;
            new_string(host, s)
        }
        _ => refuse(Reason::Unmodelled, "Objects member"),
    }
}

/// `Object.getClass()`, `toString()`, `hashCode()` and `equals(Object)` on a receiver whose
/// run-time class has no row of its own for the member (a scratch object's own overrides are
/// the evaluator's): `getClass` gives the run-time class when every release has that one
/// ([`Obj::class_is_exact`]); `equals` is identity; `toString` and `hashCode` are `Object`'s,
/// identity-based, and refuse (§3.3).
pub(crate) fn object_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let recv = arg(args, 0)?.clone();
    if !non_null(&recv)? {
        return refuse(Reason::Throws, "null receiver");
    }
    // `Object`'s own `toString` and `hashCode` on a scratch object (reached when its class
    // does not override them, or through `super`): identity-based (§3.2, §3.3).
    let scratch = matches!(&recv, EvalValue::Ref(id) if matches!(host.heap().get(*id), Some(Obj::Scratch(_))));
    match m.name {
        "toString" if scratch && host.is_sandbox() => {
            let EvalValue::Ref(id) = recv else {
                return refuse(Reason::Unmodelled, "scratch object");
            };
            let class = host.heap().get(id).map(Obj::class).unwrap_or_default();
            let text = crate::android_sandbox::sandbox_identity_string(&class, id);
            new_string(host, text.encode_utf16().collect::<Vec<u16>>())
        }
        "toString" | "hashCode" if scratch => {
            refuse(Reason::Identity, "Object.toString or hashCode")
        }
        "<init>" => Ok(None),
        // Only a class every release gives: an abstract class (`MessageDigest`, `Charset`,
        // `ByteBuffer`, `CharBuffer`) is never the run-time class there. The sandbox knows
        // its device's class of a `Charset`.
        "getClass" => match &recv {
            EvalValue::Ref(id)
                if matches!(host.heap().get(*id), Some(Obj::Charset(_)))
                    && host.charset_class().is_some() =>
            {
                Ok(host.charset_class().map(|c| EvalValue::Class(c.into())))
            }
            EvalValue::Ref(id) if !host.heap().get(*id).is_some_and(Obj::class_is_exact) => refuse(
                Reason::Unmodelled,
                "getClass of an object whose run-time class is an implementation subclass",
            ),
            _ => match host.heap().runtime_desc(&recv) {
                Some(c) => Ok(Some(EvalValue::Class(c))),
                None => refuse(Reason::Unmodelled, "getClass"),
            },
        },
        // A scratch object without its own `equals` (reached through `super`, or with no
        // override): identity. Any other receiver by its class's rule (a `Locale` by
        // content, a shared codec refused).
        "equals" if scratch => match (&recv, arg(args, 1)?) {
            (_, EvalValue::Opaque(_)) => refuse(Reason::Opaque, "equals with opaque"),
            (EvalValue::Ref(a), EvalValue::Ref(b)) => ok_bool(a == b),
            _ => ok_bool(false),
        },
        "equals" => {
            let other = arg(args, 1)?.clone();
            ok_bool(equals(host, &recv, &other)?)
        }
        "toString" => {
            let s = to_string(host, &recv)?;
            new_string(host, s)
        }
        "hashCode" => ok_int(hash_code(host, &recv)?),
        _ => {
            let _ = Rc::<str>::from("");
            refuse(Reason::Unmodelled, "Object member")
        }
    }
}
