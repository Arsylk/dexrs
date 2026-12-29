//! `java.util.ServiceLoader` over the `META-INF/services` files of the app's APK.
//!
//! It follows the class Android has from API 34 on: `hasNext()` finds the next provider class and
//! its constructor, `next()` runs the constructor, and what goes wrong in either is thrown by
//! `next()` as a `ServiceConfigurationError`. No framework JAR has a service file.

use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use super::builtins::make_native;
use super::maps::NO_SUCH;
use super::support::{Handled, NPE, arg, lost_state, ret_bool, void, with};
use super::{ClassDef, NativeHandle};
use crate::eval::{Evaluator, binary_name};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj, ObjId};

const CONFIG_ERROR: &str = "Ljava/util/ServiceConfigurationError;";

#[derive(Debug)]
struct ServiceLoader {
    /// The descriptor of the service.
    service: Rc<str>,
    /// `null` for a loader that does not see the app.
    loader: EvalValue,
    /// The names of the service file not used yet, once it is read.
    names: Option<VecDeque<String>>,
    /// What `hasNext()` found.
    found: Option<Found>,
    made: Vec<EvalValue>,
    reloads: u32,
}

native_object!(ServiceLoader, _s => "Ljava/util/ServiceLoader;",
    fn to_java_string(&self) -> Option<String> {
        Some(format!("java.util.ServiceLoader[{}]", binary_name(&self.service)?))
    }
);

#[derive(Clone, Debug)]
enum Found {
    /// The name of a provider class and its `Constructor`.
    Provider(String, EvalValue),
    /// The `ServiceConfigurationError` to throw.
    Error(ObjId),
}

#[derive(Debug)]
struct Providers {
    of: NativeHandle,
    pos: usize,
    /// `ServiceLoader::reloads` when the iterator was made.
    reloads: u32,
}

native_object!(Providers, _s => "Ljava/util/ServiceLoader$2;");

fn load(ev: &mut Evaluator<'_, '_>, args: &[EvalValue], loader: EvalValue) -> Handled {
    ev.charge(1)?;
    let state = ServiceLoader {
        service: ev.class_descriptor(args, 0)?,
        loader,
        names: None,
        found: None,
        made: Vec::new(),
        reloads: 0,
    };
    ev.alloc_native(make_native(state)).map(Some)
}

/// `out`, or the exception it threw.
fn caught<T>(ev: &mut Evaluator<'_, '_>, out: EvalResult<T>) -> EvalResult<Result<T, ObjId>> {
    match out {
        Ok(v) => Ok(Ok(v)),
        Err(r) if r.reason == Reason::Throws => match ev.pending_exception.take() {
            Some(id) => Ok(Err(id)),
            None => Err(r),
        },
        Err(r) => Err(r),
    }
}

fn exception(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    message: &str,
    cause: Option<ObjId>,
) -> EvalResult<ObjId> {
    let stack = ev.capture_stack();
    ev.heap.alloc(Obj::Exception {
        class: class.into(),
        message: Some(message.into()),
        message_known: true,
        cause,
        stack,
    })
}

/// The error `fail(service, message, cause)` throws.
fn failure(
    ev: &mut Evaluator<'_, '_>,
    service: &str,
    message: &str,
    cause: Option<ObjId>,
) -> EvalResult<ObjId> {
    let service = binary_name(service).unwrap_or_default();
    exception(ev, CONFIG_ERROR, &format!("{service}: {message}"), cause)
}

/// The provider names of a service file in order, or the number of a bad line and what is wrong.
fn parse(text: &str) -> Result<VecDeque<String>, (usize, String)> {
    let start = |c: char| c.is_alphabetic() || matches!(c, '_' | '$');
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.');
    let mut seen = HashSet::new();
    let mut names = VecDeque::new();
    let text = text.replace("\r\n", "\n");
    for (i, line) in text.split(['\n', '\r']).enumerate() {
        let name = line.split('#').next().unwrap_or_default();
        let name = name.trim_matches(|c| c <= ' ');
        if name.is_empty() {
            continue;
        }
        if name.contains([' ', '\t']) {
            return Err((i + 1, "Illegal configuration-file syntax".into()));
        }
        if !name.starts_with(start) || !name.chars().all(part) {
            return Err((i + 1, format!("Illegal provider-class name: {name}")));
        }
        if seen.insert(name) {
            names.push_back(name.to_owned());
        }
    }
    Ok(names)
}

/// Reads the service file of `service`, which may be missing.
fn read_names(
    ev: &mut Evaluator<'_, '_>,
    service: &str,
) -> EvalResult<Result<VecDeque<String>, ObjId>> {
    if ev.sandbox.as_ref().is_none_or(|sb| sb.apk_ctx.is_none()) {
        return refuse(Reason::Unmodelled, "the app's services need its APK");
    }
    let name = binary_name(service).unwrap_or_default();
    let entry = format!("META-INF/services/{name}");
    let bytes = ev.read_apk_entry_bounded(&entry)?.unwrap_or_default();
    match parse(&String::from_utf8_lossy(&bytes)) {
        Ok(names) => Ok(Ok(names)),
        Err((line, what)) => {
            let apk = ev.app_install().base_apk();
            let message = format!("jar:file:{apk}!/{entry}:{line}: {what}");
            Ok(Err(failure(ev, service, &message, None)?))
        }
    }
}

/// Finds the next provider, unless it is found already; `None` after the last.
fn find(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<Option<Found>> {
    ev.charge(1)?;
    let (service, loader, found, read) = with::<ServiceLoader, _>(h, |s| {
        let read = s.names.is_some() || s.loader.is_null();
        (
            Rc::clone(&s.service),
            s.loader.clone(),
            s.found.clone(),
            read,
        )
    })?;
    if found.is_some() {
        return Ok(found);
    }
    let error = if read {
        None
    } else {
        let (names, error) = match read_names(ev, &service)? {
            Ok(names) => (names, None),
            Err(e) => (VecDeque::new(), Some(Found::Error(e))),
        };
        with::<ServiceLoader, _>(h, |s| s.names = Some(names))?;
        error
    };
    let found = match error {
        Some(e) => e,
        None => {
            match with::<ServiceLoader, _>(h, |s| s.names.as_mut().and_then(VecDeque::pop_front))? {
                Some(name) => provider(ev, &service, &loader, name)?,
                None => return Ok(None),
            }
        }
    };
    with::<ServiceLoader, _>(h, |s| s.found = Some(found.clone()))?;
    Ok(Some(found))
}

/// The provider class `name` of `service` with its constructor.
fn provider(
    ev: &mut Evaluator<'_, '_>,
    service: &Rc<str>,
    loader: &EvalValue,
    name: String,
) -> EvalResult<Found> {
    let text = ev.alloc_str(&name)?;
    let class = ev.handle_class_for_name_3(&text, &EvalValue::boolean(false), Some(loader));
    let class = match caught(ev, class)? {
        Ok(class) => class.ok_or_else(lost_state)?,
        Err(cause) => {
            let message = format!("Provider {name} not found");
            return failure(ev, service, &message, Some(cause)).map(Found::Error);
        }
    };
    let of = EvalValue::Class(Rc::clone(service));
    if ev.java_call_int(
        &of,
        "isAssignableFrom",
        "(Ljava/lang/Class;)Z",
        std::slice::from_ref(&class),
    )? == 0
    {
        let mut names = Vec::new();
        for c in [&of, &class] {
            let name = ev.java_call(c, "getCanonicalName", "()Ljava/lang/String;", &[])?;
            let name = ev.read_str_opt(&name.unwrap_or(EvalValue::Null))?;
            names.push(name.unwrap_or_else(|| "null".into()));
        }
        let message = names.join(" is not assignable from ");
        let cause = exception(ev, "Ljava/lang/ClassCastException;", &message, None)?;
        let message = format!("{name} not a subtype");
        return failure(ev, service, &message, Some(cause)).map(Found::Error);
    }
    let none = ev
        .heap
        .array("[Ljava/lang/Class;", ArrData::L(Vec::new()))?;
    let ctor = ev.java_call(
        &class,
        "getConstructor",
        "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;",
        &[none],
    );
    match caught(ev, ctor)? {
        Ok(ctor) => {
            let ctor = ctor.ok_or_else(lost_state)?;
            ev.java_call(&ctor, "setAccessible", "(Z)V", &[EvalValue::boolean(true)])?;
            Ok(Found::Provider(name, ctor))
        }
        Err(cause) => {
            let message = format!("{name} Unable to get public no-arg constructor");
            failure(ev, service, &message, Some(cause)).map(Found::Error)
        }
    }
}

/// The loader and index of iterator `h`, and the provider there if it is made already.
fn position(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
) -> EvalResult<(NativeHandle, Option<EvalValue>)> {
    ev.charge(1)?;
    let (of, pos, reloads) =
        with::<Providers, _>(h, |i| (NativeHandle::clone(&i.of), i.pos, i.reloads))?;
    let (now, made) = with::<ServiceLoader, _>(&of, |s| (s.reloads, s.made.get(pos).cloned()))?;
    if now != reloads {
        return ev.throw_java("Ljava/util/ConcurrentModificationException;", None);
    }
    Ok((of, made))
}

fn has_next(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<bool> {
    let (of, made) = position(ev, h)?;
    Ok(made.is_some() || find(ev, &of)?.is_some())
}

fn next(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<EvalValue> {
    let (of, made) = position(ev, h)?;
    let provider = if let Some(p) = made {
        p
    } else {
        let p = make(ev, &of)?;
        with::<ServiceLoader, _>(&of, |s| s.made.push(p.clone()))?;
        p
    };
    with::<Providers, _>(h, |i| i.pos += 1)?;
    Ok(provider)
}

/// Instantiates the next provider of loader `h`.
fn make(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<EvalValue> {
    let Some(found) = find(ev, h)? else {
        return ev.throw_java(NO_SUCH, None);
    };
    let service = with::<ServiceLoader, _>(h, |s| {
        s.found = None;
        Rc::clone(&s.service)
    })?;
    let error = match found {
        Found::Error(e) => e,
        Found::Provider(name, ctor) => {
            let none = ev
                .heap
                .array("[Ljava/lang/Object;", ArrData::L(Vec::new()))?;
            let made = ev.java_call(
                &ctor,
                "newInstance",
                "([Ljava/lang/Object;)Ljava/lang/Object;",
                &[none],
            );
            let mut cause = match caught(ev, made)? {
                Ok(made) => return made.ok_or_else(lost_state),
                Err(thrown) => Some(thrown),
            };
            if let Some(info) = cause.and_then(|id| ev.heap.exception_info(id)) {
                if &*info.class == "Ljava/lang/reflect/InvocationTargetException;" {
                    cause = info.cause;
                }
            }
            let message = format!("Provider {name} could not be instantiated");
            failure(ev, &service, &message, cause)?
        }
    };
    ev.pending_exception = Some(error);
    refuse(Reason::Throws, "ServiceConfigurationError")
}

fn iterator(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<NativeHandle> {
    ev.charge(1)?;
    let reloads = with::<ServiceLoader, _>(h, |s| s.reloads)?;
    Ok(make_native(Providers {
        of: NativeHandle::clone(h),
        pos: 0,
        reloads,
    }))
}

/// Passes what is left of iterator `h` to the `Consumer` `f`.
fn for_each(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, f: &EvalValue) -> Handled {
    if f.is_null() {
        return ev.throw_java(NPE, None);
    }
    while has_next(ev, h)? {
        let p = next(ev, h)?;
        ev.java_call(f, "accept", "(Ljava/lang/Object;)V", &[p])?;
    }
    void()
}

class! {
    SERVICE_LOADER = "Ljava/util/ServiceLoader;" extends "Ljava/lang/Object;" implements ["Ljava/lang/Iterable;"];
    static "load" "(Ljava/lang/Class;)Ljava/util/ServiceLoader;" => |ev, _, _, _, args| {
        let thread = ev.current_thread()?;
        let loader = ev.java_call(&thread, "getContextClassLoader", "()Ljava/lang/ClassLoader;", &[])?;
        load(ev, args, loader.unwrap_or(EvalValue::Null))
    };
    // A `null` loader is the system class loader, which does not have the APK.
    static "load" "(Ljava/lang/Class;Ljava/lang/ClassLoader;)Ljava/util/ServiceLoader;" => |ev, _, _, _, args| {
        load(ev, args, arg(args, 1))
    };
    static "loadInstalled" "(Ljava/lang/Class;)Ljava/util/ServiceLoader;" => |ev, _, _, _, args| {
        load(ev, args, EvalValue::Null)
    };
    fn "iterator" "()Ljava/util/Iterator;" => |ev, _, h, _, _, _| {
        let it = iterator(ev, h)?;
        ev.alloc_native(it).map(Some)
    };
    fn "forEach" "(Ljava/util/function/Consumer;)V" => |ev, _, h, _, _, args| {
        let it = iterator(ev, h)?;
        for_each(ev, &it, &arg(args, 1))
    };
    fn "reload" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<ServiceLoader, _>(h, |s| {
            s.names = None;
            s.found = None;
            s.made.clear();
            s.reloads += 1;
        })?;
        void()
    };
}

class! {
    PROVIDERS = "Ljava/util/ServiceLoader$2;" extends "Ljava/lang/Object;" implements ["Ljava/util/Iterator;"];
    fn "hasNext" "()Z" => |ev, _, h, _, _, _| ret_bool(has_next(ev, h)?);
    fn "next" "()Ljava/lang/Object;" => |ev, _, h, _, _, _| next(ev, h).map(Some);
    fn "remove" "()V" => |ev, _, _, _, _, _| {
        ev.throw_java("Ljava/lang/UnsupportedOperationException;", Some("remove"))
    };
    fn "forEachRemaining" "(Ljava/util/function/Consumer;)V" => |ev, _, h, _, _, args| {
        for_each(ev, h, &arg(args, 1))
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[&SERVICE_LOADER, &PROVIDERS];
