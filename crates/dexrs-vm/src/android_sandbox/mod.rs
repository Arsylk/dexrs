//! Core Android framework sandbox models (`EvalMode::Sandbox` only).
//!
//! Every handler in this module is strictly gated behind `self.is_sandbox()` and never
//! executes during `EvalMode::PureFold`. Sandbox-only Android objects are stored in a
//! side-table (`AndroidSandboxState::objects`) keyed by `ObjId`, backed by `Obj::Scratch`
//! slots on the heap so `Obj` and `PureFold` remain completely untouched.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_json::JsonValue;
use dexrs_model::{FieldId, InvokeKind};
use dexrs_plugin::{
    EvalArtifactKind, EvalEventKind, MemberRef, SessionCall, SessionReply, SessionValue,
};

use crate::eval::{Evaluator, MethodNames};
use crate::jdk::{self, java_hash};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::{
    MAX_CAPTURED_EVENT_BODY_BYTES, MAX_CAPTURED_EVENTS, MissingEnvKind, truncate_utf8_bytes,
};
use crate::value::{ArrData, BoxKind, EvalValue, Obj, ObjId, ScratchObj, is_reference};
use crate::vfs::{self, MAX_VFS_TOTAL_BYTES};

mod art;
mod channel;
mod collections;
mod context;
mod data;
mod io;
mod net;

/// Typed value stored in an in-memory `android.content.SharedPreferences` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefValue {
    /// `String` value.
    String(String),
    /// `int` value.
    Int(i32),
    /// `long` value.
    Long(i64),
    /// `float` value stored as raw IEEE-754 bits.
    Float(u32),
    /// `boolean` value.
    Bool(bool),
    /// `Set<String>` value.
    StringSet(BTreeSet<String>),
}

/// Backing source for a sandbox `java.util.zip.ZipFile`.
#[derive(Clone, Debug)]
pub(crate) enum ZipSource {
    /// Virtual APK archive backed by `EvalApkContext`.
    Apk,
    /// In-memory ZIP bytes and pre-parsed central directory read from `SandboxVfs`.
    VfsBytes {
        data: Rc<[u8]>,
        entries: Rc<[vfs::ZipEntryInfo]>,
    },
}

/// Sandbox-only Android framework object state held in [`AndroidSandboxState::objects`].
#[derive(Clone, Debug)]
pub(crate) enum AndroidObj {
    PackageManager,
    PackageInfo {
        pkg: String,
        ver_name: String,
        ver_code: i64,
        certs: Vec<Vec<u8>>,
    },
    Signature(Vec<u8>),
    ApplicationInfo {
        pkg: String,
        source_dir: String,
        data_dir: String,
        native_lib_dir: String,
    },
    Resources,
    AssetManager,
    ContentResolver,
    SharedPrefs(String),
    SharedPrefsEditor {
        name: String,
        pending: BTreeMap<String, Option<PrefValue>>,
        clear: bool,
    },
    JsonObject(BTreeMap<String, JsonValue>),
    JsonArray(Vec<JsonValue>),
    JsonNull,
    Bundle(BTreeMap<String, EvalValue>),
    Intent {
        action: Option<String>,
        data: Option<String>,
        extras: BTreeMap<String, EvalValue>,
        flags: i32,
        package: Option<String>,
    },
    Uri(String),
    File(String),
    Path(String),
    ArrayList(Vec<EvalValue>),
    ListIter {
        list_id: ObjId,
        idx: usize,
    },
    HashMap {
        entries: Vec<(EvalValue, EvalValue)>,
    },
    HashSet {
        items: Vec<EvalValue>,
    },
    MapEntry {
        map_id: Option<ObjId>,
        key: EvalValue,
        value: EvalValue,
    },
    CollectionIter {
        items: Vec<EvalValue>,
        idx: usize,
    },
    Url(String),
    /// A `java.nio.charset.CharsetDecoder` (`newDecoder()`, `REPORT` on malformed input).
    CharsetDecoder(crate::value::CharsetKind),
    HttpConn {
        url: String,
        method: String,
        headers: BTreeMap<String, String>,
        header_bytes: usize,
        req_body: Vec<u8>,
        event_idx: Option<usize>,
    },
    HttpReqStream {
        conn_id: ObjId,
        closed: bool,
    },
    InetAddr {
        host: String,
        ip: String,
    },
    InetSocketAddr {
        host: String,
        port: i32,
    },
    Socket {
        host: String,
        port: i32,
        out_buf: Vec<u8>,
        connected: bool,
        closed: bool,
        event_idx: Option<usize>,
    },
    SocketOutStream {
        socket_id: ObjId,
        closed: bool,
    },
    Runtime,
    ProcessBuilder {
        cmd: Vec<String>,
        redirect_error: bool,
    },
    Process {
        cmd: Vec<String>,
    },
    SinkOutputStream {
        closed: bool,
    },
    FileOutputStream {
        path: String,
        closed: bool,
    },
    FileInputStream {
        data: Rc<[u8]>,
        pos: usize,
        closed: bool,
    },
    /// `java.io.RandomAccessFile` over a sandbox VFS path.
    RandomAccessFile {
        path: String,
        pos: usize,
        writable: bool,
        closed: bool,
    },
    /// `java.nio.channels.FileChannel` of a `RandomAccessFile`/`FileInputStream`/`FileOutputStream`.
    FileChannel {
        owner: ObjId,
        closed: bool,
    },
    /// `java.nio.channels.FileLock` (always granted: the sandbox is single-process).
    FileLock {
        channel: ObjId,
        valid: bool,
        shared: bool,
    },
    ByteArrayOutputStream {
        buf: Vec<u8>,
    },
    ZipFile {
        name: String,
        source: ZipSource,
        closed: bool,
    },
    /// A mutable heap/direct `java.nio.ByteBuffer` from `allocate`/`allocateDirect`.
    NioByteBuffer {
        data: Vec<u8>,
        pos: usize,
        limit: usize,
        direct: bool,
        little_endian: bool,
    },
    /// Any class registered in [`crate::registry::ClassRegistry`].
    Native(crate::registry::NativeHandle),
    ZipInflater {
        nowrap: bool,
    },
    FileDescriptor {
        fd: i32,
    },
    ZipInputStream {
        entries: Vec<(String, Rc<[u8]>)>,
        entry_idx: usize,
        cur_data: Option<Rc<[u8]>>,
        cur_pos: usize,
        closed: bool,
    },
    ZipEntry {
        name: String,
        size: i64,
        is_dir: bool,
    },
    ClassLoader {
        captured_dex: bool,
    },
    DexPathList {
        elements: Vec<ObjId>,
    },
    DexPathElement {
        dex_file: ObjId,
        path: String,
    },
    /// `dalvik.system.DexPathList$NativeLibraryElement` (API 26+): a native library search
    /// directory, or a `zipDir` inside an APK.
    NativeLibraryElement {
        path: String,
        zip_dir: Option<String>,
    },
    DexFile {
        path: String,
        closed: bool,
        classes: Rc<[String]>,
        cookie: Vec<i64>,
    },
    StringEnumeration {
        items: Rc<[String]>,
        idx: usize,
    },
    ActivityThread,
    Context,
    Thread {
        runnable: Option<EvalValue>,
        name: String,
        started: bool,
    },
    Handler,
    Looper,
    FrameworkMethod {
        class: String,
        name: String,
        desc: String,
        is_static: bool,
        accessible: bool,
    },
    FrameworkCtor {
        class: String,
        desc: String,
        accessible: bool,
    },
    FrameworkField {
        class: String,
        name: String,
        ty: String,
        is_static: bool,
        accessible: bool,
    },
    SystemService,
    Packer(crate::android_packer_sdk::PackerObj),
}

/// Maximum cumulative Android JSON nodes created, parsed, cloned, or resized per sandbox session.
pub const MAX_ANDROID_JSON_NODES: usize = 65_536;

/// Maximum retained byte length for any single `HttpURLConnection` request header value (4 KiB).
pub const MAX_HTTP_HEADER_VALUE_BYTES: usize = 4 * 1024;

/// Maximum cumulative retained byte length across all request headers on one `HttpURLConnection` (16 KiB).
pub const MAX_HTTP_TOTAL_HEADER_BYTES: usize = 16 * 1024;

/// Maximum number of class binary names enumerated by `DexFile.entries()`.
const MAX_DEX_FILE_ENTRIES: usize = 16_384;

/// Persistent sandbox-only Android state stored inside `SandboxState`.
#[derive(Clone, Debug, Default)]
pub(crate) struct AndroidSandboxState {
    /// Side-table mapping heap `ObjId` to Android framework object state.
    pub objects: BTreeMap<ObjId, AndroidObj>,
    /// Persistent `SharedPreferences` backing store (`prefs_name -> key -> value`).
    pub prefs: BTreeMap<String, BTreeMap<String, PrefValue>>,
    /// Native libraries loaded via `System.loadLibrary` / `System.load` in this session.
    pub loaded_libs: BTreeSet<String>,
    /// Cumulative Android JSON nodes accounted in this sandbox session.
    pub json_nodes: usize,
    /// Cumulative bytes currently buffered across all pure-Rust `ByteArrayOutputStream` instances.
    pub baos_bytes: usize,
    /// Monotonic index for `in-memory-dex-{idx}.dex` artifact names.
    pub next_in_memory_dex_idx: usize,
    /// Monotonic index for synthetic `Thread-{idx}` default names.
    pub next_thread_idx: usize,
    /// Lazily materialized `DexPathList` object id per `ClassLoader` object id.
    pub classloader_path_lists: BTreeMap<ObjId, ObjId>,
    /// Explicit DEX paths bound to a `ClassLoader` instance (defaults to virtual APK path).
    pub classloader_dex_paths: BTreeMap<ObjId, Vec<String>>,
    /// Parent `ClassLoader` object id per `ClassLoader` object id (`None` = boot classloader).
    pub classloader_parents: BTreeMap<ObjId, ObjId>,
    /// Parsed class binary names for in-memory DEX payloads (`in-memory-dex-{idx}.dex`).
    pub in_memory_dex_classes: BTreeMap<String, Rc<[String]>>,
    /// Monotonic synthetic cookie counter for `DexFile.mCookie`.
    pub next_dex_cookie: i64,
    /// Monotonic deterministic seed counter for unseeded `new java.util.Random()` in sandbox mode.
    pub next_random_seed: u64,
    /// Scrambled 48-bit state of the deterministic generator behind `Math.random()` (lazily
    /// seeded like an unseeded `Random`, as `Math.RandomNumberGeneratorHolder` is).
    pub math_random_state: Option<i64>,
    /// Protected `java.io.FilterInputStream.in` backing stream for program subclasses.
    pub filter_stream_in: BTreeMap<ObjId, EvalValue>,
    /// `mark(readlimit)` position of a sandbox `BufferedInputStream`, as `(pos, readlimit)`.
    pub stream_marks: BTreeMap<ObjId, (usize, usize)>,
    /// Defining dynamic `ClassLoader` of each re-loaded stage-2 payload (by its DEX entry
    /// label), recorded the first time a loader that captured it resolves one of its classes:
    /// classes the payload's code then names resolve through the same loader, as in ART.
    pub stage2_defining_loaders: BTreeMap<String, ObjId>,
    /// Wave 16 packer SDK runtime graph and deterministic PRNG state.
    pub packer: crate::android_packer_sdk::PackerSdkState,
    /// Open synthetic file descriptors (`fd -> (vfs_path, optional_unlinked_bytes)`), used by
    /// `FileOutputStream.getFD()`, `android.system.Os.dup/close/readlink`, and `System.load("/proc/.../fd/N")`.
    pub open_fds: OpenFdTable,
    /// Monotonic counter for synthetic `Os.dup` file descriptors.
    pub next_dup_fd: i32,
    /// Cached `ByteOrder.LITTLE_ENDIAN` and `ByteOrder.BIG_ENDIAN` singletons (for `==` identity).
    pub byte_order_le: Option<ObjId>,
    pub byte_order_be: Option<ObjId>,
}

/// Table of open synthetic file descriptors (`fd -> (vfs_path, optional_unlinked_bytes)`).
pub type OpenFdTable = BTreeMap<i32, (String, Option<Rc<[u8]>>)>;

/// Whether `desc` is an Android/IO class whose `new-instance` is permitted in `EvalMode::Sandbox`.
#[must_use]
pub(crate) fn is_constructible_android_class(desc: &str) -> bool {
    if let Some(c) = crate::registry::registry().is_constructible(desc) {
        return c;
    }
    matches!(
        desc,
        "Lorg/json/JSONObject;"
            | "Lorg/json/JSONArray;"
            | "Landroid/os/Bundle;"
            | "Landroid/content/Intent;"
            | "Ljava/io/File;"
            | "Ljava/util/ArrayList;"
            | "Ljava/util/LinkedList;"
            | "Ljava/util/HashMap;"
            | "Ljava/util/LinkedHashMap;"
            | "Ljava/util/concurrent/ConcurrentHashMap;"
            | "Ljava/util/HashSet;"
            | "Ljava/util/LinkedHashSet;"
            | "Ljava/io/FileOutputStream;"
            | "Ljava/io/FileInputStream;"
            | "Ljava/io/FileDescriptor;"
            | "Ljava/io/BufferedInputStream;"
            | "Ljava/io/DataInputStream;"
            | "Ljava/io/BufferedOutputStream;"
            | "Ljava/io/ByteArrayOutputStream;"
            | "Ljava/util/zip/ZipFile;"
            | "Ljava/util/zip/Inflater;"
            | "Ljava/util/zip/ZipInputStream;"
            | "Ljava/util/zip/InflaterInputStream;"
            | "Ljava/nio/charset/CharsetDecoder;"
            | "Ljava/util/zip/ZipEntry;"
            | "Ljava/util/zip/ZipException;"
            | "Ldalvik/system/InMemoryDexClassLoader;"
            | "Ldalvik/system/DexClassLoader;"
            | "Ldalvik/system/PathClassLoader;"
            | "Ldalvik/system/BaseDexClassLoader;"
            | "Ldalvik/system/DexFile;"
            | "Ljava/lang/Thread;"
            | "Landroid/os/Handler;"
            | "Landroid/content/pm/Signature;"
            | "Ljava/net/URL;"
            | "Ljava/net/Socket;"
            | "Ljava/net/InetSocketAddress;"
            | "Ljava/lang/ProcessBuilder;"
            | "Lorg/json/JSONException;"
            | "Landroid/content/pm/PackageManager$NameNotFoundException;"
            | "Landroid/content/res/Resources$NotFoundException;"
            | "Landroid/util/AndroidException;"
            | "Ljava/net/MalformedURLException;"
            | "Ljava/net/UnknownHostException;"
    ) || crate::android_packer_sdk::is_constructible_packer_class(desc)
}

/// Whether `desc` is a known sandbox-modelled Android framework class.
#[must_use]
pub(crate) fn is_known_sandbox_class(desc: &str) -> bool {
    is_constructible_android_class(desc)
        || crate::android_packer_sdk::is_known_packer_class(desc)
        || matches!(
            desc,
            "Landroid/os/Build;"
                | "Landroid/os/Build$VERSION;"
                | "Landroid/os/Debug;"
                | "Landroid/os/Process;"
                | "Landroid/os/SystemProperties;"
                | "Landroid/os/SystemClock;"
                | "Landroid/os/Looper;"
                | "Landroid/os/UserHandle;"
                | "Landroid/os/IInterface;"
                | "Landroid/content/Context;"
                | "Landroid/content/ContextWrapper;"
                | "Landroid/app/Activity;"
                | "Landroid/app/Application;"
                | "Landroid/app/ActivityThread;"
                | "Landroid/app/Service;"
                | "Landroid/content/pm/PackageManager;"
                | "Landroid/content/pm/IPackageManager;"
                | "Landroid/content/pm/PackageInfo;"
                | "Landroid/content/pm/ApplicationInfo;"
                | "Landroid/content/pm/PackageItemInfo;"
                | "Landroid/content/res/Resources;"
                | "Landroid/content/res/AssetManager;"
                | "Landroid/content/ContentResolver;"
                | "Landroid/content/SharedPreferences;"
                | "Landroid/content/SharedPreferences$Editor;"
                | "Landroid/os/BaseBundle;"
                | "Landroid/net/Uri;"
                | "Landroid/provider/Settings$Secure;"
                | "Ljava/lang/ClassLoader;"
                | "Ldalvik/system/DexPathList;"
                | "Ldalvik/system/DexPathList$Element;"
                | "Ldalvik/system/DexPathList$NativeLibraryElement;"
                | "Ljava/util/Enumeration;"
                | "Ljava/lang/Runnable;"
                | "Ljava/io/InputStream;"
                | "Ljava/io/OutputStream;"
                | "Ljava/io/Closeable;"
                | "Ljava/io/Flushable;"
                | "Ljava/util/Map;"
                | "Ljava/util/AbstractMap;"
                | "Ljava/util/Map$Entry;"
                | "Ljava/util/Set;"
                | "Ljava/util/AbstractSet;"
                | "Ljava/util/List;"
                | "Ljava/util/AbstractList;"
                | "Ljava/util/AbstractSequentialList;"
                | "Ljava/util/AbstractCollection;"
                | "Ljava/util/Collection;"
                | "Ljava/util/Queue;"
                | "Ljava/util/Deque;"
                | "Ljava/util/Collections;"
                | "Ljava/util/Iterator;"
                | "Ljava/net/URLConnection;"
                | "Ljava/net/HttpURLConnection;"
                | "Ljavax/net/ssl/HttpsURLConnection;"
                | "Ljava/net/InetAddress;"
                | "Ljava/net/SocketAddress;"
                | "Ljava/lang/Runtime;"
                | "Ljava/lang/Process;"
        )
}

/// Sandbox-only exception subtype relation for Android framework exceptions.
#[must_use]
pub(crate) fn is_android_exception_subtype(exc_class: &str, catch_desc: &str) -> bool {
    if exc_class == catch_desc {
        return true;
    }
    match exc_class {
        "Lorg/json/JSONException;" | "Landroid/util/AndroidException;" => matches!(
            catch_desc,
            "Ljava/lang/Exception;"
                | "Ljava/lang/Throwable;"
                | "Ljava/lang/Object;"
                | "Ljava/io/Serializable;"
        ),
        "Landroid/content/pm/PackageManager$NameNotFoundException;"
        | "Landroid/provider/Settings$SettingNotFoundException;" => matches!(
            catch_desc,
            "Landroid/util/AndroidException;"
                | "Ljava/lang/Exception;"
                | "Ljava/lang/Throwable;"
                | "Ljava/lang/Object;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/zip/ZipException;"
        | "Ljava/net/MalformedURLException;"
        | "Ljava/net/UnknownHostException;" => matches!(
            catch_desc,
            "Ljava/io/IOException;"
                | "Ljava/lang/Exception;"
                | "Ljava/lang/Throwable;"
                | "Ljava/lang/Object;"
                | "Ljava/io/Serializable;"
        ),
        "Landroid/content/res/Resources$NotFoundException;" => matches!(
            catch_desc,
            "Ljava/lang/RuntimeException;"
                | "Ljava/lang/Exception;"
                | "Ljava/lang/Throwable;"
                | "Ljava/lang/Object;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/lang/IllegalThreadStateException;" => matches!(
            catch_desc,
            "Ljava/lang/IllegalArgumentException;"
                | "Ljava/lang/RuntimeException;"
                | "Ljava/lang/Exception;"
                | "Ljava/lang/Throwable;"
                | "Ljava/lang/Object;"
                | "Ljava/io/Serializable;"
        ),
        _ => false,
    }
}

/// Sandbox-only subtype relation for Android framework objects allocated via `AndroidObj`.
#[must_use]
pub(crate) fn is_android_sandbox_subtype(sub: &str, sup: &str) -> bool {
    if sub == sup || sup == "Ljava/lang/Object;" {
        return true;
    }
    if let Some(ok) = crate::registry::registry().is_subtype(sub, sup) {
        return ok;
    }
    match sub {
        "Landroid/app/Application;" | "Landroid/app/Activity;" | "Landroid/app/Service;" => {
            matches!(
                sup,
                "Landroid/content/ContextWrapper;" | "Landroid/content/Context;"
            )
        }
        "Landroid/content/ContextWrapper;" => sup == "Landroid/content/Context;",
        "Landroid/os/Bundle;" => matches!(
            sup,
            "Landroid/os/BaseBundle;" | "Landroid/os/Parcelable;" | "Ljava/lang/Cloneable;"
        ),
        "Landroid/content/Intent;" => {
            matches!(sup, "Landroid/os/Parcelable;" | "Ljava/lang/Cloneable;")
        }
        "Landroid/net/Uri;" => matches!(sup, "Landroid/os/Parcelable;" | "Ljava/lang/Comparable;"),
        "Landroid/content/pm/PackageInfo;" | "Landroid/content/pm/Signature;" => {
            sup == "Landroid/os/Parcelable;"
        }
        "Landroid/content/pm/ApplicationInfo;" => matches!(
            sup,
            "Landroid/content/pm/PackageItemInfo;" | "Landroid/os/Parcelable;"
        ),
        "Ljava/io/File;" => matches!(sup, "Ljava/io/Serializable;" | "Ljava/lang/Comparable;"),
        "Ljava/nio/file/Path;" => matches!(
            sup,
            "Ljava/lang/Comparable;" | "Ljava/lang/Iterable;" | "Ljava/nio/file/Watchable;"
        ),
        "Ljava/util/ArrayList;" => matches!(
            sup,
            "Ljava/util/AbstractList;"
                | "Ljava/util/AbstractCollection;"
                | "Ljava/util/List;"
                | "Ljava/util/Collection;"
                | "Ljava/lang/Iterable;"
                | "Ljava/util/RandomAccess;"
                | "Ljava/lang/Cloneable;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/LinkedList;" => matches!(
            sup,
            "Ljava/util/AbstractSequentialList;"
                | "Ljava/util/AbstractList;"
                | "Ljava/util/AbstractCollection;"
                | "Ljava/util/List;"
                | "Ljava/util/Deque;"
                | "Ljava/util/Queue;"
                | "Ljava/util/Collection;"
                | "Ljava/lang/Iterable;"
                | "Ljava/lang/Cloneable;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/HashMap;" => matches!(
            sup,
            "Ljava/util/AbstractMap;"
                | "Ljava/util/Map;"
                | "Ljava/lang/Cloneable;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/concurrent/ConcurrentHashMap;" => matches!(
            sup,
            "Ljava/util/AbstractMap;"
                | "Ljava/util/Map;"
                | "Ljava/util/concurrent/ConcurrentMap;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/LinkedHashMap;" => matches!(
            sup,
            "Ljava/util/HashMap;"
                | "Ljava/util/AbstractMap;"
                | "Ljava/util/Map;"
                | "Ljava/lang/Cloneable;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/HashSet;" => matches!(
            sup,
            "Ljava/util/AbstractSet;"
                | "Ljava/util/AbstractCollection;"
                | "Ljava/util/Set;"
                | "Ljava/util/Collection;"
                | "Ljava/lang/Iterable;"
                | "Ljava/lang/Cloneable;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/LinkedHashSet;" => matches!(
            sup,
            "Ljava/util/HashSet;"
                | "Ljava/util/AbstractSet;"
                | "Ljava/util/AbstractCollection;"
                | "Ljava/util/Set;"
                | "Ljava/util/Collection;"
                | "Ljava/lang/Iterable;"
                | "Ljava/lang/Cloneable;"
                | "Ljava/io/Serializable;"
        ),
        "Ljava/util/Map$Entry;"
        | "Ljava/lang/Runtime;"
        | "Ljava/lang/ProcessBuilder;"
        | "Ljava/lang/Process;"
        | "Ljava/util/Iterator;"
        | "Ldalvik/system/DexPathList;"
        | "Ldalvik/system/DexPathList$Element;"
        | "Ldalvik/system/DexPathList$NativeLibraryElement;"
        | "Ldalvik/system/DexFile;"
        | "Ljava/util/Enumeration;"
        | "Landroid/app/ActivityThread;"
        | "Landroid/os/UserHandle;" => sup == "Ljava/lang/Object;",
        "Ljava/net/URL;" | "Ljava/net/InetAddress;" => sup == "Ljava/io/Serializable;",
        "Ljava/net/InetSocketAddress;" => {
            matches!(sup, "Ljava/net/SocketAddress;" | "Ljava/io/Serializable;")
        }
        "Ljava/net/HttpURLConnection;" => sup == "Ljava/net/URLConnection;",
        "Ljavax/net/ssl/HttpsURLConnection;" => matches!(
            sup,
            "Ljava/net/HttpURLConnection;" | "Ljava/net/URLConnection;"
        ),
        "Ljava/net/Socket;" => matches!(sup, "Ljava/io/Closeable;" | "Ljava/lang/AutoCloseable;"),
        "Ljava/io/OutputStream;" => matches!(
            sup,
            "Ljava/io/Closeable;" | "Ljava/io/Flushable;" | "Ljava/lang/AutoCloseable;"
        ),
        "Ljava/io/FileOutputStream;"
        | "Ljava/io/BufferedOutputStream;"
        | "Ljava/io/ByteArrayOutputStream;" => matches!(
            sup,
            "Ljava/io/OutputStream;"
                | "Ljava/io/FilterOutputStream;"
                | "Ljava/io/Closeable;"
                | "Ljava/io/Flushable;"
                | "Ljava/lang/AutoCloseable;"
        ),
        "Ljava/io/FileInputStream;" | "Ljava/io/BufferedInputStream;" => matches!(
            sup,
            "Ljava/io/InputStream;"
                | "Ljava/io/FilterInputStream;"
                | "Ljava/io/Closeable;"
                | "Ljava/lang/AutoCloseable;"
        ),
        "Ljava/io/DataInputStream;" => matches!(
            sup,
            "Ljava/io/InputStream;"
                | "Ljava/io/FilterInputStream;"
                | "Ljava/io/DataInput;"
                | "Ljava/io/Closeable;"
                | "Ljava/lang/AutoCloseable;"
        ),
        "Ljava/util/zip/ZipFile;" => {
            matches!(sup, "Ljava/io/Closeable;" | "Ljava/lang/AutoCloseable;")
        }
        "Ljava/nio/ByteBuffer;" => matches!(sup, "Ljava/nio/Buffer;" | "Ljava/lang/Comparable;"),
        "Ljava/nio/charset/CharsetDecoder;" | "Ljava/util/zip/Inflater;" => false,
        "Ljava/util/zip/InflaterInputStream;" => matches!(
            sup,
            "Ljava/io/FilterInputStream;"
                | "Ljava/io/InputStream;"
                | "Ljava/io/Closeable;"
                | "Ljava/lang/AutoCloseable;"
        ),
        "Ljava/util/zip/ZipInputStream;" => matches!(
            sup,
            "Ljava/util/zip/InflaterInputStream;"
                | "Ljava/io/FilterInputStream;"
                | "Ljava/io/InputStream;"
                | "Ljava/io/Closeable;"
                | "Ljava/lang/AutoCloseable;"
        ),
        "Ljava/util/zip/ZipEntry;" => sup == "Ljava/lang/Cloneable;",
        "Ldalvik/system/InMemoryDexClassLoader;"
        | "Ldalvik/system/DexClassLoader;"
        | "Ldalvik/system/PathClassLoader;" => matches!(
            sup,
            "Ldalvik/system/BaseDexClassLoader;" | "Ljava/lang/ClassLoader;"
        ),
        "Ldalvik/system/BaseDexClassLoader;" => sup == "Ljava/lang/ClassLoader;",
        "Landroid/content/pm/IPackageManager;" => sup == "Landroid/os/IInterface;",
        "Ljava/lang/Thread;" => sup == "Ljava/lang/Runnable;",
        "Ljava/lang/reflect/Method;"
        | "Ljava/lang/reflect/Constructor;"
        | "Ljava/lang/reflect/Field;" => matches!(
            sup,
            "Ljava/lang/reflect/AccessibleObject;"
                | "Ljava/lang/reflect/Member;"
                | "Ljava/lang/reflect/AnnotatedElement;"
        ),
        _ => {
            crate::android_packer_sdk::is_packer_sandbox_subtype(sub, sup)
                || is_android_exception_subtype(sub, sup)
        }
    }
}

pub(crate) fn is_context_class(class: &str) -> bool {
    matches!(
        class,
        "Landroid/content/Context;"
            | "Landroid/content/ContextWrapper;"
            | "Landroid/app/ContextImpl;"
            | "Landroid/app/Activity;"
            | "Landroid/app/Application;"
            | "Landroid/app/Service;"
    )
}

fn system_service_class(service_name: &str) -> &'static str {
    match service_name {
        "phone" => "Landroid/telephony/TelephonyManager;",
        "connectivity" => "Landroid/net/ConnectivityManager;",
        "wifi" => "Landroid/net/wifi/WifiManager;",
        "window" => "Landroid/view/WindowManager;",
        "activity" => "Landroid/app/ActivityManager;",
        "power" => "Landroid/os/PowerManager;",
        "location" => "Landroid/location/LocationManager;",
        "sensor" => "Landroid/hardware/SensorManager;",
        "accessibility" => "Landroid/view/accessibility/AccessibilityManager;",
        "audio" => "Landroid/media/AudioManager;",
        "notification" => "Landroid/app/NotificationManager;",
        "clipboard" => "Landroid/content/ClipboardManager;",
        "input_method" => "Landroid/view/inputmethod/InputMethodManager;",
        "package" => "Landroid/content/pm/PackageManager;",
        _ => "Ljava/lang/Object;",
    }
}

impl Evaluator<'_, '_> {
    /// Allocates a sandbox-only Android object on the heap (`Obj::Scratch`) and registers its
    /// rich state in `SandboxState::android.objects`.
    pub(crate) fn alloc_native(
        &mut self,
        handle: crate::registry::NativeHandle,
    ) -> EvalResult<EvalValue> {
        let class = handle.borrow().class_desc();
        self.alloc_android_obj(class, AndroidObj::Native(handle))
    }

    pub(crate) fn init_native_obj(
        &mut self,
        recv: &EvalValue,
        handle: crate::registry::NativeHandle,
    ) -> EvalResult<()> {
        let class = handle.borrow().class_desc();
        self.init_android_obj(recv, class, AndroidObj::Native(handle))
    }

    pub(crate) fn alloc_android_obj(
        &mut self,
        class: &str,
        obj: AndroidObj,
    ) -> EvalResult<EvalValue> {
        let id = self.heap.alloc(Obj::Scratch(ScratchObj {
            class: Rc::from(class),
            fields: BTreeMap::new(),
        }))?;
        if let Some(sb) = &mut self.sandbox {
            sb.android.objects.insert(id, obj);
        }
        Ok(EvalValue::Ref(id))
    }

    pub(crate) fn init_android_obj(
        &mut self,
        recv: &EvalValue,
        class: &str,
        obj: AndroidObj,
    ) -> EvalResult<()> {
        let EvalValue::Ref(id) = recv else {
            return refuse(Reason::Unmodelled, "android constructor receiver");
        };
        if let Some(slot) = self.heap.get_mut(*id) {
            *slot = Obj::Scratch(ScratchObj {
                class: Rc::from(class),
                fields: BTreeMap::new(),
            });
        } else {
            return refuse(Reason::Unmodelled, "dangling android constructor receiver");
        }
        if let Some(sb) = &mut self.sandbox {
            sb.android.objects.insert(*id, obj);
        }
        Ok(())
    }

    /// Initializes a sandbox Android object while preserving an existing `Obj::Scratch`
    /// (for example when a program subclass like `MyThread extends Thread` calls `super()`).
    fn init_android_obj_preserving_subclass(
        &mut self,
        recv: &EvalValue,
        class: &str,
        obj: AndroidObj,
    ) -> EvalResult<()> {
        let EvalValue::Ref(id) = recv else {
            return refuse(Reason::Unmodelled, "android constructor receiver");
        };
        match self.heap.get_mut(*id) {
            Some(slot @ Obj::Uninit(_)) => {
                *slot = Obj::Scratch(ScratchObj {
                    class: Rc::from(class),
                    fields: BTreeMap::new(),
                });
            }
            Some(Obj::Scratch(_)) => {}
            Some(_) => {
                return refuse(
                    Reason::Unmodelled,
                    "unexpected android constructor receiver",
                );
            }
            None => return refuse(Reason::Unmodelled, "dangling android constructor receiver"),
        }
        if let Some(sb) = &mut self.sandbox {
            sb.android.objects.insert(*id, obj);
        }
        Ok(())
    }

    pub(crate) fn android_obj(&self, v: &EvalValue) -> Option<&AndroidObj> {
        let EvalValue::Ref(id) = v else {
            return None;
        };
        self.sandbox.as_ref()?.android.objects.get(id)
    }

    pub(crate) fn android_obj_by_id(&self, id: ObjId) -> Option<&AndroidObj> {
        self.sandbox.as_ref()?.android.objects.get(&id)
    }

    pub(crate) fn android_obj_by_id_mut(&mut self, id: ObjId) -> Option<&mut AndroidObj> {
        self.sandbox.as_mut()?.android.objects.get_mut(&id)
    }

    pub(crate) fn alloc_str(&mut self, text: &str) -> EvalResult<EvalValue> {
        let units: Vec<u16> = text.encode_utf16().collect();
        self.charge(units.len() as u64)?;
        self.heap.string(units)
    }

    pub(crate) fn alloc_str_array(&mut self, items: &[&str]) -> EvalResult<EvalValue> {
        self.charge(1u64.saturating_add(items.len() as u64))?;
        let mut vals = Vec::with_capacity(items.len());
        for &s in items {
            vals.push(self.alloc_str(s)?);
        }
        self.heap.array("[Ljava/lang/String;", ArrData::L(vals))
    }

    pub(crate) fn read_str_opt(&mut self, v: &EvalValue) -> EvalResult<Option<String>> {
        if v.is_null() {
            return Ok(None);
        }
        let Some(units) = self.heap.str_of(v)? else {
            return Ok(None);
        };
        self.charge(units.len() as u64)?;
        Ok(Some(String::from_utf16_lossy(&units)))
    }

    pub(crate) fn read_str_req(
        &mut self,
        v: &EvalValue,
        detail: &'static str,
    ) -> EvalResult<String> {
        match self.read_str_opt(v)? {
            Some(s) => Ok(s),
            None => self.throw_runtime("Ljava/lang/NullPointerException;", None, detail),
        }
    }

    pub(crate) fn effective_package_name(&self) -> String {
        if let Some(sb) = &self.sandbox {
            return sb.vfs.package_name().to_owned();
        }
        "com.example.app".to_owned()
    }

    /// Whether `recv` is a program subclass instance whose class (or a program superclass)
    /// defines a non-static, non-private method `(name, desc)`.
    pub(crate) fn has_program_method_override(
        &self,
        recv: &EvalValue,
        name: &str,
        desc: &str,
    ) -> bool {
        let EvalValue::Ref(id) = recv else {
            return false;
        };
        let Some(Obj::Scratch(s)) = self.heap.get(*id) else {
            return false;
        };
        let p = self.cx.program;
        let syms = p.symbols();
        let Some(ty) = syms.lookup_type(&s.class) else {
            return false;
        };
        if !self.is_program_class(ty) {
            return false;
        }
        let Some(name_id) = syms.lookup_string(name) else {
            return false;
        };
        let Some(proto_id) = syms.lookup_proto_desc(desc) else {
            return false;
        };
        for cur in std::iter::once(ty)
            .chain(p.superclass_chain(ty))
            .take(crate::sandbox::MAX_SUPERCLASS_DEPTH)
        {
            if !self.is_program_class(cur) {
                break;
            }
            if let Some(mid) = syms.find_method(cur, name_id, proto_id) {
                if let Some((cd, idx)) = p.method_def(mid) {
                    if cd.ty == cur {
                        if let Some(md) = cd.methods.get(idx) {
                            if !md.access.is_static() && !md.access.is_private() {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    }

    fn is_program_subclass_instance(&self, recv: &EvalValue) -> bool {
        let EvalValue::Ref(id) = recv else {
            return false;
        };
        let Some(Obj::Scratch(s)) = self.heap.get(*id) else {
            return false;
        };
        self.cx
            .program
            .symbols()
            .lookup_type(&s.class)
            .is_some_and(|ty| self.is_program_class(ty))
    }

    /// Handles static field reads for Android framework classes in `EvalMode::Sandbox`.
    pub(crate) fn try_android_static_field(
        &mut self,
        class: &str,
        name: &str,
        ty: &str,
    ) -> Option<EvalResult<EvalValue>> {
        if !self.is_sandbox() {
            return None;
        }
        if let Some(f) = crate::registry::registry().static_field(class, name, ty) {
            return Some(f(self, class, name, ty));
        }
        let device = self.policy.sandbox.device;
        match (class, name, ty) {
            ("Landroid/os/Build;", "BRAND", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str(device.brand())))
            }
            ("Landroid/os/Build;", "MANUFACTURER", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.manufacturer())),
            ),
            ("Landroid/os/Build;", "MODEL", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str(device.model())))
            }
            ("Landroid/os/Build;", "DEVICE", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.device())),
            ),
            ("Landroid/os/Build;", "PRODUCT", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.product())),
            ),
            ("Landroid/os/Build;", "BOARD", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str(device.board())))
            }
            ("Landroid/os/Build;", "HARDWARE", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.hardware())),
            ),
            ("Landroid/os/Build;", "FINGERPRINT", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.fingerprint())),
            ),
            ("Landroid/os/Build;", "ID", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.build_id())),
            ),
            ("Landroid/os/Build;", "DISPLAY", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.display())),
            ),
            ("Landroid/os/Build;", "TYPE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("user")))
            }
            ("Landroid/os/Build;", "TAGS", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("release-keys")))
            }
            ("Landroid/os/Build;", "USER", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("android-build")),
            ),
            ("Landroid/os/Build;", "HOST", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("build-host")))
            }
            ("Landroid/os/Build;", "BOOTLOADER", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("slider-1.0")))
            }
            ("Landroid/os/Build;", "SERIAL", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("unknown")))
            }
            ("Landroid/os/Build;", "CPU_ABI", "Ljava/lang/String;") => {
                let abi = device
                    .supported_abis()
                    .first()
                    .copied()
                    .unwrap_or("arm64-v8a");
                Some(self.charge(1).and_then(|()| self.alloc_str(abi)))
            }
            ("Landroid/os/Build;", "CPU_ABI2", "Ljava/lang/String;") => {
                let abi = device.supported_abis().get(1).copied().unwrap_or("");
                Some(self.charge(1).and_then(|()| self.alloc_str(abi)))
            }
            ("Landroid/os/Build;", "SUPPORTED_ABIS", "[Ljava/lang/String;") => {
                Some(self.alloc_str_array(device.supported_abis()))
            }
            ("Landroid/os/Build;", "SUPPORTED_64_BIT_ABIS", "[Ljava/lang/String;") => {
                Some(self.alloc_str_array(&["arm64-v8a"]))
            }
            ("Landroid/os/Build;", "SUPPORTED_32_BIT_ABIS", "[Ljava/lang/String;") => {
                let abis: Vec<&str> = device
                    .supported_abis()
                    .iter()
                    .copied()
                    .filter(|a| *a != "arm64-v8a")
                    .collect();
                Some(self.alloc_str_array(&abis))
            }
            ("Landroid/os/Build$VERSION;", "RELEASE", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(device.android_release())),
            ),
            ("Landroid/os/Build$VERSION;", "SDK_INT", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(device.sdk_int())))
            }
            ("Landroid/os/Build$VERSION;", "SDK", "Ljava/lang/String;") => {
                let sdk = device.sdk_int().to_string();
                Some(self.charge(1).and_then(|()| self.alloc_str(&sdk)))
            }
            ("Landroid/os/Build$VERSION;", "CODENAME", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("REL")))
            }
            ("Landroid/os/Build$VERSION;", "INCREMENTAL", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("12345678")))
            }
            ("Landroid/os/Build$VERSION;", "SECURITY_PATCH", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("2025-01-05")))
            }
            ("Landroid/os/Build$VERSION;", "BASE_OS", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("")))
            }
            ("Landroid/os/Build$VERSION;", "PREVIEW_SDK_INT", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(0)))
            }
            ("Landroid/provider/Settings$Secure;", "ANDROID_ID", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("android_id")))
            }
            (
                "Landroid/content/pm/PackageManager;" | "Landroid/app/ApplicationPackageManager;",
                "GET_SIGNATURES",
                "I",
            ) => Some(self.charge(1).map(|()| EvalValue::I32(64))),
            (
                "Landroid/content/pm/PackageManager;" | "Landroid/app/ApplicationPackageManager;",
                "GET_SIGNING_CERTIFICATES",
                "I",
            ) => Some(self.charge(1).map(|()| EvalValue::I32(0x0800_0000))),
            (
                "Landroid/content/pm/PackageManager;" | "Landroid/app/ApplicationPackageManager;",
                "GET_META_DATA",
                "I",
            ) => Some(self.charge(1).map(|()| EvalValue::I32(128))),
            ("Landroid/content/Context;", "MODE_PRIVATE", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(0)))
            }
            ("Ljava/io/File;", "separator", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("/")))
            }
            ("Ljava/io/File;", "separatorChar", "C") => {
                Some(self.charge(1).map(|()| EvalValue::I32(i32::from(b'/'))))
            }
            ("Ljava/io/File;", "pathSeparator", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str(":")))
            }
            ("Ljava/io/File;", "pathSeparatorChar", "C") => {
                Some(self.charge(1).map(|()| EvalValue::I32(i32::from(b':'))))
            }
            ("Lorg/json/JSONObject;", "NULL", "Ljava/lang/Object;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Lorg/json/JSONObject$1;", AndroidObj::JsonNull)
                }))
            }
            _ => self.try_packer_static_field(class, name, ty),
        }
    }

    /// Handles instance field reads (`Op::InstanceGet`) on sandbox-modelled Android objects
    /// (`PackageInfo`, `ApplicationInfo`) in `EvalMode::Sandbox`.
    pub(crate) fn try_android_instance_get(
        &mut self,
        obj: &EvalValue,
        field: FieldId,
    ) -> EvalResult<Option<EvalValue>> {
        if !self.is_sandbox() {
            return Ok(None);
        }
        if self.cx.program.resolve_field_def(field).is_some() {
            return Ok(None);
        }
        let s = self.cx.program.symbols();
        let Some(fs) = s.get_field(field) else {
            return Ok(None);
        };
        let class = s.type_desc(fs.class).to_owned();
        let name = s.get_string(fs.name).unwrap_or("").to_owned();
        let ty = s.type_desc(fs.ty).to_owned();
        self.try_android_instance_get_by_name(obj, &class, &name, &ty)
    }

    /// Handles instance field reads by textual `(class, name, ty)` on sandbox Android objects.
    pub(crate) fn try_android_instance_get_by_name(
        &mut self,
        obj: &EvalValue,
        class: &str,
        name: &str,
        ty: &str,
    ) -> EvalResult<Option<EvalValue>> {
        if !self.is_sandbox() {
            return Ok(None);
        }
        if let Some(val) = self.try_packer_instance_get_by_name(obj, class, name, ty)? {
            return Ok(Some(val));
        }
        // `java.io.FilterInputStream.in` on program subclasses (`hn extends FilterInputStream`).
        if name == "in" && ty == "Ljava/io/InputStream;" {
            if let EvalValue::Ref(id) = *obj {
                if let Some(inner) = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| sb.android.filter_stream_in.get(&id))
                    .cloned()
                {
                    self.charge(1)?;
                    return Ok(Some(inner));
                }
                if class == "Ljava/io/FilterInputStream;" {
                    self.charge(1)?;
                    return Ok(Some(EvalValue::Null));
                }
            }
        }
        let Some(aobj) = self.android_obj(obj).cloned() else {
            return Ok(None);
        };
        match aobj {
            AndroidObj::FileDescriptor { fd } => match (name, ty) {
                ("descriptor" | "fd", "I") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(fd)))
                }
                _ => Ok(None),
            },
            AndroidObj::Native(handle) => {
                let cls = handle.borrow().class_desc();
                if let Some(f) = crate::registry::registry().instance_field(cls, name, ty) {
                    f(self, &handle, name, ty)
                } else {
                    Ok(None)
                }
            }
            AndroidObj::PackageInfo {
                pkg,
                ver_name,
                ver_code,
                certs,
            } => match (name, ty) {
                ("packageName", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    self.alloc_str(&pkg).map(Some)
                }
                ("versionName", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    self.alloc_str(&ver_name).map(Some)
                }
                ("versionCode", "I") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(ver_code as i32)))
                }
                ("signatures", "[Landroid/content/pm/Signature;") => {
                    self.charge(1u64.saturating_add(certs.len() as u64))?;
                    let mut sigs = Vec::with_capacity(certs.len());
                    for der in certs {
                        sigs.push(self.alloc_android_obj(
                            "Landroid/content/pm/Signature;",
                            AndroidObj::Signature(der),
                        )?);
                    }
                    self.heap
                        .array("[Landroid/content/pm/Signature;", ArrData::L(sigs))
                        .map(Some)
                }
                ("applicationInfo", "Landroid/content/pm/ApplicationInfo;") => {
                    self.charge(1)?;
                    let info = make_app_info(&pkg);
                    self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
                        .map(Some)
                }
                _ => Ok(None),
            },
            AndroidObj::ApplicationInfo {
                pkg,
                source_dir,
                data_dir,
                native_lib_dir,
            } => match (name, ty) {
                ("packageName", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    self.alloc_str(&pkg).map(Some)
                }
                ("sourceDir" | "publicSourceDir", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    self.alloc_str(&source_dir).map(Some)
                }
                ("dataDir", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    self.alloc_str(&data_dir).map(Some)
                }
                ("nativeLibraryDir", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    self.alloc_str(&native_lib_dir).map(Some)
                }
                ("targetSdkVersion", "I") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(self.policy.sandbox.device.sdk_int())))
                }
                ("minSdkVersion", "I") => {
                    self.charge(1)?;
                    let min_sdk = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.apk_ctx)
                        .and_then(dexrs_plugin::EvalApkContext::min_sdk)
                        .unwrap_or(21) as i32;
                    Ok(Some(EvalValue::I32(min_sdk)))
                }
                _ => Ok(None),
            },
            AndroidObj::ClassLoader { .. } => {
                let EvalValue::Ref(cl_id) = *obj else {
                    return Ok(None);
                };
                match (name, ty) {
                    ("pathList", "Ldalvik/system/DexPathList;" | "Ljava/lang/Object;") => {
                        self.get_or_materialize_dex_path_list(cl_id).map(Some)
                    }
                    ("parent", "Ljava/lang/ClassLoader;" | "Ljava/lang/Object;") => {
                        self.charge(1)?;
                        let parent = self
                            .sandbox
                            .as_ref()
                            .and_then(|sb| sb.android.classloader_parents.get(&cl_id).copied())
                            .map_or(EvalValue::Null, EvalValue::Ref);
                        Ok(Some(parent))
                    }
                    _ => Ok(None),
                }
            }
            AndroidObj::DexPathList { elements } => match (name, ty) {
                (
                    "nativeLibraryDirectories" | "systemNativeLibraryDirectories",
                    "Ljava/util/List;" | "Ljava/lang/Object;",
                ) => {
                    let EvalValue::Ref(pl_id) = *obj else {
                        return Ok(None);
                    };
                    self.dex_path_list_native_dirs(pl_id, name == "systemNativeLibraryDirectories")
                        .map(Some)
                }
                (
                    "nativeLibraryPathElements",
                    "[Ldalvik/system/DexPathList$NativeLibraryElement;"
                    | "[Ljava/lang/Object;"
                    | "Ljava/lang/Object;",
                ) => {
                    let EvalValue::Ref(pl_id) = *obj else {
                        return Ok(None);
                    };
                    self.dex_path_list_native_elements(pl_id).map(Some)
                }
                ("definingContext", "Ljava/lang/ClassLoader;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    let EvalValue::Ref(pl_id) = *obj else {
                        return Ok(None);
                    };
                    let owner = self.sandbox.as_ref().and_then(|sb| {
                        sb.android
                            .classloader_path_lists
                            .iter()
                            .find(|(_, v)| **v == pl_id)
                            .map(|(k, _)| *k)
                    });
                    Ok(Some(owner.map_or(EvalValue::Null, EvalValue::Ref)))
                }
                (
                    "dexElements",
                    "[Ldalvik/system/DexPathList$Element;"
                    | "[Ljava/lang/Object;"
                    | "Ljava/lang/Object;",
                ) => {
                    self.charge(1u64.saturating_add(elements.len() as u64))?;
                    let vals: Vec<EvalValue> = elements.into_iter().map(EvalValue::Ref).collect();
                    self.heap
                        .array("[Ldalvik/system/DexPathList$Element;", ArrData::L(vals))
                        .map(Some)
                }
                _ => Ok(None),
            },
            AndroidObj::NativeLibraryElement { path, zip_dir } => match (name, ty) {
                ("path", "Ljava/io/File;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }
                ("zipDir", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    match zip_dir {
                        Some(z) => self.alloc_str(&z).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                }
                _ => Ok(None),
            },
            AndroidObj::DexPathElement { dex_file, path } => match (name, ty) {
                ("dexFile", "Ldalvik/system/DexFile;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::Ref(dex_file)))
                }
                ("path" | "file", "Ljava/io/File;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }
                _ => Ok(None),
            },
            AndroidObj::DexFile { path, cookie, .. } => match (name, ty) {
                ("mFileName", "Ljava/lang/String;") => {
                    self.charge(1)?;
                    self.alloc_str(&path).map(Some)
                }
                ("mCookie" | "mInternalCookie", "Ljava/lang/Object;" | "[J") => {
                    self.charge(1u64.saturating_add(cookie.len() as u64))?;
                    self.heap.array("[J", ArrData::J(cookie)).map(Some)
                }
                _ => Ok(None),
            },
            AndroidObj::ActivityThread => match (name, ty) {
                ("mInitialApplication", "Landroid/app/Application;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    self.alloc_android_obj("Landroid/app/Application;", AndroidObj::Context)
                        .map(Some)
                }
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// Dispatches Android sandbox model calls (`EvalMode::Sandbox` only).
    pub(crate) fn try_android_sandbox_call(
        &mut self,
        kind: InvokeKind,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() {
            return None;
        }
        let class = &*names.class;
        let name = &*names.name;
        let desc = &*names.desc;

        // 1a. Hidden `Runtime.load(String, ClassLoader)` / `loadLibrary0(ClassLoader, String)`
        //     (what `System.load`/`loadLibrary` call; packers reach them reflectively).
        if class == "Ljava/lang/Runtime;" && kind != InvokeKind::Static {
            let lib_idx = match (name, desc) {
                ("load", "(Ljava/lang/String;Ljava/lang/ClassLoader;)V") => Some(1),
                ("load0" | "loadLibrary0", "(Ljava/lang/Class;Ljava/lang/String;)V")
                | ("loadLibrary0", "(Ljava/lang/ClassLoader;Ljava/lang/String;)V") => Some(2),
                _ => None,
            };
            if let Some(i) = lib_idx {
                let is_path = name != "loadLibrary0";
                let lib_arg = args.get(i).cloned();
                return Some(self.handle_load_library(class, name, desc, is_path, lib_arg));
            }
        }

        // 1. System.loadLibrary / System.load (and Runtime equivalents)
        if matches!(class, "Ljava/lang/System;" | "Ljava/lang/Runtime;")
            && matches!(name, "loadLibrary" | "load")
            && desc == "(Ljava/lang/String;)V"
        {
            let is_path = name == "load";
            let lib_arg = if kind == InvokeKind::Static {
                args.first().cloned()
            } else {
                args.get(1).cloned()
            };
            return Some(self.handle_load_library(class, name, desc, is_path, lib_arg));
        }

        // 2. Static Android framework methods (existing stateful Process/SystemClock first,
        //    then sandbox-only concrete device-range & ViewConfiguration getters).
        if kind == InvokeKind::Static {
            if let Some(res) = self.try_android_static_call(class, name, desc, args) {
                return Some(res);
            }
            if class == "Ljava/io/DataInputStream;"
                && name == "readUTF"
                && desc == "(Ljava/io/DataInput;)Ljava/lang/String;"
            {
                if let Some(EvalValue::Ref(id)) = args.first() {
                    if matches!(
                        self.android_obj_by_id(*id),
                        Some(AndroidObj::FileInputStream { .. })
                    ) {
                        return Some(self.fis_read_utf(*id));
                    }
                }
                return None;
            }
            return self.try_sandbox_device_range_call(class, name, desc);
        }

        // 3. Instance / constructor calls
        let recv = args.first()?;
        if recv.is_null() {
            return None;
        }

        // Class.getClassLoader() delegates to the coherent singleton app ClassLoader
        // so ART pathList/dexElements/dexFile reflection works uniformly from Class or Context.
        if class == "Ljava/lang/Class;"
            && name == "getClassLoader"
            && desc == "()Ljava/lang/ClassLoader;"
            && matches!(recv, EvalValue::Class(_))
        {
            if let EvalValue::Class(cls) = recv {
                let defining = self.stage2_payload_label(cls).and_then(|label| {
                    self.sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.stage2_defining_loaders.get(&label).copied())
                });
                if let Some(loader) = defining {
                    return Some(self.charge(1).map(|()| Some(EvalValue::Ref(loader))));
                }
            }
            return Some(
                self.charge(1)
                    .and_then(|()| self.current_app_class_loader().map(Some)),
            );
        }

        // Class objects are canonical per descriptor: `hashCode()` is their identity hash.
        if (class == "Ljava/lang/Class;" || class == "Ljava/lang/Object;")
            && name == "hashCode"
            && desc == "()I"
        {
            if let EvalValue::Class(cls) = recv {
                let h = sandbox_class_identity_hash(cls);
                return Some(self.charge(1).map(|()| Some(EvalValue::I32(h))));
            }
        }

        // `Charset.newDecoder()`: a REPORT-mode decoder over the modelled charset.
        if name == "newDecoder" && desc == "()Ljava/nio/charset/CharsetDecoder;" {
            if let EvalValue::Ref(id) = recv {
                if let Some(Obj::Charset(cs)) = self.heap.get(*id) {
                    let cs = *cs;
                    return Some(self.charge(1).and_then(|()| {
                        self.alloc_android_obj(
                            "Ljava/nio/charset/CharsetDecoder;",
                            AndroidObj::CharsetDecoder(cs),
                        )
                        .map(Some)
                    }));
                }
            }
        }

        // Class.getSuperclass() for sandbox ART/Android framework classes.
        if class == "Ljava/lang/Class;" && name == "getSuperclass" && desc == "()Ljava/lang/Class;"
        {
            if let EvalValue::Class(cls) = recv {
                if let Some(sup) = sandbox_framework_superclass(cls) {
                    return Some(
                        self.charge(1)
                            .map(|()| Some(EvalValue::Class(Rc::from(sup)))),
                    );
                }
            }
        }

        // Android exception constructors
        if name == "<init>"
            && matches!(
                class,
                "Lorg/json/JSONException;"
                    | "Landroid/content/pm/PackageManager$NameNotFoundException;"
                    | "Landroid/content/res/Resources$NotFoundException;"
                    | "Landroid/util/AndroidException;"
                    | "Ljava/util/zip/ZipException;"
                    | "Ljava/net/MalformedURLException;"
                    | "Ljava/net/UnknownHostException;"
                    | "Landroid/provider/Settings$SettingNotFoundException;"
            )
        {
            return Some(self.handle_android_exception_init(class, desc, args));
        }

        // Constructors for sandbox-modelled classes
        if name == "<init>" {
            if class == "Ljava/lang/ClassLoader;"
                && matches!(desc, "()V" | "(Ljava/lang/ClassLoader;)V")
            {
                return Some(self.handle_program_class_loader_super_init(desc, args));
            }
            match class {
                "Lorg/json/JSONObject;" => return Some(self.handle_json_object_init(desc, args)),
                "Lorg/json/JSONArray;" => return Some(self.handle_json_array_init(desc, args)),
                "Landroid/os/Bundle;" => return Some(self.handle_bundle_init(desc, args)),
                "Landroid/content/Intent;" => return Some(self.handle_intent_init(desc, args)),
                "Ljava/io/File;" => return Some(self.handle_file_init(desc, args)),
                "Ljava/util/ArrayList;" => return Some(self.handle_array_list_init(desc, args)),
                "Ljava/util/LinkedList;" => return Some(self.handle_linked_list_init(desc, args)),
                "Ljava/util/HashMap;"
                | "Ljava/util/LinkedHashMap;"
                | "Ljava/util/concurrent/ConcurrentHashMap;" => {
                    return Some(self.handle_hash_map_init(class, desc, args));
                }
                "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" => {
                    return Some(self.handle_hash_set_init(class, desc, args));
                }
                _ if crate::registry::registry().ctor(class, desc).is_some() => {
                    let ctor = crate::registry::registry().ctor(class, desc)?;
                    let Some(recv) = args.first().cloned() else {
                        return Some(refuse(Reason::Unmodelled, "native ctor receiver"));
                    };
                    return Some(ctor(self, &recv, desc, args).map(|()| None));
                }
                "Ljava/net/URL;" => return Some(self.handle_url_init(desc, args)),
                "Ljava/net/InetSocketAddress;" => {
                    return Some(self.handle_inet_socket_addr_init(desc, args));
                }
                "Ljava/net/Socket;" => return Some(self.handle_socket_init(desc, args)),
                "Ljava/lang/ProcessBuilder;" => {
                    return Some(self.handle_process_builder_init(desc, args));
                }
                "Ljava/io/FileOutputStream;" => {
                    return Some(self.handle_file_output_stream_init(desc, args));
                }
                "Ljava/io/FileInputStream;" => {
                    return Some(self.handle_file_input_stream_init(desc, args));
                }
                "Ljava/io/RandomAccessFile;" => {
                    return Some(self.handle_random_access_file_init(desc, args));
                }
                "Ljava/io/BufferedInputStream;" => {
                    if let Some(EvalValue::Ref(id)) = args.get(1) {
                        if matches!(self.heap.get(*id), Some(Obj::Remote { .. }))
                            && self.has_sandbox_session()
                        {
                            return Some(self.session_member(class, name, desc, args));
                        }
                    }
                    return Some(self.handle_buffered_input_stream_init(desc, args));
                }
                "Ljava/io/DataInputStream;" => {
                    if let Some(EvalValue::Ref(id)) = args.get(1) {
                        if matches!(self.heap.get(*id), Some(Obj::Remote { .. }))
                            && self.has_sandbox_session()
                        {
                            return Some(self.session_member(class, name, desc, args));
                        }
                    }
                    return Some(self.handle_data_input_stream_init(desc, args));
                }
                "Ljava/io/FilterInputStream;" if desc == "(Ljava/io/InputStream;)V" => {
                    let inner = args.get(1).cloned().unwrap_or(EvalValue::Null);
                    if let EvalValue::Ref(id) = *recv {
                        if let Some(sb) = &mut self.sandbox {
                            sb.android.filter_stream_in.insert(id, inner);
                        }
                    }
                    return Some(self.charge(1).map(|()| None));
                }
                "Ljava/io/InputStream;" | "Ljava/io/OutputStream;" if desc == "()V" => {
                    return Some(self.charge(1).map(|()| None));
                }
                "Ljava/util/Random;" if desc == "()V" => {
                    return Some(self.handle_unseeded_random_init(args));
                }
                "Ljava/io/BufferedOutputStream;" => {
                    return Some(self.handle_buffered_output_stream_init(desc, args));
                }
                "Ljava/io/ByteArrayOutputStream;" => {
                    if self.has_sandbox_session() {
                        return Some(self.session_member(class, name, desc, args));
                    }
                    return Some(self.handle_byte_array_output_stream_init(desc, args));
                }
                "Ljava/util/zip/ZipFile;" => return Some(self.handle_zip_file_init(desc, args)),
                "Ljava/util/zip/Inflater;" => {
                    return Some(self.handle_zip_inflater_init(desc, args));
                }
                "Ljava/util/zip/InflaterInputStream;" => {
                    return Some(self.handle_inflater_input_stream_init(desc, args));
                }
                "Ljava/util/zip/GZIPInputStream;" => {
                    // With a JDK helper session, the real `GZIPInputStream` runs there (the
                    // established precedence); the pure-Rust model covers `--no-jdk-helper`.
                    if self.has_sandbox_session() {
                        return Some(self.session_member(class, name, desc, args));
                    }
                    return Some(self.handle_gzip_input_stream_init(desc, args));
                }
                "Ljava/util/zip/ZipInputStream;" => {
                    if let Some(EvalValue::Ref(id)) = args.get(1) {
                        if matches!(self.heap.get(*id), Some(Obj::Remote { .. }))
                            && self.has_sandbox_session()
                        {
                            return Some(self.session_member(class, name, desc, args));
                        }
                    }
                    return Some(self.handle_zip_input_stream_init(desc, args));
                }
                "Ljava/util/zip/ZipEntry;" if !self.has_sandbox_session() => {
                    return Some(self.handle_zip_entry_init(desc, args));
                }
                "Ldalvik/system/InMemoryDexClassLoader;" => {
                    return Some(self.handle_in_memory_dex_classloader_init(desc, args));
                }
                "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;" => {
                    return Some(self.handle_path_dex_classloader_init(class, desc, args));
                }
                "Ldalvik/system/DexFile;" => return Some(self.handle_dex_file_init(desc, args)),
                "Ljava/lang/Thread;" => return Some(self.handle_thread_init(desc, args)),
                "Landroid/os/Handler;" => return Some(self.handle_handler_init(desc, args)),
                "Landroid/content/pm/Signature;" => {
                    return Some(self.handle_signature_init(desc, args));
                }
                _ => {
                    if let Some(res) = self.try_packer_ctor(class, desc, args) {
                        return Some(res);
                    }
                }
            }
        }

        // Respect program subclass overrides and `invoke-super` on subclasses of Context,
        // Thread, and Handler so virtual/super dispatch executes program DEX code first.
        let skip_for_program_subclass = name != "<init>"
            && self.is_program_subclass_instance(recv)
            && (kind == InvokeKind::Super
                || (matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
                    && self.has_program_method_override(recv, name, desc)));

        // Context family (handles opaque Context args as well as AndroidObj::Context)
        if is_context_class(class) && !skip_for_program_subclass {
            if let Some(res) = self.try_context_call(class, name, desc, args) {
                return Some(res);
            }
        }

        // Resources.getAssets / getString / openRawResource when receiver is AndroidObj::Resources or opaque
        if class == "Landroid/content/res/Resources;" {
            if name == "getAssets" && desc == "()Landroid/content/res/AssetManager;" {
                return Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/res/AssetManager;",
                        AndroidObj::AssetManager,
                    )
                    .map(Some)
                }));
            }
            if name == "getString" && desc == "(I)Ljava/lang/String;" {
                return Some(self.handle_get_string_res(args));
            }
            if name == "openRawResource"
                && matches!(
                    desc,
                    "(I)Ljava/io/InputStream;"
                        | "(ILandroid/util/TypedValue;)Ljava/io/InputStream;"
                )
            {
                return Some(self.handle_open_raw_resource(args));
            }
        }

        // Resources / AssetManager Wave 16 additions (works for both AndroidObj and opaque receivers)
        if let Some(res) = self.try_packer_res_or_assets_call(class, name, desc, args) {
            return Some(res);
        }

        // Dispatch based on the receiver's AndroidObj side-table entry (covers direct calls
        // AND Object.toString / equals / hashCode on any AndroidObj!).
        if let EvalValue::Ref(id) = recv {
            if let Some(aobj) = self.android_obj_by_id(*id).cloned() {
                if !(skip_for_program_subclass
                    && matches!(aobj, AndroidObj::Thread { .. } | AndroidObj::Handler))
                {
                    if let Some(res) =
                        self.try_android_obj_method(*id, &aobj, class, name, desc, args)
                    {
                        return Some(res);
                    }
                }
            }
            // Inherited / `super.*` `FilterInputStream` methods on program subclasses forward to `this.in`.
            if (!skip_for_program_subclass || kind == InvokeKind::Super)
                && matches!(
                    (name, desc),
                    ("close" | "reset", "()V")
                        | ("available" | "read", "()I")
                        | ("read", "([B)I" | "([BII)I")
                        | ("skip", "(J)J")
                        | ("mark", "(I)V")
                        | ("markSupported", "()Z")
                )
            {
                if let Some(inner) = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| sb.android.filter_stream_in.get(id))
                    .cloned()
                {
                    if inner.is_null() {
                        return Some(self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("FilterInputStream.in == null"),
                            "FilterInputStream null inner",
                        ));
                    }
                    let mut fwd_args = Vec::with_capacity(args.len());
                    fwd_args.push(inner);
                    if let Some(rest) = args.get(1..) {
                        fwd_args.extend_from_slice(rest);
                    }
                    return Some(self.sandbox_dispatch_framework(
                        "Ljava/io/InputStream;",
                        None,
                        name,
                        desc,
                        InvokeKind::Virtual,
                        &fwd_args,
                    ));
                }
            }
            // Thread.currentThread().getName() on Obj::Thread
            if class == "Ljava/lang/Thread;"
                && name == "getName"
                && desc == "()Ljava/lang/String;"
                && matches!(self.heap.get(*id), Some(Obj::Thread))
            {
                return Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str("main").map(Some)),
                );
            }
        }

        // Also handle PackageManager / ApplicationPackageManager / IPackageManager & system services
        // if passed as opaque arguments.
        if matches!(recv, EvalValue::Opaque(_)) {
            if matches!(
                class,
                "Landroid/content/pm/PackageManager;"
                    | "Landroid/app/ApplicationPackageManager;"
                    | "Landroid/content/pm/IPackageManager;"
            ) {
                return self.try_package_manager_call(name, desc, args);
            }
            if let Some(res) = self.try_packer_system_service_call(class, name, desc, args) {
                return Some(res);
            }
        }

        None
    }

    /// Dispatches a framework call reached via `Selected::Framework(fw_class)` on a program
    /// subclass of an Android framework class (e.g. `MyApp extends Application`,
    /// `MyThread extends Thread`, `MyHandler extends Handler`).
    pub(crate) fn try_android_framework_inherited(
        &mut self,
        fw_class: &str,
        names: &MethodNames,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() {
            return None;
        }
        if is_context_class(fw_class) {
            return self.try_context_call(fw_class, &names.name, &names.desc, args);
        }
        if fw_class == "Ljava/lang/Thread;" {
            if let Some(EvalValue::Ref(id)) = args.first() {
                if &*names.name == "run" && &*names.desc == "()V" {
                    let recv_id = *id;
                    return Some((|| {
                        self.charge(1)?;
                        let runnable = match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::Thread { runnable, .. }) => runnable.clone(),
                            _ => None,
                        };
                        if let Some(target) = runnable {
                            self.invoke_runnable_inline(&target)?;
                        }
                        Ok(None)
                    })());
                }
                return self.try_thread_call(*id, &names.name, &names.desc, args);
            }
        }
        if fw_class == "Landroid/os/Handler;" {
            if let Some(EvalValue::Ref(id)) = args.first() {
                return self.try_handler_call(*id, &names.name, &names.desc, args);
            }
        }
        // A program `ClassLoader` subclass reaching the framework's own members (`getParent`,
        // `findLoadedClass`, `findLibrary`, ...): the same models as a sandbox loader, with no
        // captured payload of its own.
        if matches!(
            fw_class,
            "Ljava/lang/ClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;"
        ) {
            if let Some(EvalValue::Ref(id)) = args.first() {
                return self.try_classloader_call(*id, false, &names.name, &names.desc, args);
            }
        }
        None
    }

    /// `Host::program_to_string` support for `AndroidObj` instances (used by `StringBuilder.append`).
    pub(crate) fn try_android_object_to_string(
        &mut self,
        obj: ObjId,
    ) -> Option<EvalResult<Rc<[u16]>>> {
        self.try_android_object_to_string_depth(obj, 0)
    }

    pub(crate) fn try_android_object_to_string_depth(
        &mut self,
        obj: ObjId,
        depth: u8,
    ) -> Option<EvalResult<Rc<[u16]>>> {
        if !self.is_sandbox() {
            return None;
        }
        let aobj = self.android_obj_by_id(obj)?.clone();
        let text = match aobj {
            AndroidObj::Uri(s)
            | AndroidObj::File(s)
            | AndroidObj::Url(s)
            | AndroidObj::ZipEntry { name: s, .. } => s,
            AndroidObj::InetAddr { host, ip } => format!("{host}/{ip}"),
            AndroidObj::InetSocketAddr { host, port } => format!("{host}:{port}"),
            AndroidObj::Process { cmd } => format!("Process[cmd={}]", cmd.join(" ")),
            AndroidObj::ByteArrayOutputStream { buf } => String::from_utf8_lossy(&buf).into_owned(),
            AndroidObj::JsonObject(map) => json_object_to_value(&map).to_json(),
            AndroidObj::JsonArray(items) => JsonValue::Array(items).to_json(),
            AndroidObj::JsonNull => "null".to_owned(),
            AndroidObj::Signature(bytes) => bytes_to_lower_hex(&bytes),
            AndroidObj::Packer(pobj) => match self.packer_object_to_string_depth(&pobj, depth)? {
                Ok(s) => s,
                Err(r) => return Some(Err(r)),
            },
            _ => return None,
        };
        let units: Vec<u16> = text.encode_utf16().collect();
        if let Err(r) = self.charge(1u64.saturating_add(units.len() as u64)) {
            return Some(Err(r));
        }
        Some(Ok(Rc::from(units)))
    }

    /// `Host::program_equals` support for `AndroidObj` instances.
    pub(crate) fn try_android_object_equals(
        &mut self,
        obj: ObjId,
        other: &EvalValue,
    ) -> Option<EvalResult<bool>> {
        if !self.is_sandbox() {
            return None;
        }
        let aobj = self.android_obj_by_id(obj)?.clone();
        let other_id = match other {
            EvalValue::Ref(id) => *id,
            EvalValue::Opaque(_) => {
                return Some(refuse(Reason::Opaque, "android object equals with opaque"));
            }
            _ => return Some(Ok(false)),
        };
        let Some(other_obj) = self.android_obj_by_id(other_id) else {
            return Some(Ok(false));
        };
        let eq = match (&aobj, other_obj) {
            (AndroidObj::Signature(a), AndroidObj::Signature(b)) => a == b,
            (AndroidObj::Uri(a), AndroidObj::Uri(b))
            | (AndroidObj::File(a), AndroidObj::File(b))
            | (AndroidObj::Path(a), AndroidObj::Path(b))
            | (AndroidObj::Url(a), AndroidObj::Url(b))
            | (AndroidObj::InetAddr { ip: a, .. }, AndroidObj::InetAddr { ip: b, .. }) => a == b,
            (AndroidObj::JsonNull, AndroidObj::JsonNull) => true,
            (AndroidObj::Packer(a), AndroidObj::Packer(b)) => {
                self.packer_object_equals(a, b).unwrap_or(obj == other_id)
            }
            _ => obj == other_id,
        };
        Some(Ok(eq))
    }

    /// `Host::program_hash_code` support for `AndroidObj` instances.
    pub(crate) fn try_android_object_hash_code(&mut self, obj: ObjId) -> Option<EvalResult<i32>> {
        self.try_android_object_hash_code_depth(obj, 0)
    }

    pub(crate) fn try_android_object_hash_code_depth(
        &mut self,
        obj: ObjId,
        depth: u8,
    ) -> Option<EvalResult<i32>> {
        if !self.is_sandbox() {
            return None;
        }
        let aobj = self.android_obj_by_id(obj)?.clone();
        let h = match aobj {
            AndroidObj::Signature(bytes) => java_bytes_hash_code(&bytes),
            AndroidObj::Uri(s) | AndroidObj::File(s) | AndroidObj::Path(s) | AndroidObj::Url(s) => {
                let units: Vec<u16> = s.encode_utf16().collect();
                java_hash(&units)
            }
            AndroidObj::InetAddr { ip, .. } => {
                let units: Vec<u16> = ip.encode_utf16().collect();
                java_hash(&units)
            }
            AndroidObj::JsonNull => 0,
            AndroidObj::Packer(pobj) => return self.packer_object_hash_code_depth(&pobj, depth),
            // Objects whose `hashCode` is `Object`'s: a deterministic identity hash.
            AndroidObj::ClassLoader { .. }
            | AndroidObj::DexPathList { .. }
            | AndroidObj::DexPathElement { .. }
            | AndroidObj::NativeLibraryElement { .. }
            | AndroidObj::DexFile { .. }
            | AndroidObj::FileInputStream { .. }
            | AndroidObj::FileOutputStream { .. }
            | AndroidObj::RandomAccessFile { .. }
            | AndroidObj::FileChannel { .. }
            | AndroidObj::FileLock { .. }
            | AndroidObj::FileDescriptor { .. }
            | AndroidObj::Native(_)
            | AndroidObj::ZipFile { .. }
            | AndroidObj::ZipInflater { .. }
            | AndroidObj::ZipInputStream { .. }
            | AndroidObj::Runtime
            | AndroidObj::ActivityThread => sandbox_identity_hash(obj),
            _ => return None,
        };
        Some(Ok(h))
    }
}

/// Accurate staticness lookup for every method in `jdk::MEMBERS`.
fn jdk_member_is_static(class: &str, name: &str, desc: &str) -> bool {
    match class {
        // Pure static utility classes in jdk::MEMBERS:
        "Landroid/graphics/Color;"
        | "Landroid/graphics/ImageFormat;"
        | "Landroid/graphics/drawable/Drawable;"
        | "Landroid/media/AudioTrack;"
        | "Landroid/telephony/cdma/CdmaCellLocation;"
        | "Landroid/text/AndroidCharacter;"
        | "Landroid/text/TextUtils;"
        | "Landroid/util/Base64;"
        | "Landroid/util/TypedValue;"
        | "Landroid/view/Gravity;"
        | "Landroid/view/KeyEvent;"
        | "Landroid/view/MotionEvent;"
        | "Landroid/view/View$MeasureSpec;"
        | "Landroid/view/View;"
        | "Landroid/widget/ExpandableListView;"
        | "Ljava/lang/Math;"
        | "Ljava/lang/StrictMath;"
        | "Ljava/lang/System;"
        | "Ljava/util/Arrays;"
        | "Ljava/util/Base64;"
        | "Ljava/util/Objects;" => true,
        // Boxed primitive wrappers (both instance unboxing/Object methods and static helpers):
        "Ljava/lang/Boolean;"
        | "Ljava/lang/Byte;"
        | "Ljava/lang/Character;"
        | "Ljava/lang/Short;"
        | "Ljava/lang/Integer;"
        | "Ljava/lang/Long;"
        | "Ljava/lang/Float;"
        | "Ljava/lang/Double;" => !matches!(
            (name, desc),
            (
                "booleanValue"
                    | "byteValue"
                    | "charValue"
                    | "shortValue"
                    | "intValue"
                    | "longValue"
                    | "floatValue"
                    | "doubleValue"
                    | "compareTo"
                    | "equals",
                _,
            ) | ("toString", "()Ljava/lang/String;")
                | ("hashCode", "()I")
                | ("isNaN" | "isInfinite", "()Z")
        ),
        "Ljava/lang/String;" => matches!(name, "valueOf" | "copyValueOf" | "format" | "join"),
        "Ljava/lang/Class;" => name == "forName",
        "Ljava/lang/Thread;" => matches!(name, "currentThread" | "sleep"),
        "Ljava/math/BigInteger;" | "Ljava/math/BigDecimal;" | "Ljava/util/BitSet;" => {
            name == "valueOf"
        }
        "Ljava/nio/ByteBuffer;" => name == "wrap",
        "Ljava/nio/charset/Charset;" => matches!(name, "forName" | "defaultCharset"),
        "Ljava/security/MessageDigest;" => matches!(name, "getInstance" | "isEqual"),
        "Ljavax/crypto/Cipher;"
        | "Ljavax/crypto/Mac;"
        | "Ljavax/crypto/SecretKeyFactory;"
        | "Ljava/security/KeyFactory;" => name == "getInstance",
        _ => false,
    }
}

fn classify_dynamic_payload(path: &str, bytes: &[u8]) -> EvalArtifactKind {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str());
    if bytes.starts_with(b"dex\n") {
        EvalArtifactKind::DynamicDex
    } else if bytes.starts_with(b"PK\x03\x04") {
        EvalArtifactKind::DynamicJar
    } else if ext.is_some_and(|e| e.eq_ignore_ascii_case("dex")) {
        EvalArtifactKind::DynamicDex
    } else if ext.is_some_and(|e| {
        e.eq_ignore_ascii_case("jar")
            || e.eq_ignore_ascii_case("apk")
            || e.eq_ignore_ascii_case("zip")
    }) {
        EvalArtifactKind::DynamicJar
    } else {
        EvalArtifactKind::VfsFile
    }
}

fn decode_bytes_with_charset_name(bytes: &[u8], cs_name: &str) -> Option<String> {
    let upper = cs_name.trim().to_ascii_uppercase();
    match upper.as_str() {
        "UTF-8" | "UTF8" => Some(String::from_utf8_lossy(bytes).into_owned()),
        "ISO-8859-1" | "ISO8859_1" | "LATIN1" | "US-ASCII" | "ASCII" => {
            Some(bytes.iter().map(|&b| char::from(b)).collect())
        }
        "UTF-16BE" => {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| {
                    u16::from_be_bytes([
                        c.first().copied().unwrap_or(0),
                        c.get(1).copied().unwrap_or(0),
                    ])
                })
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        "UTF-16LE" => {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| {
                    u16::from_le_bytes([
                        c.first().copied().unwrap_or(0),
                        c.get(1).copied().unwrap_or(0),
                    ])
                })
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        "UTF-16" => {
            let (le, rest) = if bytes.starts_with(&[0xFF, 0xFE]) {
                (true, bytes.get(2..).unwrap_or(&[]))
            } else if bytes.starts_with(&[0xFE, 0xFF]) {
                (false, bytes.get(2..).unwrap_or(&[]))
            } else {
                (false, bytes)
            };
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| {
                    let b0 = c.first().copied().unwrap_or(0);
                    let b1 = c.get(1).copied().unwrap_or(0);
                    if le {
                        u16::from_le_bytes([b0, b1])
                    } else {
                        u16::from_be_bytes([b0, b1])
                    }
                })
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        _ => None,
    }
}

fn parse_android_prop_i32(raw: &str) -> Option<i32> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i32::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<i32>().ok()
    }
}

fn parse_android_prop_i64(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<i64>().ok()
    }
}

fn parse_android_prop_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "y" | "yes" | "true" | "on" => Some(true),
        "0" | "n" | "no" | "false" | "off" => Some(false),
        _ => None,
    }
}

fn sandbox_builtin_method_sig(
    class: &str,
    name: &str,
    param_prefix: &str,
) -> Option<(String, bool)> {
    let (ret, is_static): (&str, bool) = match (class, name, param_prefix) {
        (
            "Landroid/os/SystemProperties;",
            "get",
            "(Ljava/lang/String;)" | "(Ljava/lang/String;Ljava/lang/String;)",
        )
        | ("Landroid/app/ActivityThread;", "currentPackageName", "()")
        | (
            "Ljava/lang/System;",
            "getProperty",
            "(Ljava/lang/String;)" | "(Ljava/lang/String;Ljava/lang/String;)",
        ) => ("Ljava/lang/String;", true),
        ("Ljava/lang/Math;" | "Ljava/lang/StrictMath;", "random", "()") => ("D", true),
        ("Ljava/lang/System;", "identityHashCode", "(Ljava/lang/Object;)")
        | ("Landroid/os/SystemProperties;", "getInt", "(Ljava/lang/String;I)")
        | ("Landroid/os/Process;", "myPid" | "myUid" | "myTid", "()")
        | ("Landroid/os/Process;", "getGidForName" | "getUidForName", "(Ljava/lang/String;)")
        | ("Landroid/os/UserHandle;", "myUserId", "()")
        | ("Landroid/os/UserHandle;", "getUserId", "(I)") => ("I", true),
        ("Landroid/app/ActivityThread;", "currentActivityThread", "()") => {
            ("Landroid/app/ActivityThread;", true)
        }
        ("Landroid/app/ActivityThread;", "currentApplication", "()") => {
            ("Landroid/app/Application;", true)
        }
        ("Landroid/app/ActivityThread;", "getApplication" | "getInitialApplication", "()") => {
            ("Landroid/app/Application;", false)
        }
        ("Landroid/app/ActivityThread;", "getPackageManager", "()") => {
            ("Landroid/content/pm/IPackageManager;", true)
        }
        ("Landroid/os/SystemProperties;", "getLong", "(Ljava/lang/String;J)")
        | ("Ljava/lang/System;", "currentTimeMillis" | "nanoTime", "()")
        | (
            "Landroid/os/SystemClock;",
            "elapsedRealtime" | "uptimeMillis" | "currentThreadTimeMillis",
            "()",
        ) => ("J", true),
        ("Landroid/os/SystemProperties;", "getBoolean", "(Ljava/lang/String;Z)")
        | ("Landroid/os/Debug;", "isDebuggerConnected" | "waitingForDebugger", "()") => ("Z", true),
        ("Landroid/os/SystemClock;", "sleep", "(J)")
        | ("Ljava/lang/Thread;", "sleep", "(J)" | "(JI)") => ("V", true),
        ("Landroid/os/Looper;", "getMainLooper" | "myLooper", "()") => {
            ("Landroid/os/Looper;", true)
        }
        ("Ljava/lang/ClassLoader;", "getSystemClassLoader", "()") => {
            ("Ljava/lang/ClassLoader;", true)
        }
        (
            "Ljava/lang/ClassLoader;"
            | "Ldalvik/system/BaseDexClassLoader;"
            | "Ldalvik/system/DexClassLoader;"
            | "Ldalvik/system/PathClassLoader;"
            | "Ldalvik/system/InMemoryDexClassLoader;",
            "getParent",
            "()",
        ) => ("Ljava/lang/ClassLoader;", false),
        (
            "Ljava/lang/ClassLoader;"
            | "Ldalvik/system/BaseDexClassLoader;"
            | "Ldalvik/system/DexClassLoader;"
            | "Ldalvik/system/PathClassLoader;"
            | "Ldalvik/system/InMemoryDexClassLoader;",
            "loadClass" | "findClass",
            "(Ljava/lang/String;)" | "(Ljava/lang/String;Z)",
        )
        | (
            "Ljava/lang/ClassLoader;"
            | "Ldalvik/system/BaseDexClassLoader;"
            | "Ldalvik/system/DexClassLoader;"
            | "Ldalvik/system/PathClassLoader;"
            | "Ldalvik/system/InMemoryDexClassLoader;",
            "findLoadedClass",
            "(Ljava/lang/String;)",
        )
        | ("Ldalvik/system/DexFile;", "loadClass", "(Ljava/lang/String;Ljava/lang/ClassLoader;)") => {
            ("Ljava/lang/Class;", false)
        }
        (
            "Ljava/lang/ClassLoader;"
            | "Ldalvik/system/BaseDexClassLoader;"
            | "Ldalvik/system/DexClassLoader;"
            | "Ldalvik/system/PathClassLoader;"
            | "Ldalvik/system/InMemoryDexClassLoader;",
            "getResource",
            "(Ljava/lang/String;)",
        ) => ("Ljava/net/URL;", false),
        ("Ldalvik/system/DexFile;", "loadDex", "(Ljava/lang/String;Ljava/lang/String;I)") => {
            ("Ldalvik/system/DexFile;", true)
        }
        ("Ldalvik/system/DexFile;", "entries", "()") => ("Ljava/util/Enumeration;", false),
        ("Ljava/util/Enumeration;", "nextElement", "()") => ("Ljava/lang/Object;", false),
        ("Ljava/util/Enumeration;", "hasMoreElements", "()")
        | ("Landroid/os/Handler;", "post" | "postAtFrontOfQueue", "(Ljava/lang/Runnable;)")
        | ("Landroid/os/Handler;", "postDelayed" | "postAtTime", "(Ljava/lang/Runnable;J)")
        | (
            "Ljava/io/File;",
            "exists" | "isFile" | "isDirectory" | "mkdir" | "mkdirs" | "delete" | "createNewFile"
            | "canRead" | "canWrite",
            "()",
        ) => ("Z", false),
        ("Ldalvik/system/DexFile;", "close", "()")
        | ("Ljava/lang/Runtime;", "load", "(Ljava/lang/String;Ljava/lang/ClassLoader;)")
        | (
            "Ljava/lang/Runtime;",
            "loadLibrary0",
            "(Ljava/lang/ClassLoader;Ljava/lang/String;)" | "(Ljava/lang/Class;Ljava/lang/String;)",
        )
        | ("Ljava/lang/Runtime;", "load0", "(Ljava/lang/Class;Ljava/lang/String;)")
        | ("Ljava/lang/Thread;", "start" | "run" | "join", "()")
        | ("Ljava/io/ByteArrayOutputStream;", "write", "(I)" | "([B)" | "([BII)") => ("V", false),
        ("Ldalvik/system/DexFile;" | "Ljava/lang/Thread;", "getName", "()")
        | (
            "Ljava/lang/ClassLoader;"
            | "Ldalvik/system/BaseDexClassLoader;"
            | "Ldalvik/system/DexClassLoader;"
            | "Ldalvik/system/PathClassLoader;"
            | "Ldalvik/system/InMemoryDexClassLoader;",
            "findLibrary",
            "(Ljava/lang/String;)",
        )
        | (
            "Ljava/io/File;",
            "getPath" | "getAbsolutePath" | "getCanonicalPath" | "getName" | "getParent"
            | "toString",
            "()",
        ) => ("Ljava/lang/String;", false),
        ("Ljava/io/File;", "length", "()") => ("J", false),
        ("Ljava/io/ByteArrayOutputStream;", "toByteArray", "()") => ("[B", false),
        ("Ljava/io/ByteArrayOutputStream;", "size", "()") => ("I", false),
        _ => {
            return crate::android_packer_sdk::packer_builtin_method_sig(class, name, param_prefix);
        }
    };
    Some((format!("{param_prefix}{ret}"), is_static))
}

// =========================================================================
// Pure-Rust helpers (DEX header parser, JSON, URI, File, Hex, Signature)
// =========================================================================

pub(crate) fn descriptor_to_binary_name(desc: &str) -> Option<String> {
    let body = desc.strip_prefix('L')?.strip_suffix(';')?;
    if body.is_empty() {
        return None;
    }
    Some(body.replace('/', "."))
}

fn read_le_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let slice = bytes.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([
        *slice.first()?,
        *slice.get(1)?,
        *slice.get(2)?,
        *slice.get(3)?,
    ]))
}

/// Pure checked parser for standard DEX 035-041 `string_ids`/`type_ids`/`class_defs`
/// tables yielding sorted Java binary class names (capped at [`MAX_DEX_FILE_ENTRIES`]).
fn parse_dex_class_binary_names(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() < 112 || !bytes.starts_with(b"dex\n") || bytes.get(7) != Some(&0) {
        return None;
    }
    if read_le_u32(bytes, 40)? != 0x1234_5678 {
        return None;
    }
    let string_ids_size = read_le_u32(bytes, 56)? as usize;
    let string_ids_off = read_le_u32(bytes, 60)? as usize;
    let type_ids_size = read_le_u32(bytes, 64)? as usize;
    let type_ids_off = read_le_u32(bytes, 68)? as usize;
    let class_defs_size = read_le_u32(bytes, 96)? as usize;
    let class_defs_off = read_le_u32(bytes, 100)? as usize;

    let count = class_defs_size.min(MAX_DEX_FILE_ENTRIES);
    let mut names = BTreeSet::new();
    for i in 0..count {
        let cd_off = class_defs_off.checked_add(i.checked_mul(32)?)?;
        let class_idx = read_le_u32(bytes, cd_off)? as usize;
        if class_idx >= type_ids_size {
            continue;
        }
        let tid_off = type_ids_off.checked_add(class_idx.checked_mul(4)?)?;
        let desc_idx = read_le_u32(bytes, tid_off)? as usize;
        if desc_idx >= string_ids_size {
            continue;
        }
        let sid_off = string_ids_off.checked_add(desc_idx.checked_mul(4)?)?;
        let mut pos = read_le_u32(bytes, sid_off)? as usize;
        // Skip ULEB128 utf16_size (up to 5 bytes).
        let mut ok = false;
        for _ in 0..5 {
            let b = *bytes.get(pos)?;
            pos += 1;
            if (b & 0x80) == 0 {
                ok = true;
                break;
            }
        }
        if !ok {
            continue;
        }
        let tail = bytes.get(pos..)?;
        let max_scan = tail.len().min(4_096);
        let Some(nul) = tail.get(..max_scan)?.iter().position(|&b| b == 0) else {
            continue;
        };
        let raw = String::from_utf8_lossy(tail.get(..nul)?);
        if let Some(bin) = descriptor_to_binary_name(&raw) {
            names.insert(bin);
        }
    }
    Some(names.into_iter().collect())
}

fn sandbox_framework_superclass(cls: &str) -> Option<&'static str> {
    if let Some(sc) = crate::registry::registry().superclass(cls) {
        return Some(sc);
    }
    match cls {
        "Ldalvik/system/PathClassLoader;"
        | "Ldalvik/system/DexClassLoader;"
        | "Ldalvik/system/InMemoryDexClassLoader;" => Some("Ldalvik/system/BaseDexClassLoader;"),
        "Ldalvik/system/BaseDexClassLoader;" => Some("Ljava/lang/ClassLoader;"),
        "Ljava/lang/ClassLoader;"
        | "Ldalvik/system/DexPathList;"
        | "Ldalvik/system/DexPathList$Element;"
        | "Ldalvik/system/DexPathList$NativeLibraryElement;"
        | "Ldalvik/system/DexFile;"
        | "Landroid/app/ActivityThread;"
        | "Landroid/os/UserHandle;"
        | "Landroid/content/Context;" => Some("Ljava/lang/Object;"),
        "Landroid/app/Application;" | "Landroid/app/Activity;" | "Landroid/app/Service;" => {
            Some("Landroid/content/ContextWrapper;")
        }
        "Landroid/content/ContextWrapper;" => Some("Landroid/content/Context;"),
        "Ljava/util/LinkedHashMap;" => Some("Ljava/util/HashMap;"),
        "Ljava/util/HashMap;" | "Ljava/util/concurrent/ConcurrentHashMap;" => {
            Some("Ljava/util/AbstractMap;")
        }
        "Ljava/util/LinkedHashSet;" => Some("Ljava/util/HashSet;"),
        "Ljava/util/HashSet;" => Some("Ljava/util/AbstractSet;"),
        "Ljava/util/LinkedList;" => Some("Ljava/util/AbstractSequentialList;"),
        "Ljavax/net/ssl/HttpsURLConnection;" => Some("Ljava/net/HttpURLConnection;"),
        "Ljava/net/HttpURLConnection;" => Some("Ljava/net/URLConnection;"),
        "Ljava/net/InetSocketAddress;" => Some("Ljava/net/SocketAddress;"),
        _ => crate::android_packer_sdk::packer_framework_superclass(cls),
    }
}

pub(crate) fn make_app_info(pkg: &str) -> AndroidObj {
    AndroidObj::ApplicationInfo {
        pkg: pkg.to_owned(),
        source_dir: format!("/data/app/{pkg}/base.apk"),
        data_dir: format!("/data/user/0/{pkg}"),
        native_lib_dir: format!("/data/app/{pkg}/lib/arm64"),
    }
}

fn count_json_nodes_iter<'a>(
    roots: impl IntoIterator<Item = &'a JsonValue>,
    base: usize,
    limit: usize,
) -> Option<usize> {
    if base > limit {
        return None;
    }
    let mut count = base;
    let mut stack: Vec<&JsonValue> = Vec::new();
    for root in roots {
        stack.push(root);
        while let Some(v) = stack.pop() {
            count = count.checked_add(1)?;
            if count > limit {
                return None;
            }
            match v {
                JsonValue::Null
                | JsonValue::Bool(_)
                | JsonValue::Number(_)
                | JsonValue::String(_) => {}
                JsonValue::Array(items) => {
                    if items.len() > limit - count {
                        return None;
                    }
                    for item in items {
                        stack.push(item);
                    }
                }
                JsonValue::Object(entries) => {
                    if entries.len() > limit - count {
                        return None;
                    }
                    for (_, val) in entries {
                        stack.push(val);
                    }
                }
                JsonValue::Scalars(s) => {
                    count = count.checked_add(s.items().len())?;
                    if count > limit {
                        return None;
                    }
                }
            }
        }
    }
    Some(count)
}

fn count_json_nodes(v: &JsonValue, limit: usize) -> Option<usize> {
    count_json_nodes_iter(std::iter::once(v), 0, limit)
}

fn json_object_to_value(map: &BTreeMap<String, JsonValue>) -> JsonValue {
    JsonValue::Object(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

fn format_json_f64(d: f64) -> String {
    if d == 0.0 {
        return "0".to_owned();
    }
    d.to_string()
}

fn json_coerce_string(jv: &JsonValue) -> Option<String> {
    match jv {
        JsonValue::String(u) => Some(String::from_utf16_lossy(u)),
        JsonValue::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
        JsonValue::Number(n) => Some(n.clone()),
        JsonValue::Null => None,
        JsonValue::Array(_) | JsonValue::Object(_) | JsonValue::Scalars(_) => Some(jv.to_json()),
    }
}

fn json_coerce_i32(jv: &JsonValue) -> Option<i32> {
    match jv {
        JsonValue::Number(n) => n
            .parse::<i32>()
            .ok()
            .or_else(|| n.parse::<i64>().ok().map(|v| v as i32))
            .or_else(|| n.parse::<f64>().ok().map(|v| v as i32)),
        JsonValue::String(u) => {
            let s = String::from_utf16_lossy(u);
            s.parse::<i32>()
                .ok()
                .or_else(|| s.parse::<f64>().ok().map(|v| v as i32))
        }
        _ => None,
    }
}

fn json_coerce_i64(jv: &JsonValue) -> Option<i64> {
    match jv {
        JsonValue::Number(n) => n
            .parse::<i64>()
            .ok()
            .or_else(|| n.parse::<f64>().ok().map(|v| v as i64)),
        JsonValue::String(u) => {
            let s = String::from_utf16_lossy(u);
            s.parse::<i64>()
                .ok()
                .or_else(|| s.parse::<f64>().ok().map(|v| v as i64))
        }
        _ => None,
    }
}

fn json_coerce_f64(jv: &JsonValue) -> Option<f64> {
    match jv {
        JsonValue::Number(n) => n.parse::<f64>().ok(),
        JsonValue::String(u) => String::from_utf16_lossy(u).parse::<f64>().ok(),
        _ => None,
    }
}

fn json_coerce_bool(jv: &JsonValue) -> Option<bool> {
    match jv {
        JsonValue::Bool(b) => Some(*b),
        JsonValue::String(u) => {
            let s = String::from_utf16_lossy(u);
            if s.eq_ignore_ascii_case("true") {
                Some(true)
            } else if s.eq_ignore_ascii_case("false") {
                Some(false)
            } else {
                None
            }
        }
        _ => None,
    }
}

const fn hex_digit(n: u8, upper: bool) -> char {
    match n & 0x0F {
        d @ 0..=9 => (b'0' + d) as char,
        d => ((if upper { b'A' } else { b'a' }) + (d - 10)) as char,
    }
}

fn bytes_to_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        out.push(hex_digit(b >> 4, false));
        out.push(hex_digit(b & 0x0F, false));
    }
    out
}

fn decode_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let raw = hex.as_bytes();
    if raw.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks_exact(2) {
        let hi = hex_nibble(*pair.first()?)?;
        let lo = hex_nibble(*pair.get(1)?)?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Exact `java.util.Arrays.hashCode(byte[])` used by `android.content.pm.Signature.hashCode()`.
fn java_bytes_hash_code(bytes: &[u8]) -> i32 {
    let mut h: i32 = 1;
    for &b in bytes {
        h = h.wrapping_mul(31).wrapping_add(i32::from(b as i8));
    }
    h
}

struct ParsedUri<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    host: Option<&'a str>,
    port: i32,
    path: Option<&'a str>,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

impl<'a> ParsedUri<'a> {
    fn parse(raw: &'a str) -> Self {
        let (before_frag, fragment) = match raw.split_once('#') {
            Some((a, f)) => (a, Some(f)),
            None => (raw, None),
        };
        let (before_query, query) = match before_frag.split_once('?') {
            Some((a, q)) => (a, Some(q)),
            None => (before_frag, None),
        };
        let (scheme, rest) = match before_query.split_once(':') {
            Some((s, r))
                if !s.is_empty()
                    && !s.contains('/')
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) =>
            {
                (Some(s), r)
            }
            _ => (None, before_query),
        };
        let (authority, path) = if let Some(after_slashes) = rest.strip_prefix("//") {
            match after_slashes.find('/') {
                Some(idx) => (after_slashes.get(..idx), after_slashes.get(idx..)),
                None => (Some(after_slashes), Some("")),
            }
        } else {
            (None, if rest.is_empty() { None } else { Some(rest) })
        };
        let (host, port) = match authority {
            Some(auth) => parse_host_port(auth),
            None => (None, -1),
        };
        Self {
            scheme,
            authority,
            host,
            port,
            path,
            query,
            fragment,
        }
    }
}

fn resolve_relative_url(base: Option<&str>, spec: &str) -> String {
    if ParsedUri::parse(spec).scheme.is_some() {
        return spec.to_owned();
    }
    let Some(base_raw) = base else {
        return spec.to_owned();
    };
    let base_parsed = ParsedUri::parse(base_raw);
    let Some(scheme) = base_parsed.scheme else {
        return spec.to_owned();
    };
    let authority = base_parsed.authority.unwrap_or("");
    if spec.starts_with("//") {
        return format!("{scheme}:{spec}");
    }
    if spec.starts_with('/') {
        return format!("{scheme}://{authority}{spec}");
    }
    let base_path = base_parsed.path.unwrap_or("/");
    let dir = match base_path.rfind('/') {
        Some(idx) => base_path.get(..=idx).unwrap_or("/"),
        None => "/",
    };
    format!("{scheme}://{authority}{dir}{spec}")
}

fn parse_host_port(auth: &str) -> (Option<&str>, i32) {
    let hostport = auth.rsplit_once('@').map_or(auth, |(_, hp)| hp);
    if hostport.is_empty() {
        return (None, -1);
    }
    if let Some(after_open) = hostport.strip_prefix('[') {
        if let Some((v6, tail)) = after_open.split_once(']') {
            let port = tail
                .strip_prefix(':')
                .and_then(|p| p.parse::<i32>().ok())
                .unwrap_or(-1);
            return (Some(v6), port);
        }
    }
    if let Some((h, p)) = hostport.rsplit_once(':') {
        if let Ok(port_num) = p.parse::<i32>() {
            return (Some(h), port_num);
        }
    }
    (Some(hostport), -1)
}

fn uri_percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            if let (Some(&h), Some(&l)) = (bytes.get(i + 1), bytes.get(i + 2)) {
                if let (Some(hi), Some(lo)) = (hex_nibble(h), hex_nibble(l)) {
                    out.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn uri_percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'_' | b'-' | b'!' | b'.' | b'~' | b'\'' | b'(' | b')' | b'*'
            )
        {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(hex_digit(b >> 4, true));
            out.push(hex_digit(b & 0x0F, true));
        }
    }
    out
}

fn normalize_file_path(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(raw.len());
    let mut prev_slash = false;
    for ch in raw.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
                prev_slash = true;
            }
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

fn join_file_path(parent: &str, child: &str) -> String {
    let p = normalize_file_path(parent);
    let c = child.trim_start_matches('/');
    if p.is_empty() {
        normalize_file_path(child)
    } else if c.is_empty() {
        p
    } else if p == "/" {
        normalize_file_path(&format!("/{c}"))
    } else {
        normalize_file_path(&format!("{p}/{c}"))
    }
}

fn file_name(path: &str) -> &str {
    if path == "/" {
        return "";
    }
    path.rsplit_once('/').map_or(path, |(_, tail)| tail)
}

fn file_parent(path: &str) -> Option<&str> {
    if path.is_empty() || path == "/" {
        return None;
    }
    let idx = path.rfind('/')?;
    if idx == 0 { Some("/") } else { path.get(..idx) }
}

/// Deterministic sandbox `System.identityHashCode` for heap object `id`: a non-negative,
/// non-zero 31-bit value (ART's identity hashes are positive 28-bit lock-word values; only the
/// determinism and range matter to callers). Sandbox mode only, never `EvalMode::PureFold`.
#[must_use]
pub(crate) fn sandbox_identity_hash(id: ObjId) -> i32 {
    let mixed = (u64::from(id.0) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let h = ((mixed >> 33) as u32) & 0x0FFF_FFFF;
    (h | 1) as i32
}

/// Deterministic sandbox identity hash of the canonical `Class` object for descriptor `desc`.
#[must_use]
pub(crate) fn sandbox_class_identity_hash(desc: &str) -> i32 {
    let units: Vec<u16> = desc.encode_utf16().collect();
    (java_hash(&units) & 0x0FFF_FFFF) | 1
}
