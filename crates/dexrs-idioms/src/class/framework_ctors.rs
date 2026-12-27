//! The framework constructors that keep `this` to themselves (`docs/DECOMPILE.md` §8,
//! constructor-prologue row): a curated data table, since the framework class set is built
//! from a stub `android.jar` whose constructor bodies say nothing.
//!
//! A listed constructor counts, in the conditions of the constructor-prologue pass, as a
//! program constructor that uses `this` only to store its own class's fields and to call the
//! next constructor of the chain: neither it nor anything it runs (field initialisers and
//! the superclass constructors up to `java.lang.Object`) hands `this` to other code, calls
//! a method on it, or reads a field of the program class; and no class of that chain
//! declares `finalize()`. A program class whose stores precede such a constructor then
//! keeps the object unreachable from any other code until the call returns, so its stores
//! into its own fields may follow the call whatever the class overrides (condition (iii) of
//! the row, which the chain now meets up to `java.lang.Object`).
//!
//! An entry is admitted only after its source, in the platform the embedded class set
//! describes, was read along its whole chain: the Android SDK sources of API level 37.0
//! (`source-37.0_r02.zip`, `Pkg.Revision=2`, the package `sources;android-37.0` of the SDK
//! repository), which hold AOSP's `android.*` and the libcore (OpenJDK-based) `java.*`
//! Android ships. Each entry cites the file and the chain it was checked along. Anything not
//! certain stays out: `RuntimeException(String)` and every `Throwable` constructor
//! (`fillInStackTrace()` is overridable and called on `this`), `AsyncTask()` (its callables
//! capture `this`), `View` and its subclasses such as `LinearLayout(Context)` (calls on
//! `this`), `Thread()` (registers `this`), `Handler()` (`getClass()` on `this`), `Writer()`
//! and `Reader()` (store `this` into a field). `Binder()` asks the object for its class,
//! which no class overrides, and registers it for the release of its native part, which
//! holds it only weakly and runs no code of the program: no code reaches the object
//! through either, so it is listed.
//!
//! The table is data: [`ThisKeepingCtors::builtin`] holds [`FRAMEWORK_CTORS`], and a plugin
//! crate extends it with its own entries ([`ThisKeepingCtors::extend`]) and hands it to the
//! plan ([`crate::Plan::with_this_keeping_ctors`]); the pass reads only the table.

use std::collections::BTreeSet;

/// One framework constructor that keeps `this` to itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThisKeepingCtor {
    /// The class's descriptor, `Ljava/util/AbstractSet;`.
    pub class: &'static str,
    /// The constructor's prototype descriptor, `()V`.
    pub proto: &'static str,
    /// Whether the constructor is also pure in the sense of condition (i) of the
    /// constructor-prologue row: along its whole chain it only stores its parameters or
    /// constants into fields of its own class (field initialisers included) and calls the
    /// next constructor with parameters or constants, without branching, so it ends a pure
    /// chain as `java.lang.Object()` does.
    pub pure: bool,
    /// Where its source was read, and the chain it was checked along.
    pub source: &'static str,
}

/// The sources every entry of [`FRAMEWORK_CTORS`] was read in.
const SDK: &str = "Android SDK sources 37.0 r2 (source-37.0_r02.zip)";

/// The built-in table: framework constructors whose source in the Android SDK sources of
/// API level 37.0 was read along the whole chain and found to use `this` only to store
/// fields of their own class and to call the next constructor, with no `finalize()` on the
/// chain. Ordered by class descriptor, then prototype.
pub const FRAMEWORK_CTORS: &[ThisKeepingCtor] = &[
    // An empty default constructor; no instance fields; superclass Object.
    ThisKeepingCtor {
        class: "Landroid/accessibilityservice/AccessibilityService$GestureResultCallback;",
        proto: "()V",
        pure: true,
        source: "android/accessibilityservice/AccessibilityService.java GestureResultCallback (default constructor, no fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/animation/AnimatorListenerAdapter;",
        proto: "()V",
        pure: true,
        source: "android/animation/AnimatorListenerAdapter.java (default constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/content/BroadcastReceiver;",
        proto: "()V",
        pure: true,
        source: "android/content/BroadcastReceiver.java (empty constructor, fields without initialisers) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/database/ContentObserver;",
        proto: "(Landroid/os/Handler;)V",
        pure: false,
        source: "android/database/ContentObserver.java (mLock = new Object(); mHandler = handler; mExecutor = null) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/database/DataSetObserver;",
        proto: "()V",
        pure: true,
        source: "android/database/DataSetObserver.java (default constructor, no fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/graphics/drawable/Drawable$ConstantState;",
        proto: "()V",
        pure: true,
        source: "android/graphics/drawable/Drawable.java ConstantState (default constructor, no fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/hardware/camera2/CameraCaptureSession$CaptureCallback;",
        proto: "()V",
        pure: true,
        source: "android/hardware/camera2/CameraCaptureSession.java CaptureCallback (default constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/hardware/camera2/CameraCaptureSession$StateCallback;",
        proto: "()V",
        pure: true,
        source: "android/hardware/camera2/CameraCaptureSession.java StateCallback (default constructor, no fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/hardware/camera2/CameraDevice$StateCallback;",
        proto: "()V",
        pure: true,
        source: "android/hardware/camera2/CameraDevice.java StateCallback (default constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/hardware/camera2/CameraManager$AvailabilityCallback;",
        proto: "()V",
        pure: true,
        source: "android/hardware/camera2/CameraManager.java AvailabilityCallback (default constructor, mDeviceId and mDevicePolicy without initialisers) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/media/MediaDataSource;",
        proto: "()V",
        pure: true,
        source: "android/media/MediaDataSource.java (default constructor, no fields) -> Object()",
    },
    // NetworkCallback() is `this(FLAG_NONE)`; NetworkCallback(int) checks the flags (and
    // throws a new IllegalArgumentException), stores mFlags and mConstructorWasCalled.
    ThisKeepingCtor {
        class: "Landroid/net/ConnectivityManager$NetworkCallback;",
        proto: "()V",
        pure: false,
        source: "android/net/ConnectivityManager.java NetworkCallback() -> this(FLAG_NONE) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/net/ConnectivityManager$NetworkCallback;",
        proto: "(I)V",
        pure: false,
        source: "android/net/ConnectivityManager.java NetworkCallback(int) (flag check, stores mFlags, mConstructorWasCalled) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/os/Binder;",
        proto: "()V",
        pure: false,
        source: "android/os/Binder.java Binder() -> this(null) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/os/Binder;",
        proto: "(Ljava/lang/String;)V",
        pure: false,
        source: "android/os/Binder.java (mObject; registerNativeAllocation(this, ..) keeps a phantom reference; getClass() to warn; mDescriptor = descriptor) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/os/ResultReceiver;",
        proto: "(Landroid/os/Handler;)V",
        pure: true,
        source: "android/os/ResultReceiver.java (mLocal = true; mHandler = handler) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/text/style/CharacterStyle;",
        proto: "()V",
        pure: true,
        source: "android/text/style/CharacterStyle.java (default constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/text/style/MetricAffectingSpan;",
        proto: "()V",
        pure: true,
        source: "android/text/style/MetricAffectingSpan.java (default constructor, no instance fields) -> CharacterStyle()",
    },
    ThisKeepingCtor {
        class: "Landroid/view/GestureDetector$SimpleOnGestureListener;",
        proto: "()V",
        pure: true,
        source: "android/view/GestureDetector.java SimpleOnGestureListener (default constructor, no fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/view/View$AccessibilityDelegate;",
        proto: "()V",
        pure: true,
        source: "android/view/View.java AccessibilityDelegate (default constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/view/ViewOutlineProvider;",
        proto: "()V",
        pure: true,
        source: "android/view/ViewOutlineProvider.java (default constructor, static fields only) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/view/inputmethod/InputConnectionWrapper;",
        proto: "(Landroid/view/inputmethod/InputConnection;Z)V",
        pure: true,
        source: "android/view/inputmethod/InputConnectionWrapper.java (mMutable = mutable; mTarget = target) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/webkit/WebChromeClient;",
        proto: "()V",
        pure: true,
        source: "android/webkit/WebChromeClient.java (default constructor, no fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Landroid/webkit/WebViewClient;",
        proto: "()V",
        pure: true,
        source: "android/webkit/WebViewClient.java (default constructor, no fields) -> Object()",
    },
    // Every public constructor delegates to the private one, which stores its fields and
    // calls the static LayoutInflater.from(context) (not passing `this`); field initialisers
    // mLock = new Object(), mFieldId = 0, mNotifyOnChange = true; superclass BaseAdapter().
    ThisKeepingCtor {
        class: "Landroid/widget/ArrayAdapter;",
        proto: "(Landroid/content/Context;I)V",
        pure: false,
        source: "android/widget/ArrayAdapter.java -> this(context, resource, 0, new ArrayList<>()) -> private constructor -> BaseAdapter()",
    },
    ThisKeepingCtor {
        class: "Landroid/widget/ArrayAdapter;",
        proto: "(Landroid/content/Context;II)V",
        pure: false,
        source: "android/widget/ArrayAdapter.java -> this(context, resource, id, new ArrayList<>()) -> private constructor -> BaseAdapter()",
    },
    ThisKeepingCtor {
        class: "Landroid/widget/ArrayAdapter;",
        proto: "(Landroid/content/Context;IILjava/util/List;)V",
        pure: false,
        source: "android/widget/ArrayAdapter.java -> this(context, resource, id, objects, false) -> private constructor -> BaseAdapter()",
    },
    ThisKeepingCtor {
        class: "Landroid/widget/ArrayAdapter;",
        proto: "(Landroid/content/Context;II[Ljava/lang/Object;)V",
        pure: false,
        source: "android/widget/ArrayAdapter.java -> this(context, resource, id, Arrays.asList(objects)) -> private constructor -> BaseAdapter()",
    },
    ThisKeepingCtor {
        class: "Landroid/widget/ArrayAdapter;",
        proto: "(Landroid/content/Context;ILjava/util/List;)V",
        pure: false,
        source: "android/widget/ArrayAdapter.java -> this(context, resource, 0, objects) -> private constructor -> BaseAdapter()",
    },
    ThisKeepingCtor {
        class: "Landroid/widget/ArrayAdapter;",
        proto: "(Landroid/content/Context;I[Ljava/lang/Object;)V",
        pure: false,
        source: "android/widget/ArrayAdapter.java -> this(context, resource, 0, Arrays.asList(objects)) -> private constructor -> BaseAdapter()",
    },
    // `mDataSetObservable = new DataSetObservable()` only; DataSetObservable() runs
    // Observable(): `mObservers = new ArrayList<T>()`.
    ThisKeepingCtor {
        class: "Landroid/widget/BaseAdapter;",
        proto: "()V",
        pure: false,
        source: "android/widget/BaseAdapter.java (mDataSetObservable = new DataSetObservable(), whose Observable() only creates its list) -> Object()",
    },
    // Its field initialisers only create collections (`QUIET_CREATIONS`), or an object
    // holding them.
    ThisKeepingCtor {
        class: "Landroidx/lifecycle/ViewModel;",
        proto: "()V",
        pure: true,
        source: "androidx.lifecycle ViewModel, the DEX code of an app that holds it: new HashMap(), new LinkedHashSet() -> Object()",
    },
    ThisKeepingCtor {
        class: "Ljava/io/FilterInputStream;",
        proto: "(Ljava/io/InputStream;)V",
        pure: true,
        source: "java/io/FilterInputStream.java (this.in = in) -> InputStream()",
    },
    ThisKeepingCtor {
        class: "Ljava/io/FilterOutputStream;",
        proto: "(Ljava/io/OutputStream;)V",
        pure: false,
        source: "java/io/FilterOutputStream.java (closeLock = new Object(); this.out = out) -> OutputStream()",
    },
    ThisKeepingCtor {
        class: "Ljava/io/InputStream;",
        proto: "()V",
        pure: true,
        source: "java/io/InputStream.java (empty constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Ljava/io/OutputStream;",
        proto: "()V",
        pure: true,
        source: "java/io/OutputStream.java (empty constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Ljava/lang/Number;",
        proto: "()V",
        pure: true,
        source: "java/lang/Number.java (super() only, no instance fields) -> Object()",
    },
    // threadLocalHashCode = nextHashCode(): a private static method reading a static
    // AtomicInteger, `this` passed nowhere.
    ThisKeepingCtor {
        class: "Ljava/lang/ThreadLocal;",
        proto: "()V",
        pure: false,
        source: "java/lang/ThreadLocal.java (threadLocalHashCode = nextHashCode(), static) -> Object()",
    },
    ThisKeepingCtor {
        class: "Ljava/util/AbstractCollection;",
        proto: "()V",
        pure: true,
        source: "java/util/AbstractCollection.java (empty constructor, no instance fields) -> Object()",
    },
    ThisKeepingCtor {
        class: "Ljava/util/AbstractList;",
        proto: "()V",
        pure: true,
        source: "java/util/AbstractList.java (modCount = 0) -> AbstractCollection()",
    },
    ThisKeepingCtor {
        class: "Ljava/util/AbstractMap;",
        proto: "()V",
        pure: true,
        source: "java/util/AbstractMap.java (empty constructor, keySet and values without initialisers) -> Object()",
    },
    ThisKeepingCtor {
        class: "Ljava/util/AbstractQueue;",
        proto: "()V",
        pure: true,
        source: "java/util/AbstractQueue.java (empty constructor) -> AbstractCollection()",
    },
    ThisKeepingCtor {
        class: "Ljava/util/AbstractSequentialList;",
        proto: "()V",
        pure: true,
        source: "java/util/AbstractSequentialList.java (empty constructor) -> AbstractList()",
    },
    ThisKeepingCtor {
        class: "Ljava/util/AbstractSet;",
        proto: "()V",
        pure: true,
        source: "java/util/AbstractSet.java (empty constructor, no instance fields) -> AbstractCollection()",
    },
    ThisKeepingCtor {
        class: "Ljava/util/TimerTask;",
        proto: "()V",
        pure: false,
        source: "java/util/TimerTask.java (lock = new Object(); state = VIRGIN; period = 0) -> Object()",
    },
    // The runtime libraries below count when the program extends their classes without
    // holding them (one DEX of an app); a class the program defines is read like any other.
    ThisKeepingCtor {
        class: "Lkotlin/coroutines/jvm/internal/ContinuationImpl;",
        proto: "(Lkotlin/coroutines/Continuation;)V",
        pure: false,
        source: "kotlin-stdlib, the DEX code of an app that holds it: asks the continuation for its context -> ContinuationImpl(Continuation, CoroutineContext)",
    },
    ThisKeepingCtor {
        class: "Lkotlin/coroutines/jvm/internal/ContinuationImpl;",
        proto: "(Lkotlin/coroutines/Continuation;Lkotlin/coroutines/CoroutineContext;)V",
        pure: false,
        source: "kotlin-stdlib, the DEX code of an app that holds it: stores _context -> BaseContinuationImpl(Continuation), which stores completion -> Object()",
    },
    ThisKeepingCtor {
        class: "Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;",
        proto: "(ILkotlin/coroutines/Continuation;)V",
        pure: false,
        source: "kotlin-stdlib, the DEX code of an app that holds it: stores arity -> RestrictedContinuationImpl(Continuation), which checks the context -> BaseContinuationImpl(Continuation) -> Object()",
    },
    ThisKeepingCtor {
        class: "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
        proto: "(ILkotlin/coroutines/Continuation;)V",
        pure: false,
        source: "kotlin-stdlib, the DEX code of an app that holds it: stores arity -> ContinuationImpl(Continuation)",
    },
    ThisKeepingCtor {
        class: "Lkotlin/jvm/internal/Lambda;",
        proto: "(I)V",
        pure: true,
        source: "kotlin-stdlib, the DEX code of an app that holds it: stores arity -> Object()",
    },
];

/// The table the constructor-prologue pass reads: the framework constructors, by class
/// descriptor and prototype descriptor, that count as keeping `this` to themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThisKeepingCtors {
    entries: BTreeSet<(Box<str>, Box<str>)>,
    /// The entries that are also pure ([`ThisKeepingCtor::pure`]).
    pure: BTreeSet<(Box<str>, Box<str>)>,
}

impl Default for ThisKeepingCtors {
    fn default() -> Self {
        Self::builtin()
    }
}

/// `android.os.Binder.attachInterface(IInterface, String)`, by name and prototype
/// descriptor: it only stores its arguments into fields of the binder it is called on, so
/// the constructor of an AIDL stub that attaches the object to itself keeps `this` to
/// itself, unless a class of the program overrides the method.
pub const ATTACH_INTERFACE: (&str, &str) = (
    "attachInterface",
    "(Landroid/os/IInterface;Ljava/lang/String;)V",
);

/// Framework constructors without parameters that only fill the object they create with
/// constants and with objects only it holds: creating one has no effect any code can see
/// until something keeps the object. Read in the same sources as [`FRAMEWORK_CTORS`], along
/// the whole chain (`HashMap() -> AbstractMap() -> Object()`), with no `finalize()` on it.
/// Class descriptors, sorted.
pub const QUIET_CREATIONS: &[&str] = &[
    "Ljava/lang/Object;",
    "Ljava/util/ArrayDeque;",
    "Ljava/util/ArrayList;",
    "Ljava/util/HashMap;",
    "Ljava/util/HashSet;",
    "Ljava/util/LinkedHashMap;",
    "Ljava/util/LinkedHashSet;",
    "Ljava/util/LinkedList;",
    "Ljava/util/TreeMap;",
    "Ljava/util/TreeSet;",
    "Ljava/util/concurrent/ConcurrentHashMap;",
    "Ljava/util/concurrent/ConcurrentLinkedDeque;",
    "Ljava/util/concurrent/ConcurrentLinkedQueue;",
    "Ljava/util/concurrent/CopyOnWriteArrayList;",
    "Ljava/util/concurrent/CopyOnWriteArraySet;",
    "Ljava/util/concurrent/atomic/AtomicBoolean;",
    "Ljava/util/concurrent/atomic/AtomicInteger;",
    "Ljava/util/concurrent/atomic/AtomicLong;",
    "Ljava/util/concurrent/atomic/AtomicReference;",
    "Ljava/util/concurrent/locks/ReentrantLock;",
];

impl ThisKeepingCtors {
    /// A table without entries: every framework constructor is unknown.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            entries: BTreeSet::new(),
            pure: BTreeSet::new(),
        }
    }

    /// The built-in table, [`FRAMEWORK_CTORS`].
    #[must_use]
    pub fn builtin() -> Self {
        let mut t = Self::empty();
        t.extend(FRAMEWORK_CTORS);
        t
    }

    /// Adds `more` (an entry already present stays once).
    pub fn extend(&mut self, more: &[ThisKeepingCtor]) {
        for e in more {
            self.insert(e.class, e.proto);
            if e.pure {
                self.pure.insert((e.class.into(), e.proto.into()));
            }
        }
    }

    /// Adds the constructor of class descriptor `class` with prototype descriptor `proto`.
    pub fn insert(&mut self, class: &str, proto: &str) {
        self.entries.insert((class.into(), proto.into()));
    }

    /// Whether the constructor of class descriptor `class` with prototype descriptor
    /// `proto` is listed.
    #[must_use]
    pub fn contains(&self, class: &str, proto: &str) -> bool {
        self.entries.contains(&(Box::from(class), Box::from(proto)))
    }

    /// Whether the constructor of class descriptor `class` with prototype descriptor
    /// `proto` is listed as pure ([`ThisKeepingCtor::pure`]).
    #[must_use]
    pub fn is_pure(&self, class: &str, proto: &str) -> bool {
        self.pure.contains(&(Box::from(class), Box::from(proto)))
    }

    /// The listed constructors, as (class descriptor, prototype descriptor), in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(c, p)| (&**c, &**p))
    }

    /// How many constructors are listed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no constructor is listed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Where the sources of the built-in entries were read (for reports).
#[must_use]
pub const fn builtin_source() -> &'static str {
    SDK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builtin_table_is_sorted_unique_and_well_formed() {
        assert!(QUIET_CREATIONS.is_sorted_by(|a, b| a < b));
        let keys: Vec<(&str, &str)> = FRAMEWORK_CTORS.iter().map(|e| (e.class, e.proto)).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            keys, sorted,
            "ordered by class, then prototype, without repeats"
        );
        for e in FRAMEWORK_CTORS {
            assert!(e.class.starts_with('L') && e.class.ends_with(';'), "{e:?}");
            assert!(e.proto.starts_with('(') && e.proto.ends_with(")V"), "{e:?}");
            assert!(!e.source.is_empty(), "{e:?}");
        }
        let t = ThisKeepingCtors::builtin();
        assert_eq!(t.len(), FRAMEWORK_CTORS.len());
        assert!(t.contains("Landroid/animation/AnimatorListenerAdapter;", "()V"));
        assert!(t.is_pure("Landroid/animation/AnimatorListenerAdapter;", "()V"));
        assert!(!t.is_pure("Ljava/util/TimerTask;", "()V"));
        assert!(!t.contains("Ljava/lang/RuntimeException;", "(Ljava/lang/String;)V"));
        assert!(!t.contains("Ljava/lang/Thread;", "()V"));
        assert!(!t.contains("Landroid/os/AsyncTask;", "()V"));
        assert!(!t.contains(
            "Landroid/widget/LinearLayout;",
            "(Landroid/content/Context;)V"
        ));
    }

    #[test]
    fn a_plugin_extends_the_table() {
        const MORE: &[ThisKeepingCtor] = &[ThisKeepingCtor {
            class: "Lcom/example/Base;",
            proto: "()V",
            pure: false,
            source: "read by the plugin",
        }];
        let mut t = ThisKeepingCtors::empty();
        assert!(t.is_empty());
        t.extend(MORE);
        t.extend(MORE);
        assert_eq!(
            t.iter().collect::<Vec<_>>(),
            [("Lcom/example/Base;", "()V")]
        );
        assert_eq!(ThisKeepingCtors::default(), ThisKeepingCtors::builtin());
        assert!(builtin_source().contains("37.0"));
    }
}
