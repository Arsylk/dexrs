//! The JDK boundary on the Rust side (`docs/DEOBF.md` §3.1 to §3.3, §3.5): one table of the
//! candidate members, each row naming the plugin handler it comes from, its home, the API
//! level that added it and its citations, and the Rust emulation of the rows whose home is
//! Rust.
//!
//! The candidate set is the plugin's handler allow-lists (`jdk/*Handler.registerMethods`).
//! A row's [`Home`] is where its value is computed: in Rust ([`Home::Rust`], by its
//! emulation), in the JVM helper ([`Home::Helper`], §3.4: the evaluator sends the call to
//! the run's helper, and refuses with `helper-absent` without one), by reflective resolution
//! over the model ([`Home::Reflection`], §8.1, evaluated by the evaluator over
//! [`crate::reflect`]), or nowhere ([`Home::None`], with the reason §14 lists). A member that
//! is in no row refuses as unmodelled. The helper rows are every member of the helper's
//! whitelist (`tools/jdkhelper`'s `Whitelist.java`), each with the API level that added it
//! (§3.1), and the rows §3.2 sends there that the helper refuses by name.
//!
//! Every call is bounded by work (§3.3): one unit of fuel plus one per element of every
//! array or string argument and of the result; size-driving arguments and results above
//! 2^22 elements ([`MAX_SIZE_ARG`], [`MAX_RESULT_LEN`]) or above `max-table-size` refuse.
//!
//! [`lookup`] finds a row by class, name and descriptor; [`lookup_dispatched`] finds the row
//! a call declared on `Object`, `CharSequence`, `Comparable`, `Number` or `Appendable`
//! reaches on a receiver of a modelled class (`JdkInterpreter.DISPATCH_BY_RECEIVER`).

#![allow(
    clippy::many_single_char_names,
    reason = "the emulations keep the short names of the JDK and AOSP sources they port"
)]

mod android;
pub mod appended;
mod arrays;
mod base64;
mod boxes;
pub(crate) mod charset;
pub(crate) mod cipher;
pub(crate) mod digest;
pub(crate) mod floats;
pub(crate) mod inflate;
pub(crate) mod io;
mod math;
mod nio;
mod objects;
pub(crate) mod random;
pub mod ranges;
mod reflect_array;
pub(crate) mod stack;
pub(crate) mod strings;
mod table;
pub(crate) mod zip;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

pub use table::{CITATIONS, CLASSES, MEMBERS};

use crate::options::DeobfOptions;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, BoxKind, CharsetKind, EvalValue, Heap, Obj, ObjId};

pub use charset::{charset_by_name, decode as charset_decode};
pub use stack::{
    classify_jdk_throw, format_throwable, is_exception_class, is_jdk_exception_subtype,
    is_modelled_throwable,
};
pub use strings::java_hash;

/// The largest size-driving argument a JDK call accepts (`MAX_SIZE_ARG` of
/// `ReflectiveJdkHandler.java:55`): 2^22.
pub const MAX_SIZE_ARG: usize = 1 << 22;

/// The largest string or array a JDK call returns (`MAX_RESULT_LEN` of
/// `ReflectiveJdkHandler.java:55`): 2^22 elements.
pub const MAX_RESULT_LEN: usize = 1 << 22;

/// Where a member's value is computed (`docs/DEOBF.md` §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Home {
    /// In Rust, by the row's emulation.
    Rust,
    /// In the JVM helper (§3.4).
    Helper,
    /// By reflective resolution over the model (§8.1).
    Reflection,
    /// Nowhere: the member's result is not an evaluator value or fails §3.1, with the
    /// reason (§14).
    None(&'static str),
}

/// The emulation of a Rust row: the host, the row, and the arguments (the receiver first
/// for an instance member), returning the value (`None` for `void`).
pub type Imp = fn(&mut dyn Host, &JdkMember, &[EvalValue]) -> EvalResult<Option<EvalValue>>;

/// One member of the JDK table.
#[derive(Clone, Copy)]
pub struct JdkMember {
    /// The declaring class as calls name it, a descriptor (`Ljava/lang/String;`).
    pub class: &'static str,
    /// The member's name (`<init>` for a constructor).
    pub name: &'static str,
    /// The method descriptor, or the field's type for a static field.
    pub descriptor: &'static str,
    /// The plugin handler the row comes from (`StringHandler`, ...), or the plugin class
    /// that models it otherwise (`PureFold`, `Eval`).
    pub handler: &'static str,
    /// Where the value is computed.
    pub home: Home,
    /// The API level that added the member, from `api-versions.xml` of the API 37 SDK
    /// platform (`platforms/android-37.0/data/api-versions.xml`).
    pub api: u16,
    /// The key of the row's entry in [`CITATIONS`].
    pub cite: &'static str,
    /// The emulation of a [`Home::Rust`] row.
    pub imp: Option<Imp>,
}

impl std::fmt::Debug for JdkMember {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JdkMember")
            .field("class", &self.class)
            .field("name", &self.name)
            .field("descriptor", &self.descriptor)
            .field("handler", &self.handler)
            .field("home", &self.home)
            .field("api", &self.api)
            .field("cite", &self.cite)
            .finish_non_exhaustive()
    }
}

impl JdkMember {
    /// Whether the row is a static field.
    #[must_use]
    pub fn is_field(&self) -> bool {
        !self.descriptor.starts_with('(')
    }

    /// The parameter descriptors and the return descriptor of a method row.
    #[must_use]
    pub fn signature(&self) -> Option<(Vec<&'static str>, &'static str)> {
        dexrs_ir::split_method_descriptor(self.descriptor)
    }
}

/// The citation of a group of rows: the sources each was checked against, on both sides of
/// the API 24 change for `java.*` (§3.1), and the inputs it refuses because of a difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Citation {
    /// The key rows name.
    pub key: &'static str,
    /// The files read, each with the tags it was read at.
    pub sources: &'static [&'static str],
    /// The lowest API level from which the rows' folds are confirmed to compute the same
    /// result on every release (§3.6 P2); below it the rows refuse ([`Reason::Platform`]).
    pub confirmed_from: u16,
    /// What the rows refuse because the releases differ, and other remarks.
    pub note: &'static str,
}

/// A framework class the table names, with the API level that added it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JdkClass {
    /// The descriptor.
    pub class: &'static str,
    /// The API level that added it (`api-versions.xml`).
    pub api: u16,
}

/// What a JDK emulation needs from the evaluator that runs it.
pub trait Host {
    /// The evaluation's heap.
    fn heap(&self) -> &Heap;
    /// The evaluation's heap, mutably.
    fn heap_mut(&mut self) -> &mut Heap;
    /// The plugin's options.
    fn opts(&self) -> &DeobfOptions;
    /// Charges `units` of fuel.
    ///
    /// # Errors
    ///
    /// [`Reason::Budget`] when the fuel runs out.
    fn charge(&mut self, units: u64) -> EvalResult<()>;
    /// `obj.toString()` of a scratch object, by the program class's override (§3.2); a
    /// class without one refuses (identity-based output, §3.3).
    ///
    /// # Errors
    ///
    /// Whatever the override's evaluation refuses with.
    fn program_to_string(&mut self, obj: ObjId) -> EvalResult<Rc<[u16]>>;
    /// `obj.hashCode()` of a scratch object, by the program class's override.
    ///
    /// # Errors
    ///
    /// As [`program_to_string`](Self::program_to_string).
    fn program_hash_code(&mut self, obj: ObjId) -> EvalResult<i32>;
    /// `obj.equals(other)` of a scratch object, by the program class's override, or
    /// identity when the class does not override it.
    ///
    /// # Errors
    ///
    /// As [`program_to_string`](Self::program_to_string).
    fn program_equals(&mut self, obj: ObjId, other: &EvalValue) -> EvalResult<bool>;
    /// `obj.toString()` of a JDK object of the helper ([`Obj::Recipe`], §3.4), by the
    /// helper. Without one, [`Reason::HelperAbsent`].
    ///
    /// # Errors
    ///
    /// The helper's refusal, or [`Reason::HelperAbsent`] without a helper.
    fn recipe_to_string(&mut self, obj: ObjId) -> EvalResult<Rc<[u16]>> {
        let _ = obj;
        refuse(Reason::HelperAbsent, "toString of a helper object")
    }
    /// `obj.equals(other)` of a JDK object of the helper ([`Obj::Recipe`], §3.4), by the
    /// helper. Without one, [`Reason::HelperAbsent`].
    ///
    /// # Errors
    ///
    /// The helper's refusal, or [`Reason::HelperAbsent`] without a helper.
    fn recipe_equals(&mut self, obj: ObjId, other: &EvalValue) -> EvalResult<bool> {
        let _ = (obj, other);
        refuse(Reason::HelperAbsent, "equals of a helper object")
    }
    /// `toString()` of `obj`, an array or a reflected member of the sandbox.
    fn object_text(&self, _obj: ObjId) -> Option<String> {
        None
    }
    /// `toString()` of the `Class` of descriptor `class` in the sandbox, `None` where its kind
    /// is not known.
    fn class_text(&self, _class: &str) -> Option<String> {
        None
    }
    /// The text of `obj`, a `CharBuffer` of the sandbox.
    fn char_buffer(&self, _obj: ObjId) -> Option<Rc<[u16]>> {
        None
    }
    /// The class of every `Charset` on the sandbox's device, `None` outside the sandbox.
    fn charset_class(&self) -> Option<&'static str> {
        None
    }
    /// Whether the host is running in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox) (as
    /// opposed to strict [`EvalMode::PureFold`](crate::EvalMode::PureFold)).
    fn is_sandbox(&self) -> bool {
        false
    }
    /// The `Locale.toString()` text of `Locale.getDefault()`, `None` outside the sandbox.
    fn default_locale(&self) -> Option<Rc<str>> {
        None
    }
    /// Whether synthetic stack traces may be returned by `Thread.getStackTrace()` and
    /// `Throwable.getStackTrace()` (`docs/VM.md` §2).
    fn allow_stack_trace(&self) -> bool {
        false
    }
    /// Captures the active synthetic call stack (innermost frame first) for
    /// `Throwable.<init>` / `Thread.getStackTrace()`.
    fn capture_stack(&self) -> Vec<crate::stack::StackFrame> {
        Vec::new()
    }
}

/// The rows by (class, name, descriptor).
static INDEX: LazyLock<HashMap<(&'static str, &'static str, &'static str), usize>> =
    LazyLock::new(|| {
        MEMBERS
            .iter()
            .enumerate()
            .map(|(i, m)| ((m.class, m.name, m.descriptor), i))
            .collect()
    });

/// The rows by (class, name, parameter list), for dispatch through a covariant return.
static BY_PARAMS: LazyLock<HashMap<(&'static str, &'static str, &'static str), usize>> =
    LazyLock::new(|| {
        MEMBERS
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let params = m.descriptor.get(..=m.descriptor.find(')')?)?;
                Some(((m.class, m.name, params), i))
            })
            .collect()
    });

/// The row of member `name` with `descriptor` declared on `class`.
#[must_use]
pub fn lookup(class: &str, name: &str, descriptor: &str) -> Option<&'static JdkMember> {
    INDEX
        .get(&(class, name, descriptor))
        .and_then(|&i| MEMBERS.get(i))
        .or_else(|| {
            // Every modelled throwable shares `Throwable`'s constructors (`stack::
            // throwable_member`); code compiled against the SDK only names constructors the
            // class declares, so e.g. `IllegalStateException(String, Throwable)` resolves to
            // the `Throwable` row of the same descriptor.
            (name == "<init>" && class != "Ljava/lang/Throwable;" && is_modelled_throwable(class))
                .then(|| INDEX.get(&("Ljava/lang/Throwable;", name, descriptor)))
                .flatten()
                .and_then(|&i| MEMBERS.get(i))
        })
}

/// The classes whose instance calls dispatch on the receiver's run-time class
/// (`JdkInterpreter.DISPATCH_BY_RECEIVER`, and `ObjectHandler` for `Object`).
pub const DISPATCH_BY_RECEIVER: [&str; 5] = [
    "Ljava/lang/Object;",
    "Ljava/lang/CharSequence;",
    "Ljava/lang/Comparable;",
    "Ljava/lang/Number;",
    "Ljava/lang/Appendable;",
];

/// The row an instance call of `name` with `descriptor`, declared on `named`, reaches on a
/// receiver of the modelled class `runtime` at Android API level `min_sdk`: the row of `named`
/// itself when it is not one of [`DISPATCH_BY_RECEIVER`], else the row of `runtime` with the same
/// name and parameters (its return type may be covariant: `Appendable.append` returns
/// `Appendable`, `StringBuilder.append` a `StringBuilder`).
#[must_use]
pub fn lookup_dispatched(
    named: &str,
    runtime: &str,
    name: &str,
    descriptor: &str,
    min_sdk: u32,
) -> Option<&'static JdkMember> {
    // `Checksum.update(byte[])` was added as a default method in Android API 33 (Java 9);
    // direct `CRC32.update(byte[])` and `Adler32.update(byte[])` remain API 1.
    if named == "Ljava/util/zip/Checksum;"
        && name == "update"
        && descriptor == "([B)V"
        && min_sdk < 33
    {
        return None;
    }
    if named == runtime || !DISPATCH_BY_RECEIVER.contains(&named) {
        if let Some(m) = lookup(named, name, descriptor) {
            return Some(m);
        }
        if named != runtime && !is_jdk_supertype(runtime, named) {
            return None;
        }
    }
    if let Some(m) = lookup(runtime, name, descriptor) {
        return Some(m);
    }
    let params = descriptor.get(..=descriptor.find(')')?)?;
    BY_PARAMS
        .get(&(runtime, name, params))
        .and_then(|&i| MEMBERS.get(i))
}

/// The JDK supertypes of the modelled classes, for casts, `instance-of` and dispatch.
#[must_use]
pub fn jdk_supertypes(class: &str) -> &'static [&'static str] {
    const SERIAL: &str = "Ljava/io/Serializable;";
    const CMP: &str = "Ljava/lang/Comparable;";
    const CS: &str = "Ljava/lang/CharSequence;";
    const NUM: &str = "Ljava/lang/Number;";
    match class {
        "Ljava/lang/String;" => &[SERIAL, CMP, CS],
        "Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;" => &[
            "Ljava/lang/AbstractStringBuilder;",
            SERIAL,
            "Ljava/lang/Appendable;",
            CS,
        ],
        // The boxes, and the JDK objects of the helper that are numbers (§3.4).
        "Ljava/lang/Integer;"
        | "Ljava/lang/Long;"
        | "Ljava/lang/Short;"
        | "Ljava/lang/Byte;"
        | "Ljava/lang/Float;"
        | "Ljava/lang/Double;"
        | "Ljava/math/BigInteger;"
        | "Ljava/math/BigDecimal;" => &[NUM, SERIAL, CMP],
        "Ljava/lang/Boolean;" | "Ljava/lang/Character;" => &[SERIAL, CMP],
        "Ljava/util/Random;" | "Ljava/lang/StackTraceElement;" | "Ljava/lang/Throwable;" => {
            &[SERIAL]
        }
        "Ljava/io/BufferedInputStream;" => &[
            "Ljava/io/FilterInputStream;",
            "Ljava/io/InputStream;",
            "Ljava/io/Closeable;",
            "Ljava/lang/AutoCloseable;",
        ],
        "Ljava/io/DataInputStream;" => &[
            "Ljava/io/FilterInputStream;",
            "Ljava/io/InputStream;",
            "Ljava/io/DataInput;",
            "Ljava/io/Closeable;",
            "Ljava/lang/AutoCloseable;",
        ],
        "Ljava/util/zip/CRC32;" | "Ljava/util/zip/Adler32;" => &["Ljava/util/zip/Checksum;"],
        // `java.lang.Class` implements these from API 1 (`Constable` and the
        // `TypeDescriptor`s only in recent releases, so they are not listed).
        "Ljava/lang/Class;" => &[
            SERIAL,
            "Ljava/lang/reflect/GenericDeclaration;",
            "Ljava/lang/reflect/Type;",
            "Ljava/lang/reflect/AnnotatedElement;",
        ],
        "Ljava/security/MessageDigest;" => &["Ljava/security/MessageDigestSpi;"],
        "Ljava/nio/charset/Charset;" => &[CMP],
        "Ljava/util/Locale;" => &["Ljava/lang/Cloneable;", SERIAL],
        "Ljava/nio/ByteBuffer;" => &["Ljava/nio/Buffer;", CMP],
        "Ljava/nio/CharBuffer;" => &["Ljava/nio/Buffer;", CMP, "Ljava/lang/Appendable;", CS],
        "Ljava/nio/ShortBuffer;" | "Ljava/nio/IntBuffer;" | "Ljava/nio/LongBuffer;" => {
            &["Ljava/nio/Buffer;", CMP]
        }
        // The other JDK objects of the helper (§3.4), by the classes of API 1.
        "Ljava/math/RoundingMode;" => &["Ljava/lang/Enum;", SERIAL, CMP],
        "Ljavax/crypto/spec/SecretKeySpec;" => &[
            "Ljava/security/spec/KeySpec;",
            "Ljavax/crypto/SecretKey;",
            "Ljava/security/Key;",
            SERIAL,
        ],
        "Ljavax/crypto/spec/IvParameterSpec;" | "Ljavax/crypto/spec/GCMParameterSpec;" => {
            &["Ljava/security/spec/AlgorithmParameterSpec;"]
        }
        "Ljavax/crypto/Mac;" => &["Ljava/lang/Cloneable;"],
        // Reflective handles (§8.1), by the interfaces of API 1.
        "Ljava/lang/reflect/Method;"
        | "Ljava/lang/reflect/Constructor;"
        | "Ljava/lang/reflect/Field;" => &[
            "Ljava/lang/reflect/AccessibleObject;",
            "Ljava/lang/reflect/Member;",
            "Ljava/lang/reflect/AnnotatedElement;",
        ],
        "Ljava/lang/Thread;" => &["Ljava/lang/Runnable;"],
        "Ljava/io/InputStream;" => &["Ljava/io/Closeable;", "Ljava/lang/AutoCloseable;"],
        "Ljava/io/ByteArrayInputStream;" => &[
            "Ljava/io/InputStream;",
            "Ljava/io/Closeable;",
            "Ljava/lang/AutoCloseable;",
        ],
        "Ljava/io/OutputStream;" => &[
            "Ljava/io/Closeable;",
            "Ljava/io/Flushable;",
            "Ljava/lang/AutoCloseable;",
        ],
        "Ljava/io/ByteArrayOutputStream;" => &[
            "Ljava/io/OutputStream;",
            "Ljava/io/Closeable;",
            "Ljava/io/Flushable;",
            "Ljava/lang/AutoCloseable;",
        ],
        "Ljava/lang/Exception;" | "Ljava/lang/Error;" => &["Ljava/lang/Throwable;", SERIAL],
        "Ljava/lang/RuntimeException;" => {
            &["Ljava/lang/Exception;", "Ljava/lang/Throwable;", SERIAL]
        }
        c if stack::is_exception_class(c) => &["Ljava/lang/Throwable;", SERIAL],
        _ => &[],
    }
}

/// Whether `sup` is `Object` or one of [`jdk_supertypes`] of `class` (including standard JDK
/// exception inheritance).
#[must_use]
pub fn is_jdk_supertype(class: &str, sup: &str) -> bool {
    sup == "Ljava/lang/Object;"
        || jdk_supertypes(class).contains(&sup)
        || stack::is_jdk_exception_subtype(class, sup)
}

/// The citation of key `key`.
#[must_use]
pub fn citation(key: &str) -> Option<&'static Citation> {
    CITATIONS.iter().find(|c| c.key == key)
}

/// The API level that added framework class `class`, `None` when the table does not name it.
#[must_use]
pub fn class_api(class: &str) -> Option<u16> {
    CLASSES.iter().find(|c| c.class == class).map(|c| c.api)
}

/// Runs a [`Home::Rust`] row over `args` (the receiver first for an instance member):
/// checks the row's citation against `min-sdk`, charges §3.3's fuel for the arguments and
/// the result, and bounds the result's size.
///
/// # Errors
///
/// [`Reason::HelperAbsent`], [`Reason::Reflection`] or [`Reason::Unmodelled`] for a row
/// whose home is not Rust; [`Reason::Platform`] when `min-sdk` is below the row's confirmed
/// level; [`Reason::Size`] for a result above the bounds; the emulation's own refusals.
pub fn call(
    host: &mut dyn Host,
    m: &JdkMember,
    args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    let imp = match (m.home, m.imp) {
        (Home::Rust, Some(imp)) => imp,
        (Home::Helper, _) => return refuse(Reason::HelperAbsent, m.name),
        (Home::Reflection, _) => return refuse(Reason::Reflection, m.name),
        _ => return refuse(Reason::Unmodelled, m.name),
    };
    if let Some(c) = citation(m.cite) {
        if u32::from(c.confirmed_from) > host.opts().min_sdk {
            return refuse(Reason::Platform, m.name);
        }
    }
    // The receiver of an instance member is charged as a string or array only: a
    // builder's or digest's own members charge the work they do on it (an `append` is
    // amortised O(1), so charging the builder's length there would make a loop of appends
    // quadratic in fuel).
    let instance = m
        .signature()
        .is_some_and(|(params, _)| args.len() == params.len() + 1);
    let skip_arg_elements = (m.class == "Ljava/lang/Object;" && m.name == "getClass")
        || (m.class == "Ljava/nio/ByteBuffer;" && m.name == "wrap")
        || (matches!(
            m.class,
            "Ljava/io/InputStream;" | "Ljava/io/ByteArrayInputStream;"
        ) && m.name == "read");
    let mut units: u64 = 1;
    if !skip_arg_elements {
        for (i, a) in args.iter().enumerate() {
            let n = if instance && i == 0 {
                elements(host.heap(), a)
            } else {
                content_len(host.heap(), a)
            };
            units = units.saturating_add(n as u64);
        }
    }
    host.charge(units)?;
    let out = imp(host, m, args)?;
    if let Some(v) = &out {
        let n = elements(host.heap(), v);
        if n > MAX_RESULT_LEN || n > host.opts().max_table_size as usize {
            return refuse(Reason::Size, "result");
        }
        host.charge(n as u64)?;
    }
    Ok(out)
}

/// The elements of a string or array value, 0 for anything else.
#[must_use]
pub fn elements(heap: &Heap, v: &EvalValue) -> usize {
    match v {
        EvalValue::Ref(id) => match heap.get(*id) {
            Some(Obj::Str(s)) => s.len(),
            Some(Obj::Array(a)) => a.data.len(),
            _ => 0,
        },
        _ => 0,
    }
}

/// What reading all of a value costs: the elements of a string or array, the code units of
/// a builder, the bytes a digest holds; 0 for anything else. An argument that a member
/// reads, copies, hashes or compares is charged this (§3.3).
#[must_use]
pub fn content_len(heap: &Heap, v: &EvalValue) -> usize {
    match v {
        EvalValue::Ref(id) => match heap.get(*id) {
            Some(Obj::Str(s)) => s.len(),
            Some(Obj::Array(a)) => a.data.len(),
            Some(Obj::Builder { text, .. }) => text.len(),
            Some(Obj::Digest { data, .. }) => data.len(),
            _ => 0,
        },
        _ => 0,
    }
}

// Argument readers shared by the emulations.

/// Argument `i`.
pub(crate) fn arg(args: &[EvalValue], i: usize) -> EvalResult<&EvalValue> {
    args.get(i)
        .ok_or_else(|| Refusal::new(Reason::Unmodelled, "argument count"))
}

/// Argument `i` as an `int` (or `boolean`, `byte`, `char`, `short`).
pub(crate) fn int(args: &[EvalValue], i: usize) -> EvalResult<i32> {
    match arg(args, i)? {
        EvalValue::I32(v) => Ok(*v),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque argument"),
        EvalValue::Par(_) => refuse(Reason::Opaque, "parity argument"),
        _ => refuse(Reason::Unmodelled, "not an int"),
    }
}

/// Argument `i` as a `long`.
pub(crate) fn long(args: &[EvalValue], i: usize) -> EvalResult<i64> {
    match arg(args, i)? {
        EvalValue::I64(v) => Ok(*v),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque argument"),
        EvalValue::Par(_) => refuse(Reason::Opaque, "parity argument"),
        _ => refuse(Reason::Unmodelled, "not a long"),
    }
}

/// Argument `i` as a `float`.
pub(crate) fn float(args: &[EvalValue], i: usize) -> EvalResult<f32> {
    int(args, i).map(|b| f32::from_bits(b as u32))
}

/// Argument `i` as a `double`.
pub(crate) fn double(args: &[EvalValue], i: usize) -> EvalResult<f64> {
    long(args, i).map(|b| f64::from_bits(b as u64))
}

/// Argument `i` as a non-null string; `null` throws `NullPointerException` in the original.
pub(crate) fn string(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<Rc<[u16]>> {
    host.heap()
        .str_of(arg(args, i)?)?
        .ok_or_else(|| Refusal::new(Reason::Throws, "null string"))
}

/// Argument `i` as a string or `null`.
pub(crate) fn string_or_null(
    host: &dyn Host,
    args: &[EvalValue],
    i: usize,
) -> EvalResult<Option<Rc<[u16]>>> {
    host.heap().str_of(arg(args, i)?)
}

/// The contents of a `CharSequence` the evaluator models (a string, a builder and, in the
/// sandbox, a `CharBuffer`; the views of a pure fold refuse), `None` for `null`.
pub(crate) fn char_seq(host: &dyn Host, v: &EvalValue) -> EvalResult<Option<Rc<[u16]>>> {
    match v {
        v if v.is_null() => Ok(None),
        EvalValue::Ref(id) => match host.heap().get(*id) {
            Some(Obj::Str(s)) => Ok(Some(Rc::clone(s))),
            Some(Obj::Builder { text, .. }) => Ok(Some(Rc::from(&text[..]))),
            _ => match host.char_buffer(*id) {
                Some(text) => Ok(Some(text)),
                None => refuse(Reason::Unmodelled, "not a CharSequence"),
            },
        },
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque CharSequence"),
        _ => refuse(Reason::Unmodelled, "not a CharSequence"),
    }
}

/// Argument `i` as a non-null `CharSequence`'s contents.
pub(crate) fn char_seq_arg(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<Rc<[u16]>> {
    char_seq(host, arg(args, i)?)?.ok_or_else(|| Refusal::new(Reason::Throws, "null CharSequence"))
}

/// Argument `i` as a non-null array's data, cloned.
pub(crate) fn array_data(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<ArrData> {
    match host.heap().array_of(arg(args, i)?)? {
        Some(a) => Ok(a.data.clone()),
        None => refuse(Reason::Throws, "null array"),
    }
}

/// Argument `i` as a non-null `byte[]`, cloned.
pub(crate) fn bytes(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<Vec<i8>> {
    match array_data(host, args, i)? {
        ArrData::B(v) => Ok(v),
        _ => refuse(Reason::Unmodelled, "not a byte[]"),
    }
}

/// Argument `i` as a non-null `char[]`, cloned.
pub(crate) fn chars(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<Vec<u16>> {
    match array_data(host, args, i)? {
        ArrData::C(v) => Ok(v),
        _ => refuse(Reason::Unmodelled, "not a char[]"),
    }
}

/// Argument `i` as a size-driving `int`: non-negative (a negative one throws in the
/// original) and at most [`MAX_SIZE_ARG`] and `max-table-size`.
pub(crate) fn size_arg(host: &dyn Host, args: &[EvalValue], i: usize) -> EvalResult<usize> {
    let n = int(args, i)?;
    if n < 0 {
        return refuse(Reason::Throws, "negative size");
    }
    let n = n as usize;
    if n > MAX_SIZE_ARG || n > host.opts().max_table_size as usize {
        return refuse(Reason::Size, "size argument");
    }
    Ok(n)
}

/// The range `[off, off + len)` of a sequence of length `total`, refused (the original
/// throws) when it is out of bounds.
pub(crate) fn range_of(off: i32, len: i32, total: usize) -> EvalResult<(usize, usize)> {
    let (Ok(off), Ok(len)) = (usize::try_from(off), usize::try_from(len)) else {
        return refuse(Reason::Throws, "negative offset");
    };
    match off.checked_add(len) {
        Some(end) if end <= total => Ok((off, end)),
        _ => refuse(Reason::Throws, "range out of bounds"),
    }
}

/// The range `[begin, end)` of a sequence of length `total` (`substring`'s check).
pub(crate) fn begin_end(begin: i32, end: i32, total: usize) -> EvalResult<(usize, usize)> {
    match (usize::try_from(begin), usize::try_from(end)) {
        (Ok(b), Ok(e)) if b <= e && e <= total => Ok((b, e)),
        _ => refuse(Reason::Throws, "range out of bounds"),
    }
}

/// A new string value.
pub(crate) fn new_string(
    host: &mut dyn Host,
    units: impl Into<Rc<[u16]>>,
) -> EvalResult<Option<EvalValue>> {
    let units = units.into();
    check_len(host, units.len())?;
    host.heap_mut().string(units).map(Some)
}

/// A new array value of type `ty`.
pub(crate) fn new_array(
    host: &mut dyn Host,
    ty: &str,
    data: ArrData,
) -> EvalResult<Option<EvalValue>> {
    check_len(host, data.len())?;
    host.heap_mut().array(ty, data).map(Some)
}

/// Refuses a string or array longer than §3.3's bounds.
pub(crate) fn check_len(host: &dyn Host, n: usize) -> EvalResult<()> {
    if n > MAX_RESULT_LEN || n > host.opts().max_table_size as usize {
        refuse(Reason::Size, "result length")
    } else {
        Ok(())
    }
}

/// An `int` result.
#[allow(
    clippy::unnecessary_wraps,
    reason = "the shape every emulation returns"
)]
pub(crate) fn ok_int(v: i32) -> EvalResult<Option<EvalValue>> {
    Ok(Some(EvalValue::I32(v)))
}

/// A `long` result.
#[allow(
    clippy::unnecessary_wraps,
    reason = "the shape every emulation returns"
)]
pub(crate) fn ok_long(v: i64) -> EvalResult<Option<EvalValue>> {
    Ok(Some(EvalValue::I64(v)))
}

/// A `boolean` result.
#[allow(
    clippy::unnecessary_wraps,
    reason = "the shape every emulation returns"
)]
pub(crate) fn ok_bool(v: bool) -> EvalResult<Option<EvalValue>> {
    Ok(Some(EvalValue::I32(i32::from(v))))
}

/// The string form `String.valueOf(Object)` gives of `v` (§3.2, §3.3): a string itself, a
/// builder's contents, a box's `toString` (refused for `Float` and `Double` outside the
/// sandbox, §3.2), `"null"`,
/// a scratch object's `toString` override, in the sandbox a class's kind and name; anything
/// else refuses (identity-based output, or a `toString` this evaluator does not model, such as
/// `Locale`'s).
///
/// # Errors
///
/// [`Reason::Identity`] for a value whose `toString` is `Object`'s, [`Reason::Platform`]
/// for a floating box outside the sandbox, [`Reason::Opaque`] for an opaque value, [`Reason::Unmodelled`] for a
/// `Locale`.
pub fn to_string(host: &mut dyn Host, v: &EvalValue) -> EvalResult<Rc<[u16]>> {
    match v {
        v if v.is_null() => Ok(utf16("null")),
        EvalValue::Ref(id) => {
            let id = *id;
            // Only what the string form needs is read; the object is never copied.
            match host.heap().get(id) {
                Some(Obj::Str(s)) => Ok(Rc::clone(s)),
                Some(Obj::Builder { text, .. }) => Ok(Rc::from(&text[..])),
                Some(Obj::Boxed(k @ (BoxKind::Float | BoxKind::Double), bits))
                    if host.is_sandbox() =>
                {
                    Ok(utf16(&floats::decimal_text(*k == BoxKind::Float, *bits)))
                }
                Some(Obj::Boxed(k, bits)) => boxes::box_to_string(*k, *bits),
                Some(Obj::Scratch(_)) => host.program_to_string(id),
                Some(Obj::Recipe { .. }) => host.recipe_to_string(id),
                // The session's numbers print their value; its other objects their identity.
                Some(Obj::Remote { class, .. })
                    if matches!(
                        &**class,
                        "Ljava/math/BigInteger;" | "Ljava/math/BigDecimal;"
                    ) =>
                {
                    host.recipe_to_string(id)
                }
                Some(Obj::Exception {
                    class,
                    message,
                    message_known,
                    ..
                }) => {
                    if !*message_known && !host.is_sandbox() {
                        return refuse(
                            Reason::Unmodelled,
                            "runtime exception message varies across ART versions",
                        );
                    }
                    let s = stack::format_throwable(class, message.as_deref());
                    Ok(utf16(&s))
                }
                Some(Obj::StackTraceElement(f)) => Ok(utf16(&f.to_string())),
                Some(Obj::Locale(tag)) if host.is_sandbox() => Ok(utf16(tag)),
                Some(Obj::Locale(_)) => refuse(Reason::Unmodelled, "Locale.toString"),
                _ if host.is_sandbox() => match host.object_text(id) {
                    Some(text) => Ok(utf16(&text)),
                    None => refuse(Reason::Identity, "toString"),
                },
                _ => refuse(Reason::Identity, "toString"),
            }
        }
        EvalValue::Class(class) => match host.class_text(class) {
            Some(text) => Ok(utf16(&text)),
            None => refuse(Reason::Identity, "toString"),
        },
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "toString of opaque"),
        _ => refuse(Reason::Identity, "toString"),
    }
}

/// `v.hashCode()` for a value with a defined hash (§3.2, §3.3): a string, a box, a
/// `Charset` (its name's), a scratch object's override; anything else refuses.
///
/// # Errors
///
/// [`Reason::Identity`] for a value whose `hashCode` is `Object`'s or not modelled,
/// [`Reason::Opaque`] for an opaque value.
pub fn hash_code(host: &mut dyn Host, v: &EvalValue) -> EvalResult<i32> {
    match v {
        EvalValue::Ref(id) => {
            let id = *id;
            match host.heap().get(id) {
                Some(Obj::Str(s)) => Ok(java_hash(s)),
                Some(Obj::Boxed(k, bits)) => Ok(boxes::box_hash(*k, *bits)),
                Some(Obj::Charset(c)) => Ok(java_hash(&utf16(c.name()))),
                Some(Obj::StackTraceElement(f)) => Ok(stack::stack_frame_hash(f)),
                Some(Obj::Scratch(_)) => host.program_hash_code(id),
                Some(Obj::Array(_)) if host.is_sandbox() => {
                    Ok(crate::android_sandbox::sandbox_identity_hash(id))
                }
                _ => refuse(Reason::Identity, "hashCode"),
            }
        }
        EvalValue::Class(class) if host.is_sandbox() => {
            Ok(crate::android_sandbox::sandbox_class_identity_hash(class))
        }
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "hashCode of opaque"),
        _ => refuse(Reason::Identity, "hashCode"),
    }
}

/// How `equals` of a modelled object is decided.
enum EqualsBy {
    /// A string: by its code units.
    Str(Rc<[u16]>),
    /// A box: by kind and value.
    Boxed(BoxKind, i64),
    /// A `Charset`: by charset.
    Charset(CharsetKind),
    /// A `Locale`: by language and country (`Locale.equals` is specified by content).
    Locale(Rc<str>),
    /// A `StackTraceElement`: by content.
    StackTraceElement(crate::stack::StackFrame),
    /// A scratch object: its class's override, or identity.
    Scratch,
    /// A JDK object of the helper: the helper's `equals`.
    Recipe,
    /// `Object.equals`, identity, which is sound only for objects the original allocates
    /// afresh as the evaluator does: builders, arrays, `Random`, `MessageDigest`, exceptions,
    /// byte-array streams.
    Identity,
}

/// `a.equals(b)` with `a` non-null, by `a`'s run-time class: content for strings, boxes,
/// charsets and locales; identity for builders, arrays, `Random` and `MessageDigest`
/// (fresh objects in the original too); a scratch object's override. Any other modelled
/// object refuses: `ByteBuffer` and `CharBuffer` compare by content, and the `Base64`
/// codecs are shared instances in the original (`getEncoder()` returns one object) where
/// the evaluator makes a new one per read.
///
/// # Errors
///
/// [`Reason::Throws`] when `a` is `null`, [`Reason::Opaque`] for an opaque `a`, or an
/// opaque `b` that content equality would have to read; [`Reason::Identity`] for an object
/// whose identity the evaluator does not model.
pub fn equals(host: &mut dyn Host, a: &EvalValue, b: &EvalValue) -> EvalResult<bool> {
    let EvalValue::Ref(id) = a else {
        return match a {
            a if a.is_null() => refuse(Reason::Throws, "equals on null"),
            EvalValue::Class(c) => Ok(matches!(b, EvalValue::Class(d) if c == d)),
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "equals on opaque"),
            _ => refuse(Reason::Unmodelled, "equals"),
        };
    };
    let id = *id;
    let by = match host.heap().get(id) {
        Some(Obj::Str(s)) => EqualsBy::Str(Rc::clone(s)),
        Some(Obj::Boxed(k, bits)) => EqualsBy::Boxed(*k, *bits),
        Some(Obj::Charset(c)) => EqualsBy::Charset(*c),
        Some(Obj::Locale(l)) => EqualsBy::Locale(Rc::clone(l)),
        Some(Obj::StackTraceElement(f)) => EqualsBy::StackTraceElement(f.clone()),
        Some(Obj::Scratch(_)) => EqualsBy::Scratch,
        Some(Obj::Recipe { .. }) => EqualsBy::Recipe,
        Some(
            Obj::Builder { .. }
            | Obj::Array(_)
            | Obj::Random(_)
            | Obj::Digest { .. }
            | Obj::Exception { .. }
            | Obj::ByteArrayStream { .. }
            | Obj::ByteArrayOut(_)
            | Obj::DataInputStream { .. }
            | Obj::BufferedInputStream { .. }
            | Obj::Checksum { .. },
        ) => EqualsBy::Identity,
        Some(
            Obj::B64Encoder { .. }
            | Obj::B64Decoder(_)
            | Obj::ByteBuffer { .. }
            | Obj::CharView { .. }
            | Obj::NumView { .. }
            | Obj::Member { .. }
            | Obj::Uninit(_)
            | Obj::Thread
            | Obj::Remote { .. },
        ) => {
            return refuse(
                Reason::Identity,
                "equals of a shared or content-compared object",
            );
        }
        None => return refuse(Reason::Unmodelled, "dangling"),
    };
    match by {
        EqualsBy::Scratch => return host.program_equals(id, b),
        EqualsBy::Recipe => return host.recipe_equals(id, b),
        _ => {}
    }
    let other = match b {
        b if b.is_null() => return Ok(false),
        EvalValue::Opaque(_) => return refuse(Reason::Opaque, "equals with opaque"),
        EvalValue::Ref(other) => *other,
        _ => return Ok(false),
    };
    let heap = host.heap();
    let Some(o) = heap.get(other) else {
        return refuse(Reason::Unmodelled, "dangling");
    };
    Ok(match (by, o) {
        (EqualsBy::Str(s), Obj::Str(t)) => s == *t,
        (EqualsBy::Boxed(k, bits), Obj::Boxed(k2, bits2)) => {
            boxes::box_equals(k, bits, *k2, *bits2)
        }
        (EqualsBy::Charset(c), Obj::Charset(d)) => c == *d,
        (EqualsBy::Locale(l), Obj::Locale(m)) => l == *m,
        (EqualsBy::StackTraceElement(f), Obj::StackTraceElement(g)) => f == *g,
        (EqualsBy::Identity, _) => other == id,
        _ => false,
    })
}

/// The `Locale` constants §5.2 models (`Locale.ROOT`, `ENGLISH`, `US`, `UK`, `CANADA`), by
/// language and country (§3.5): `""`, `en`, `en_US`, `en_GB`, `en_CA`.
pub(crate) fn locale_field(
    host: &mut dyn Host,
    m: &JdkMember,
    _args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    let tag = match m.name {
        "ROOT" => "",
        "ENGLISH" => "en",
        "US" => "en_US",
        "UK" => "en_GB",
        "CANADA" => "en_CA",
        _ => return refuse(Reason::Unmodelled, "Locale field"),
    };
    host.heap_mut()
        .alloc(Obj::Locale(Rc::from(tag)))
        .map(|id| Some(EvalValue::Ref(id)))
}

/// The language of a modelled `Locale`'s language and country (`en` of `en_US`).
pub(crate) fn locale_language(tag: &str) -> &str {
    tag.split('_').next().unwrap_or("")
}

/// `Boolean.TRUE` and `Boolean.FALSE`.
pub(crate) fn boolean_constant_field(
    host: &mut dyn Host,
    m: &JdkMember,
    _args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    let bit = match m.name {
        "TRUE" => 1,
        "FALSE" => 0,
        _ => return refuse(Reason::Unmodelled, "Boolean field"),
    };
    host.heap_mut()
        .alloc(Obj::Boxed(BoxKind::Boolean, bit))
        .map(|id| Some(EvalValue::Ref(id)))
}

/// The primitive `TYPE` fields of the wrapper classes: `int.class` and friends.
pub(crate) fn type_field(
    _host: &mut dyn Host,
    m: &JdkMember,
    _args: &[EvalValue],
) -> EvalResult<Option<EvalValue>> {
    let prim = match m.class {
        "Ljava/lang/Void;" => "V",
        other => BoxKind::of_class(other)
            .map(BoxKind::prim)
            .ok_or(Refusal::new(Reason::Unmodelled, "TYPE field"))?,
    };
    Ok(Some(EvalValue::Class(Rc::from(prim))))
}

/// UTF-16 code units of a Rust string.
pub(crate) fn utf16(s: &str) -> Rc<[u16]> {
    s.encode_utf16().collect::<Vec<u16>>().into()
}

/// The charset `v` denotes: a `Charset` object, or `null`.
pub(crate) fn charset_of(host: &dyn Host, v: &EvalValue) -> EvalResult<CharsetKind> {
    match v {
        EvalValue::Ref(id) => match host.heap().get(*id) {
            Some(Obj::Charset(c)) => Ok(*c),
            _ => refuse(Reason::Unmodelled, "not a Charset"),
        },
        v if v.is_null() => refuse(Reason::Throws, "null charset"),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque charset"),
        _ => refuse(Reason::Unmodelled, "not a Charset"),
    }
}

/// The box `v` refers to.
pub(crate) fn boxed(host: &dyn Host, v: &EvalValue) -> EvalResult<(BoxKind, i64)> {
    match v {
        EvalValue::Ref(id) => match host.heap().get(*id) {
            Some(Obj::Boxed(k, bits)) => Ok((*k, *bits)),
            _ => refuse(Reason::Unmodelled, "not a box"),
        },
        v if v.is_null() => refuse(Reason::Throws, "null box"),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque box"),
        _ => refuse(Reason::Unmodelled, "not a box"),
    }
}

#[cfg(test)]
pub(crate) mod testhost;

#[cfg(test)]
mod tests;
