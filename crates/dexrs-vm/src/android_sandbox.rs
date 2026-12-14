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
    ByteArrayOutputStream {
        buf: Vec<u8>,
    },
    ZipFile {
        name: String,
        source: ZipSource,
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
    /// Wave 16 packer SDK runtime graph and deterministic PRNG state.
    pub packer: crate::android_packer_sdk::PackerSdkState,
}

/// Whether `desc` is an Android/IO class whose `new-instance` is permitted in `EvalMode::Sandbox`.
#[must_use]
pub(crate) fn is_constructible_android_class(desc: &str) -> bool {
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
            | "Ljava/util/HashSet;"
            | "Ljava/util/LinkedHashSet;"
            | "Ljava/io/FileOutputStream;"
            | "Ljava/io/FileInputStream;"
            | "Ljava/io/BufferedInputStream;"
            | "Ljava/io/BufferedOutputStream;"
            | "Ljava/io/ByteArrayOutputStream;"
            | "Ljava/util/zip/ZipFile;"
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
        "Ljava/util/zip/ZipFile;" => {
            matches!(sup, "Ljava/io/Closeable;" | "Ljava/lang/AutoCloseable;")
        }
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
        let Some(aobj) = self.android_obj(obj).cloned() else {
            return Ok(None);
        };
        match aobj {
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

        // 2. Static Android framework methods
        if kind == InvokeKind::Static {
            return self.try_android_static_call(class, name, desc, args);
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
            return Some(
                self.charge(1)
                    .and_then(|()| self.current_app_class_loader().map(Some)),
            );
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
            match class {
                "Lorg/json/JSONObject;" => return Some(self.handle_json_object_init(desc, args)),
                "Lorg/json/JSONArray;" => return Some(self.handle_json_array_init(desc, args)),
                "Landroid/os/Bundle;" => return Some(self.handle_bundle_init(desc, args)),
                "Landroid/content/Intent;" => return Some(self.handle_intent_init(desc, args)),
                "Ljava/io/File;" => return Some(self.handle_file_init(desc, args)),
                "Ljava/util/ArrayList;" => return Some(self.handle_array_list_init(desc, args)),
                "Ljava/util/LinkedList;" => return Some(self.handle_linked_list_init(desc, args)),
                "Ljava/util/HashMap;" | "Ljava/util/LinkedHashMap;" => {
                    return Some(self.handle_hash_map_init(class, desc, args));
                }
                "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" => {
                    return Some(self.handle_hash_set_init(class, desc, args));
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
                "Ljava/io/BufferedInputStream;" => {
                    return Some(self.handle_buffered_input_stream_init(desc, args));
                }
                "Ljava/io/BufferedOutputStream;" => {
                    return Some(self.handle_buffered_output_stream_init(desc, args));
                }
                "Ljava/io/ByteArrayOutputStream;" if !self.has_sandbox_session() => {
                    return Some(self.handle_byte_array_output_stream_init(desc, args));
                }
                "Ljava/util/zip/ZipFile;" => return Some(self.handle_zip_file_init(desc, args)),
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
            _ => return None,
        };
        Some(Ok(h))
    }

    fn handle_load_library(
        &mut self,
        class: &str,
        method_name: &str,
        desc: &str,
        is_path: bool,
        lib_arg: Option<EvalValue>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(arg) = lib_arg else {
            return refuse(Reason::Unmodelled, "loadLibrary missing argument");
        };
        let lib_name = self.read_str_req(&arg, "loadLibrary(null)")?;
        if self.in_jni_bridge {
            return refuse(Reason::Unmodelled, "nested native library load re-entry");
        }
        let Some(bridge) = self.jni_bridge.take() else {
            self.record_missing_env(
                MissingEnvKind::NativeMethod,
                class,
                method_name,
                desc,
                format!("native library `{lib_name}` load requires a JniBridgeHost"),
            );
            return refuse(Reason::Unmodelled, "native library load without JNI bridge");
        };
        self.in_jni_bridge = true;
        let res = bridge.load_library(&lib_name, is_path, self);
        self.in_jni_bridge = false;
        self.jni_bridge = Some(bridge);
        res?;
        self.pending_exception = None;
        if let Some(sb) = &mut self.sandbox {
            sb.android.loaded_libs.insert(lib_name);
        }
        Ok(None)
    }

    fn try_android_static_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (class, name, desc) {
            (
                "Landroid/provider/Settings$Secure;",
                "getString",
                "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let key_val = args.get(1)?.clone();
                let key = match self.read_str_opt(&key_val) {
                    Ok(Some(k)) => k,
                    Ok(None) => return None,
                    Err(e) => return Some(Err(e)),
                };
                if key == "android_id" {
                    let aid = self.policy.sandbox.device.android_id();
                    return Some(self.charge(1).and_then(|()| self.alloc_str(aid).map(Some)));
                }
                None
            }
            ("Landroid/os/Build;", "getSerial", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("unknown").map(Some)),
            ),
            ("Landroid/os/Build;", "getRadioVersion", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("1.0").map(Some)),
            ),
            ("Landroid/net/Uri;", "parse", "(Ljava/lang/String;)Landroid/net/Uri;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let raw = self.read_str_req(&arg, "Uri.parse(null)")?;
                    self.alloc_android_obj("Landroid/net/Uri;", AndroidObj::Uri(raw))
                        .map(Some)
                })())
            }
            ("Landroid/net/Uri;", "encode", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(raw) = self.read_str_opt(&arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let encoded = uri_percent_encode(&raw);
                    self.alloc_str(&encoded).map(Some)
                })())
            }
            ("Landroid/net/Uri;", "decode", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(raw) = self.read_str_opt(&arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let decoded = uri_percent_decode(&raw);
                    self.alloc_str(&decoded).map(Some)
                })())
            }
            // Malware environment essentials: Debug, Process, SystemProperties, virtual clock,
            // Thread.sleep, Looper, ClassLoader.getSystemClassLoader, DexFile.loadDex, Class.forName/3.
            ("Landroid/os/Debug;", "isDebuggerConnected" | "waitingForDebugger", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            ("Landroid/os/Process;", "myPid" | "myTid", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(10_001))))
            }
            ("Landroid/os/Process;", "myUid", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(10_123))))
            }
            ("Landroid/os/UserHandle;", "myUserId", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(0))))
            }
            ("Landroid/os/UserHandle;", "getUserId", "(I)I") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    match arg {
                        EvalValue::I32(uid) => {
                            let user_id = if uid >= 0 { uid / 100_000 } else { 0 };
                            Ok(Some(EvalValue::I32(user_id)))
                        }
                        EvalValue::Opaque(_) => {
                            refuse(Reason::Opaque, "UserHandle.getUserId opaque uid")
                        }
                        _ => refuse(Reason::Unmodelled, "UserHandle.getUserId argument"),
                    }
                })())
            }
            (
                "Landroid/app/ActivityThread;",
                "currentActivityThread",
                "()Landroid/app/ActivityThread;",
            ) => Some((|| {
                self.charge(1)?;
                let g = self.ensure_runtime_graph()?;
                Ok(Some(EvalValue::Ref(g.activity_thread)))
            })()),
            ("Landroid/app/ActivityThread;", "currentPackageName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            (
                "Landroid/app/ActivityThread;",
                "currentApplication" | "getInitialApplication",
                "()Landroid/app/Application;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_initial_application().map(Some)
            })()),
            (
                "Landroid/app/ActivityThread;",
                "getPackageManager",
                "()Landroid/content/pm/IPackageManager;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_ipackage_manager().map(Some)
            })()),
            ("Landroid/os/SystemProperties;", "get", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.get(null)")?;
                    let val = self.lookup_system_property(&key).unwrap_or_default();
                    self.alloc_str(&val).map(Some)
                })())
            }
            (
                "Landroid/os/SystemProperties;",
                "get",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.get(null)")?;
                    match self.lookup_system_property(&key) {
                        Some(v) if !v.is_empty() => self.alloc_str(&v).map(Some),
                        _ => Ok(Some(def_arg)),
                    }
                })())
            }
            ("Landroid/os/SystemProperties;", "getInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.getInt(null)")?;
                    if let Some(parsed) = self
                        .lookup_system_property(&key)
                        .and_then(|s| parse_android_prop_i32(&s))
                    {
                        return Ok(Some(EvalValue::I32(parsed)));
                    }
                    match def_arg {
                        EvalValue::I32(d) => Ok(Some(EvalValue::I32(d))),
                        EvalValue::Opaque(_) => Ok(Some(def_arg)),
                        _ => refuse(Reason::Unmodelled, "SystemProperties.getInt default"),
                    }
                })())
            }
            ("Landroid/os/SystemProperties;", "getLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.getLong(null)")?;
                    if let Some(parsed) = self
                        .lookup_system_property(&key)
                        .and_then(|s| parse_android_prop_i64(&s))
                    {
                        return Ok(Some(EvalValue::I64(parsed)));
                    }
                    match def_arg {
                        EvalValue::I64(d) => Ok(Some(EvalValue::I64(d))),
                        EvalValue::Opaque(_) => Ok(Some(def_arg)),
                        _ => refuse(Reason::Unmodelled, "SystemProperties.getLong default"),
                    }
                })())
            }
            ("Landroid/os/SystemProperties;", "getBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.getBoolean(null)")?;
                    if let Some(parsed) = self
                        .lookup_system_property(&key)
                        .and_then(|s| parse_android_prop_bool(&s))
                    {
                        return Ok(Some(EvalValue::boolean(parsed)));
                    }
                    match def_arg {
                        EvalValue::I32(x) => Ok(Some(EvalValue::boolean(x != 0))),
                        EvalValue::Opaque(_) => Ok(Some(def_arg)),
                        _ => refuse(Reason::Unmodelled, "SystemProperties.getBoolean default"),
                    }
                })())
            }
            ("Ljava/lang/System;", "currentTimeMillis", "()J") => Some((|| {
                self.charge(1)?;
                let ms = self.sandbox.as_mut().map_or(
                    crate::sandbox::INITIAL_VIRTUAL_CLOCK_MS,
                    crate::sandbox::SandboxState::next_wall_ms,
                );
                Ok(Some(EvalValue::I64(ms)))
            })()),
            ("Ljava/lang/System;", "nanoTime", "()J") => Some((|| {
                self.charge(1)?;
                let ns = self.sandbox.as_mut().map_or(
                    crate::sandbox::INITIAL_VIRTUAL_CLOCK_MS.saturating_mul(1_000_000),
                    crate::sandbox::SandboxState::next_nano_time,
                );
                Ok(Some(EvalValue::I64(ns)))
            })()),
            (
                "Landroid/os/SystemClock;",
                "elapsedRealtime" | "uptimeMillis" | "currentThreadTimeMillis",
                "()J",
            ) => Some((|| {
                self.charge(1)?;
                let ms = self.sandbox.as_mut().map_or(
                    crate::sandbox::INITIAL_VIRTUAL_UPTIME_MS,
                    crate::sandbox::SandboxState::next_uptime_ms,
                );
                Ok(Some(EvalValue::I64(ms)))
            })()),
            ("Landroid/os/SystemClock;", "sleep", "(J)V") => {
                let ms = args.first()?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(ms);
                    }
                    Ok(None)
                })())
            }
            ("Ljava/lang/Thread;", "sleep", "(J)V") => {
                let ms = args.first()?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    if ms < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("timeout value is negative"),
                            "Thread.sleep negative",
                        );
                    }
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(ms);
                    }
                    Ok(None)
                })())
            }
            ("Ljava/lang/Thread;", "sleep", "(JI)V") => {
                let ms = args.first()?.as_i64()?;
                let ns = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if ms < 0 || !(0..=999_999).contains(&ns) {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("invalid sleep timeout"),
                            "Thread.sleep invalid",
                        );
                    }
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(ms.saturating_add(i64::from(ns > 0)));
                    }
                    Ok(None)
                })())
            }
            ("Landroid/os/Looper;", "getMainLooper" | "myLooper", "()Landroid/os/Looper;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Landroid/os/Looper;", AndroidObj::Looper)
                        .map(Some)
                }))
            }
            ("Landroid/os/Looper;", "prepare" | "loop", "()V") => {
                Some(self.charge(1).map(|()| None))
            }
            ("Ljava/lang/ClassLoader;", "getSystemClassLoader", "()Ljava/lang/ClassLoader;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ldalvik/system/PathClassLoader;",
                        AndroidObj::ClassLoader {
                            captured_dex: false,
                        },
                    )
                    .map(Some)
                }))
            }
            ("Ljava/nio/file/Files;", "readAllBytes", "(Ljava/nio/file/Path;)[B") => {
                let path_arg = args.first()?.clone();
                Some(self.handle_files_read_all_bytes(&path_arg))
            }
            (
                "Ljava/nio/file/Files;",
                "exists",
                "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z",
            ) => {
                let path_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(p) = self.read_nio_path_arg(&path_arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("Files.exists(null)"),
                            "Files.exists(null)",
                        );
                    };
                    let ok = self.is_virtual_apk_path(&p)
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&p));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            (
                "Ljava/nio/file/Paths;",
                "get",
                "(Ljava/lang/String;[Ljava/lang/String;)Ljava/nio/file/Path;",
            ) => {
                let first_arg = args.first()?.clone();
                let more_arg = args.get(1).cloned();
                Some((|| {
                    self.charge(1)?;
                    let Some(mut p) = self.read_str_opt(&first_arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("Paths.get(null)"),
                            "Paths.get(null)",
                        );
                    };
                    if let Some(EvalValue::Ref(mid)) = more_arg {
                        let extra: Vec<EvalValue> = match self.heap.get(mid) {
                            Some(Obj::Array(arr)) => match &arr.data {
                                ArrData::L(items) => items.clone(),
                                _ => Vec::new(),
                            },
                            _ => Vec::new(),
                        };
                        for item in extra {
                            if let Some(seg) = self.read_str_opt(&item)? {
                                if !seg.is_empty() {
                                    if !p.ends_with('/') {
                                        p.push('/');
                                    }
                                    p.push_str(&seg);
                                }
                            }
                        }
                    }
                    self.alloc_android_obj("Ljava/nio/file/Path;", AndroidObj::Path(p))
                        .map(Some)
                })())
            }
            ("Ljava/util/Arrays;", "sort", "([Ljava/lang/Object;)V") => {
                let arr_arg = args.first()?.clone();
                self.try_sandbox_arrays_sort_objects(&arr_arg)
            }
            ("Ljava/util/Arrays;", "asList", "([Ljava/lang/Object;)Ljava/util/List;") => {
                let arr_arg = args.first()?.clone();
                Some(self.handle_arrays_as_list(&arr_arg))
            }
            ("Ljava/util/Collections;", _, _) => self.try_collections_static_call(name, desc, args),
            ("Ljava/net/InetAddress;", _, _) => self.try_inet_address_static_call(name, desc, args),
            ("Ljava/lang/Runtime;", "getRuntime", "()Ljava/lang/Runtime;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/lang/Runtime;", AndroidObj::Runtime)
                        .map(Some)
                }))
            }
            (
                "Ldalvik/system/DexFile;",
                "loadDex",
                "(Ljava/lang/String;Ljava/lang/String;I)Ldalvik/system/DexFile;",
            ) => Some(self.handle_dex_file_load_dex(args)),
            (
                "Ljava/lang/Class;",
                "forName",
                "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;",
            ) => {
                let name_arg = args.first()?.clone();
                let init_arg = args.get(1)?.clone();
                let loader_arg = args.get(2).cloned();
                Some(self.handle_class_for_name_3(&name_arg, &init_arg, loader_arg.as_ref()))
            }
            _ => self.try_packer_static_call(class, name, desc, args),
        }
    }

    fn handle_android_exception_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(EvalValue::Ref(id)) = args.first() else {
            return refuse(Reason::Unmodelled, "exception init receiver");
        };
        let message = match desc {
            "()V" => None,
            "(Ljava/lang/String;)V" => args
                .get(1)
                .map(|v| self.read_str_opt(v))
                .transpose()?
                .flatten()
                .map(String::into_boxed_str),
            _ => return refuse(Reason::Unmodelled, "android exception constructor"),
        };
        let stack = self.capture_stack();
        if let Some(slot) = self.heap.get_mut(*id) {
            *slot = Obj::Exception {
                class: Box::from(class),
                message,
                message_known: true,
                cause: None,
                stack,
            };
            Ok(None)
        } else {
            refuse(Reason::Unmodelled, "dangling exception receiver")
        }
    }

    fn try_context_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = args.first()?.clone();
        match (name, desc) {
            ("<init>", "()V" | "(Landroid/content/Context;)V") | ("onCreate", "()V") => {
                Some(self.charge(1).map(|()| None))
            }
            ("attachBaseContext", "(Landroid/content/Context;)V") => {
                let base = args.get(1).cloned();
                Some((|| {
                    self.charge(1)?;
                    if let (EvalValue::Ref(id), Some(b)) = (&recv, base) {
                        let stored = if b.is_null() { EvalValue::Null } else { b };
                        self.put_packer_obj_field(*id, "mBase", stored)?;
                    }
                    Ok(None)
                })())
            }
            ("getPackageName", "()Ljava/lang/String;") => {
                let has_apk_ctx = self.sandbox.as_ref().is_some_and(|s| s.apk_ctx.is_some());
                let pkg = self
                    .sandbox
                    .as_ref()
                    .and_then(|s| s.apk_ctx)
                    .and_then(|c| c.package_name())
                    .map(str::to_owned);
                Some((|| {
                    self.charge(1)?;
                    if let Some(p) = pkg {
                        self.alloc_str(&p).map(Some)
                    } else if has_apk_ctx {
                        self.record_missing_env(
                            MissingEnvKind::Method,
                            class,
                            name,
                            desc,
                            "APK context has no package_name",
                        );
                        refuse(Reason::Unmodelled, "APK context has no package_name")
                    } else {
                        self.alloc_str("com.example.app").map(Some)
                    }
                })())
            }
            ("getApplicationContext", "()Landroid/content/Context;") => {
                Some(self.charge(1).map(|()| Some(recv)))
            }
            ("getBaseContext", "()Landroid/content/Context;") => Some((|| {
                self.charge(1)?;
                if let EvalValue::Ref(id) = recv {
                    if let Some(base) = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.packer.obj_fields.get(&(id, "mBase".to_owned())))
                        .cloned()
                    {
                        return Ok(Some(base));
                    }
                }
                Ok(Some(recv))
            })()),
            ("getPackageManager", "()Landroid/content/pm/PackageManager;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/pm/PackageManager;",
                        AndroidObj::PackageManager,
                    )
                    .map(Some)
                }))
            }
            ("getResources", "()Landroid/content/res/Resources;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Landroid/content/res/Resources;", AndroidObj::Resources)
                        .map(Some)
                }))
            }
            ("getAssets", "()Landroid/content/res/AssetManager;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/res/AssetManager;",
                        AndroidObj::AssetManager,
                    )
                    .map(Some)
                }))
            }
            ("getContentResolver", "()Landroid/content/ContentResolver;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/ContentResolver;",
                        AndroidObj::ContentResolver,
                    )
                    .map(Some)
                }))
            }
            ("getFilesDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}/files", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getFileStreamPath", "(Ljava/lang/String;)Ljava/io/File;") => {
                let name_arg = args.get(1)?.clone();
                let base = format!("/data/user/0/{}/files", self.effective_package_name());
                Some((|| {
                    self.charge(1)?;
                    let Some(sub) = self.read_str_opt(&name_arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("getFileStreamPath(null)"),
                            "getFileStreamPath(null)",
                        );
                    };
                    let path = format!("{base}/{sub}");
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                })())
            }
            ("getCacheDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}/cache", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getCodeCacheDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}/code_cache", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getClassLoader", "()Ljava/lang/ClassLoader;") => Some((|| {
                self.charge(1)?;
                self.current_app_class_loader().map(Some)
            })()),
            ("getDataDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getDir", "(Ljava/lang/String;I)Ljava/io/File;") => {
                let dir_arg = args.get(1)?.clone();
                let pkg = self.effective_package_name();
                Some((|| {
                    self.charge(1)?;
                    let dir_name = self.read_str_req(&dir_arg, "Context.getDir(null)")?;
                    let path = format!("/data/user/0/{pkg}/app_{dir_name}");
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                })())
            }
            ("getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;") => {
                let info = make_app_info(&self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
                        .map(Some)
                }))
            }
            ("getPackageCodePath" | "getPackageResourcePath", "()Ljava/lang/String;") => {
                let path = format!("/data/app/{}/base.apk", self.effective_package_name());
                Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str(&path).map(Some)),
                )
            }
            (
                "getSharedPreferences",
                "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
            ) => {
                let name_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let pref_name = self.read_str_opt(&name_arg)?.unwrap_or_default();
                    self.alloc_android_obj(
                        "Landroid/content/SharedPreferences;",
                        AndroidObj::SharedPrefs(pref_name),
                    )
                    .map(Some)
                })())
            }
            ("getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let svc_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let svc = self.read_str_req(&svc_arg, "Context.getSystemService(null)")?;
                    if svc == "package" {
                        return self
                            .alloc_android_obj(
                                "Landroid/content/pm/PackageManager;",
                                AndroidObj::PackageManager,
                            )
                            .map(Some);
                    }
                    let cls = system_service_class(&svc);
                    self.alloc_android_obj(cls, AndroidObj::SystemService)
                        .map(Some)
                })())
            }
            ("getString", "(I)Ljava/lang/String;") => Some(self.handle_get_string_res(args)),
            _ => self.try_packer_context_call(name, desc, args),
        }
    }

    fn handle_get_string_res(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let res_id = match args.get(1) {
            Some(EvalValue::I32(id)) => *id as u32,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "opaque resource id"),
            _ => return refuse(Reason::Unmodelled, "getString argument"),
        };
        let resolved = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|ctx| ctx.string_resource(res_id));
        match resolved {
            Some(s) => self.alloc_str(&s).map(Some),
            None => self.throw_runtime(
                "Landroid/content/res/Resources$NotFoundException;",
                Some(&format!("String resource ID #0x{res_id:08x}")),
                "Resources.getString not found",
            ),
        }
    }

    fn handle_open_raw_resource(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let res_id = match args.get(1) {
            Some(EvalValue::I32(id)) => *id as u32,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "opaque raw resource id"),
            _ => return refuse(Reason::Unmodelled, "openRawResource argument"),
        };
        match self.read_raw_resource_bounded(res_id)? {
            Some(bytes) => self.wrap_sandbox_input_stream(bytes).map(Some),
            None => self.throw_runtime(
                "Landroid/content/res/Resources$NotFoundException;",
                Some(&format!("Raw resource ID #0x{res_id:08x}")),
                "Resources.openRawResource not found",
            ),
        }
    }

    fn try_android_obj_method(
        &mut self,
        recv_id: ObjId,
        aobj: &AndroidObj,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        // Common Object methods across AndroidObj variants
        match (name, desc) {
            ("getClass", "()Ljava/lang/Class;") => {
                if let Some(obj) = self.heap.get(recv_id) {
                    let cls = obj.class();
                    return Some(self.charge(1).map(|()| Some(EvalValue::Class(cls))));
                }
            }
            ("toString", "()Ljava/lang/String;") => {
                if let Some(res) = self.try_android_object_to_string(recv_id) {
                    return Some(res.and_then(|units| self.heap.string(units).map(Some)));
                }
            }
            ("equals", "(Ljava/lang/Object;)Z") => {
                if let Some(other) = args.get(1) {
                    if let Some(res) = self.try_android_object_equals(recv_id, other) {
                        return Some(
                            self.charge(1)
                                .and_then(|()| res.map(|b| Some(EvalValue::boolean(b)))),
                        );
                    }
                }
            }
            ("hashCode", "()I") => {
                if let Some(res) = self.try_android_object_hash_code(recv_id) {
                    return Some(
                        self.charge(1)
                            .and_then(|()| res.map(|h| Some(EvalValue::I32(h)))),
                    );
                }
            }
            _ => {}
        }

        match aobj {
            AndroidObj::PackageManager => self.try_package_manager_call(name, desc, args),
            AndroidObj::PackageInfo { ver_code, .. } => {
                if name == "getLongVersionCode" && desc == "()J" {
                    let vc = *ver_code;
                    Some(self.charge(1).map(|()| Some(EvalValue::I64(vc))))
                } else {
                    None
                }
            }
            AndroidObj::Signature(bytes) => self.try_signature_call(bytes, name, desc),
            AndroidObj::SharedPrefs(pref_name) => {
                self.try_shared_prefs_call(pref_name, name, desc, args)
            }
            AndroidObj::SharedPrefsEditor { .. } => {
                self.try_shared_prefs_editor_call(recv_id, name, desc, args)
            }
            AndroidObj::JsonObject(_) => self.try_json_object_call(recv_id, name, desc, args),
            AndroidObj::JsonArray(_) => self.try_json_array_call(recv_id, name, desc, args),
            AndroidObj::Bundle(_) => self.try_bundle_call(recv_id, name, desc, args),
            AndroidObj::Intent { .. } => self.try_intent_call(recv_id, name, desc, args),
            AndroidObj::Uri(raw) => self.try_uri_call(raw, name, desc, args),
            AndroidObj::File(path) => self.try_file_call(path, name, desc),
            AndroidObj::Path(path) => self.try_nio_path_call(path, name, desc),
            AndroidObj::ArrayList(_) => self.try_array_list_call(recv_id, name, desc, args),
            AndroidObj::ListIter { .. } => self.try_list_iter_call(recv_id, name, desc),
            AndroidObj::HashMap { .. } => self
                .try_hash_map_call(recv_id, name, desc, args)
                .or_else(|| self.try_array_map_extra_call(recv_id, name, desc, args)),
            AndroidObj::HashSet { .. } => self.try_hash_set_call(recv_id, name, desc, args),
            AndroidObj::MapEntry { .. } => self.try_map_entry_call(recv_id, name, desc, args),
            AndroidObj::CollectionIter { .. } => self.try_collection_iter_call(recv_id, name, desc),
            AndroidObj::Url(raw) => self.try_url_call(raw, name, desc),
            AndroidObj::HttpConn { .. } => self.try_http_conn_call(recv_id, name, desc, args),
            AndroidObj::HttpReqStream { .. } => {
                self.try_http_req_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::InetAddr { host, ip } => self.try_inet_addr_call(host, ip, name, desc),
            AndroidObj::InetSocketAddr { host, port } => {
                self.try_inet_socket_addr_call(host, *port, name, desc)
            }
            AndroidObj::Socket { .. } => self.try_socket_call(recv_id, name, desc, args),
            AndroidObj::SocketOutStream { .. } => {
                self.try_socket_out_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::Runtime => self.try_runtime_call(name, desc, args),
            AndroidObj::ProcessBuilder { .. } => {
                self.try_process_builder_call(recv_id, name, desc, args)
            }
            AndroidObj::Process { .. } => self.try_process_call(recv_id, name, desc, args),
            AndroidObj::SinkOutputStream { .. } => {
                self.try_sink_output_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::FileOutputStream { .. } => {
                self.try_file_output_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::FileInputStream { .. } => {
                self.try_file_input_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::ByteArrayOutputStream { .. } => {
                self.try_byte_array_output_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::ZipFile { .. } => self.try_zip_file_call(recv_id, name, desc, args),
            AndroidObj::ZipEntry {
                name: ename,
                size,
                is_dir,
            } => self.try_zip_entry_call(ename, *size, *is_dir, name, desc),
            AndroidObj::ClassLoader { captured_dex, .. } => {
                self.try_classloader_call(recv_id, *captured_dex, name, desc, args)
            }
            AndroidObj::DexFile { .. } => self.try_dex_file_call(recv_id, name, desc, args),
            AndroidObj::StringEnumeration { .. } => {
                self.try_string_enumeration_call(recv_id, name, desc)
            }
            AndroidObj::ActivityThread => self.try_activity_thread_call(name, desc),
            AndroidObj::Context => self.try_context_call(class, name, desc, args),
            AndroidObj::Thread { .. } => self.try_thread_call(recv_id, name, desc, args),
            AndroidObj::Handler => self.try_handler_call(recv_id, name, desc, args),
            AndroidObj::Looper => self.try_looper_call(name, desc),
            AndroidObj::FrameworkMethod { .. }
            | AndroidObj::FrameworkCtor { .. }
            | AndroidObj::FrameworkField { .. } => {
                self.try_framework_reflect_call(recv_id, aobj, name, desc, args)
            }
            AndroidObj::SystemService => {
                self.try_packer_system_service_call(class, name, desc, args)
            }
            AndroidObj::Packer(pobj) => self.try_packer_obj_method(recv_id, pobj, name, desc, args),
            _ => None,
        }
    }

    fn try_package_manager_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getPackageInfo", "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;") => {
                let pkg_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let req_pkg =
                        self.read_str_req(&pkg_arg, "PackageManager.getPackageInfo(null)")?;
                    let apk_meta = self.sandbox.as_ref().and_then(|sb| sb.apk_ctx).map(|ctx| {
                        (
                            ctx.package_name().map(str::to_owned),
                            ctx.version_name().map(str::to_owned),
                            ctx.version_code(),
                            ctx.signing_certs(),
                        )
                    });
                    let (pkg, ver_name, ver_code, certs) = match apk_meta {
                        Some((Some(own_pkg), ver_name, ver_code, certs)) => {
                            if req_pkg != own_pkg {
                                return self.throw_runtime(
                                    "Landroid/content/pm/PackageManager$NameNotFoundException;",
                                    Some(&req_pkg),
                                    "PackageManager.getPackageInfo not found",
                                );
                            }
                            (
                                own_pkg,
                                ver_name.unwrap_or_else(|| "1.0.0".to_owned()),
                                ver_code.unwrap_or(1),
                                certs,
                            )
                        }
                        Some((None, ver_name, ver_code, certs)) => (
                            req_pkg,
                            ver_name.unwrap_or_else(|| "1.0.0".to_owned()),
                            ver_code.unwrap_or(1),
                            certs,
                        ),
                        None => (req_pkg, "1.0.0".to_owned(), 1, Vec::new()),
                    };
                    self.alloc_android_obj(
                        "Landroid/content/pm/PackageInfo;",
                        AndroidObj::PackageInfo {
                            pkg,
                            ver_name,
                            ver_code,
                            certs,
                        },
                    )
                    .map(Some)
                })())
            }
            ("getApplicationInfo", "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;") => {
                let pkg_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let req_pkg =
                        self.read_str_req(&pkg_arg, "PackageManager.getApplicationInfo(null)")?;
                    if let Some(own_pkg) = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.apk_ctx)
                        .and_then(|c| c.package_name())
                    {
                        if req_pkg != own_pkg {
                            return self.throw_runtime(
                                "Landroid/content/pm/PackageManager$NameNotFoundException;",
                                Some(&req_pkg),
                                "PackageManager.getApplicationInfo not found",
                            );
                        }
                    }
                    let info = make_app_info(&req_pkg);
                    self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
                        .map(Some)
                })())
            }
            ("getInstallerPackageName", "(Ljava/lang/String;)Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("com.android.vending").map(Some)),
            ),
            _ => self.try_packer_package_manager_call(name, desc, args),
        }
    }

    fn handle_signature_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "Signature.<init> receiver",
        ))?;
        let bytes = match desc {
            "([B)V" => {
                let arg = args
                    .get(1)
                    .ok_or(Refusal::new(Reason::Unmodelled, "Signature.<init> arg"))?;
                let Some(arr) = self.heap.array_of(arg)? else {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "Signature(null)",
                    );
                };
                match &arr.data {
                    ArrData::B(b) => {
                        let len = b.len();
                        let out: Vec<u8> = b.iter().map(|&x| x as u8).collect();
                        self.charge(len as u64)?;
                        out
                    }
                    _ => return refuse(Reason::Unmodelled, "Signature byte[] expected"),
                }
            }
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "Signature.<init> arg"))?;
                let hex = self.read_str_req(&arg, "Signature(null)")?;
                match decode_hex_bytes(&hex) {
                    Some(b) => b,
                    None => {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("invalid hex signature"),
                            "Signature invalid hex",
                        );
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "Signature constructor"),
        };
        self.init_android_obj(
            &recv,
            "Landroid/content/pm/Signature;",
            AndroidObj::Signature(bytes),
        )?;
        Ok(None)
    }

    fn try_signature_call(
        &mut self,
        bytes: &[u8],
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("toByteArray", "()[B") => {
                let signed: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
                let len = signed.len() as u64;
                Some(
                    self.charge(1u64.saturating_add(len))
                        .and_then(|()| self.heap.array("[B", ArrData::B(signed)).map(Some)),
                )
            }
            ("toCharsString", "()Ljava/lang/String;") => {
                let hex = bytes_to_lower_hex(bytes);
                Some(self.charge(1).and_then(|()| self.alloc_str(&hex).map(Some)))
            }
            ("toChars", "()[C") => {
                let hex = bytes_to_lower_hex(bytes);
                let chars: Vec<u16> = hex.encode_utf16().collect();
                let len = chars.len() as u64;
                Some(
                    self.charge(1u64.saturating_add(len))
                        .and_then(|()| self.heap.array("[C", ArrData::C(chars)).map(Some)),
                )
            }
            _ => None,
        }
    }

    fn try_shared_prefs_call(
        &mut self,
        pref_name: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("edit", "()Landroid/content/SharedPreferences$Editor;") => {
                let pname = pref_name.to_owned();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/SharedPreferences$Editor;",
                        AndroidObj::SharedPrefsEditor {
                            name: pname,
                            pending: BTreeMap::new(),
                            clear: false,
                        },
                    )
                    .map(Some)
                }))
            }
            ("contains", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::boolean(false)));
                    };
                    let exists = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .is_some_and(|m| m.contains_key(&key));
                    Ok(Some(EvalValue::boolean(exists)))
                })())
            }
            ("getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::String(s)) => self.alloc_str(&s).map(Some),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not String"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Int(n)) => Ok(Some(EvalValue::I32(n))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Integer"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Long(n)) => Ok(Some(EvalValue::I64(n))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Long"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getFloat", "(Ljava/lang/String;F)F") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Float(bits)) => Ok(Some(EvalValue::I32(bits as i32))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Float"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Bool(b)) => Ok(Some(EvalValue::boolean(b))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Boolean"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            _ => None,
        }
    }

    fn try_shared_prefs_editor_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            (
                "putString",
                "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
            ) => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        let val = self.read_str_opt(&val_arg)?.map(PrefValue::String);
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, val);
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putInt", "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I32(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putInt value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Int(n)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putLong", "(Ljava/lang/String;J)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I64(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putLong value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Long(n)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putFloat", "(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I32(bits) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putFloat value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Float(bits as u32)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putBoolean", "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I32(b) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putBoolean value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Bool(b != 0)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("remove", "(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, None);
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("clear", "()Landroid/content/SharedPreferences$Editor;") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::SharedPrefsEditor { clear, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *clear = true;
                }
                Ok(Some(recv))
            })()),
            ("commit", "()Z") => Some((|| {
                self.charge(1)?;
                self.flush_prefs_editor(recv_id);
                Ok(Some(EvalValue::boolean(true)))
            })()),
            ("apply", "()V") => Some((|| {
                self.charge(1)?;
                self.flush_prefs_editor(recv_id);
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn flush_prefs_editor(&mut self, recv_id: ObjId) {
        let Some(sb) = &mut self.sandbox else {
            return;
        };
        let Some(AndroidObj::SharedPrefsEditor {
            name,
            pending,
            clear,
        }) = sb.android.objects.get_mut(&recv_id)
        else {
            return;
        };
        let target_name = name.clone();
        let do_clear = *clear;
        *clear = false;
        let ops = std::mem::take(pending);
        let entry = sb.android.prefs.entry(target_name).or_default();
        if do_clear {
            entry.clear();
        }
        for (k, v) in ops {
            match v {
                Some(pv) => {
                    entry.insert(k, pv);
                }
                None => {
                    entry.remove(&k);
                }
            }
        }
    }

    // =========================================================================
    // org.json.JSONObject & org.json.JSONArray (backed by dexrs_json)
    // =========================================================================

    fn remaining_json_nodes(&self) -> usize {
        self.sandbox.as_ref().map_or(0, |sb| {
            MAX_ANDROID_JSON_NODES.saturating_sub(sb.android.json_nodes)
        })
    }

    fn charge_json_nodes(&mut self, nodes: usize) -> EvalResult<()> {
        if nodes > self.remaining_json_nodes() {
            return Err(Refusal::new(
                Reason::Budget,
                "android JSON node limit exceeded",
            ));
        }
        self.charge(nodes as u64)?;
        if let Some(sb) = &mut self.sandbox {
            sb.android.json_nodes = sb.android.json_nodes.saturating_add(nodes);
        }
        Ok(())
    }

    fn alloc_json_object_from(&mut self, jv: JsonValue) -> EvalResult<EvalValue> {
        let limit = self.remaining_json_nodes();
        let Some(nodes) = count_json_nodes(&jv, limit) else {
            return Err(Refusal::new(
                Reason::Budget,
                "android JSON node limit exceeded",
            ));
        };
        self.charge_json_nodes(nodes)?;
        let JsonValue::Object(entries) = jv else {
            return refuse(Reason::Unmodelled, "expected JSONObject");
        };
        let map: BTreeMap<String, JsonValue> = entries.into_iter().collect();
        self.alloc_android_obj("Lorg/json/JSONObject;", AndroidObj::JsonObject(map))
    }

    fn alloc_json_array_from(&mut self, jv: JsonValue) -> EvalResult<EvalValue> {
        let limit = self.remaining_json_nodes();
        let Some(nodes) = count_json_nodes(&jv, limit) else {
            return Err(Refusal::new(
                Reason::Budget,
                "android JSON node limit exceeded",
            ));
        };
        self.charge_json_nodes(nodes)?;
        let items = match jv {
            JsonValue::Array(items) => items,
            JsonValue::Scalars(s) => s.items().to_vec(),
            _ => return refuse(Reason::Unmodelled, "expected JSONArray"),
        };
        self.alloc_android_obj("Lorg/json/JSONArray;", AndroidObj::JsonArray(items))
    }

    fn handle_json_object_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "JSONObject.<init> receiver",
        ))?;
        let map = match desc {
            "()V" => {
                self.charge_json_nodes(1)?;
                BTreeMap::new()
            }
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "JSONObject.<init> arg"))?;
                let text = self.read_str_req(&arg, "JSONObject(null)")?;
                match JsonValue::parse(&text) {
                    Ok(val @ JsonValue::Object(_)) => {
                        let limit = self.remaining_json_nodes();
                        let Some(nodes) = count_json_nodes(&val, limit) else {
                            return Err(Refusal::new(
                                Reason::Budget,
                                "android JSON node limit exceeded",
                            ));
                        };
                        self.charge_json_nodes(nodes)?;
                        match val {
                            JsonValue::Object(entries) => entries.into_iter().collect(),
                            _ => BTreeMap::new(),
                        }
                    }
                    Ok(_) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONObject"),
                            "JSONException",
                        );
                    }
                    Err(e) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some(&e.to_string()),
                            "JSONException",
                        );
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "JSONObject constructor"),
        };
        self.init_android_obj(&recv, "Lorg/json/JSONObject;", AndroidObj::JsonObject(map))?;
        Ok(None)
    }

    fn handle_json_array_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "JSONArray.<init> receiver",
        ))?;
        let items = match desc {
            "()V" => {
                self.charge_json_nodes(1)?;
                Vec::new()
            }
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "JSONArray.<init> arg"))?;
                let text = self.read_str_req(&arg, "JSONArray(null)")?;
                match JsonValue::parse(&text) {
                    Ok(val @ (JsonValue::Array(_) | JsonValue::Scalars(_))) => {
                        let limit = self.remaining_json_nodes();
                        let Some(nodes) = count_json_nodes(&val, limit) else {
                            return Err(Refusal::new(
                                Reason::Budget,
                                "android JSON node limit exceeded",
                            ));
                        };
                        self.charge_json_nodes(nodes)?;
                        match val {
                            JsonValue::Array(v) => v,
                            JsonValue::Scalars(s) => s.items().to_vec(),
                            _ => Vec::new(),
                        }
                    }
                    Ok(_) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONArray"),
                            "JSONException",
                        );
                    }
                    Err(e) => {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some(&e.to_string()),
                            "JSONException",
                        );
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "JSONArray constructor"),
        };
        self.init_android_obj(&recv, "Lorg/json/JSONArray;", AndroidObj::JsonArray(items))?;
        Ok(None)
    }

    fn eval_to_json_value(&mut self, v: &EvalValue) -> EvalResult<JsonValue> {
        if v.is_null() {
            self.charge_json_nodes(1)?;
            return Ok(JsonValue::Null);
        }
        match v {
            EvalValue::Ref(id) => {
                enum AndroidJsonPlan {
                    JsonObject(usize),
                    JsonArray(usize),
                    JsonNull,
                    Str(String),
                    Unsupported,
                }
                let limit = self.remaining_json_nodes();
                let plan = self.android_obj_by_id(*id).map(|aobj| match aobj {
                    AndroidObj::JsonObject(map) => count_json_nodes_iter(map.values(), 1, limit)
                        .map(AndroidJsonPlan::JsonObject)
                        .ok_or_else(|| {
                            Refusal::new(Reason::Budget, "android JSON node limit exceeded")
                        }),
                    AndroidObj::JsonArray(items) => count_json_nodes_iter(items.iter(), 1, limit)
                        .map(AndroidJsonPlan::JsonArray)
                        .ok_or_else(|| {
                            Refusal::new(Reason::Budget, "android JSON node limit exceeded")
                        }),
                    AndroidObj::JsonNull => Ok(AndroidJsonPlan::JsonNull),
                    AndroidObj::Uri(s) | AndroidObj::File(s) => Ok(AndroidJsonPlan::Str(s.clone())),
                    AndroidObj::Signature(b) => Ok(AndroidJsonPlan::Str(bytes_to_lower_hex(b))),
                    _ => Ok(AndroidJsonPlan::Unsupported),
                });
                if let Some(plan) = plan {
                    return match plan? {
                        AndroidJsonPlan::JsonObject(nodes) => {
                            self.charge_json_nodes(nodes)?;
                            match self.android_obj_by_id(*id) {
                                Some(AndroidObj::JsonObject(map)) => Ok(json_object_to_value(map)),
                                _ => refuse(Reason::Unmodelled, "unsupported JSON object value"),
                            }
                        }
                        AndroidJsonPlan::JsonArray(nodes) => {
                            self.charge_json_nodes(nodes)?;
                            match self.android_obj_by_id(*id) {
                                Some(AndroidObj::JsonArray(items)) => {
                                    Ok(JsonValue::Array(items.clone()))
                                }
                                _ => refuse(Reason::Unmodelled, "unsupported JSON object value"),
                            }
                        }
                        AndroidJsonPlan::JsonNull => {
                            self.charge_json_nodes(1)?;
                            Ok(JsonValue::Null)
                        }
                        AndroidJsonPlan::Str(s) => {
                            self.charge_json_nodes(1)?;
                            self.charge(s.len() as u64)?;
                            Ok(JsonValue::str(&s))
                        }
                        AndroidJsonPlan::Unsupported => {
                            refuse(Reason::Unmodelled, "unsupported JSON object value")
                        }
                    };
                }
                let jv = match self.heap.get(*id) {
                    Some(Obj::Str(u)) => {
                        let units = u.to_vec();
                        self.charge(units.len() as u64)?;
                        JsonValue::String(units)
                    }
                    Some(Obj::Boxed(kind, bits)) => match kind {
                        BoxKind::Boolean => JsonValue::Bool(*bits != 0),
                        BoxKind::Byte => JsonValue::Number((*bits as i8).to_string()),
                        BoxKind::Short => JsonValue::Number((*bits as i16).to_string()),
                        BoxKind::Int => JsonValue::Number((*bits as i32).to_string()),
                        BoxKind::Long => JsonValue::Number(bits.to_string()),
                        BoxKind::Char => JsonValue::String(vec![*bits as u16]),
                        BoxKind::Float => {
                            let f = f32::from_bits(*bits as u32);
                            if f.is_nan() || f.is_infinite() {
                                return self.throw_runtime(
                                    "Lorg/json/JSONException;",
                                    Some("Forbidden numeric value"),
                                    "JSONException",
                                );
                            }
                            JsonValue::Number(format_json_f64(f64::from(f)))
                        }
                        BoxKind::Double => {
                            let d = f64::from_bits(*bits as u64);
                            if d.is_nan() || d.is_infinite() {
                                return self.throw_runtime(
                                    "Lorg/json/JSONException;",
                                    Some("Forbidden numeric value"),
                                    "JSONException",
                                );
                            }
                            JsonValue::Number(format_json_f64(d))
                        }
                    },
                    _ => return refuse(Reason::Unmodelled, "unsupported JSON value"),
                };
                self.charge_json_nodes(1)?;
                Ok(jv)
            }
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque JSON value"),
            _ => refuse(Reason::Unmodelled, "unsupported JSON value"),
        }
    }

    fn json_value_to_eval(
        &mut self,
        jv: &JsonValue,
        null_as_sentinel: bool,
    ) -> EvalResult<EvalValue> {
        match jv {
            JsonValue::Null => {
                if null_as_sentinel {
                    self.alloc_android_obj("Lorg/json/JSONObject$1;", AndroidObj::JsonNull)
                } else {
                    Ok(EvalValue::Null)
                }
            }
            JsonValue::Bool(b) => Ok(EvalValue::Ref(
                self.heap
                    .alloc(Obj::Boxed(BoxKind::Boolean, i64::from(*b)))?,
            )),
            JsonValue::Number(n) => {
                if let Ok(i) = n.parse::<i32>() {
                    Ok(EvalValue::Ref(
                        self.heap.alloc(Obj::Boxed(BoxKind::Int, i64::from(i)))?,
                    ))
                } else if let Ok(l) = n.parse::<i64>() {
                    Ok(EvalValue::Ref(
                        self.heap.alloc(Obj::Boxed(BoxKind::Long, l))?,
                    ))
                } else if let Ok(d) = n.parse::<f64>() {
                    Ok(EvalValue::Ref(
                        self.heap
                            .alloc(Obj::Boxed(BoxKind::Double, d.to_bits() as i64))?,
                    ))
                } else {
                    self.alloc_str(n)
                }
            }
            JsonValue::String(units) => {
                self.charge(units.len() as u64)?;
                self.heap.string(units.clone())
            }
            JsonValue::Object(_) => self.alloc_json_object_from(jv.clone()),
            JsonValue::Array(_) | JsonValue::Scalars(_) => self.alloc_json_array_from(jv.clone()),
        }
    }

    fn try_json_object_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            ("put" | "putOpt", "(Ljava/lang/String;Ljava/lang/Object;)Lorg/json/JSONObject;") => {
                let is_opt = name == "putOpt";
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        if is_opt {
                            return Ok(Some(recv));
                        }
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Names must be non-null"),
                            "JSONException",
                        );
                    };
                    if val_arg.is_null() {
                        if !is_opt {
                            if let Some(AndroidObj::JsonObject(map)) = self
                                .sandbox
                                .as_mut()
                                .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                            {
                                map.remove(&key);
                            }
                        }
                        return Ok(Some(recv));
                    }
                    let jv = self.eval_to_json_value(&val_arg)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, jv);
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;I)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I32(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(int)");
                    };
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::int(i64::from(n)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;J)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I64(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(long)");
                    };
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::int(n));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;D)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I64(bits) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(double)");
                    };
                    let d = f64::from_bits(bits as u64);
                    if d.is_nan() || d.is_infinite() {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Forbidden numeric value"),
                            "JSONException",
                        );
                    }
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::Number(format_json_f64(d)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Ljava/lang/String;Z)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_json_key(&key_arg)?;
                    let EvalValue::I32(b) = val_arg else {
                        return refuse(Reason::Unmodelled, "JSONObject.put(boolean)");
                    };
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonObject(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.insert(key, JsonValue::Bool(b != 0));
                    }
                    Ok(Some(recv))
                })())
            }
            ("has", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::boolean(false)));
                    };
                    let has = matches!(
                        self.android_obj_by_id(recv_id),
                        Some(AndroidObj::JsonObject(map)) if map.contains_key(&key)
                    );
                    Ok(Some(EvalValue::boolean(has)))
                })())
            }
            ("isNull", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::boolean(true)));
                    };
                    let is_null = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::JsonObject(map)) => {
                            map.get(&key).is_none_or(JsonValue::is_null)
                        }
                        _ => true,
                    };
                    Ok(Some(EvalValue::boolean(is_null)))
                })())
            }
            ("length", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonObject(map)) => map.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("remove", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let removed = match self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        Some(AndroidObj::JsonObject(map)) => map.remove(&key),
                        _ => None,
                    };
                    match removed {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("names", "()Lorg/json/JSONArray;") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonObject(map)) if !map.is_empty() => map.len(),
                    _ => return Ok(Some(EvalValue::Null)),
                };
                self.charge_json_nodes(len.saturating_add(1))?;
                let keys: Vec<JsonValue> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonObject(map)) => {
                        map.keys().map(|k| JsonValue::str(k)).collect()
                    }
                    _ => return Ok(Some(EvalValue::Null)),
                };
                self.alloc_android_obj("Lorg/json/JSONArray;", AndroidObj::JsonArray(keys))
                    .map(Some)
            })()),
            ("toString", "(I)Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::JsonObject(map)) = self.android_obj_by_id(recv_id).cloned()
                else {
                    return refuse(Reason::Unmodelled, "not a JSONObject");
                };
                let text = json_object_to_value(&map).to_pretty();
                self.alloc_str(text.trim_end_matches('\n')).map(Some)
            })()),
            ("get", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    self.json_value_to_eval(&jv, true).map(Some)
                })())
            }
            ("opt", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self.json_object_lookup(recv_id, &key_arg)? {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_string(&jv) {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to String"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let s = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_string(&jv))
                        .unwrap_or_default();
                    self.alloc_str(&s).map(Some)
                })())
            }
            ("optString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_string(&jv))
                    {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => Ok(Some(def_arg)),
                    }
                })())
            }
            ("getInt", "(Ljava/lang/String;)I") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_i32(&jv) {
                        Some(n) => Ok(Some(EvalValue::I32(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to int"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optInt", "(Ljava/lang/String;)I") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("optInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("getLong", "(Ljava/lang/String;)J") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_i64(&jv) {
                        Some(n) => Ok(Some(EvalValue::I64(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to long"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optLong", "(Ljava/lang/String;)J") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("optLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("getDouble", "(Ljava/lang/String;)D") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_f64(&jv) {
                        Some(d) => Ok(Some(EvalValue::double(d))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to double"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optDouble", "(Ljava/lang/String;)D") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let d = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_f64(&jv))
                        .unwrap_or(f64::NAN);
                    Ok(Some(EvalValue::double(d)))
                })())
            }
            ("optDouble", "(Ljava/lang/String;D)D") => {
                let key_arg = args.get(1)?.clone();
                let def_bits = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let val = match self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_f64(&jv))
                    {
                        Some(d) => EvalValue::double(d),
                        None => EvalValue::I64(def_bits),
                    };
                    Ok(Some(val))
                })())
            }
            ("getBoolean", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match json_coerce_bool(&jv) {
                        Some(b) => Ok(Some(EvalValue::boolean(b))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to boolean"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optBoolean", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(false);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("optBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_object_lookup(recv_id, &key_arg)?
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("getJSONObject", "(Ljava/lang/String;)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match jv {
                        JsonValue::Object(_) => self.alloc_json_object_from(jv).map(Some),
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONObject"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONObject", "(Ljava/lang/String;)Lorg/json/JSONObject;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self.json_object_lookup(recv_id, &key_arg)? {
                        Some(jv @ JsonValue::Object(_)) => {
                            self.alloc_json_object_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getJSONArray", "(Ljava/lang/String;)Lorg/json/JSONArray;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_object_require(recv_id, &key_arg)?;
                    match jv {
                        JsonValue::Array(_) | JsonValue::Scalars(_) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONArray"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONArray", "(Ljava/lang/String;)Lorg/json/JSONArray;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self.json_object_lookup(recv_id, &key_arg)? {
                        Some(jv @ (JsonValue::Array(_) | JsonValue::Scalars(_))) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            _ => None,
        }
    }

    fn read_json_key(&mut self, key_arg: &EvalValue) -> EvalResult<String> {
        match self.read_str_opt(key_arg)? {
            Some(k) => Ok(k),
            None => self.throw_runtime(
                "Lorg/json/JSONException;",
                Some("Names must be non-null"),
                "JSONException",
            ),
        }
    }

    fn json_object_lookup(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<JsonValue>> {
        let Some(key) = self.read_str_opt(key_arg)? else {
            return Ok(None);
        };
        Ok(match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonObject(map)) => map.get(&key).cloned(),
            _ => None,
        })
    }

    fn json_object_require(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<JsonValue> {
        let key = self.read_json_key(key_arg)?;
        let val = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonObject(map)) => map.get(&key).cloned(),
            _ => None,
        };
        match val {
            Some(jv) => Ok(jv),
            None => self.throw_runtime(
                "Lorg/json/JSONException;",
                Some(&format!("No value for {key}")),
                "JSONException",
            ),
        }
    }

    fn try_json_array_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            ("put", "(Ljava/lang/Object;)Lorg/json/JSONArray;") => {
                let val_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.eval_to_json_value(&val_arg)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(jv);
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(I)Lorg/json/JSONArray;") => {
                let val = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::int(i64::from(val)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(J)Lorg/json/JSONArray;") => {
                let val = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::int(val));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(D)Lorg/json/JSONArray;") => {
                let bits = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    let d = f64::from_bits(bits as u64);
                    if d.is_nan() || d.is_infinite() {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Forbidden numeric value"),
                            "JSONException",
                        );
                    }
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::Number(format_json_f64(d)));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(Z)Lorg/json/JSONArray;") => {
                let b = args.get(1)?.as_i32()? != 0;
                Some((|| {
                    self.charge(1)?;
                    self.charge_json_nodes(1)?;
                    if let Some(AndroidObj::JsonArray(items)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        items.push(JsonValue::Bool(b));
                    }
                    Ok(Some(recv))
                })())
            }
            ("put", "(ILjava/lang/Object;)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let jv = self.eval_to_json_value(&val_arg)?;
                    self.json_array_set(recv_id, idx, jv)?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(II)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    self.json_array_set(recv_id, idx, JsonValue::int(i64::from(val)))?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(IJ)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    self.json_array_set(recv_id, idx, JsonValue::int(val))?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(ID)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let bits = args.get(2)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    let d = f64::from_bits(bits as u64);
                    if d.is_nan() || d.is_infinite() {
                        return self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Forbidden numeric value"),
                            "JSONException",
                        );
                    }
                    self.json_array_set(recv_id, idx, JsonValue::Number(format_json_f64(d)))?;
                    Ok(Some(recv))
                })())
            }
            ("put", "(IZ)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                let b = args.get(2)?.as_i32()? != 0;
                Some((|| {
                    self.charge(1)?;
                    self.json_array_set(recv_id, idx, JsonValue::Bool(b))?;
                    Ok(Some(recv))
                })())
            }
            ("length", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::JsonArray(items)) => items.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isNull", "(I)Z") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let is_null = self
                        .json_array_lookup(recv_id, idx)
                        .is_none_or(|jv| jv.is_null());
                    Ok(Some(EvalValue::boolean(is_null)))
                })())
            }
            ("remove", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let removed = if idx >= 0 {
                        let i = idx as usize;
                        match self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            Some(AndroidObj::JsonArray(items)) if i < items.len() => {
                                Some(items.remove(i))
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    match removed {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("toString", "(I)Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::JsonArray(items)) = self.android_obj_by_id(recv_id).cloned()
                else {
                    return refuse(Reason::Unmodelled, "not a JSONArray");
                };
                let text = JsonValue::Array(items).to_pretty();
                self.alloc_str(text.trim_end_matches('\n')).map(Some)
            })()),
            ("join", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let sep_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let sep = self.read_str_opt(&sep_arg)?.unwrap_or_default();
                    let Some(AndroidObj::JsonArray(items)) =
                        self.android_obj_by_id(recv_id).cloned()
                    else {
                        return refuse(Reason::Unmodelled, "not a JSONArray");
                    };
                    self.charge(items.len() as u64)?;
                    let mut out = String::new();
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push_str(&sep);
                        }
                        out.push_str(&item.to_json());
                    }
                    self.alloc_str(&out).map(Some)
                })())
            }
            ("get", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    self.json_value_to_eval(&jv, true).map(Some)
                })())
            }
            ("opt", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    match self.json_array_lookup(recv_id, idx) {
                        Some(jv) => self.json_value_to_eval(&jv, true).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getString", "(I)Ljava/lang/String;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_string(&jv) {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to String"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optString", "(I)Ljava/lang/String;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let s = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_string(&jv))
                        .unwrap_or_default();
                    self.alloc_str(&s).map(Some)
                })())
            }
            ("optString", "(ILjava/lang/String;)Ljava/lang/String;") => {
                let idx = args.get(1)?.as_i32()?;
                let def_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    match self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_string(&jv))
                    {
                        Some(s) => self.alloc_str(&s).map(Some),
                        None => Ok(Some(def_arg)),
                    }
                })())
            }
            ("getInt", "(I)I") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_i32(&jv) {
                        Some(n) => Ok(Some(EvalValue::I32(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to int"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optInt", "(I)I") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("optInt", "(II)I") => {
                let idx = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i32(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(n)))
                })())
            }
            ("getLong", "(I)J") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_i64(&jv) {
                        Some(n) => Ok(Some(EvalValue::I64(n))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to long"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optLong", "(I)J") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("optLong", "(IJ)J") => {
                let idx = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let n = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_i64(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(n)))
                })())
            }
            ("getDouble", "(I)D") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_f64(&jv) {
                        Some(d) => Ok(Some(EvalValue::double(d))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to double"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optDouble", "(I)D") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let d = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_f64(&jv))
                        .unwrap_or(f64::NAN);
                    Ok(Some(EvalValue::double(d)))
                })())
            }
            ("optDouble", "(ID)D") => {
                let idx = args.get(1)?.as_i32()?;
                let def_bits = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let val = match self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_f64(&jv))
                    {
                        Some(d) => EvalValue::double(d),
                        None => EvalValue::I64(def_bits),
                    };
                    Ok(Some(val))
                })())
            }
            ("getBoolean", "(I)Z") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match json_coerce_bool(&jv) {
                        Some(b) => Ok(Some(EvalValue::boolean(b))),
                        None => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to boolean"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optBoolean", "(I)Z") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(false);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("optBoolean", "(IZ)Z") => {
                let idx = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let b = self
                        .json_array_lookup(recv_id, idx)
                        .and_then(|jv| json_coerce_bool(&jv))
                        .unwrap_or(def);
                    Ok(Some(EvalValue::boolean(b)))
                })())
            }
            ("getJSONObject", "(I)Lorg/json/JSONObject;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match jv {
                        JsonValue::Object(_) => self.alloc_json_object_from(jv).map(Some),
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONObject"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONObject", "(I)Lorg/json/JSONObject;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    match self.json_array_lookup(recv_id, idx) {
                        Some(jv @ JsonValue::Object(_)) => {
                            self.alloc_json_object_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("getJSONArray", "(I)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let jv = self.json_array_require(recv_id, idx)?;
                    match jv {
                        JsonValue::Array(_) | JsonValue::Scalars(_) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => self.throw_runtime(
                            "Lorg/json/JSONException;",
                            Some("Value cannot be converted to JSONArray"),
                            "JSONException",
                        ),
                    }
                })())
            }
            ("optJSONArray", "(I)Lorg/json/JSONArray;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    match self.json_array_lookup(recv_id, idx) {
                        Some(jv @ (JsonValue::Array(_) | JsonValue::Scalars(_))) => {
                            self.alloc_json_array_from(jv).map(Some)
                        }
                        _ => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            _ => None,
        }
    }

    fn json_array_set(&mut self, recv_id: ObjId, idx: i32, jv: JsonValue) -> EvalResult<()> {
        if idx < 0 {
            return self.throw_runtime(
                "Lorg/json/JSONException;",
                Some("JSONArray index negative"),
                "JSONException",
            );
        }
        let i = idx as usize;
        let current_len = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonArray(items)) => items.len(),
            _ => return Ok(()),
        };
        let added = i
            .checked_add(1)
            .map_or(usize::MAX, |need| need.saturating_sub(current_len));
        if added > 0 {
            self.charge_json_nodes(added)?;
        }
        if let Some(AndroidObj::JsonArray(items)) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
        {
            if i >= items.len() {
                items.resize(i + 1, JsonValue::Null);
            }
            if let Some(slot) = items.get_mut(i) {
                *slot = jv;
            }
        }
        Ok(())
    }

    fn json_array_lookup(&self, recv_id: ObjId, idx: i32) -> Option<JsonValue> {
        if idx < 0 {
            return None;
        }
        match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::JsonArray(items)) => items.get(idx as usize).cloned(),
            _ => None,
        }
    }

    fn json_array_require(&mut self, recv_id: ObjId, idx: i32) -> EvalResult<JsonValue> {
        match self.json_array_lookup(recv_id, idx) {
            Some(jv) => Ok(jv),
            None => self.throw_runtime(
                "Lorg/json/JSONException;",
                Some(&format!("Index {idx} out of range")),
                "JSONException",
            ),
        }
    }

    // =========================================================================
    // android.os.Bundle
    // =========================================================================

    fn handle_bundle_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Bundle.<init> receiver"))?;
        let map = match desc {
            "()V" | "(I)V" => BTreeMap::new(),
            "(Landroid/os/Bundle;)V" => match args.get(1).and_then(|v| self.android_obj(v)) {
                Some(AndroidObj::Bundle(m)) => m.clone(),
                _ => BTreeMap::new(),
            },
            _ => return refuse(Reason::Unmodelled, "Bundle constructor"),
        };
        self.init_android_obj(&recv, "Landroid/os/Bundle;", AndroidObj::Bundle(map))?;
        Ok(None)
    }

    fn try_bundle_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "putString" | "putInt" | "putLong" | "putBoolean" | "putFloat" | "putDouble"
                | "putByteArray" | "putBundle",
                _,
            ) if desc.ends_with(")V") && args.len() == 3 => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::Bundle(map)) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            map.insert(key, val_arg);
                        }
                    }
                    Ok(None)
                })())
            }
            ("putAll", "(Landroid/os/Bundle;)V") => {
                let other_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let other_entries = match self.android_obj(&other_arg) {
                        Some(AndroidObj::Bundle(m)) => m.clone(),
                        _ => return Ok(None),
                    };
                    if let Some(AndroidObj::Bundle(map)) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        map.extend(other_entries);
                    }
                    Ok(None)
                })())
            }
            ("getString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    Ok(Some(
                        self.bundle_lookup(recv_id, &key_arg)?
                            .unwrap_or(EvalValue::Null),
                    ))
                })())
            }
            ("getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    Ok(Some(self.bundle_lookup(recv_id, &key_arg)?.unwrap_or(def)))
                })())
            }
            ("getInt", "(Ljava/lang/String;)I") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getLong", "(Ljava/lang/String;)J") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getBoolean", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .is_some_and(|x| x != 0);
                    Ok(Some(EvalValue::boolean(v)))
                })())
            }
            ("getBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .map_or(def, |x| x != 0);
                    Ok(Some(EvalValue::boolean(v)))
                })())
            }
            ("getFloat", "(Ljava/lang/String;)F") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getFloat", "(Ljava/lang/String;F)F") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getDouble", "(Ljava/lang/String;)D") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getDouble", "(Ljava/lang/String;D)D") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .bundle_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            (
                "getByteArray" | "getBundle" | "get",
                "(Ljava/lang/String;)[B"
                | "(Ljava/lang/String;)Landroid/os/Bundle;"
                | "(Ljava/lang/String;)Ljava/lang/Object;",
            ) => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    Ok(Some(
                        self.bundle_lookup(recv_id, &key_arg)?
                            .unwrap_or(EvalValue::Null),
                    ))
                })())
            }
            ("containsKey", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let has = self.bundle_lookup(recv_id, &key_arg)?.is_some();
                    Ok(Some(EvalValue::boolean(has)))
                })())
            }
            ("remove", "(Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::Bundle(map)) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            map.remove(&key);
                        }
                    }
                    Ok(None)
                })())
            }
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::Bundle(map)) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    map.clear();
                }
                Ok(None)
            })()),
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Bundle(map)) => map.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Bundle(map)) => map.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            _ => None,
        }
    }

    fn bundle_lookup(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let Some(key) = self.read_str_opt(key_arg)? else {
            return Ok(None);
        };
        Ok(match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::Bundle(map)) => map.get(&key).cloned(),
            _ => None,
        })
    }

    // =========================================================================
    // android.content.Intent
    // =========================================================================

    fn handle_intent_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Intent.<init> receiver"))?;
        let intent = match desc {
            "()V" => AndroidObj::Intent {
                action: None,
                data: None,
                extras: BTreeMap::new(),
                flags: 0,
                package: None,
            },
            "(Ljava/lang/String;)V" => {
                let action = args
                    .get(1)
                    .cloned()
                    .map(|v| self.read_str_opt(&v))
                    .transpose()?
                    .flatten();
                AndroidObj::Intent {
                    action,
                    data: None,
                    extras: BTreeMap::new(),
                    flags: 0,
                    package: None,
                }
            }
            "(Ljava/lang/String;Landroid/net/Uri;)V" => {
                let action = args
                    .get(1)
                    .cloned()
                    .map(|v| self.read_str_opt(&v))
                    .transpose()?
                    .flatten();
                let data = args.get(2).and_then(|v| match self.android_obj(v) {
                    Some(AndroidObj::Uri(s)) => Some(s.clone()),
                    _ => None,
                });
                AndroidObj::Intent {
                    action,
                    data,
                    extras: BTreeMap::new(),
                    flags: 0,
                    package: None,
                }
            }
            "(Landroid/content/Intent;)V" => {
                match args.get(1).and_then(|v| self.android_obj(v)).cloned() {
                    Some(intent @ AndroidObj::Intent { .. }) => intent,
                    _ => AndroidObj::Intent {
                        action: None,
                        data: None,
                        extras: BTreeMap::new(),
                        flags: 0,
                        package: None,
                    },
                }
            }
            _ => return refuse(Reason::Unmodelled, "Intent constructor"),
        };
        self.init_android_obj(&recv, "Landroid/content/Intent;", intent)?;
        Ok(None)
    }

    fn try_intent_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            ("setAction", "(Ljava/lang/String;)Landroid/content/Intent;") => {
                let act_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let act = self.read_str_opt(&act_arg)?;
                    if let Some(AndroidObj::Intent { action, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *action = act;
                    }
                    Ok(Some(recv))
                })())
            }
            ("getAction", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let act = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { action, .. }) => action.clone(),
                    _ => None,
                };
                match act {
                    Some(s) => self.alloc_str(&s).map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("setData", "(Landroid/net/Uri;)Landroid/content/Intent;") => {
                let uri_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let new_data = match self.android_obj(&uri_arg) {
                        Some(AndroidObj::Uri(s)) => Some(s.clone()),
                        _ => None,
                    };
                    if let Some(AndroidObj::Intent { data, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *data = new_data;
                    }
                    Ok(Some(recv))
                })())
            }
            ("getData", "()Landroid/net/Uri;") => Some((|| {
                self.charge(1)?;
                let d = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { data, .. }) => data.clone(),
                    _ => None,
                };
                match d {
                    Some(raw) => self
                        .alloc_android_obj("Landroid/net/Uri;", AndroidObj::Uri(raw))
                        .map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("getDataString", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let d = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { data, .. }) => data.clone(),
                    _ => None,
                };
                match d {
                    Some(raw) => self.alloc_str(&raw).map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("putExtra", _) if desc.ends_with(")Landroid/content/Intent;") && args.len() == 3 => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::Intent { extras, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            extras.insert(key, val_arg);
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putExtras", "(Landroid/os/Bundle;)Landroid/content/Intent;") => {
                let b_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj(&b_arg) {
                        Some(AndroidObj::Bundle(m)) => m.clone(),
                        _ => return Ok(Some(recv)),
                    };
                    if let Some(AndroidObj::Intent { extras, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        extras.extend(entries);
                    }
                    Ok(Some(recv))
                })())
            }
            (
                "getStringExtra" | "getByteArrayExtra" | "getBundleExtra",
                "(Ljava/lang/String;)Ljava/lang/String;"
                | "(Ljava/lang/String;)[B"
                | "(Ljava/lang/String;)Landroid/os/Bundle;",
            ) => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    Ok(Some(
                        self.intent_extra_lookup(recv_id, &key_arg)?
                            .unwrap_or(EvalValue::Null),
                    ))
                })())
            }
            ("getIntExtra", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getLongExtra", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getBooleanExtra", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .map_or(def, |x| x != 0);
                    Ok(Some(EvalValue::boolean(v)))
                })())
            }
            ("getFloatExtra", "(Ljava/lang/String;F)F") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i32())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I32(v)))
                })())
            }
            ("getDoubleExtra", "(Ljava/lang/String;D)D") => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    let v = self
                        .intent_extra_lookup(recv_id, &key_arg)?
                        .and_then(|v| v.as_i64())
                        .unwrap_or(def);
                    Ok(Some(EvalValue::I64(v)))
                })())
            }
            ("getExtras", "()Landroid/os/Bundle;") => Some((|| {
                self.charge(1)?;
                let extras = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { extras, .. }) if !extras.is_empty() => extras.clone(),
                    _ => return Ok(Some(EvalValue::Null)),
                };
                self.alloc_android_obj("Landroid/os/Bundle;", AndroidObj::Bundle(extras))
                    .map(Some)
            })()),
            ("hasExtra", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let has = self.intent_extra_lookup(recv_id, &key_arg)?.is_some();
                    Ok(Some(EvalValue::boolean(has)))
                })())
            }
            ("removeExtra", "(Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::Intent { extras, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            extras.remove(&key);
                        }
                    }
                    Ok(None)
                })())
            }
            _ => self.try_packer_intent_call(recv_id, name, desc, args),
        }
    }

    fn intent_extra_lookup(
        &mut self,
        recv_id: ObjId,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let Some(key) = self.read_str_opt(key_arg)? else {
            return Ok(None);
        };
        Ok(match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::Intent { extras, .. }) => extras.get(&key).cloned(),
            _ => None,
        })
    }

    // =========================================================================
    // android.net.Uri
    // =========================================================================

    fn try_uri_call(
        &mut self,
        raw: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let parsed = ParsedUri::parse(raw);
        match (name, desc) {
            ("getScheme", "()Ljava/lang/String;") => Some(self.opt_str_result(parsed.scheme)),
            ("getAuthority", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.authority.map(uri_percent_decode).as_deref()))
            }
            ("getHost", "()Ljava/lang/String;") => Some(self.opt_str_result(parsed.host)),
            ("getPort", "()I") => Some(self.charge(1).map(|()| Some(EvalValue::I32(parsed.port)))),
            ("getPath", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.path.map(uri_percent_decode).as_deref()))
            }
            ("getLastPathSegment", "()Ljava/lang/String;") => {
                let seg = parsed.path.and_then(|p| {
                    let dec = uri_percent_decode(p);
                    dec.rsplit('/').find(|s| !s.is_empty()).map(str::to_owned)
                });
                Some(self.opt_str_result(seg.as_deref()))
            }
            ("getQuery", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.query.map(uri_percent_decode).as_deref()))
            }
            ("getEncodedQuery", "()Ljava/lang/String;") => Some(self.opt_str_result(parsed.query)),
            ("getFragment", "()Ljava/lang/String;") => {
                Some(self.opt_str_result(parsed.fragment.map(uri_percent_decode).as_deref()))
            }
            ("getQueryParameter", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let query_owned = parsed.query.map(str::to_owned);
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "Uri.getQueryParameter(null)")?;
                    let Some(q) = query_owned else {
                        return Ok(Some(EvalValue::Null));
                    };
                    for pair in q.split('&') {
                        if pair.is_empty() {
                            continue;
                        }
                        let (k_raw, v_raw) = pair.split_once('=').unwrap_or((pair, ""));
                        if uri_percent_decode(k_raw) == key {
                            let val = uri_percent_decode(v_raw);
                            return self.alloc_str(&val).map(Some);
                        }
                    }
                    Ok(Some(EvalValue::Null))
                })())
            }
            _ => None,
        }
    }

    fn opt_str_result(&mut self, s: Option<&str>) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        match s {
            Some(text) => self.alloc_str(text).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    }

    // =========================================================================
    // java.io.File
    // =========================================================================

    fn handle_file_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> receiver"))?;
        let path = match desc {
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> arg"))?;
                normalize_file_path(&self.read_str_req(&arg, "File(null)")?)
            }
            "(Ljava/io/File;Ljava/lang/String;)V" => {
                let parent_arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> parent"))?;
                let child_arg = args
                    .get(2)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> child"))?;
                let child = self.read_str_req(&child_arg, "File(parent, null)")?;
                if parent_arg.is_null() {
                    normalize_file_path(&child)
                } else {
                    let parent = match self.android_obj(&parent_arg) {
                        Some(AndroidObj::File(p)) => p.clone(),
                        _ => return refuse(Reason::Unmodelled, "File parent not a File"),
                    };
                    join_file_path(&parent, &child)
                }
            }
            "(Ljava/lang/String;Ljava/lang/String;)V" => {
                let parent_arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> parent"))?;
                let child_arg = args
                    .get(2)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> child"))?;
                let child = self.read_str_req(&child_arg, "File(parent, null)")?;
                match self.read_str_opt(&parent_arg)? {
                    Some(parent) => join_file_path(&parent, &child),
                    None => normalize_file_path(&child),
                }
            }
            _ => return refuse(Reason::Unmodelled, "File constructor"),
        };
        self.init_android_obj(&recv, "Ljava/io/File;", AndroidObj::File(path))?;
        Ok(None)
    }

    pub(crate) fn resolve_vfs_path(&self, raw: &str) -> String {
        self.sandbox.as_ref().map_or_else(
            || vfs::SandboxVfs::normalize_path(raw),
            |sb| sb.vfs.resolve_path(raw),
        )
    }

    fn virtual_apk_path(&self) -> String {
        format!("/data/app/{}/base.apk", self.effective_package_name())
    }

    fn is_virtual_apk_path(&self, raw_path: &str) -> bool {
        let has_apk = self.sandbox.as_ref().is_some_and(|sb| sb.apk_ctx.is_some());
        if !has_apk {
            return false;
        }
        let norm = self.resolve_vfs_path(raw_path);
        norm == self.virtual_apk_path()
    }

    fn is_apk_zip_path(&self, raw_path: &str) -> bool {
        self.is_virtual_apk_path(raw_path)
    }

    fn read_path_arg(&mut self, arg: &EvalValue, detail: &'static str) -> EvalResult<String> {
        if arg.is_null() {
            return self.throw_runtime("Ljava/lang/NullPointerException;", None, detail);
        }
        if let Some(AndroidObj::File(p)) = self.android_obj(arg).cloned() {
            return Ok(p);
        }
        self.read_str_req(arg, detail)
    }

    fn try_file_call(
        &mut self,
        path: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getPath", "()Ljava/lang/String;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| self.alloc_str(&p).map(Some)))
            }
            ("getAbsolutePath", "()Ljava/lang/String;") => {
                let abs = self.resolve_vfs_path(path);
                Some(self.charge(1).and_then(|()| self.alloc_str(&abs).map(Some)))
            }
            ("getCanonicalPath", "()Ljava/lang/String;") => {
                let canon = self.resolve_vfs_path(path);
                Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str(&canon).map(Some)),
                )
            }
            ("toPath", "()Ljava/nio/file/Path;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/nio/file/Path;", AndroidObj::Path(p))
                        .map(Some)
                }))
            }
            ("getName", "()Ljava/lang/String;") => {
                let fname = file_name(path).to_owned();
                Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str(&fname).map(Some)),
                )
            }
            ("getParent", "()Ljava/lang/String;") => {
                let parent = file_parent(path).map(str::to_owned);
                Some(self.opt_str_result(parent.as_deref()))
            }
            ("getParentFile", "()Ljava/io/File;") => {
                let parent = file_parent(path).map(str::to_owned);
                Some((|| {
                    self.charge(1)?;
                    match parent {
                        Some(p) => self
                            .alloc_android_obj("Ljava/io/File;", AndroidObj::File(p))
                            .map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("exists", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.is_virtual_apk_path(&path)
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("isFile", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.is_virtual_apk_path(&path)
                        || self
                            .sandbox
                            .as_ref()
                            .is_some_and(|sb| sb.vfs.is_file(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("isDirectory", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self
                        .sandbox
                        .as_ref()
                        .is_some_and(|sb| sb.vfs.is_directory(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("length", "()J") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let len = if let Some(n) = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.vfs.read_bytes(&path))
                        .map(|b| b.len() as i64)
                    {
                        n
                    } else if self.is_virtual_apk_path(&path) {
                        let entries = self
                            .sandbox
                            .as_ref()
                            .and_then(|sb| sb.apk_ctx)
                            .map_or(0, |ctx| ctx.list_apk_entries().len());
                        self.charge(entries as u64)?;
                        (entries.max(1) as i64).saturating_mul(1024)
                    } else {
                        0
                    };
                    Ok(Some(EvalValue::I64(len)))
                })())
            }
            ("mkdir", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.sandbox.as_mut().is_some_and(|sb| sb.vfs.mkdir(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("mkdirs", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.sandbox.as_mut().is_some_and(|sb| sb.vfs.mkdirs(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("delete", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    if self.is_virtual_apk_path(&path) {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    let ok = self.sandbox.as_mut().is_some_and(|sb| sb.vfs.delete(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("createNewFile", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    if self.is_virtual_apk_path(&path)
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path))
                    {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    if let Some(sb) = &mut self.sandbox {
                        if let Err(r) = sb.vfs.write_bytes(&path, &[], false) {
                            if r.reason == Reason::Throws {
                                return self.throw_runtime(
                                    "Ljava/io/IOException;",
                                    Some(r.detail),
                                    "File.createNewFile failed",
                                );
                            }
                            return Err(r);
                        }
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("list", "()[Ljava/lang/String;") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(names) = self.vfs_list_dir_with_apk(&path) else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                    self.alloc_str_array(&refs).map(Some)
                })())
            }
            ("listFiles", "()[Ljava/io/File;") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(names) = self.vfs_list_dir_with_apk(&path) else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let base = self.resolve_vfs_path(&path);
                    self.charge(1u64.saturating_add(names.len() as u64))?;
                    let mut files = Vec::with_capacity(names.len());
                    for entry in names {
                        let child_path = join_file_path(&base, &entry);
                        files.push(
                            self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(child_path))?,
                        );
                    }
                    self.heap
                        .array("[Ljava/io/File;", ArrData::L(files))
                        .map(Some)
                })())
            }
            ("canRead", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.is_virtual_apk_path(&path)
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("canWrite", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = !self.is_virtual_apk_path(&path)
                        && self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            _ => None,
        }
    }

    fn vfs_list_dir_with_apk(&self, path: &str) -> Option<Vec<String>> {
        let mut entries = self.sandbox.as_ref()?.vfs.list_dir(path)?;
        let apk_dir = format!("/data/app/{}", self.effective_package_name());
        if self.sandbox.as_ref().is_some_and(|sb| sb.apk_ctx.is_some())
            && self.resolve_vfs_path(path) == apk_dir
            && !entries.iter().any(|e| e == "base.apk")
        {
            entries.push("base.apk".to_owned());
            entries.sort();
        }
        Some(entries)
    }

    // =========================================================================
    // java.io.FileOutputStream
    // =========================================================================

    fn handle_file_output_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "FileOutputStream.<init> receiver",
        ))?;
        let (path_arg, append) = match desc {
            "(Ljava/lang/String;)V" | "(Ljava/io/File;)V" => (
                args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "FileOutputStream.<init> path",
                ))?,
                false,
            ),
            "(Ljava/lang/String;Z)V" | "(Ljava/io/File;Z)V" => (
                args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "FileOutputStream.<init> path",
                ))?,
                args.get(2)
                    .and_then(EvalValue::as_i32)
                    .is_some_and(|b| b != 0),
            ),
            _ => return refuse(Reason::Unmodelled, "FileOutputStream constructor"),
        };
        let raw_path = self.read_path_arg(&path_arg, "FileOutputStream(null)")?;
        let norm = self.resolve_vfs_path(&raw_path);
        if norm == "/"
            || self.is_virtual_apk_path(&norm)
            || self
                .sandbox
                .as_ref()
                .is_some_and(|sb| sb.vfs.is_directory(&norm))
        {
            return self.throw_runtime(
                "Ljava/io/FileNotFoundException;",
                Some(&norm),
                "FileOutputStream cannot open path",
            );
        }
        if let Some(sb) = &mut self.sandbox {
            if !append || !sb.vfs.is_file(&norm) {
                if let Err(r) = sb.vfs.write_bytes(&norm, &[], false) {
                    if r.reason == Reason::Throws {
                        return self.throw_runtime(
                            "Ljava/io/FileNotFoundException;",
                            Some(&norm),
                            "FileOutputStream cannot open path",
                        );
                    }
                    return Err(r);
                }
            }
        }
        self.init_android_obj(
            &recv,
            "Ljava/io/FileOutputStream;",
            AndroidObj::FileOutputStream {
                path: norm,
                closed: false,
            },
        )?;
        Ok(None)
    }

    fn try_file_output_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let byte_val = args.get(1)?.as_i32()?;
                Some(self.fos_write_slice(recv_id, &[byte_val as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.fos_write_slice(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.fos_write_slice(recv_id, &bytes)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::FileOutputStream { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn fos_write_slice(&mut self, recv_id: ObjId, data: &[u8]) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let (path, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::FileOutputStream { path, closed }) => (path.clone(), *closed),
            _ => return refuse(Reason::Unmodelled, "not a FileOutputStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "FileOutputStream closed",
            );
        }
        if let Some(sb) = &mut self.sandbox {
            if let Err(r) = sb.vfs.write_bytes(&path, data, true) {
                if r.reason == Reason::Throws {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some(r.detail),
                        "FileOutputStream write failed",
                    );
                }
                return Err(r);
            }
        }
        Ok(None)
    }

    fn read_byte_array_slice(
        &mut self,
        arr_arg: &EvalValue,
        off_opt: Option<i32>,
        len_opt: Option<i32>,
    ) -> EvalResult<Vec<u8>> {
        let Some(arr) = self.heap.array_of(arr_arg)? else {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "null byte[] argument",
            );
        };
        let ArrData::B(bytes) = &arr.data else {
            return refuse(Reason::Unmodelled, "expected byte[]");
        };
        let total = bytes.len();
        let (start, end) = match (off_opt, len_opt) {
            (None, None) => (0, total),
            (Some(off), Some(len)) => {
                if off < 0 || len < 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "negative offset or length",
                    );
                }
                let s = off as usize;
                let l = len as usize;
                let Some(e) = s.checked_add(l) else {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "offset + length overflow",
                    );
                };
                if e > total {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "range out of bounds",
                    );
                }
                (s, e)
            }
            _ => return refuse(Reason::Unmodelled, "invalid byte[] range"),
        };
        let slice = bytes
            .get(start..end)
            .ok_or(Refusal::new(Reason::Unmodelled, "byte[] slice"))?;
        let out: Vec<u8> = slice.iter().map(|&b| b as u8).collect();
        self.charge(out.len() as u64)?;
        Ok(out)
    }

    // =========================================================================
    // java.io.FileInputStream
    // =========================================================================

    fn handle_file_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "FileInputStream.<init> receiver",
        ))?;
        if !matches!(desc, "(Ljava/lang/String;)V" | "(Ljava/io/File;)V") {
            return refuse(Reason::Unmodelled, "FileInputStream constructor");
        }
        let path_arg = args.get(1).cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "FileInputStream.<init> path",
        ))?;
        let raw_path = self.read_path_arg(&path_arg, "FileInputStream(null)")?;
        let norm = self.resolve_vfs_path(&raw_path);
        let Some(data) = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&norm)) else {
            return self.throw_runtime(
                "Ljava/io/FileNotFoundException;",
                Some(&norm),
                "FileInputStream not found",
            );
        };
        self.init_android_obj(
            &recv,
            "Ljava/io/FileInputStream;",
            AndroidObj::FileInputStream {
                data,
                pos: 0,
                closed: false,
            },
        )?;
        Ok(None)
    }

    fn handle_buffered_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "BufferedInputStream.<init> receiver");
        };
        if !matches!(
            desc,
            "(Ljava/io/InputStream;)V" | "(Ljava/io/InputStream;I)V"
        ) {
            return refuse(Reason::Unmodelled, "BufferedInputStream constructor");
        }
        if desc == "(Ljava/io/InputStream;I)V" {
            if let Some(EvalValue::I32(sz)) = args.get(2) {
                if *sz <= 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("Buffer size <= 0"),
                        "BufferedInputStream size",
                    );
                }
            }
        }
        let Some(inner) = args.get(1) else {
            return refuse(Reason::Unmodelled, "BufferedInputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null InputStream"),
                "BufferedInputStream(null)",
            );
        }
        let EvalValue::Ref(inner_id) = inner else {
            return refuse(Reason::Unmodelled, "BufferedInputStream inner stream");
        };
        let (data, pos) = if let Some(AndroidObj::FileInputStream { data, pos, closed }) =
            self.android_obj_by_id(*inner_id).cloned()
        {
            if closed {
                (Rc::from(Vec::<u8>::new()), 0)
            } else {
                (data, pos)
            }
        } else if let Some(Obj::ByteArrayStream { bytes, pos }) = self.heap.get(*inner_id) {
            (Rc::clone(bytes), *pos)
        } else {
            return refuse(
                Reason::Unmodelled,
                "BufferedInputStream unsupported inner stream",
            );
        };
        self.init_android_obj(
            &recv,
            "Ljava/io/BufferedInputStream;",
            AndroidObj::FileInputStream {
                data,
                pos,
                closed: false,
            },
        )?;
        Ok(None)
    }

    fn handle_buffered_output_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "BufferedOutputStream.<init> receiver");
        };
        if !matches!(
            desc,
            "(Ljava/io/OutputStream;)V" | "(Ljava/io/OutputStream;I)V"
        ) {
            return refuse(Reason::Unmodelled, "BufferedOutputStream constructor");
        }
        let Some(inner) = args.get(1) else {
            return refuse(Reason::Unmodelled, "BufferedOutputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null OutputStream"),
                "BufferedOutputStream(null)",
            );
        }
        let EvalValue::Ref(inner_id) = inner else {
            return refuse(Reason::Unmodelled, "BufferedOutputStream inner stream");
        };
        match self.android_obj_by_id(*inner_id).cloned() {
            Some(AndroidObj::FileOutputStream { path, closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::FileOutputStream { path, closed },
                )?;
                Ok(None)
            }
            Some(AndroidObj::HttpReqStream { conn_id, closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::HttpReqStream { conn_id, closed },
                )?;
                Ok(None)
            }
            Some(AndroidObj::SocketOutStream { socket_id, closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::SocketOutStream { socket_id, closed },
                )?;
                Ok(None)
            }
            Some(AndroidObj::SinkOutputStream { closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::SinkOutputStream { closed },
                )?;
                Ok(None)
            }
            _ => refuse(
                Reason::Unmodelled,
                "BufferedOutputStream unsupported inner stream",
            ),
        }
    }

    // -----------------------------------------------------------------------
    // java.nio.file.Path / Files & java.util.ArrayList & Arrays.sort(Object[])
    // -----------------------------------------------------------------------

    fn read_nio_path_arg(&self, val: &EvalValue) -> EvalResult<Option<String>> {
        if val.is_null() {
            return Ok(None);
        }
        if let EvalValue::Ref(id) = val {
            if let Some(AndroidObj::Path(p)) = self.android_obj_by_id(*id) {
                return Ok(Some(p.clone()));
            }
        }
        refuse(Reason::Unmodelled, "expected java.nio.file.Path")
    }

    fn try_nio_path_call(
        &mut self,
        path: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("toString", "()Ljava/lang/String;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| self.alloc_str(&p).map(Some)))
            }
            ("toFile", "()Ljava/io/File;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(p))
                        .map(Some)
                }))
            }
            ("toAbsolutePath" | "normalize", "()Ljava/nio/file/Path;") => {
                let abs = self.resolve_vfs_path(path);
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/nio/file/Path;", AndroidObj::Path(abs))
                        .map(Some)
                }))
            }
            _ => None,
        }
    }

    fn handle_files_read_all_bytes(
        &mut self,
        path_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(p) = self.read_nio_path_arg(path_arg)? else {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("Files.readAllBytes(null)"),
                "Files.readAllBytes(null)",
            );
        };
        let Some(data) = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&p)) else {
            return self.throw_runtime(
                "Ljava/nio/file/NoSuchFileException;",
                Some(&p),
                "Files.readAllBytes not found",
            );
        };
        self.charge(data.len() as u64)?;
        let signed: Vec<i8> = data.iter().map(|&b| b as i8).collect();
        self.heap.array("[B", ArrData::B(signed)).map(Some)
    }

    fn try_sandbox_arrays_sort_objects(
        &mut self,
        arr_arg: &EvalValue,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if arr_arg.is_null() {
            return Some(self.charge(1).and_then(|()| {
                self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("Arrays.sort(null)"),
                    "Arrays.sort(null)",
                )
            }));
        }
        let EvalValue::Ref(id) = arr_arg else {
            return None;
        };
        let items: Vec<EvalValue> = match self.heap.get(*id) {
            Some(Obj::Array(a)) => match &a.data {
                ArrData::L(v) => v.clone(),
                _ => return None,
            },
            _ => return None,
        };
        if items.len() <= 1 {
            return Some(self.charge(1).map(|()| None));
        }
        // Support sorting File[] / String[] by canonical key.
        let mut keyed: Vec<(String, EvalValue)> = Vec::with_capacity(items.len());
        for item in &items {
            if let EvalValue::Ref(eid) = item {
                if let Some(AndroidObj::File(p)) = self.android_obj_by_id(*eid) {
                    keyed.push((self.resolve_vfs_path(p), item.clone()));
                    continue;
                }
                if let Some(Obj::Str(u)) = self.heap.get(*eid) {
                    keyed.push((String::from_utf16_lossy(u), item.clone()));
                    continue;
                }
            }
            return None;
        }
        Some((|| {
            self.charge(keyed.len() as u64)?;
            keyed.sort_by(|a, b| a.0.cmp(&b.0));
            let sorted: Vec<EvalValue> = keyed.into_iter().map(|(_, v)| v).collect();
            let arr = self.heap.array_mut(arr_arg)?;
            if let ArrData::L(dst) = &mut arr.data {
                *dst = sorted;
            }
            Ok(None)
        })())
    }

    fn handle_array_list_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "ArrayList.<init> receiver");
        };
        let mut items = Vec::new();
        match desc {
            "()V" => {}
            "(I)V" => {
                if let Some(EvalValue::I32(cap)) = args.get(1) {
                    if *cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Illegal Capacity"),
                            "ArrayList negative capacity",
                        );
                    }
                }
            }
            "(Ljava/util/Collection;)V" => {
                let Some(coll) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "ArrayList(Collection) arg");
                };
                if coll.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Collection"),
                        "ArrayList(null)",
                    );
                }
                if let EvalValue::Ref(cid) = coll {
                    match self.android_obj_by_id(*cid).cloned() {
                        Some(AndroidObj::ArrayList(src) | AndroidObj::HashSet { items: src }) => {
                            self.charge(src.len() as u64)?;
                            items = src;
                        }
                        _ => {
                            return refuse(Reason::Unmodelled, "ArrayList(Collection) unsupported");
                        }
                    }
                } else {
                    return refuse(Reason::Unmodelled, "ArrayList(Collection) unsupported");
                }
            }
            _ => return refuse(Reason::Unmodelled, "ArrayList constructor"),
        }
        self.init_android_obj(&recv, "Ljava/util/ArrayList;", AndroidObj::ArrayList(items))?;
        Ok(None)
    }

    fn handle_linked_list_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "LinkedList.<init> receiver");
        };
        let mut items = Vec::new();
        match desc {
            "()V" => {}
            "(Ljava/util/Collection;)V" => {
                let Some(coll) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "LinkedList(Collection) arg");
                };
                if coll.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Collection"),
                        "LinkedList(null)",
                    );
                }
                if let EvalValue::Ref(cid) = coll {
                    match self.android_obj_by_id(*cid).cloned() {
                        Some(AndroidObj::ArrayList(src) | AndroidObj::HashSet { items: src }) => {
                            self.charge(src.len() as u64)?;
                            items = src;
                        }
                        _ => {
                            return refuse(
                                Reason::Unmodelled,
                                "LinkedList(Collection) unsupported",
                            );
                        }
                    }
                } else {
                    return refuse(Reason::Unmodelled, "LinkedList(Collection) unsupported");
                }
            }
            _ => return refuse(Reason::Unmodelled, "LinkedList constructor"),
        }
        self.init_android_obj(
            &recv,
            "Ljava/util/LinkedList;",
            AndroidObj::ArrayList(items),
        )?;
        Ok(None)
    }

    fn try_array_list_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const MAX_LIST_ITEMS: usize = 65_536;
        match (name, desc) {
            ("add", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "ArrayList item limit exceeded");
                        }
                        items.push(val);
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("add", "(ILjava/lang/Object;)V") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => return refuse(Reason::Unmodelled, "not an ArrayList"),
                    };
                    if idx < 0 || (idx as usize) > len {
                        return self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.add index",
                        );
                    }
                    if len >= MAX_LIST_ITEMS {
                        return refuse(Reason::Budget, "ArrayList item limit exceeded");
                    }
                    let shift = len.saturating_sub(idx as usize);
                    self.charge(shift as u64)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        items.insert(idx as usize, val);
                    }
                    Ok(None)
                })())
            }
            ("get", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let got = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) if idx >= 0 => {
                            items.get(idx as usize).cloned()
                        }
                        _ => None,
                    };
                    match got {
                        Some(v) => Ok(Some(v)),
                        None => self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.get index",
                        ),
                    }
                })())
            }
            ("set", "(ILjava/lang/Object;)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not an ArrayList");
                    };
                    let Some(slot) = (idx >= 0).then(|| items.get_mut(idx as usize)).flatten()
                    else {
                        return self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.set index",
                        );
                    };
                    let old = std::mem::replace(slot, val);
                    Ok(Some(old))
                })())
            }
            ("remove", "(I)Ljava/lang/Object;") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => return refuse(Reason::Unmodelled, "not an ArrayList"),
                    };
                    if idx < 0 || (idx as usize) >= len {
                        return self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            Some("ArrayList index out of bounds"),
                            "ArrayList.remove index",
                        );
                    }
                    let shift = len.saturating_sub((idx as usize).saturating_add(1));
                    self.charge(shift as u64)?;
                    let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not an ArrayList");
                    };
                    let old = items.remove(idx as usize);
                    Ok(Some(old))
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id) {
                    items.clear();
                }
                Ok(None)
            })()),
            ("toArray", "()[Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let items = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.clone(),
                    _ => Vec::new(),
                };
                self.charge(items.len() as u64)?;
                self.heap
                    .array("[Ljava/lang/Object;", ArrData::L(items))
                    .map(Some)
            })()),
            ("toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;") => {
                let dst_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if dst_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("toArray(null)"),
                            "ArrayList.toArray(null)",
                        );
                    }
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let EvalValue::Ref(dst_id) = dst_arg else {
                        return refuse(Reason::Unmodelled, "ArrayList.toArray target");
                    };
                    let (dst_ty, dst_len) = match self.heap.get(dst_id) {
                        Some(Obj::Array(a)) => (a.ty.clone(), a.data.len()),
                        _ => return refuse(Reason::Unmodelled, "ArrayList.toArray non-array"),
                    };
                    if dst_len >= items.len() {
                        let arr = self.heap.array_mut(&dst_arg)?;
                        if let ArrData::L(dst) = &mut arr.data {
                            for (slot, v) in dst.iter_mut().zip(items.iter()) {
                                *slot = v.clone();
                            }
                            if let Some(term) = dst.get_mut(items.len()) {
                                *term = EvalValue::Null;
                            }
                        }
                        Ok(Some(dst_arg))
                    } else {
                        self.heap.array(&dst_ty, ArrData::L(items)).map(Some)
                    }
                })())
            }
            ("iterator", "()Ljava/util/Iterator;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/util/Iterator;",
                    AndroidObj::ListIter {
                        list_id: recv_id,
                        idx: 0,
                    },
                )
                .map(Some)
            })),
            ("contains", "(Ljava/lang/Object;)Z") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let found = items.iter().any(|x| self.sandbox_value_eq(x, &needle));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("indexOf", "(Ljava/lang/Object;)I") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let pos = items
                        .iter()
                        .position(|x| self.sandbox_value_eq(x, &needle))
                        .map_or(-1, |i| i as i32);
                    Ok(Some(EvalValue::I32(pos)))
                })())
            }
            ("lastIndexOf", "(Ljava/lang/Object;)I") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let pos = items
                        .iter()
                        .rposition(|x| self.sandbox_value_eq(x, &needle))
                        .map_or(-1, |i| i as i32);
                    Ok(Some(EvalValue::I32(pos)))
                })())
            }
            ("remove", "(Ljava/lang/Object;)Z") => {
                let needle = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.clone(),
                        _ => return Ok(Some(EvalValue::boolean(false))),
                    };
                    self.charge(items.len() as u64)?;
                    let pos = items.iter().position(|x| self.sandbox_value_eq(x, &needle));
                    if let Some(idx) = pos {
                        if let Some(AndroidObj::ArrayList(list)) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            list.remove(idx);
                        }
                        Ok(Some(EvalValue::boolean(true)))
                    } else {
                        Ok(Some(EvalValue::boolean(false)))
                    }
                })())
            }
            ("addAll", "(Ljava/util/Collection;)Z") => {
                let coll = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if coll.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("addAll(null)"),
                            "List.addAll(null)",
                        );
                    }
                    let extra = self.read_sandbox_collection_items(&coll)?;
                    self.charge(extra.len() as u64)?;
                    if extra.is_empty() {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not an ArrayList");
                    };
                    if items.len().saturating_add(extra.len()) > MAX_LIST_ITEMS {
                        return refuse(Reason::Budget, "ArrayList item limit exceeded");
                    }
                    items.extend(extra);
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            // LinkedList / Deque / Queue operations
            ("addFirst" | "push", "(Ljava/lang/Object;)V") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => 0,
                    };
                    self.charge(1u64.saturating_add(len as u64))?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.insert(0, val);
                    }
                    Ok(None)
                })())
            }
            ("addLast", "(Ljava/lang/Object;)V") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.push(val);
                    }
                    Ok(None)
                })())
            }
            ("offer" | "offerLast", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.push(val);
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("offerFirst", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ArrayList(items)) => items.len(),
                        _ => 0,
                    };
                    self.charge(1u64.saturating_add(len as u64))?;
                    if let Some(AndroidObj::ArrayList(items)) = self.android_obj_by_id_mut(recv_id)
                    {
                        if items.len() >= MAX_LIST_ITEMS {
                            return refuse(Reason::Budget, "LinkedList item limit exceeded");
                        }
                        items.insert(0, val);
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("removeFirst" | "pop" | "remove", "()Ljava/lang/Object;") => Some((|| {
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len(),
                    _ => 0,
                };
                self.charge(1u64.saturating_add(len as u64))?;
                let removed = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) if !items.is_empty() => {
                        Some(items.remove(0))
                    }
                    _ => None,
                };
                match removed {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.removeFirst empty",
                    ),
                }
            })()),
            ("removeLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let removed = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.pop(),
                    _ => None,
                };
                match removed {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.removeLast empty",
                    ),
                }
            })()),
            ("getFirst" | "element", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let first = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.first().cloned(),
                    _ => None,
                };
                match first {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.getFirst empty",
                    ),
                }
            })()),
            ("getLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let last = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.last().cloned(),
                    _ => None,
                };
                match last {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("LinkedList is empty"),
                        "LinkedList.getLast empty",
                    ),
                }
            })()),
            ("peek" | "peekFirst", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let first = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.first().cloned(),
                    _ => None,
                };
                Ok(Some(first.unwrap_or(EvalValue::Null)))
            })()),
            ("peekLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let last = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.last().cloned(),
                    _ => None,
                };
                Ok(Some(last.unwrap_or(EvalValue::Null)))
            })()),
            ("poll" | "pollFirst", "()Ljava/lang/Object;") => Some((|| {
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len(),
                    _ => 0,
                };
                self.charge(1u64.saturating_add(len as u64))?;
                let first = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) if !items.is_empty() => {
                        Some(items.remove(0))
                    }
                    _ => None,
                };
                Ok(Some(first.unwrap_or(EvalValue::Null)))
            })()),
            ("pollLast", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let last = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::ArrayList(items)) => items.pop(),
                    _ => None,
                };
                Ok(Some(last.unwrap_or(EvalValue::Null)))
            })()),
            _ => None,
        }
    }

    fn try_list_iter_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let Some(AndroidObj::ListIter { list_id, idx }) = self.android_obj_by_id(recv_id).cloned()
        else {
            return None;
        };
        match (name, desc) {
            ("hasNext", "()Z") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(list_id) {
                    Some(AndroidObj::ArrayList(items)) => items.len(),
                    _ => 0,
                };
                Ok(Some(EvalValue::boolean(idx < len)))
            })()),
            ("next", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let item = match self.android_obj_by_id(list_id) {
                    Some(AndroidObj::ArrayList(items)) => items.get(idx).cloned(),
                    _ => None,
                };
                match item {
                    Some(v) => {
                        if let Some(AndroidObj::ListIter { idx: cur, .. }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            *cur = idx + 1;
                        }
                        Ok(Some(v))
                    }
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("iterator exhausted"),
                        "Iterator.next",
                    ),
                }
            })()),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // Pure-Rust Sandbox Collections (HashMap, LinkedHashMap, HashSet,
    // LinkedHashSet, Map$Entry, CollectionIter, Collections.*, Arrays.asList)
    // -----------------------------------------------------------------------

    pub(crate) fn sandbox_value_eq(&self, a: &EvalValue, b: &EvalValue) -> bool {
        match (a, b) {
            (EvalValue::Null, EvalValue::Null) => true,
            (EvalValue::I32(x), EvalValue::I32(y)) => x == y,
            (EvalValue::I64(x), EvalValue::I64(y)) => x == y,
            (EvalValue::Class(x), EvalValue::Class(y)) => x == y,
            (EvalValue::Ref(id1), EvalValue::Ref(id2)) => {
                if id1 == id2 {
                    return true;
                }
                match (self.heap.get(*id1), self.heap.get(*id2)) {
                    (Some(Obj::Str(u1)), Some(Obj::Str(u2))) => u1 == u2,
                    (Some(Obj::Boxed(k1, b1)), Some(Obj::Boxed(k2, b2))) => k1 == k2 && b1 == b2,
                    (Some(Obj::Locale(l1)), Some(Obj::Locale(l2))) => l1 == l2,
                    (Some(Obj::Charset(c1)), Some(Obj::Charset(c2))) => c1 == c2,
                    (Some(Obj::Scratch(_)), Some(Obj::Scratch(_))) => {
                        match (self.android_obj_by_id(*id1), self.android_obj_by_id(*id2)) {
                            (Some(AndroidObj::File(x)), Some(AndroidObj::File(y)))
                            | (Some(AndroidObj::Path(x)), Some(AndroidObj::Path(y)))
                            | (Some(AndroidObj::Uri(x)), Some(AndroidObj::Uri(y)))
                            | (Some(AndroidObj::Url(x)), Some(AndroidObj::Url(y)))
                            | (
                                Some(AndroidObj::InetAddr { ip: x, .. }),
                                Some(AndroidObj::InetAddr { ip: y, .. }),
                            ) => x == y,
                            (Some(AndroidObj::Signature(x)), Some(AndroidObj::Signature(y))) => {
                                x == y
                            }
                            (Some(AndroidObj::JsonNull), Some(AndroidObj::JsonNull)) => true,
                            (Some(AndroidObj::Packer(x)), Some(AndroidObj::Packer(y))) => {
                                self.packer_object_equals(x, y).unwrap_or(false)
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    pub(crate) fn read_sandbox_collection_items(
        &self,
        coll: &EvalValue,
    ) -> EvalResult<Vec<EvalValue>> {
        let EvalValue::Ref(cid) = coll else {
            return refuse(Reason::Unmodelled, "unsupported Collection argument");
        };
        match self.android_obj_by_id(*cid) {
            Some(AndroidObj::ArrayList(items) | AndroidObj::HashSet { items }) => Ok(items.clone()),
            _ => refuse(Reason::Unmodelled, "unsupported Collection argument"),
        }
    }

    fn handle_arrays_as_list(&mut self, arr_arg: &EvalValue) -> EvalResult<Option<EvalValue>> {
        const MAX_COLLECTION_ITEMS: usize = 65_536;
        self.charge(1)?;
        if arr_arg.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("Arrays.asList(null)"),
                "Arrays.asList(null)",
            );
        }
        let items = {
            let Some(arr) = self.heap.array_of(arr_arg)? else {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("Arrays.asList(null)"),
                    "Arrays.asList(null)",
                );
            };
            let ArrData::L(elems) = &arr.data else {
                return refuse(Reason::Unmodelled, "Arrays.asList non-object array");
            };
            if elems.len() > MAX_COLLECTION_ITEMS {
                return refuse(Reason::Budget, "Arrays.asList item limit exceeded");
            }
            elems.clone()
        };
        self.charge(items.len() as u64)?;
        self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(items))
            .map(Some)
    }

    fn try_collections_static_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("emptyList", "()Ljava/util/List;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(Vec::new()))
                    .map(Some)
            })),
            ("emptyMap", "()Ljava/util/Map;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/util/HashMap;",
                    AndroidObj::HashMap {
                        entries: Vec::new(),
                    },
                )
                .map(Some)
            })),
            ("emptySet", "()Ljava/util/Set;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/util/HashSet;",
                    AndroidObj::HashSet { items: Vec::new() },
                )
                .map(Some)
            })),
            ("singletonList", "(Ljava/lang/Object;)Ljava/util/List;") => {
                let item = args.first()?.clone();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/util/ArrayList;",
                        AndroidObj::ArrayList(vec![item]),
                    )
                    .map(Some)
                }))
            }
            ("singleton", "(Ljava/lang/Object;)Ljava/util/Set;") => {
                let item = args.first()?.clone();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/util/HashSet;",
                        AndroidObj::HashSet { items: vec![item] },
                    )
                    .map(Some)
                }))
            }
            ("singletonMap", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;") => {
                let k = args.first()?.clone();
                let v = args.get(1)?.clone();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/util/HashMap;",
                        AndroidObj::HashMap {
                            entries: vec![(k, v)],
                        },
                    )
                    .map(Some)
                }))
            }
            ("unmodifiableList" | "synchronizedList", "(Ljava/util/List;)Ljava/util/List;")
            | ("unmodifiableMap" | "synchronizedMap", "(Ljava/util/Map;)Ljava/util/Map;")
            | ("unmodifiableSet" | "synchronizedSet", "(Ljava/util/Set;)Ljava/util/Set;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    if arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("null collection"),
                            "Collections wrapper(null)",
                        );
                    }
                    Ok(Some(arg))
                })())
            }
            _ => None,
        }
    }

    fn handle_hash_map_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        const MAX_MAP_ENTRIES: usize = 65_536;
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "HashMap.<init> receiver");
        };
        let mut entries = Vec::new();
        match desc {
            "()V" => {}
            "(I)V" | "(IF)V" | "(IFZ)V" => {
                if let Some(EvalValue::I32(cap)) = args.get(1) {
                    if *cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Illegal initial capacity"),
                            "HashMap negative capacity",
                        );
                    }
                }
            }
            "(Ljava/util/Map;)V" => {
                let Some(src) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "HashMap(Map) arg");
                };
                if src.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Map"),
                        "HashMap(null)",
                    );
                }
                if let EvalValue::Ref(mid) = src {
                    if let Some(AndroidObj::HashMap {
                        entries: src_entries,
                    }) = self.android_obj_by_id(*mid).cloned()
                    {
                        if src_entries.len() > MAX_MAP_ENTRIES {
                            return refuse(Reason::Budget, "HashMap entry limit exceeded");
                        }
                        self.charge(src_entries.len() as u64)?;
                        entries = src_entries;
                    } else {
                        return refuse(Reason::Unmodelled, "HashMap(Map) unsupported");
                    }
                } else {
                    return refuse(Reason::Unmodelled, "HashMap(Map) unsupported");
                }
            }
            _ => return refuse(Reason::Unmodelled, "HashMap constructor"),
        }
        self.init_android_obj(&recv, class, AndroidObj::HashMap { entries })?;
        Ok(None)
    }

    fn try_hash_map_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const MAX_MAP_ENTRIES: usize = 65_536;
        match (name, desc) {
            ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a HashMap"),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    let existing_idx = entries_snapshot
                        .iter()
                        .position(|(k, _)| self.sandbox_value_eq(k, &key));
                    if let Some(idx) = existing_idx {
                        let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashMap");
                        };
                        let old = entries
                            .get_mut(idx)
                            .map_or(EvalValue::Null, |slot| std::mem::replace(&mut slot.1, val));
                        Ok(Some(old))
                    } else {
                        let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashMap");
                        };
                        if entries.len() >= MAX_MAP_ENTRIES {
                            return refuse(Reason::Budget, "HashMap entry limit exceeded");
                        }
                        entries.push((key, val));
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            ("putIfAbsent", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a HashMap"),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    if let Some(idx) = entries_snapshot
                        .iter()
                        .position(|(k, _)| self.sandbox_value_eq(k, &key))
                    {
                        let cur = entries_snapshot
                            .get(idx)
                            .map_or(EvalValue::Null, |(_, v)| v.clone());
                        if !cur.is_null() {
                            return Ok(Some(cur));
                        }
                        if let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            if let Some(slot) = entries.get_mut(idx) {
                                slot.1 = val;
                            }
                        }
                        return Ok(Some(EvalValue::Null));
                    }
                    let Some(AndroidObj::HashMap { entries }) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not a HashMap");
                    };
                    if entries.len() >= MAX_MAP_ENTRIES {
                        return refuse(Reason::Budget, "HashMap entry limit exceeded");
                    }
                    entries.push((key, val));
                    Ok(Some(EvalValue::Null))
                })())
            }
            ("putAll", "(Ljava/util/Map;)V") => {
                let src = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if src.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("putAll(null)"),
                            "HashMap.putAll(null)",
                        );
                    }
                    let EvalValue::Ref(src_id) = src else {
                        return refuse(Reason::Unmodelled, "HashMap.putAll unsupported");
                    };
                    let Some(AndroidObj::HashMap {
                        entries: src_entries,
                    }) = self.android_obj_by_id(src_id).cloned()
                    else {
                        return refuse(Reason::Unmodelled, "HashMap.putAll unsupported");
                    };
                    for (k, v) in src_entries {
                        let cur_entries = match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::HashMap { entries }) => entries.clone(),
                            _ => return refuse(Reason::Unmodelled, "not a HashMap"),
                        };
                        self.charge(1u64.saturating_add(cur_entries.len() as u64))?;
                        let pos = cur_entries
                            .iter()
                            .position(|(ek, _)| self.sandbox_value_eq(ek, &k));
                        let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashMap");
                        };
                        if let Some(idx) = pos {
                            if let Some(slot) = entries.get_mut(idx) {
                                slot.1 = v;
                            }
                        } else {
                            if entries.len() >= MAX_MAP_ENTRIES {
                                return refuse(Reason::Budget, "HashMap entry limit exceeded");
                            }
                            entries.push((k, v));
                        }
                    }
                    Ok(None)
                })())
            }
            ("get", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let val = entries
                        .iter()
                        .find(|(k, _)| self.sandbox_value_eq(k, &key))
                        .map_or(EvalValue::Null, |(_, v)| v.clone());
                    Ok(Some(val))
                })())
            }
            ("getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                let default_val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let val = entries
                        .iter()
                        .find(|(k, _)| self.sandbox_value_eq(k, &key))
                        .map_or(default_val, |(_, v)| v.clone());
                    Ok(Some(val))
                })())
            }
            ("containsKey", "(Ljava/lang/Object;)Z") => {
                let key = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let found = entries.iter().any(|(k, _)| self.sandbox_value_eq(k, &key));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("containsValue", "(Ljava/lang/Object;)Z") => {
                let target = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries.len() as u64)?;
                    let found = entries
                        .iter()
                        .any(|(_, v)| self.sandbox_value_eq(v, &target));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("remove", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    let pos = entries_snapshot
                        .iter()
                        .position(|(k, _)| self.sandbox_value_eq(k, &key));
                    if let Some(idx) = pos {
                        let old = match self.android_obj_by_id_mut(recv_id) {
                            Some(AndroidObj::HashMap { entries }) if idx < entries.len() => {
                                entries.remove(idx).1
                            }
                            _ => EvalValue::Null,
                        };
                        Ok(Some(old))
                    } else {
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            ("remove", "(Ljava/lang/Object;Ljava/lang/Object;)Z") => {
                let key = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entries_snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashMap { entries }) => entries.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(entries_snapshot.len() as u64)?;
                    let pos = entries_snapshot.iter().position(|(k, v)| {
                        self.sandbox_value_eq(k, &key) && self.sandbox_value_eq(v, &val)
                    });
                    if let Some(idx) = pos {
                        if let Some(AndroidObj::HashMap { entries }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            if idx < entries.len() {
                                entries.remove(idx);
                            }
                        }
                        Ok(Some(EvalValue::boolean(true)))
                    } else {
                        Ok(Some(EvalValue::boolean(false)))
                    }
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => entries.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => entries.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::HashMap { entries }) = self.android_obj_by_id_mut(recv_id) {
                    entries.clear();
                }
                Ok(None)
            })()),
            ("keySet", "()Ljava/util/Set;") => Some((|| {
                self.charge(1)?;
                let keys: Vec<EvalValue> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => {
                        entries.iter().map(|(k, _)| k.clone()).collect()
                    }
                    _ => Vec::new(),
                };
                self.charge(keys.len() as u64)?;
                self.alloc_android_obj(
                    "Ljava/util/LinkedHashSet;",
                    AndroidObj::HashSet { items: keys },
                )
                .map(Some)
            })()),
            ("values", "()Ljava/util/Collection;") => Some((|| {
                self.charge(1)?;
                let vals: Vec<EvalValue> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => {
                        entries.iter().map(|(_, v)| v.clone()).collect()
                    }
                    _ => Vec::new(),
                };
                self.charge(vals.len() as u64)?;
                self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(vals))
                    .map(Some)
            })()),
            ("entrySet", "()Ljava/util/Set;") => Some((|| {
                self.charge(1)?;
                let entries = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashMap { entries }) => entries.clone(),
                    _ => Vec::new(),
                };
                self.charge(entries.len() as u64)?;
                let mut entry_objs = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    let obj = self.alloc_android_obj(
                        "Ljava/util/Map$Entry;",
                        AndroidObj::MapEntry {
                            map_id: Some(recv_id),
                            key,
                            value,
                        },
                    )?;
                    entry_objs.push(obj);
                }
                self.alloc_android_obj(
                    "Ljava/util/LinkedHashSet;",
                    AndroidObj::HashSet { items: entry_objs },
                )
                .map(Some)
            })()),
            _ => None,
        }
    }

    fn try_map_entry_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getKey", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let key = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::MapEntry { key, .. }) => key.clone(),
                    _ => EvalValue::Null,
                };
                Ok(Some(key))
            })()),
            ("getValue", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let val = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::MapEntry { value, .. }) => value.clone(),
                    _ => EvalValue::Null,
                };
                Ok(Some(val))
            })()),
            ("setValue", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                let new_val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let (map_id, key, old_val) = match self.android_obj_by_id_mut(recv_id) {
                        Some(AndroidObj::MapEntry { map_id, key, value }) => {
                            let old = std::mem::replace(value, new_val.clone());
                            (*map_id, key.clone(), old)
                        }
                        _ => return refuse(Reason::Unmodelled, "not a Map.Entry"),
                    };
                    if let Some(mid) = map_id {
                        let entries_snapshot = match self.android_obj_by_id(mid) {
                            Some(AndroidObj::HashMap { entries }) => entries.clone(),
                            _ => Vec::new(),
                        };
                        self.charge(entries_snapshot.len() as u64)?;
                        if let Some(idx) = entries_snapshot
                            .iter()
                            .position(|(k, _)| self.sandbox_value_eq(k, &key))
                        {
                            if let Some(AndroidObj::HashMap { entries }) =
                                self.android_obj_by_id_mut(mid)
                            {
                                if let Some(slot) = entries.get_mut(idx) {
                                    slot.1 = new_val;
                                }
                            }
                        }
                    }
                    Ok(Some(old_val))
                })())
            }
            _ => None,
        }
    }

    fn handle_hash_set_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        const MAX_SET_ITEMS: usize = 65_536;
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "HashSet.<init> receiver");
        };
        let mut items: Vec<EvalValue> = Vec::new();
        match desc {
            "()V" => {}
            "(I)V" | "(IF)V" => {
                if let Some(EvalValue::I32(cap)) = args.get(1) {
                    if *cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Illegal initial capacity"),
                            "HashSet negative capacity",
                        );
                    }
                }
            }
            "(Ljava/util/Collection;)V" => {
                let Some(coll) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "HashSet(Collection) arg");
                };
                if coll.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null Collection"),
                        "HashSet(null)",
                    );
                }
                let src = self.read_sandbox_collection_items(coll)?;
                for item in src {
                    self.charge(1u64.saturating_add(items.len() as u64))?;
                    if !items
                        .iter()
                        .any(|existing| self.sandbox_value_eq(existing, &item))
                    {
                        if items.len() >= MAX_SET_ITEMS {
                            return refuse(Reason::Budget, "HashSet item limit exceeded");
                        }
                        items.push(item);
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "HashSet constructor"),
        }
        self.init_android_obj(&recv, class, AndroidObj::HashSet { items })?;
        Ok(None)
    }

    fn try_hash_set_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const MAX_SET_ITEMS: usize = 65_536;
        match (name, desc) {
            ("add", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a HashSet"),
                    };
                    self.charge(snapshot.len() as u64)?;
                    if snapshot.iter().any(|x| self.sandbox_value_eq(x, &val)) {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    let Some(AndroidObj::HashSet { items }) = self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not a HashSet");
                    };
                    if items.len() >= MAX_SET_ITEMS {
                        return refuse(Reason::Budget, "HashSet item limit exceeded");
                    }
                    items.push(val);
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("addAll", "(Ljava/util/Collection;)Z") => {
                let coll = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if coll.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("addAll(null)"),
                            "HashSet.addAll(null)",
                        );
                    }
                    let extra = self.read_sandbox_collection_items(&coll)?;
                    let mut changed = false;
                    for val in extra {
                        let snapshot = match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::HashSet { items }) => items.clone(),
                            _ => return refuse(Reason::Unmodelled, "not a HashSet"),
                        };
                        self.charge(1u64.saturating_add(snapshot.len() as u64))?;
                        if snapshot.iter().any(|x| self.sandbox_value_eq(x, &val)) {
                            continue;
                        }
                        let Some(AndroidObj::HashSet { items }) =
                            self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a HashSet");
                        };
                        if items.len() >= MAX_SET_ITEMS {
                            return refuse(Reason::Budget, "HashSet item limit exceeded");
                        }
                        items.push(val);
                        changed = true;
                    }
                    Ok(Some(EvalValue::boolean(changed)))
                })())
            }
            ("remove", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(snapshot.len() as u64)?;
                    let pos = snapshot.iter().position(|x| self.sandbox_value_eq(x, &val));
                    if let Some(idx) = pos {
                        if let Some(AndroidObj::HashSet { items }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            if idx < items.len() {
                                items.remove(idx);
                            }
                        }
                        Ok(Some(EvalValue::boolean(true)))
                    } else {
                        Ok(Some(EvalValue::boolean(false)))
                    }
                })())
            }
            ("contains", "(Ljava/lang/Object;)Z") => {
                let val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let snapshot = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(snapshot.len() as u64)?;
                    let found = snapshot.iter().any(|x| self.sandbox_value_eq(x, &val));
                    Ok(Some(EvalValue::boolean(found)))
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("isEmpty", "()Z") => Some((|| {
                self.charge(1)?;
                let empty = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.is_empty(),
                    _ => true,
                };
                Ok(Some(EvalValue::boolean(empty)))
            })()),
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::HashSet { items }) = self.android_obj_by_id_mut(recv_id) {
                    items.clear();
                }
                Ok(None)
            })()),
            ("iterator", "()Ljava/util/Iterator;") => Some((|| {
                self.charge(1)?;
                let items = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.clone(),
                    _ => Vec::new(),
                };
                self.charge(items.len() as u64)?;
                self.alloc_android_obj(
                    "Ljava/util/Iterator;",
                    AndroidObj::CollectionIter { items, idx: 0 },
                )
                .map(Some)
            })()),
            ("toArray", "()[Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let items = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HashSet { items }) => items.clone(),
                    _ => Vec::new(),
                };
                self.charge(items.len() as u64)?;
                self.heap
                    .array("[Ljava/lang/Object;", ArrData::L(items))
                    .map(Some)
            })()),
            ("toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;") => {
                let dst_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if dst_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("toArray(null)"),
                            "HashSet.toArray(null)",
                        );
                    }
                    let items = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HashSet { items }) => items.clone(),
                        _ => Vec::new(),
                    };
                    self.charge(items.len() as u64)?;
                    let EvalValue::Ref(dst_id) = dst_arg else {
                        return refuse(Reason::Unmodelled, "HashSet.toArray target");
                    };
                    let (dst_ty, dst_len) = match self.heap.get(dst_id) {
                        Some(Obj::Array(a)) => (a.ty.clone(), a.data.len()),
                        _ => return refuse(Reason::Unmodelled, "HashSet.toArray non-array"),
                    };
                    if dst_len >= items.len() {
                        let arr = self.heap.array_mut(&dst_arg)?;
                        if let ArrData::L(dst) = &mut arr.data {
                            for (slot, v) in dst.iter_mut().zip(items.iter()) {
                                *slot = v.clone();
                            }
                            if let Some(term) = dst.get_mut(items.len()) {
                                *term = EvalValue::Null;
                            }
                        }
                        Ok(Some(dst_arg))
                    } else {
                        self.heap.array(&dst_ty, ArrData::L(items)).map(Some)
                    }
                })())
            }
            _ => None,
        }
    }

    fn try_collection_iter_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("hasNext", "()Z") => Some((|| {
                self.charge(1)?;
                let has = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::CollectionIter { items, idx }) => *idx < items.len(),
                    _ => false,
                };
                Ok(Some(EvalValue::boolean(has)))
            })()),
            ("next", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let item = match self.android_obj_by_id_mut(recv_id) {
                    Some(AndroidObj::CollectionIter { items, idx }) => {
                        if let Some(v) = items.get(*idx).cloned() {
                            *idx += 1;
                            Some(v)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                match item {
                    Some(v) => Ok(Some(v)),
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("iterator exhausted"),
                        "Iterator.next",
                    ),
                }
            })()),
            ("remove", "()V") => Some(self.charge(1).map(|()| None)),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // Offline C2 & Process Capture Sinks (EvalMode::Sandbox ONLY — ZERO real
    // network sockets or OS subprocesses!)
    // -----------------------------------------------------------------------

    fn lookup_http_mock(&self, url: &str) -> (u16, Vec<u8>) {
        for mock in &self.policy.sandbox.http_mocks {
            if mock.url_prefix.is_empty() || url.contains(&*mock.url_prefix) {
                return (mock.status, mock.body.clone());
            }
        }
        (200, Vec::new())
    }

    fn record_or_update_http_conn(&mut self, conn_id: ObjId) {
        let Some(sb) = self.sandbox.as_mut() else {
            return;
        };
        let (url, detail, event_idx) = match sb.android.objects.get(&conn_id) {
            Some(AndroidObj::HttpConn {
                url,
                method,
                headers,
                event_idx,
                ..
            }) => {
                let detail = if headers.is_empty() {
                    method.clone()
                } else {
                    let hdrs = headers
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{method} headers={{{hdrs}}}")
                };
                (url.clone(), detail, *event_idx)
            }
            _ => return,
        };
        if let Some(idx) = event_idx {
            sb.update_event(idx, None, Some(&detail));
        } else if sb.events.len() < MAX_CAPTURED_EVENTS {
            let body_opt = match sb.android.objects.get(&conn_id) {
                Some(AndroidObj::HttpConn { req_body, .. }) if !req_body.is_empty() => {
                    Some(req_body.clone())
                }
                _ => None,
            };
            let idx = sb.record_event(EvalEventKind::HttpRequest, url, detail, body_opt);
            if let Some(AndroidObj::HttpConn {
                event_idx: slot, ..
            }) = sb.android.objects.get_mut(&conn_id)
            {
                *slot = idx;
            }
        }
    }

    fn handle_url_init(&mut self, desc: &str, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "URL.<init> receiver");
        };
        let raw_url = match desc {
            "(Ljava/lang/String;)V" => {
                let Some(spec_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "URL(String) arg");
                };
                let Some(spec) = self.read_str_opt(spec_arg)? else {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("null URL"),
                        "URL(null)",
                    );
                };
                let parsed = ParsedUri::parse(&spec);
                if parsed.scheme.is_none() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some(&format!("no protocol: {spec}")),
                        "URL missing protocol",
                    );
                }
                spec
            }
            "(Ljava/net/URL;Ljava/lang/String;)V" => {
                let Some(base_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "URL(URL, String) base");
                };
                let Some(spec_arg) = args.get(2) else {
                    return refuse(Reason::Unmodelled, "URL(URL, String) spec");
                };
                let Some(spec) = self.read_str_opt(spec_arg)? else {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("null spec"),
                        "URL(base, null)",
                    );
                };
                let base_str = if base_arg.is_null() {
                    None
                } else if let EvalValue::Ref(bid) = base_arg {
                    match self.android_obj_by_id(*bid) {
                        Some(AndroidObj::Url(u)) => Some(u.clone()),
                        _ => return refuse(Reason::Unmodelled, "URL(URL, String) base type"),
                    }
                } else {
                    return refuse(Reason::Unmodelled, "URL(URL, String) base type");
                };
                let resolved = resolve_relative_url(base_str.as_deref(), &spec);
                if ParsedUri::parse(&resolved).scheme.is_none() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some(&format!("no protocol: {resolved}")),
                        "URL missing protocol",
                    );
                }
                resolved
            }
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V" => {
                let proto = args
                    .get(1)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let host = args
                    .get(2)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let file = args
                    .get(3)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                if proto.is_empty() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("empty protocol"),
                        "URL empty protocol",
                    );
                }
                if file.is_empty() || file.starts_with('/') {
                    format!("{proto}://{host}{file}")
                } else {
                    format!("{proto}://{host}/{file}")
                }
            }
            "(Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V" => {
                let proto = args
                    .get(1)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let host = args
                    .get(2)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let port = args.get(3).and_then(EvalValue::as_i32).unwrap_or(-1);
                let file = args
                    .get(4)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                if proto.is_empty() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("empty protocol"),
                        "URL empty protocol",
                    );
                }
                let host_port = if port >= 0 {
                    format!("{host}:{port}")
                } else {
                    host
                };
                if file.is_empty() || file.starts_with('/') {
                    format!("{proto}://{host_port}{file}")
                } else {
                    format!("{proto}://{host_port}/{file}")
                }
            }
            _ => return refuse(Reason::Unmodelled, "URL constructor"),
        };
        self.init_android_obj(&recv, "Ljava/net/URL;", AndroidObj::Url(raw_url))?;
        Ok(None)
    }

    fn try_url_call(
        &mut self,
        raw: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let raw_owned = raw.to_owned();
        match (name, desc) {
            ("toExternalForm" | "toString", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&raw_owned).map(Some)),
            ),
            ("getProtocol", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let proto = ParsedUri::parse(&raw_owned)
                    .scheme
                    .unwrap_or("")
                    .to_ascii_lowercase();
                self.alloc_str(&proto).map(Some)
            })()),
            ("getHost", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let host = ParsedUri::parse(&raw_owned).host.unwrap_or("").to_owned();
                self.alloc_str(&host).map(Some)
            })()),
            ("getPort", "()I") => Some((|| {
                self.charge(1)?;
                let port = ParsedUri::parse(&raw_owned).port;
                Ok(Some(EvalValue::I32(port)))
            })()),
            ("getDefaultPort", "()I") => Some((|| {
                self.charge(1)?;
                let port = match ParsedUri::parse(&raw_owned)
                    .scheme
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("http") => 80,
                    Some("https") => 443,
                    Some("ftp") => 21,
                    _ => -1,
                };
                Ok(Some(EvalValue::I32(port)))
            })()),
            ("getPath", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let path = ParsedUri::parse(&raw_owned).path.unwrap_or("").to_owned();
                self.alloc_str(&path).map(Some)
            })()),
            ("getFile", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let parsed = ParsedUri::parse(&raw_owned);
                let path = parsed.path.unwrap_or("");
                let file = match parsed.query {
                    Some(q) => format!("{path}?{q}"),
                    None => path.to_owned(),
                };
                self.alloc_str(&file).map(Some)
            })()),
            ("getQuery", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                match ParsedUri::parse(&raw_owned).query {
                    Some(q) => self.alloc_str(q).map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("openConnection", "()Ljava/net/URLConnection;") => Some((|| {
                self.charge(1)?;
                let is_https = ParsedUri::parse(&raw_owned)
                    .scheme
                    .is_some_and(|s| s.eq_ignore_ascii_case("https"));
                let conn_cls = if is_https {
                    "Ljavax/net/ssl/HttpsURLConnection;"
                } else {
                    "Ljava/net/HttpURLConnection;"
                };
                self.alloc_android_obj(
                    conn_cls,
                    AndroidObj::HttpConn {
                        url: raw_owned,
                        method: "GET".to_owned(),
                        headers: BTreeMap::new(),
                        header_bytes: 0,
                        req_body: Vec::new(),
                        event_idx: None,
                    },
                )
                .map(Some)
            })()),
            ("openStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                let (status, body) = self.lookup_http_mock(&raw_owned);
                if let Some(sb) = self.sandbox.as_mut() {
                    sb.record_event(EvalEventKind::HttpRequest, raw_owned, "GET", None);
                }
                if status >= 400 {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some(&format!("HTTP error status {status}")),
                        "URL.openStream HTTP error",
                    );
                }
                self.charge(body.len() as u64)?;
                self.wrap_sandbox_input_stream(body).map(Some)
            })()),
            _ => None,
        }
    }

    fn try_http_conn_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("setRequestMethod", "(Ljava/lang/String;)V") => {
                let method_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let method =
                        self.read_str_req(&method_arg, "HttpURLConnection.setRequestMethod(null)")?;
                    if let Some(AndroidObj::HttpConn { method: slot, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = method;
                    }
                    Ok(None)
                })())
            }
            ("getRequestMethod", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let method = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { method, .. }) => method.clone(),
                    _ => "GET".to_owned(),
                };
                self.alloc_str(&method).map(Some)
            })()),
            ("setRequestProperty", "(Ljava/lang/String;Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key =
                        self.read_str_req(&key_arg, "URLConnection.setRequestProperty(null)")?;
                    let val = self.read_str_opt(&val_arg)?.unwrap_or_default();
                    self.charge(
                        1u64.saturating_add(key.len() as u64)
                            .saturating_add(val.len() as u64),
                    )?;
                    if let Some(AndroidObj::HttpConn {
                        headers,
                        header_bytes,
                        ..
                    }) = self.android_obj_by_id_mut(recv_id)
                    {
                        if let Some(existing) = headers.get_mut(&key) {
                            let base = header_bytes.saturating_sub(existing.len());
                            let rem_total = MAX_HTTP_TOTAL_HEADER_BYTES.saturating_sub(base);
                            let allowed = MAX_HTTP_HEADER_VALUE_BYTES.min(rem_total);
                            let capped_val = truncate_utf8_bytes(&val, allowed);
                            *header_bytes = base.saturating_add(capped_val.len());
                            existing.clear();
                            existing.push_str(capped_val);
                        } else if headers.len() < 128 && key.len() <= MAX_HTTP_HEADER_VALUE_BYTES {
                            if let Some(rem_val) = MAX_HTTP_TOTAL_HEADER_BYTES
                                .saturating_sub(*header_bytes)
                                .checked_sub(key.len())
                            {
                                let allowed = MAX_HTTP_HEADER_VALUE_BYTES.min(rem_val);
                                let capped_val = truncate_utf8_bytes(&val, allowed);
                                *header_bytes = header_bytes
                                    .saturating_add(key.len())
                                    .saturating_add(capped_val.len());
                                headers.insert(key, capped_val.to_owned());
                            }
                        }
                    }
                    Ok(None)
                })())
            }
            ("addRequestProperty", "(Ljava/lang/String;Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key =
                        self.read_str_req(&key_arg, "URLConnection.addRequestProperty(null)")?;
                    let val = self.read_str_opt(&val_arg)?.unwrap_or_default();
                    self.charge(
                        1u64.saturating_add(key.len() as u64)
                            .saturating_add(val.len() as u64),
                    )?;
                    if let Some(AndroidObj::HttpConn {
                        headers,
                        header_bytes,
                        ..
                    }) = self.android_obj_by_id_mut(recv_id)
                    {
                        if let Some(existing) = headers.get_mut(&key) {
                            let rem_val =
                                MAX_HTTP_HEADER_VALUE_BYTES.saturating_sub(existing.len());
                            let rem_total =
                                MAX_HTTP_TOTAL_HEADER_BYTES.saturating_sub(*header_bytes);
                            let avail = rem_val.min(rem_total);
                            if let Some(after_sep) = avail.checked_sub(2) {
                                let capped_val = truncate_utf8_bytes(&val, after_sep);
                                if !capped_val.is_empty() || val.is_empty() {
                                    existing.push_str(", ");
                                    existing.push_str(capped_val);
                                    *header_bytes = header_bytes
                                        .saturating_add(2)
                                        .saturating_add(capped_val.len());
                                }
                            }
                        } else if headers.len() < 128 && key.len() <= MAX_HTTP_HEADER_VALUE_BYTES {
                            if let Some(rem_val) = MAX_HTTP_TOTAL_HEADER_BYTES
                                .saturating_sub(*header_bytes)
                                .checked_sub(key.len())
                            {
                                let allowed = MAX_HTTP_HEADER_VALUE_BYTES.min(rem_val);
                                let capped_val = truncate_utf8_bytes(&val, allowed);
                                *header_bytes = header_bytes
                                    .saturating_add(key.len())
                                    .saturating_add(capped_val.len());
                                headers.insert(key, capped_val.to_owned());
                            }
                        }
                    }
                    Ok(None)
                })())
            }
            ("getRequestProperty", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HttpConn { headers, .. }) => headers.get(&key).cloned(),
                        _ => None,
                    };
                    match val {
                        Some(v) => self.alloc_str(&v).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            (
                "setDoOutput" | "setDoInput" | "setUseCaches" | "setInstanceFollowRedirects",
                "(Z)V",
            )
            | (
                "setConnectTimeout"
                | "setReadTimeout"
                | "setChunkedStreamingMode"
                | "setFixedLengthStreamingMode",
                "(I)V",
            )
            | ("setFixedLengthStreamingMode", "(J)V") => Some(self.charge(1).map(|()| None)),
            ("getURL", "()Ljava/net/URL;") => Some((|| {
                self.charge(1)?;
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                self.alloc_android_obj("Ljava/net/URL;", AndroidObj::Url(url))
                    .map(Some)
            })()),
            ("getOutputStream", "()Ljava/io/OutputStream;") => Some((|| {
                self.charge(1)?;
                self.alloc_android_obj(
                    "Ljava/io/OutputStream;",
                    AndroidObj::HttpReqStream {
                        conn_id: recv_id,
                        closed: false,
                    },
                )
                .map(Some)
            })()),
            ("connect", "()V") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                Ok(None)
            })()),
            ("getResponseCode", "()I") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, _) = self.lookup_http_mock(&url);
                Ok(Some(EvalValue::I32(i32::from(status))))
            })()),
            ("getResponseMessage", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, _) = self.lookup_http_mock(&url);
                let msg = match status {
                    201 => "Created",
                    204 => "No Content",
                    301 => "Moved Permanently",
                    302 => "Found",
                    400 => "Bad Request",
                    401 => "Unauthorized",
                    403 => "Forbidden",
                    404 => "Not Found",
                    500 => "Internal Server Error",
                    _ => "OK",
                };
                self.alloc_str(msg).map(Some)
            })()),
            ("getInputStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, body) = self.lookup_http_mock(&url);
                if status >= 400 {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some(&format!("HTTP response code: {status}")),
                        "HttpURLConnection.getInputStream HTTP error",
                    );
                }
                self.charge(body.len() as u64)?;
                self.wrap_sandbox_input_stream(body).map(Some)
            })()),
            ("getErrorStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, body) = self.lookup_http_mock(&url);
                if status < 400 {
                    return Ok(Some(EvalValue::Null));
                }
                self.charge(body.len() as u64)?;
                self.wrap_sandbox_input_stream(body).map(Some)
            })()),
            ("getContentLength", "()I") => Some((|| {
                self.charge(1)?;
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (_, body) = self.lookup_http_mock(&url);
                Ok(Some(EvalValue::I32(
                    i32::try_from(body.len()).unwrap_or(-1),
                )))
            })()),
            ("getContentLengthLong", "()J") => Some((|| {
                self.charge(1)?;
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (_, body) = self.lookup_http_mock(&url);
                Ok(Some(EvalValue::I64(body.len() as i64)))
            })()),
            ("getHeaderField", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let hdr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(hdr) = self.read_str_opt(&hdr_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let url = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                        _ => String::new(),
                    };
                    let (_, body) = self.lookup_http_mock(&url);
                    if hdr.eq_ignore_ascii_case("content-length") {
                        self.alloc_str(&body.len().to_string()).map(Some)
                    } else if hdr.eq_ignore_ascii_case("content-type") {
                        self.alloc_str("application/octet-stream").map(Some)
                    } else {
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            ("disconnect", "()V") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn try_http_req_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let b = args.get(1)?.as_i32()?;
                Some(self.http_req_stream_write(recv_id, &[b as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.http_req_stream_write(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.http_req_stream_write(recv_id, &bytes)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::HttpReqStream { closed, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn http_req_stream_write(
        &mut self,
        recv_id: ObjId,
        data: &[u8],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let (conn_id, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::HttpReqStream { conn_id, closed }) => (*conn_id, *closed),
            _ => return refuse(Reason::Unmodelled, "not an HttpReqStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "HttpURLConnection OutputStream closed",
            );
        }
        if let Some(sb) = self.sandbox.as_mut() {
            let (event_idx, accepted_len) = match sb.android.objects.get_mut(&conn_id) {
                Some(AndroidObj::HttpConn {
                    req_body,
                    event_idx,
                    ..
                }) => {
                    if req_body.len() >= MAX_CAPTURED_EVENT_BODY_BYTES {
                        return Ok(None);
                    }
                    let rem = MAX_CAPTURED_EVENT_BODY_BYTES.saturating_sub(req_body.len());
                    let take = data.len().min(rem);
                    if let Some(slice) = data.get(..take) {
                        req_body.extend_from_slice(slice);
                        (*event_idx, slice.len())
                    } else {
                        (None, 0)
                    }
                }
                _ => (None, 0),
            };
            if let Some(idx) = event_idx {
                if let Some(slice) = data.get(..accepted_len) {
                    sb.append_event_body(idx, slice);
                }
            }
        }
        Ok(None)
    }

    fn try_inet_address_static_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const SYNTHETIC_IP: &str = "198.51.100.1";
        match (name, desc) {
            ("getByName", "(Ljava/lang/String;)Ljava/net/InetAddress;") => {
                let host_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let host = self
                        .read_str_opt(&host_arg)?
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "localhost".to_owned());
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.record_event(
                            EvalEventKind::DnsLookup,
                            host.clone(),
                            format!("A {SYNTHETIC_IP}"),
                            None,
                        );
                    }
                    self.alloc_android_obj(
                        "Ljava/net/InetAddress;",
                        AndroidObj::InetAddr {
                            host,
                            ip: SYNTHETIC_IP.to_owned(),
                        },
                    )
                    .map(Some)
                })())
            }
            ("getAllByName", "(Ljava/lang/String;)[Ljava/net/InetAddress;") => {
                let host_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let host = self
                        .read_str_opt(&host_arg)?
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "localhost".to_owned());
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.record_event(
                            EvalEventKind::DnsLookup,
                            host.clone(),
                            format!("A {SYNTHETIC_IP}"),
                            None,
                        );
                    }
                    let addr = self.alloc_android_obj(
                        "Ljava/net/InetAddress;",
                        AndroidObj::InetAddr {
                            host,
                            ip: SYNTHETIC_IP.to_owned(),
                        },
                    )?;
                    self.heap
                        .array("[Ljava/net/InetAddress;", ArrData::L(vec![addr]))
                        .map(Some)
                })())
            }
            ("getLocalHost" | "getLoopbackAddress", "()Ljava/net/InetAddress;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/net/InetAddress;",
                        AndroidObj::InetAddr {
                            host: "localhost".to_owned(),
                            ip: "127.0.0.1".to_owned(),
                        },
                    )
                    .map(Some)
                }))
            }
            _ => None,
        }
    }

    fn try_inet_addr_call(
        &mut self,
        host: &str,
        ip: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let host_owned = host.to_owned();
        let ip_owned = ip.to_owned();
        match (name, desc) {
            ("getHostAddress", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&ip_owned).map(Some)),
            ),
            ("getHostName" | "getCanonicalHostName", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&host_owned).map(Some)),
            ),
            ("getAddress", "()[B") => Some((|| {
                self.charge(1)?;
                let octets: Vec<i8> = if ip_owned == "127.0.0.1" {
                    vec![127, 0, 0, 1]
                } else {
                    vec![198u8 as i8, 51, 100, 1]
                };
                self.heap.array("[B", ArrData::B(octets)).map(Some)
            })()),
            ("isReachable", "(I)Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(true))))
            }
            _ => None,
        }
    }

    fn handle_inet_socket_addr_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "InetSocketAddress.<init> receiver");
        };
        let (host, port) = match desc {
            "(Ljava/lang/String;I)V" => {
                let Some(h_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "InetSocketAddress host");
                };
                let host = self.read_str_req(h_arg, "InetSocketAddress(null)")?;
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                (host, port)
            }
            "(Ljava/net/InetAddress;I)V" => {
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                let host = match args.get(1) {
                    Some(EvalValue::Ref(id)) => match self.android_obj_by_id(*id) {
                        Some(AndroidObj::InetAddr { host, .. }) => host.clone(),
                        _ => "198.51.100.1".to_owned(),
                    },
                    _ => "0.0.0.0".to_owned(),
                };
                (host, port)
            }
            "(I)V" => {
                let port = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0);
                ("0.0.0.0".to_owned(), port)
            }
            _ => return refuse(Reason::Unmodelled, "InetSocketAddress constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/net/InetSocketAddress;",
            AndroidObj::InetSocketAddr { host, port },
        )?;
        Ok(None)
    }

    fn try_inet_socket_addr_call(
        &mut self,
        host: &str,
        port: i32,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let host_owned = host.to_owned();
        match (name, desc) {
            ("getHostName" | "getHostString", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&host_owned).map(Some)),
            ),
            ("getPort", "()I") => Some(self.charge(1).map(|()| Some(EvalValue::I32(port)))),
            ("getAddress", "()Ljava/net/InetAddress;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/net/InetAddress;",
                    AndroidObj::InetAddr {
                        host: host_owned,
                        ip: "198.51.100.1".to_owned(),
                    },
                )
                .map(Some)
            })),
            _ => None,
        }
    }

    fn record_or_update_socket_event(&mut self, socket_id: ObjId) {
        let Some(sb) = self.sandbox.as_mut() else {
            return;
        };
        let (connected, event_idx, target, detail) = match sb.android.objects.get(&socket_id) {
            Some(AndroidObj::Socket {
                host,
                port,
                connected,
                event_idx,
                ..
            }) => (
                *connected,
                *event_idx,
                format!("{host}:{port}"),
                format!("connect {host}:{port}"),
            ),
            _ => return,
        };
        if !connected {
            return;
        }
        if let Some(idx) = event_idx {
            sb.update_event(idx, Some(&target), Some(&detail));
        } else if sb.events.len() < MAX_CAPTURED_EVENTS {
            let body_opt = match sb.android.objects.get(&socket_id) {
                Some(AndroidObj::Socket { out_buf, .. }) if !out_buf.is_empty() => {
                    Some(out_buf.clone())
                }
                _ => None,
            };
            let idx = sb.record_event(EvalEventKind::SocketConnect, target, detail, body_opt);
            if let Some(AndroidObj::Socket {
                event_idx: slot, ..
            }) = sb.android.objects.get_mut(&socket_id)
            {
                *slot = idx;
            }
        }
    }

    fn handle_socket_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "Socket.<init> receiver");
        };
        let (host, port, connected) = match desc {
            "()V" => (String::new(), 0, false),
            "(Ljava/lang/String;I)V" => {
                let Some(h_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "Socket(String, int) host");
                };
                let host = self
                    .read_str_opt(h_arg)?
                    .unwrap_or_else(|| "127.0.0.1".to_owned());
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                (host, port, true)
            }
            "(Ljava/net/InetAddress;I)V" => {
                let Some(addr_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "Socket(InetAddress, int) addr");
                };
                if addr_arg.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null InetAddress"),
                        "Socket(null, port)",
                    );
                }
                let host = match addr_arg {
                    EvalValue::Ref(id) => match self.android_obj_by_id(*id) {
                        Some(AndroidObj::InetAddr { host, .. }) => host.clone(),
                        _ => "198.51.100.1".to_owned(),
                    },
                    _ => "198.51.100.1".to_owned(),
                };
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                (host, port, true)
            }
            _ => return refuse(Reason::Unmodelled, "Socket constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/net/Socket;",
            AndroidObj::Socket {
                host,
                port,
                out_buf: Vec::new(),
                connected,
                closed: false,
                event_idx: None,
            },
        )?;
        if connected {
            if let EvalValue::Ref(sid) = recv {
                self.record_or_update_socket_event(sid);
            }
        }
        Ok(None)
    }

    fn try_socket_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("connect", "(Ljava/net/SocketAddress;)V" | "(Ljava/net/SocketAddress;I)V") => {
                let addr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if addr_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("null SocketAddress"),
                            "Socket.connect(null)",
                        );
                    }
                    let (host, port) = match addr_arg {
                        EvalValue::Ref(id) => match self.android_obj_by_id(id) {
                            Some(AndroidObj::InetSocketAddr { host, port }) => {
                                (host.clone(), *port)
                            }
                            _ => {
                                return refuse(
                                    Reason::Unmodelled,
                                    "Socket.connect unsupported SocketAddress",
                                );
                            }
                        },
                        _ => {
                            return refuse(
                                Reason::Unmodelled,
                                "Socket.connect unsupported SocketAddress",
                            );
                        }
                    };
                    if let Some(AndroidObj::Socket {
                        host: h_slot,
                        port: p_slot,
                        connected,
                        ..
                    }) = self.android_obj_by_id_mut(recv_id)
                    {
                        *h_slot = host;
                        *p_slot = port;
                        *connected = true;
                    }
                    self.record_or_update_socket_event(recv_id);
                    Ok(None)
                })())
            }
            ("getOutputStream", "()Ljava/io/OutputStream;") => Some((|| {
                self.charge(1)?;
                self.alloc_android_obj(
                    "Ljava/io/OutputStream;",
                    AndroidObj::SocketOutStream {
                        socket_id: recv_id,
                        closed: false,
                    },
                )
                .map(Some)
            })()),
            ("getInputStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                self.wrap_sandbox_input_stream(Vec::new()).map(Some)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::Socket { closed, .. }) = self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                self.record_or_update_socket_event(recv_id);
                Ok(None)
            })()),
            ("shutdownOutput", "()V") => Some((|| {
                self.charge(1)?;
                self.record_or_update_socket_event(recv_id);
                Ok(None)
            })()),
            ("shutdownInput", "()V")
            | ("setSoTimeout", "(I)V")
            | ("setTcpNoDelay" | "setKeepAlive", "(Z)V") => Some(self.charge(1).map(|()| None)),
            ("isConnected", "()Z") => Some((|| {
                self.charge(1)?;
                let connected = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::Socket {
                        connected: true,
                        ..
                    })
                );
                Ok(Some(EvalValue::boolean(connected)))
            })()),
            ("isClosed", "()Z") => Some((|| {
                self.charge(1)?;
                let closed = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::Socket { closed: true, .. })
                );
                Ok(Some(EvalValue::boolean(closed)))
            })()),
            ("getPort", "()I") => Some((|| {
                self.charge(1)?;
                let port = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Socket { port, .. }) => *port,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(port)))
            })()),
            ("getInetAddress", "()Ljava/net/InetAddress;") => Some((|| {
                self.charge(1)?;
                let host = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Socket { host, .. }) => host.clone(),
                    _ => "198.51.100.1".to_owned(),
                };
                self.alloc_android_obj(
                    "Ljava/net/InetAddress;",
                    AndroidObj::InetAddr {
                        host,
                        ip: "198.51.100.1".to_owned(),
                    },
                )
                .map(Some)
            })()),
            _ => None,
        }
    }

    fn try_socket_out_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let b = args.get(1)?.as_i32()?;
                Some(self.socket_out_stream_write(recv_id, &[b as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.socket_out_stream_write(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.socket_out_stream_write(recv_id, &bytes)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::SocketOutStream { closed, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn socket_out_stream_write(
        &mut self,
        recv_id: ObjId,
        data: &[u8],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let (socket_id, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::SocketOutStream { socket_id, closed }) => (*socket_id, *closed),
            _ => return refuse(Reason::Unmodelled, "not a SocketOutStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "Socket OutputStream closed",
            );
        }
        if let Some(sb) = self.sandbox.as_mut() {
            let (event_idx, accepted_len) = match sb.android.objects.get_mut(&socket_id) {
                Some(AndroidObj::Socket {
                    out_buf, event_idx, ..
                }) => {
                    if out_buf.len() >= MAX_CAPTURED_EVENT_BODY_BYTES {
                        return Ok(None);
                    }
                    let rem = MAX_CAPTURED_EVENT_BODY_BYTES.saturating_sub(out_buf.len());
                    let take = data.len().min(rem);
                    if let Some(slice) = data.get(..take) {
                        out_buf.extend_from_slice(slice);
                        (*event_idx, slice.len())
                    } else {
                        (None, 0)
                    }
                }
                _ => (None, 0),
            };
            if let Some(idx) = event_idx {
                if let Some(slice) = data.get(..accepted_len) {
                    sb.append_event_body(idx, slice);
                }
            }
        }
        Ok(None)
    }

    fn read_string_array_arg(&mut self, arr_arg: &EvalValue) -> EvalResult<Vec<String>> {
        if arr_arg.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null command array"),
                "exec(null)",
            );
        }
        let elems = {
            let Some(arr) = self.heap.array_of(arr_arg)? else {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("null command array"),
                    "exec(null)",
                );
            };
            let ArrData::L(elems) = &arr.data else {
                return refuse(Reason::Unmodelled, "expected String[]");
            };
            elems.clone()
        };
        self.charge(elems.len() as u64)?;
        let mut out = Vec::with_capacity(elems.len());
        for item in &elems {
            if let Some(s) = self.read_str_opt(item)? {
                out.push(s);
            }
        }
        Ok(out)
    }

    fn record_process_exec(&mut self, cmd: Vec<String>) -> EvalResult<Option<EvalValue>> {
        let exe = cmd.first().cloned().unwrap_or_default();
        let full_cmd = cmd.join(" ");
        if let Some(sb) = self.sandbox.as_mut() {
            sb.record_event(EvalEventKind::ProcessExec, exe, full_cmd, None);
        }
        self.alloc_android_obj("Ljava/lang/Process;", AndroidObj::Process { cmd })
            .map(Some)
    }

    fn try_runtime_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "exec",
                "(Ljava/lang/String;)Ljava/lang/Process;"
                | "(Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/Process;"
                | "(Ljava/lang/String;[Ljava/lang/String;Ljava/io/File;)Ljava/lang/Process;",
            ) => {
                let cmd_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cmd_str = self.read_str_req(&cmd_arg, "Runtime.exec(null)")?;
                    let tokens: Vec<String> =
                        cmd_str.split_whitespace().map(str::to_owned).collect();
                    let exe = tokens.first().cloned().unwrap_or_default();
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.record_event(EvalEventKind::ProcessExec, exe, cmd_str, None);
                    }
                    self.alloc_android_obj(
                        "Ljava/lang/Process;",
                        AndroidObj::Process { cmd: tokens },
                    )
                    .map(Some)
                })())
            }
            (
                "exec",
                "([Ljava/lang/String;)Ljava/lang/Process;"
                | "([Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/Process;"
                | "([Ljava/lang/String;[Ljava/lang/String;Ljava/io/File;)Ljava/lang/Process;",
            ) => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cmd = self.read_string_array_arg(&arr_arg)?;
                    self.record_process_exec(cmd)
                })())
            }
            ("availableProcessors", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(8))))
            }
            ("maxMemory", "()J") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I64(536_870_912))))
            }
            ("totalMemory", "()J") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I64(67_108_864))))
            }
            ("freeMemory", "()J") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I64(33_554_432))))
            }
            ("gc", "()V") => Some(self.charge(1).map(|()| None)),
            _ => None,
        }
    }

    fn handle_process_builder_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "ProcessBuilder.<init> receiver");
        };
        let cmd = match desc {
            "([Ljava/lang/String;)V" => {
                let Some(arr_arg) = args.get(1).cloned() else {
                    return refuse(Reason::Unmodelled, "ProcessBuilder(String[]) arg");
                };
                self.read_string_array_arg(&arr_arg)?
            }
            "(Ljava/util/List;)V" => {
                let Some(list_arg) = args.get(1).cloned() else {
                    return refuse(Reason::Unmodelled, "ProcessBuilder(List) arg");
                };
                if list_arg.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null command list"),
                        "ProcessBuilder(null)",
                    );
                }
                let raw_items = self.read_sandbox_collection_items(&list_arg)?;
                self.charge(raw_items.len() as u64)?;
                let mut out = Vec::with_capacity(raw_items.len());
                for item in &raw_items {
                    if let Some(s) = self.read_str_opt(item)? {
                        out.push(s);
                    }
                }
                out
            }
            _ => return refuse(Reason::Unmodelled, "ProcessBuilder constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/lang/ProcessBuilder;",
            AndroidObj::ProcessBuilder {
                cmd,
                redirect_error: false,
            },
        )?;
        Ok(None)
    }

    fn try_process_builder_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("command", "([Ljava/lang/String;)Ljava/lang/ProcessBuilder;") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cmd = self.read_string_array_arg(&arr_arg)?;
                    if let Some(AndroidObj::ProcessBuilder { cmd: slot, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = cmd;
                    }
                    Ok(Some(EvalValue::Ref(recv_id)))
                })())
            }
            ("command", "(Ljava/util/List;)Ljava/lang/ProcessBuilder;") => {
                let list_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if list_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("null command list"),
                            "ProcessBuilder.command(null)",
                        );
                    }
                    let raw_items = self.read_sandbox_collection_items(&list_arg)?;
                    self.charge(raw_items.len() as u64)?;
                    let mut out = Vec::with_capacity(raw_items.len());
                    for item in &raw_items {
                        if let Some(s) = self.read_str_opt(item)? {
                            out.push(s);
                        }
                    }
                    if let Some(AndroidObj::ProcessBuilder { cmd: slot, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = out;
                    }
                    Ok(Some(EvalValue::Ref(recv_id)))
                })())
            }
            ("command", "()Ljava/util/List;") => Some((|| {
                self.charge(1)?;
                let cmd = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ProcessBuilder { cmd, .. }) => cmd.clone(),
                    _ => Vec::new(),
                };
                let mut items = Vec::with_capacity(cmd.len());
                for part in &cmd {
                    items.push(self.alloc_str(part)?);
                }
                self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(items))
                    .map(Some)
            })()),
            ("redirectErrorStream", "(Z)Ljava/lang/ProcessBuilder;") => {
                let flag = args.get(1)?.as_i32()? != 0;
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ProcessBuilder { redirect_error, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *redirect_error = flag;
                    }
                    Ok(Some(EvalValue::Ref(recv_id)))
                })())
            }
            ("redirectErrorStream", "()Z") => Some((|| {
                self.charge(1)?;
                let flag = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::ProcessBuilder {
                        redirect_error: true,
                        ..
                    })
                );
                Ok(Some(EvalValue::boolean(flag)))
            })()),
            ("directory", "(Ljava/io/File;)Ljava/lang/ProcessBuilder;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Ref(recv_id))))
            }
            ("environment", "()Ljava/util/Map;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/util/HashMap;",
                    AndroidObj::HashMap {
                        entries: Vec::new(),
                    },
                )
                .map(Some)
            })),
            ("start", "()Ljava/lang/Process;") => Some((|| {
                self.charge(1)?;
                let cmd = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ProcessBuilder { cmd, .. }) => cmd.clone(),
                    _ => Vec::new(),
                };
                self.record_process_exec(cmd)
            })()),
            _ => None,
        }
    }

    fn try_process_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        _args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getInputStream" | "getErrorStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                self.wrap_sandbox_input_stream(Vec::new()).map(Some)
            })(
            )),
            ("getOutputStream", "()Ljava/io/OutputStream;") => Some((|| {
                self.charge(1)?;
                self.alloc_android_obj(
                    "Ljava/io/OutputStream;",
                    AndroidObj::SinkOutputStream { closed: false },
                )
                .map(Some)
            })()),
            ("waitFor" | "exitValue", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(0))))
            }
            ("waitFor", "(JLjava/util/concurrent/TimeUnit;)Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(true))))
            }
            ("isAlive", "()Z") => Some(self.charge(1).map(|()| Some(EvalValue::boolean(false)))),
            ("destroy", "()V") => Some(self.charge(1).map(|()| None)),
            ("destroyForcibly", "()Ljava/lang/Process;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Ref(recv_id))))
            }
            _ => None,
        }
    }

    fn try_sink_output_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => Some((|| {
                self.charge(1)?;
                if matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::SinkOutputStream { closed: true })
                ) {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "OutputStream closed",
                    );
                }
                Ok(None)
            })()),
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if matches!(
                        self.android_obj_by_id(recv_id),
                        Some(AndroidObj::SinkOutputStream { closed: true })
                    ) {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "OutputStream closed",
                        );
                    }
                    let _ = self.read_byte_array_slice(&arr_arg, None, None)?;
                    Ok(None)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if matches!(
                        self.android_obj_by_id(recv_id),
                        Some(AndroidObj::SinkOutputStream { closed: true })
                    ) {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "OutputStream closed",
                        );
                    }
                    let _ = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    Ok(None)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::SinkOutputStream { closed }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn try_file_input_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("read", "()I") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::FileInputStream { data, pos, closed }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                else {
                    return refuse(Reason::Unmodelled, "not a FileInputStream");
                };
                if *closed {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "FileInputStream closed",
                    );
                }
                let out = match data.get(*pos) {
                    Some(&b) => {
                        *pos += 1;
                        i32::from(b)
                    }
                    None => -1,
                };
                Ok(Some(EvalValue::I32(out)))
            })()),
            ("read", "([B)I") => {
                let buf_arg = args.get(1)?.clone();
                Some(self.fis_read_into(recv_id, &buf_arg, None, None))
            }
            ("read", "([BII)I") => {
                let buf_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some(self.fis_read_into(recv_id, &buf_arg, Some(off), Some(len)))
            }
            ("available", "()I") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::FileInputStream { data, pos, closed }) =
                    self.android_obj_by_id(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a FileInputStream");
                };
                if *closed {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "FileInputStream closed",
                    );
                }
                Ok(Some(EvalValue::I32(data.len().saturating_sub(*pos) as i32)))
            })()),
            ("skip", "(J)J") => {
                let n = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    let Some(AndroidObj::FileInputStream { data, pos, closed }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    else {
                        return refuse(Reason::Unmodelled, "not a FileInputStream");
                    };
                    if *closed {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "FileInputStream closed",
                        );
                    }
                    if n <= 0 {
                        return Ok(Some(EvalValue::I64(0)));
                    }
                    let rem = data.len().saturating_sub(*pos);
                    let skipped = (n as usize).min(rem);
                    *pos += skipped;
                    Ok(Some(EvalValue::I64(skipped as i64)))
                })())
            }
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::FileInputStream { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn fis_read_into(
        &mut self,
        recv_id: ObjId,
        buf_arg: &EvalValue,
        off_opt: Option<i32>,
        len_opt: Option<i32>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let total = match self.heap.array_of(buf_arg)? {
            Some(arr) => match &arr.data {
                ArrData::B(b) => b.len(),
                _ => return refuse(Reason::Unmodelled, "FileInputStream.read expected byte[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "FileInputStream.read(null)",
                );
            }
        };
        let (start, want) = match (off_opt, len_opt) {
            (None, None) => (0, total),
            (Some(off), Some(len)) => {
                if off < 0 || len < 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "negative offset or length",
                    );
                }
                let s = off as usize;
                let l = len as usize;
                if s.checked_add(l).is_none_or(|e| e > total) {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "range out of bounds",
                    );
                }
                (s, l)
            }
            _ => return refuse(Reason::Unmodelled, "FileInputStream.read range"),
        };
        let (data, pos, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::FileInputStream { data, pos, closed }) => {
                (Rc::clone(data), *pos, *closed)
            }
            _ => return refuse(Reason::Unmodelled, "not a FileInputStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "FileInputStream closed",
            );
        }
        if want == 0 {
            return Ok(Some(EvalValue::I32(0)));
        }
        let rem = data.len().saturating_sub(pos);
        if rem == 0 {
            return Ok(Some(EvalValue::I32(-1)));
        }
        let n = want.min(rem);
        self.charge(n as u64)?;
        let src = data
            .get(pos..pos + n)
            .ok_or(Refusal::new(Reason::Unmodelled, "FileInputStream slice"))?;
        let arr_mut = self.heap.array_mut(buf_arg)?;
        let ArrData::B(dst) = &mut arr_mut.data else {
            return refuse(Reason::Unmodelled, "FileInputStream.read expected byte[]");
        };
        if let Some(dst_slice) = dst.get_mut(start..start + n) {
            for (d, &s) in dst_slice.iter_mut().zip(src) {
                *d = s as i8;
            }
        }
        if let Some(AndroidObj::FileInputStream { pos: p, .. }) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
        {
            *p += n;
        }
        Ok(Some(EvalValue::I32(n as i32)))
    }

    // =========================================================================
    // java.io.ByteArrayOutputStream (pure-Rust sandbox fallback)
    // =========================================================================

    fn handle_byte_array_output_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "ByteArrayOutputStream.<init> receiver",
        ))?;
        let cap = match desc {
            "()V" => 32usize,
            "(I)V" => {
                let sz = args.get(1).and_then(EvalValue::as_i32).ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "ByteArrayOutputStream size",
                ))?;
                if sz < 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("Negative initial size"),
                        "ByteArrayOutputStream negative size",
                    );
                }
                (sz as usize).min(4096)
            }
            _ => return refuse(Reason::Unmodelled, "ByteArrayOutputStream constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/io/ByteArrayOutputStream;",
            AndroidObj::ByteArrayOutputStream {
                buf: Vec::with_capacity(cap),
            },
        )?;
        Ok(None)
    }

    fn try_byte_array_output_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let byte_val = args.get(1)?.as_i32()?;
                Some(self.baos_write_slice(recv_id, &[byte_val as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.baos_write_slice(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.baos_write_slice(recv_id, &bytes)
                })())
            }
            ("toByteArray", "()[B") => Some((|| {
                self.charge(1)?;
                let signed: Vec<i8> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ByteArrayOutputStream { buf }) => {
                        buf.iter().map(|&b| b as i8).collect()
                    }
                    _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                };
                self.charge(signed.len() as u64)?;
                self.heap.array("[B", ArrData::B(signed)).map(Some)
            })()),
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("reset", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(sb) = &mut self.sandbox {
                    if let Some(AndroidObj::ByteArrayOutputStream { buf }) =
                        sb.android.objects.get_mut(&recv_id)
                    {
                        let cleared = buf.len();
                        buf.clear();
                        sb.android.baos_bytes = sb.android.baos_bytes.saturating_sub(cleared);
                    }
                }
                Ok(None)
            })()),
            ("writeTo", "(Ljava/io/OutputStream;)V") => {
                let out_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if out_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "ByteArrayOutputStream.writeTo(null)",
                        );
                    }
                    let bytes = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                    };
                    self.charge(bytes.len() as u64)?;
                    if let EvalValue::Ref(out_id) = out_arg {
                        if let Some(target_obj) = self.android_obj_by_id(out_id) {
                            match target_obj {
                                AndroidObj::FileOutputStream { .. } => {
                                    return self.fos_write_slice(out_id, &bytes);
                                }
                                AndroidObj::ByteArrayOutputStream { .. } => {
                                    return self.baos_write_slice(out_id, &bytes);
                                }
                                _ => {}
                            }
                        }
                        if matches!(self.heap.get(out_id), Some(Obj::Remote { .. })) {
                            let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
                            let arr_val = self.heap.array("[B", ArrData::B(signed))?;
                            return self.session_member(
                                "Ljava/io/OutputStream;",
                                "write",
                                "([B)V",
                                &[out_arg, arr_val],
                            );
                        }
                        let len_i32 = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
                        let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
                        let arr_val = self.heap.array("[B", ArrData::B(signed))?;
                        if let Some(rc) = self.heap.runtime_desc(&out_arg) {
                            if let Ok((mid, _, is_iface)) = self.resolve_vm_program_method(
                                &rc, "write", "([BII)V", false, None, true,
                            ) {
                                let kind = if is_iface {
                                    InvokeKind::Interface
                                } else {
                                    InvokeKind::Virtual
                                };
                                return self.invoke_inner(
                                    kind,
                                    mid,
                                    &[out_arg, arr_val, EvalValue::I32(0), EvalValue::I32(len_i32)],
                                );
                            }
                            if let Ok((mid, _, is_iface)) = self
                                .resolve_vm_program_method(&rc, "write", "([B)V", false, None, true)
                            {
                                let kind = if is_iface {
                                    InvokeKind::Interface
                                } else {
                                    InvokeKind::Virtual
                                };
                                return self.invoke_inner(kind, mid, &[out_arg, arr_val]);
                            }
                        }
                    }
                    refuse(Reason::Unmodelled, "ByteArrayOutputStream.writeTo target")
                })())
            }
            ("toString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let cs_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cs_name = self.read_str_req(&cs_arg, "toString(null)")?;
                    let bytes = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                    };
                    self.charge(bytes.len() as u64)?;
                    let Some(text) = decode_bytes_with_charset_name(&bytes, &cs_name) else {
                        return self.throw_runtime(
                            "Ljava/io/UnsupportedEncodingException;",
                            Some(&cs_name),
                            "UnsupportedEncodingException",
                        );
                    };
                    self.alloc_str(&text).map(Some)
                })())
            }
            ("toString", "(Ljava/nio/charset/Charset;)Ljava/lang/String;") => {
                let cs_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cs_name = match cs_arg {
                        EvalValue::Ref(id) => match self.heap.get(id) {
                            Some(Obj::Charset(kind)) => kind.name().to_owned(),
                            _ => return refuse(Reason::Unmodelled, "expected Charset"),
                        },
                        v if v.is_null() => {
                            return self.throw_runtime(
                                "Ljava/lang/NullPointerException;",
                                None,
                                "toString(null)",
                            );
                        }
                        _ => return refuse(Reason::Unmodelled, "expected Charset"),
                    };
                    let bytes = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                    };
                    self.charge(bytes.len() as u64)?;
                    let text = decode_bytes_with_charset_name(&bytes, &cs_name)
                        .unwrap_or_else(|| String::from_utf8_lossy(&bytes).into_owned());
                    self.alloc_str(&text).map(Some)
                })())
            }
            ("flush" | "close", "()V") => Some(self.charge(1).map(|()| None)),
            _ => None,
        }
    }

    fn baos_write_slice(&mut self, recv_id: ObjId, data: &[u8]) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let Some(sb) = &mut self.sandbox else {
            return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
        };
        if sb
            .android
            .baos_bytes
            .checked_add(data.len())
            .is_none_or(|n| n > MAX_VFS_TOTAL_BYTES)
        {
            return Err(Refusal::new(
                Reason::Budget,
                "ByteArrayOutputStream byte cap exceeded",
            ));
        }
        let Some(AndroidObj::ByteArrayOutputStream { buf }) = sb.android.objects.get_mut(&recv_id)
        else {
            return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
        };
        if buf
            .len()
            .checked_add(data.len())
            .is_none_or(|n| n > MAX_VFS_TOTAL_BYTES)
        {
            return Err(Refusal::new(
                Reason::Budget,
                "ByteArrayOutputStream byte cap exceeded",
            ));
        }
        buf.extend_from_slice(data);
        sb.android.baos_bytes = sb.android.baos_bytes.saturating_add(data.len());
        Ok(None)
    }

    // =========================================================================
    // java.util.zip.ZipFile & java.util.zip.ZipEntry
    // =========================================================================

    fn handle_zip_file_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipFile.<init> receiver"))?;
        if !matches!(
            desc,
            "(Ljava/lang/String;)V" | "(Ljava/io/File;)V" | "(Ljava/io/File;I)V"
        ) {
            return refuse(Reason::Unmodelled, "ZipFile constructor");
        }
        let path_arg = args
            .get(1)
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipFile.<init> path"))?;
        let raw_path = self.read_path_arg(&path_arg, "ZipFile(null)")?;
        let norm = self.resolve_vfs_path(&raw_path);

        let source = if let Some(data) = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&norm))
        {
            let entries = match vfs::read_zip_entries(&data) {
                Ok(e) => e,
                Err(msg) => {
                    self.charge(1)?;
                    return self.throw_runtime(
                        "Ljava/util/zip/ZipException;",
                        Some(msg),
                        "ZipException",
                    );
                }
            };
            self.charge(1u64.saturating_add(entries.len() as u64))?;
            ZipSource::VfsBytes {
                data,
                entries: Rc::from(entries),
            }
        } else if self.is_apk_zip_path(&norm) {
            ZipSource::Apk
        } else {
            return self.throw_runtime(
                "Ljava/io/FileNotFoundException;",
                Some(&norm),
                "ZipFile not found",
            );
        };

        self.init_android_obj(
            &recv,
            "Ljava/util/zip/ZipFile;",
            AndroidObj::ZipFile {
                name: norm,
                source,
                closed: false,
            },
        )?;
        Ok(None)
    }

    fn handle_zip_entry_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipEntry.<init> receiver"))?;
        if desc != "(Ljava/lang/String;)V" {
            return refuse(Reason::Unmodelled, "ZipEntry constructor");
        }
        let name_arg = args
            .get(1)
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipEntry.<init> name"))?;
        let name = self.read_str_req(&name_arg, "ZipEntry(null)")?;
        let is_dir = name.ends_with('/');
        self.init_android_obj(
            &recv,
            "Ljava/util/zip/ZipEntry;",
            AndroidObj::ZipEntry {
                name,
                size: -1,
                is_dir,
            },
        )?;
        Ok(None)
    }

    fn try_zip_file_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getEntry", "(Ljava/lang/String;)Ljava/util/zip/ZipEntry;") => {
                let entry_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entry_name = self.read_str_req(&entry_arg, "ZipFile.getEntry(null)")?;
                    let (source, closed) = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ZipFile { source, closed, .. }) => {
                            (source.clone(), *closed)
                        }
                        _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                    };
                    if closed {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalStateException;",
                            Some("zip file closed"),
                            "ZipFile closed",
                        );
                    }
                    match source {
                        ZipSource::Apk => {
                            let is_dir = entry_name.ends_with('/');
                            let maybe_size = self
                                .sandbox
                                .as_ref()
                                .and_then(|sb| sb.apk_ctx)
                                .and_then(|ctx| ctx.apk_entry_size(&entry_name));
                            if let Some(sz) = maybe_size {
                                self.charge(1)?;
                                return self
                                    .alloc_android_obj(
                                        "Ljava/util/zip/ZipEntry;",
                                        AndroidObj::ZipEntry {
                                            name: entry_name,
                                            size: i64::try_from(sz).unwrap_or(i64::MAX),
                                            is_dir,
                                        },
                                    )
                                    .map(Some);
                            }
                            let entries = self
                                .sandbox
                                .as_ref()
                                .and_then(|sb| sb.apk_ctx)
                                .map(dexrs_plugin::EvalApkContext::list_apk_entries)
                                .unwrap_or_default();
                            self.charge(entries.len() as u64)?;
                            if entries.iter().any(|e| e == &entry_name) {
                                let size = if is_dir {
                                    0
                                } else {
                                    self.read_apk_entry_bounded(&entry_name)?
                                        .map_or(0, |b| b.len() as i64)
                                };
                                self.alloc_android_obj(
                                    "Ljava/util/zip/ZipEntry;",
                                    AndroidObj::ZipEntry {
                                        name: entry_name,
                                        size,
                                        is_dir,
                                    },
                                )
                                .map(Some)
                            } else {
                                Ok(Some(EvalValue::Null))
                            }
                        }
                        ZipSource::VfsBytes { entries, .. } => {
                            self.charge(entries.len() as u64)?;
                            let Some(info) = entries.iter().find(|e| e.name == entry_name) else {
                                return Ok(Some(EvalValue::Null));
                            };
                            self.alloc_android_obj(
                                "Ljava/util/zip/ZipEntry;",
                                AndroidObj::ZipEntry {
                                    name: info.name.clone(),
                                    size: info.uncompressed_size as i64,
                                    is_dir: info.is_dir,
                                },
                            )
                            .map(Some)
                        }
                    }
                })())
            }
            ("getInputStream", "(Ljava/util/zip/ZipEntry;)Ljava/io/InputStream;") => {
                let entry_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if entry_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "ZipFile.getInputStream(null)",
                        );
                    }
                    let entry_name = self.extract_zip_entry_name(&entry_arg)?;
                    let (source, closed) = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ZipFile { source, closed, .. }) => {
                            (source.clone(), *closed)
                        }
                        _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                    };
                    if closed {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalStateException;",
                            Some("zip file closed"),
                            "ZipFile closed",
                        );
                    }
                    let bytes_opt = match source {
                        ZipSource::Apk => self.read_apk_entry_bounded(&entry_name)?,
                        ZipSource::VfsBytes { data, entries } => {
                            self.charge(entries.len() as u64)?;
                            let Some(info) = entries.iter().find(|e| e.name == entry_name) else {
                                return Ok(Some(EvalValue::Null));
                            };
                            let max_bytes = vfs::MAX_ZIP_ENTRY_BYTES
                                .min(self.fuel.remaining().min(usize::MAX as u64) as usize);
                            match vfs::read_zip_entry_info(&data, info, max_bytes) {
                                Ok(bytes) => {
                                    self.charge(bytes.len() as u64)?;
                                    Some(bytes)
                                }
                                Err(vfs::ZipReadError::Budget(work)) => {
                                    let charge_amt =
                                        (work.max(1) as u64).min(self.fuel.remaining());
                                    let _ = self.fuel.consume(charge_amt);
                                    return Err(Refusal::new(
                                        Reason::Budget,
                                        "zip entry exceeds budget",
                                    ));
                                }
                                Err(vfs::ZipReadError::Malformed { message, work }) => {
                                    self.charge(work.max(1) as u64)?;
                                    return self.throw_runtime(
                                        "Ljava/util/zip/ZipException;",
                                        Some(message),
                                        "ZipException",
                                    );
                                }
                            }
                        }
                    };
                    match bytes_opt {
                        Some(bytes) => self.wrap_sandbox_input_stream(bytes).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let (source, closed) = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ZipFile { source, closed, .. }) => (source.clone(), *closed),
                    _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                };
                if closed {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalStateException;",
                        Some("zip file closed"),
                        "ZipFile closed",
                    );
                }
                let count = match source {
                    ZipSource::Apk => {
                        let entries = self
                            .sandbox
                            .as_ref()
                            .and_then(|sb| sb.apk_ctx)
                            .map(dexrs_plugin::EvalApkContext::list_apk_entries)
                            .unwrap_or_default();
                        self.charge(entries.len() as u64)?;
                        entries.len()
                    }
                    ZipSource::VfsBytes { entries, .. } => entries.len(),
                };
                Ok(Some(EvalValue::I32(count as i32)))
            })()),
            ("getName", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let zname = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ZipFile { name, .. }) => name.clone(),
                    _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                };
                self.alloc_str(&zname).map(Some)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::ZipFile { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn try_zip_entry_call(
        &mut self,
        entry_name: &str,
        size: i64,
        is_dir: bool,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getName", "()Ljava/lang/String;") => {
                let s = entry_name.to_owned();
                Some(self.charge(1).and_then(|()| self.alloc_str(&s).map(Some)))
            }
            ("getSize", "()J") => Some(self.charge(1).map(|()| Some(EvalValue::I64(size)))),
            ("isDirectory", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(is_dir))))
            }
            _ => None,
        }
    }

    fn extract_zip_entry_name(&mut self, entry_arg: &EvalValue) -> EvalResult<String> {
        if let Some(AndroidObj::ZipEntry { name, .. }) = self.android_obj(entry_arg).cloned() {
            return Ok(name);
        }
        if let EvalValue::Ref(id) = entry_arg {
            if let Some(Obj::Remote { handle, class }) = self.heap.get(*id).cloned() {
                if &*class == "Ljava/util/zip/ZipEntry;" || &*class == "Ljava/util/jar/JarEntry;" {
                    if !self.has_sandbox_session() {
                        return refuse(Reason::HelperAbsent, "no JdkSession for remote ZipEntry");
                    }
                    let call = SessionCall {
                        member: MemberRef::new(
                            "Ljava/util/zip/ZipEntry;",
                            "getName",
                            "()Ljava/lang/String;",
                        ),
                        receiver: Some(SessionValue::Handle { id: handle, class }),
                        args: Vec::new(),
                    };
                    self.charge(1)?;
                    return match self.dispatch_session_call(&call)? {
                        SessionReply::Value(SessionValue::Wire(
                            dexrs_plugin::WireValue::String(units),
                        )) => {
                            self.charge(units.len() as u64)?;
                            Ok(String::from_utf16_lossy(&units))
                        }
                        SessionReply::Threw { class, message } => {
                            self.throw_runtime(&class, message.as_deref(), "session threw")
                        }
                        SessionReply::Refused(reason) => {
                            if let Some(sb) = &mut self.sandbox {
                                sb.refusal_detail = Some(reason);
                            }
                            refuse(Reason::HelperRefused, "session refused ZipEntry.getName")
                        }
                        _ => refuse(Reason::Unmodelled, "unexpected ZipEntry.getName reply"),
                    };
                }
            }
        }
        refuse(Reason::Unmodelled, "expected ZipEntry")
    }

    // =========================================================================
    // Dynamic Stage-2 DEX / JAR Capture (ClassLoaders & DexFile)
    // =========================================================================

    fn extract_byte_buffer_bytes(&mut self, v: &EvalValue) -> EvalResult<Option<Vec<u8>>> {
        if v.is_null() {
            return Ok(None);
        }
        let EvalValue::Ref(id) = v else {
            return refuse(Reason::Unmodelled, "expected ByteBuffer");
        };
        match self.heap.get(*id).cloned() {
            Some(Obj::ByteBuffer { array }) => match self.heap.get(array) {
                Some(Obj::Array(arr)) => match &arr.data {
                    ArrData::B(bytes) => {
                        let out: Vec<u8> = bytes.iter().map(|&b| b as u8).collect();
                        self.charge(out.len() as u64)?;
                        Ok(Some(out))
                    }
                    _ => refuse(Reason::Unmodelled, "ByteBuffer backing array not byte[]"),
                },
                _ => refuse(Reason::Unmodelled, "dangling ByteBuffer backing array"),
            },
            Some(Obj::Remote { .. }) => refuse(
                Reason::Unmodelled,
                "remote ByteBuffer extraction is not supported by JdkSession whitelist",
            ),
            _ => refuse(Reason::Unmodelled, "expected ByteBuffer"),
        }
    }

    fn handle_in_memory_dex_classloader_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "InMemoryDexClassLoader.<init> receiver",
        ))?;
        let mut paths = Vec::new();
        let parent_arg = match desc {
            "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V" => {
                let buf_arg = args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "InMemoryDexClassLoader buffer",
                ))?;
                let Some(bytes) = self.extract_byte_buffer_bytes(&buf_arg)? else {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "InMemoryDexClassLoader(null)",
                    );
                };
                let label = self.record_in_memory_dex(bytes);
                paths.push(label);
                args.get(2).cloned()
            }
            "([Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V"
            | "([Ljava/nio/ByteBuffer;Ljava/lang/String;Ljava/lang/ClassLoader;)V" => {
                let arr_arg = args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "InMemoryDexClassLoader buffers",
                ))?;
                let items = match self.heap.array_of(&arr_arg)? {
                    Some(arr) => match &arr.data {
                        ArrData::L(v) => v.clone(),
                        _ => {
                            return refuse(
                                Reason::Unmodelled,
                                "InMemoryDexClassLoader expected ByteBuffer[]",
                            );
                        }
                    },
                    None => {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "InMemoryDexClassLoader(null)",
                        );
                    }
                };
                self.charge(items.len() as u64)?;
                for item in &items {
                    if let Some(bytes) = self.extract_byte_buffer_bytes(item)? {
                        let label = self.record_in_memory_dex(bytes);
                        paths.push(label);
                    }
                }
                args.last().cloned()
            }
            _ => return refuse(Reason::Unmodelled, "InMemoryDexClassLoader constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ldalvik/system/InMemoryDexClassLoader;",
            AndroidObj::ClassLoader {
                captured_dex: !paths.is_empty(),
            },
        )?;
        if let EvalValue::Ref(cl_id) = recv {
            if let Some(sb) = &mut self.sandbox {
                sb.android.classloader_dex_paths.insert(cl_id, paths);
                if let Some(EvalValue::Ref(pid)) = parent_arg {
                    sb.android.classloader_parents.insert(cl_id, pid);
                }
            }
        }
        Ok(None)
    }

    fn record_in_memory_dex(&mut self, bytes: Vec<u8>) -> String {
        let Some(sb) = &mut self.sandbox else {
            return "in-memory-dex-0.dex".to_owned();
        };
        let idx = sb.android.next_in_memory_dex_idx;
        sb.android.next_in_memory_dex_idx = idx.saturating_add(1);
        let label = format!("in-memory-dex-{idx}.dex");
        if let Some(classes) = parse_dex_class_binary_names(&bytes) {
            sb.android
                .in_memory_dex_classes
                .insert(label.clone(), Rc::from(classes));
        }
        sb.vfs
            .record_artifact(EvalArtifactKind::DynamicDex, label.clone(), bytes);
        label
    }

    fn capture_vfs_dex_path(&mut self, dex_path: &str) -> EvalResult<(bool, Vec<String>)> {
        let mut captured = false;
        let mut paths = Vec::new();
        let mut seen = BTreeSet::new();
        for seg in dex_path.split(':') {
            self.charge(1)?;
            let trimmed = seg.trim();
            if trimmed.is_empty() {
                continue;
            }
            let norm = self.resolve_vfs_path(trimmed);
            if !seen.insert(norm.clone()) {
                continue;
            }
            paths.push(norm.clone());
            let maybe_rc = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&norm));
            if let Some(rc_bytes) = maybe_rc {
                self.charge(1u64.saturating_add(rc_bytes.len() as u64))?;
                let bytes = rc_bytes.to_vec();
                let kind = classify_dynamic_payload(&norm, &bytes);
                if let Some(sb) = &mut self.sandbox {
                    sb.vfs.record_artifact(kind, norm, bytes);
                }
                captured = true;
            }
        }
        Ok((captured, paths))
    }

    fn handle_path_dex_classloader_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "DexClassLoader.<init> receiver",
        ))?;
        let ok_sig = match class {
            "Ldalvik/system/DexClassLoader;" => {
                desc == "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V"
            }
            "Ldalvik/system/PathClassLoader;" => matches!(
                desc,
                "(Ljava/lang/String;Ljava/lang/ClassLoader;)V"
                    | "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V"
            ),
            "Ldalvik/system/BaseDexClassLoader;" => matches!(
                desc,
                "(Ljava/lang/String;Ljava/io/File;Ljava/lang/String;Ljava/lang/ClassLoader;)V"
            ),
            _ => false,
        };
        if !ok_sig {
            return refuse(Reason::Unmodelled, "ClassLoader constructor");
        }
        let path_arg = args.get(1).cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "ClassLoader dexPath argument",
        ))?;
        let dex_path = self.read_str_req(&path_arg, "DexClassLoader(null)")?;
        let (captured_dex, paths) = self.capture_vfs_dex_path(&dex_path)?;
        let parent_arg = args.last().cloned();
        self.init_android_obj(&recv, class, AndroidObj::ClassLoader { captured_dex })?;
        if let EvalValue::Ref(cl_id) = recv {
            if let Some(sb) = &mut self.sandbox {
                sb.android.classloader_dex_paths.insert(cl_id, paths);
                if let Some(EvalValue::Ref(pid)) = parent_arg {
                    sb.android.classloader_parents.insert(cl_id, pid);
                }
            }
        }
        Ok(None)
    }

    fn next_dex_cookie(&mut self) -> Vec<i64> {
        let idx = if let Some(sb) = &mut self.sandbox {
            sb.android.next_dex_cookie = sb.android.next_dex_cookie.saturating_add(1);
            sb.android.next_dex_cookie
        } else {
            1
        };
        let base = 0x7000_0000_i64.saturating_add(idx.saturating_mul(0x1000));
        vec![0, base]
    }

    /// Enumerates all primary program classes in sorted deterministic order as Java binary names
    /// (`Lpkg/Cls;` -> `"pkg.Cls"`), capped at `MAX_DEX_FILE_ENTRIES`.
    fn program_class_binary_names(&mut self) -> EvalResult<Rc<[String]>> {
        let p = self.cx.program;
        let syms = p.symbols();
        let mut names = BTreeSet::new();
        for cd in p.classes() {
            if p.role(cd.dex) != dexrs_model::Role::Primary {
                continue;
            }
            if let Some(bin) = descriptor_to_binary_name(syms.type_desc(cd.ty)) {
                names.insert(bin);
                if names.len() >= MAX_DEX_FILE_ENTRIES {
                    break;
                }
            }
        }
        self.charge(1u64.saturating_add(names.len() as u64))?;
        Ok(Rc::from(names.into_iter().collect::<Vec<_>>()))
    }

    fn dex_classes_for_path(&mut self, norm_path: &str) -> EvalResult<Rc<[String]>> {
        if let Some(cached) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.in_memory_dex_classes.get(norm_path))
            .cloned()
        {
            return Ok(cached);
        }
        let vfs_bytes = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.vfs.read_rc(norm_path));
        if let Some(bytes) = vfs_bytes {
            if bytes.starts_with(b"dex\n") {
                if let Some(names) = parse_dex_class_binary_names(&bytes) {
                    self.charge(1u64.saturating_add(names.len() as u64))?;
                    return Ok(Rc::from(names));
                }
            } else if bytes.starts_with(b"PK\x03\x04") {
                if let Ok(entries) = vfs::read_zip_entries(&bytes) {
                    if let Some(dex_entry) = entries.iter().find(|e| e.name == "classes.dex") {
                        let max_bytes = vfs::MAX_ZIP_ENTRY_BYTES
                            .min(self.fuel.remaining().min(usize::MAX as u64) as usize);
                        if let Ok(dex_bytes) =
                            vfs::read_zip_entry_info(&bytes, dex_entry, max_bytes)
                        {
                            if let Some(names) = parse_dex_class_binary_names(&dex_bytes) {
                                self.charge(1u64.saturating_add(names.len() as u64))?;
                                return Ok(Rc::from(names));
                            }
                        }
                    }
                }
            }
            if norm_path == self.virtual_apk_path() {
                return self.program_class_binary_names();
            }
            return Ok(Rc::from(Vec::<String>::new()));
        }
        if norm_path == self.virtual_apk_path() {
            return self.program_class_binary_names();
        }
        Ok(Rc::from(Vec::<String>::new()))
    }

    /// Lazily materializes and caches a live ART `DexPathList` -> `DexPathList$Element[]` ->
    /// `DexFile` object graph for `ClassLoader` `cl_id`.
    fn get_or_materialize_dex_path_list(&mut self, cl_id: ObjId) -> EvalResult<EvalValue> {
        self.charge(1)?;
        if let Some(existing) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.classloader_path_lists.get(&cl_id).copied())
        {
            return Ok(EvalValue::Ref(existing));
        }
        let paths = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.classloader_dex_paths.get(&cl_id).cloned())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| vec![self.virtual_apk_path()]);
        let mut elements = Vec::with_capacity(paths.len());
        for dex_path in paths {
            self.charge(1)?;
            let classes = self.dex_classes_for_path(&dex_path)?;
            let cookie = self.next_dex_cookie();
            let df_val = self.alloc_android_obj(
                "Ldalvik/system/DexFile;",
                AndroidObj::DexFile {
                    path: dex_path.clone(),
                    closed: false,
                    classes,
                    cookie,
                },
            )?;
            let EvalValue::Ref(df_id) = df_val else {
                return refuse(Reason::Unmodelled, "DexFile allocation");
            };
            let elem_val = self.alloc_android_obj(
                "Ldalvik/system/DexPathList$Element;",
                AndroidObj::DexPathElement {
                    dex_file: df_id,
                    path: dex_path,
                },
            )?;
            let EvalValue::Ref(elem_id) = elem_val else {
                return refuse(Reason::Unmodelled, "DexPathList$Element allocation");
            };
            elements.push(elem_id);
        }
        let pl_val = self.alloc_android_obj(
            "Ldalvik/system/DexPathList;",
            AndroidObj::DexPathList { elements },
        )?;
        if let EvalValue::Ref(pl_id) = pl_val {
            if let Some(sb) = &mut self.sandbox {
                sb.android.classloader_path_lists.insert(cl_id, pl_id);
            }
        }
        Ok(pl_val)
    }

    fn handle_dex_file_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "DexFile.<init> receiver"))?;
        if !matches!(desc, "(Ljava/lang/String;)V" | "(Ljava/io/File;)V") {
            return refuse(Reason::Unmodelled, "DexFile constructor");
        }
        let path_arg = args
            .get(1)
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "DexFile.<init> path"))?;
        let raw_path = self.read_path_arg(&path_arg, "DexFile(null)")?;
        let norm = self.resolve_vfs_path(&raw_path);
        let (captured, _) = self.capture_vfs_dex_path(&norm)?;
        if !captured && !self.is_virtual_apk_path(&norm) {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some(&norm),
                "DexFile source not found",
            );
        }
        let classes = self.dex_classes_for_path(&norm)?;
        let cookie = self.next_dex_cookie();
        self.init_android_obj(
            &recv,
            "Ldalvik/system/DexFile;",
            AndroidObj::DexFile {
                path: norm,
                closed: false,
                classes,
                cookie,
            },
        )?;
        Ok(None)
    }

    fn handle_dex_file_load_dex(&mut self, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let src_arg = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "DexFile.loadDex arg"))?;
        let src_path = self.read_str_req(&src_arg, "DexFile.loadDex(null)")?;
        let norm = self.resolve_vfs_path(&src_path);
        let (captured, _) = self.capture_vfs_dex_path(&norm)?;
        if !captured && !self.is_virtual_apk_path(&norm) {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some(&norm),
                "DexFile.loadDex source not found",
            );
        }
        let classes = self.dex_classes_for_path(&norm)?;
        let cookie = self.next_dex_cookie();
        self.alloc_android_obj(
            "Ldalvik/system/DexFile;",
            AndroidObj::DexFile {
                path: norm,
                closed: false,
                classes,
                cookie,
            },
        )
        .map(Some)
    }

    fn resolve_class_by_binary_name(
        &mut self,
        binary_name: &str,
        captured_dex: bool,
        initialize: bool,
    ) -> EvalResult<Option<EvalValue>> {
        if binary_name.is_empty() || binary_name.contains('/') {
            return self.throw_runtime(
                "Ljava/lang/ClassNotFoundException;",
                Some(binary_name),
                "ClassNotFoundException",
            );
        }
        let desc = if binary_name.starts_with('[') {
            binary_name.replace('.', "/")
        } else {
            format!("L{};", binary_name.replace('.', "/"))
        };
        let p = self.cx.program;
        let in_program = p
            .symbols()
            .lookup_type(&desc)
            .is_some_and(|ty| self.is_program_class(ty) || p.class_decl(ty).is_some());
        let in_framework = p.framework().and_then(|f| f.find(&desc)).is_some();
        if in_program
            || in_framework
            || is_known_sandbox_class(&desc)
            || jdk::class_api(&desc).is_some()
        {
            if let Some(ty) = p.symbols().lookup_type(&desc) {
                if initialize {
                    self.note_init(ty);
                    if self.is_program_class(ty) {
                        self.ensure_clinit(ty)?;
                    }
                }
            }
            return Ok(Some(EvalValue::Class(Rc::from(desc))));
        }
        if captured_dex {
            self.record_missing_env(
                MissingEnvKind::Method,
                &desc,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                format!("stage-2 dynamic DEX class {binary_name} (captured in artifacts)"),
            );
            return refuse(
                Reason::Unmodelled,
                "stage-2 dynamic DEX class (captured in artifacts)",
            );
        }
        self.throw_runtime(
            "Ljava/lang/ClassNotFoundException;",
            Some(binary_name),
            "ClassNotFoundException",
        )
    }

    fn handle_class_for_name_3(
        &mut self,
        name_arg: &EvalValue,
        init_arg: &EvalValue,
        loader_arg: Option<&EvalValue>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let binary_name = self.read_str_req(name_arg, "Class.forName(null)")?;
        let initialize = match init_arg {
            EvalValue::I32(b) => *b != 0,
            EvalValue::Opaque(_) => {
                return refuse(Reason::Opaque, "opaque Class.forName initialize flag");
            }
            _ => return refuse(Reason::Unmodelled, "Class.forName initialize flag"),
        };
        let captured_dex = loader_arg.is_some_and(|l| {
            matches!(
                self.android_obj(l),
                Some(AndroidObj::ClassLoader {
                    captured_dex: true,
                    ..
                })
            )
        });
        self.resolve_class_by_binary_name(&binary_name, captured_dex, initialize)
    }

    fn try_classloader_call(
        &mut self,
        recv_id: ObjId,
        captured_dex: bool,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;" | "(Ljava/lang/String;Z)Ljava/lang/Class;",
            ) => {
                let cls_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bin = self.read_str_req(&cls_arg, "ClassLoader.loadClass(null)")?;
                    self.resolve_class_by_binary_name(&bin, captured_dex, false)
                })())
            }
            ("getResourceAsStream", "(Ljava/lang/String;)Ljava/io/InputStream;") => {
                let res_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let raw =
                        self.read_str_req(&res_arg, "ClassLoader.getResourceAsStream(null)")?;
                    self.open_resource_stream(&raw, None)
                })())
            }
            ("getParent", "()Ljava/lang/ClassLoader;") => Some((|| {
                self.charge(1)?;
                let parent = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| sb.android.classloader_parents.get(&recv_id).copied())
                    .map_or(EvalValue::Null, EvalValue::Ref);
                Ok(Some(parent))
            })()),
            _ => None,
        }
    }

    fn try_dex_file_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getName", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let path = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::DexFile { path, .. }) => path.clone(),
                    _ => return refuse(Reason::Unmodelled, "not a DexFile"),
                };
                self.alloc_str(&path).map(Some)
            })()),
            ("entries", "()Ljava/util/Enumeration;") => Some((|| {
                self.charge(1)?;
                let classes = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::DexFile {
                        classes, closed, ..
                    }) => {
                        if *closed {
                            return self.throw_runtime(
                                "Ljava/lang/IllegalStateException;",
                                Some("DexFile closed"),
                                "DexFile closed",
                            );
                        }
                        Rc::clone(classes)
                    }
                    _ => return refuse(Reason::Unmodelled, "not a DexFile"),
                };
                self.alloc_android_obj(
                    "Ljava/util/Enumeration;",
                    AndroidObj::StringEnumeration {
                        items: classes,
                        idx: 0,
                    },
                )
                .map(Some)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::DexFile { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            ("loadClass", "(Ljava/lang/String;Ljava/lang/ClassLoader;)Ljava/lang/Class;") => {
                let cls_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let raw = self.read_str_req(&cls_arg, "DexFile.loadClass(null)")?;
                    let bin = raw.replace('/', ".");
                    let captured_dex = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::DexFile { path, .. }) => *path != self.virtual_apk_path(),
                        _ => true,
                    };
                    self.resolve_class_by_binary_name(&bin, captured_dex, false)
                })())
            }
            _ => None,
        }
    }

    fn try_string_enumeration_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("hasMoreElements", "()Z") => Some((|| {
                self.charge(1)?;
                let has_more = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::StringEnumeration { items, idx }) => *idx < items.len(),
                    _ => false,
                };
                Ok(Some(EvalValue::boolean(has_more)))
            })()),
            ("nextElement", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let next_item = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::StringEnumeration { items, idx }) => items.get(*idx).cloned(),
                    _ => None,
                };
                match next_item {
                    Some(text) => {
                        if let Some(AndroidObj::StringEnumeration { idx, .. }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            *idx += 1;
                        }
                        self.alloc_str(&text).map(Some)
                    }
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("enumeration exhausted"),
                        "Enumeration.nextElement",
                    ),
                }
            })()),
            _ => None,
        }
    }

    fn try_activity_thread_call(
        &mut self,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "getApplication" | "getInitialApplication" | "currentApplication",
                "()Landroid/app/Application;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_initial_application().map(Some)
            })()),
            ("currentPackageName" | "getProcessName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            ("getPackageManager", "()Landroid/content/pm/IPackageManager;") => Some((|| {
                self.charge(1)?;
                self.current_ipackage_manager().map(Some)
            })(
            )),
            _ => self.try_packer_activity_thread_call(name, desc),
        }
    }

    /// Reads an APK entry (falling back to VFS) as a sandbox `InputStream` for
    /// `Class.getResourceAsStream` and `ClassLoader.getResourceAsStream`.
    pub(crate) fn open_resource_stream(
        &mut self,
        raw: &str,
        owner_class_desc: Option<&str>,
    ) -> EvalResult<Option<EvalValue>> {
        let candidates: Vec<String> = if let Some(stripped) = raw.strip_prefix('/') {
            vec![stripped.to_owned()]
        } else if let Some(owner) = owner_class_desc {
            let pkg_dir = owner
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .and_then(|s| s.rsplit_once('/').map(|(p, _)| p));
            match pkg_dir {
                Some(dir) if !dir.is_empty() => vec![format!("{dir}/{raw}"), raw.to_owned()],
                _ => vec![raw.to_owned()],
            }
        } else {
            vec![raw.to_owned()]
        };

        for cand in &candidates {
            if let Some(bytes) = self.read_apk_entry_bounded(cand)? {
                return self.wrap_sandbox_input_stream(bytes).map(Some);
            }
        }
        for cand in &candidates {
            let vfs_path = format!("/{cand}");
            let maybe_rc = self
                .sandbox
                .as_ref()
                .and_then(|sb| sb.vfs.read_rc(&vfs_path));
            if let Some(rc_bytes) = maybe_rc {
                self.charge(rc_bytes.len() as u64)?;
                return self.wrap_sandbox_input_stream(rc_bytes.to_vec()).map(Some);
            }
        }
        Ok(Some(EvalValue::Null))
    }

    // =========================================================================
    // SystemProperties lookup (synced with DeviceProfile)
    // =========================================================================

    fn lookup_system_property(&self, key: &str) -> Option<String> {
        let device = self.policy.sandbox.device;
        let val: &str = match key {
            "ro.product.model" | "ro.product.system.model" => device.model(),
            "ro.product.brand" | "ro.product.system.brand" => device.brand(),
            "ro.product.manufacturer" | "ro.product.system.manufacturer" => device.manufacturer(),
            "ro.product.device" | "ro.product.system.device" => device.device(),
            "ro.product.name" | "ro.product.system.name" => device.product(),
            "ro.build.fingerprint" | "ro.system.build.fingerprint" => device.fingerprint(),
            "ro.build.id" => device.build_id(),
            "ro.build.display.id" => device.display(),
            "ro.build.version.release" => device.android_release(),
            "ro.build.version.sdk" => return Some(device.sdk_int().to_string()),
            "ro.build.tags" => "release-keys",
            "ro.build.type" => "user",
            "ro.debuggable" | "ro.kernel.qemu" => "0",
            "ro.secure" => "1",
            "ro.hardware" => device.hardware(),
            "ro.board.platform" | "ro.product.board" => device.board(),
            "ro.product.cpu.abi" => device
                .supported_abis()
                .first()
                .copied()
                .unwrap_or("arm64-v8a"),
            "ro.product.cpu.abilist" => return Some(device.supported_abis().join(",")),
            _ => return None,
        };
        Some(val.to_owned())
    }

    // =========================================================================
    // Deterministic Inline Thread / Handler / Looper Execution
    // =========================================================================

    fn next_thread_name(&mut self) -> String {
        let Some(sb) = &mut self.sandbox else {
            return "Thread-0".to_owned();
        };
        let idx = sb.android.next_thread_idx;
        sb.android.next_thread_idx = idx.saturating_add(1);
        format!("Thread-{idx}")
    }

    fn handle_thread_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Thread.<init> receiver"))?;
        let (runnable, name) = match desc {
            "()V" => (None, self.next_thread_name()),
            "(Ljava/lang/Runnable;)V" => {
                let r = args.get(1).cloned().filter(|v| !v.is_null());
                (r, self.next_thread_name())
            }
            "(Ljava/lang/String;)V" => {
                let n = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "Thread.<init> name"))?;
                let s = self.read_str_req(&n, "Thread(null)")?;
                (None, s)
            }
            "(Ljava/lang/Runnable;Ljava/lang/String;)V" => {
                let r = args.get(1).cloned().filter(|v| !v.is_null());
                let n = args
                    .get(2)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "Thread.<init> name"))?;
                let s = self.read_str_req(&n, "Thread(runnable, null)")?;
                (r, s)
            }
            _ => return refuse(Reason::Unmodelled, "Thread constructor"),
        };
        self.init_android_obj_preserving_subclass(
            &recv,
            "Ljava/lang/Thread;",
            AndroidObj::Thread {
                runnable,
                name,
                started: false,
            },
        )?;
        Ok(None)
    }

    fn try_thread_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("start", "()V") => Some((|| {
                self.charge(1)?;
                let already_started = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::Thread { started: true, .. })
                );
                if already_started {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalThreadStateException;",
                        Some("Thread already started"),
                        "IllegalThreadStateException",
                    );
                }
                if let Some(AndroidObj::Thread { started, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *started = true;
                }
                // Java Thread.start() always invokes this.run(); invoke_runnable_inline runs
                // any program override of run() first and falls back to the wrapped Runnable
                // only when run() is not overridden.
                self.invoke_runnable_inline(&EvalValue::Ref(recv_id))?;
                Ok(None)
            })()),
            ("run", "()V") => Some((|| {
                self.charge(1)?;
                let runnable = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Thread { runnable, .. }) => runnable.clone(),
                    _ => None,
                };
                if let Some(target) = runnable {
                    self.invoke_runnable_inline(&target)?;
                }
                Ok(None)
            })()),
            ("join", "()V" | "(J)V" | "(JI)V") => Some(self.charge(1).map(|()| None)),
            ("getName", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let tname = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Thread { name, .. }) => name.clone(),
                    _ => "Thread-0".to_owned(),
                };
                self.alloc_str(&tname).map(Some)
            })()),
            ("setName", "(Ljava/lang/String;)V") => {
                let name_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let new_name = self.read_str_req(&name_arg, "Thread.setName(null)")?;
                    if let Some(AndroidObj::Thread { name, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *name = new_name;
                    }
                    Ok(None)
                })())
            }
            ("isAlive", "()Z") => Some(self.charge(1).map(|()| Some(EvalValue::boolean(false)))),
            ("getId", "()J") => Some(self.charge(1).map(|()| Some(EvalValue::I64(1)))),
            _ => None,
        }
    }

    fn handle_handler_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Handler.<init> receiver"))?;
        if !matches!(desc, "()V" | "(Landroid/os/Looper;)V") {
            return refuse(Reason::Unmodelled, "Handler constructor");
        }
        self.init_android_obj_preserving_subclass(
            &recv,
            "Landroid/os/Handler;",
            AndroidObj::Handler,
        )?;
        Ok(None)
    }

    fn try_handler_call(
        &mut self,
        _recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("post" | "postAtFrontOfQueue", "(Ljava/lang/Runnable;)Z") => {
                let runnable = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if runnable.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "Handler.post(null)",
                        );
                    }
                    self.invoke_runnable_inline(&runnable)?;
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("postDelayed" | "postAtTime", "(Ljava/lang/Runnable;J)Z") => {
                let runnable = args.get(1)?.clone();
                let delay_ms = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    if runnable.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "Handler.postDelayed(null)",
                        );
                    }
                    if name == "postDelayed" && delay_ms > 0 {
                        if let Some(sb) = &mut self.sandbox {
                            sb.advance_clock_ms(delay_ms);
                        }
                    }
                    self.invoke_runnable_inline(&runnable)?;
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("getLooper", "()Landroid/os/Looper;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj("Landroid/os/Looper;", AndroidObj::Looper)
                    .map(Some)
            })),
            _ => None,
        }
    }

    fn try_looper_call(&mut self, name: &str, desc: &str) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getThread", "()Ljava/lang/Thread;") => Some(self.charge(1).and_then(|()| {
                let id = self.heap.alloc(Obj::Thread)?;
                Ok(Some(EvalValue::Ref(id)))
            })),
            _ => None,
        }
    }

    /// Synchronously executes `target.run()V` inside the sandbox call stack, enforcing
    /// `call_depth` and `fuel` bounds with zero OS threads.
    fn invoke_runnable_inline(&mut self, target: &EvalValue) -> EvalResult<()> {
        if target.is_null() {
            return Ok(());
        }
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "inline runnable call depth");
        }
        let EvalValue::Ref(id) = target else {
            return refuse(Reason::Unmodelled, "non-object Runnable");
        };
        let class_desc = match self.heap.get(*id) {
            Some(Obj::Scratch(s)) => s.class.to_string(),
            _ => return Ok(()),
        };
        let is_prog = self
            .cx
            .program
            .symbols()
            .lookup_type(&class_desc)
            .is_some_and(|t| self.is_program_class(t));
        if is_prog {
            if let Ok((mid, _, is_interface)) =
                self.resolve_vm_program_method(&class_desc, "run", "()V", false, None, true)
            {
                let kind = if is_interface {
                    InvokeKind::Interface
                } else {
                    InvokeKind::Virtual
                };
                self.reflect_depth += 1;
                let res = self.invoke_inner(kind, mid, std::slice::from_ref(target));
                self.reflect_depth -= 1;
                res?;
                return Ok(());
            }
        }
        // If target is a Thread with a wrapped Runnable, execute that Runnable.
        let wrapped = match self.android_obj_by_id(*id) {
            Some(AndroidObj::Thread { runnable, .. }) => runnable.clone(),
            _ => None,
        };
        if let Some(inner) = wrapped {
            self.reflect_depth += 1;
            let res = self.invoke_runnable_inline(&inner);
            self.reflect_depth -= 1;
            res?;
        }
        Ok(())
    }

    // =========================================================================
    // Sandbox Reflective Framework Handles (Method / Constructor / Field)
    // =========================================================================

    fn try_framework_reflect_call(
        &mut self,
        recv_id: ObjId,
        aobj: &AndroidObj,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let reflect_cls = match aobj {
            AndroidObj::FrameworkMethod { .. } => "Ljava/lang/reflect/Method;",
            AndroidObj::FrameworkCtor { .. } => "Ljava/lang/reflect/Constructor;",
            AndroidObj::FrameworkField { .. } => "Ljava/lang/reflect/Field;",
            _ => return None,
        };
        let res = match (name, desc) {
            ("setAccessible", "(Z)V") => {
                let flag = args.get(1)?.as_i32()? != 0;
                (|| {
                    self.charge(1)?;
                    if let Some(
                        AndroidObj::FrameworkMethod { accessible, .. }
                        | AndroidObj::FrameworkCtor { accessible, .. }
                        | AndroidObj::FrameworkField { accessible, .. },
                    ) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *accessible = flag;
                    }
                    Ok(None)
                })()
            }
            ("isAccessible", "()Z") => {
                let acc = match aobj {
                    AndroidObj::FrameworkMethod { accessible, .. }
                    | AndroidObj::FrameworkCtor { accessible, .. }
                    | AndroidObj::FrameworkField { accessible, .. } => *accessible,
                    _ => false,
                };
                self.charge(1).map(|()| Some(EvalValue::boolean(acc)))
            }
            ("getName", "()Ljava/lang/String;") => {
                let mname = match aobj {
                    AndroidObj::FrameworkMethod { name, .. }
                    | AndroidObj::FrameworkField { name, .. } => name.clone(),
                    AndroidObj::FrameworkCtor { class, .. } => class
                        .strip_prefix('L')
                        .and_then(|s| s.strip_suffix(';'))
                        .map_or_else(|| class.clone(), |s| s.replace('/', ".")),
                    _ => return None,
                };
                self.charge(1)
                    .and_then(|()| self.alloc_str(&mname).map(Some))
            }
            ("getDeclaringClass", "()Ljava/lang/Class;") => {
                let cls = match aobj {
                    AndroidObj::FrameworkMethod { class, .. }
                    | AndroidObj::FrameworkCtor { class, .. }
                    | AndroidObj::FrameworkField { class, .. } => class.clone(),
                    _ => return None,
                };
                self.charge(1)
                    .map(|()| Some(EvalValue::Class(Rc::from(cls))))
            }
            ("getReturnType", "()Ljava/lang/Class;") => match aobj {
                AndroidObj::FrameworkMethod { desc: mdesc, .. } => {
                    let ret = mdesc
                        .rsplit_once(')')
                        .map_or("Ljava/lang/Object;", |(_, r)| r)
                        .to_owned();
                    self.charge(1)
                        .map(|()| Some(EvalValue::Class(Rc::from(ret))))
                }
                _ => return None,
            },
            ("getType", "()Ljava/lang/Class;") => match aobj {
                AndroidObj::FrameworkField { ty, .. } => {
                    let t = ty.clone();
                    self.charge(1).map(|()| Some(EvalValue::Class(Rc::from(t))))
                }
                _ => return None,
            },
            ("getParameterTypes" | "getParameterCount", _) => {
                let mdesc = match aobj {
                    AndroidObj::FrameworkMethod { desc: d, .. }
                    | AndroidObj::FrameworkCtor { desc: d, .. } => d.clone(),
                    _ => return None,
                };
                let is_count = name == "getParameterCount";
                (|| {
                    self.charge(1)?;
                    let (params, _) = dexrs_ir::split_method_descriptor(&mdesc)
                        .ok_or(Refusal::new(Reason::Unmodelled, "framework method desc"))?;
                    if is_count {
                        return Ok(Some(EvalValue::I32(params.len() as i32)));
                    }
                    let vals: Vec<EvalValue> = params
                        .into_iter()
                        .map(|p| EvalValue::Class(Rc::from(p)))
                        .collect();
                    self.heap
                        .array("[Ljava/lang/Class;", ArrData::L(vals))
                        .map(Some)
                })()
            }
            ("getModifiers", "()I") => {
                let is_static = match aobj {
                    AndroidObj::FrameworkMethod { is_static, .. }
                    | AndroidObj::FrameworkField { is_static, .. } => *is_static,
                    AndroidObj::FrameworkCtor { .. } => false,
                    _ => return None,
                };
                let bits = 0x0001 | if is_static { 0x0008 } else { 0 };
                self.charge(1).map(|()| Some(EvalValue::I32(bits)))
            }
            ("invoke", "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;") => {
                let AndroidObj::FrameworkMethod {
                    class,
                    name: mname,
                    desc: mdesc,
                    is_static,
                    ..
                } = aobj.clone()
                else {
                    return None;
                };
                let recv = args.get(1)?.clone();
                let arg_arr = args.get(2)?.clone();
                self.sandbox_framework_method_invoke(
                    &class, &mname, &mdesc, is_static, &recv, &arg_arr,
                )
            }
            ("newInstance", "([Ljava/lang/Object;)Ljava/lang/Object;") => {
                let AndroidObj::FrameworkCtor {
                    class, desc: cdesc, ..
                } = aobj.clone()
                else {
                    return None;
                };
                let arg_arr = args.get(1)?.clone();
                self.sandbox_framework_ctor_new_instance(&class, &cdesc, &arg_arr)
            }
            (
                "get" | "getBoolean" | "getByte" | "getShort" | "getChar" | "getInt" | "getLong"
                | "getFloat" | "getDouble",
                _,
            ) => {
                let AndroidObj::FrameworkField {
                    class,
                    name: fname,
                    ty,
                    is_static,
                    ..
                } = aobj.clone()
                else {
                    return None;
                };
                let recv = args.get(1)?.clone();
                let which = name.to_owned();
                self.sandbox_framework_field_get(&which, &class, &fname, &ty, is_static, &recv)
            }
            (
                "set" | "setBoolean" | "setByte" | "setShort" | "setChar" | "setInt" | "setLong"
                | "setFloat" | "setDouble",
                _,
            ) => {
                let AndroidObj::FrameworkField {
                    class,
                    name: fname,
                    ty,
                    is_static,
                    ..
                } = aobj.clone()
                else {
                    return None;
                };
                let recv = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                let which = name.to_owned();
                self.sandbox_framework_field_set(
                    &which,
                    (&class, &fname, &ty, is_static),
                    &recv,
                    &val,
                )
            }
            _ => return None,
        };
        Some(self.ensure_pending_exception(reflect_cls, name, res))
    }

    /// Infers `is_static` for a framework method `(class, name, desc)` from program `method_decl` /
    /// `framework_methods`, embedded framework metadata, `jdk::MEMBERS`, and built-in sandbox
    /// method signatures.
    fn infer_framework_method_staticness(
        &self,
        class: &str,
        name: &str,
        desc: &str,
    ) -> Option<bool> {
        let p = self.cx.program;
        let syms = p.symbols();
        if let Some(ty) = syms.lookup_type(class) {
            if let (Some(name_id), Some(proto_id)) =
                (syms.lookup_string(name), syms.lookup_proto_desc(desc))
            {
                if let Some(mid) = syms.find_method(ty, name_id, proto_id) {
                    if let Some(decl) = p.method_decl(mid) {
                        return Some(decl.access.is_static());
                    }
                }
            }
            for fm in p.framework_methods(ty, name) {
                if &*fm.descriptor == desc {
                    return Some(fm.decl.access.is_static());
                }
            }
        }
        if let Some(fw) = p.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for m in sc.methods() {
                    if m.name() == name && m.descriptor() == desc {
                        return Some(dexrs_model::AccessFlags(m.access()).is_static());
                    }
                }
                cur = sc.superclass();
            }
        }
        if jdk::lookup(class, name, desc).is_some() {
            return Some(jdk_member_is_static(class, name, desc));
        }
        if let Some((param_prefix, _)) = desc.rsplit_once(')') {
            let prefix = format!("{param_prefix})");
            if let Some((_, is_static)) = sandbox_builtin_method_sig(class, name, &prefix) {
                return Some(is_static);
            }
        }
        if is_context_class(class) {
            return Some(false);
        }
        None
    }

    /// Infers `is_static` for a framework field `(class, name)` from program `field_decl`,
    /// embedded framework metadata, `jdk::MEMBERS`, and built-in Android field classes.
    fn infer_framework_field_staticness(
        &self,
        class: &str,
        name: &str,
        ty_desc: &str,
    ) -> Option<bool> {
        let p = self.cx.program;
        let syms = p.symbols();
        if let (Some(cls_ty), Some(name_id), Some(field_ty)) = (
            syms.lookup_type(class),
            syms.lookup_string(name),
            syms.lookup_type(ty_desc),
        ) {
            if let Some(fid) = syms.find_field(cls_ty, name_id, field_ty) {
                if let Some(decl) = p.field_decl(fid) {
                    return Some(decl.access.is_static());
                }
            }
        }
        if let Some(fw) = p.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for f in sc.fields() {
                    if f.name() == name {
                        return Some(dexrs_model::AccessFlags(f.access()).is_static());
                    }
                }
                cur = sc.superclass();
            }
        }
        if jdk::MEMBERS
            .iter()
            .any(|row| row.is_field() && row.class == class && row.name == name)
        {
            return Some(true);
        }
        if let Some((_, is_static)) =
            crate::android_packer_sdk::resolve_packer_framework_field_sig(class, name)
        {
            return Some(is_static);
        }
        if matches!(
            class,
            "Landroid/content/pm/PackageInfo;"
                | "Landroid/content/pm/ApplicationInfo;"
                | "Ljava/lang/ClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;"
                | "Ldalvik/system/DexPathList;"
                | "Ldalvik/system/DexPathList$Element;"
                | "Ldalvik/system/DexFile;"
                | "Landroid/app/ActivityThread;"
        ) {
            return Some(false);
        }
        None
    }

    /// Resolves a framework method signature `(desc, is_static)` for sandbox reflection when
    /// `reflect::find_method` does not resolve it directly (for example hidden Android APIs such
    /// as `android.os.SystemProperties`, or `getDeclaredMethod` on a framework class).
    pub(crate) fn resolve_sandbox_framework_method_sig(
        &self,
        class: &str,
        name: &str,
        params: &[&str],
    ) -> Option<(String, bool)> {
        let param_prefix = format!("({})", params.concat());
        // 1. Check user mocks first, inferring accurate staticness from framework/JDK metadata.
        if let Some(sb) = &self.sandbox {
            for m in &sb.mocks {
                if m.member.is_method()
                    && &*m.member.class == class
                    && &*m.member.name == name
                    && m.member.descriptor.starts_with(&param_prefix)
                {
                    let is_static = self
                        .infer_framework_method_staticness(class, name, &m.member.descriptor)
                        .unwrap_or(true);
                    return Some((m.member.descriptor.to_string(), is_static));
                }
            }
        }
        // 2. Check program's framework method declarations.
        if let Some(ty) = self.cx.program.symbols().lookup_type(class) {
            for fm in self.cx.program.framework_methods(ty, name) {
                if fm.descriptor.starts_with(&param_prefix) {
                    return Some((fm.descriptor.into_string(), fm.decl.access.is_static()));
                }
            }
        }
        // 3. Check embedded framework class set (walking superclasses).
        if let Some(fw) = self.cx.program.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for m in sc.methods() {
                    if m.name() == name && m.descriptor().starts_with(&param_prefix) {
                        return Some((
                            m.descriptor().to_owned(),
                            dexrs_model::AccessFlags(m.access()).is_static(),
                        ));
                    }
                }
                cur = sc.superclass();
            }
        }
        // 4. Check pure-Rust JDK table.
        for row in jdk::MEMBERS {
            if !row.is_field()
                && row.class == class
                && row.name == name
                && row.descriptor.starts_with(&param_prefix)
            {
                return Some((
                    row.descriptor.to_owned(),
                    jdk_member_is_static(row.class, row.name, row.descriptor),
                ));
            }
        }
        // 5. Built-in sandbox Android/IO/malware-env method table.
        sandbox_builtin_method_sig(class, name, &param_prefix)
    }

    /// Resolves a framework constructor descriptor `(<params>)V` for sandbox reflection.
    pub(crate) fn resolve_sandbox_framework_ctor_sig(
        &self,
        class: &str,
        params: &[&str],
    ) -> Option<String> {
        let desc = format!("({})V", params.concat());
        if let Some(fw) = self.cx.program.framework() {
            if let Some(sc) = fw.find(class) {
                if sc
                    .methods()
                    .any(|m| m.name() == "<init>" && m.descriptor() == desc)
                {
                    return Some(desc);
                }
            }
        }
        if is_constructible_android_class(class)
            || jdk::lookup(class, "<init>", &desc).is_some()
            || self.has_sandbox_session()
        {
            return Some(desc);
        }
        None
    }

    /// Resolves a framework field `(ty, is_static)` for sandbox reflection.
    pub(crate) fn resolve_sandbox_framework_field_sig(
        &self,
        class: &str,
        name: &str,
    ) -> Option<(String, bool)> {
        if let Some(sb) = &self.sandbox {
            for m in &sb.mocks {
                if !m.member.is_method() && &*m.member.class == class && &*m.member.name == name {
                    let is_static = self
                        .infer_framework_field_staticness(class, name, &m.member.descriptor)
                        .unwrap_or(true);
                    return Some((m.member.descriptor.to_string(), is_static));
                }
            }
        }
        if let Some(fw) = self.cx.program.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for f in sc.fields() {
                    if f.name() == name {
                        return Some((
                            f.descriptor().to_owned(),
                            dexrs_model::AccessFlags(f.access()).is_static(),
                        ));
                    }
                }
                cur = sc.superclass();
            }
        }
        for row in jdk::MEMBERS {
            if row.is_field() && row.class == class && row.name == name {
                return Some((row.descriptor.to_owned(), true));
            }
        }
        match (class, name) {
            (
                "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;"
                | "Ljava/lang/ClassLoader;",
                "pathList",
            ) => return Some(("Ldalvik/system/DexPathList;".to_owned(), false)),
            (
                "Ljava/lang/ClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;",
                "parent",
            ) => return Some(("Ljava/lang/ClassLoader;".to_owned(), false)),
            ("Ldalvik/system/DexPathList;", "dexElements") => {
                return Some(("[Ldalvik/system/DexPathList$Element;".to_owned(), false));
            }
            ("Ldalvik/system/DexPathList$Element;", "dexFile") => {
                return Some(("Ldalvik/system/DexFile;".to_owned(), false));
            }
            ("Ldalvik/system/DexPathList$Element;", "path" | "file") => {
                return Some(("Ljava/io/File;".to_owned(), false));
            }
            ("Ldalvik/system/DexFile;", "mFileName") => {
                return Some(("Ljava/lang/String;".to_owned(), false));
            }
            ("Ldalvik/system/DexFile;", "mCookie" | "mInternalCookie") => {
                return Some(("Ljava/lang/Object;".to_owned(), false));
            }
            ("Landroid/app/ActivityThread;", "mInitialApplication") => {
                return Some(("Landroid/app/Application;".to_owned(), false));
            }
            _ => {}
        }
        crate::android_packer_sdk::resolve_packer_framework_field_sig(class, name)
    }

    #[allow(
        clippy::cast_precision_loss,
        reason = "JLS §5.1.2 widening to float/double rounds to nearest, as Rust's casts do"
    )]
    fn sandbox_framework_field_get(
        &mut self,
        which: &str,
        class: &str,
        name: &str,
        ty: &str,
        is_static: bool,
        recv: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let val = if is_static {
            if let Some(mocked) = self.try_mock_field(class, name, ty) {
                mocked?
            } else if let Some(android) = self.try_android_static_field(class, name, ty) {
                android?
            } else if let Some(row) = jdk::lookup(class, name, ty) {
                if let Some(imp) = row.imp {
                    imp(self, row, &[])?
                        .ok_or(Refusal::new(Reason::Unmodelled, "framework static field"))?
                } else {
                    return refuse(Reason::Unmodelled, "unmodelled framework static field");
                }
            } else {
                return refuse(Reason::Unmodelled, "unmodelled framework static field");
            }
        } else {
            if recv.is_null() {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "Field.get(null)",
                );
            }
            match self.try_android_instance_get_by_name(recv, class, name, ty)? {
                Some(v) => v,
                None => return refuse(Reason::Unmodelled, "unmodelled framework instance field"),
            }
        };
        match (which, ty) {
            ("get", t) if !is_reference(t) => {
                let kind = BoxKind::of_prim(t)
                    .ok_or(Refusal::new(Reason::Unmodelled, "field primitive type"))?;
                let bits = match (&val, kind) {
                    (EvalValue::I32(x), BoxKind::Boolean) => i64::from(*x != 0),
                    (EvalValue::I32(x), BoxKind::Char) => i64::from(*x as u16),
                    (EvalValue::I32(x), BoxKind::Float) => i64::from(*x as u32),
                    (EvalValue::I32(x), BoxKind::Byte | BoxKind::Short | BoxKind::Int) => {
                        i64::from(*x)
                    }
                    (EvalValue::I64(x), BoxKind::Long | BoxKind::Double) => *x,
                    _ => return refuse(Reason::Unmodelled, "field value"),
                };
                Ok(Some(EvalValue::Ref(
                    self.heap.alloc(Obj::Boxed(kind, bits))?,
                )))
            }
            ("get", _)
            | ("getBoolean", "Z")
            | ("getByte", "B")
            | ("getChar", "C")
            | ("getShort", "B" | "S")
            | ("getInt", "B" | "S" | "C" | "I")
            | ("getLong", "J")
            | ("getFloat", "F")
            | ("getDouble", "D") => Ok(Some(val)),
            ("getLong", "B" | "S" | "C" | "I") => match val {
                EvalValue::I32(x) => Ok(Some(EvalValue::I64(i64::from(x)))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getFloat", "B" | "S" | "C" | "I") => match val {
                EvalValue::I32(x) => Ok(Some(EvalValue::float(x as f32))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getFloat", "J") => match val {
                EvalValue::I64(x) => Ok(Some(EvalValue::float(x as f32))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "B" | "S" | "C" | "I") => match val {
                EvalValue::I32(x) => Ok(Some(EvalValue::double(f64::from(x)))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "J") => match val {
                EvalValue::I64(x) => Ok(Some(EvalValue::double(x as f64))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "F") => match val {
                EvalValue::I32(bits) => Ok(Some(EvalValue::double(f64::from(f32::from_bits(
                    bits as u32,
                ))))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            _ => self.throw_runtime(
                "Ljava/lang/IllegalArgumentException;",
                Some("field type mismatch"),
                "IllegalArgumentException",
            ),
        }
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
        | ("Landroid/app/ActivityThread;", "currentPackageName", "()") => {
            ("Ljava/lang/String;", true)
        }
        ("Landroid/os/SystemProperties;", "getInt", "(Ljava/lang/String;I)")
        | ("Landroid/os/Process;", "myPid" | "myUid" | "myTid", "()")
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
            "loadClass",
            "(Ljava/lang/String;)" | "(Ljava/lang/String;Z)",
        )
        | ("Ldalvik/system/DexFile;", "loadClass", "(Ljava/lang/String;Ljava/lang/ClassLoader;)") => {
            ("Ljava/lang/Class;", false)
        }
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
        | ("Ljava/lang/Thread;", "start" | "run" | "join", "()")
        | ("Ljava/io/ByteArrayOutputStream;", "write", "(I)" | "([B)" | "([BII)") => ("V", false),
        ("Ldalvik/system/DexFile;" | "Ljava/lang/Thread;", "getName", "()")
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
    match cls {
        "Ldalvik/system/PathClassLoader;"
        | "Ldalvik/system/DexClassLoader;"
        | "Ldalvik/system/InMemoryDexClassLoader;" => Some("Ldalvik/system/BaseDexClassLoader;"),
        "Ldalvik/system/BaseDexClassLoader;" => Some("Ljava/lang/ClassLoader;"),
        "Ljava/lang/ClassLoader;"
        | "Ldalvik/system/DexPathList;"
        | "Ldalvik/system/DexPathList$Element;"
        | "Ldalvik/system/DexFile;"
        | "Landroid/app/ActivityThread;"
        | "Landroid/os/UserHandle;"
        | "Landroid/content/Context;" => Some("Ljava/lang/Object;"),
        "Landroid/app/Application;" | "Landroid/app/Activity;" | "Landroid/app/Service;" => {
            Some("Landroid/content/ContextWrapper;")
        }
        "Landroid/content/ContextWrapper;" => Some("Landroid/content/Context;"),
        "Ljava/util/LinkedHashMap;" => Some("Ljava/util/HashMap;"),
        "Ljava/util/HashMap;" => Some("Ljava/util/AbstractMap;"),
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
