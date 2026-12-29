//! Pure-Rust emulations of `java.lang.Thread`, `java.lang.Throwable` (and standard exception
//! subclasses), and `java.lang.StackTraceElement`, plus the standard JDK exception hierarchy
//! (`docs/VM.md` §2).

use super::{Host, JdkMember, arg, java_hash, new_string, ok_bool, ok_int, string_or_null, utf16};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::stack::StackFrame;
use crate::value::{ArrData, EvalValue, ExceptionInfo, Obj, ObjId};

type R = EvalResult<Option<EvalValue>>;

/// Direct superclass of a standard JDK exception or error class, `None` when not listed.
#[must_use]
pub fn exception_superclass(class: &str) -> Option<&'static str> {
    Some(match class {
        "Ljava/lang/Throwable;" => "Ljava/lang/Object;",
        "Ljava/lang/Exception;" | "Ljava/lang/Error;" => "Ljava/lang/Throwable;",
        // RuntimeException & direct Exception subclasses
        "Ljava/lang/RuntimeException;"
        | "Ljava/io/IOException;"
        | "Ljava/lang/ReflectiveOperationException;"
        | "Ljava/security/GeneralSecurityException;"
        | "Ljava/util/zip/DataFormatException;"
        | "Ljava/text/ParseException;"
        | "Ljava/lang/CloneNotSupportedException;"
        | "Ljava/lang/InterruptedException;"
        | "Ljava/util/concurrent/ExecutionException;"
        | "Ljava/util/concurrent/TimeoutException;"
        | "Ljava/net/URISyntaxException;"
        | "Lorg/json/JSONException;"
        | "Lorg/xmlpull/v1/XmlPullParserException;"
        | "Landroid/system/ErrnoException;"
        | "Landroid/util/AndroidException;" => "Ljava/lang/Exception;",
        "Landroid/content/pm/PackageManager$NameNotFoundException;"
        | "Landroid/os/RemoteException;"
        | "Landroid/provider/Settings$SettingNotFoundException;" => {
            "Landroid/util/AndroidException;"
        }
        "Landroid/os/DeadObjectException;" => "Landroid/os/RemoteException;",
        "Ljava/util/concurrent/CancellationException;"
        | "Ljava/nio/InvalidMarkException;"
        | "Ljava/nio/channels/NonReadableChannelException;"
        | "Ljava/nio/channels/NonWritableChannelException;" => "Ljava/lang/IllegalStateException;",
        "Ljava/nio/ReadOnlyBufferException;" => "Ljava/lang/UnsupportedOperationException;",
        "Ljava/util/InputMismatchException;" => "Ljava/util/NoSuchElementException;",
        "Ljava/util/MissingFormatArgumentException;"
        | "Ljava/util/MissingFormatWidthException;"
        | "Ljava/util/DuplicateFormatFlagsException;"
        | "Ljava/util/IllegalFormatFlagsException;"
        | "Ljava/util/IllegalFormatWidthException;"
        | "Ljava/util/IllegalFormatPrecisionException;"
        | "Ljava/util/IllegalFormatCodePointException;"
        | "Ljava/util/FormatFlagsConversionMismatchException;"
        | "Ljava/util/IllegalFormatConversionException;"
        | "Ljava/util/UnknownFormatConversionException;" => "Ljava/util/IllegalFormatException;",
        "Ljava/nio/file/NoSuchFileException;"
        | "Ljava/nio/file/AccessDeniedException;"
        | "Ljava/nio/file/NotLinkException;"
        | "Ljava/nio/file/FileAlreadyExistsException;" => "Ljava/nio/file/FileSystemException;",
        "Ljava/net/ConnectException;" => "Ljava/net/SocketException;",
        "Ljava/net/SocketTimeoutException;" => "Ljava/io/InterruptedIOException;",
        "Ljava/lang/NullPointerException;"
        | "Ljava/lang/ArithmeticException;"
        | "Ljava/lang/ClassCastException;"
        | "Ljava/lang/IndexOutOfBoundsException;"
        | "Ljava/lang/NegativeArraySizeException;"
        | "Ljava/lang/ArrayStoreException;"
        | "Ljava/lang/IllegalArgumentException;"
        | "Ljava/lang/IllegalStateException;"
        | "Ljava/lang/UnsupportedOperationException;"
        | "Ljava/lang/SecurityException;"
        | "Ljava/nio/BufferUnderflowException;"
        | "Ljava/nio/BufferOverflowException;"
        | "Ljava/util/NoSuchElementException;"
        | "Ljava/util/EmptyStackException;"
        | "Ljava/util/ConcurrentModificationException;"
        | "Ljava/lang/IllegalMonitorStateException;"
        | "Ljava/lang/TypeNotPresentException;"
        | "Ljava/lang/reflect/UndeclaredThrowableException;"
        | "Ljava/util/MissingResourceException;"
        | "Ljava/util/concurrent/RejectedExecutionException;"
        | "Landroid/os/BadParcelableException;"
        | "Landroid/view/WindowManager$BadTokenException;"
        | "Landroid/database/SQLException;"
        | "Landroid/content/ActivityNotFoundException;"
        | "Landroid/content/res/Resources$NotFoundException;" => "Ljava/lang/RuntimeException;",
        "Landroid/database/sqlite/SQLiteException;" => "Landroid/database/SQLException;",
        "Ljava/lang/ArrayIndexOutOfBoundsException;"
        | "Ljava/lang/StringIndexOutOfBoundsException;" => "Ljava/lang/IndexOutOfBoundsException;",
        "Ljava/lang/IllegalThreadStateException;"
        | "Ljava/security/InvalidParameterException;"
        | "Ljava/util/IllegalFormatException;"
        | "Ljava/lang/NumberFormatException;"
        | "Ljava/nio/charset/IllegalCharsetNameException;"
        | "Ljava/nio/charset/UnsupportedCharsetException;" => {
            "Ljava/lang/IllegalArgumentException;"
        }
        // Checked exception subclasses
        "Ljava/io/UnsupportedEncodingException;"
        | "Ljava/io/EOFException;"
        | "Ljava/io/UTFDataFormatException;"
        | "Ljava/io/FileNotFoundException;"
        | "Ljava/io/CharConversionException;"
        | "Ljava/io/InterruptedIOException;"
        | "Ljava/io/ObjectStreamException;"
        | "Ljava/io/SyncFailedException;"
        | "Ljava/net/SocketException;"
        | "Ljava/net/UnknownHostException;"
        | "Ljava/net/MalformedURLException;"
        | "Ljava/util/zip/ZipException;"
        | "Ljava/nio/file/FileSystemException;"
        | "Ljava/nio/channels/ClosedChannelException;"
        | "Ljavax/net/ssl/SSLException;"
        | "Ljava/nio/charset/CharacterCodingException;" => "Ljava/io/IOException;",
        "Ljava/util/jar/JarException;" => "Ljava/util/zip/ZipException;",
        "Ljava/nio/charset/MalformedInputException;"
        | "Ljava/nio/charset/UnmappableCharacterException;" => {
            "Ljava/nio/charset/CharacterCodingException;"
        }
        "Ljava/lang/ClassNotFoundException;"
        | "Ljava/lang/NoSuchMethodException;"
        | "Ljava/lang/NoSuchFieldException;"
        | "Ljava/lang/IllegalAccessException;"
        | "Ljava/lang/InstantiationException;"
        | "Ljava/lang/reflect/InvocationTargetException;" => {
            "Ljava/lang/ReflectiveOperationException;"
        }
        "Ljava/security/KeyStoreException;"
        | "Ljava/security/NoSuchAlgorithmException;"
        | "Ljava/security/NoSuchProviderException;"
        | "Ljavax/crypto/NoSuchPaddingException;"
        | "Ljava/security/KeyException;"
        | "Ljava/security/InvalidAlgorithmParameterException;"
        | "Ljava/security/DigestException;"
        | "Ljava/security/cert/CertificateException;"
        | "Ljavax/crypto/BadPaddingException;"
        | "Ljavax/crypto/IllegalBlockSizeException;"
        | "Ljavax/crypto/ShortBufferException;"
        | "Ljava/security/SignatureException;"
        | "Ljava/security/spec/InvalidKeySpecException;"
        | "Ljava/security/spec/InvalidParameterSpecException;" => {
            "Ljava/security/GeneralSecurityException;"
        }
        "Ljavax/crypto/AEADBadTagException;" => "Ljavax/crypto/BadPaddingException;",
        "Ljava/security/InvalidKeyException;" | "Ljava/security/KeyManagementException;" => {
            "Ljava/security/KeyException;"
        }
        // Error hierarchy
        "Ljava/lang/LinkageError;"
        | "Ljava/lang/VirtualMachineError;"
        | "Ljava/util/ServiceConfigurationError;"
        | "Ljava/lang/AssertionError;" => "Ljava/lang/Error;",
        "Ljava/lang/IncompatibleClassChangeError;"
        | "Ljava/lang/NoClassDefFoundError;"
        | "Ljava/lang/ClassFormatError;"
        | "Ljava/lang/ClassCircularityError;"
        | "Ljava/lang/UnsatisfiedLinkError;"
        | "Ljava/lang/UnsupportedClassVersionError;"
        | "Ljava/lang/VerifyError;"
        | "Ljava/lang/ExceptionInInitializerError;" => "Ljava/lang/LinkageError;",
        "Ljava/lang/InstantiationError;"
        | "Ljava/lang/NoSuchMethodError;"
        | "Ljava/lang/NoSuchFieldError;"
        | "Ljava/lang/AbstractMethodError;"
        | "Ljava/lang/IllegalAccessError;" => "Ljava/lang/IncompatibleClassChangeError;",
        "Ljava/lang/OutOfMemoryError;"
        | "Ljava/lang/StackOverflowError;"
        | "Ljava/lang/InternalError;" => "Ljava/lang/VirtualMachineError;",
        _ => return None,
    })
}

/// Whether `class` is a known standard JDK `Throwable` / `Exception` / `Error` class.
#[must_use]
pub fn is_exception_class(class: &str) -> bool {
    exception_superclass(class).is_some()
}

/// Whether `sub` is `sup` or a subtype of `sup` according to the standard JDK exception
/// hierarchy (`Object`, `Serializable`, `Throwable`, `Exception`, `RuntimeException`, `Error`,
/// and standard subclasses).
#[must_use]
pub fn is_jdk_exception_subtype(sub: &str, sup: &str) -> bool {
    if sub == sup {
        return true;
    }
    if !is_exception_class(sub) {
        return false;
    }
    if matches!(sup, "Ljava/lang/Object;" | "Ljava/io/Serializable;") {
        return true;
    }
    let mut cur = sub;
    while let Some(parent) = exception_superclass(cur) {
        if parent == sup {
            return true;
        }
        cur = parent;
    }
    false
}

/// Whether `class` is one of the framework exception classes `new-instance` may construct in
/// pure Rust without a JVM helper session.
#[must_use]
pub fn is_modelled_throwable(class: &str) -> bool {
    matches!(
        class,
        "Ljava/lang/Throwable;"
            | "Ljava/lang/Exception;"
            | "Ljava/lang/RuntimeException;"
            | "Ljava/lang/Error;"
            | "Ljava/lang/NullPointerException;"
            | "Ljava/lang/IllegalArgumentException;"
            | "Ljava/lang/IllegalStateException;"
            | "Ljava/lang/IndexOutOfBoundsException;"
            | "Ljava/lang/ArrayIndexOutOfBoundsException;"
            | "Ljava/lang/StringIndexOutOfBoundsException;"
            | "Ljava/lang/ArithmeticException;"
            | "Ljava/lang/ClassCastException;"
            | "Ljava/lang/NumberFormatException;"
            | "Ljava/lang/NegativeArraySizeException;"
            | "Ljava/lang/UnsupportedOperationException;"
            | "Ljava/io/IOException;"
    )
}

/// Converts a class descriptor (`Ljava/lang/NullPointerException;`) to a JVM binary name
/// (`java.lang.NullPointerException`).
#[must_use]
pub fn binary_class_name(desc: &str) -> String {
    let raw = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    raw.replace('/', ".")
}

/// Formats `Throwable.toString()` per Java SE: `<binary_class_name>` or
/// `<binary_class_name>: <message>`.
#[must_use]
pub fn format_throwable(class: &str, message: Option<&str>) -> String {
    let name = binary_class_name(class);
    match message {
        Some(m) => format!("{name}: {m}"),
        None => name,
    }
}

/// Whether `detail` equals `prefix` or starts with `prefix` followed by `:` or a space.
fn has_exception_prefix(detail: &str, prefix: &str) -> bool {
    detail == prefix
        || detail
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with(':') || rest.starts_with(' '))
}

/// Classifies a deterministic `Reason::Throws` refusal from a pure-Rust JDK emulation into its
/// exact Java exception class descriptor (`None` if the refusal is not unambiguously mapped).
#[must_use]
pub fn classify_jdk_throw(class: &str, name: &str, detail: &str) -> Option<&'static str> {
    // Check explicit exception-class prefixes first so details such as
    // `"IllegalArgumentException: null primitive"` are never misclassified as NPE.
    const EXPLICIT_PREFIXES: &[(&str, &str)] = &[
        (
            "IllegalArgumentException",
            "Ljava/lang/IllegalArgumentException;",
        ),
        (
            "IllegalAccessException",
            "Ljava/lang/IllegalAccessException;",
        ),
        ("IllegalStateException", "Ljava/lang/IllegalStateException;"),
        (
            "InstantiationException",
            "Ljava/lang/InstantiationException;",
        ),
        ("NumberFormatException", "Ljava/lang/NumberFormatException;"),
        (
            "StringIndexOutOfBoundsException",
            "Ljava/lang/StringIndexOutOfBoundsException;",
        ),
        (
            "ArrayIndexOutOfBoundsException",
            "Ljava/lang/ArrayIndexOutOfBoundsException;",
        ),
        (
            "IndexOutOfBoundsException",
            "Ljava/lang/IndexOutOfBoundsException;",
        ),
        ("ClassCastException", "Ljava/lang/ClassCastException;"),
        ("ArithmeticException", "Ljava/lang/ArithmeticException;"),
        ("ArrayStoreException", "Ljava/lang/ArrayStoreException;"),
        (
            "NegativeArraySizeException",
            "Ljava/lang/NegativeArraySizeException;",
        ),
        (
            "BufferUnderflowException",
            "Ljava/nio/BufferUnderflowException;",
        ),
        (
            "BufferOverflowException",
            "Ljava/nio/BufferOverflowException;",
        ),
        (
            "UnsupportedEncodingException",
            "Ljava/io/UnsupportedEncodingException;",
        ),
        ("EOFException", "Ljava/io/EOFException;"),
        ("UTFDataFormatException", "Ljava/io/UTFDataFormatException;"),
        ("IOException", "Ljava/io/IOException;"),
        (
            "UnsupportedCharsetException",
            "Ljava/nio/charset/UnsupportedCharsetException;",
        ),
        (
            "IllegalCharsetNameException",
            "Ljava/nio/charset/IllegalCharsetNameException;",
        ),
        (
            "UnsupportedOperationException",
            "Ljava/lang/UnsupportedOperationException;",
        ),
        ("SecurityException", "Ljava/lang/SecurityException;"),
        (
            "IncompatibleClassChangeError",
            "Ljava/lang/IncompatibleClassChangeError;",
        ),
        ("NullPointerException", "Ljava/lang/NullPointerException;"),
    ];
    for &(prefix, desc) in EXPLICIT_PREFIXES {
        if has_exception_prefix(detail, prefix) {
            return Some(desc);
        }
    }
    if detail.contains("null")
        || detail.starts_with("requireNonNull")
        || detail == "wrap(null)"
        || detail == "get(null)"
    {
        return Some("Ljava/lang/NullPointerException;");
    }
    match detail {
        "compareTo of another class" => return Some("Ljava/lang/ClassCastException;"),
        "division by zero" | "overflow" => return Some("Ljava/lang/ArithmeticException;"),
        "negative size" => return Some("Ljava/lang/NegativeArraySizeException;"),
        "charAt index"
        | "codePointAt index"
        | "codePointBefore index"
        | "insert offset"
        | "getChars out of range"
        | "offset out of range"
        | "deleteCharAt index"
        | "setCharAt index"
        | "replace range" => return Some("Ljava/lang/StringIndexOutOfBoundsException;"),
        "offsetByCodePoints" | "checkIndex" | "checkFromToIndex" | "checkFromIndexSize" => {
            return Some("Ljava/lang/IndexOutOfBoundsException;");
        }
        "from out of bounds" => {
            return Some("Ljava/lang/ArrayIndexOutOfBoundsException;");
        }
        "from > to"
        | "bad base-64"
        | "bound must be positive"
        | "bound must be greater than origin"
        | "repeat count"
        | "invalid code point" => return Some("Ljava/lang/IllegalArgumentException;"),
        "range out of bounds" | "negative offset" | "range" => {
            if matches!(
                class,
                "Ljava/lang/String;"
                    | "Ljava/lang/StringBuilder;"
                    | "Ljava/lang/StringBuffer;"
                    | "Landroid/text/TextUtils;"
            ) {
                return Some("Ljava/lang/StringIndexOutOfBoundsException;");
            }
            if matches!(class, "Ljava/lang/System;" | "Ljava/util/Arrays;")
                || matches!(
                    (class, name),
                    (
                        "Ljava/util/zip/CRC32;" | "Ljava/util/zip/Adler32;",
                        "update"
                    )
                )
            {
                return Some("Ljava/lang/ArrayIndexOutOfBoundsException;");
            }
            return Some("Ljava/lang/IndexOutOfBoundsException;");
        }
        _ => {}
    }
    if (class, name) == ("Ljava/lang/String;", "format") {
        return Some(match detail {
            "missing format argument" => "Ljava/util/MissingFormatArgumentException;",
            "missing format width" => "Ljava/util/MissingFormatWidthException;",
            "duplicate format flag" => "Ljava/util/DuplicateFormatFlagsException;",
            "illegal format flags" => "Ljava/util/IllegalFormatFlagsException;",
            "illegal format width" => "Ljava/util/IllegalFormatWidthException;",
            "illegal format precision" => "Ljava/util/IllegalFormatPrecisionException;",
            "illegal format code point" => "Ljava/util/IllegalFormatCodePointException;",
            "format flags mismatch" => "Ljava/util/FormatFlagsConversionMismatchException;",
            "format conversion mismatch" => "Ljava/util/IllegalFormatConversionException;",
            "format trailing percent"
            | "format missing conversion"
            | "unknown format conversion" => "Ljava/util/UnknownFormatConversionException;",
            // The rest differs between Android versions.
            _ => "Ljava/util/IllegalFormatException;",
        });
    }
    if matches!(
        class,
        "Ljava/lang/Integer;"
            | "Ljava/lang/Long;"
            | "Ljava/lang/Short;"
            | "Ljava/lang/Byte;"
            | "Ljava/lang/Float;"
            | "Ljava/lang/Double;"
    ) && matches!(
        name,
        "parseInt"
            | "parseLong"
            | "parseShort"
            | "parseByte"
            | "parseFloat"
            | "parseDouble"
            | "parseUnsignedInt"
            | "parseUnsignedLong"
            | "valueOf"
            | "decode"
    ) {
        return Some("Ljava/lang/NumberFormatException;");
    }
    None
}

/// Allocates a `StackTraceElement[]` array on `host`'s heap from `frames`.
fn alloc_stack_trace_array(host: &mut dyn Host, frames: Vec<StackFrame>) -> R {
    let mut items = Vec::with_capacity(frames.len());
    for frame in frames {
        let id = host.heap_mut().alloc(Obj::StackTraceElement(frame))?;
        items.push(EvalValue::Ref(id));
    }
    host.heap_mut()
        .array("[Ljava/lang/StackTraceElement;", ArrData::L(items))
        .map(Some)
}

/// Emulates `java.lang.Thread` methods (`currentThread`, `getStackTrace`).
pub(crate) fn thread_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match m.name {
        "currentThread" => {
            let id = host.heap_mut().alloc(Obj::Thread)?;
            Ok(Some(EvalValue::Ref(id)))
        }
        "getStackTrace" => {
            let recv = arg(args, 0)?;
            if recv.is_null() {
                return refuse(Reason::Throws, "null receiver");
            }
            if !host.allow_stack_trace() {
                return refuse(
                    Reason::Unmodelled,
                    "Thread.getStackTrace without caller context",
                );
            }
            if !host.is_sandbox() {
                return refuse(
                    Reason::Platform,
                    "Thread.getStackTrace frame layout differs between ART and JVM",
                );
            }
            let mut frames = Vec::new();
            frames.push(StackFrame::new(
                "Ljava/lang/Thread;",
                "getStackTrace",
                Some("Thread.java".into()),
                -1,
            ));
            frames.extend(host.capture_stack());
            alloc_stack_trace_array(host, frames)
        }
        _ => refuse(Reason::Unmodelled, "Thread member"),
    }
}

/// Extracts `(id, (class, message, stack))` from a `Throwable` receiver (`Obj::Exception` or
/// `Obj::Scratch` exception subclass).
fn throwable_info(host: &dyn Host, args: &[EvalValue]) -> EvalResult<(ObjId, ExceptionInfo)> {
    let recv = arg(args, 0)?;
    if recv.is_null() {
        return refuse(Reason::Throws, "null receiver");
    }
    let EvalValue::Ref(id) = *recv else {
        return refuse(Reason::Unmodelled, "not a Throwable");
    };
    let Some(info) = host.heap().exception_info(id) else {
        return refuse(Reason::Unmodelled, "not a Throwable");
    };
    Ok((id, info))
}

/// Emulates `java.lang.Throwable` and standard exception constructors/methods.
pub(crate) fn throwable_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match m.name {
        "<init>" => {
            let recv = arg(args, 0)?;
            if recv.is_null() {
                return refuse(Reason::Throws, "null receiver");
            }
            let EvalValue::Ref(id) = *recv else {
                return refuse(Reason::Unmodelled, "Throwable.<init> receiver");
            };
            let (message, message_known, cause): (Option<Box<str>>, bool, Option<ObjId>) =
                match m.descriptor {
                    "()V" => (None, true, None),
                    "(Ljava/lang/String;)V" => (
                        string_or_null(host, args, 1)?
                            .map(|u| String::from_utf16_lossy(&u).into_boxed_str()),
                        true,
                        None,
                    ),
                    "(Ljava/lang/String;Ljava/lang/Throwable;)V" => {
                        let msg = string_or_null(host, args, 1)?
                            .map(|u| String::from_utf16_lossy(&u).into_boxed_str());
                        let cause = match arg(args, 2)? {
                            v if v.is_null() => None,
                            EvalValue::Ref(cid) => Some(*cid),
                            EvalValue::Opaque(_) => {
                                return refuse(Reason::Opaque, "opaque exception cause");
                            }
                            _ => None,
                        };
                        (msg, true, cause)
                    }
                    "(Ljava/lang/Throwable;)V" => match arg(args, 1)? {
                        v if v.is_null() => (None, true, None),
                        EvalValue::Ref(cause_id) => match host.heap().exception_info(*cause_id) {
                            Some(info) => (
                                Some(
                                    format_throwable(&info.class, info.message.as_deref())
                                        .into_boxed_str(),
                                ),
                                info.message_known,
                                Some(*cause_id),
                            ),
                            None => (None, false, Some(*cause_id)),
                        },
                        EvalValue::Opaque(_) => {
                            return refuse(Reason::Opaque, "opaque exception cause");
                        }
                        _ => (None, false, None),
                    },
                    _ => return refuse(Reason::Unmodelled, "Throwable.<init> overload"),
                };
            let stack = host.capture_stack();
            match host.heap().get(id) {
                Some(Obj::Uninit(class)) => {
                    let class: Box<str> = Box::from(&**class);
                    let charge = message
                        .as_ref()
                        .map_or(0, |s| s.len())
                        .saturating_add(stack.len());
                    host.heap_mut().charge(charge)?;
                    if let Some(slot) = host.heap_mut().get_mut(id) {
                        *slot = Obj::Exception {
                            class,
                            message,
                            message_known,
                            cause,
                            stack,
                        };
                    }
                    Ok(None)
                }
                Some(Obj::Exception { .. } | Obj::Scratch(_)) => {
                    host.heap_mut()
                        .set_exception_meta(id, message, message_known, cause, stack);
                    Ok(None)
                }
                _ => refuse(Reason::Unmodelled, "Throwable.<init> on non-exception"),
            }
        }
        "getMessage" | "getLocalizedMessage" => {
            let (_, info) = throwable_info(host, args)?;
            if !info.message_known && !host.is_sandbox() {
                return refuse(
                    Reason::Unmodelled,
                    "runtime exception message varies across ART versions",
                );
            }
            match info.message {
                Some(msg) => new_string(host, utf16(&msg)),
                None => Ok(Some(EvalValue::Null)),
            }
        }
        "getCause" | "getTargetException" => {
            let (_, info) = throwable_info(host, args)?;
            Ok(Some(match info.cause {
                Some(cause_id) => EvalValue::Ref(cause_id),
                None => EvalValue::Null,
            }))
        }
        "getStackTrace" => {
            let (_, info) = throwable_info(host, args)?;
            if !host.allow_stack_trace() {
                return refuse(
                    Reason::Unmodelled,
                    "Throwable.getStackTrace without caller context",
                );
            }
            alloc_stack_trace_array(host, info.stack)
        }
        "toString" => {
            let (_, info) = throwable_info(host, args)?;
            if !info.message_known && !host.is_sandbox() {
                return refuse(
                    Reason::Unmodelled,
                    "runtime exception message varies across ART versions",
                );
            }
            let text = format_throwable(&info.class, info.message.as_deref());
            new_string(host, utf16(&text))
        }
        _ => refuse(Reason::Unmodelled, "Throwable member"),
    }
}

/// Emulates `java.lang.StackTraceElement` methods.
pub(crate) fn stack_trace_element_member(
    host: &mut dyn Host,
    m: &JdkMember,
    args: &[EvalValue],
) -> R {
    let recv = arg(args, 0)?;
    if recv.is_null() {
        return refuse(Reason::Throws, "null receiver");
    }
    let EvalValue::Ref(id) = *recv else {
        return refuse(Reason::Unmodelled, "not a StackTraceElement");
    };
    let Some(Obj::StackTraceElement(frame)) = host.heap().get(id).cloned() else {
        return refuse(Reason::Unmodelled, "not a StackTraceElement");
    };
    match m.name {
        "getClassName" => {
            let name = frame.binary_class_name();
            new_string(host, utf16(&name))
        }
        "getMethodName" => new_string(host, utf16(&frame.method_name)),
        "getFileName" => match &frame.file_name {
            Some(f) => new_string(host, utf16(f)),
            None => Ok(Some(EvalValue::Null)),
        },
        "getLineNumber" => ok_int(frame.line_number),
        "isNativeMethod" => ok_bool(frame.line_number == -2),
        "toString" => {
            let text = frame.to_string();
            new_string(host, utf16(&text))
        }
        "equals" => {
            let other = arg(args, 1)?;
            let eq = match other {
                EvalValue::Ref(oid) => match host.heap().get(*oid) {
                    Some(Obj::StackTraceElement(o)) => o == &frame,
                    _ => false,
                },
                EvalValue::Opaque(_) => return refuse(Reason::Opaque, "equals with opaque"),
                _ => false,
            };
            ok_bool(eq)
        }
        "hashCode" => ok_int(stack_frame_hash(&frame)),
        _ => refuse(Reason::Unmodelled, "StackTraceElement member"),
    }
}

/// `StackTraceElement.hashCode()` matching `OpenJDK` / ART.
#[must_use]
pub(crate) fn stack_frame_hash(frame: &StackFrame) -> i32 {
    let c = java_hash(&utf16(&frame.binary_class_name()));
    let m = java_hash(&utf16(&frame.method_name));
    let f = frame
        .file_name
        .as_deref()
        .map_or(0, |s| java_hash(&utf16(s)));
    let h = 31i32.wrapping_mul(c).wrapping_add(m);
    let h = 31i32.wrapping_mul(h).wrapping_add(f);
    31i32.wrapping_mul(h).wrapping_add(frame.line_number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_exception_hierarchy_matches_jvm() {
        assert!(is_jdk_exception_subtype(
            "Ljava/lang/NumberFormatException;",
            "Ljava/lang/IllegalArgumentException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/lang/NumberFormatException;",
            "Ljava/lang/RuntimeException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/lang/NumberFormatException;",
            "Ljava/lang/Exception;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/lang/NumberFormatException;",
            "Ljava/lang/Throwable;"
        ));
        assert!(!is_jdk_exception_subtype(
            "Ljava/lang/NumberFormatException;",
            "Ljava/lang/NullPointerException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljavax/crypto/BadPaddingException;",
            "Ljava/security/GeneralSecurityException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljavax/crypto/BadPaddingException;",
            "Ljava/lang/Exception;"
        ));
        assert!(!is_jdk_exception_subtype(
            "Ljavax/crypto/BadPaddingException;",
            "Ljava/lang/RuntimeException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/lang/ArrayIndexOutOfBoundsException;",
            "Ljava/lang/IndexOutOfBoundsException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/lang/StringIndexOutOfBoundsException;",
            "Ljava/lang/IndexOutOfBoundsException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljavax/crypto/AEADBadTagException;",
            "Ljavax/crypto/BadPaddingException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljavax/crypto/AEADBadTagException;",
            "Ljava/security/GeneralSecurityException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljavax/crypto/AEADBadTagException;",
            "Ljava/lang/Exception;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/lang/reflect/InvocationTargetException;",
            "Ljava/lang/ReflectiveOperationException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/io/EOFException;",
            "Ljava/io/IOException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/io/UTFDataFormatException;",
            "Ljava/io/IOException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/util/zip/ZipException;",
            "Ljava/io/IOException;"
        ));
        assert!(is_jdk_exception_subtype(
            "Ljava/util/zip/DataFormatException;",
            "Ljava/lang/Exception;"
        ));
    }

    #[test]
    fn jdk_throw_classification_covers_deterministic_cases() {
        assert_eq!(
            classify_jdk_throw("Ljava/lang/Integer;", "parseInt", "bad int"),
            Some("Ljava/lang/NumberFormatException;")
        );
        assert_eq!(
            classify_jdk_throw("Ljava/lang/String;", "charAt", "charAt index"),
            Some("Ljava/lang/StringIndexOutOfBoundsException;")
        );
        assert_eq!(
            classify_jdk_throw("Ljava/lang/String;", "substring", "range out of bounds"),
            Some("Ljava/lang/StringIndexOutOfBoundsException;")
        );
        assert_eq!(
            classify_jdk_throw("Ljava/lang/System;", "arraycopy", "range out of bounds"),
            Some("Ljava/lang/ArrayIndexOutOfBoundsException;")
        );
        assert_eq!(
            classify_jdk_throw("Ljava/util/Base64$Decoder;", "decode", "bad base-64"),
            Some("Ljava/lang/IllegalArgumentException;")
        );
        assert_eq!(
            classify_jdk_throw("Ljava/lang/Object;", "equals", "null receiver"),
            Some("Ljava/lang/NullPointerException;")
        );
        // C7: Explicit exception-class prefix must win over substring `"null"`.
        assert_eq!(
            classify_jdk_throw(
                "Ljava/lang/reflect/Method;",
                "invoke",
                "IllegalArgumentException: null primitive"
            ),
            Some("Ljava/lang/IllegalArgumentException;")
        );
        assert_eq!(
            classify_jdk_throw(
                "Ljava/lang/reflect/Method;",
                "invoke",
                "NullPointerException: null receiver"
            ),
            Some("Ljava/lang/NullPointerException;")
        );
        assert_eq!(
            classify_jdk_throw(
                "Ljava/lang/reflect/Constructor;",
                "newInstance",
                "InstantiationException: abstract class"
            ),
            Some("Ljava/lang/InstantiationException;")
        );
        assert_eq!(
            classify_jdk_throw(
                "Ljava/lang/reflect/Method;",
                "invoke",
                "IllegalAccessException"
            ),
            Some("Ljava/lang/IllegalAccessException;")
        );
    }
}
