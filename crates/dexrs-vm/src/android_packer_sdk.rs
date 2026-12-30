//! Wave 16 Android Packer SDK & Anti-Emulator surface (`EvalMode::Sandbox` only).
//!
//! Every handler in this module is strictly gated behind `self.is_sandbox()` and never
//! executes during `EvalMode::PureFold`. All state is deterministic (`BTreeMap`/`BTreeSet`),
//! allocation-bounded, and fuel-charged.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_model::{FieldId, InvokeKind};

use crate::android_sandbox::{
    AndroidObj, descriptor_to_binary_name, is_context_class, make_app_info,
};
use crate::device::{APP_PID, APP_UID};
use crate::eval::Evaluator;
use crate::jdk::java_hash;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::registry::maps::JMap;
use crate::value::{ArrData, BoxKind, EvalValue, Obj, ObjId, is_reference};

/// Maximum entries allowed in a sandbox `SparseArray` / `SparseIntArray` / `SparseBooleanArray` / `ArrayMap`.
const MAX_PACKER_MAP_ENTRIES: usize = 65_536;

/// Maximum immediate child names returned by `AssetManager.list(String)`.
const MAX_ASSET_LIST_ENTRIES: usize = 4_096;

/// Maximum UTF-16 code units / bytes produced by `TextUtils.join`.
const MAX_TEXT_UTILS_JOIN_CHARS: usize = 1_048_576;

/// Maximum bytes allocated by `SecureRandom.generateSeed(int)`.
const MAX_SECURE_RANDOM_SEED_BYTES: usize = 65_536;

/// Default non-zero seed for deterministic `UUID.randomUUID()` PRNG.
const DEFAULT_UUID_RNG_SEED: u64 = 0xD1B5_4A32_D192_ED03;

/// Default non-zero base seed for deterministic `SecureRandom` PRNG.
const DEFAULT_SECURE_RANDOM_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Persistent Wave 16 packer runtime graph & PRNG state embedded in `AndroidSandboxState`.
#[derive(Clone, Debug, Default)]
pub(crate) struct PackerSdkState {
    /// Singleton `ActivityThread` heap object id.
    pub activity_thread: Option<ObjId>,
    /// Singleton `ActivityThread$AppBindData` heap object id.
    pub app_bind_data: Option<ObjId>,
    /// Singleton `LoadedApk` heap object id.
    pub loaded_apk: Option<ObjId>,
    /// Singleton initial `Application` heap object id.
    pub initial_application: Option<ObjId>,
    /// Singleton `Instrumentation` heap object id.
    pub instrumentation: Option<ObjId>,
    /// Singleton `ContextImpl` system context heap object id.
    pub system_context: Option<ObjId>,
    /// Singleton `ContextImpl` the app's `Application` wraps.
    pub app_base_context: Option<ObjId>,
    /// Singleton `ArrayMap` (`pkg -> WeakReference<LoadedApk>`) heap object id.
    pub packages_map: Option<ObjId>,
    /// Singleton `ArrayList<Application>` heap object id.
    pub all_applications: Option<ObjId>,
    /// Singleton `IPackageManager` heap object id.
    pub package_manager: Option<ObjId>,
    /// Singleton app `PathClassLoader` heap object id.
    pub app_class_loader: Option<ObjId>,
    /// Singleton `ApplicationInfo` heap object id.
    pub app_info: Option<ObjId>,
    /// Mutable instance field overrides on sandbox framework objects `(obj_id, field_name) -> value`.
    pub obj_fields: BTreeMap<(ObjId, String), EvalValue>,
    /// Mutable static field overrides on sandbox framework classes `(class_desc, field_name) -> value`.
    pub static_fields: BTreeMap<(String, String), EvalValue>,
    /// Deterministic PRNG state for `UUID.randomUUID()`.
    pub uuid_rng_state: u64,
    /// Monotonic deterministic seed counter for `new SecureRandom()`.
    pub next_secure_random_seed: u64,
}

/// Snapshot of materialized singleton runtime graph ids.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RuntimeGraphIds {
    pub activity_thread: ObjId,
    pub app_bind_data: ObjId,
    pub loaded_apk: ObjId,
    pub initial_application: ObjId,
    pub instrumentation: ObjId,
    pub system_context: ObjId,
    pub app_base_context: ObjId,
    pub packages_map: ObjId,
    pub all_applications: ObjId,
    pub package_manager: ObjId,
    pub app_class_loader: ObjId,
    pub app_info: ObjId,
}

/// Wave 16 sandbox-only Android packer SDK object variants stored inside `AndroidObj::Packer`.
#[derive(Clone, Debug)]
pub(crate) enum PackerObj {
    AppBindData,
    LoadedApk,
    Instrumentation,
    WeakRef(EvalValue),
    SparseArray {
        entries: BTreeMap<i32, EvalValue>,
    },
    SigningInfo {
        certs: Vec<Vec<u8>>,
    },
    PmFlags(i64),
    DisplayMetrics,
    VmRuntime,
    DexOptimizationInfo {
        status: String,
        reason: String,
    },
    Binder {
        service: Option<String>,
    },
    ServiceManager,
    Sensor {
        sensor_type: i32,
        name: String,
        vendor: String,
    },
    RunningAppProcessInfo {
        process_name: String,
        pid: i32,
        uid: i32,
        importance: i32,
    },
    MemoryInfo {
        avail_mem: i64,
        total_mem: i64,
        threshold: i64,
        low_memory: bool,
    },
    Network,
    NetworkInfo,
    NetworkCapabilities,
    Pair {
        first: EvalValue,
        second: EvalValue,
    },
    ComponentName {
        pkg: String,
        cls: String,
    },
    Uuid {
        msb: i64,
        lsb: i64,
    },
    SecureRandom {
        state: u64,
    },
}

/// Built-in Wave 16 method signatures `(desc, is_static)` for sandbox reflection.
#[must_use]
#[allow(clippy::match_same_arms)]
pub(crate) fn packer_builtin_method_sig(
    class: &str,
    name: &str,
    param_prefix: &str,
) -> Option<(String, bool)> {
    let (ret, is_static): (&str, bool) = match (class, name, param_prefix) {
        // ActivityThread / AppGlobals / LoadedApk / ContextImpl / Instrumentation
        ("Landroid/app/ActivityThread;", "getSystemContext", "()") => {
            ("Landroid/app/ContextImpl;", false)
        }
        (
            "Landroid/app/ActivityThread;",
            "installContentProviders",
            "(Landroid/content/Context;Ljava/util/List;)",
        ) => ("V", false),
        ("Landroid/app/ActivityThread;", "currentProcessName", "()")
        | ("Landroid/app/AppGlobals;", "getInitialPackage", "()")
        | ("Landroid/os/Process;", "myProcessName", "()") => ("Ljava/lang/String;", true),
        ("Landroid/app/ActivityThread;", "getInstrumentation", "()") => {
            ("Landroid/app/Instrumentation;", false)
        }
        ("Landroid/app/AppGlobals;", "getInitialApplication", "()") => {
            ("Landroid/app/Application;", true)
        }
        ("Landroid/app/AppGlobals;", "getPackageManager", "()") => {
            ("Landroid/content/pm/IPackageManager;", true)
        }
        ("Landroid/app/LoadedApk;", "getClassLoader", "()") => ("Ljava/lang/ClassLoader;", false),
        ("Landroid/app/LoadedApk;", "makeApplication", "(ZLandroid/app/Instrumentation;)") => {
            ("Landroid/app/Application;", false)
        }
        (
            "Landroid/app/Instrumentation;",
            "newApplication",
            "(Ljava/lang/ClassLoader;Ljava/lang/String;Landroid/content/Context;)",
        ) => ("Landroid/app/Application;", false),
        (
            "Landroid/app/Instrumentation;",
            "callApplicationOnCreate",
            "(Landroid/app/Application;)",
        )
        | (
            "Landroid/app/ContextImpl;"
            | "Landroid/content/Context;"
            | "Landroid/content/ContextWrapper;"
            | "Landroid/app/Application;",
            "setOuterContext" | "attach" | "attachBaseContext",
            "(Landroid/content/Context;)",
        ) => ("V", false),
        // WeakReference / SoftReference
        (
            "Ljava/lang/ref/Reference;"
            | "Ljava/lang/ref/WeakReference;"
            | "Ljava/lang/ref/SoftReference;",
            "get",
            "()",
        ) => ("Ljava/lang/Object;", false),
        (
            "Ljava/lang/ref/Reference;"
            | "Ljava/lang/ref/WeakReference;"
            | "Ljava/lang/ref/SoftReference;",
            "clear",
            "()",
        ) => ("V", false),
        // SigningInfo / PackageInfoFlags / ApplicationInfoFlags
        (
            "Landroid/content/pm/SigningInfo;",
            "hasMultipleSigners" | "hasPastSigningCertificates",
            "()",
        ) => ("Z", false),
        (
            "Landroid/content/pm/SigningInfo;",
            "getApkContentsSigners" | "getSigningCertificateHistory",
            "()",
        ) => ("[Landroid/content/pm/Signature;", false),
        ("Landroid/content/pm/PackageManager$PackageInfoFlags;", "of", "(J)") => {
            ("Landroid/content/pm/PackageManager$PackageInfoFlags;", true)
        }
        ("Landroid/content/pm/PackageManager$ApplicationInfoFlags;", "of", "(J)") => (
            "Landroid/content/pm/PackageManager$ApplicationInfoFlags;",
            true,
        ),
        (
            "Landroid/content/pm/PackageManager$PackageInfoFlags;"
            | "Landroid/content/pm/PackageManager$ApplicationInfoFlags;",
            "getValue",
            "()",
        ) => ("J", false),
        // Process / VMRuntime / DexFile
        ("Landroid/os/Process;", "isIsolated" | "is64Bit", "()") => ("Z", true),
        ("Landroid/os/Process;", "setArgV0", "(Ljava/lang/String;)") => ("V", true),
        ("Ldalvik/system/VMRuntime;", "getRuntime", "()") => ("Ldalvik/system/VMRuntime;", true),
        ("Ldalvik/system/VMRuntime;", "is64Bit", "()") => ("Z", false),
        ("Ldalvik/system/VMRuntime;", "vmInstructionSet" | "vmVersion", "()") => {
            ("Ljava/lang/String;", false)
        }
        ("Ldalvik/system/VMRuntime;", "setHiddenApiExemptions", "([Ljava/lang/String;)") => {
            ("V", false)
        }
        ("Ldalvik/system/VMRuntime;", "getTargetSdkVersion", "()") => ("I", false),
        ("Ldalvik/system/DexFile;", "getClassNameList", "(Ljava/lang/Object;)" | "(J)" | "(I)") => {
            ("[Ljava/lang/String;", true)
        }
        // AccessibilityManager
        (
            "Landroid/view/accessibility/AccessibilityManager;",
            "isEnabled" | "isTouchExplorationEnabled",
            "()",
        )
        | (
            "Landroid/view/accessibility/AccessibilityManager;",
            "addAccessibilityStateChangeListener" | "removeAccessibilityStateChangeListener",
            "(Landroid/view/accessibility/AccessibilityManager$AccessibilityStateChangeListener;)",
        )
        | (
            "Landroid/view/accessibility/AccessibilityManager;",
            "addTouchExplorationStateChangeListener" | "removeTouchExplorationStateChangeListener",
            "(Landroid/view/accessibility/AccessibilityManager$TouchExplorationStateChangeListener;)",
        ) => ("Z", false),
        (
            "Landroid/view/accessibility/AccessibilityManager;",
            "getRecommendedTimeoutMillis",
            "(II)",
        ) => ("I", false),
        (
            "Landroid/view/accessibility/AccessibilityManager;",
            "getEnabledAccessibilityServiceList",
            "(I)",
        ) => ("Ljava/util/List;", false),
        // Binder / ServiceManager / IPackageManager
        ("Lcom/android/internal/os/BinderInternal;", "getContextObject", "()")
        | ("Landroid/os/ServiceManager;", "getService", "(Ljava/lang/String;)") => {
            ("Landroid/os/IBinder;", true)
        }
        ("Landroid/os/ServiceManagerNative;", "asInterface", "(Landroid/os/IBinder;)") => {
            ("Landroid/os/IServiceManager;", true)
        }
        ("Landroid/os/IServiceManager;", "getService", "(Ljava/lang/String;)") => {
            ("Landroid/os/IBinder;", false)
        }
        ("Landroid/content/pm/IPackageManager$Stub;", "asInterface", "(Landroid/os/IBinder;)") => {
            ("Landroid/content/pm/IPackageManager;", true)
        }
        (
            "Landroid/content/pm/IPackageManager;",
            "getPackageInfo",
            "(Ljava/lang/String;II)" | "(Ljava/lang/String;JI)",
        ) => ("Landroid/content/pm/PackageInfo;", false),
        (
            "Landroid/content/pm/IPackageManager;",
            "getApplicationInfo",
            "(Ljava/lang/String;II)" | "(Ljava/lang/String;JI)",
        ) => ("Landroid/content/pm/ApplicationInfo;", false),
        // AssetManager / Resources
        ("Landroid/content/res/AssetManager;", "list", "(Ljava/lang/String;)") => {
            ("[Ljava/lang/String;", false)
        }
        (
            "Landroid/content/res/Resources;",
            "getIdentifier",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)",
        ) => ("I", false),
        ("Landroid/content/res/Resources;", "getDisplayMetrics", "()") => {
            ("Landroid/util/DisplayMetrics;", false)
        }
        // Anti-emulator & utilities
        ("Landroid/app/ActivityManager;", "isUserAMonkey" | "isRunningInTestHarness", "()") => {
            ("Z", true)
        }
        (
            "Landroid/provider/Settings$Global;",
            "getInt",
            "(Landroid/content/ContentResolver;Ljava/lang/String;)"
            | "(Landroid/content/ContentResolver;Ljava/lang/String;I)",
        ) => ("I", true),
        (
            "Landroid/provider/Settings$Global;",
            "getString",
            "(Landroid/content/ContentResolver;Ljava/lang/String;)",
        ) => ("Ljava/lang/String;", true),
        (
            "Landroid/os/Environment;",
            "getExternalStorageDirectory" | "getDataDirectory" | "getRootDirectory",
            "()",
        ) => ("Ljava/io/File;", true),
        ("Landroid/os/Environment;", "getExternalStorageState", "()") => {
            ("Ljava/lang/String;", true)
        }
        ("Ljava/util/UUID;", "randomUUID", "()") => ("Ljava/util/UUID;", true),
        ("Ljava/util/UUID;", "fromString", "(Ljava/lang/String;)")
        | ("Ljava/util/UUID;", "nameUUIDFromBytes", "([B)") => ("Ljava/util/UUID;", true),
        ("Ljava/util/UUID;", "toString", "()") => ("Ljava/lang/String;", false),
        ("Ljava/util/UUID;", "getMostSignificantBits" | "getLeastSignificantBits", "()") => {
            ("J", false)
        }
        _ => return None,
    };
    Some((format!("{param_prefix}{ret}"), is_static))
}

/// Built-in Wave 16 field signatures `(ty, is_static)` for sandbox reflection.
#[must_use]
#[allow(clippy::match_same_arms)]
pub(crate) fn resolve_packer_framework_field_sig(
    class: &str,
    name: &str,
) -> Option<(String, bool)> {
    let (ty, is_static): (&str, bool) = match (class, name) {
        // ActivityThread
        ("Landroid/app/ActivityThread;", "mBoundApplication") => {
            ("Landroid/app/ActivityThread$AppBindData;", false)
        }
        ("Landroid/app/ActivityThread;", "mAllApplications") => ("Ljava/util/ArrayList;", false),
        ("Landroid/app/ActivityThread;", "mInitialApplication") => {
            ("Landroid/app/Application;", false)
        }
        ("Landroid/app/ActivityThread;", "mPackages") => ("Landroid/util/ArrayMap;", false),
        ("Landroid/app/ActivityThread;", "mInstrumentation") => {
            ("Landroid/app/Instrumentation;", false)
        }
        ("Landroid/app/ActivityThread;", "sPackageManager") => {
            ("Landroid/content/pm/IPackageManager;", true)
        }
        // AppBindData
        ("Landroid/app/ActivityThread$AppBindData;", "info") => ("Landroid/app/LoadedApk;", false),
        ("Landroid/app/ActivityThread$AppBindData;", "appInfo") => {
            ("Landroid/content/pm/ApplicationInfo;", false)
        }
        ("Landroid/app/ActivityThread$AppBindData;", "processName") => {
            ("Ljava/lang/String;", false)
        }
        ("Landroid/app/ActivityThread$AppBindData;", "providers") => ("Ljava/util/List;", false),
        // LoadedApk
        ("Landroid/app/LoadedApk;", "mApplication") => ("Landroid/app/Application;", false),
        ("Landroid/app/LoadedApk;", "mClassLoader") => ("Ljava/lang/ClassLoader;", false),
        ("Landroid/app/LoadedApk;", "mApplicationInfo") => {
            ("Landroid/content/pm/ApplicationInfo;", false)
        }
        (
            "Landroid/app/LoadedApk;",
            "mPackageName" | "mAppDir" | "mResDir" | "mDataDir" | "mLibDir",
        ) => ("Ljava/lang/String;", false),
        // ContextImpl / ContextWrapper / Application / Activity / Service / Context
        (cls, "mPackageInfo") if is_context_class(cls) => ("Landroid/app/LoadedApk;", false),
        (cls, "mOuterContext" | "mBase") if is_context_class(cls) => {
            ("Landroid/content/Context;", false)
        }
        // PackageInfo
        ("Landroid/content/pm/PackageInfo;", "signingInfo") => {
            ("Landroid/content/pm/SigningInfo;", false)
        }
        ("Landroid/content/pm/PackageInfo;", "requestedPermissions" | "splitNames") => {
            ("[Ljava/lang/String;", false)
        }
        ("Landroid/content/pm/PackageInfo;", "services") => {
            ("[Landroid/content/pm/ServiceInfo;", false)
        }
        // ApplicationInfo
        (
            "Landroid/content/pm/ApplicationInfo;",
            "className"
            | "processName"
            | "publicSourceDir"
            | "sourceDir"
            | "dataDir"
            | "deviceProtectedDataDir"
            | "credentialProtectedDataDir"
            | "nativeLibraryDir"
            | "packageName",
        ) => ("Ljava/lang/String;", false),
        ("Landroid/content/pm/ApplicationInfo;", "metaData") => ("Landroid/os/Bundle;", false),
        ("Landroid/content/pm/ApplicationInfo;", "splitSourceDirs") => {
            ("[Ljava/lang/String;", false)
        }
        ("Landroid/content/pm/ApplicationInfo;", "uid" | "flags" | "icon" | "targetSdkVersion") => {
            ("I", false)
        }
        // DisplayMetrics
        ("Landroid/util/DisplayMetrics;", "widthPixels" | "heightPixels" | "densityDpi") => {
            ("I", false)
        }
        ("Landroid/util/DisplayMetrics;", "density" | "scaledDensity" | "xdpi" | "ydpi") => {
            ("F", false)
        }
        // ActivityManager$RunningAppProcessInfo / MemoryInfo
        ("Landroid/app/ActivityManager$RunningAppProcessInfo;", "processName") => {
            ("Ljava/lang/String;", false)
        }
        ("Landroid/app/ActivityManager$RunningAppProcessInfo;", "pid" | "uid" | "importance") => {
            ("I", false)
        }
        ("Landroid/app/ActivityManager$RunningAppProcessInfo;", "pkgList") => {
            ("[Ljava/lang/String;", false)
        }
        (
            "Landroid/app/ActivityManager$RunningAppProcessInfo;",
            "IMPORTANCE_FOREGROUND" | "IMPORTANCE_VISIBLE",
        ) => ("I", true),
        ("Landroid/app/ActivityManager$MemoryInfo;", "availMem" | "totalMem" | "threshold") => {
            ("J", false)
        }
        ("Landroid/app/ActivityManager$MemoryInfo;", "lowMemory") => ("Z", false),
        // Pair
        ("Landroid/util/Pair;", "first" | "second") => ("Ljava/lang/Object;", false),
        _ => return None,
    };
    Some((ty.to_owned(), is_static))
}

impl Evaluator<'_, '_> {
    /// Lazily materializes the coherent singleton Android runtime graph
    /// (`ActivityThread`, `AppBindData`, `LoadedApk`, `Application`, `Instrumentation`,
    /// `ContextImpl`, `mPackages`, `mAllApplications`, `sPackageManager`, `PathClassLoader`).
    pub(crate) fn ensure_runtime_graph(&mut self) -> EvalResult<RuntimeGraphIds> {
        if let Some(sb) = &self.sandbox {
            let p = &sb.android.packer;
            if let (
                Some(activity_thread),
                Some(app_bind_data),
                Some(loaded_apk),
                Some(initial_application),
                Some(instrumentation),
                Some(system_context),
                Some(app_base_context),
                Some(packages_map),
                Some(all_applications),
                Some(package_manager),
                Some(app_class_loader),
                Some(app_info),
            ) = (
                p.activity_thread,
                p.app_bind_data,
                p.loaded_apk,
                p.initial_application,
                p.instrumentation,
                p.system_context,
                p.app_base_context,
                p.packages_map,
                p.all_applications,
                p.package_manager,
                p.app_class_loader,
                p.app_info,
            ) {
                return Ok(RuntimeGraphIds {
                    activity_thread,
                    app_bind_data,
                    loaded_apk,
                    initial_application,
                    instrumentation,
                    system_context,
                    app_base_context,
                    packages_map,
                    all_applications,
                    package_manager,
                    app_class_loader,
                    app_info,
                });
            }
        }

        let pkg = self.effective_package_name();
        let pkg_str = self.alloc_str(&pkg)?;

        let app_class_loader = self.alloc_ref_id(
            "Ldalvik/system/PathClassLoader;",
            AndroidObj::ClassLoader {
                captured_dex: false,
            },
        )?;
        let app_info = self.alloc_ref_id(
            "Landroid/content/pm/ApplicationInfo;",
            make_app_info(&pkg, &self.app_install()),
        )?;
        let initial_application =
            self.alloc_ref_id("Landroid/app/Application;", AndroidObj::Context)?;
        let loaded_apk = self.alloc_ref_id(
            "Landroid/app/LoadedApk;",
            AndroidObj::Packer(PackerObj::LoadedApk),
        )?;
        let weak_loaded_apk = self.alloc_ref_id(
            "Ljava/lang/ref/WeakReference;",
            AndroidObj::Packer(PackerObj::WeakRef(EvalValue::Ref(loaded_apk))),
        )?;
        let packages_map = self.new_map(
            JMap::array(),
            vec![(pkg_str.clone(), EvalValue::Ref(weak_loaded_apk))],
        )?;
        let packages_map = self.object_id(&packages_map)?;
        let all_applications = self.new_list(vec![EvalValue::Ref(initial_application)])?;
        let all_applications = self.object_id(&all_applications)?;
        let providers_list = self.new_list(Vec::new())?;
        let providers_list = self.object_id(&providers_list)?;
        let app_bind_data = self.alloc_ref_id(
            "Landroid/app/ActivityThread$AppBindData;",
            AndroidObj::Packer(PackerObj::AppBindData),
        )?;
        let instrumentation = self.alloc_ref_id(
            "Landroid/app/Instrumentation;",
            AndroidObj::Packer(PackerObj::Instrumentation),
        )?;
        let package_manager = self.alloc_ref_id(
            "Landroid/content/pm/IPackageManager;",
            AndroidObj::PackageManager,
        )?;
        let activity_thread =
            self.alloc_ref_id("Landroid/app/ActivityThread;", AndroidObj::ActivityThread)?;
        let system_context = self.alloc_ref_id("Landroid/app/ContextImpl;", AndroidObj::Context)?;
        let app_base_context =
            self.alloc_ref_id("Landroid/app/ContextImpl;", AndroidObj::Context)?;

        let install = self.app_install();
        let app_dir = self.alloc_str(&install.base_apk())?;
        let data_dir = self.alloc_str(&format!("/data/user/0/{pkg}"))?;
        let lib_dir = self.alloc_str(&install.native_lib_dir())?;

        if let Some(sb) = &mut self.sandbox {
            let p = &mut sb.android.packer;
            p.activity_thread = Some(activity_thread);
            p.app_bind_data = Some(app_bind_data);
            p.loaded_apk = Some(loaded_apk);
            p.initial_application = Some(initial_application);
            p.instrumentation = Some(instrumentation);
            p.system_context = Some(system_context);
            p.app_base_context = Some(app_base_context);
            p.packages_map = Some(packages_map);
            p.all_applications = Some(all_applications);
            p.package_manager = Some(package_manager);
            p.app_class_loader = Some(app_class_loader);
            p.app_info = Some(app_info);
        }

        // Seed coherent graph fields so direct reads and Field.set mutations share one store.
        self.put_packer_obj_field(
            activity_thread,
            "mBoundApplication",
            EvalValue::Ref(app_bind_data),
        )?;
        self.put_packer_obj_field(
            activity_thread,
            "mAllApplications",
            EvalValue::Ref(all_applications),
        )?;
        self.put_packer_obj_field(
            activity_thread,
            "mInitialApplication",
            EvalValue::Ref(initial_application),
        )?;
        self.put_packer_obj_field(activity_thread, "mPackages", EvalValue::Ref(packages_map))?;
        self.put_packer_obj_field(
            activity_thread,
            "mInstrumentation",
            EvalValue::Ref(instrumentation),
        )?;

        self.put_packer_obj_field(app_bind_data, "info", EvalValue::Ref(loaded_apk))?;
        self.put_packer_obj_field(app_bind_data, "appInfo", EvalValue::Ref(app_info))?;
        self.put_packer_obj_field(app_bind_data, "processName", pkg_str.clone())?;
        self.put_packer_obj_field(app_bind_data, "providers", EvalValue::Ref(providers_list))?;

        self.put_packer_obj_field(
            loaded_apk,
            "mApplication",
            EvalValue::Ref(initial_application),
        )?;
        self.put_packer_obj_field(loaded_apk, "mClassLoader", EvalValue::Ref(app_class_loader))?;
        self.put_packer_obj_field(loaded_apk, "mApplicationInfo", EvalValue::Ref(app_info))?;
        self.put_packer_obj_field(loaded_apk, "mPackageName", pkg_str)?;
        self.put_packer_obj_field(loaded_apk, "mAppDir", app_dir.clone())?;
        self.put_packer_obj_field(loaded_apk, "mResDir", app_dir)?;
        self.put_packer_obj_field(loaded_apk, "mDataDir", data_dir)?;
        self.put_packer_obj_field(loaded_apk, "mLibDir", lib_dir)?;

        self.put_packer_obj_field(app_base_context, "mPackageInfo", EvalValue::Ref(loaded_apk))?;
        self.put_packer_obj_field(
            app_base_context,
            "mOuterContext",
            EvalValue::Ref(initial_application),
        )?;

        self.put_packer_obj_field(
            initial_application,
            "mPackageInfo",
            EvalValue::Ref(loaded_apk),
        )?;
        self.put_packer_obj_field(
            initial_application,
            "mOuterContext",
            EvalValue::Ref(initial_application),
        )?;
        self.put_packer_obj_field(
            initial_application,
            "mBase",
            EvalValue::Ref(app_base_context),
        )?;

        self.put_packer_obj_field(system_context, "mPackageInfo", EvalValue::Ref(loaded_apk))?;
        self.put_packer_obj_field(
            system_context,
            "mOuterContext",
            EvalValue::Ref(system_context),
        )?;
        self.put_packer_obj_field(system_context, "mBase", EvalValue::Ref(system_context))?;

        Ok(RuntimeGraphIds {
            activity_thread,
            app_bind_data,
            loaded_apk,
            initial_application,
            instrumentation,
            system_context,
            app_base_context,
            packages_map,
            all_applications,
            package_manager,
            app_class_loader,
            app_info,
        })
    }

    /// Makes `app` the process's `Application`, as `LoadedApk.makeApplication` does: what
    /// `ActivityThread`, `LoadedApk` and the base context answer.
    pub(crate) fn bind_application(&mut self, app: ObjId) -> EvalResult<()> {
        let g = self.ensure_runtime_graph()?;
        let all = self.new_list(vec![EvalValue::Ref(app)])?;
        let all_id = self.object_id(&all)?;
        if let Some(sb) = &mut self.sandbox {
            sb.android.packer.initial_application = Some(app);
            sb.android.packer.all_applications = Some(all_id);
        }
        let app = EvalValue::Ref(app);
        self.put_packer_obj_field(g.activity_thread, "mAllApplications", all)?;
        // On a device `ActivityThread.mInitialApplication` is still null while the app's
        // `attachBaseContext` runs; `activate_initial_application` sets it once that returned.
        self.put_packer_obj_field(g.activity_thread, "mInitialApplication", EvalValue::Null)?;
        self.put_packer_obj_field(g.loaded_apk, "mApplication", app.clone())?;
        self.put_packer_obj_field(g.app_base_context, "mOuterContext", app)
    }

    /// Whether `v` is a `ContextImpl`, the context the platform makes, not a wrapper of one.
    pub(crate) fn is_context_impl(&self, v: &EvalValue) -> bool {
        self.heap.runtime_desc(v).as_deref() == Some("Landroid/app/ContextImpl;")
    }

    /// Inserts or updates a sandbox packer instance field override, capping total keys at
    /// [`MAX_PACKER_MAP_ENTRIES`].
    pub(crate) fn put_packer_obj_field(
        &mut self,
        obj_id: ObjId,
        field: &str,
        val: EvalValue,
    ) -> EvalResult<()> {
        if let Some(sb) = &mut self.sandbox {
            let map = &mut sb.android.packer.obj_fields;
            let key = (obj_id, field.to_owned());
            if !map.contains_key(&key) && map.len() >= MAX_PACKER_MAP_ENTRIES {
                return refuse(Reason::Budget, "packer obj_fields entry limit exceeded");
            }
            map.insert(key, val);
        }
        Ok(())
    }

    /// Inserts or updates a sandbox packer static field override, capping total keys at
    /// [`MAX_PACKER_MAP_ENTRIES`].
    pub(crate) fn put_packer_static_field(
        &mut self,
        class: &str,
        field: &str,
        val: EvalValue,
    ) -> EvalResult<()> {
        if let Some(sb) = &mut self.sandbox {
            let map = &mut sb.android.packer.static_fields;
            let key = (class.to_owned(), field.to_owned());
            if !map.contains_key(&key) && map.len() >= MAX_PACKER_MAP_ENTRIES {
                return refuse(Reason::Budget, "packer static_fields entry limit exceeded");
            }
            map.insert(key, val);
        }
        Ok(())
    }

    fn alloc_ref_id(&mut self, class: &str, obj: AndroidObj) -> EvalResult<ObjId> {
        match self.alloc_android_obj(class, obj)? {
            EvalValue::Ref(id) => Ok(id),
            _ => refuse(Reason::Unmodelled, "expected allocated object ref"),
        }
    }

    /// Sets `ActivityThread.mInitialApplication` to the process's app, as `ActivityThread` does
    /// once `LoadedApk.makeApplication` and `attachBaseContext` returned.
    pub(crate) fn activate_initial_application(&mut self) -> EvalResult<()> {
        let Some(app) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.packer.initial_application)
        else {
            return Ok(());
        };
        let g = self.ensure_runtime_graph()?;
        self.put_packer_obj_field(
            g.activity_thread,
            "mInitialApplication",
            EvalValue::Ref(app),
        )
    }

    /// Reads the current `ActivityThread.mInitialApplication`.
    pub(crate) fn current_initial_application(&mut self) -> EvalResult<EvalValue> {
        let g = self.ensure_runtime_graph()?;
        Ok(self
            .sandbox
            .as_ref()
            .and_then(|sb| {
                sb.android
                    .packer
                    .obj_fields
                    .get(&(g.activity_thread, "mInitialApplication".to_owned()))
                    .cloned()
            })
            .unwrap_or(EvalValue::Ref(g.initial_application)))
    }

    /// Reads the current `ActivityThread.sPackageManager`.
    pub(crate) fn current_ipackage_manager(&mut self) -> EvalResult<EvalValue> {
        let g = self.ensure_runtime_graph()?;
        Ok(self
            .sandbox
            .as_ref()
            .and_then(|sb| {
                sb.android
                    .packer
                    .static_fields
                    .get(&(
                        "Landroid/app/ActivityThread;".to_owned(),
                        "sPackageManager".to_owned(),
                    ))
                    .cloned()
            })
            .unwrap_or(EvalValue::Ref(g.package_manager)))
    }

    /// Reads the current `LoadedApk.mClassLoader`.
    pub(crate) fn current_app_class_loader(&mut self) -> EvalResult<EvalValue> {
        let g = self.ensure_runtime_graph()?;
        Ok(self
            .sandbox
            .as_ref()
            .and_then(|sb| {
                sb.android
                    .packer
                    .obj_fields
                    .get(&(g.loaded_apk, "mClassLoader".to_owned()))
                    .cloned()
            })
            .unwrap_or(EvalValue::Ref(g.app_class_loader)))
    }

    // =========================================================================
    // Static field reads & writes (Wave 16)
    // =========================================================================

    pub(crate) fn try_packer_static_field(
        &mut self,
        class: &str,
        name: &str,
        ty: &str,
    ) -> Option<EvalResult<EvalValue>> {
        if !self.is_sandbox() {
            return None;
        }
        if let Some(override_val) = self.sandbox.as_ref().and_then(|sb| {
            sb.android
                .packer
                .static_fields
                .get(&(class.to_owned(), name.to_owned()))
                .cloned()
        }) {
            return Some(self.charge(1).map(|()| override_val));
        }

        match (class, name, ty) {
            // Context service name constants
            ("Landroid/content/Context;", "SENSOR_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("sensor")))
            }
            ("Landroid/content/Context;", "ACCESSIBILITY_SERVICE", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("accessibility")),
            ),
            ("Landroid/content/Context;", "ACTIVITY_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("activity")))
            }
            ("Landroid/content/Context;", "CONNECTIVITY_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("connectivity")))
            }
            ("Landroid/content/Context;", "TELEPHONY_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("phone")))
            }
            ("Landroid/content/Context;", "WIFI_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("wifi")))
            }
            ("Landroid/content/Context;", "WINDOW_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("window")))
            }
            ("Landroid/content/Context;", "DEVICE_POLICY_SERVICE", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("device_policy")),
            ),
            ("Landroid/content/Context;", "POWER_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("power")))
            }
            ("Landroid/content/Context;", "LOCATION_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("location")))
            }
            ("Landroid/content/Context;", "NOTIFICATION_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("notification")))
            }
            ("Landroid/content/Context;", "CLIPBOARD_SERVICE", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("clipboard")))
            }
            ("Landroid/content/Context;", "MODE_APPEND", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(0x8000)))
            }
            // ActivityThread static sPackageManager
            (
                "Landroid/app/ActivityThread;",
                "sPackageManager",
                "Landroid/content/pm/IPackageManager;" | "Ljava/lang/Object;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_ipackage_manager()
            })()),
            // PackageManager extra constants
            (
                "Landroid/content/pm/PackageManager;" | "Landroid/app/ApplicationPackageManager;",
                "GET_SERVICES",
                "I",
            ) => Some(self.charge(1).map(|()| EvalValue::I32(4))),
            (
                "Landroid/content/pm/PackageManager;" | "Landroid/app/ApplicationPackageManager;",
                "GET_PERMISSIONS",
                "I",
            ) => Some(self.charge(1).map(|()| EvalValue::I32(4096))),
            (
                "Landroid/content/pm/PackageManager;" | "Landroid/app/ApplicationPackageManager;",
                "GET_PROVIDERS",
                "I",
            ) => Some(self.charge(1).map(|()| EvalValue::I32(8))),
            // Sensor constants
            ("Landroid/hardware/Sensor;", "TYPE_ALL", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(-1)))
            }
            ("Landroid/hardware/Sensor;", "TYPE_ACCELEROMETER", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(1)))
            }
            ("Landroid/hardware/Sensor;", "TYPE_MAGNETIC_FIELD", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(2)))
            }
            ("Landroid/hardware/Sensor;", "TYPE_GYROSCOPE", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(4)))
            }
            // ActivityManager$RunningAppProcessInfo constants
            (
                "Landroid/app/ActivityManager$RunningAppProcessInfo;",
                "IMPORTANCE_FOREGROUND",
                "I",
            ) => Some(self.charge(1).map(|()| EvalValue::I32(100))),
            ("Landroid/app/ActivityManager$RunningAppProcessInfo;", "IMPORTANCE_VISIBLE", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(200)))
            }
            // ConnectivityManager / NetworkCapabilities constants
            ("Landroid/net/ConnectivityManager;", "TYPE_MOBILE", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(0)))
            }
            ("Landroid/net/ConnectivityManager;", "TYPE_WIFI", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(1)))
            }
            ("Landroid/net/NetworkCapabilities;", "TRANSPORT_CELLULAR", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(0)))
            }
            ("Landroid/net/NetworkCapabilities;", "TRANSPORT_WIFI", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(1)))
            }
            ("Landroid/net/NetworkCapabilities;", "TRANSPORT_BLUETOOTH", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(2)))
            }
            ("Landroid/net/NetworkCapabilities;", "TRANSPORT_ETHERNET", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(3)))
            }
            ("Landroid/net/NetworkCapabilities;", "TRANSPORT_VPN", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(4)))
            }
            ("Landroid/net/NetworkCapabilities;", "NET_CAPABILITY_INTERNET", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(12)))
            }
            ("Landroid/net/NetworkCapabilities;", "NET_CAPABILITY_VALIDATED", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(16)))
            }
            // Settings$Global constants
            ("Landroid/provider/Settings$Global;", "ADB_ENABLED", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("adb_enabled")))
            }
            ("Landroid/provider/Settings$Global;", "BOOT_COUNT", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("boot_count")))
            }
            (
                "Landroid/provider/Settings$Global;",
                "DEVELOPMENT_SETTINGS_ENABLED",
                "Ljava/lang/String;",
            ) => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("development_settings_enabled")),
            ),
            // Environment constants
            ("Landroid/os/Environment;", "MEDIA_MOUNTED", "Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| self.alloc_str("mounted")))
            }
            // Intent constants
            ("Landroid/content/Intent;", "ACTION_VIEW", "Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("android.intent.action.VIEW")),
            ),
            ("Landroid/content/Intent;", "FLAG_ACTIVITY_NEW_TASK", "I") => {
                Some(self.charge(1).map(|()| EvalValue::I32(0x1000_0000)))
            }
            _ => None,
        }
    }

    /// Handles `sput` into sandbox-modelled mutable Android static fields (e.g. `ActivityThread.sPackageManager`).
    pub(crate) fn try_android_static_put(
        &mut self,
        field: FieldId,
        val: EvalValue,
    ) -> EvalResult<bool> {
        if !self.is_sandbox() {
            return Ok(false);
        }
        if self.cx.program.resolve_field_def(field).is_some() {
            return Ok(false);
        }
        let s = self.cx.program.symbols();
        let Some(fs) = s.get_field(field) else {
            return Ok(false);
        };
        let class = s.type_desc(fs.class).to_owned();
        let name = s.get_string(fs.name).unwrap_or("").to_owned();
        let ty = s.type_desc(fs.ty).to_owned();
        self.try_android_static_put_by_name(&class, &name, &ty, val)
    }

    /// Handles static field writes by textual `(class, name, ty)` on sandbox Android classes.
    pub(crate) fn try_android_static_put_by_name(
        &mut self,
        class: &str,
        name: &str,
        ty: &str,
        val: EvalValue,
    ) -> EvalResult<bool> {
        if !self.is_sandbox() {
            return Ok(false);
        }
        if class == "Landroid/app/ActivityThread;" && name == "sPackageManager" {
            self.charge(1)?;
            let _ = self.ensure_runtime_graph()?;
            let stored = if is_reference(ty) && val.is_null() {
                EvalValue::Null
            } else {
                val
            };
            self.put_packer_static_field(class, name, stored)?;
            return Ok(true);
        }
        Ok(false)
    }

    // =========================================================================
    // Instance field reads & writes (Wave 16)
    // =========================================================================

    fn is_context_instance(&self, obj: &EvalValue, field_class: &str) -> bool {
        if matches!(self.android_obj(obj), Some(AndroidObj::Context)) {
            return true;
        }
        if is_context_class(field_class) {
            return true;
        }
        if let EvalValue::Ref(id) = obj {
            if let Some(Obj::Scratch(s)) = self.heap.get(*id) {
                if is_context_class(&s.class) {
                    return true;
                }
                if let Some(fw) = self.framework_superclass_of(&s.class) {
                    if is_context_class(&fw) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Handles Wave 16 instance field reads (called from `try_android_instance_get_by_name`).
    pub(crate) fn try_packer_instance_get_by_name(
        &mut self,
        obj: &EvalValue,
        class: &str,
        name: &str,
        ty: &str,
    ) -> EvalResult<Option<EvalValue>> {
        if !self.is_sandbox() {
            return Ok(None);
        }
        let EvalValue::Ref(obj_id) = *obj else {
            return Ok(None);
        };

        // 1. Check explicit per-object field overrides first (covers Field.set / iput mutations).
        if let Some(stored) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.packer.obj_fields.get(&(obj_id, name.to_owned())))
            .cloned()
        {
            self.charge(1)?;
            return Ok(Some(stored));
        }

        // 2. Context / ContextImpl / ContextWrapper / Application hidden fields (works on BOTH
        //    AndroidObj::Context AND program subclasses like MyApp extends Application!).
        if self.is_context_instance(obj, class) {
            match name {
                "mPackageInfo" => {
                    self.charge(1)?;
                    let g = self.ensure_runtime_graph()?;
                    return Ok(Some(EvalValue::Ref(g.loaded_apk)));
                }
                "mBase" if !self.is_context_impl(obj) => {
                    self.charge(1)?;
                    let g = self.ensure_runtime_graph()?;
                    return Ok(Some(EvalValue::Ref(g.app_base_context)));
                }
                "mOuterContext" | "mBase" => {
                    self.charge(1)?;
                    return Ok(Some(EvalValue::Ref(obj_id)));
                }
                _ => {}
            }
        }

        // 3. Dispatch on AndroidObj / PackerObj variants.
        let Some(aobj) = self.android_obj_by_id(obj_id).cloned() else {
            return Ok(None);
        };
        match aobj {
            AndroidObj::ActivityThread => {
                if matches!(
                    name,
                    "mBoundApplication"
                        | "mAllApplications"
                        | "mInitialApplication"
                        | "mPackages"
                        | "mInstrumentation"
                ) {
                    self.charge(1)?;
                    let g = self.ensure_runtime_graph()?;
                    let val = match name {
                        "mBoundApplication" => EvalValue::Ref(g.app_bind_data),
                        "mAllApplications" => EvalValue::Ref(g.all_applications),
                        "mInitialApplication" => EvalValue::Ref(g.initial_application),
                        "mPackages" => EvalValue::Ref(g.packages_map),
                        "mInstrumentation" => EvalValue::Ref(g.instrumentation),
                        _ => EvalValue::Null,
                    };
                    return Ok(Some(val));
                }
                Ok(None)
            }
            AndroidObj::PackageInfo { certs, .. } => match (name, ty) {
                ("signingInfo", "Landroid/content/pm/SigningInfo;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    self.alloc_android_obj(
                        "Landroid/content/pm/SigningInfo;",
                        AndroidObj::Packer(PackerObj::SigningInfo { certs }),
                    )
                    .map(Some)
                }
                ("requestedPermissions", "[Ljava/lang/String;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    self.heap
                        .array("[Ljava/lang/String;", ArrData::L(Vec::new()))
                        .map(Some)
                }
                // `null` for an app without splits, as `ApplicationInfo.splitSourceDirs`.
                ("splitNames", "[Ljava/lang/String;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::Null))
                }
                ("services", "[Landroid/content/pm/ServiceInfo;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    self.heap
                        .array("[Landroid/content/pm/ServiceInfo;", ArrData::L(Vec::new()))
                        .map(Some)
                }
                _ => Ok(None),
            },
            AndroidObj::ApplicationInfo { pkg, .. } => match (name, ty) {
                ("className", "Ljava/lang/String;" | "Ljava/lang/Object;")
                | ("splitSourceDirs", "[Ljava/lang/String;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::Null))
                }
                ("flags", "I") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(0x2000_0000)))
                }
                ("metaData", "Landroid/os/Bundle;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    let entries = self.sandbox.as_ref().and_then(|sb| sb.apk_ctx).map_or_else(
                        Vec::new,
                        dexrs_plugin::EvalApkContext::application_meta_data,
                    );
                    let b = self.meta_bundle(entries)?;
                    self.put_packer_obj_field(obj_id, "metaData", b.clone())?;
                    Ok(Some(b))
                }
                ("uid", "I") => {
                    self.charge(1)?;
                    Ok(Some(EvalValue::I32(APP_UID)))
                }
                ("processName" | "packageName", "Ljava/lang/String;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    self.alloc_str(&pkg).map(Some)
                }
                // `sourceDir` / `publicSourceDir` are the installed `base.apk` path
                // (`AppInstallPaths::base_apk`), the single source of truth packers read to
                // locate the APK for stage-2 DEX extraction. Without this they fell through to
                // `Ok(None)` -> JNI NULL, crashing engines that dereference the APK path.
                ("sourceDir" | "publicSourceDir", "Ljava/lang/String;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    let p = self.app_install().base_apk();
                    self.alloc_str(&p).map(Some)
                }
                ("nativeLibraryDir", "Ljava/lang/String;" | "Ljava/lang/Object;") => {
                    self.charge(1)?;
                    let p = self.app_install().native_lib_dir();
                    self.alloc_str(&p).map(Some)
                }
                (
                    "dataDir" | "deviceProtectedDataDir" | "credentialProtectedDataDir",
                    "Ljava/lang/String;" | "Ljava/lang/Object;",
                ) => {
                    self.charge(1)?;
                    let pkg2 = self.effective_package_name();
                    self.alloc_str(&format!("/data/user/0/{pkg2}")).map(Some)
                }
                _ => Ok(None),
            },
            AndroidObj::Packer(pobj) => match pobj {
                PackerObj::AppBindData => {
                    let g = self.ensure_runtime_graph()?;
                    self.charge(1)?;
                    match name {
                        "info" => Ok(Some(EvalValue::Ref(g.loaded_apk))),
                        "appInfo" => Ok(Some(EvalValue::Ref(g.app_info))),
                        "processName" => {
                            let pkg = self.effective_package_name();
                            self.alloc_str(&pkg).map(Some)
                        }
                        "providers" => self.new_list(Vec::new()).map(Some),
                        _ => Ok(None),
                    }
                }
                PackerObj::LoadedApk => {
                    let g = self.ensure_runtime_graph()?;
                    self.charge(1)?;
                    let pkg = self.effective_package_name();
                    match name {
                        "mApplication" => Ok(Some(EvalValue::Ref(g.initial_application))),
                        "mClassLoader" => Ok(Some(EvalValue::Ref(g.app_class_loader))),
                        "mApplicationInfo" => Ok(Some(EvalValue::Ref(g.app_info))),
                        "mPackageName" => self.alloc_str(&pkg).map(Some),
                        "mAppDir" | "mResDir" => {
                            self.alloc_str(&self.app_install().base_apk()).map(Some)
                        }
                        "mDataDir" => self.alloc_str(&format!("/data/user/0/{pkg}")).map(Some),
                        "mLibDir" => self
                            .alloc_str(&self.app_install().native_lib_dir())
                            .map(Some),
                        _ => Ok(None),
                    }
                }
                PackerObj::DisplayMetrics => match name {
                    "widthPixels" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I32(i32::from(
                            self.policy.sandbox.device.screen().0,
                        ))))
                    }
                    "heightPixels" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I32(i32::from(
                            self.policy.sandbox.device.screen().1,
                        ))))
                    }
                    "density" | "scaledDensity" => {
                        self.charge(1)?;
                        let dpi = self.policy.sandbox.device.screen().2;
                        Ok(Some(EvalValue::float(f32::from(dpi) / 160.0)))
                    }
                    "densityDpi" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I32(i32::from(
                            self.policy.sandbox.device.screen().2,
                        ))))
                    }
                    "xdpi" | "ydpi" => {
                        self.charge(1)?;
                        let dpi = self.policy.sandbox.device.screen().2;
                        Ok(Some(EvalValue::float(f32::from(dpi))))
                    }
                    _ => Ok(None),
                },
                PackerObj::RunningAppProcessInfo {
                    process_name,
                    pid,
                    uid,
                    importance,
                } => match name {
                    "processName" => {
                        self.charge(1)?;
                        self.alloc_str(&process_name).map(Some)
                    }
                    "pid" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I32(pid)))
                    }
                    "uid" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I32(uid)))
                    }
                    "importance" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I32(importance)))
                    }
                    "pkgList" => {
                        self.charge(1)?;
                        self.alloc_str_array(&[process_name.as_str()]).map(Some)
                    }
                    _ => Ok(None),
                },
                PackerObj::MemoryInfo {
                    avail_mem,
                    total_mem,
                    threshold,
                    low_memory,
                } => match name {
                    "availMem" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I64(avail_mem)))
                    }
                    "totalMem" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I64(total_mem)))
                    }
                    "threshold" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::I64(threshold)))
                    }
                    "lowMemory" => {
                        self.charge(1)?;
                        Ok(Some(EvalValue::boolean(low_memory)))
                    }
                    _ => Ok(None),
                },
                PackerObj::Pair { first, second } => match name {
                    "first" => {
                        self.charge(1)?;
                        Ok(Some(first))
                    }
                    "second" => {
                        self.charge(1)?;
                        Ok(Some(second))
                    }
                    _ => Ok(None),
                },
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// Handles `Op::InstancePut` on sandbox-modelled Android framework objects.
    pub(crate) fn try_android_instance_put(
        &mut self,
        obj: &EvalValue,
        field: FieldId,
        val: EvalValue,
    ) -> EvalResult<bool> {
        if !self.is_sandbox() {
            return Ok(false);
        }
        if self.cx.program.resolve_field_def(field).is_some() {
            return Ok(false);
        }
        let s = self.cx.program.symbols();
        let Some(fs) = s.get_field(field) else {
            return Ok(false);
        };
        let class = s.type_desc(fs.class).to_owned();
        let name = s.get_string(fs.name).unwrap_or("").to_owned();
        let ty = s.type_desc(fs.ty).to_owned();
        self.try_android_instance_put_by_name(obj, &class, &name, &ty, val)
    }

    /// Handles instance field writes by textual `(class, name, ty)` on sandbox Android objects
    /// (used by `iput`, reflective `Field.set`, and JNI `SetObjectField`).
    pub(crate) fn try_android_instance_put_by_name(
        &mut self,
        obj: &EvalValue,
        class: &str,
        name: &str,
        ty: &str,
        val: EvalValue,
    ) -> EvalResult<bool> {
        if !self.is_sandbox() {
            return Ok(false);
        }
        let EvalValue::Ref(obj_id) = *obj else {
            return Ok(false);
        };
        let stored = if is_reference(ty) && val.is_null() {
            EvalValue::Null
        } else {
            val
        };

        // The protected stream a `FilterInputStream` or `FilterOutputStream` subclass wraps.
        if matches!(
            (name, ty),
            ("in", "Ljava/io/InputStream;") | ("out", "Ljava/io/OutputStream;")
        ) && self.set_wrapped_stream(obj, &stored)?
        {
            self.charge(1)?;
            return Ok(true);
        }

        // ClassLoader.parent (legacy + Wave 16)
        if matches!(
            class,
            "Ljava/lang/ClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;"
        ) && name == "parent"
        {
            self.charge(1)?;
            if let Some(sb) = &mut self.sandbox {
                match stored {
                    EvalValue::Ref(pid) => {
                        sb.android.classloader_parents.insert(obj_id, pid);
                    }
                    v if v.is_null() => {
                        sb.android.classloader_parents.remove(&obj_id);
                    }
                    _ => {}
                }
            }
            return Ok(true);
        }

        // Context / ContextImpl / ContextWrapper hidden fields (also on program subclasses!)
        if self.is_context_instance(obj, class)
            && matches!(name, "mPackageInfo" | "mOuterContext" | "mBase")
        {
            self.charge(1)?;
            self.put_packer_obj_field(obj_id, name, stored)?;
            return Ok(true);
        }

        if let Some(h) = self.native_of::<crate::registry::thread::Message>(obj) {
            return self.put_message_field(&h, name, ty, &stored);
        }

        // Mutable fields on sandbox AndroidObj / PackerObj instances
        let Some(aobj) = self.android_obj_by_id(obj_id).cloned() else {
            return Ok(false);
        };
        let writable = match aobj {
            AndroidObj::ActivityThread => matches!(
                name,
                "mBoundApplication"
                    | "mAllApplications"
                    | "mInitialApplication"
                    | "mPackages"
                    | "mInstrumentation"
            ),
            AndroidObj::ApplicationInfo { .. } => matches!(
                name,
                "className"
                    | "flags"
                    | "icon"
                    | "metaData"
                    | "splitSourceDirs"
                    | "uid"
                    | "targetSdkVersion"
                    | "processName"
                    | "sourceDir"
                    | "publicSourceDir"
                    | "dataDir"
                    | "nativeLibraryDir"
                    | "packageName"
            ),
            AndroidObj::PackageInfo { .. } => matches!(
                name,
                "packageName"
                    | "versionName"
                    | "versionCode"
                    | "signatures"
                    | "signingInfo"
                    | "applicationInfo"
                    | "requestedPermissions"
                    | "services"
                    | "splitNames"
            ),
            AndroidObj::Packer(PackerObj::AppBindData) => {
                matches!(name, "info" | "appInfo" | "processName" | "providers")
            }
            AndroidObj::Packer(PackerObj::LoadedApk) => matches!(
                name,
                "mApplication"
                    | "mClassLoader"
                    | "mApplicationInfo"
                    | "mPackageName"
                    | "mAppDir"
                    | "mResDir"
                    | "mDataDir"
                    | "mLibDir"
            ),
            AndroidObj::Packer(PackerObj::DisplayMetrics) => matches!(
                name,
                "widthPixels"
                    | "heightPixels"
                    | "density"
                    | "densityDpi"
                    | "scaledDensity"
                    | "xdpi"
                    | "ydpi"
            ),
            AndroidObj::Packer(PackerObj::RunningAppProcessInfo { .. }) => {
                matches!(
                    name,
                    "processName" | "pid" | "uid" | "importance" | "pkgList"
                )
            }
            AndroidObj::Packer(PackerObj::MemoryInfo { .. }) => {
                if let Some(AndroidObj::Packer(PackerObj::MemoryInfo {
                    avail_mem,
                    total_mem,
                    threshold,
                    low_memory,
                })) = self.android_obj_by_id_mut(obj_id)
                {
                    match (name, &stored) {
                        ("availMem", EvalValue::I64(v)) => {
                            *avail_mem = *v;
                            self.charge(1)?;
                            return Ok(true);
                        }
                        ("totalMem", EvalValue::I64(v)) => {
                            *total_mem = *v;
                            self.charge(1)?;
                            return Ok(true);
                        }
                        ("threshold", EvalValue::I64(v)) => {
                            *threshold = *v;
                            self.charge(1)?;
                            return Ok(true);
                        }
                        ("lowMemory", EvalValue::I32(v)) => {
                            *low_memory = *v != 0;
                            self.charge(1)?;
                            return Ok(true);
                        }
                        _ => {}
                    }
                }
                false
            }
            AndroidObj::Packer(PackerObj::Pair { .. }) => matches!(name, "first" | "second"),
            AndroidObj::DexPathList { .. } => matches!(
                name,
                "dexElements"
                    | "nativeLibraryDirectories"
                    | "systemNativeLibraryDirectories"
                    | "nativeLibraryPathElements"
                    | "definingContext"
            ),
            _ => false,
        };
        if writable {
            self.charge(1)?;
            if name == "dexElements" {
                self.adopt_dex_elements(obj_id, &stored)?;
            }
            self.put_packer_obj_field(obj_id, name, stored)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn is_framework_field_ref_assignable(&self, val: &EvalValue, ty: &str) -> bool {
        if ty == "Ljava/lang/Object;" {
            return true;
        }
        if let Ok(b) = self.instance_of(val, ty) {
            return b;
        }
        if let Some(rc) = self.heap.runtime_desc(val) {
            if &*rc == ty
                || crate::android_sandbox::is_android_sandbox_subtype(&rc, ty)
                || crate::jdk::is_jdk_supertype(&rc, ty)
            {
                return true;
            }
            if let Some(fw) = self.framework_superclass_of(&rc) {
                if fw == ty
                    || crate::android_sandbox::is_android_sandbox_subtype(&fw, ty)
                    || crate::jdk::is_jdk_supertype(&fw, ty)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Reflective `Field.set*` on `AndroidObj::FrameworkField`.
    pub(crate) fn sandbox_framework_field_set(
        &mut self,
        which: &str,
        field: (&str, &str, &str, bool),
        recv: &EvalValue,
        raw_val: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        let (class, name, ty, is_static) = field;
        self.charge(1)?;
        if !is_static && recv.is_null() {
            return self.throw_runtime("Ljava/lang/NullPointerException;", None, "Field.set(null)");
        }
        let converted = if which == "set" {
            if is_reference(ty) {
                match raw_val {
                    v if v.is_null() => EvalValue::Null,
                    EvalValue::Opaque(_) => {
                        if self.fits(raw_val, ty)? {
                            raw_val.clone()
                        } else {
                            return refuse(Reason::Opaque, "opaque Field.set value");
                        }
                    }
                    EvalValue::Ref(_) | EvalValue::Class(_) => {
                        if !self.is_framework_field_ref_assignable(raw_val, ty) {
                            return self.throw_runtime(
                                "Ljava/lang/IllegalArgumentException;",
                                Some("Field.set reference type mismatch"),
                                "IllegalArgumentException",
                            );
                        }
                        raw_val.clone()
                    }
                    _ => {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Field.set expected reference value"),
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
                        Some(Obj::Boxed(kind, bits)) => (*kind, *bits),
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
                    _ => {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Field.set expected boxed primitive"),
                            "IllegalArgumentException",
                        );
                    }
                };
                match widen_packer_prim(kind, bits, ty) {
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
            if is_reference(ty) {
                return self.throw_runtime(
                    "Ljava/lang/IllegalArgumentException;",
                    Some("Field.set* called on reference field"),
                    "IllegalArgumentException",
                );
            }
            let (src_kind, bits) = match (which, raw_val) {
                ("setBoolean", EvalValue::I32(x)) => (BoxKind::Boolean, i64::from(*x != 0)),
                ("setByte", EvalValue::I32(x)) => (BoxKind::Byte, i64::from(*x as i8)),
                ("setShort", EvalValue::I32(x)) => (BoxKind::Short, i64::from(*x as i16)),
                ("setChar", EvalValue::I32(x)) => (BoxKind::Char, i64::from(*x as u16)),
                ("setInt", EvalValue::I32(x)) => (BoxKind::Int, i64::from(*x)),
                ("setFloat", EvalValue::I32(x)) => (BoxKind::Float, i64::from(*x as u32)),
                ("setLong", EvalValue::I64(x)) => (BoxKind::Long, *x),
                ("setDouble", EvalValue::I64(x)) => (BoxKind::Double, *x),
                _ => {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("Field.set* argument type mismatch"),
                        "IllegalArgumentException",
                    );
                }
            };
            match widen_packer_prim(src_kind, bits, ty) {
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

        let ok = if is_static {
            self.try_android_static_put_by_name(class, name, ty, converted)?
        } else {
            self.try_android_instance_put_by_name(recv, class, name, ty, converted)?
        };
        if ok {
            Ok(None)
        } else {
            refuse(Reason::Unmodelled, "framework Field.set")
        }
    }

    // =========================================================================
    // Constructors (Wave 16)
    // =========================================================================

    pub(crate) fn try_packer_ctor(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() {
            return None;
        }
        match class {
            "Ljava/lang/ref/WeakReference;" | "Ljava/lang/ref/SoftReference;" => {
                Some(self.handle_weak_ref_init(class, desc, args))
            }
            "Landroid/util/SparseArray;"
            | "Landroid/util/SparseIntArray;"
            | "Landroid/util/SparseBooleanArray;" => {
                Some(self.handle_sparse_array_init(class, desc, args))
            }
            "Ldalvik/system/DexFile$OptimizationInfo;" => {
                Some(self.handle_dex_opt_info_init(desc, args))
            }
            "Landroid/app/ActivityManager$MemoryInfo;" => {
                Some(self.handle_memory_info_init(desc, args))
            }
            "Landroid/app/ActivityManager$RunningAppProcessInfo;" => {
                Some(self.handle_running_app_process_info_init(desc, args))
            }
            "Landroid/util/DisplayMetrics;" => Some(self.handle_display_metrics_init(desc, args)),
            "Landroid/util/Pair;" => Some(self.handle_pair_init(desc, args)),
            "Landroid/content/ComponentName;" => Some(self.handle_component_name_init(desc, args)),
            "Ljava/security/SecureRandom;" => Some(self.handle_secure_random_init(desc, args)),
            "Ljava/util/UUID;" => Some(self.handle_uuid_init(desc, args)),
            _ => None,
        }
    }

    fn handle_weak_ref_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "WeakReference.<init> recv",
        ))?;
        if !matches!(
            desc,
            "(Ljava/lang/Object;)V" | "(Ljava/lang/Object;Ljava/lang/ref/ReferenceQueue;)V"
        ) {
            return refuse(Reason::Unmodelled, "WeakReference constructor");
        }
        let referent = args.get(1).cloned().unwrap_or(EvalValue::Null);
        let stored = if referent.is_null() {
            EvalValue::Null
        } else {
            referent
        };
        self.init_android_obj(&recv, class, AndroidObj::Packer(PackerObj::WeakRef(stored)))?;
        Ok(None)
    }

    fn handle_sparse_array_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "SparseArray.<init> recv"))?;
        match desc {
            "()V" => {}
            "(I)V" => {
                if let Some(EvalValue::I32(cap)) = args.get(1) {
                    if *cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("negative initial capacity"),
                            "SparseArray negative capacity",
                        );
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "SparseArray constructor"),
        }
        self.init_android_obj(
            &recv,
            class,
            AndroidObj::Packer(PackerObj::SparseArray {
                entries: BTreeMap::new(),
            }),
        )?;
        Ok(None)
    }

    fn handle_dex_opt_info_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "OptimizationInfo.<init> recv",
        ))?;
        if desc != "(Ljava/lang/String;Ljava/lang/String;)V" {
            return refuse(Reason::Unmodelled, "OptimizationInfo constructor");
        }
        let status = args
            .get(1)
            .cloned()
            .map(|v| self.read_str_opt(&v))
            .transpose()?
            .flatten()
            .unwrap_or_default();
        let reason = args
            .get(2)
            .cloned()
            .map(|v| self.read_str_opt(&v))
            .transpose()?
            .flatten()
            .unwrap_or_default();
        self.init_android_obj(
            &recv,
            "Ldalvik/system/DexFile$OptimizationInfo;",
            AndroidObj::Packer(PackerObj::DexOptimizationInfo { status, reason }),
        )?;
        Ok(None)
    }

    fn handle_memory_info_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "MemoryInfo.<init> recv"))?;
        if desc != "()V" {
            return refuse(Reason::Unmodelled, "MemoryInfo constructor");
        }
        self.init_android_obj(
            &recv,
            "Landroid/app/ActivityManager$MemoryInfo;",
            AndroidObj::Packer(PackerObj::MemoryInfo {
                avail_mem: 0,
                total_mem: 0,
                threshold: 0,
                low_memory: false,
            }),
        )?;
        Ok(None)
    }

    fn handle_running_app_process_info_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "RunningAppProcessInfo.<init> recv",
        ))?;
        if desc != "()V" {
            return refuse(Reason::Unmodelled, "RunningAppProcessInfo constructor");
        }
        let pkg = self.effective_package_name();
        self.init_android_obj(
            &recv,
            "Landroid/app/ActivityManager$RunningAppProcessInfo;",
            AndroidObj::Packer(PackerObj::RunningAppProcessInfo {
                process_name: pkg,
                pid: APP_PID,
                uid: APP_UID,
                importance: 100,
            }),
        )?;
        Ok(None)
    }

    fn handle_display_metrics_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "DisplayMetrics.<init> recv",
        ))?;
        if desc != "()V" {
            return refuse(Reason::Unmodelled, "DisplayMetrics constructor");
        }
        self.init_android_obj(
            &recv,
            "Landroid/util/DisplayMetrics;",
            AndroidObj::Packer(PackerObj::DisplayMetrics),
        )?;
        Ok(None)
    }

    fn handle_pair_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Pair.<init> recv"))?;
        if desc != "(Ljava/lang/Object;Ljava/lang/Object;)V" {
            return refuse(Reason::Unmodelled, "Pair constructor");
        }
        let first = args.get(1).cloned().unwrap_or(EvalValue::Null);
        let second = args.get(2).cloned().unwrap_or(EvalValue::Null);
        self.init_android_obj(
            &recv,
            "Landroid/util/Pair;",
            AndroidObj::Packer(PackerObj::Pair { first, second }),
        )?;
        Ok(None)
    }

    /// A `ComponentName`, or `null` without a target.
    fn component_name(&mut self, target: Option<(String, String)>) -> EvalResult<EvalValue> {
        match target {
            Some((pkg, cls)) => self.alloc_android_obj(
                "Landroid/content/ComponentName;",
                AndroidObj::Packer(PackerObj::ComponentName { pkg, cls }),
            ),
            None => Ok(EvalValue::Null),
        }
    }

    /// The APK's resource `id`.
    pub(crate) fn resource(&self, id: u32) -> Option<dexrs_plugin::EvalResourceEntry> {
        self.sandbox.as_ref()?.apk_ctx?.resource_entry(id)
    }

    fn handle_component_name_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "ComponentName.<init> recv",
        ))?;
        let (pkg, cls) = match desc {
            "(Ljava/lang/String;Ljava/lang/String;)V" => {
                let p_arg = args.get(1).cloned().unwrap_or(EvalValue::Null);
                let c_arg = args.get(2).cloned().unwrap_or(EvalValue::Null);
                let p = self.read_str_req(&p_arg, "ComponentName(null, cls)")?;
                let c = self.read_str_req(&c_arg, "ComponentName(pkg, null)")?;
                (p, c)
            }
            "(Landroid/content/Context;Ljava/lang/String;)V" => {
                let ctx_arg = args.get(1).cloned().unwrap_or(EvalValue::Null);
                if ctx_arg.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("context is null"),
                        "ComponentName(null, String)",
                    );
                }
                let c_arg = args.get(2).cloned().unwrap_or(EvalValue::Null);
                let c = self.read_str_req(&c_arg, "ComponentName(ctx, null)")?;
                (self.effective_package_name(), c)
            }
            "(Landroid/content/Context;Ljava/lang/Class;)V" => {
                let ctx_arg = args.get(1).cloned().unwrap_or(EvalValue::Null);
                let cls_arg = args.get(2).cloned().unwrap_or(EvalValue::Null);
                if ctx_arg.is_null() || cls_arg.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null argument"),
                        "ComponentName(ctx, Class)",
                    );
                }
                let EvalValue::Class(cdesc) = cls_arg else {
                    return refuse(Reason::Unmodelled, "ComponentName(Context, Class) arg");
                };
                let bin = descriptor_to_binary_name(&cdesc).unwrap_or_else(|| cdesc.to_string());
                (self.effective_package_name(), bin)
            }
            _ => return refuse(Reason::Unmodelled, "ComponentName constructor"),
        };
        self.init_android_obj(
            &recv,
            "Landroid/content/ComponentName;",
            AndroidObj::Packer(PackerObj::ComponentName { pkg, cls }),
        )?;
        Ok(None)
    }

    fn handle_secure_random_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "SecureRandom.<init> recv"))?;
        let state = match desc {
            "()V" => self.next_secure_random_default_seed(),
            "([B)V" => {
                let seed_arg = args.get(1).cloned().unwrap_or(EvalValue::Null);
                self.seed_from_byte_array(&seed_arg)?
            }
            _ => return refuse(Reason::Unmodelled, "SecureRandom constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/security/SecureRandom;",
            AndroidObj::Packer(PackerObj::SecureRandom { state }),
        )?;
        Ok(None)
    }

    fn handle_uuid_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "UUID.<init> recv"))?;
        if desc != "(JJ)V" {
            return refuse(Reason::Unmodelled, "UUID constructor");
        }
        let msb = args
            .get(1)
            .and_then(EvalValue::as_i64)
            .ok_or(Refusal::new(Reason::Unmodelled, "UUID msb"))?;
        let lsb = args
            .get(2)
            .and_then(EvalValue::as_i64)
            .ok_or(Refusal::new(Reason::Unmodelled, "UUID lsb"))?;
        self.init_android_obj(
            &recv,
            "Ljava/util/UUID;",
            AndroidObj::Packer(PackerObj::Uuid { msb, lsb }),
        )?;
        Ok(None)
    }

    // =========================================================================
    // Static calls (Wave 16)
    // =========================================================================

    pub(crate) fn try_packer_static_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if !self.is_sandbox() {
            return None;
        }
        match (class, name, desc) {
            // ActivityThread & AppGlobals
            ("Landroid/app/ActivityThread;", "currentProcessName", "()Ljava/lang/String;")
            | ("Landroid/app/AppGlobals;", "getInitialPackage", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            (
                "Landroid/app/AppGlobals;",
                "getInitialApplication",
                "()Landroid/app/Application;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_initial_application().map(Some)
            })()),
            (
                "Landroid/app/AppGlobals;",
                "getPackageManager",
                "()Landroid/content/pm/IPackageManager;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_ipackage_manager().map(Some)
            })()),
            // API 33 PackageInfoFlags & ApplicationInfoFlags
            (
                "Landroid/content/pm/PackageManager$PackageInfoFlags;",
                "of",
                "(J)Landroid/content/pm/PackageManager$PackageInfoFlags;",
            ) => {
                let flags = args.first()?.as_i64()?;
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/pm/PackageManager$PackageInfoFlags;",
                        AndroidObj::Packer(PackerObj::PmFlags(flags)),
                    )
                    .map(Some)
                }))
            }
            (
                "Landroid/content/pm/PackageManager$ApplicationInfoFlags;",
                "of",
                "(J)Landroid/content/pm/PackageManager$ApplicationInfoFlags;",
            ) => {
                let flags = args.first()?.as_i64()?;
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/pm/PackageManager$ApplicationInfoFlags;",
                        AndroidObj::Packer(PackerObj::PmFlags(flags)),
                    )
                    .map(Some)
                }))
            }
            // Process
            ("Landroid/os/Process;", "isIsolated", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            ("Landroid/os/Process;", "is64Bit", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(true))))
            }
            ("Landroid/os/Process;", "myProcessName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            ("Landroid/os/Process;", "setArgV0", "(Ljava/lang/String;)V") => {
                Some(self.charge(1).map(|()| None))
            }
            // VMRuntime
            ("Ldalvik/system/VMRuntime;", "getRuntime", "()Ldalvik/system/VMRuntime;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ldalvik/system/VMRuntime;",
                        AndroidObj::Packer(PackerObj::VmRuntime),
                    )
                    .map(Some)
                }))
            }
            // DexFile.getClassNameList(Object | long | int)
            (
                "Ldalvik/system/DexFile;",
                "getClassNameList",
                "(Ljava/lang/Object;)[Ljava/lang/String;"
                | "(J)[Ljava/lang/String;"
                | "(I)[Ljava/lang/String;",
            ) => {
                let cookie_arg = args.first()?.clone();
                let is_obj_param = desc == "(Ljava/lang/Object;)[Ljava/lang/String;";
                Some(self.handle_dex_file_get_class_name_list(&cookie_arg, is_obj_param))
            }
            // Binder / ServiceManager / IPackageManager$Stub
            (
                "Lcom/android/internal/os/BinderInternal;",
                "getContextObject",
                "()Landroid/os/IBinder;",
            ) => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Landroid/os/BinderProxy;",
                    AndroidObj::Packer(PackerObj::Binder {
                        service: Some("context_manager".to_owned()),
                    }),
                )
                .map(Some)
            })),
            (
                "Landroid/os/ServiceManager;",
                "getService",
                "(Ljava/lang/String;)Landroid/os/IBinder;",
            ) => {
                let svc_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let svc = self.read_str_opt(&svc_arg)?;
                    self.alloc_android_obj(
                        "Landroid/os/BinderProxy;",
                        AndroidObj::Packer(PackerObj::Binder { service: svc }),
                    )
                    .map(Some)
                })())
            }
            (
                "Landroid/os/ServiceManagerNative;",
                "asInterface",
                "(Landroid/os/IBinder;)Landroid/os/IServiceManager;",
            ) => {
                let binder_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    if binder_arg.is_null() {
                        return Ok(Some(EvalValue::Null));
                    }
                    self.alloc_android_obj(
                        "Landroid/os/IServiceManager;",
                        AndroidObj::Packer(PackerObj::ServiceManager),
                    )
                    .map(Some)
                })())
            }
            (
                "Landroid/content/pm/IPackageManager$Stub;",
                "asInterface",
                "(Landroid/os/IBinder;)Landroid/content/pm/IPackageManager;",
            ) => {
                let binder_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    if binder_arg.is_null() {
                        return Ok(Some(EvalValue::Null));
                    }
                    self.alloc_android_obj(
                        "Landroid/content/pm/IPackageManager;",
                        AndroidObj::PackageManager,
                    )
                    .map(Some)
                })())
            }
            // ActivityManager static checks
            (
                "Landroid/app/ActivityManager;",
                "isUserAMonkey" | "isRunningInTestHarness",
                "()Z",
            ) => Some(self.charge(1).map(|()| Some(EvalValue::boolean(false)))),
            (
                "Landroid/app/ActivityManager;",
                "getMyMemoryState",
                "(Landroid/app/ActivityManager$RunningAppProcessInfo;)V",
            ) => Some(self.my_memory_state(args.first()?)),
            // Settings$Global
            (
                "Landroid/provider/Settings$Global;",
                "getInt",
                "(Landroid/content/ContentResolver;Ljava/lang/String;)I",
            ) => {
                let key_arg = args.get(1)?.clone();
                Some(self.handle_settings_global_get_int(&key_arg, None))
            }
            (
                "Landroid/provider/Settings$Global;",
                "getInt",
                "(Landroid/content/ContentResolver;Ljava/lang/String;I)I",
            ) => {
                let key_arg = args.get(1)?.clone();
                let def = args.get(2)?.as_i32()?;
                Some(self.handle_settings_global_get_int(&key_arg, Some(def)))
            }
            (
                "Landroid/provider/Settings$Global;",
                "getString",
                "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let key_arg = args.get(1)?.clone();
                Some(self.handle_settings_global_get_string(&key_arg))
            }
            // Environment
            ("Landroid/os/Environment;", "getExternalStorageDirectory", "()Ljava/io/File;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/io/File;",
                        AndroidObj::File("/storage/emulated/0".to_owned()),
                    )
                    .map(Some)
                }))
            }
            ("Landroid/os/Environment;", "getDataDirectory", "()Ljava/io/File;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File("/data".to_owned()))
                        .map(Some)
                }))
            }
            ("Landroid/os/Environment;", "getRootDirectory", "()Ljava/io/File;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File("/system".to_owned()))
                        .map(Some)
                }))
            }
            ("Landroid/os/Environment;", "getExternalStorageState", "()Ljava/lang/String;") => {
                Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str("mounted").map(Some)),
                )
            }
            // TextUtils
            ("Landroid/text/TextUtils;", "isEmpty", "(Ljava/lang/CharSequence;)Z") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let empty = self.read_char_seq_opt(&arg)?.is_none_or(|s| s.is_empty());
                    Ok(Some(EvalValue::boolean(empty)))
                })())
            }
            (
                "Landroid/text/TextUtils;",
                "equals",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Z",
            ) => {
                let a = args.first()?.clone();
                let b = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let sa = self.read_char_seq_opt(&a)?;
                    let sb = self.read_char_seq_opt(&b)?;
                    Ok(Some(EvalValue::boolean(sa == sb)))
                })())
            }
            (
                "Landroid/text/TextUtils;",
                "join",
                "(Ljava/lang/CharSequence;Ljava/lang/Iterable;)Ljava/lang/String;",
            ) => {
                let delim = args.first()?.clone();
                let iterable = args.get(1)?.clone();
                Some(self.handle_text_utils_join_iterable(&delim, &iterable))
            }
            (
                "Landroid/text/TextUtils;",
                "join",
                "(Ljava/lang/CharSequence;[Ljava/lang/Object;)Ljava/lang/String;",
            ) => {
                let delim = args.first()?.clone();
                let arr = args.get(1)?.clone();
                Some(self.handle_text_utils_join_array(&delim, &arr))
            }
            (
                "Landroid/text/TextUtils;",
                "split",
                "(Ljava/lang/String;Ljava/lang/String;)[Ljava/lang/String;",
            ) => {
                let text = args.first()?.clone();
                let expr = args.get(1)?.clone();
                Some(self.handle_text_utils_split(&text, &expr))
            }
            ("Landroid/text/TextUtils;", "isDigitsOnly", "(Ljava/lang/CharSequence;)Z") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(s) = self.read_char_seq_opt(&arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("TextUtils.isDigitsOnly(null)"),
                            "TextUtils.isDigitsOnly(null)",
                        );
                    };
                    let ok = s.chars().all(|c| c.is_ascii_digit());
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            // Pair.create
            (
                "Landroid/util/Pair;",
                "create",
                "(Ljava/lang/Object;Ljava/lang/Object;)Landroid/util/Pair;",
            ) => {
                let first = args.first()?.clone();
                let second = args.get(1)?.clone();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/util/Pair;",
                        AndroidObj::Packer(PackerObj::Pair { first, second }),
                    )
                    .map(Some)
                }))
            }
            // UUID.randomUUID / fromString
            ("Ljava/util/UUID;", "randomUUID", "()Ljava/util/UUID;") => {
                Some(self.handle_uuid_random())
            }
            ("Ljava/util/UUID;", "fromString", "(Ljava/lang/String;)Ljava/util/UUID;") => {
                let s_arg = args.first()?.clone();
                Some(self.handle_uuid_from_string(&s_arg))
            }
            ("Ljava/util/UUID;", "nameUUIDFromBytes", "([B)Ljava/util/UUID;") => {
                let bytes = args.first()?.clone();
                Some(self.handle_uuid_from_name(&bytes))
            }
            // SecureRandom.getInstance
            (
                "Ljava/security/SecureRandom;",
                "getInstance",
                "(Ljava/lang/String;)Ljava/security/SecureRandom;"
                | "(Ljava/lang/String;Ljava/lang/String;)Ljava/security/SecureRandom;",
            )
            | (
                "Ljava/security/SecureRandom;",
                "getInstanceStrong",
                "()Ljava/security/SecureRandom;",
            ) => Some((|| {
                self.charge(1)?;
                let state = self.next_secure_random_default_seed();
                self.alloc_android_obj(
                    "Ljava/security/SecureRandom;",
                    AndroidObj::Packer(PackerObj::SecureRandom { state }),
                )
                .map(Some)
            })()),
            _ => None,
        }
    }

    // =========================================================================
    // Extra Context / ActivityThread / PackageManager / Intent / ArrayMap / SystemService calls
    // =========================================================================

    /// Wave 16 additions to `Context` / `ContextWrapper` / `ContextImpl` / `Application`.
    pub(crate) fn try_packer_context_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = args.first()?.clone();
        match (name, desc) {
            // Framework Activity / Service lifecycle a program subclass calls through `super`:
            // the base implementation has no side effect the sandbox needs.
            ("onCreate", "(Landroid/os/Bundle;)V" | "()V")
            | (
                "onStart" | "onResume" | "onPause" | "onStop" | "onRestart" | "onDestroy"
                | "onServiceConnected",
                "()V",
            )
            | ("setContentView", "(I)V" | "(Landroid/view/View;)V")
            | ("startActivityForResult", "(Landroid/content/Intent;I)V") => {
                Some(self.charge(1).map(|()| None))
            }
            // Nothing is drawn.
            ("setTheme", "(I)V") => Some(self.charge(1).map(|()| None)),
            ("setOuterContext", "(Landroid/content/Context;)V") => {
                let outer = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let EvalValue::Ref(id) = recv {
                        let stored = if outer.is_null() {
                            EvalValue::Null
                        } else {
                            outer
                        };
                        self.put_packer_obj_field(id, "mOuterContext", stored)?;
                    }
                    Ok(None)
                })())
            }
            ("attach", "(Landroid/content/Context;)V") => {
                // The app's own `attachBaseContext` runs here, on a device as well.
                let base = args.get(1)?.clone();
                let desc = "(Landroid/content/Context;)V";
                let result = self.java_call(&recv, "attachBaseContext", desc, &[base]);
                if result.is_ok() {
                    let _ = self.activate_initial_application();
                }
                Some(result)
            }
            ("getObbDir", "()Ljava/io/File;") => {
                let path = format!(
                    "/storage/emulated/0/Android/obb/{}",
                    self.effective_package_name()
                );
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getExternalFilesDir", "(Ljava/lang/String;)Ljava/io/File;") => {
                let ty_arg = args.get(1)?.clone();
                let pkg = self.effective_package_name();
                Some((|| {
                    self.charge(1)?;
                    let path = match self.read_str_opt(&ty_arg)? {
                        Some(sub) if !sub.is_empty() => {
                            format!("/storage/emulated/0/Android/data/{pkg}/files/{sub}")
                        }
                        _ => format!("/storage/emulated/0/Android/data/{pkg}/files"),
                    };
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                })())
            }
            ("getExternalCacheDir", "()Ljava/io/File;") => {
                let path = format!(
                    "/storage/emulated/0/Android/data/{}/cache",
                    self.effective_package_name()
                );
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getDatabasePath", "(Ljava/lang/String;)Ljava/io/File;") => {
                let name_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let db_name = self.read_str_req(&name_arg, "Context.getDatabasePath(null)")?;
                    let path = self.database_path(&db_name);
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                })())
            }
            ("openFileInput", "(Ljava/lang/String;)Ljava/io/FileInputStream;") => {
                let name_arg = args.get(1)?.clone();
                let pkg = self.effective_package_name();
                Some((|| {
                    self.charge(1)?;
                    let fname = self.read_str_req(&name_arg, "Context.openFileInput(null)")?;
                    if fname.is_empty()
                        || matches!(fname.as_str(), "." | "..")
                        || fname.contains('/')
                        || fname.contains('\0')
                    {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Invalid file name"),
                            "openFileInput invalid file name",
                        );
                    }
                    let path = self.resolve_vfs_path(&format!("/data/user/0/{pkg}/files/{fname}"));
                    let data = match self.file_bytes(&path)? {
                        Ok(data) => data,
                        Err(e) => return self.throw_open_error(&path, e),
                    };
                    self.alloc_android_obj(
                        "Ljava/io/FileInputStream;",
                        AndroidObj::FileInputStream {
                            path,
                            data,
                            pos: 0,
                            closed: false,
                        },
                    )
                    .map(Some)
                })())
            }
            ("openFileOutput", "(Ljava/lang/String;I)Ljava/io/FileOutputStream;") => {
                let name_arg = args.get(1)?.clone();
                let mode = args.get(2)?.as_i32().unwrap_or(0);
                let pkg = self.effective_package_name();
                Some((|| {
                    self.charge(1)?;
                    let fname = self.read_str_req(&name_arg, "Context.openFileOutput(null)")?;
                    if fname.is_empty()
                        || matches!(fname.as_str(), "." | "..")
                        || fname.contains('/')
                        || fname.contains('\0')
                    {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("Invalid file name"),
                            "openFileOutput invalid file name",
                        );
                    }
                    let dir = format!("/data/user/0/{pkg}/files");
                    let path = self.resolve_vfs_path(&format!("{dir}/{fname}"));
                    let append = (mode & 0x8000) != 0;
                    if let Some(sb) = &mut self.sandbox {
                        sb.vfs.mkdirs(&dir);
                        if !append || !sb.vfs.is_file(&path) {
                            if let Err(r) = sb.vfs.write_bytes(&path, &[], false) {
                                if r.reason == Reason::Throws {
                                    return self.throw_runtime(
                                        "Ljava/io/FileNotFoundException;",
                                        Some(&path),
                                        "Context.openFileOutput failed",
                                    );
                                }
                                return Err(r);
                            }
                        }
                    }
                    self.alloc_android_obj(
                        "Ljava/io/FileOutputStream;",
                        AndroidObj::FileOutputStream {
                            path,
                            closed: false,
                        },
                    )
                    .map(Some)
                })())
            }
            ("getOpPackageName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            // The service itself would start later, on the main looper; the caller gets its name.
            (
                "startService" | "startForegroundService",
                "(Landroid/content/Intent;)Landroid/content/ComponentName;",
            ) => {
                let intent = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let target = match self.android_obj(&intent) {
                        Some(AndroidObj::Intent {
                            component, package, ..
                        }) => {
                            if component.is_none() && package.is_none() {
                                return self.throw_runtime(
                                    "Ljava/lang/IllegalArgumentException;",
                                    Some("Service Intent must be explicit"),
                                    "implicit service Intent",
                                );
                            }
                            component.clone()
                        }
                        _ => {
                            return refuse(Reason::Unmodelled, "startService of an unknown Intent");
                        }
                    };
                    self.component_name(target).map(Some)
                })())
            }
            ("startActivity", "(Landroid/content/Intent;)V")
            | (
                "sendBroadcast",
                "(Landroid/content/Intent;)V" | "(Landroid/content/Intent;Ljava/lang/String;)V",
            ) => Some(self.charge(1).map(|()| None)),
            _ => None,
        }
    }

    /// Wave 16 instance methods on `ActivityThread`.
    pub(crate) fn try_packer_activity_thread_call(
        &mut self,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getSystemContext", "()Landroid/app/ContextImpl;") => Some((|| {
                self.charge(1)?;
                let g = self.ensure_runtime_graph()?;
                Ok(Some(EvalValue::Ref(g.system_context)))
            })()),
            ("installContentProviders", "(Landroid/content/Context;Ljava/util/List;)V") => {
                Some(self.charge(1).map(|()| None))
            }
            ("currentProcessName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            ("getInstrumentation", "()Landroid/app/Instrumentation;") => Some((|| {
                self.charge(1)?;
                let g = self.ensure_runtime_graph()?;
                let inst = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| {
                        sb.android
                            .packer
                            .obj_fields
                            .get(&(g.activity_thread, "mInstrumentation".to_owned()))
                            .cloned()
                    })
                    .unwrap_or(EvalValue::Ref(g.instrumentation));
                Ok(Some(inst))
            })()),
            _ => None,
        }
    }

    /// Wave 16 overloads on `PackageManager` / `ApplicationPackageManager` / `IPackageManager`.
    pub(crate) fn try_packer_package_manager_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "getPackageInfo",
                "(Ljava/lang/String;Landroid/content/pm/PackageManager$PackageInfoFlags;)Landroid/content/pm/PackageInfo;"
                | "(Ljava/lang/String;II)Landroid/content/pm/PackageInfo;"
                | "(Ljava/lang/String;JI)Landroid/content/pm/PackageInfo;",
            ) => {
                let pkg_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let req_pkg =
                        self.read_str_req(&pkg_arg, "PackageManager.getPackageInfo(null)")?;
                    self.build_sandbox_package_info(&req_pkg).map(Some)
                })())
            }
            (
                "getApplicationInfo",
                "(Ljava/lang/String;Landroid/content/pm/PackageManager$ApplicationInfoFlags;)Landroid/content/pm/ApplicationInfo;"
                | "(Ljava/lang/String;II)Landroid/content/pm/ApplicationInfo;"
                | "(Ljava/lang/String;JI)Landroid/content/pm/ApplicationInfo;",
            ) => {
                let pkg_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let req_pkg =
                        self.read_str_req(&pkg_arg, "PackageManager.getApplicationInfo(null)")?;
                    self.build_sandbox_application_info(&req_pkg).map(Some)
                })())
            }
            ("getServiceInfo" | "getActivityInfo" | "getReceiverInfo" | "getProviderInfo", _)
                if desc.starts_with("(Landroid/content/ComponentName;") =>
            {
                let (component, flags) = (args.get(1)?.clone(), args.get(2)?.clone());
                Some(self.component_info(name, &component, &flags))
            }
            ("setComponentEnabledSetting", "(Landroid/content/ComponentName;II)V") => {
                Some(self.charge(1).map(|()| None))
            }
            (
                "getInstalledApplications",
                "(I)Ljava/util/List;"
                | "(Landroid/content/pm/PackageManager$ApplicationInfoFlags;)Ljava/util/List;",
            ) => Some((|| {
                self.charge(1)?;
                let pkg = self.effective_package_name();
                let info = self.build_sandbox_application_info(&pkg)?;
                self.new_list(vec![info]).map(Some)
            })()),
            (
                "getInstalledPackages",
                "(I)Ljava/util/List;"
                | "(Landroid/content/pm/PackageManager$PackageInfoFlags;)Ljava/util/List;",
            ) => Some((|| {
                self.charge(1)?;
                let pkg = self.effective_package_name();
                let pi = self.build_sandbox_package_info(&pkg)?;
                self.new_list(vec![pi]).map(Some)
            })()),
            _ => None,
        }
    }

    fn build_sandbox_package_info(&mut self, req_pkg: &str) -> EvalResult<EvalValue> {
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
                        Some(req_pkg),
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
                req_pkg.to_owned(),
                ver_name.unwrap_or_else(|| "1.0.0".to_owned()),
                ver_code.unwrap_or(1),
                certs,
            ),
            None => (req_pkg.to_owned(), "1.0.0".to_owned(), 1, Vec::new()),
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
    }

    /// The package and class of a `ComponentName`.
    pub(crate) fn component_name_of(&self, v: &EvalValue) -> Option<(String, String)> {
        match self.android_obj(v)? {
            AndroidObj::Packer(PackerObj::ComponentName { pkg, cls }) => {
                Some((pkg.clone(), cls.clone()))
            }
            _ => None,
        }
    }

    /// The value of a `PackageManager.ComponentInfoFlags` and the like.
    pub(crate) fn package_manager_flags(&self, v: &EvalValue) -> Option<i64> {
        match self.android_obj(v)? {
            AndroidObj::Packer(PackerObj::PmFlags(flags)) => Some(*flags),
            _ => None,
        }
    }

    /// The `ApplicationInfo` of this app.
    pub(crate) fn app_info_of(&mut self, package: &str) -> EvalResult<EvalValue> {
        self.build_sandbox_application_info(package)
    }

    fn build_sandbox_application_info(&mut self, req_pkg: &str) -> EvalResult<EvalValue> {
        if let Some(own_pkg) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|c| c.package_name())
        {
            if req_pkg != own_pkg {
                return self.throw_runtime(
                    "Landroid/content/pm/PackageManager$NameNotFoundException;",
                    Some(req_pkg),
                    "PackageManager.getApplicationInfo not found",
                );
            }
        }
        let info = make_app_info(req_pkg, &self.app_install_for(req_pkg));
        self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
    }

    /// Wave 16 `Resources.{getIdentifier, getDisplayMetrics}` & `AssetManager.list`
    /// (works for both `AndroidObj` and opaque receivers).
    pub(crate) fn try_packer_res_or_assets_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (class, name, desc) {
            (
                "Landroid/content/res/AssetManager;",
                "list",
                "(Ljava/lang/String;)[Ljava/lang/String;",
            ) => {
                let path_arg = args.get(1)?.clone();
                let entries = args.first().and_then(|a| self.asset_entries(a));
                Some(self.handle_asset_manager_list(&path_arg, entries))
            }
            (
                "Landroid/content/res/Resources;",
                "getIdentifier",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
            ) => {
                let name_arg = args.get(1)?.clone();
                let type_arg = args.get(2)?.clone();
                let pkg_arg = args.get(3)?.clone();
                Some(self.handle_resources_get_identifier(&name_arg, &type_arg, &pkg_arg))
            }
            (
                "Landroid/content/res/Resources;",
                "getDisplayMetrics",
                "()Landroid/util/DisplayMetrics;",
            ) => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Landroid/util/DisplayMetrics;",
                    AndroidObj::Packer(PackerObj::DisplayMetrics),
                )
                .map(Some)
            })),
            _ => None,
        }
    }

    /// `AssetManager.list` over `entries`, or the APK's when the manager is an opaque value.
    fn handle_asset_manager_list(
        &mut self,
        path_arg: &EvalValue,
        entries: Option<EvalResult<Vec<String>>>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let raw_dir = self.read_str_req(path_arg, "AssetManager.list(null)")?;
        let prefix = if raw_dir.is_empty() {
            "assets/".to_owned()
        } else {
            if raw_dir.starts_with('/')
                || raw_dir
                    .chars()
                    .any(|c| c == '\\' || c == '\0' || c.is_control())
                || raw_dir
                    .split('/')
                    .any(|seg| seg.is_empty() || matches!(seg, "." | ".."))
            {
                return self
                    .heap
                    .array("[Ljava/lang/String;", ArrData::L(Vec::new()))
                    .map(Some);
            }
            format!("assets/{raw_dir}/")
        };
        let entries = match entries {
            Some(entries) => entries?,
            None => self.apk_entries(),
        };
        self.charge(entries.len() as u64)?;

        let mut children = BTreeSet::new();
        for entry in &entries {
            if let Some(rest) = entry.strip_prefix(&prefix) {
                if rest.is_empty() {
                    continue;
                }
                if let Some(child) = rest.split('/').next() {
                    if !child.is_empty() {
                        children.insert(child.to_owned());
                        if children.len() >= MAX_ASSET_LIST_ENTRIES {
                            break;
                        }
                    }
                }
            }
        }
        let sorted: Vec<String> = children.into_iter().collect();
        let refs: Vec<&str> = sorted.iter().map(String::as_str).collect();
        self.alloc_str_array(&refs).map(Some)
    }

    fn handle_resources_get_identifier(
        &mut self,
        name_arg: &EvalValue,
        type_arg: &EvalValue,
        pkg_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let name = self.read_str_req(name_arg, "Resources.getIdentifier(null)")?;
        let def_type = self.read_str_opt(type_arg)?.unwrap_or_default();
        let def_pkg = self.read_str_opt(pkg_arg)?.unwrap_or_default();
        let id = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|ctx| ctx.resource_id(&name, &def_type, &def_pkg))
            .map_or(0, |id| id as i32);
        Ok(Some(EvalValue::I32(id)))
    }

    /// Wave 16 `Intent` methods (`setFlags`, `addFlags`, `getFlags`, `setPackage`, `getPackage`).
    pub(crate) fn try_packer_intent_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            ("setFlags", "(I)Landroid/content/Intent;") => {
                let f = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::Intent { flags, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *flags = f;
                    }
                    Ok(Some(recv))
                })())
            }
            ("addFlags", "(I)Landroid/content/Intent;") => {
                let f = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::Intent { flags, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *flags |= f;
                    }
                    Ok(Some(recv))
                })())
            }
            ("getFlags", "()I") => Some((|| {
                self.charge(1)?;
                let f = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { flags, .. }) => *flags,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(f)))
            })()),
            ("setPackage", "(Ljava/lang/String;)Landroid/content/Intent;") => {
                let pkg_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let p = self.read_str_opt(&pkg_arg)?;
                    if let Some(AndroidObj::Intent { package, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *package = p;
                    }
                    Ok(Some(recv))
                })())
            }
            ("getComponent", "()Landroid/content/ComponentName;") => Some((|| {
                self.charge(1)?;
                let target = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { component, .. }) => component.clone(),
                    _ => None,
                };
                self.component_name(target).map(Some)
            })()),
            ("setComponent", "(Landroid/content/ComponentName;)Landroid/content/Intent;")
            | (
                "setClass",
                "(Landroid/content/Context;Ljava/lang/Class;)Landroid/content/Intent;",
            )
            | (
                "setClassName",
                "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"
                | "(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
            ) => Some((|| {
                self.charge(1)?;
                let target = if name == "setComponent" {
                    match args.get(1).and_then(|v| self.android_obj(v)) {
                        Some(AndroidObj::Packer(PackerObj::ComponentName { pkg, cls })) => {
                            Some((pkg.clone(), cls.clone()))
                        }
                        _ => None,
                    }
                } else if name == "setClass" {
                    Some(self.intent_target(args.get(2))?)
                } else {
                    let null = EvalValue::Null;
                    let pkg = if desc.starts_with("(Ljava/lang/String;") {
                        self.read_str_req(args.get(1).unwrap_or(&null), "setClassName(null, _)")?
                    } else {
                        self.effective_package_name()
                    };
                    let cls =
                        self.read_str_req(args.get(2).unwrap_or(&null), "setClassName(_, null)")?;
                    Some((pkg, cls))
                };
                if let Some(AndroidObj::Intent { component, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *component = target;
                }
                Ok(Some(recv))
            })()),
            ("getPackage", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let p = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Intent { package, .. }) => package.clone(),
                    _ => None,
                };
                match p {
                    Some(s) => self.alloc_str(&s).map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            _ => None,
        }
    }

    /// Wave 16 `SystemService` method dispatch (`SensorManager`, `ActivityManager`,
    /// `ConnectivityManager`, `TelephonyManager`). Also works on opaque service receivers.
    pub(crate) fn try_packer_system_service_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let runtime_cls = args.first().and_then(|v| {
            if let EvalValue::Ref(id) = v {
                self.heap.get(*id).map(|o| o.class().to_string())
            } else {
                None
            }
        });
        let eff_class = match class {
            "Landroid/hardware/SensorManager;"
            | "Landroid/hardware/SystemSensorManager;"
            | "Landroid/app/ActivityManager;"
            | "Landroid/net/ConnectivityManager;"
            | "Landroid/telephony/TelephonyManager;"
            | "Landroid/os/PowerManager;"
            | "Landroid/app/NotificationManager;"
            | "Landroid/app/admin/DevicePolicyManager;"
            | "Landroid/os/UserManager;"
            | "Landroid/app/LocaleManager;"
            | "Landroid/app/KeyguardManager;"
            | "Landroid/view/accessibility/AccessibilityManager;" => class,
            _ => runtime_cls.as_deref().unwrap_or(class),
        };
        match eff_class {
            "Landroid/hardware/SensorManager;" | "Landroid/hardware/SystemSensorManager;" => {
                self.try_sensor_manager_call(name, desc, args)
            }
            // `dalvik.vm.heapgrowthlimit` and `heapsize` of phones with this much memory.
            "Landroid/app/ActivityManager;"
                if matches!(name, "getMemoryClass" | "getLargeMemoryClass") =>
            {
                let mb = if name == "getMemoryClass" { 256 } else { 512 };
                Some(self.charge(1).map(|()| Some(EvalValue::I32(mb))))
            }
            "Landroid/app/ActivityManager;" => self.try_activity_manager_call(name, desc, args),
            "Landroid/net/ConnectivityManager;" => {
                self.try_connectivity_manager_call(name, desc, args)
            }
            "Landroid/telephony/TelephonyManager;" => self.try_telephony_manager_call(name, desc),
            "Landroid/app/NotificationManager;"
                if name.contains("NotificationChannel") && !name.contains("Group") =>
            {
                self.notification_channel_call(name, args)
            }
            "Landroid/app/NotificationManager;"
                if name == "setNotificationDelegate" && desc == "(Ljava/lang/String;)V" =>
            {
                Some(self.set_notification_delegate(args.get(1)?))
            }
            "Landroid/app/NotificationManager;"
                if name == "getNotificationDelegate" && desc == "()Ljava/lang/String;" =>
            {
                Some(self.charge(1).and_then(|()| {
                    let sb = self.sandbox.as_ref();
                    match sb.and_then(|sb| sb.android.notification_delegate.clone()) {
                        Some(p) => self.alloc_str(&p).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                }))
            }
            "Landroid/app/NotificationManager;" => match (name, desc.ends_with(")V")) {
                (
                    "notify"
                    | "cancel"
                    | "cancelAll"
                    | "createNotificationChannel"
                    | "createNotificationChannels"
                    | "createNotificationChannelGroup"
                    | "createNotificationChannelGroups"
                    | "deleteNotificationChannel"
                    | "deleteNotificationChannelGroup",
                    true,
                ) => Some(self.charge(1).map(|()| None)),
                ("areNotificationsEnabled", _) => {
                    Some(self.charge(1).map(|()| Some(EvalValue::boolean(true))))
                }
                _ => None,
            },
            "Landroid/os/PowerManager;"
                if name == "newWakeLock"
                    && desc == "(ILjava/lang/String;)Landroid/os/PowerManager$WakeLock;" =>
            {
                Some(self.new_wake_lock(args))
            }
            // An unlocked phone in use, whose battery optimization the user never turned off.
            "Landroid/os/PowerManager;" => {
                let on = match (name, desc) {
                    ("isInteractive" | "isScreenOn", "()Z") => true,
                    ("isIgnoringBatteryOptimizations", "(Ljava/lang/String;)Z")
                    | ("isPowerSaveMode" | "isDeviceIdleMode", "()Z") => false,
                    _ => return None,
                };
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(on))))
            }
            // The phone's only user, who has unlocked it since it started.
            "Landroid/os/UserManager;" => {
                let yes = match (name, desc) {
                    ("isUserUnlocked" | "isSystemUser", "()Z") => true,
                    ("isManagedProfile" | "isDemoUser" | "isUserAGoat", "()Z") => false,
                    _ => return None,
                };
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(yes))))
            }
            // An unlocked phone without a PIN, pattern or password, so there is no credential to
            // confirm either.
            "Landroid/app/KeyguardManager;" => {
                let value = match (name, desc) {
                    (
                        "isDeviceSecure"
                        | "isKeyguardSecure"
                        | "isDeviceLocked"
                        | "isKeyguardLocked"
                        | "inKeyguardRestrictedInputMode",
                        "()Z",
                    ) => EvalValue::boolean(false),
                    (
                        "createConfirmDeviceCredentialIntent",
                        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/Intent;",
                    ) => EvalValue::Null,
                    _ => return None,
                };
                Some(self.charge(1).map(|()| Some(value)))
            }
            // The user picked no language for a single app.
            "Landroid/app/LocaleManager;" => {
                let list = match (name, desc) {
                    ("getApplicationLocales", "()Landroid/os/LocaleList;") => "getEmptyLocaleList",
                    ("getSystemLocales", "()Landroid/os/LocaleList;") => "getDefault",
                    _ => return None,
                };
                Some(self.locale_list(list))
            }
            // A personal phone: no device admin and no owner, and an encrypted `/data`.
            "Landroid/app/admin/DevicePolicyManager;" => {
                let value = match (name, desc) {
                    ("getActiveAdmins", "()Ljava/util/List;") => EvalValue::Null,
                    (
                        "isAdminActive" | "getCameraDisabled",
                        "(Landroid/content/ComponentName;)Z",
                    )
                    | (
                        "isDeviceOwnerApp" | "isProfileOwnerApp" | "isLockTaskPermitted",
                        "(Ljava/lang/String;)Z",
                    ) => EvalValue::boolean(false),
                    // ENCRYPTION_STATUS_ACTIVE_PER_USER
                    ("getStorageEncryptionStatus", "()I") => EvalValue::I32(5),
                    _ => return None,
                };
                Some(self.charge(1).map(|()| Some(value)))
            }
            "Landroid/view/accessibility/AccessibilityManager;" => {
                self.try_accessibility_manager_call(name, desc, args)
            }
            _ => None,
        }
    }

    // =========================================================================
    // PackerObj instance method dispatch
    // =========================================================================

    pub(crate) fn try_packer_obj_method(
        &mut self,
        recv_id: ObjId,
        pobj: &PackerObj,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match pobj {
            PackerObj::LoadedApk => self.try_loaded_apk_call(recv_id, name, desc, args),
            PackerObj::Instrumentation => self.try_instrumentation_call(name, desc, args),
            PackerObj::WeakRef(_) => self.try_weak_ref_call(recv_id, name, desc),
            PackerObj::SparseArray { .. } => self.try_sparse_array_call(recv_id, name, desc, args),
            PackerObj::SigningInfo { certs } => self.try_signing_info_call(certs, name, desc),
            PackerObj::PmFlags(val) => {
                if name == "getValue" && desc == "()J" {
                    let v = *val;
                    Some(self.charge(1).map(|()| Some(EvalValue::I64(v))))
                } else {
                    None
                }
            }
            PackerObj::VmRuntime => self.try_vm_runtime_call(name, desc),
            PackerObj::DexOptimizationInfo { status, reason } => match (name, desc) {
                ("getStatus", "()Ljava/lang/String;") => {
                    let s = status.clone();
                    Some(self.charge(1).and_then(|()| self.alloc_str(&s).map(Some)))
                }
                ("getReason", "()Ljava/lang/String;") => {
                    let r = reason.clone();
                    Some(self.charge(1).and_then(|()| self.alloc_str(&r).map(Some)))
                }
                _ => None,
            },
            PackerObj::ServiceManager => {
                if name == "getService" && desc == "(Ljava/lang/String;)Landroid/os/IBinder;" {
                    let svc_arg = args.get(1)?.clone();
                    Some((|| {
                        self.charge(1)?;
                        let svc = self.read_str_opt(&svc_arg)?;
                        self.alloc_android_obj(
                            "Landroid/os/BinderProxy;",
                            AndroidObj::Packer(PackerObj::Binder { service: svc }),
                        )
                        .map(Some)
                    })())
                } else {
                    None
                }
            }
            PackerObj::Sensor {
                sensor_type,
                name: sname,
                vendor,
            } => match (name, desc) {
                ("getName", "()Ljava/lang/String;") => {
                    let s = sname.clone();
                    Some(self.charge(1).and_then(|()| self.alloc_str(&s).map(Some)))
                }
                ("getVendor", "()Ljava/lang/String;") => {
                    let v = vendor.clone();
                    Some(self.charge(1).and_then(|()| self.alloc_str(&v).map(Some)))
                }
                ("getType", "()I") => {
                    let t = *sensor_type;
                    Some(self.charge(1).map(|()| Some(EvalValue::I32(t))))
                }
                _ => None,
            },
            PackerObj::NetworkInfo => match (name, desc) {
                ("isAvailable" | "isConnected" | "isConnectedOrConnecting", "()Z") => {
                    Some(self.charge(1).map(|()| Some(EvalValue::boolean(true))))
                }
                ("getType", "()I") => Some(self.charge(1).map(|()| Some(EvalValue::I32(1)))),
                ("getTypeName", "()Ljava/lang/String;") => Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str("WIFI").map(Some)),
                ),
                _ => None,
            },
            PackerObj::NetworkCapabilities => match (name, desc) {
                ("hasTransport", "(I)Z") => {
                    let t = args.get(1)?.as_i32()?;
                    Some(self.charge(1).map(|()| Some(EvalValue::boolean(t == 1))))
                }
                ("hasCapability", "(I)Z") => {
                    let c = args.get(1)?.as_i32()?;
                    Some(
                        self.charge(1)
                            .map(|()| Some(EvalValue::boolean(matches!(c, 12 | 16)))),
                    )
                }
                _ => None,
            },
            PackerObj::ComponentName { pkg, cls } => match (name, desc) {
                ("getPackageName", "()Ljava/lang/String;") => {
                    let p = pkg.clone();
                    Some(self.charge(1).and_then(|()| self.alloc_str(&p).map(Some)))
                }
                ("getClassName", "()Ljava/lang/String;") => {
                    let c = cls.clone();
                    Some(self.charge(1).and_then(|()| self.alloc_str(&c).map(Some)))
                }
                ("flattenToString", "()Ljava/lang/String;") => {
                    let flat = format!("{pkg}/{cls}");
                    Some(
                        self.charge(1)
                            .and_then(|()| self.alloc_str(&flat).map(Some)),
                    )
                }
                ("flattenToShortString", "()Ljava/lang/String;") => {
                    let short = cls
                        .strip_prefix(pkg.as_str())
                        .filter(|rest| rest.starts_with('.'))
                        .map_or_else(|| format!("{pkg}/{cls}"), |rest| format!("{pkg}/{rest}"));
                    Some(
                        self.charge(1)
                            .and_then(|()| self.alloc_str(&short).map(Some)),
                    )
                }
                _ => None,
            },
            PackerObj::Uuid { msb, lsb } => match (name, desc) {
                ("getMostSignificantBits", "()J") => {
                    let v = *msb;
                    Some(self.charge(1).map(|()| Some(EvalValue::I64(v))))
                }
                ("getLeastSignificantBits", "()J") => {
                    let v = *lsb;
                    Some(self.charge(1).map(|()| Some(EvalValue::I64(v))))
                }
                _ => None,
            },
            PackerObj::SecureRandom { .. } => {
                self.try_secure_random_call(recv_id, name, desc, args)
            }
            _ => None,
        }
    }

    /// `equals()` support for Wave 16 `PackerObj` instances.
    pub(crate) fn packer_object_equals(
        &mut self,
        a: &PackerObj,
        b: &PackerObj,
    ) -> Option<EvalResult<bool>> {
        match (a, b) {
            (PackerObj::Uuid { msb: m1, lsb: l1 }, PackerObj::Uuid { msb: m2, lsb: l2 }) => {
                Some(Ok(m1 == m2 && l1 == l2))
            }
            (
                PackerObj::ComponentName { pkg: p1, cls: c1 },
                PackerObj::ComponentName { pkg: p2, cls: c2 },
            ) => Some(Ok(p1 == p2 && c1 == c2)),
            (
                PackerObj::Pair {
                    first: f1,
                    second: s1,
                },
                PackerObj::Pair {
                    first: f2,
                    second: s2,
                },
            ) => Some(
                self.java_equals(f1, f2)
                    .and_then(|eq| Ok(eq && self.java_equals(s1, s2)?)),
            ),
            (PackerObj::PmFlags(x), PackerObj::PmFlags(y)) => Some(Ok(x == y)),
            _ => None,
        }
    }

    // =========================================================================
    // Individual Wave 16 class method handlers
    // =========================================================================

    fn try_loaded_apk_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getClassLoader", "()Ljava/lang/ClassLoader;") => Some((|| {
                self.charge(1)?;
                let g = self.ensure_runtime_graph()?;
                let cl = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| {
                        sb.android
                            .packer
                            .obj_fields
                            .get(&(recv_id, "mClassLoader".to_owned()))
                            .cloned()
                    })
                    .unwrap_or(EvalValue::Ref(g.app_class_loader));
                Ok(Some(cl))
            })()),
            ("makeApplication", "(ZLandroid/app/Instrumentation;)Landroid/app/Application;") => {
                let force_default = args.get(1)?.as_i32().is_some_and(|x| x != 0);
                let instr_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let g = self.ensure_runtime_graph()?;
                    if let Some(existing) = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| {
                            sb.android
                                .packer
                                .obj_fields
                                .get(&(recv_id, "mApplication".to_owned()))
                                .cloned()
                        })
                        .filter(|v| !v.is_null())
                    {
                        return Ok(Some(existing));
                    }
                    let app_info_val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| {
                            sb.android
                                .packer
                                .obj_fields
                                .get(&(recv_id, "mApplicationInfo".to_owned()))
                                .cloned()
                        })
                        .unwrap_or(EvalValue::Ref(g.app_info));
                    let cls_name = if force_default {
                        "android.app.Application".to_owned()
                    } else if let EvalValue::Ref(ai_id) = app_info_val {
                        let name_val = self
                            .sandbox
                            .as_ref()
                            .and_then(|sb| {
                                sb.android
                                    .packer
                                    .obj_fields
                                    .get(&(ai_id, "className".to_owned()))
                                    .cloned()
                            })
                            .unwrap_or(EvalValue::Null);
                        self.read_str_opt(&name_val)?
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "android.app.Application".to_owned())
                    } else {
                        "android.app.Application".to_owned()
                    };
                    let app_ctx =
                        self.alloc_android_obj("Landroid/app/ContextImpl;", AndroidObj::Context)?;
                    let app = self.instantiate_application(&cls_name, &app_ctx)?;
                    if let EvalValue::Ref(app_ctx_id) = app_ctx {
                        self.put_packer_obj_field(
                            app_ctx_id,
                            "mPackageInfo",
                            EvalValue::Ref(recv_id),
                        )?;
                        self.put_packer_obj_field(app_ctx_id, "mOuterContext", app.clone())?;
                    }
                    self.put_packer_obj_field(recv_id, "mApplication", app.clone())?;
                    self.put_packer_obj_field(
                        g.activity_thread,
                        "mInitialApplication",
                        app.clone(),
                    )?;
                    let all = EvalValue::Ref(g.all_applications);
                    let add = "(Ljava/lang/Object;)Z";
                    self.java_call(&all, "add", add, std::slice::from_ref(&app))?;
                    if !instr_arg.is_null() {
                        self.invoke_application_on_create(&app)?;
                    }
                    Ok(Some(app))
                })())
            }
            _ => None,
        }
    }

    fn invoke_application_on_create(&mut self, app_arg: &EvalValue) -> EvalResult<()> {
        if self.has_program_method_override(app_arg, "onCreate", "()V") {
            if self.depth() > self.policy.max_depth {
                return refuse(Reason::Depth, "callApplicationOnCreate depth");
            }
            if let Some(rc) = self.heap.runtime_desc(app_arg) {
                if let Ok((mid, _, _)) =
                    self.resolve_vm_program_method(&rc, "onCreate", "()V", false, None, true)
                {
                    self.reflect_depth += 1;
                    let res = self.without_trampoline(|ev| {
                        ev.invoke_inner(InvokeKind::Virtual, mid, std::slice::from_ref(app_arg))
                    });
                    self.reflect_depth -= 1;
                    res?;
                }
            }
        }
        Ok(())
    }

    fn try_instrumentation_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "newApplication",
                "(Ljava/lang/ClassLoader;Ljava/lang/String;Landroid/content/Context;)Landroid/app/Application;",
            ) => {
                let cls_arg = args.get(2)?.clone();
                let ctx_arg = args.get(3)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cls_name = self
                        .read_str_req(&cls_arg, "Instrumentation.newApplication(cl, null, ctx)")?;
                    self.instantiate_application(&cls_name, &ctx_arg).map(Some)
                })())
            }
            ("callApplicationOnCreate", "(Landroid/app/Application;)V") => {
                let app_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if app_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("callApplicationOnCreate(null)"),
                            "callApplicationOnCreate(null)",
                        );
                    }
                    self.invoke_application_on_create(&app_arg)?;
                    Ok(None)
                })())
            }
            _ => None,
        }
    }

    fn instantiate_application(
        &mut self,
        binary_name: &str,
        base_ctx: &EvalValue,
    ) -> EvalResult<EvalValue> {
        let desc = format!("L{};", binary_name.replace('.', "/"));
        let maybe_prog_ty = self
            .cx
            .program
            .symbols()
            .lookup_type(&desc)
            .filter(|&ty| self.is_program_class(ty));

        let app = if let Some(ty) = maybe_prog_ty {
            if self.depth() > self.policy.max_depth {
                return refuse(Reason::Depth, "newApplication depth");
            }
            let obj = self.new_instance(ty)?;
            if let Ok((ctor_id, _, _)) =
                self.resolve_vm_program_method(&desc, "<init>", "()V", false, None, false)
            {
                self.reflect_depth += 1;
                let res = self.without_trampoline(|ev| {
                    ev.invoke_inner(InvokeKind::Direct, ctor_id, std::slice::from_ref(&obj))
                });
                self.reflect_depth -= 1;
                res?;
            }
            if let EvalValue::Ref(app_id) = obj {
                let stored_base = if base_ctx.is_null() {
                    EvalValue::Null
                } else {
                    base_ctx.clone()
                };
                self.put_packer_obj_field(app_id, "mBase", stored_base)?;
            }
            if self.has_program_method_override(
                &obj,
                "attachBaseContext",
                "(Landroid/content/Context;)V",
            ) {
                if let Ok((mid, _, _)) = self.resolve_vm_program_method(
                    &desc,
                    "attachBaseContext",
                    "(Landroid/content/Context;)V",
                    false,
                    None,
                    true,
                ) {
                    self.reflect_depth += 1;
                    let res = self.without_trampoline(|ev| {
                        ev.invoke_inner(InvokeKind::Virtual, mid, &[obj.clone(), base_ctx.clone()])
                    });
                    self.reflect_depth -= 1;
                    res?;
                }
            }
            obj
        } else {
            let obj = self.alloc_android_obj("Landroid/app/Application;", AndroidObj::Context)?;
            if let EvalValue::Ref(app_id) = obj {
                let stored_base = if base_ctx.is_null() {
                    EvalValue::Ref(app_id)
                } else {
                    base_ctx.clone()
                };
                self.put_packer_obj_field(app_id, "mBase", stored_base)?;
            }
            obj
        };
        Ok(app)
    }

    fn try_weak_ref_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("get", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let val = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Packer(PackerObj::WeakRef(v))) => v.clone(),
                    _ => EvalValue::Null,
                };
                Ok(Some(val))
            })()),
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::Packer(PackerObj::WeakRef(slot))) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *slot = EvalValue::Null;
                }
                Ok(None)
            })()),
            ("enqueue" | "isEnqueued", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            _ => None,
        }
    }

    fn try_sparse_array_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("put" | "append", "(ILjava/lang/Object;)V" | "(II)V" | "(IZ)V") => {
                let key = args.get(1)?.as_i32()?;
                let raw_val = args.get(2)?.clone();
                let stored = if desc == "(IZ)V" {
                    EvalValue::boolean(raw_val.as_i32().is_some_and(|x| x != 0))
                } else {
                    raw_val
                };
                Some((|| {
                    self.charge(1)?;
                    let Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) =
                        self.android_obj_by_id_mut(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not a SparseArray");
                    };
                    if !entries.contains_key(&key) && entries.len() >= MAX_PACKER_MAP_ENTRIES {
                        return refuse(Reason::Budget, "SparseArray entry limit exceeded");
                    }
                    entries.insert(key, stored);
                    Ok(None)
                })())
            }
            ("get", "(I)Ljava/lang/Object;") => {
                let key = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.get(&key).cloned().unwrap_or(EvalValue::Null)
                        }
                        _ => EvalValue::Null,
                    };
                    Ok(Some(val))
                })())
            }
            ("get", "(ILjava/lang/Object;)Ljava/lang/Object;") => {
                let key = args.get(1)?.as_i32()?;
                let def = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.get(&key).cloned().unwrap_or(def)
                        }
                        _ => def,
                    };
                    Ok(Some(val))
                })())
            }
            ("get", "(I)I") => {
                let key = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.get(&key).and_then(EvalValue::as_i32).unwrap_or(0)
                        }
                        _ => 0,
                    };
                    Ok(Some(EvalValue::I32(val)))
                })())
            }
            ("get", "(II)I") => {
                let key = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.get(&key).and_then(EvalValue::as_i32).unwrap_or(def)
                        }
                        _ => def,
                    };
                    Ok(Some(EvalValue::I32(val)))
                })())
            }
            ("get", "(I)Z") => {
                let key = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => entries
                            .get(&key)
                            .and_then(EvalValue::as_i32)
                            .is_some_and(|x| x != 0),
                        _ => false,
                    };
                    Ok(Some(EvalValue::boolean(val)))
                })())
            }
            ("get", "(IZ)Z") => {
                let key = args.get(1)?.as_i32()?;
                let def = args.get(2)?.as_i32().is_some_and(|x| x != 0);
                Some((|| {
                    self.charge(1)?;
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => entries
                            .get(&key)
                            .and_then(EvalValue::as_i32)
                            .map_or(def, |x| x != 0),
                        _ => def,
                    };
                    Ok(Some(EvalValue::boolean(val)))
                })())
            }
            ("delete" | "remove", "(I)V") => {
                let key = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        entries.remove(&key);
                    }
                    Ok(None)
                })())
            }
            ("removeAt", "(I)V") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.len()
                        }
                        _ => 0,
                    };
                    self.charge(len as u64)?;
                    let key_opt = if idx >= 0 && (idx as usize) < len {
                        match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                                entries.keys().nth(idx as usize).copied()
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let Some(k) = key_opt else {
                        return self.throw_runtime(
                            "Ljava/lang/ArrayIndexOutOfBoundsException;",
                            Some("SparseArray.removeAt index out of bounds"),
                            "SparseArray.removeAt",
                        );
                    };
                    if let Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        entries.remove(&k);
                    }
                    Ok(None)
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                        entries.len() as i32
                    }
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("keyAt", "(I)I") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.len()
                        }
                        _ => 0,
                    };
                    self.charge(len as u64)?;
                    let found = if idx >= 0 && (idx as usize) < len {
                        match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                                entries.keys().nth(idx as usize).copied()
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    match found {
                        Some(k) => Ok(Some(EvalValue::I32(k))),
                        None => self.throw_runtime(
                            "Ljava/lang/ArrayIndexOutOfBoundsException;",
                            Some("SparseArray.keyAt index out of bounds"),
                            "SparseArray.keyAt",
                        ),
                    }
                })())
            }
            ("valueAt", "(I)Ljava/lang/Object;" | "(I)I" | "(I)Z") => {
                let idx = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.len()
                        }
                        _ => 0,
                    };
                    self.charge(len as u64)?;
                    let found = if idx >= 0 && (idx as usize) < len {
                        match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                                entries.values().nth(idx as usize).cloned()
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    match found {
                        Some(v) => Ok(Some(v)),
                        None => self.throw_runtime(
                            "Ljava/lang/ArrayIndexOutOfBoundsException;",
                            Some("SparseArray.valueAt index out of bounds"),
                            "SparseArray.valueAt",
                        ),
                    }
                })())
            }
            ("setValueAt", "(ILjava/lang/Object;)V" | "(II)V" | "(IZ)V") => {
                let idx = args.get(1)?.as_i32()?;
                let raw_val = args.get(2)?.clone();
                let new_val = if desc == "(IZ)V" {
                    EvalValue::boolean(raw_val.as_i32().is_some_and(|x| x != 0))
                } else {
                    raw_val
                };
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.len()
                        }
                        _ => 0,
                    };
                    self.charge(len as u64)?;
                    let key_opt = if idx >= 0 && (idx as usize) < len {
                        match self.android_obj_by_id(recv_id) {
                            Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                                entries.keys().nth(idx as usize).copied()
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let Some(k) = key_opt else {
                        return self.throw_runtime(
                            "Ljava/lang/ArrayIndexOutOfBoundsException;",
                            Some("SparseArray.setValueAt index out of bounds"),
                            "SparseArray.setValueAt",
                        );
                    };
                    if let Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        entries.insert(k, new_val);
                    }
                    Ok(None)
                })())
            }
            ("indexOfKey", "(I)I") => {
                let key = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let len = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => {
                            entries.len()
                        }
                        _ => 0,
                    };
                    self.charge(len as u64)?;
                    let pos = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) => entries
                            .keys()
                            .position(|&k| k == key)
                            .map_or(-1, |i| i as i32),
                        _ => -1,
                    };
                    Ok(Some(EvalValue::I32(pos)))
                })())
            }
            ("clear", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::Packer(PackerObj::SparseArray { entries })) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    entries.clear();
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn alloc_signature_array(
        &mut self,
        certs_owned: Vec<Vec<u8>>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(certs_owned.len() as u64))?;
        let mut sigs = Vec::with_capacity(certs_owned.len());
        for der in certs_owned {
            sigs.push(
                self.alloc_android_obj(
                    "Landroid/content/pm/Signature;",
                    AndroidObj::Signature(der),
                )?,
            );
        }
        self.heap
            .array("[Landroid/content/pm/Signature;", ArrData::L(sigs))
            .map(Some)
    }

    fn try_signing_info_call(
        &mut self,
        certs: &[Vec<u8>],
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("hasMultipleSigners", "()Z") => {
                let multi = certs.len() > 1;
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(multi))))
            }
            ("hasPastSigningCertificates", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            ("getApkContentsSigners", "()[Landroid/content/pm/Signature;") => {
                let certs_owned = certs.to_vec();
                Some(self.alloc_signature_array(certs_owned))
            }
            ("getSigningCertificateHistory", "()[Landroid/content/pm/Signature;") => {
                if certs.len() > 1 {
                    return Some(self.charge(1).map(|()| Some(EvalValue::Null)));
                }
                let certs_owned = certs.to_vec();
                Some(self.alloc_signature_array(certs_owned))
            }
            _ => None,
        }
    }

    fn try_vm_runtime_call(
        &mut self,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("is64Bit", "()Z") => Some(self.charge(1).map(|()| Some(EvalValue::boolean(true)))),
            ("vmInstructionSet", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("arm64").map(Some)),
            ),
            ("vmVersion", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("2.1.0").map(Some)),
            ),
            ("setHiddenApiExemptions", "([Ljava/lang/String;)V") => {
                Some(self.charge(1).map(|()| None))
            }
            ("getTargetSdkVersion", "()I") => {
                let sdk = self.policy.sandbox.device.sdk_int();
                Some(self.charge(1).map(|()| Some(EvalValue::I32(sdk))))
            }
            _ => None,
        }
    }

    fn handle_dex_file_get_class_name_list(
        &mut self,
        cookie_arg: &EvalValue,
        is_obj_param: bool,
    ) -> EvalResult<Option<EvalValue>> {
        enum CookieKey {
            Array(Vec<i64>),
            Scalar(i64),
        }

        self.charge(1)?;
        if is_obj_param && cookie_arg.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("DexFile.getClassNameList(null)"),
                "DexFile.getClassNameList(null)",
            );
        }

        let cookie_key = match cookie_arg {
            EvalValue::I64(c) => Some(CookieKey::Scalar(*c)),
            EvalValue::I32(c) => Some(CookieKey::Scalar(i64::from(*c))),
            EvalValue::Ref(id) => match self.heap.get(*id) {
                Some(Obj::Array(arr)) => match &arr.data {
                    ArrData::J(vals) => Some(CookieKey::Array(vals.clone())),
                    _ => None,
                },
                Some(Obj::Boxed(BoxKind::Long, bits)) => Some(CookieKey::Scalar(*bits)),
                Some(Obj::Boxed(BoxKind::Int, bits)) => {
                    Some(CookieKey::Scalar(i64::from(*bits as i32)))
                }
                _ => None,
            },
            _ => None,
        };

        let Some(cookie_key) = cookie_key else {
            return self
                .heap
                .array("[Ljava/lang/String;", ArrData::L(Vec::new()))
                .map(Some);
        };
        if matches!(cookie_key, CookieKey::Scalar(0)) {
            return self
                .heap
                .array("[Ljava/lang/String;", ArrData::L(Vec::new()))
                .map(Some);
        }

        let obj_count = self
            .sandbox
            .as_ref()
            .map_or(0, |sb| sb.android.objects.len());
        self.charge(obj_count as u64)?;
        let found: Option<Rc<[String]>> = self.sandbox.as_ref().and_then(|sb| {
            sb.android.objects.values().find_map(|obj| match obj {
                AndroidObj::DexFile {
                    classes, cookie, ..
                } => {
                    let matched = match &cookie_key {
                        CookieKey::Array(vals) => *cookie == *vals,
                        CookieKey::Scalar(c) => cookie.contains(c),
                    };
                    matched.then(|| Rc::clone(classes))
                }
                _ => None,
            })
        });
        let Some(classes) = found else {
            return self
                .heap
                .array("[Ljava/lang/String;", ArrData::L(Vec::new()))
                .map(Some);
        };
        let refs: Vec<&str> = classes.iter().map(String::as_str).collect();
        self.alloc_str_array(&refs).map(Some)
    }

    fn try_sensor_manager_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const SENSORS: [(i32, &str, &str); 3] = [
            (1, "BMI160 Accelerometer", "Bosch"),
            (4, "BMI160 Gyroscope", "Bosch"),
            (2, "LSM6DSO Magnetometer", "STMicroelectronics"),
        ];
        match (name, desc) {
            ("getSensorList", "(I)Ljava/util/List;") => {
                let sensor_type = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let mut list = Vec::new();
                    for (ty, sname, vendor) in SENSORS {
                        if sensor_type == -1 || sensor_type == ty {
                            list.push(self.alloc_android_obj(
                                "Landroid/hardware/Sensor;",
                                AndroidObj::Packer(PackerObj::Sensor {
                                    sensor_type: ty,
                                    name: sname.to_owned(),
                                    vendor: vendor.to_owned(),
                                }),
                            )?);
                        }
                    }
                    self.new_list(list).map(Some)
                })())
            }
            (
                "getDefaultSensor",
                "(I)Landroid/hardware/Sensor;" | "(IZ)Landroid/hardware/Sensor;",
            ) => {
                let sensor_type = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if let Some((ty, sname, vendor)) =
                        SENSORS.into_iter().find(|(t, _, _)| *t == sensor_type)
                    {
                        self.alloc_android_obj(
                            "Landroid/hardware/Sensor;",
                            AndroidObj::Packer(PackerObj::Sensor {
                                sensor_type: ty,
                                name: sname.to_owned(),
                                vendor: vendor.to_owned(),
                            }),
                        )
                        .map(Some)
                    } else {
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            _ => None,
        }
    }

    /// `ActivityManager.getMyMemoryState(out)`: the same process in the foreground that
    /// `getRunningAppProcesses` lists.
    fn my_memory_state(&mut self, out: &EvalValue) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let id = self.object_id(out)?;
        let Some(AndroidObj::Packer(PackerObj::RunningAppProcessInfo {
            pid,
            uid,
            importance,
            ..
        })) = self.android_obj_by_id_mut(id)
        else {
            return refuse(Reason::Unmodelled, "RunningAppProcessInfo state");
        };
        (*pid, *uid, *importance) = (APP_PID, APP_UID, 100);
        Ok(None)
    }

    fn try_activity_manager_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getRunningAppProcesses", "()Ljava/util/List;") => Some((|| {
                self.charge(1)?;
                let pkg = self.effective_package_name();
                let proc_info = self.alloc_android_obj(
                    "Landroid/app/ActivityManager$RunningAppProcessInfo;",
                    AndroidObj::Packer(PackerObj::RunningAppProcessInfo {
                        process_name: pkg,
                        pid: APP_PID,
                        uid: APP_UID,
                        importance: 100,
                    }),
                )?;
                self.new_list(vec![proc_info]).map(Some)
            })()),
            ("isLowRamDevice", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            ("getRunningServices", "(I)Ljava/util/List;") => Some((|| {
                self.charge(1)?;
                self.new_list(Vec::new()).map(Some)
            })()),
            ("getMemoryInfo", "(Landroid/app/ActivityManager$MemoryInfo;)V") => {
                let out_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if out_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("ActivityManager.getMemoryInfo(null)"),
                            "getMemoryInfo(null)",
                        );
                    }
                    if let EvalValue::Ref(mid) = out_arg {
                        let device = self.policy.sandbox.device;
                        let total = device.ram_kb() * 1024;
                        let avail = device.available_ram_kb() * 1024;
                        let thresh = 256_i64 * 1024 * 1024;
                        if let Some(AndroidObj::Packer(PackerObj::MemoryInfo {
                            avail_mem,
                            total_mem,
                            threshold,
                            low_memory,
                        })) = self.android_obj_by_id_mut(mid)
                        {
                            *avail_mem = avail;
                            *total_mem = total;
                            *threshold = thresh;
                            *low_memory = false;
                        }
                    }
                    Ok(None)
                })())
            }
            _ => None,
        }
    }

    fn try_connectivity_manager_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            // The network does not change, so that no callback has anything to report.
            (
                "registerNetworkCallback"
                | "registerDefaultNetworkCallback"
                | "requestNetwork"
                | "unregisterNetworkCallback",
                _,
            ) if desc.ends_with(")V") => Some(self.charge(1).map(|()| None)),
            ("getActiveNetwork", "()Landroid/net/Network;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/net/Network;",
                        AndroidObj::Packer(PackerObj::Network),
                    )
                    .map(Some)
                }))
            }
            ("getActiveNetworkInfo", "()Landroid/net/NetworkInfo;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/net/NetworkInfo;",
                        AndroidObj::Packer(PackerObj::NetworkInfo),
                    )
                    .map(Some)
                }))
            }
            ("getNetworkInfo", "(I)Landroid/net/NetworkInfo;") => {
                let net_type = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if net_type == 1 {
                        self.alloc_android_obj(
                            "Landroid/net/NetworkInfo;",
                            AndroidObj::Packer(PackerObj::NetworkInfo),
                        )
                        .map(Some)
                    } else {
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            (
                "getNetworkCapabilities",
                "(Landroid/net/Network;)Landroid/net/NetworkCapabilities;",
            ) => {
                let net_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if net_arg.is_null() {
                        return Ok(Some(EvalValue::Null));
                    }
                    self.alloc_android_obj(
                        "Landroid/net/NetworkCapabilities;",
                        AndroidObj::Packer(PackerObj::NetworkCapabilities),
                    )
                    .map(Some)
                })())
            }
            ("getDefaultProxy", "()Landroid/net/ProxyInfo;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Null)))
            }
            _ => None,
        }
    }

    fn try_telephony_manager_call(
        &mut self,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getNetworkOperatorName" | "getSimOperatorName", "()Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_str(self.policy.sandbox.device.carrier().0)
                        .map(Some)
                }))
            }
            ("getNetworkOperator" | "getSimOperator", "()Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_str(self.policy.sandbox.device.carrier().1)
                        .map(Some)
                }))
            }
            ("getSimCountryIso" | "getNetworkCountryIso", "()Ljava/lang/String;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_str(self.policy.sandbox.device.carrier().2)
                        .map(Some)
                }))
            }
            ("getPhoneType", "()I") => Some(self.charge(1).map(|()| Some(EvalValue::I32(1)))),
            ("getSimState", "()I" | "(I)I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(5))))
            }
            ("getDeviceId" | "getImei", "()Ljava/lang/String;" | "(I)Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("358240051111110").map(Some)),
            ),
            _ => None,
        }
    }

    /// A phone without accessibility services. That never changes, so no listener is called.
    fn try_accessibility_manager_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("isEnabled" | "isTouchExplorationEnabled", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            ("getEnabledAccessibilityServiceList", "(I)Ljava/util/List;") => Some((|| {
                self.charge(1)?;
                self.new_list(Vec::new()).map(Some)
            })()),
            // The user set no longer timeout, which leaves the app's own.
            ("getRecommendedTimeoutMillis", "(II)I") => {
                let original = args.get(1)?.clone();
                Some(self.charge(1).map(|()| Some(original)))
            }
            (
                "addAccessibilityStateChangeListener" | "removeAccessibilityStateChangeListener",
                "(Landroid/view/accessibility/AccessibilityManager$AccessibilityStateChangeListener;)Z",
            )
            | (
                "addTouchExplorationStateChangeListener"
                | "removeTouchExplorationStateChangeListener",
                "(Landroid/view/accessibility/AccessibilityManager$TouchExplorationStateChangeListener;)Z",
            ) => {
                let listener = match args.get(1)? {
                    EvalValue::Ref(id) => Some(*id),
                    v if v.is_null() => None,
                    _ => return None,
                };
                let key = (name.contains("TouchExploration"), listener);
                Some(self.charge(1).map(|()| {
                    let kept = self
                        .sandbox
                        .as_mut()
                        .map(|sb| &mut sb.android.accessibility_listeners);
                    // Adding always succeeds; removing tells whether the listener was there.
                    let done = if name.starts_with("add") {
                        kept.map(|k| k.insert(key));
                        true
                    } else {
                        kept.is_some_and(|k| k.remove(&key))
                    };
                    Some(EvalValue::boolean(done))
                }))
            }
            _ => None,
        }
    }

    fn handle_settings_global_get_int(
        &mut self,
        key_arg: &EvalValue,
        default_val: Option<i32>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let key = self.read_str_opt(key_arg)?;
        let found = match key.as_deref() {
            Some("adb_enabled" | "development_settings_enabled") => Some(0),
            Some("boot_count") => Some(12),
            _ => None,
        };
        match (found, default_val) {
            (Some(v), _) | (None, Some(v)) => Ok(Some(EvalValue::I32(v))),
            (None, None) => self.throw_runtime(
                "Landroid/provider/Settings$SettingNotFoundException;",
                key.as_deref(),
                "Settings.Global.getInt not found",
            ),
        }
    }

    fn handle_settings_global_get_string(
        &mut self,
        key_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let key = self.read_str_opt(key_arg)?;
        match key.as_deref() {
            Some("adb_enabled" | "development_settings_enabled") => self.alloc_str("0").map(Some),
            Some("boot_count") => self.alloc_str("12").map(Some),
            _ => Ok(Some(EvalValue::Null)),
        }
    }

    // =========================================================================
    // TextUtils helpers
    // =========================================================================

    fn read_char_seq_opt(&mut self, v: &EvalValue) -> EvalResult<Option<String>> {
        if v.is_null() {
            return Ok(None);
        }
        let EvalValue::Ref(id) = v else {
            return refuse(Reason::Unmodelled, "expected CharSequence");
        };
        match self.heap.get(*id).cloned() {
            Some(Obj::Str(u)) => {
                self.charge(u.len() as u64)?;
                Ok(Some(String::from_utf16_lossy(&u)))
            }
            Some(Obj::Builder { text, .. }) => {
                self.charge(text.len() as u64)?;
                Ok(Some(String::from_utf16_lossy(&text)))
            }
            _ => refuse(Reason::Unmodelled, "unsupported CharSequence"),
        }
    }

    fn sandbox_elem_to_string(&mut self, v: &EvalValue) -> EvalResult<String> {
        self.sandbox_elem_to_string_depth(v, 0)
    }

    fn sandbox_elem_to_string_depth(&mut self, v: &EvalValue, depth: u8) -> EvalResult<String> {
        if v.is_null() {
            return Ok("null".to_owned());
        }
        match v {
            EvalValue::I32(n) => Ok(n.to_string()),
            EvalValue::I64(n) => Ok(n.to_string()),
            EvalValue::Class(c) => Ok(format!(
                "class {}",
                descriptor_to_binary_name(c).unwrap_or_else(|| c.to_string())
            )),
            EvalValue::Ref(id) => match self.heap.get(*id).cloned() {
                Some(Obj::Str(u)) => {
                    self.charge(u.len() as u64)?;
                    Ok(String::from_utf16_lossy(&u))
                }
                Some(Obj::Builder { text, .. }) => {
                    self.charge(text.len() as u64)?;
                    Ok(String::from_utf16_lossy(&text))
                }
                Some(Obj::Boxed(kind, bits)) => Ok(match kind {
                    BoxKind::Boolean => if bits != 0 { "true" } else { "false" }.to_owned(),
                    BoxKind::Byte => (bits as i8).to_string(),
                    BoxKind::Short => (bits as i16).to_string(),
                    BoxKind::Char => char::from_u32(bits as u16 as u32)
                        .map_or_else(String::new, |c| c.to_string()),
                    BoxKind::Int => (bits as i32).to_string(),
                    BoxKind::Long => bits.to_string(),
                    BoxKind::Float | BoxKind::Double => {
                        crate::jdk::floats::decimal_text(kind == BoxKind::Float, bits)
                    }
                }),
                Some(Obj::Scratch(_)) if depth < 16 => {
                    if let Some(res) = self.try_android_object_to_string_depth(*id, depth + 1) {
                        let units = res?;
                        return Ok(String::from_utf16_lossy(&units));
                    }
                    Ok(format!("object@{}", id.0))
                }
                _ => Ok(format!("object@{}", id.0)),
            },
            _ => refuse(Reason::Unmodelled, "TextUtils.join element"),
        }
    }

    fn sandbox_elem_hash_code_depth(&mut self, v: &EvalValue, depth: u8) -> EvalResult<i32> {
        if v.is_null() {
            return Ok(0);
        }
        match v {
            EvalValue::I32(n) => Ok(*n),
            EvalValue::I64(n) => Ok(((*n >> 32) as i32) ^ (*n as i32)),
            EvalValue::Class(c) => {
                let units: Vec<u16> = c.encode_utf16().collect();
                self.charge(units.len() as u64)?;
                Ok(java_hash(&units))
            }
            EvalValue::Ref(id) => match self.heap.get(*id).cloned() {
                Some(Obj::Str(u)) => {
                    self.charge(u.len() as u64)?;
                    Ok(java_hash(&u))
                }
                Some(Obj::Boxed(kind, bits)) => Ok(match kind {
                    BoxKind::Boolean => {
                        if bits != 0 {
                            1231
                        } else {
                            1237
                        }
                    }
                    BoxKind::Byte => i32::from(bits as i8),
                    BoxKind::Short => i32::from(bits as i16),
                    BoxKind::Char => i32::from(bits as u16),
                    BoxKind::Int | BoxKind::Float => bits as i32,
                    BoxKind::Long | BoxKind::Double => ((bits >> 32) as i32) ^ (bits as i32),
                }),
                Some(Obj::Scratch(_)) if depth < 16 => {
                    if let Some(res) = self.try_android_object_hash_code_depth(*id, depth + 1) {
                        return res;
                    }
                    Ok(id.0 as i32)
                }
                _ => Ok(id.0 as i32),
            },
            _ => Ok(0),
        }
    }

    fn join_values_with_delim(
        &mut self,
        delim_arg: &EvalValue,
        items: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        let delim = self
            .read_char_seq_opt(delim_arg)?
            .unwrap_or_else(|| "null".to_owned());
        let mut out = String::new();
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                if out.len().saturating_add(delim.len()) > MAX_TEXT_UTILS_JOIN_CHARS {
                    return refuse(Reason::Budget, "TextUtils.join output cap exceeded");
                }
                self.charge(delim.len() as u64)?;
                out.push_str(&delim);
            }
            let part = self.sandbox_elem_to_string(item)?;
            if out.len().saturating_add(part.len()) > MAX_TEXT_UTILS_JOIN_CHARS {
                return refuse(Reason::Budget, "TextUtils.join output cap exceeded");
            }
            out.push_str(&part);
        }
        self.alloc_str(&out).map(Some)
    }

    fn handle_text_utils_join_iterable(
        &mut self,
        delim_arg: &EvalValue,
        iterable_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        if iterable_arg.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("TextUtils.join(delim, null)"),
                "TextUtils.join(null)",
            );
        }
        let items = self.coll_items(iterable_arg)?;
        if items.len() > MAX_PACKER_MAP_ENTRIES {
            return refuse(Reason::Budget, "TextUtils.join item limit exceeded");
        }
        self.join_values_with_delim(delim_arg, &items)
    }

    fn handle_text_utils_join_array(
        &mut self,
        delim_arg: &EvalValue,
        arr_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let len = match self.heap.array_of(arr_arg)? {
            Some(arr) => match &arr.data {
                ArrData::L(items) => items.len(),
                _ => return refuse(Reason::Unmodelled, "TextUtils.join expected Object[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("TextUtils.join(delim, null)"),
                    "TextUtils.join(null)",
                );
            }
        };
        if len > MAX_PACKER_MAP_ENTRIES {
            return refuse(Reason::Budget, "TextUtils.join item limit exceeded");
        }
        self.charge(1u64.saturating_add(len as u64))?;
        let Some(arr) = self.heap.array_of(arr_arg)? else {
            return refuse(Reason::Unmodelled, "TextUtils.join expected Object[]");
        };
        let ArrData::L(items) = &arr.data else {
            return refuse(Reason::Unmodelled, "TextUtils.join expected Object[]");
        };
        let items = items.clone();
        self.join_values_with_delim(delim_arg, &items)
    }

    fn handle_text_utils_split(
        &mut self,
        text_arg: &EvalValue,
        expr_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let text = self.read_str_req(text_arg, "TextUtils.split(null, expr)")?;
        let expr = self.read_str_req(expr_arg, "TextUtils.split(text, null)")?;
        if text.is_empty() {
            return self
                .heap
                .array("[Ljava/lang/String;", ArrData::L(Vec::new()))
                .map(Some);
        }
        self.charge(text.len() as u64)?;
        let Some(parts) = split_simple_regex(&text, &expr, MAX_PACKER_MAP_ENTRIES) else {
            return refuse(Reason::Budget, "TextUtils.split output cap exceeded");
        };
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        self.alloc_str_array(&refs).map(Some)
    }

    // =========================================================================
    // UUID & SecureRandom deterministic PRNG helpers
    // =========================================================================

    fn handle_uuid_random(&mut self) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let (r1, r2) = if let Some(sb) = &mut self.sandbox {
            if sb.android.packer.uuid_rng_state == 0 {
                sb.android.packer.uuid_rng_state = DEFAULT_UUID_RNG_SEED;
            }
            let a = xorshift64star(&mut sb.android.packer.uuid_rng_state);
            let b = xorshift64star(&mut sb.android.packer.uuid_rng_state);
            (a, b)
        } else {
            let mut s = DEFAULT_UUID_RNG_SEED;
            (xorshift64star(&mut s), xorshift64star(&mut s))
        };
        let msb = ((r1 & !0x0000_0000_0000_F000_u64) | 0x0000_0000_0000_4000_u64) as i64;
        let lsb = ((r2 & 0x3FFF_FFFF_FFFF_FFFF_u64) | 0x8000_0000_0000_0000_u64) as i64;
        self.alloc_android_obj(
            "Ljava/util/UUID;",
            AndroidObj::Packer(PackerObj::Uuid { msb, lsb }),
        )
        .map(Some)
    }

    fn handle_uuid_from_string(&mut self, s_arg: &EvalValue) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let raw = self.read_str_req(s_arg, "UUID.fromString(null)")?;
        let Some((msb, lsb)) = parse_uuid(&raw) else {
            return self.throw_runtime(
                "Ljava/lang/IllegalArgumentException;",
                Some(&format!("Invalid UUID string: {raw}")),
                "UUID.fromString invalid",
            );
        };
        self.alloc_android_obj(
            "Ljava/util/UUID;",
            AndroidObj::Packer(PackerObj::Uuid { msb, lsb }),
        )
        .map(Some)
    }

    /// A version 3 UUID: the MD5 of the name, with the version and the variant in it.
    fn handle_uuid_from_name(&mut self, name: &EvalValue) -> EvalResult<Option<EvalValue>> {
        let digest = match self.heap.array_of(name)? {
            Some(arr) => match &arr.data {
                ArrData::B(bytes) => {
                    let name: Vec<u8> = bytes.iter().map(|b| *b as u8).collect();
                    self.charge(1 + name.len() as u64)?;
                    crate::jdk::digest::md5(&name)
                }
                _ => return refuse(Reason::Unmodelled, "UUID.nameUUIDFromBytes expected byte[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "UUID.nameUUIDFromBytes(null)",
                );
            }
        };
        let bits = u128::from_be_bytes(digest);
        let msb = ((bits >> 64) as u64 & !0xF000 | 0x3000) as i64;
        let lsb = (bits as u64 & 0x3FFF_FFFF_FFFF_FFFF | 0x8000_0000_0000_0000) as i64;
        self.alloc_android_obj(
            "Ljava/util/UUID;",
            AndroidObj::Packer(PackerObj::Uuid { msb, lsb }),
        )
        .map(Some)
    }

    fn next_secure_random_default_seed(&mut self) -> u64 {
        let counter = if let Some(sb) = &mut self.sandbox {
            sb.android.packer.next_secure_random_seed =
                sb.android.packer.next_secure_random_seed.wrapping_add(1);
            sb.android.packer.next_secure_random_seed
        } else {
            1
        };
        let mut s = DEFAULT_SECURE_RANDOM_SEED ^ counter.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        if s == 0 {
            s = DEFAULT_SECURE_RANDOM_SEED;
        }
        let _ = xorshift64star(&mut s);
        s
    }

    fn seed_from_byte_array(&mut self, seed_arg: &EvalValue) -> EvalResult<u64> {
        let len = match self.heap.array_of(seed_arg)? {
            Some(arr) => match &arr.data {
                ArrData::B(bytes) => bytes.len(),
                _ => return refuse(Reason::Unmodelled, "SecureRandom expected byte[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("SecureRandom null seed"),
                    "SecureRandom null seed",
                );
            }
        };
        self.charge(len as u64)?;
        let Some(arr) = self.heap.array_of(seed_arg)? else {
            return refuse(Reason::Unmodelled, "SecureRandom expected byte[]");
        };
        let ArrData::B(bytes) = &arr.data else {
            return refuse(Reason::Unmodelled, "SecureRandom expected byte[]");
        };
        let mut h: u64 = 0xCBF2_9CE4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b as u8);
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        if h == 0 {
            h = DEFAULT_SECURE_RANDOM_SEED;
        }
        Ok(h)
    }

    fn try_secure_random_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("nextBytes", "([B)V") => {
                let buf_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let len = match self.heap.array_of(&buf_arg)? {
                        Some(arr) => match &arr.data {
                            ArrData::B(b) => b.len(),
                            _ => {
                                return refuse(
                                    Reason::Unmodelled,
                                    "SecureRandom.nextBytes expected byte[]",
                                );
                            }
                        },
                        None => {
                            return self.throw_runtime(
                                "Ljava/lang/NullPointerException;",
                                Some("SecureRandom.nextBytes(null)"),
                                "SecureRandom.nextBytes(null)",
                            );
                        }
                    };
                    self.charge(len as u64)?;
                    let mut state = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SecureRandom { state })) => *state,
                        _ => DEFAULT_SECURE_RANDOM_SEED,
                    };
                    let arr_mut = self.heap.array_mut(&buf_arg)?;
                    let ArrData::B(dst) = &mut arr_mut.data else {
                        return refuse(
                            Reason::Unmodelled,
                            "SecureRandom.nextBytes expected byte[]",
                        );
                    };
                    for chunk in dst.chunks_mut(8) {
                        let word = xorshift64star(&mut state).to_le_bytes();
                        for (slot, &b) in chunk.iter_mut().zip(word.iter()) {
                            *slot = b as i8;
                        }
                    }
                    if let Some(AndroidObj::Packer(PackerObj::SecureRandom { state: slot })) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = state;
                    }
                    Ok(None)
                })())
            }
            ("nextInt", "()I") => Some((|| {
                self.charge(1)?;
                let v = self.secure_random_next_u64(recv_id);
                Ok(Some(EvalValue::I32((v >> 32) as i32)))
            })()),
            ("nextInt", "(I)I") => {
                let bound = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if bound <= 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("bound must be positive"),
                            "SecureRandom.nextInt non-positive bound",
                        );
                    }
                    let v = self.secure_random_next_u64(recv_id);
                    Ok(Some(EvalValue::I32(((v >> 1) % (bound as u64)) as i32)))
                })())
            }
            ("nextLong", "()J") => Some((|| {
                self.charge(1)?;
                let v = self.secure_random_next_u64(recv_id);
                Ok(Some(EvalValue::I64(v as i64)))
            })()),
            ("nextBoolean", "()Z") => Some((|| {
                self.charge(1)?;
                let v = self.secure_random_next_u64(recv_id);
                Ok(Some(EvalValue::boolean((v & 1) != 0)))
            })()),
            ("setSeed", "([B)V") => {
                let seed_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let mixed = self.seed_from_byte_array(&seed_arg)?;
                    if let Some(AndroidObj::Packer(PackerObj::SecureRandom { state })) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        let next = *state ^ mixed;
                        *state = if next == 0 {
                            DEFAULT_SECURE_RANDOM_SEED
                        } else {
                            next
                        };
                    }
                    Ok(None)
                })())
            }
            ("setSeed", "(J)V") => {
                let seed = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::Packer(PackerObj::SecureRandom { state })) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        let next = *state ^ (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                        *state = if next == 0 {
                            DEFAULT_SECURE_RANDOM_SEED
                        } else {
                            next
                        };
                    }
                    Ok(None)
                })())
            }
            ("generateSeed", "(I)[B") => {
                let n = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if n < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/NegativeArraySizeException;",
                            Some("negative seed length"),
                            "SecureRandom.generateSeed",
                        );
                    }
                    let count = n as usize;
                    if count > MAX_SECURE_RANDOM_SEED_BYTES {
                        return refuse(Reason::Budget, "SecureRandom.generateSeed cap exceeded");
                    }
                    self.charge(count as u64)?;
                    let mut state = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::Packer(PackerObj::SecureRandom { state })) => *state,
                        _ => DEFAULT_SECURE_RANDOM_SEED,
                    };
                    let mut out = Vec::with_capacity(count);
                    while out.len() < count {
                        let word = xorshift64star(&mut state).to_le_bytes();
                        for b in word {
                            if out.len() < count {
                                out.push(b as i8);
                            }
                        }
                    }
                    if let Some(AndroidObj::Packer(PackerObj::SecureRandom { state: slot })) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = state;
                    }
                    self.heap.array("[B", ArrData::B(out)).map(Some)
                })())
            }
            _ => None,
        }
    }

    fn secure_random_next_u64(&mut self, recv_id: ObjId) -> u64 {
        if let Some(AndroidObj::Packer(PackerObj::SecureRandom { state })) =
            self.android_obj_by_id_mut(recv_id)
        {
            xorshift64star(state)
        } else {
            let mut s = DEFAULT_SECURE_RANDOM_SEED;
            xorshift64star(&mut s)
        }
    }
    /// `toString()` support for Wave 16 `PackerObj` instances (including `Pair`).
    pub(crate) fn packer_object_to_string_depth(
        &mut self,
        pobj: &PackerObj,
        depth: u8,
    ) -> Option<EvalResult<String>> {
        match pobj {
            PackerObj::Uuid { msb, lsb } => Some(Ok(format_uuid(*msb, *lsb))),
            PackerObj::ComponentName { pkg, cls } => {
                Some(Ok(format!("ComponentInfo{{{pkg}/{cls}}}")))
            }
            PackerObj::Sensor { name, vendor, .. } => Some(Ok(format!(
                "{{Sensor name=\"{name}\", vendor=\"{vendor}\"}}"
            ))),
            PackerObj::NetworkInfo => {
                Some(Ok("[type: WIFI[], state: CONNECTED/CONNECTED]".to_owned()))
            }
            PackerObj::DisplayMetrics => {
                let (width, height, dpi) = self.policy.sandbox.device.screen();
                let density = f64::from(dpi) / 160.0;
                Some(Ok(format!(
                    "DisplayMetrics{{density={density:?}, width={width}, height={height}, \
                     scaledDensity={density:?}, xdpi={dpi}.0, ydpi={dpi}.0}}"
                )))
            }
            PackerObj::Binder { service } => Some(Ok(format!(
                "android.os.BinderProxy({})",
                service.as_deref().unwrap_or("unknown")
            ))),
            PackerObj::Pair { first, second } => Some((|| {
                let f = self.sandbox_elem_to_string_depth(first, depth.saturating_add(1))?;
                let s = self.sandbox_elem_to_string_depth(second, depth.saturating_add(1))?;
                Ok(format!("Pair{{{f} {s}}}"))
            })()),
            _ => None,
        }
    }

    /// `hashCode()` support for Wave 16 `PackerObj` instances (including `Pair`).
    pub(crate) fn packer_object_hash_code_depth(
        &mut self,
        pobj: &PackerObj,
        depth: u8,
    ) -> Option<EvalResult<i32>> {
        match pobj {
            PackerObj::Uuid { msb, lsb } => {
                let hilo = msb ^ lsb;
                Some(Ok(((hilo >> 32) as i32) ^ (hilo as i32)))
            }
            PackerObj::ComponentName { pkg, cls } => {
                let pu: Vec<u16> = pkg.encode_utf16().collect();
                let cu: Vec<u16> = cls.encode_utf16().collect();
                Some(Ok(java_hash(&pu).wrapping_add(java_hash(&cu))))
            }
            PackerObj::PmFlags(v) => Some(Ok(((*v >> 32) as i32) ^ (*v as i32))),
            PackerObj::Pair { first, second } => Some((|| {
                let h1 = self.sandbox_elem_hash_code_depth(first, depth.saturating_add(1))?;
                let h2 = self.sandbox_elem_hash_code_depth(second, depth.saturating_add(1))?;
                Ok(h1 ^ h2)
            })()),
            _ => None,
        }
    }
}

// =============================================================================
// Pure-Rust deterministic helpers
// =============================================================================

fn xorshift64star(state: &mut u64) -> u64 {
    let mut x = *state;
    if x == 0 {
        x = DEFAULT_SECURE_RANDOM_SEED;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

fn format_uuid(msb: i64, lsb: i64) -> String {
    let m = msb as u64;
    let l = lsb as u64;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (m >> 32) as u32,
        ((m >> 16) & 0xFFFF) as u16,
        (m & 0xFFFF) as u16,
        ((l >> 48) & 0xFFFF) as u16,
        l & 0x0000_FFFF_FFFF_FFFF,
    )
}

fn parse_uuid(raw: &str) -> Option<(i64, i64)> {
    let mut parts = raw.split('-');
    let p0 = u64::from_str_radix(parts.next()?, 16).ok()?;
    let p1 = u64::from_str_radix(parts.next()?, 16).ok()?;
    let p2 = u64::from_str_radix(parts.next()?, 16).ok()?;
    let p3 = u64::from_str_radix(parts.next()?, 16).ok()?;
    let p4 = u64::from_str_radix(parts.next()?, 16).ok()?;
    if parts.next().is_some() {
        return None;
    }
    if p0 > 0xFFFF_FFFF || p1 > 0xFFFF || p2 > 0xFFFF || p3 > 0xFFFF || p4 > 0x0000_FFFF_FFFF_FFFF {
        return None;
    }
    let msb = ((p0 << 32) | (p1 << 16) | p2) as i64;
    let lsb = ((p3 << 48) | p4) as i64;
    Some((msb, lsb))
}

/// Converts a primitive value `(kind, bits)` to target primitive descriptor `ty` following
/// JLS §5.1.2 widening primitive conversion rules; returns `None` when not permitted.
#[allow(
    clippy::cast_precision_loss,
    reason = "JLS §5.1.2 widening to float/double rounds to nearest, as Rust's casts do"
)]
fn widen_packer_prim(kind: BoxKind, bits: i64, ty: &str) -> Option<EvalValue> {
    let from = kind.prim();
    if from == ty {
        return Some(match kind {
            BoxKind::Boolean => EvalValue::boolean(bits != 0),
            BoxKind::Byte => EvalValue::I32(i32::from(bits as i8)),
            BoxKind::Short => EvalValue::I32(i32::from(bits as i16)),
            BoxKind::Char => EvalValue::I32(i32::from(bits as u16)),
            BoxKind::Int => EvalValue::I32(bits as i32),
            BoxKind::Float => EvalValue::I32(bits as u32 as i32),
            BoxKind::Long | BoxKind::Double => EvalValue::I64(bits),
        });
    }
    let int_like = matches!(
        kind,
        BoxKind::Byte | BoxKind::Short | BoxKind::Char | BoxKind::Int
    );
    let widens = match from {
        "B" => matches!(ty, "S" | "I" | "J" | "F" | "D"),
        "S" | "C" => matches!(ty, "I" | "J" | "F" | "D"),
        "I" => matches!(ty, "J" | "F" | "D"),
        "J" => matches!(ty, "F" | "D"),
        "F" => ty == "D",
        _ => false,
    };
    if !widens {
        return None;
    }
    let normalized_bits = match kind {
        BoxKind::Byte => i64::from(bits as i8),
        BoxKind::Short => i64::from(bits as i16),
        BoxKind::Char => i64::from(bits as u16),
        BoxKind::Int => i64::from(bits as i32),
        _ => bits,
    };
    Some(match ty {
        "S" | "I" => EvalValue::I32(normalized_bits as i32),
        "J" => EvalValue::I64(normalized_bits),
        "F" if int_like => EvalValue::I32((normalized_bits as i32 as f32).to_bits() as i32),
        "F" => EvalValue::I32((normalized_bits as f32).to_bits() as i32),
        "D" if int_like => EvalValue::I64(f64::from(normalized_bits as i32).to_bits() as i64),
        "D" if kind == BoxKind::Long => EvalValue::I64((normalized_bits as f64).to_bits() as i64),
        "D" => EvalValue::I64(f64::from(f32::from_bits(bits as u32)).to_bits() as i64),
        _ => return None,
    })
}

/// Pure-Rust splitter supporting common `TextUtils.split(String, String)` regex patterns
/// (literal delimiters, escaped regex metacharacters like `\.` / `\|`, and `\s+`),
/// aborting before allocating past `max_parts`.
fn split_simple_regex(text: &str, expr: &str, max_parts: usize) -> Option<Vec<String>> {
    if expr == r"\s+" {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut in_ws = false;
        for ch in text.chars() {
            if ch.is_ascii_whitespace() {
                if !in_ws {
                    if out.len() >= max_parts {
                        return None;
                    }
                    out.push(std::mem::take(&mut cur));
                    in_ws = true;
                }
            } else {
                in_ws = false;
                cur.push(ch);
            }
        }
        if out.len() >= max_parts {
            return None;
        }
        out.push(cur);
        return Some(out);
    }
    // Unescape `\.`, `\|`, `\\`, `\+`, `\*`, `\?`, `\[`, `\]`, `\(`, `\)`, `\{`, `\}`, `\^`, `\$`.
    let mut literal = String::with_capacity(expr.len());
    let mut chars = expr.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                literal.push(next);
            } else {
                literal.push('\\');
            }
        } else {
            literal.push(c);
        }
    }
    if literal.is_empty() {
        let char_count = text.chars().count();
        if char_count >= max_parts {
            return None;
        }
        let mut out = Vec::with_capacity(char_count + 1);
        out.push(String::new());
        for c in text.chars() {
            out.push(c.to_string());
        }
        return Some(out);
    }
    let mut out = Vec::new();
    for part in text.split(&literal) {
        if out.len() >= max_parts {
            return None;
        }
        out.push(part.to_owned());
    }
    Some(out)
}
