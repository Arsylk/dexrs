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

use crate::device::DeviceProfile;
use crate::eval::{Evaluator, MethodNames};
use crate::jdk::{self, java_hash};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::{MissingEnvKind, truncate_utf8_bytes};
use crate::value::{ArrData, BoxKind, EvalValue, Obj, ObjId, ScratchObj, is_reference};
use crate::vfs;

mod art;
mod channel;
mod context;
mod data;
pub(crate) mod files;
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
        /// Package and class name of an explicit intent's target.
        component: Option<(String, String)>,
    },
    Uri(String),
    File(String),
    Path(String),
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
        path: String,
        data: Rc<[u8]>,
        pos: usize,
        closed: bool,
    },
    /// `java.io.RandomAccessFile` over a sandbox VFS path.
    RandomAccessFile {
        path: String,
        /// The content of a file outside the app's storage, as it was when it was opened.
        fixed: Option<Rc<[u8]>>,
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
    ZipFile {
        name: String,
        source: ZipSource,
        closed: bool,
    },
    /// An annotation reflection returned.
    Annotation(Rc<dexrs_model::ProgramAnnotation>),
    /// A generic `java.lang.reflect.Type` reflection returned.
    GenericType(Rc<crate::eval::GenericType>),
    /// An object of a class `java.lang.reflect.Proxy` made, with its `InvocationHandler`.
    Proxy(EvalValue),
    /// Any class registered in [`crate::registry::ClassRegistry`].
    Native(crate::registry::NativeHandle),
    FileDescriptor {
        fd: i32,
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
        /// `None` for one opened from memory.
        path: Option<String>,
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

impl AndroidObj {
    /// What the member dispatch reads of the object: a copy without the contents of the
    /// containers, whose members look them up by object id. A call must not cost the size of
    /// its receiver.
    fn dispatch_view(&self) -> Self {
        match self {
            Self::JsonObject(_) => Self::JsonObject(BTreeMap::new()),
            Self::JsonArray(_) => Self::JsonArray(Vec::new()),
            Self::Bundle(_) => Self::Bundle(BTreeMap::new()),
            other => other.clone(),
        }
    }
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
    /// Mutable JVM system properties set at runtime via `System.setProperty` (overriding the
    /// read-only Android/zygote defaults). Packers stash values here (e.g. a decrypted class
    /// prefix) that native code later reads back through `System.getProperty`.
    pub system_properties: BTreeMap<String, String>,
    /// Environment variables `Os.setenv` set (`Some`) or `Os.unsetenv` removed (`None`), over
    /// those the process started with.
    pub env: BTreeMap<String, Option<String>>,
    /// What `Locale.setDefault` set.
    pub locale: Option<EvalValue>,
    /// The one object `Resources.getSystem` returns.
    pub system_resources: Option<EvalValue>,
    /// The classes `java.lang.reflect.Proxy` made, by descriptor.
    pub proxy_classes: BTreeMap<Rc<str>, crate::eval::ProxyClass>,
    /// The notification channels the app created, by id.
    pub channels: BTreeMap<String, EvalValue>,
    /// The package `NotificationManager.setNotificationDelegate` set.
    pub notification_delegate: Option<String>,
    /// The version (`PRAGMA user_version`) of each database file, by path.
    pub databases: BTreeMap<String, i32>,
    /// The loggers of `java.util.logging`.
    pub logging: crate::registry::logging::LogState,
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
    /// Defining dynamic `ClassLoader` of each re-loaded stage-2 payload (by its DEX entry
    /// label), recorded the first time a loader that captured it resolves one of its classes:
    /// classes the payload's code then names resolve through the same loader, as in ART.
    pub stage2_defining_loaders: BTreeMap<String, ObjId>,
    /// Wave 16 packer SDK runtime graph and deterministic PRNG state.
    pub packer: crate::android_packer_sdk::PackerSdkState,
    /// Open synthetic file descriptors (`fd -> (vfs_path, optional_unlinked_bytes)`), used by
    /// `FileOutputStream.getFD()`, `android.system.Os.dup/close/readlink`, and `System.load("/proc/.../fd/N")`.
    pub open_fds: OpenFdTable,
    /// The descriptors open in the emulated process under the same number.
    pub native_fds: std::collections::BTreeSet<i32>,
    /// Position of each descriptor `Os.open` returned.
    pub fd_offsets: BTreeMap<i32, usize>,
    /// The bytes of `base.apk` while a stream over them is open.
    pub apk_file: Option<std::rc::Weak<[u8]>>,
    /// Monotonic counter for synthetic `Os.dup` file descriptors.
    pub next_dup_fd: i32,
    /// Framework objects programs compare by identity (the main thread, loopers, `ByteOrder` and
    /// `TimeUnit` constants, the default exception handler), by a key naming each.
    pub singletons: BTreeMap<String, EvalValue>,
    /// The thread running now, `None` for the main thread.
    pub running_thread: Option<EvalValue>,
    /// Threads constructed so far.
    pub threads_made: i64,
}

/// Table of open synthetic file descriptors (`fd -> (vfs_path, optional_unlinked_bytes)`).
pub type OpenFdTable = BTreeMap<i32, (String, Option<Rc<[u8]>>)>;

/// Whether `desc` is a framework class whose `new-instance` is permitted in `EvalMode::Sandbox`.
#[must_use]
pub(crate) fn is_constructible_android_class(desc: &str) -> bool {
    crate::registry::registry()
        .is_constructible(desc)
        .unwrap_or_else(|| jdk::is_exception_class(desc))
}

/// Whether `desc` is a framework class the sandbox models.
#[must_use]
pub(crate) fn is_known_sandbox_class(desc: &str) -> bool {
    crate::registry::registry().get(desc).is_some() || jdk::is_exception_class(desc)
}

/// The subtype relation of the framework classes the sandbox models.
#[must_use]
pub(crate) fn is_android_sandbox_subtype(sub: &str, sup: &str) -> bool {
    sub == sup
        || sup == "Ljava/lang/Object;"
        || crate::registry::registry()
            .is_subtype(sub, sup)
            .unwrap_or_else(|| jdk::is_jdk_exception_subtype(sub, sup))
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

/// The system services the sandbox answers for: `Context.getSystemService` names and the
/// classes of what it returns.
const SYSTEM_SERVICES: &[(&str, &str)] = &[
    ("phone", "Landroid/telephony/TelephonyManager;"),
    ("connectivity", "Landroid/net/ConnectivityManager;"),
    ("wifi", "Landroid/net/wifi/WifiManager;"),
    ("window", "Landroid/view/WindowManager;"),
    ("activity", "Landroid/app/ActivityManager;"),
    ("power", "Landroid/os/PowerManager;"),
    ("location", "Landroid/location/LocationManager;"),
    ("sensor", "Landroid/hardware/SensorManager;"),
    (
        "accessibility",
        "Landroid/view/accessibility/AccessibilityManager;",
    ),
    ("audio", "Landroid/media/AudioManager;"),
    ("device_policy", "Landroid/app/admin/DevicePolicyManager;"),
    ("notification", "Landroid/app/NotificationManager;"),
    ("clipboard", "Landroid/content/ClipboardManager;"),
    (
        "input_method",
        "Landroid/view/inputmethod/InputMethodManager;",
    ),
    ("package", "Landroid/content/pm/PackageManager;"),
    ("user", "Landroid/os/UserManager;"),
    ("locale", "Landroid/app/LocaleManager;"),
];

fn system_service_class(service_name: &str) -> &'static str {
    SYSTEM_SERVICES
        .iter()
        .find(|(name, _)| *name == service_name)
        .map_or("Ljava/lang/Object;", |(_, class)| class)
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

    /// Runs a modelled constructor on `recv`: gives a `new-instance` of the class its state, and
    /// attaches the state to an instance of a program subclass calling `super(..)`, which keeps
    /// its own class and fields.
    pub(crate) fn init_android_obj(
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

    /// API level gating the `/data/app` install layout (the sandbox VFS's, else the policy's).
    pub(crate) fn app_install_sdk_int(&self) -> i32 {
        self.sandbox.as_ref().map_or_else(
            || self.policy.sandbox.device.sdk_int(),
            |sb| sb.vfs.sdk_int(),
        )
    }

    /// Install paths (`base.apk`, code and native library directories) of the emulated package;
    /// the sandbox VFS holds the single source of truth.
    pub(crate) fn app_install(&self) -> crate::AppInstallPaths {
        self.sandbox.as_ref().map_or_else(
            || crate::AppInstallPaths::new("com.example.app", self.app_install_sdk_int()),
            |sb| sb.vfs.app_install().clone(),
        )
    }

    /// Install paths of `pkg`: the emulated package's own paths when `pkg` names it, otherwise
    /// the same deterministic layout derived for `pkg`.
    pub(crate) fn app_install_for(&self, pkg: &str) -> crate::AppInstallPaths {
        if pkg == self.effective_package_name() {
            self.app_install()
        } else {
            crate::AppInstallPaths::new(pkg, self.app_install_sdk_int())
        }
    }

    /// Whether `recv` is a program subclass instance whose class (or a program superclass)
    /// implements a non-static, non-private method `(name, desc)`.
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
                            if !md.access.is_static()
                                && !md.access.is_private()
                                && !md.access.is_abstract()
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    }

    /// Whether `recv` is an instance of a program class.
    pub(crate) fn is_program_subclass_instance(&self, recv: &EvalValue) -> bool {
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
        if let Some(text) = build_string(device, class, name) {
            return (ty == "Ljava/lang/String;")
                .then(|| self.charge(1).and_then(|()| self.alloc_str(&text)));
        }
        match (class, name, ty) {
            ("Landroid/os/Build;", "TIME", "J") => Some(
                self.charge(1)
                    .map(|()| EvalValue::I64(device.build_time_ms())),
            ),
            (
                "Landroid/os/Build;",
                "SUPPORTED_ABIS" | "SUPPORTED_64_BIT_ABIS" | "SUPPORTED_32_BIT_ABIS",
                "[Ljava/lang/String;",
            ) => {
                let all = device.supported_abis().iter().copied();
                let abis: Vec<&str> = all
                    .filter(|abi| match name {
                        "SUPPORTED_ABIS" => true,
                        name => abi.contains("64") == (name == "SUPPORTED_64_BIT_ABIS"),
                    })
                    .collect();
                Some(self.alloc_str_array(&abis))
            }
            ("Landroid/os/Build$VERSION;", "SDK_INT", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(device.sdk_int())))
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
        if (class, name, ty) == ("Landroid/system/ErrnoException;", "errno", "I") {
            self.charge(1)?;
            return Ok(self.errno_of(obj).map(|e| EvalValue::I32(e.0)));
        }
        if let Some(val) = self.try_packer_instance_get_by_name(obj, class, name, ty)? {
            return Ok(Some(val));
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
                    let info = make_app_info(&pkg, &self.app_install_for(&pkg));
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
                // 0 without the attribute, or without a manifest.
                ("icon", "I") => {
                    self.charge(1)?;
                    let icon = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.apk_ctx)
                        .and_then(dexrs_plugin::EvalApkContext::application_icon);
                    Ok(Some(EvalValue::I32(icon.unwrap_or(0) as i32)))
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
                    match path {
                        Some(path) => self.alloc_str(&path).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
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
            return self.try_sandbox_device_range_call(class, name, desc);
        }

        // 3. Instance / constructor calls
        let recv = args.first()?;
        if recv.is_null() {
            return None;
        }
        if matches!(kind, InvokeKind::Virtual | InvokeKind::Interface) {
            if let Some(res) = self.try_proxy_call(class, name, desc, args) {
                return Some(res);
            }
        }
        if name == "clone"
            && desc == "()Ljava/lang/Object;"
            && (class.starts_with('[')
                || (class == "Ljava/lang/Object;"
                    && self.heap.array_of(recv).is_ok_and(|a| a.is_some())))
        {
            return Some(self.clone_array(recv));
        }

        // The names with a `$` in a program depend on attributes the class may not have.
        if class == "Ljava/lang/Class;" && name == "getCanonicalName" {
            if let EvalValue::Class(cls) = recv {
                let name = jdk::stack::binary_class_name(cls);
                if cls.starts_with('L') && !name.contains('$') {
                    return Some(
                        self.charge(1)
                            .and_then(|()| self.alloc_str(&name).map(Some)),
                    );
                }
            }
        }

        if class == "Ljava/lang/String;" {
            return crate::registry::regex::string_member(self, name, desc, args);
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

        // `Charset.decode` and `encode`, which replace what they cannot map.
        if let (EvalValue::Ref(id), "decode" | "encode") = (recv, name) {
            if let Some(Obj::Charset(cs)) = self.heap.get(*id) {
                let cs = *cs;
                if let Some(res) = self.try_charset_buffer_call(cs, desc, args) {
                    return Some(res);
                }
            }
        }

        // `update(ByteBuffer)` of digests, checksums and `Mac`: the remaining bytes, which it
        // takes from the buffer.
        if name == "update" && desc == "(Ljava/nio/ByteBuffer;)V" {
            let buf = args.get(1)?.clone();
            let recv = recv.clone();
            return Some(self.charge(1).and_then(|()| {
                let bytes = self.buffer_drain(&buf)?;
                let bytes = self.new_bytes(&bytes)?;
                self.java_call(&recv, "update", "([B)V", &[bytes])
            }));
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

        if let Some(res) = self.try_throwable_call(class, name, desc, args) {
            return Some(res);
        }

        // Constructors for sandbox-modelled classes
        if name == "<init>" {
            if class == "Ljava/lang/ClassLoader;"
                && matches!(desc, "()V" | "(Ljava/lang/ClassLoader;)V")
            {
                return Some(self.handle_program_class_loader_super_init(desc, args));
            }
            if let Some(ctor) = crate::registry::registry().ctor(class, desc) {
                return Some(ctor(self, recv, desc, args).map(|()| None));
            }
            match class {
                "Lorg/json/JSONObject;" => return Some(self.handle_json_object_init(desc, args)),
                "Lorg/json/JSONArray;" => return Some(self.handle_json_array_init(desc, args)),
                "Landroid/os/Bundle;" => return Some(self.handle_bundle_init(desc, args)),
                "Landroid/content/Intent;" => return Some(self.handle_intent_init(desc, args)),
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
                "Ljava/util/Random;" if desc == "()V" => {
                    return Some(self.handle_unseeded_random_init(args));
                }
                "Ljava/util/zip/ZipFile;" => return Some(self.handle_zip_file_init(desc, args)),
                "Ldalvik/system/InMemoryDexClassLoader;" => {
                    return Some(self.handle_in_memory_dex_classloader_init(desc, args));
                }
                "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;" => {
                    return Some(self.handle_path_dex_classloader_init(class, desc, args));
                }
                "Ldalvik/system/DexFile;" => return Some(self.handle_dex_file_init(desc, args)),
                "Landroid/content/pm/Signature;" => {
                    return Some(self.handle_signature_init(desc, args));
                }
                // Framework base-class constructors a payload's subclass calls through `super`
                // (`extends VpnService` / `JobService`); no-op.
                "Landroid/net/VpnService;" | "Landroid/app/job/JobService;" if desc == "()V" => {
                    return Some(self.charge(1).map(|()| None));
                }
                _ => {
                    if let Some(res) = self.try_packer_ctor(class, desc, args) {
                        return Some(res);
                    }
                }
            }
        }

        // A program subclass of a modelled class: its own override runs first, and an
        // `invoke-super` resolves through the program classes above the caller, before the
        // framework's member does (`try_android_framework_inherited`).
        let skip_for_program_subclass = name != "<init>"
            && self.is_program_subclass_instance(recv)
            && (kind == InvokeKind::Super
                || (matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
                    && self.has_program_method_override(recv, name, desc)));

        // Context family (handles opaque Context args as well as AndroidObj::Context)
        if is_context_class(class) && !skip_for_program_subclass {
            if let Some(res) = self.try_context_call(name, desc, args) {
                return Some(res);
            }
        }

        // Resources.getAssets / getString / openRawResource when receiver is AndroidObj::Resources or opaque
        if class == "Landroid/content/res/Resources;" {
            // The system's resources know none of the app's: the members below would answer
            // from the APK.
            if self
                .native_of::<crate::registry::small::SystemResources>(recv)
                .is_some()
                && !matches!(
                    name,
                    "getConfiguration"
                        | "getDisplayMetrics"
                        | "getClass"
                        | "hashCode"
                        | "equals"
                        | "toString"
                )
            {
                self.record_missing_env(
                    crate::sandbox::MissingEnvKind::Method,
                    class,
                    name,
                    desc,
                    "not modelled for Resources.getSystem()",
                );
                return Some(refuse(
                    Reason::Unmodelled,
                    "member of the system's Resources",
                ));
            }
            if name == "getAssets" && desc == "()Landroid/content/res/AssetManager;" {
                return Some(self.app_assets().map(Some));
            }
            if name == "getString" && desc == "(I)Ljava/lang/String;" {
                return Some(self.handle_get_string_res(args));
            }
            match (name, desc) {
                ("getConfiguration", "()Landroid/content/res/Configuration;") => {
                    return Some(crate::registry::small::configuration(self, recv));
                }
                ("getDimensionPixelSize" | "getDimensionPixelOffset", "(I)I")
                | ("getDimension", "(I)F") => {
                    return Some(crate::registry::android::resource_dimension(
                        self, name, args,
                    ));
                }
                (
                    "getResourceName"
                    | "getResourcePackageName"
                    | "getResourceTypeName"
                    | "getResourceEntryName",
                    "(I)Ljava/lang/String;",
                ) => return Some(crate::registry::android::resource_name(self, name, args)),
                ("getBoolean", "(I)Z") | ("getInteger", "(I)I") => {
                    return Some(crate::registry::android::resource_scalar(self, name, args));
                }
                _ => {}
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
            if !skip_for_program_subclass {
                if let Some(aobj) = self.android_obj_by_id(*id).map(AndroidObj::dispatch_view) {
                    if let Some(res) =
                        self.try_android_obj_method(*id, &aobj, class, name, desc, args)
                    {
                        return Some(res);
                    }
                }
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

    /// `array.clone()`: a new array of the same class and elements.
    fn clone_array(&mut self, array: &EvalValue) -> EvalResult<Option<EvalValue>> {
        let Some((ty, data)) = self
            .heap
            .array_of(array)?
            .map(|a| (Rc::clone(&a.ty), a.data.clone()))
        else {
            return refuse(Reason::Unmodelled, "clone of a null array");
        };
        self.charge(1 + data.len() as u64)?;
        self.heap.array(&ty, data).map(Some)
    }

    /// `Object.clone()` of a program's own object: a shallow copy, if its class is `Cloneable`.
    fn clone_program_object(&mut self, recv: &EvalValue) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        if !self.instance_of(recv, "Ljava/lang/Cloneable;")? {
            let class = self.heap.runtime_desc(recv).unwrap_or_default();
            let name = jdk::stack::binary_class_name(&class);
            return self.throw_java(
                "Ljava/lang/CloneNotSupportedException;",
                Some(&format!("Class {name} doesn't implement Cloneable")),
            );
        }
        self.clone_fields(recv).map(Some)
    }

    /// A new object with the class and the field values of scratch object `v`.
    fn clone_fields(&mut self, v: &EvalValue) -> EvalResult<EvalValue> {
        let id = self.object_id(v)?;
        if let Some(Obj::Scratch(s)) = self.heap.get(id) {
            let fields = s.fields.len() as u64;
            self.charge(fields)?;
        }
        match self.heap.clone_scratch(id)? {
            Some(copy) => Ok(EvalValue::Ref(copy)),
            None => refuse(Reason::Unmodelled, "clone of this object"),
        }
    }

    /// What `clone()` of a framework class returns for receiver `id`, given the `copy` of its
    /// framework state: an app's subclass gets an object of its own class and fields.
    pub(crate) fn clone_of_own_class(
        &mut self,
        id: ObjId,
        copy: EvalValue,
    ) -> EvalResult<EvalValue> {
        let this = EvalValue::Ref(id);
        if !self.is_program_subclass_instance(&this) {
            return Ok(copy);
        }
        let Some(state) = self.android_obj(&copy).cloned() else {
            return refuse(Reason::Unmodelled, "state of a cloned object");
        };
        let own = self.clone_fields(&this)?;
        if let (EvalValue::Ref(id), Some(sb)) = (&own, &mut self.sandbox) {
            sb.android.objects.insert(*id, state);
        }
        Ok(own)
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
            return self.try_context_call(&names.name, &names.desc, args);
        }
        if let Some(EvalValue::Ref(id)) = args.first() {
            if let Some(aobj) = self.android_obj_by_id(*id).map(AndroidObj::dispatch_view) {
                return self.try_android_obj_method(
                    *id,
                    &aobj,
                    fw_class,
                    &names.name,
                    &names.desc,
                    args,
                );
            }
        }
        // Any other framework superclass may have state that is not in the fields.
        if &*names.name == "clone"
            && &*names.desc == "()Ljava/lang/Object;"
            && (fw_class == "Ljava/lang/Object;" || jdk::is_exception_class(fw_class))
        {
            return Some(self.clone_program_object(args.first()?));
        }
        if jdk::is_exception_class(fw_class) {
            return self.try_throwable_call(fw_class, &names.name, &names.desc, args);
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

    /// Calls the registered `name` of object `id`, `None` when its class has none.
    fn native_member(
        &mut self,
        id: ObjId,
        h: &crate::registry::NativeHandle,
        name: &str,
        desc: &str,
        rest: &[EvalValue],
    ) -> Option<EvalResult<EvalValue>> {
        let class = h.borrow().class_desc();
        let f = crate::registry::registry().instance_method(class, name, desc)?;
        let mut args = vec![EvalValue::Ref(id)];
        args.extend_from_slice(rest);
        let out = self.nested(|ev| f(ev, id, h, name, desc, &args));
        Some(out.map(|v| v.unwrap_or(EvalValue::Null)))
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
        let this = EvalValue::Ref(obj);
        if self.has_program_method_override(&this, "toString", "()Ljava/lang/String;") {
            return None;
        }
        let aobj = self.android_obj_by_id(obj)?.clone();
        if let AndroidObj::Native(h) = &aobj {
            if h.borrow().to_java_string().is_none() {
                let out = self.native_member(obj, h, "toString", "()Ljava/lang/String;", &[])?;
                return Some(out.and_then(|v| match self.heap.str_of(&v)? {
                    Some(s) => Ok(s),
                    None => refuse(Reason::Unmodelled, "toString returned null"),
                }));
            }
        }
        let text = match aobj {
            AndroidObj::Proxy(_) => {
                let out = self.proxy_object_member(obj, "toString", "()Ljava/lang/String;", &[])?;
                return Some(out.and_then(|v| match self.heap.str_of(&v)? {
                    Some(s) => Ok(s),
                    None => refuse(Reason::Unmodelled, "toString returned null"),
                }));
            }
            AndroidObj::Annotation(a) => return Some(self.annotation_text(&a)),
            AndroidObj::GenericType(g) => return Some(self.generic_type_text(&g)),
            AndroidObj::Uri(s) | AndroidObj::File(s) | AndroidObj::Path(s) | AndroidObj::Url(s) => {
                s
            }
            AndroidObj::Native(h) => h.borrow().to_java_string()?,
            AndroidObj::InetAddr { host, ip } => format!("{host}/{ip}"),
            AndroidObj::InetSocketAddr { host, port } => format!("{host}:{port}"),
            AndroidObj::Process { cmd } => format!("Process[cmd={}]", cmd.join(" ")),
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
        let this = EvalValue::Ref(obj);
        if self.has_program_method_override(&this, "equals", "(Ljava/lang/Object;)Z") {
            return None;
        }
        let aobj = self.android_obj_by_id(obj)?.clone();
        if let AndroidObj::Native(h) = &aobj {
            let arg = std::slice::from_ref(other);
            if let Some(out) = self.native_member(obj, h, "equals", "(Ljava/lang/Object;)Z", arg) {
                return Some(out.map(|v| v == EvalValue::I32(1)));
            }
        }
        if let AndroidObj::Proxy(_) = &aobj {
            let arg = std::slice::from_ref(other);
            let out = self.proxy_object_member(obj, "equals", "(Ljava/lang/Object;)Z", arg)?;
            return Some(out.map(|v| v == EvalValue::I32(1)));
        }
        if let AndroidObj::Annotation(a) = &aobj {
            return Some(self.annotation_equals(a, other));
        }
        if let AndroidObj::GenericType(g) = &aobj {
            return Some(self.generic_type_equals(g, other));
        }
        let other_id = match other {
            EvalValue::Ref(id) => *id,
            EvalValue::Opaque(_) => {
                return Some(refuse(Reason::Opaque, "android object equals with opaque"));
            }
            _ => return Some(Ok(false)),
        };
        let Some(other_obj) = self.android_obj_by_id(other_id).cloned() else {
            return Some(Ok(false));
        };
        let eq = match (&aobj, &other_obj) {
            (AndroidObj::Signature(a), AndroidObj::Signature(b)) => a == b,
            (AndroidObj::Uri(a), AndroidObj::Uri(b))
            | (AndroidObj::File(a), AndroidObj::File(b))
            | (AndroidObj::Path(a), AndroidObj::Path(b))
            | (AndroidObj::Url(a), AndroidObj::Url(b))
            | (AndroidObj::InetAddr { ip: a, .. }, AndroidObj::InetAddr { ip: b, .. }) => a == b,
            (AndroidObj::JsonNull, AndroidObj::JsonNull) => true,
            (AndroidObj::Native(a), AndroidObj::Native(b)) if !Rc::ptr_eq(a, b) => {
                a.borrow().java_equals(&*b.borrow()).unwrap_or(false)
            }
            (AndroidObj::Packer(a), AndroidObj::Packer(b)) => {
                match self.packer_object_equals(a, b) {
                    Some(Ok(eq)) => eq,
                    Some(Err(r)) => return Some(Err(r)),
                    None => obj == other_id,
                }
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
        if self.has_program_method_override(&EvalValue::Ref(obj), "hashCode", "()I") {
            return None;
        }
        let aobj = self.android_obj_by_id(obj)?.clone();
        if let AndroidObj::Native(h) = &aobj {
            if let Some(out) = self.native_member(obj, h, "hashCode", "()I", &[]) {
                return Some(out.map(|v| v.as_i32().unwrap_or(0)));
            }
        }
        let h = match aobj {
            AndroidObj::Proxy(_) => {
                let out = self.proxy_object_member(obj, "hashCode", "()I", &[])?;
                return Some(out.map(|v| v.as_i32().unwrap_or(0)));
            }
            AndroidObj::Annotation(a) => return Some(self.annotation_hash(&a)),
            AndroidObj::GenericType(g) => return Some(self.generic_type_hash(&g)),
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
            AndroidObj::Native(h) => h
                .borrow()
                .java_hash_code()
                .unwrap_or_else(|| sandbox_identity_hash(obj)),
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
            | AndroidObj::ZipFile { .. }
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

/// The `String` constants of `android.os.Build` and `Build.VERSION`.
fn build_string(device: DeviceProfile, class: &str, name: &str) -> Option<String> {
    let abis = device.supported_abis();
    let text = match (class, name) {
        ("Landroid/os/Build;", "BRAND") => device.brand(),
        ("Landroid/os/Build;", "MANUFACTURER") => device.manufacturer(),
        ("Landroid/os/Build;", "MODEL") => device.model(),
        ("Landroid/os/Build;", "DEVICE") => device.device(),
        ("Landroid/os/Build;", "PRODUCT") => device.product(),
        ("Landroid/os/Build;", "BOARD") => device.board(),
        ("Landroid/os/Build;", "HARDWARE") => device.hardware(),
        ("Landroid/os/Build;", "FINGERPRINT") => device.fingerprint(),
        ("Landroid/os/Build;", "ID") => device.build_id(),
        ("Landroid/os/Build;", "DISPLAY") => device.display(),
        ("Landroid/os/Build;", "TYPE") => "user",
        ("Landroid/os/Build;", "TAGS") => "release-keys",
        ("Landroid/os/Build;", "USER") => device.build_user(),
        ("Landroid/os/Build;", "HOST") => device.build_host(),
        ("Landroid/os/Build;", "BOOTLOADER") => device.bootloader(),
        // What an app gets since Android 8, whatever the phone's number is.
        ("Landroid/os/Build;", "SERIAL") => "unknown",
        ("Landroid/os/Build;", "CPU_ABI") => abis.first().copied().unwrap_or_default(),
        ("Landroid/os/Build;", "CPU_ABI2") => "",
        ("Landroid/os/Build$VERSION;", "RELEASE" | "RELEASE_OR_CODENAME") => {
            device.android_release()
        }
        ("Landroid/os/Build$VERSION;", "SDK") => return Some(device.sdk_int().to_string()),
        ("Landroid/os/Build$VERSION;", "CODENAME") => "REL",
        ("Landroid/os/Build$VERSION;", "INCREMENTAL") => device.incremental(),
        ("Landroid/os/Build$VERSION;", "SECURITY_PATCH") => device.security_patch(),
        ("Landroid/os/Build$VERSION;", "BASE_OS") => device.base_os(),
        _ => return None,
    };
    Some(text.to_owned())
}

fn sandbox_builtin_method_sig(
    class: &str,
    name: &str,
    param_prefix: &str,
) -> Option<(String, bool)> {
    if let Some(sig) = crate::registry::registry().method_sig(class, name, param_prefix) {
        return Some(sig);
    }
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
        | ("Landroid/os/Process;", "getGidForName" | "getUidForName", "(Ljava/lang/String;)") => {
            ("I", true)
        }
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
            "elapsedRealtime"
            | "uptimeMillis"
            | "currentThreadTimeMillis"
            | "elapsedRealtimeNanos"
            | "uptimeNanos",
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
        | ("Ljava/lang/Thread;", "start" | "run" | "join", "()") => ("V", false),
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

pub(crate) fn make_app_info(pkg: &str, install: &crate::AppInstallPaths) -> AndroidObj {
    AndroidObj::ApplicationInfo {
        pkg: pkg.to_owned(),
        source_dir: install.base_apk(),
        data_dir: format!("/data/user/0/{pkg}"),
        native_lib_dir: install.native_lib_dir(),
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

/// `Object.toString()`: the class name and the identity hash in hex.
#[must_use]
pub(crate) fn sandbox_identity_string(class: &str, id: ObjId) -> String {
    let name = match class.strip_prefix('L').and_then(|c| c.strip_suffix(';')) {
        Some(name) => name,
        None => class,
    };
    format!("{}@{:x}", name.replace('/', "."), sandbox_identity_hash(id))
}

/// Deterministic sandbox identity hash of the canonical `Class` object for descriptor `desc`.
#[must_use]
pub(crate) fn sandbox_class_identity_hash(desc: &str) -> i32 {
    let units: Vec<u16> = desc.encode_utf16().collect();
    (java_hash(&units) & 0x0FFF_FFFF) | 1
}
