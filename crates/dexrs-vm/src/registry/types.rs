//! The hierarchy of the framework classes whose members are not (or not yet) registry entries:
//! the models in `android_sandbox` and `android_packer_sdk`, and the interfaces and abstract
//! classes above every modelled class. One row gives a class its `new-instance` permission, its
//! place in `instance-of`/`check-cast`, and what `Class.getSuperclass()` answers.

use super::ClassDef;

const OBJECT: &str = "Ljava/lang/Object;";
const PARCELABLE: &str = "Landroid/os/Parcelable;";
const CLONEABLE: &str = "Ljava/lang/Cloneable;";
const COMPARABLE: &str = "Ljava/lang/Comparable;";
const SERIALIZABLE: &str = "Ljava/io/Serializable;";
const CLOSEABLE: &str = "Ljava/io/Closeable;";
const TYPE: &str = "Ljava/lang/reflect/Type;";

const fn row(
    desc: &'static str,
    superclass: Option<&'static str>,
    interfaces: &'static [&'static str],
    constructible: bool,
) -> ClassDef {
    ClassDef {
        desc,
        superclass,
        interfaces,
        constructible,
        static_fields: &[],
        instance_fields: &[],
        ctors: &[],
        static_methods: &[],
        instance_methods: &[],
    }
}

/// A class code may instantiate.
const fn new(
    desc: &'static str,
    superclass: &'static str,
    interfaces: &'static [&'static str],
) -> ClassDef {
    row(desc, Some(superclass), interfaces, true)
}

/// A class code only receives.
const fn class(
    desc: &'static str,
    superclass: &'static str,
    interfaces: &'static [&'static str],
) -> ClassDef {
    row(desc, Some(superclass), interfaces, false)
}

/// An interface and its superinterfaces.
const fn iface(desc: &'static str, interfaces: &'static [&'static str]) -> ClassDef {
    row(desc, None, interfaces, false)
}

pub static TYPES: &[ClassDef] = &[
    // android.database
    iface("Landroid/database/Cursor;", &[CLOSEABLE]),
    iface(
        "Landroid/database/CrossProcessCursor;",
        &["Landroid/database/Cursor;"],
    ),
    class(
        "Landroid/database/AbstractCursor;",
        OBJECT,
        &["Landroid/database/CrossProcessCursor;"],
    ),
    class(
        "Landroid/database/AbstractWindowedCursor;",
        "Landroid/database/AbstractCursor;",
        &[],
    ),
    class(
        "Landroid/database/sqlite/SQLiteClosable;",
        OBJECT,
        &[CLOSEABLE],
    ),
    // java.lang, java.io, java.nio
    iface(CLOSEABLE, &["Ljava/lang/AutoCloseable;"]),
    iface("Ljava/io/Flushable;", &[]),
    iface("Ljava/lang/Runnable;", &[]),
    iface("Ljava/lang/reflect/InvocationHandler;", &[]),
    iface("Ljava/lang/reflect/AnnotatedElement;", &[]),
    iface(
        "Ljava/lang/reflect/GenericDeclaration;",
        &["Ljava/lang/reflect/AnnotatedElement;"],
    ),
    iface(TYPE, &[]),
    iface("Ljava/lang/reflect/ParameterizedType;", &[TYPE]),
    iface("Ljava/lang/reflect/GenericArrayType;", &[TYPE]),
    iface("Ljava/lang/reflect/WildcardType;", &[TYPE]),
    iface(
        "Ljava/lang/reflect/TypeVariable;",
        &[TYPE, "Ljava/lang/reflect/AnnotatedElement;"],
    ),
    class(
        "Llibcore/reflect/ParameterizedTypeImpl;",
        OBJECT,
        &["Ljava/lang/reflect/ParameterizedType;"],
    ),
    class(
        "Llibcore/reflect/GenericArrayTypeImpl;",
        OBJECT,
        &["Ljava/lang/reflect/GenericArrayType;"],
    ),
    class(
        "Llibcore/reflect/WildcardTypeImpl;",
        OBJECT,
        &["Ljava/lang/reflect/WildcardType;"],
    ),
    class(
        "Llibcore/reflect/TypeVariableImpl;",
        OBJECT,
        &["Ljava/lang/reflect/TypeVariable;"],
    ),
    class(
        "Ljava/lang/Class;",
        OBJECT,
        &[SERIALIZABLE, "Ljava/lang/reflect/GenericDeclaration;", TYPE],
    ),
    class(
        "Lcom/android/icu/charset/CharsetICU;",
        "Ljava/nio/charset/Charset;",
        &[],
    ),
    class(
        "Ljava/nio/charset/CharsetICU;",
        "Ljava/nio/charset/Charset;",
        &[],
    ),
    class("Ljava/lang/ClassLoader;", OBJECT, &[]),
    class("Ljava/lang/Runtime;", OBJECT, &[]),
    class("Ljava/lang/Process;", OBJECT, &[]),
    new("Ljava/lang/ProcessBuilder;", OBJECT, &[]),
    class(
        "Ljava/lang/reflect/AccessibleObject;",
        OBJECT,
        &["Ljava/lang/reflect/AnnotatedElement;"],
    ),
    class(
        "Ljava/lang/reflect/Executable;",
        "Ljava/lang/reflect/AccessibleObject;",
        &["Ljava/lang/reflect/Member;"],
    ),
    class(
        "Ljava/lang/reflect/Method;",
        "Ljava/lang/reflect/Executable;",
        &[],
    ),
    class(
        "Ljava/lang/reflect/Constructor;",
        "Ljava/lang/reflect/Executable;",
        &[],
    ),
    class(
        "Ljava/lang/reflect/Field;",
        "Ljava/lang/reflect/AccessibleObject;",
        &["Ljava/lang/reflect/Member;"],
    ),
    class("Ljava/lang/ref/Reference;", OBJECT, &[]),
    class("Ljava/lang/ref/ReferenceQueue;", OBJECT, &[]),
    new(
        "Ljava/lang/ref/WeakReference;",
        "Ljava/lang/ref/Reference;",
        &[],
    ),
    new(
        "Ljava/lang/ref/SoftReference;",
        "Ljava/lang/ref/Reference;",
        &[],
    ),
    new("Ljava/io/FileDescriptor;", OBJECT, &[]),
    new("Ljava/io/FileInputStream;", "Ljava/io/InputStream;", &[]),
    new("Ljava/io/FileOutputStream;", "Ljava/io/OutputStream;", &[]),
    iface(
        "Ljava/nio/file/Path;",
        &[
            COMPARABLE,
            "Ljava/lang/Iterable;",
            "Ljava/nio/file/Watchable;",
        ],
    ),
    class("Ljava/nio/charset/CharsetDecoder;", OBJECT, &[]),
    new("Ljava/util/zip/ZipFile;", OBJECT, &[CLOSEABLE]),
    // java.net
    new("Ljava/net/URL;", OBJECT, &[SERIALIZABLE]),
    new("Ljava/net/Socket;", OBJECT, &[CLOSEABLE]),
    class("Ljava/net/SocketAddress;", OBJECT, &[SERIALIZABLE]),
    new(
        "Ljava/net/InetSocketAddress;",
        "Ljava/net/SocketAddress;",
        &[],
    ),
    class("Ljava/net/InetAddress;", OBJECT, &[SERIALIZABLE]),
    class("Ljava/net/URLConnection;", OBJECT, &[]),
    class(
        "Ljava/net/HttpURLConnection;",
        "Ljava/net/URLConnection;",
        &[],
    ),
    class(
        "Ljavax/net/ssl/HttpsURLConnection;",
        "Ljava/net/HttpURLConnection;",
        &[],
    ),
    iface("Ljavax/net/ssl/TrustManager;", &[]),
    iface(
        "Ljavax/net/ssl/X509TrustManager;",
        &["Ljavax/net/ssl/TrustManager;"],
    ),
    class(
        "Ljavax/net/ssl/X509ExtendedTrustManager;",
        OBJECT,
        &["Ljavax/net/ssl/X509TrustManager;"],
    ),
    // java.util
    iface("Ljava/util/concurrent/Callable;", &[]),
    iface("Ljava/util/concurrent/Future;", &[]),
    iface("Ljava/util/concurrent/Executor;", &[]),
    iface(
        "Ljava/util/concurrent/ExecutorService;",
        &["Ljava/util/concurrent/Executor;"],
    ),
    iface(
        "Ljava/util/concurrent/ScheduledExecutorService;",
        &["Ljava/util/concurrent/ExecutorService;"],
    ),
    iface(
        "Ljava/util/concurrent/BlockingQueue;",
        &["Ljava/util/Queue;"],
    ),
    iface("Ljava/util/Iterator;", &[]),
    iface("Ljava/util/Enumeration;", &[]),
    iface("Ljava/util/Set;", &["Ljava/util/Collection;"]),
    iface("Ljava/util/SortedSet;", &["Ljava/util/Set;"]),
    iface("Ljava/util/NavigableSet;", &["Ljava/util/SortedSet;"]),
    iface("Ljava/util/Queue;", &["Ljava/util/Collection;"]),
    iface("Ljava/util/Deque;", &["Ljava/util/Queue;"]),
    iface("Ljava/util/Map$Entry;", &[]),
    iface("Ljava/util/ListIterator;", &["Ljava/util/Iterator;"]),
    class("Ljava/util/Dictionary;", OBJECT, &[]),
    iface("Ljava/util/SortedMap;", &["Ljava/util/Map;"]),
    iface("Ljava/util/NavigableMap;", &["Ljava/util/SortedMap;"]),
    iface("Ljava/util/concurrent/ConcurrentMap;", &["Ljava/util/Map;"]),
    class(
        "Ljava/util/AbstractSequentialList;",
        "Ljava/util/AbstractList;",
        &[],
    ),
    new("Ljava/util/UUID;", OBJECT, &[SERIALIZABLE, COMPARABLE]),
    new(
        "Ljava/security/SecureRandom;",
        "Ljava/util/Random;",
        &[SERIALIZABLE],
    ),
    // org.json
    new("Lorg/json/JSONObject;", OBJECT, &[]),
    new("Lorg/json/JSONArray;", OBJECT, &[]),
    // dalvik.system
    class("Ldalvik/system/VMRuntime;", OBJECT, &[]),
    new("Ldalvik/system/DexFile;", OBJECT, &[]),
    new("Ldalvik/system/DexFile$OptimizationInfo;", OBJECT, &[]),
    class("Ldalvik/system/DexPathList$Element;", OBJECT, &[]),
    class(
        "Ldalvik/system/DexPathList$NativeLibraryElement;",
        OBJECT,
        &[],
    ),
    new(
        "Ldalvik/system/BaseDexClassLoader;",
        "Ljava/lang/ClassLoader;",
        &[],
    ),
    new(
        "Ldalvik/system/PathClassLoader;",
        "Ldalvik/system/BaseDexClassLoader;",
        &[],
    ),
    new(
        "Ldalvik/system/DexClassLoader;",
        "Ldalvik/system/BaseDexClassLoader;",
        &[],
    ),
    new(
        "Ldalvik/system/InMemoryDexClassLoader;",
        "Ldalvik/system/BaseDexClassLoader;",
        &[],
    ),
    // android.app
    class("Landroid/app/ActivityThread;", OBJECT, &[]),
    class("Landroid/app/ActivityThread$AppBindData;", OBJECT, &[]),
    class("Landroid/app/AppGlobals;", OBJECT, &[]),
    class("Landroid/app/LoadedApk;", OBJECT, &[]),
    class("Landroid/app/Instrumentation;", OBJECT, &[]),
    class(
        "Landroid/app/ContextImpl;",
        "Landroid/content/Context;",
        &[],
    ),
    class(
        "Landroid/app/Application;",
        "Landroid/content/ContextWrapper;",
        &[],
    ),
    class(
        "Landroid/app/Activity;",
        "Landroid/content/ContextWrapper;",
        &[],
    ),
    class(
        "Landroid/app/Service;",
        "Landroid/content/ContextWrapper;",
        &[],
    ),
    class(
        "Landroid/accessibilityservice/AccessibilityService;",
        "Landroid/app/Service;",
        &[],
    ),
    class("Landroid/app/job/JobService;", "Landroid/app/Service;", &[]),
    class("Landroid/net/VpnService;", "Landroid/app/Service;", &[]),
    class("Landroid/app/ActivityManager;", OBJECT, &[]),
    new(
        "Landroid/app/ActivityManager$MemoryInfo;",
        OBJECT,
        &[PARCELABLE],
    ),
    new(
        "Landroid/app/ActivityManager$RunningAppProcessInfo;",
        OBJECT,
        &[PARCELABLE],
    ),
    class(
        "Landroid/app/ApplicationPackageManager;",
        "Landroid/content/pm/PackageManager;",
        &[],
    ),
    // android.content
    class("Landroid/content/Context;", OBJECT, &[]),
    class(
        "Landroid/content/ContextWrapper;",
        "Landroid/content/Context;",
        &[],
    ),
    class("Landroid/content/ContentResolver;", OBJECT, &[]),
    new(
        "Landroid/content/ComponentName;",
        OBJECT,
        &[PARCELABLE, CLONEABLE, COMPARABLE],
    ),
    new("Landroid/content/Intent;", OBJECT, &[PARCELABLE, CLONEABLE]),
    iface("Landroid/content/SharedPreferences;", &[]),
    iface("Landroid/content/SharedPreferences$Editor;", &[]),
    class("Landroid/content/pm/PackageManager;", OBJECT, &[]),
    class(
        "Landroid/content/pm/PackageManager$PackageInfoFlags;",
        OBJECT,
        &[],
    ),
    class(
        "Landroid/content/pm/PackageManager$ApplicationInfoFlags;",
        OBJECT,
        &[],
    ),
    class("Landroid/content/pm/PackageInfo;", OBJECT, &[PARCELABLE]),
    class("Landroid/content/pm/PackageItemInfo;", OBJECT, &[]),
    class(
        "Landroid/content/pm/ApplicationInfo;",
        "Landroid/content/pm/PackageItemInfo;",
        &[PARCELABLE],
    ),
    class("Landroid/content/pm/SigningInfo;", OBJECT, &[PARCELABLE]),
    new("Landroid/content/pm/Signature;", OBJECT, &[PARCELABLE]),
    iface(
        "Landroid/content/pm/IPackageManager;",
        &["Landroid/os/IInterface;"],
    ),
    class(
        "Landroid/content/pm/IPackageManager$Stub;",
        "Landroid/os/Binder;",
        &["Landroid/content/pm/IPackageManager;"],
    ),
    // android.os
    class("Landroid/os/Build;", OBJECT, &[]),
    class("Landroid/os/Build$VERSION;", OBJECT, &[]),
    class("Landroid/os/Debug;", OBJECT, &[]),
    class("Landroid/os/SystemProperties;", OBJECT, &[]),
    class("Landroid/os/SystemClock;", OBJECT, &[]),
    class("Landroid/os/Environment;", OBJECT, &[]),
    class("Landroid/os/BaseBundle;", OBJECT, &[]),
    new(
        "Landroid/os/Bundle;",
        "Landroid/os/BaseBundle;",
        &[PARCELABLE, CLONEABLE],
    ),
    iface("Landroid/os/IInterface;", &[]),
    iface("Landroid/os/IBinder;", &[]),
    iface("Landroid/os/IMessenger;", &["Landroid/os/IInterface;"]),
    class(
        "Landroid/os/BinderProxy;",
        OBJECT,
        &["Landroid/os/IBinder;"],
    ),
    class("Landroid/os/ServiceManager;", OBJECT, &[]),
    class("Landroid/os/ServiceManagerNative;", OBJECT, &[]),
    iface("Landroid/os/IServiceManager;", &["Landroid/os/IInterface;"]),
    class("Lcom/android/internal/os/BinderInternal;", OBJECT, &[]),
    // android.util, android.net and the services
    new("Landroid/util/SparseArray;", OBJECT, &[CLONEABLE]),
    new("Landroid/util/SparseIntArray;", OBJECT, &[CLONEABLE]),
    new("Landroid/util/SparseBooleanArray;", OBJECT, &[CLONEABLE]),
    new("Landroid/util/DisplayMetrics;", OBJECT, &[]),
    new("Landroid/util/Pair;", OBJECT, &[]),
    class("Landroid/net/ConnectivityManager;", OBJECT, &[]),
    class("Landroid/net/Network;", OBJECT, &[PARCELABLE]),
    class("Landroid/net/NetworkInfo;", OBJECT, &[PARCELABLE]),
    class("Landroid/net/NetworkCapabilities;", OBJECT, &[PARCELABLE]),
    class("Landroid/net/ProxyInfo;", OBJECT, &[]),
    class("Landroid/hardware/Sensor;", OBJECT, &[]),
    class("Landroid/hardware/SensorManager;", OBJECT, &[]),
    class(
        "Landroid/hardware/SystemSensorManager;",
        "Landroid/hardware/SensorManager;",
        &[],
    ),
    class("Landroid/telephony/TelephonyManager;", OBJECT, &[]),
    class("Landroid/provider/Settings;", OBJECT, &[]),
    class("Landroid/provider/Settings$NameValueTable;", OBJECT, &[]),
    class("Landroid/text/TextUtils;", OBJECT, &[]),
    class(
        "Landroid/view/accessibility/AccessibilityManager;",
        OBJECT,
        &[],
    ),
];

/// The constructors of the `new` classes above and of `RandomAccessFile`. Their models are in
/// `android_sandbox` and `android_packer_sdk`, but for that of `FileDescriptor`, which has none
/// and is refused when it runs.
pub static LEGACY_CTORS: &[(&str, &[&str])] = &[
    (
        "Ljava/lang/ProcessBuilder;",
        &["([Ljava/lang/String;)V", "(Ljava/util/List;)V"],
    ),
    ("Ljava/lang/ref/WeakReference;", REFERENCE_CTORS),
    ("Ljava/lang/ref/SoftReference;", REFERENCE_CTORS),
    ("Ljava/io/FileDescriptor;", &["()V"]),
    (
        "Ljava/io/FileInputStream;",
        &[
            "(Ljava/lang/String;)V",
            "(Ljava/io/File;)V",
            "(Ljava/io/FileDescriptor;)V",
        ],
    ),
    (
        "Ljava/io/FileOutputStream;",
        &[
            "(Ljava/lang/String;)V",
            "(Ljava/io/File;)V",
            "(Ljava/lang/String;Z)V",
            "(Ljava/io/File;Z)V",
        ],
    ),
    (
        "Ljava/io/RandomAccessFile;",
        &[
            "(Ljava/io/File;Ljava/lang/String;)V",
            "(Ljava/lang/String;Ljava/lang/String;)V",
        ],
    ),
    (
        "Ljava/util/zip/ZipFile;",
        &[
            "(Ljava/lang/String;)V",
            "(Ljava/io/File;)V",
            "(Ljava/io/File;I)V",
        ],
    ),
    (
        "Ljava/net/URL;",
        &[
            "(Ljava/lang/String;)V",
            "(Ljava/net/URL;Ljava/lang/String;)V",
        ],
    ),
    (
        "Ljava/net/Socket;",
        &[
            "()V",
            "(Ljava/lang/String;I)V",
            "(Ljava/net/InetAddress;I)V",
        ],
    ),
    (
        "Ljava/net/InetSocketAddress;",
        &[
            "(Ljava/lang/String;I)V",
            "(Ljava/net/InetAddress;I)V",
            "(I)V",
        ],
    ),
    ("Ljava/util/UUID;", &["(JJ)V"]),
    ("Ljava/security/SecureRandom;", &["()V", "([B)V"]),
    ("Lorg/json/JSONObject;", &["()V", "(Ljava/lang/String;)V"]),
    ("Lorg/json/JSONArray;", &["()V", "(Ljava/lang/String;)V"]),
    (
        "Ldalvik/system/DexFile;",
        &[
            "(Ljava/lang/String;)V",
            "(Ljava/io/File;)V",
            "([Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;[Ldalvik/system/DexPathList$Element;)V",
        ],
    ),
    (
        "Ldalvik/system/DexFile$OptimizationInfo;",
        &["(Ljava/lang/String;Ljava/lang/String;)V"],
    ),
    (
        "Ldalvik/system/BaseDexClassLoader;",
        &["(Ljava/lang/String;Ljava/io/File;Ljava/lang/String;Ljava/lang/ClassLoader;)V"],
    ),
    (
        "Ldalvik/system/PathClassLoader;",
        &[
            "(Ljava/lang/String;Ljava/lang/ClassLoader;)V",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V",
        ],
    ),
    (
        "Ldalvik/system/DexClassLoader;",
        &["(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V"],
    ),
    (
        "Ldalvik/system/InMemoryDexClassLoader;",
        &[
            "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
            "([Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
            "([Ljava/nio/ByteBuffer;Ljava/lang/String;Ljava/lang/ClassLoader;)V",
        ],
    ),
    ("Landroid/app/ActivityManager$MemoryInfo;", &["()V"]),
    (
        "Landroid/app/ActivityManager$RunningAppProcessInfo;",
        &["()V"],
    ),
    (
        "Landroid/content/ComponentName;",
        &[
            "(Ljava/lang/String;Ljava/lang/String;)V",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            "(Landroid/content/Context;Ljava/lang/Class;)V",
        ],
    ),
    (
        "Landroid/content/Intent;",
        &[
            "()V",
            "(Ljava/lang/String;)V",
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            "(Landroid/content/Context;Ljava/lang/Class;)V",
            "(Ljava/lang/String;Landroid/net/Uri;Landroid/content/Context;Ljava/lang/Class;)V",
            "(Landroid/content/Intent;)V",
        ],
    ),
    (
        "Landroid/content/pm/Signature;",
        &["([B)V", "(Ljava/lang/String;)V"],
    ),
    (
        "Landroid/os/Bundle;",
        &["()V", "(I)V", "(Landroid/os/Bundle;)V"],
    ),
    ("Landroid/util/SparseArray;", SPARSE_CTORS),
    ("Landroid/util/SparseIntArray;", SPARSE_CTORS),
    ("Landroid/util/SparseBooleanArray;", SPARSE_CTORS),
    ("Landroid/util/DisplayMetrics;", &["()V"]),
    (
        "Landroid/util/Pair;",
        &["(Ljava/lang/Object;Ljava/lang/Object;)V"],
    ),
];

const REFERENCE_CTORS: &[&str] = &[
    "(Ljava/lang/Object;)V",
    "(Ljava/lang/Object;Ljava/lang/ref/ReferenceQueue;)V",
];
const SPARSE_CTORS: &[&str] = &["()V", "(I)V"];
