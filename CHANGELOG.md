# Changelog

All notable changes to `dexrs` are documented in this file. Release versioning and schema compatibility follow [`docs/VERSIONING.md`](docs/VERSIONING.md).

## [Unreleased]

## [0.12.0] - 2026-12-30

### Added

- **Bridge API 5 (`Arsylk/runidbg` tag `bridge-v5`) unified object and memory bridge:**
  - `host_owns_state()` authority so `dexrs-vm` answers static field reads/writes, `AllocObject` (skipping built-in promotion), and hierarchy queries (`GetSuperclass`, `IsAssignableFrom`, `IsInstanceOf`) including array descriptors.
  - Bridged primitive array identity (`JniRef.array` behind `JniBridgeHost::supports_bridged_memory()`) with dirty tracking (`Heap::array_mut` / `ObjectTable::dirty_arrays`), 8 KiB all-primitive binary spill, frame-scoped spill cleanup, and 3-way merge fallback inside forked children.
  - Shared direct-buffer regions (`JniRef.regionRef`, `RegionTable` / `RegionRegistry` at `BRIDGE_REGION_BASE`, 128 MiB / 256 regions) with exact byte-range dirty tracking, Android `DIRECT_OFFSET = 4` fidelity, eager Rust-side 4 KiB-page 64-bit hash diffing (`regionScanMs` in `emu.diag.report()`), private mode-`0600` `transfer.slab` (`FileExt::read_exact_at`/`write_all_at`, zero `unsafe` in `dex-rs`), half-duplex slab cursor invariant, `NewDirectByteBuffer` identity and `munmap` detach handling, `fork()` COW rollback isolation, and `dex.reloadStage2()` region/epoch reset.
- **`FileChannel.map(READ_WRITE | PRIVATE)` and `MappedByteBuffer`:** `SandboxVfs::write_at` (without truncation), `MapMode.PRIVATE` COW snapshots, `MapMode.READ_WRITE` (`RegionBacking::MappedFile` with lazy `jni_exported` bridge gating), `MappedByteBuffer.{force, force(II), load, isLoaded}`, and writable `MAP_SHARED` flush/reload coherence across bridge boundaries.
- Deterministic framework member resolution, exact constructors (`LEGACY_CTORS`), and Android box identity (`valueOf` caching) in sandbox sessions.
- SecNeo (Bangcle): `dexrs unpack --runidbg` recovers the hidden DEX files with the runidbg that belongs to this version. Methods it moved into native code (`JniLib.cL`) stay there.
- `java.util.regex.Pattern` and `Matcher`, and the regex members of `String`, run in dexrs itself with ICU's rules. What it cannot decide as Android would goes to the JVM helper or is refused.
- `AtomicReferenceArray`, `AtomicIntegerArray`, `AtomicLongArray`, `EnumMap`, `WeakHashMap`, `CopyOnWriteArrayList`, `CopyOnWriteArraySet`, `ConcurrentLinkedQueue`, `ConcurrentLinkedDeque`, `ArrayBlockingQueue`, `LinkedBlockingDeque`, `SynchronousQueue`, `ReentrantReadWriteLock`, `ClassValue`, `Collections.newSetFromMap`, `Executors.defaultThreadFactory`, `Long.getLong`, `Integer.getInteger`, `Boolean.getBoolean`, `Charset.defaultCharset`, `Locale.setDefault`; an app's own subclasses of `AbstractCollection` and `AbstractList`.
- `FileObserver`, `NetworkRequest`, `NetworkCallback`, `IntentFilter`, `ResultReceiver`, `NotificationChannel`, `Configuration`, `LocaleList`, `StrictMode`, `Trace`, default `SharedPreferences`, `SharedPreferences.getAll`, dimension resources, `AppOpsManager.permissionToOp`, `WebView.setDataDirectorySuffix`.
- `PackageManager.getServiceInfo`, `getActivityInfo`, `getReceiverInfo` and `getProviderInfo` answer from the manifest, with the component's `<meta-data>`. Firebase finds its parts this way. `Bundle.keySet`.
- `Resources.getSystem` with the device's configuration and screen. Its other members are refused, as they would need the framework's own resources.
- `new Configuration()` and its copy constructor. `Locale.setDefault` no longer changes the locale of a `Configuration`.
- `Context.createConfigurationContext`, with resources that have the locale of the given `Configuration`. Strings still come from the APK's default configuration. An app's `ContextWrapper` keeps the base its constructor gets, and has the resources of its base.
- `UserManager`, of a phone with one user who has unlocked it, `LocaleManager`, `Class.isAssignableFrom`.
- Default methods of an app's interfaces run.
- `java.lang.reflect.Proxy`: `newProxyInstance`, `getProxyClass`, `isProxyClass` and `getInvocationHandler`. Calls on a proxy, `equals`, `hashCode` and `toString` included, go to its `InvocationHandler`. `UndeclaredThrowableException.getUndeclaredThrowable`.
- `Uri.Builder`, `Uri.buildUpon`, `withAppendedPath`, `fromParts`, `encode(String, String)`, `getPathSegments` and the encoded getters of `Uri`. `Uri` now parses and decodes as Android does: opaque URIs have no path, `getHost` keeps the brackets of an IPv6 address, `getQueryParameter` reads `+` as a space.
- `URLEncoder.encode` and `URLDecoder.decode`, with Android's safe characters and its errors for bad escapes. The stream readers and writers and `Scanner` also accept `UTF8` as a charset name.
- `AccountManager` and `Account`: a store that starts empty and keeps the accounts, passwords, user data and tokens an app adds. No account authenticator runs, so `getAuthToken` without a stored token is refused, and so is an `AccountManagerCallback`.
- `Resources.getString(int, Object...)` and `Context.getString(int, Object...)`, with the locale of the resources' configuration.
- `String.format`: `%f` in the sandbox, and `%d` for more languages with ASCII digits. Without a `Locale` argument it follows `Locale.setDefault`. A bad format string or a missing argument throws an exception the app can catch.
- `KeyguardManager`, of an unlocked phone without a PIN, pattern or password. `newKeyguardLock` and `requestDismissKeyguard` are missing.
- `AccessibilityManager`: adding and removing state and touch exploration listeners, which are never called as accessibility stays off, and `getRecommendedTimeoutMillis`.
- `LockSupport`: `park`, `parkNanos`, `parkUntil` and `unpark`, on the thread scheduler.
- `java.util.logging`: `Logger`, `Level`, `LogRecord` and `Handler`, with Android's default level `INFO`.
- `InflaterOutputStream`.
- `PackageInfo.splitNames`, `null` for an app without splits.
- `Class.cast`.
- `Os.setenv` and `Os.unsetenv`. `Os.getenv`, `Os.environ` and `System.getenv` see the change; native code does not.
- `Message`, and the members of `Handler` that obtain, send, find, remove and dispatch messages, with `Handler.Callback`.
- `ContentProvider.getContext`, `requireContext` and `attachInfo`.
- `Messenger`, without `send`, and `ThreadPoolExecutor.setKeepAliveTime`.
- `Date` and `SimpleDateFormat` for formatting, with month and weekday names in US English. Parsing and `Date.toString` are refused.
- `DexFile` opened from memory by native code, through its hidden `ByteBuffer[]` constructor. The DEX files are captured. `DexFile.loadClassBinaryName`.
- `ThreadLocalRandom`, with a fixed seed so that a run repeats.
- `RoundingMode` with `values`, `valueOf` and the members of `Enum`. The JVM helper still computes `BigDecimal`.
- `Locale.forLanguageTag` with a numeric region (`en-150`).
- `Binder` for an app's own binders, without `transact`.
- `Currency.getInstance(String)`. `getSymbol` knows USD, EUR, GBP and PLN in `en_US` and `pl_PL` and refuses the rest.
- `Collator.getInstance` with `getStrength`, `setStrength`, `compare` and `equals`. It orders spaces, ASCII letters and digits in nine languages and refuses other text.
- `ApplicationInfo.icon`, from the manifest, 0 without one.
- The deprecated constructors of the boxes, such as `new Double("2.5")` and `new Integer(7)`.
- `AtomicMarkableReference`.
- The `java.lang.Math` functions `pow`, `exp`, `log`, `hypot`, `sin` and the other transcendentals in `dexrs eval` and `dexrs unpack`, with the value of `StrictMath`. A device may give a result that differs in the last bit. The deobfuscator still refuses to fold them.
- `Object.clone()` of an app's own object: a shallow copy if its class is `Cloneable`, `CloneNotSupportedException` otherwise.
- `PowerManager.newWakeLock` with a `WakeLock` that counts and times out, `NotificationManager.setNotificationDelegate` and `getNotificationDelegate`, `ActivityManager.getMyMemoryState`.
- `Date.toInstant` and an `Instant` that gives its seconds, nanoseconds and milliseconds, its ISO text, and its ISO date in UTC through `atOffset`.
- `java.time.Clock` with the sandbox's time and the device's time zone: `systemUTC`, `systemDefaultZone`, `system`, `fixed` and `tickMillis`, `tickSeconds` and `tickMinutes`. `ZoneId.systemDefault` and `ZoneId.of` for the zones `TimeZone` knows, without their rules, and `Instant.now()`. The rest of `java.time` is refused.
- `getAnnotation`, `getAnnotations`, their `getDeclared` forms and `isAnnotationPresent` of `Class`, `Field`, `Method` and `Constructor`, from the annotations in the DEX file, with `@Inherited`. The annotation objects give their elements, the defaults included, and have `annotationType`, `equals`, `hashCode` and `toString`. Annotations of framework classes and members are refused.
- `Class.isRecord`.
- `Class.getSuperclass` of an app's classes and of every framework class dexrs knows.
- `isSynthetic` of `Field`, `Method` and `Constructor`.
- Generic types: `Field.getGenericType`, `getGenericSuperclass` and `getGenericInterfaces` of `Class`, `getGenericReturnType` and `getGenericParameterTypes` of methods and constructors, and `getTypeParameters`, with `ParameterizedType`, `GenericArrayType`, `WildcardType` and `TypeVariable` objects as Android has them. `getGenericSuperclass` gave `null` and `getTypeParameters` an empty array for every class.
- `Class.getTypeName` and `Class.getDeclaringClass`.
- `SocketFactory.getDefault`, `SSLSocketFactory.getDefault`, `SSLContext`, `TrustManagerFactory` with the platform's trust manager, `X509TrustManagerExtensions` and `ProxySelector.getDefault`, as objects that HTTP clients such as OkHttp can be made with. dexrs implements no TLS: opening a socket, checking a certificate and selecting a proxy are refused.
- `Float.toString` and `Double.toString`, `String.valueOf`, `StringBuilder.append` and `insert` of a `float` or `double`, and `Arrays.toString` of their arrays, in `dexrs eval` and `dexrs unpack`. They give the shortest digits; a device may print other last digits for some values. The deobfuscator still refuses to fold them.
- `java.util.Timer` and `TimerTask`, on the thread scheduler and its clock.
- An app's own `AccessibilityService`, and `Context` members of an app's own `VpnService` and `JobService`.
- `IdentityHashMap`, without `containsValue`, `equals` and `hashCode`, and an app's own subclasses of `AbstractSet`.
- `sun.misc.Unsafe`, through `theUnsafe` or `getUnsafe()`: `allocateInstance`, which Gson uses for classes without a constructor it can call, field and array offsets, and `int`, `long`, `boolean` and object access. The rest is missing, `compareAndSwap*` included.
- `java.util.ServiceLoader`: `load`, `loadInstalled`, `iterator`, `forEach` and `reload`, with the providers the APK lists in `META-INF/services`. `stream` and `findFirst` are missing.
- `java.util.stream.Stream` from `Arrays.stream` of an object array and from the framework's collections: `filter`, `map`, `limit`, `skip`, `anyMatch`, `allMatch`, `noneMatch`, `forEach`, `count`, `findFirst`, `toArray`, and `collect` with `Collectors.toList` or `toSet`. It is lazy and stops early, as Java's is. `Optional`. The primitive streams are missing.
- `android.util.JsonWriter`.
- `Bundle.clone`, `StatFs` of `/data` and shared storage, with the numbers native code gets from runidbg, and `PackageManager.checkPermission`.
- `getClass()` of a `Charset`: `CharsetICU`, in the package it has on the device's Android version.
- `Context.checkSelfPermission` and `checkCallingOrSelfPermission`: granted for the app's own permissions and those Android grants at install, if the manifest asks for them, and denied otherwise. Refused without a manifest.
- `SQLiteOpenHelper` with its callbacks and versions, and `SQLiteDatabase` with transactions. There is no SQL engine: statements that change data are accepted and not run, and reading a query's cursor is refused.
- `String.valueOf(Object)` and `StringBuilder.append(Object)` of a `Class`, and of a `BigDecimal` or `BigInteger` of the JVM helper.
- `Collections.EMPTY_LIST`, `EMPTY_SET` and `EMPTY_MAP`, which `emptyList()` and its siblings now return.
- `Context.getNoBackupFilesDir`, `createDeviceProtectedStorageContext`, `isDeviceProtectedStorage`, `getAttributionTag`, `getAttributionSource` and `PackageManager.hasSystemFeature`.

### Fixes

- **Wrong results since 0.11.0:** `HashSet`, `HashMap` and other framework code that calls an app's own `hashCode`, `equals` or `toString` stopped at that call and returned its result as their own. `contains` gave the hash code instead of true or false, and `add` stored nothing.
- The search for DEX files in native memory is much faster with the new runidbg, may take 30 s instead of 10, and says so when it fails. It dropped the files silently.
- `equals` of `ArrayList`, `HashSet` and the other framework lists and sets compares with an app's own list or set. It was always false.
- `equals` of `HashMap` and the other framework maps, and of their entries, compares with an app's own map or entry. It was always false, also for a `Collections.unmodifiableMap` with the same contents.
- `clone()` of an app's subclass of `HashMap`, `ArrayList` and other collections keeps the subclass and its fields. It gave the framework class.
- `Collections.unmodifiableList`, `unmodifiableSet` and `unmodifiableCollection` of an app's own collection work. The wrapper asked itself until the depth limit.
- Any `Locale` of a language and a country can be an argument for the JVM helper, except Hebrew, Indonesian and Yiddish. A call the helper does not know is now refused by its name, not as `Locale for session`.
- `ApplicationInfo.metaData` has the `<meta-data>` of the app. It was always empty.
- `ActivityThread.mInitialApplication` is null while `attachBaseContext` runs, as on a device, and is set before `onCreate`. Packer code that reads it (DexProtector) registered the app's native methods again, and the app's two lifecycle methods now complete.
- `getSystemService(Class)` no longer gives `null` for a service dexrs does not know. The app went on without it or crashed; now the method it calls on the service is refused by name.
- `Bundle.get` gives numbers and booleans as objects, and `getString` gives `null` for a value of another type.
- `AtomicReference.compareAndSet(null, x)` could fail when it should succeed, and code that retries looped until the fuel was used up.
- `isEmpty` and `containsAll` that an app's own collection inherits ask its `size` and `contains`, as in Java. They ran its iterator, which recursed without end when the iterator called `isEmpty`. Such a list equals itself.
- `clone()` of an array through `Object`, which `values()` of an enum uses, works.
- `dexrs unpack` reports the first phase that failed. It said `void` when only a later phase was fine.
- `Class.getAnnotations` and `getDeclaredAnnotations` no longer leave out annotations silently. They gave an empty array for every class; a framework class is now refused.
- `getConstructor` and `getDeclaredConstructor` throw `NoSuchMethodException` for a constructor an app's class, an interface or an array does not have, and `Class.newInstance` throws `InstantiationException`. They were refused, or gave a constructor that does not exist.
- `getConstructors` and `getDeclaredConstructors` of an app's class list its constructors. They gave an empty array.
- `Class.getInterfaces` gives the interfaces a class declares, for an app's class in order. It gave an empty array for every class.
- `Class.getPackage` gives the package, with its name. It gave `null` for every class, so Room and AndroidX Lifecycle looked for their generated classes under wrong names.
- `ZERO`, `ONE` and `TEN` of `BigDecimal` and `BigInteger` are numbers when the JVM helper runs. They were unknown values, and a call on one was refused.
- `TextUtils.join` writes a `Float` or `Double` as Java does, `1.0` and not `1`.
- `Class.getEnclosingClass` gives the class a nested class is in. It gave `null` for every class.
- The hash of a `Class` inside `Objects.hash`, `Arrays.hashCode` and similar is the one `Class.hashCode` gives. It was refused.
- `Class.getModifiers` of an array class or a primitive has the bits ART gives it.
- `getMethod`, `getField` and their `getDeclared` forms throw `NoSuchMethodException` or `NoSuchFieldException` for a member an app's class does not have. They were refused.
- A missing member of a modelled class is in `missing_env`. The refusal only said "object for session".
- `getApplicationContext()` of an `Activity` or `Service` gives the app, not the component itself.
- `getClass()` of a `Class` works. R8 uses it as a null check.
- `getClass()` of an object the JVM helper holds, such as a `BigDecimal` or `Cipher`, works. It is refused if the helper knows only an interface or abstract class of the object.
- `==` of two boxes has Android's answer in `dexrs eval` and `dexrs unpack`: `Integer.valueOf` gives one object for each value from -128 to 127, and `new Integer` a new one. It was refused, which stopped Kotlin coroutines. The other box classes follow their own ranges.
- `getMethod` of a framework class gives the method with the most specific return type, as Java does: `ReentrantReadWriteLock.readLock` returns a `ReadLock`, not a `Lock`.
- A constructor dexrs does not model of a framework class it does is refused by name, in direct calls, reflection and JNI. With the JVM helper, reflection gave a `Constructor` for any parameter types, and `new` allocated abstract classes.
- An array of direct buffers from native code reaches Java as buffers. `InMemoryDexClassLoader(ByteBuffer[], ...)` refused it.

## [0.11.1] - 2026-12-28

Bug fixes for apps whose native code has several threads. **Use runidbg from [`Arsylk/runidbg`](https://github.com/Arsylk/runidbg), tag `bridge-v4.1`.** Tag `bridge-v4` still works with this version, but has the first bug below.

### Fixes

- Native code with several threads could lose a library or system call on the JIT, at the end of a thread's turn. The fix is in runidbg.
- `getProcessName` and other static methods of a framework class are found when an app calls them through its own subclass.
- The default device, a Pixel 8 Pro with Android 14, gives API level 34 again instead of 37.
- `dexrs unpack` allows calls 64 deep, the most there is, instead of 16. The start of a real app goes deeper than 16.

### Added

- `DevicePolicyManager`, of a phone without device admins and owners.
- `UUID.nameUUIDFromBytes`.

### Verification

- Full `./scripts/check.sh --apk` green: 3,576 dev, 289 release and 63 real-APK tests passed, 0 failed. The code also compiles for Windows.
- `dexrs unpack --runidbg` recovers the same DEX files as 0.11.0 from 197 local APKs with native code.

## [0.11.0] - 2026-12-28

Threads and packers release: Java and native threads run side by side, and packers that check for an emulator or start the app they carry get much further. The decompiler prints far more code that `javac` accepts.

**`--runidbg` needs runidbg from [`Arsylk/runidbg`](https://github.com/Arsylk/runidbg), tag `bridge-v4`.** An older one is refused with an error.

### Highlights

- **Threads (`docs/VM.md` §8, §9)**
  - Java threads take turns inside the sandbox. They wait on monitors, latches, queues, joins and timers, and wake each other. A `wait` that ran out at once, or a worker that had to finish before its starter went on, are gone.
  - Native worker threads run between and during Java's turns on the same clock. A pthread can wake a Java thread through JNI, and Java that native code calls can wait for another Java thread.
  - If nothing can go on, the error lists every Java and native thread with what it waits for.
  - Every run takes the same turns. No host threads are involved.
- **Packers**
  - An app's class loader finds the classes a packer adds to its `DexPathList.dexElements`, also through `Class.forName`.
  - `Application.attach`, by which packers start the app they carry, runs that app's `attachBaseContext`. It was skipped before.
  - Children of `fork` run, and `waitpid` tells how they ended. Packers use a traced child to look for debuggers.
  - Generated files in `/proc` cannot be mapped, and `ptrace(PTRACE_TRACEME)` works once, as on a device. Some packers check both and stop or destroy themselves otherwise.
  - A native worker thread may run 1 billion instructions (was 2 million).
- **Limits (`docs/VM.md` §10)**: the `[limits]` table of `~/.config/dexrs/default.toml` sets what an evaluation may use, for every command: instructions, time, memory, files, recovered DEX files, sessions.
- **Java output**: over the test corpus, files with a compile error fell from 58,342 to 1,832, and methods that do not print as normal Java from 3,972 to 1,217.
  - Headers, overrides, bridges, accessors and `throws` clauses are decided for a whole class hierarchy, so that the printed classes fit each other.
  - Arguments and receivers get the casts and local types `javac` needs, captured type variables included.
  - A `final` field that Java's definite assignment rejects prints without `final`. Constant bodies of an enum print once.
- **Kotlin output**: methods that do not print as normal Kotlin fell from 20,373 to 6,998. Nullability is inferred without metadata, constructors that compute before their constructor call print, and value classes and composable lambdas read as written.
- **Native code's framework calls** are seen by `--mock`, `--wire`, `dex.hook` and the trace. The `AssetManager.openFd` family works; a compressed asset throws `FileNotFoundException` as on Android.

### Fixes

- `DEXRS_RUNIDBG_TIMEOUT_MS` above 30 seconds had no effect.
- A negative `int` a JNI callback returned could reach native code as 0.
- The sign of `NaN` depended on the optimisation level of the build.
- The build uses Rust 1.98.1. Rust 1.97.0 miscompiled dexrs.

### Breaking changes

- The public constants of limits that are now configurable, such as `dexrs_vm::MAX_VFS_FILES` and `dexrs_vm::MAX_ZIP_ENTRY_BYTES`, are gone. The values are in `dexrs_plugin::limits`.

### Verification

- Full `./scripts/check.sh --apk` green: 3,575 dev, 289 release and 63 real-APK tests passed, 0 failed. The code also compiles for Windows.
- `dexrs unpack --runidbg` on 99 packed and plain APKs recovers the same app DEX files as before; one app gains a DEX with 150 classes.

## [0.10.1] - 2026-12-26

Speed release: native code under `--runidbg` runs on a JIT, with the same results as before. It is also the first download with everything in [0.10.0](https://github.com/Arsylk/dexrs/blob/master/CHANGELOG.md#0100---2026-12-24), which has a tag but no binaries because its Windows build failed.

### Highlights

- **Native code on a JIT (`docs/VM.md` §9)**: runidbg's `auto` engine, up to 11 times as fast as Unicorn in a loop that computes. A heavily packed sample unpacks in 0.6 s instead of 7.4 s, another in 4.0 s instead of 9.6 s; a tiny app can take up to 0.1 s longer, because the JIT needs time to start.
  - Hooks, traces and gdb work as before: runidbg moves to Unicorn by itself when they need it, also in the middle of a call.
  - It needs Linux x86-64 and runidbg from [`Arsylk/runidbg`](https://github.com/Arsylk/runidbg), tag `bridge-v3.1`. Elsewhere, and with tag `bridge-v3`, native code runs on Unicorn.
- **No instruction limit**: a native call may run any number of instructions (was 2 billion) within its 20 seconds. Counting them made Unicorn 2.4 times slower. `DEXRS_RUNIDBG_MAX_INSNS` still sets a limit for one run.

### Fixes

- dexrs builds on Windows again.

### Verification

- Full `./scripts/check.sh --apk` green: 3,536 dev, 286 release and 63 real-APK tests passed, 0 failed. The Windows build is checked as well.
- Unicorn and the JIT give identical payloads on six packed samples, and identical logs of every library, JNI and system call on four of them (20,829 lines).

## [0.10.0] - 2026-12-24

Sandbox fidelity release: the framework classes packers move data through (streams, `java.util.zip`, crypto, collections, NIO buffers, threads, exceptions) are rewritten as faithful pure-Rust models behind one declaration each, and Java and native code can call into each other to any depth. On a batch of 50 recent malware APKs, `dexrs unpack --runidbg --no-jdk-helper` runs 45 to completion, up from 16. This release changes nothing in `EvalMode::PureFold` or in decompiled output.

### Highlights

- **Framework classes (`crates/dexrs-vm/src/registry/`, `docs/VM.md` §8)**
  - One `class!` block now defines a class: hierarchy, constructors, fields and methods. It replaces the separate tables that had to agree with each other. A new class goes in one place.
  - Streams, readers and writers read through the object they wrap instead of copying it, and call a program subclass's overrides exactly where the JDK does. This covers `Data*`, `Buffered*`, `Pushback*`, `Sequence*`, `Checked*`, `Digest*`, `Cipher*`, `GZIP*`, `Zip*` and `Print*`.
  - `Inflater` and `Deflater` keep zlib's exact consumption, status and error messages over a resumable inflater.
  - `Cipher` (AES, DES, DESede and RC4 in ECB, CBC, CTR, CFB, OFB and GCM), `Mac`, PBKDF2 and `KeyGenerator` run in Rust. `BigInteger` still uses the JVM helper; RSA keys and `java.util.regex.Pattern` are not modelled.
  - `HashMap`, `TreeMap`, `ArrayDeque`, `PriorityQueue` and the other collections have the JDK's iteration order, resizing, views and fail-fast iterators.
  - The seven NIO buffer types share memory with their arrays and views. `FileChannel` reads, writes, maps and transfers.
  - `Thread`, `Handler`, `HandlerThread`, executors, latches, `Locale`, `Enum`, atomic field updaters, `File` permissions, filters and `createTempFile`, `DexPathList.makePathElements`, `Resources.getResourceName` and more are modelled.
- **Java and native code (`docs/VM.md` §9)**
  - Java that a JNI callback runs can call native methods and load libraries itself. Such calls were refused before.
  - What Java writes into an array native code passed, such as `InputStream.read(byte[])`, now reaches the native array.
  - `IsSameObject` holds for a Java object that crosses the bridge twice.
  - Native code can open the APK's assets, and a native call may run 2 billion instructions (was 50 million) within its 20 seconds.
  - There is one Java heap. Native code read a `StringBuilder` or `StringBuffer` from Java as empty, a renamed thread as `main`, the wrong `android_id`, and a field Java had changed since as its old value, because runidbg answered from Java models of its own. `dexrs-vm` now answers first, and objects native code creates (`ArrayList`, `StringBuilder`, `Integer`) are real Java objects when it passes them back.
  - `dexrs` checks that `runidbg-cli` has the bridge version it needs (`Emu.bridgeApi`) and stops with an error otherwise. An older one used to run, miss most payloads and still exit with 0. The matching runidbg is [`Arsylk/runidbg`](https://github.com/Arsylk/runidbg), tag `bridge-v3`.
- **One phone, one process (`docs/VM.md` §8, §9)**: Java and native code described different devices, and an app that compared them saw it.
  - The four device presets hold the values of real public builds, now with kernel, cores, memory, bootloader, radio, build time and host, security patch, locale and time zone. All of them go to runidbg. Corrected: the Pixel 8 Pro's kernel is 5.15 (was 6.1), the Galaxy S24 Ultra and the Xiaomi 14 run 64-bit code only, and the Xiaomi 14 is build `V816.0.11.0.UNCMIXM`.
  - pid, tid, ppid, uid and gid are the same number wherever an app reads them. `Os.getppid`, `uname`, `sysconf`, `getenv` and `environ`, `TimeZone` and more of `UserHandle` and `Binder` are modelled.
  - `SystemProperties` and `getprop` read one table derived from the device. Properties an app may not read, such as `ro.serialno` and `ro.debuggable`, are empty. `vfs.setProperty` in a script now reaches Java too.
  - Java and native code share one clock, which never runs backwards. `System.nanoTime()` counts from boot, not from 1970.
  - `getPackageName()` without a manifest answers `com.example.app`, as the rest of the sandbox does, instead of refusing.
- **Files of the device (`docs/VM.md` §8, §9)**
  - Java reads, lists and stats `/proc`, `/sys`, `/system`, `/dev` and the like. With `--runidbg` native code's file system answers, so both see the same bytes; without it dexrs makes the common files itself. They were missing before.
  - Errors have Android's text and class, such as `/proc/version: open failed: EACCES (Permission denied)`. `File`, streams, `RandomAccessFile`, `Files`, `Scanner` and `Os` (`open`, `read`, `write`, `stat`, `access`, `readlink` and more) give the same answers.
  - `nativeLibraryDir` lists the APK's libraries, and `System.loadLibrary` tells native code their real path. Libraries no longer appear in `/data/local/tmp`, nor the APK at `/data/app/base.apk`.
- **gdb on a run (`docs/VM.md` §9)**: `native.emu.gdb.listen("127.0.0.1:1234", { breakAt: "libfoo.so!0x4e30" })` in a `--script` stops native code there and waits for gdb, with the real arguments, a working `JNIEnv` and the libraries' symbols. Calls into Java work while gdb steps over them.
- **Native call log (`docs/VM.md` §9)**: `dexrs unpack --runidbg` shows every libc, JNI and system call of native code as it happens, with arguments, result and caller, and keeps them in `<dir>/native-calls.log`. `eval --trace` prints them too. `trace_include` and `trace_exclude` entries such as `libfoo.so` choose the calling libraries, and both are now scenario keys as well.
- **App start-up**: `attachBaseContext` gets a real `ContextImpl` instead of the `Application` itself, and `ActivityThread`, `LoadedApk` and `getApplicationContext()` answer with the app's own instance.
- **Hostile inputs**
  - Manifests padded to tens of megabytes, compressed over 100 times, or followed by garbage are read. Every command now reads the manifest the same way.
  - `dexrs disasm` writes an `array-data` payload of an impossible element width as a comment instead of failing the class.

- **Kotlin output (`--target kotlin`, `docs/KOTLIN.md`)**: on a packed, R8-obfuscated sample of 49,823 methods with code, the methods below the expression tier fell from 1,784 to 832, and none got worse.
  - Static methods and fields R8 leaves in a Kotlin class (bodies of merged lambdas, constants) print in its companion object as `@JvmStatic` and `const val`. A class where that is impossible prints as Java.
  - A method that still has no Kotlin form shows its Java form in the comment, instead of an IR listing or smali.
  - Methods a packer moved into native code print as `external`, not `abstract`.
  - A field of a renamed property prints under the property's name everywhere, and `getMethod(name, null)` prints without the `null`.
  - The verifier accepts calls through accessors of classes with an initialiser, and more of the code kotlinc writes. It also compares the code after a loop at a method's entry, which it skipped before.

### Fixes

- `DataOutputStream.writeFloat` and `writeDouble` wrote wrong bytes.
- `TreeMap` iterated in hash order, and `ArrayDeque` and `LinkedList` cost O(n) at the front.
- `File.renameTo` failed on directories, and created missing parents of its target.
- `File.length()` of `sourceDir` was a guess without `--runidbg`, `File.getAbsolutePath` rewrote absolute paths, and `RandomAccessFile` read the whole file for each call.
- The manifest's `extractNativeLibs` was never read from an APK built by `aapt`: dexrs looked for `roundIcon`'s attribute id.
- A path hidden with `--vfs <path>=missing` stayed hidden from the other process after one of them created it again.
- `System.load` of a second library with a known file name loaded the first one (fixed in runidbg).
- `new Intent(context, Class)` put the class in `getPackage()`.
- Enums compiled by Kotlin 1.9 or later (`entries`) printed through a fallback with `null` and `0` for their constants' arguments. They print with their real arguments. Constants that still lose theirs say so in a comment.
- Multi-file Kotlin classes whose parts lie in the facade's unit, such as `kotlinx.coroutines.JobKt`, were missing from a Kotlin export.
- Limits: `--dump-artifacts` takes 512 artifacts and 512 MiB, and the JVM helper 2^24 elements per value and 128 MiB per session. DEX payloads captured from native memory may number 64, with 128 MiB each and 512 MiB together; the memory scan stopped at 16 MiB each before.

### Verification

- Full `./scripts/check.sh --apk` green: 3,536 dev, 286 release and 63 real-APK tests passed, 0 failed; plugin neutrality, clippy and rustdoc clean.

### API changes

- `DeviceProfile` moves to `dexrs_vm::device` (still re-exported) and gains the new values; `VmClock` is new, `SandboxPolicy` gains `properties`, and `SandboxSession` gains `with_clock`, `package_name` and `set_system_property`.
- `EvalOptions` gains `native_log`; `UnpackArgs` gains `trace`, `trace_include` and `trace_exclude`.
- `JniBridgeHost` methods take `&self`. It gains `env_read`, `env_list` and `env_stat`. `JniVmView` gains `take_mutated_args`, `vfs_read` and `native_library_path`, and `EvalApkContext` gains `resource_entry` and `extract_native_libs`.
- `dexrs_server::extract_manifest_from_zip` is replaced by `read_manifest`.

## [0.9.0] - 2026-12-17

Unified VFS + single-file JS scripting + single-source-of-truth `ClassRegistry` release: `dexrs-vm` adds a declarative `ClassRegistry`, a guarded scalar arithmetic fast path, and open-FD snapshot tracking; `dexrs` and `runidbg` now share a confined `0700` `/dev/shm` `tmpfs` virtual filesystem across two separate processes; `dexrs eval` and `dexrs unpack` support unified `--script <solve.js>` sessions with live `dex.reloadStage2()`; and ergonomic presets, wildcard mocks, `--vfs`, `--pkg`, `--java`, `--config`, and `dexrs vm classes [--json]` land across CLI, MCP, and LSP.

### Highlights

- **`dexrs-vm` Architecture & Real-World Packer Coverage**
  - **Single-source-of-truth `ClassRegistry` (`crates/dexrs-vm/src/registry/`)**: consolidated class constructibility, transitive `instance-of`/`check-cast`/`Class.getSuperclass()` hierarchy, constructors, static/instance methods, fields, and `dexrs vm classes [--filter <pat>] [--all] [--json]` introspection (`--all` also surfaces the full `jdk::table` pure-Rust/helper/reflection catalog with API levels) into declarative `ClassDef` records (`ConcurrentHashMap` + `KeySetView`, `AtomicReference`, `AtomicBoolean`, `AtomicInteger`, `AtomicLong`, `StringTokenizer`, `ByteOrder`, `Application.getProcessName()`, `GZIPInputStream`/`DeflaterInputStream`, `RandomAccessFile`, `FileChannel`, `ParcelFileDescriptor`, `Os.open`/`dup`/`close`/`remove`/`fstat`, and more).
  - **Pure-Rust JDK parity**: added `String.equalsIgnoreCase`, `Locale`, `Pattern`/`Matcher`, `ByteBuffer` extensions, and open-FD snapshot tracking (`Os.dup` → `Os.remove` → `/proc/self/fd/N` unlinked ELF/DEX loading).
  - **Generic scalar arithmetic fast path (`crates/dexrs-vm/src/eval/fast_arith.rs`)**: compiles pure catch-free (`ir.meta.tries.is_empty()`) register-level scalar/array loops into compact bytecode for order-of-magnitude faster custom crypto/XOR/key-schedule loops without weakening fuel or exception soundness.
- **Unified Two-Process `tmpfs` Virtual Filesystem (`dexrs` ↔ `runidbg`)**
  - Both `dexrs-vm` (`SandboxVfs` via confined `vfs_rw_root`) and `runidbg-cli` (`mountRoot`) now mount the same exclusive mode-`0700` `/dev/shm` `tmpfs` `rootfs/` across two separate processes (no compiled-in native emulator).
  - Full `/data/data/<pkg>` → `/data/user/0/<pkg>` canonicalization, synchronized whiteouts (`--vfs <path>=missing`, `vfs.hide`), automatic `rootfs/` artifact sweeping on session close (capturing files & DEX/JAR payloads written directly by ARM64 native code), and clean `include_str!`-backed QuickJS bridge files (`runidbg_bridge.js`, `runidbg_script_tail.js`).
- **Unified Single-File JS Sessions (`--script <solve.js>`) on `eval` & `unpack`**
  - `dexrs eval <apk> --script <solve.js>` and `dexrs unpack <apk> -o <dir> --script <solve.js>` drive `vfs`, `dex` (`mock`, `wire`, live `SandboxHookHost` `hook`, `call`/`tryCall`, `unpack`, `artifacts`, **`reloadStage2`**), and `native` (`onLoad`, `onAfterLoad`, `load`, `importReplace`, `importHook`, `scanDex`) from one JS file (typed in `docs/dexrs-session.d.ts`).
  - `dex.reloadStage2(opts?)` rebuilds the live `Program` and `SandboxSession` with newly unpacked/VFS/guest-memory stage-2 DEX payloads (giving stage-2 precedence over stage-1 stubs) while keeping the live `runidbg` subprocess, shared `tmpfs` VFS, mocks, wires, presets, and `dex.hook` callbacks intact.
  - In `dexrs unpack --script <hooks.js>`, hook-only scripts automatically run `attachBaseContext`/`onCreate`/`instantiateClassLoader` while all Java and ARM64 hooks stay live, and `script_stdout` is persisted into `unpack-report.json`.
- **Ergonomic CLI, TOML Scenarios, & Full MCP/LSP Parity (`dexrs-plugin`, `dexrs-server`, `dexrs`)**
  - Single-source-of-truth composable presets (`clean-device`, `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`, `dexguard`) in `dexrs-plugin` (`expand_eval_presets`), shared across CLI (`--preset`), MCP (`eval_method`, `eval_session_open`), LSP (`dexrs/eval`, `dexrs/evalSessionOpen`), and JS (`vfs.preset`).
  - Dotted shorthand & wildcard mocks (`--mock 'com.foo.Bar.baz()Z=false'`, `--mock 'io.sentry.**=noop'`), `--vfs <path>=@file|missing|text`, `--pkg <name>`, inline `--java '<snippet>'` probes, declarative `--config <scenario.toml>`, `file:`/`text:` `--arg` loaders, and `dexrs vm classes [--filter <pat>] [--json]`.
  - Updated `dexrs unpack` with full `--runidbg` + `--script` support, unified `tmpfs` VFS, and guest-memory DEX scanning.
  - Added per-command user defaults from `~/.config/dexrs/default.toml` (`$XDG_CONFIG_HOME/dexrs/default.toml` or `$DEXRS_CONFIG`; skip with `--no-defaults` or `DEXRS_NO_DEFAULTS=1`), supporting `[<cmd>]` tables, `[<cmd>.<opt>]` subtables, and `flags = [...]` with `CLI > --config scenario.toml > default.toml` precedence (`crates/dexrs/src/defaults.rs`, shared `toml_mini.rs`).
  - Consolidated shared Java `\uXXXX` / homoglyph codecs into `dexrs-plugin::unicode` and unified sandbox `Program` assembly across `eval`, `unpack`, and `script_session`.

## [0.8.1] - 2026-12-15

Sandbox architecture + real-world unpacking release: `dexrs-vm` is split into a shared pure-JLS layer and an explicit `VmEnv` (`PureFoldEnv` / `SandboxEnv`), the 13.3k-line `android_sandbox.rs` is modularized, and the Wise / FaceTec SDK loader (`com.facetec.sdk.hm.<clinit>`) now runs end-to-end in pure Rust (`--no-jdk-helper`) up to capturing its hidden 11,708-byte stage-2 DEX (`com.facetec.sdk.hqSS`, a custom `ClassLoader`) via `InMemoryDexClassLoader(ByteBuffer)`.

### Highlights

- **VM architecture (`dexrs-vm`)**
  - Stage 1: shared pure-Rust `jdk::reflect_array` (`java.lang.reflect.Array`, multi-dim allocation-bomb guard) and `jdk::io` (`ByteArrayOutputStream`, `DataInputStream`, `BufferedInputStream`, modified-UTF-8), with SDK API-level-checked table rows.
  - Stage 2: `env.rs` `VmEnv` trait keeps `EvalMode::PureFold` isolated from sandbox/device/VFS/random approximations; `android_sandbox/` split into `context`, `data`, `collections`, `io`, `net`, `art` submodules.
- **Sandbox models**
  - `java.io.FilterInputStream` superclass support for program subclasses (`<init>(InputStream)`, protected `in` get/put, inherited method forwarding).
  - Pure-Rust `java.util.zip.ZipInputStream` (`vfs::parse_zip_stream_entries`: STORED + streaming DEFLATE via `miniz_oxide`, bit-3 data descriptors, entry/size/zip-bomb caps) over any sandbox stream, including bounded draining of program-defined `InputStream` subclasses (e.g. custom decrypting streams).
  - Mutable `java.nio.ByteBuffer.allocate`/`allocateDirect` (`put`/`get`/`flip`/`rewind`/`clear`/`position`/`limit`/`remaining`/`array`, real `BufferOverflow`/`BufferUnderflow` exceptions), accepted by `InMemoryDexClassLoader` stage-2 capture.
  - Deterministic unseeded `new Random()` and concrete `DeviceProfile` device-range getters in Sandbox mode (never in `PureFold`); superclass/interface-aware `--mock` matching; exact `readFully`/`readNBytes` `missing_env` + `refusal_detail` in traces.
- **CLI / MCP / LSP**
  - `dexrs eval` accepts unpacked-APK directories (symlink-hardened); `eval --fuel` / MCP `max_fuel` cap raised `10,000,000 -> 250,000,000` (matching `MAX_SANDBOX_FUEL`).
  - `plugin_options` echoed in `ProjectSummary`; `RegisterNatives` captured in `--runidbg` `captured_events`; tightened `--min-sdk` (API-availability floor only) and `device` help text.
- **JDK helper**: superclass-chain whitelist lookup (`REFUSED` first, constructors excluded) and `BufferedInputStream` rows (`3,200/3,200` self-tests).
- **Verification**: full `./scripts/check.sh --apk` green (`3,484` dev + `268` release + `63` real-APK = **`3,815` passed, 0 failed**, `192/192` neutrality, 0 clippy/rustdoc warnings).

## [0.8.0] - 2026-12-14

Waves 16–17 release: empirical Android Packer SDK & anti-emulator surface (`android_packer_sdk.rs`, lazy `O(log n)` `Resources.getIdentifier`, JNI field parity), DexGuard / heavy-obfuscation deobfuscation & fallback elimination (`103 -> 0` enum fallbacks and `0` irreducible CFG fallbacks across all 5 `heavy-obfuscate*.dex` samples, `% 128` counters `-93.6%` to `-100%`), and another `-23.2%` sound verifier push (`mobywatel` Tier-1 rejections `10,403 -> 7,985`, `1.75%`, with `0` surviving mutations).

### Highlights

- **Empirical Android Packer SDK & JNI Parity (`dexrs-vm`, `dexrs-plugin`, `dexrs-server`, `dexrs`)**
  - Added `crates/dexrs-vm/src/android_packer_sdk.rs` prioritized from 510 live Android device JNI traces (47 apps): `ActivityThread`/`AppGlobals`/`LoadedApk`/`ContextImpl`/`ApplicationPackageManager`/`AppBindData`/`Instrumentation`/`WeakReference`/`ArrayMap`/`SparseArray`, `SigningInfo` + API 33 flags, `Process.isIsolated()`, `VMRuntime.setHiddenApiExemptions()`, `DexFile.getClassNameList`, `BinderInternal`/`ServiceManager`/`IPackageManager$Stub`, `AssetManager.list`, `DisplayMetrics`, `SensorManager`/`Sensor`, `ActivityManager`, `ConnectivityManager`/`NetworkCapabilities`, `TelephonyManager`, `Settings$Global`, `Environment`, `Intent` extras/setters, `TextUtils`, `Pair`, `ComponentName`, `Build` extras, `UUID.randomUUID()`, and `SecureRandom`.
  - Added lazy `OnceLock` `O(log n)` `ResourceTable::lookup_identifier` (`crates/dexrs-server/src/arsc.rs`) powering `Resources.getIdentifier(name, defType, defPackage)` across CLI, MCP, and LSP.
  - Added full JNI `get_field`/`set_field` parity on `ContextImpl`/`Application`/`ActivityThread`/`LoadedApk` in `JniVmView`.
- **DexGuard & Heavy-Obfuscation Deobfuscation (`dexrs-vm`, `dexrs-deobf`)**
  - Ported exact `android.graphics.PointF.length(FF)F` (axis-aligned, `0`, `Inf`, `NaN`), `TextUtils.indexOf`/`lastIndexOf` empty-string fast paths, and deprecated hibyte `String([BI)V` / `([BIII)V` constructors.
  - Fixed static-array null-check immutability (`scan/`), commutative bitwise parity (`scan/junk.rs`), and loop-carried constant phis (`stage/fold.rs`).
  - Added DexGuard 2-counter parity + MBA `(x & y) + (x | y)` opaque predicates (`cfg/opaque.rs`) and verifier-gated dead-junk field-arithmetic slicing (`cfg/junk_fields.rs`, excluding `volatile` fields).
  - Measured across `/opt/github/jadx/samples/heavy-obfuscate*.dex`: `heavy-obfuscate11.dex` cleaned `370 -> 555`, `% 128` counters `59 -> 0` (`-100%`), `PointF.length` `2 -> 0`; `heavy-obfuscate18.dex` cleaned `4,215 -> 9,466` (`+124%`), `folds.branch` `2,946 -> 9,988`, `% 128` counters `18,170 -> 1,163` (`-93.6%`), `PointF.length` `284 -> 0`.
- **Zero Enum, Type, & Irreducible Fallbacks on Heavy-Obfuscation Targets (`dexrs-idioms`, `dexrs-types`, `dexrs-structure`)**
  - Recognized external `kotlin.enums.EnumEntriesKt.enumEntries`, narrowed integral ordinal literals, and R8-stripped enum constructor parameters (`CtorDrop` with erased signature collision checks) — cutting `heavy-obfuscate11.dex` `class-level fallback: enum` `103 -> 0` (`-100%`).
  - Upgraded `dexrs-structure` `split_sccs` to linear-growth Controlled Node Splitting + inner-loop irreducible peeling — eliminating `100%` of `structure: irreducible` fallbacks across all 5 `heavy-obfuscate*.dex` samples (`5 -> 0` on `ho11`, `2 -> 0` on `ho18`, `1 -> 0` on `ho6`).
  - Fixed stale parameter ranges overriding external classes (preserving supertype/widened-`Object` guards), tail-recursive `@0000` parameter loop phis, `aget-boolean` in `or-int` (`LOGIC` priority), and chained interface `Phi` specialization — cutting `heavy-obfuscate11.dex` Tier-3 `types` `18 -> 0` (`-100%`).
- **Sound Verifier Accuracy Push (`dexrs-verify`)**
  - Added lock-step catch-free `Goto` stepping and acyclic pure-only `Goto` trampoline stepping in `sim.rs`, D8/Kotlin lambda forwarder unboxing & capture alignment, pure Kotlin `Companion`/`object INSTANCE` `class_is_init_free`, multi-op accessor inlining with strict `<clinit>` ordering, `class_ctors_always_init_owner` + coinductive owner-capture proofs, phi-arm & Java-only null-guarded `CheckCast` canonicalization, `String.toString()` & adjacent constant `StringBuilder` append merging, constant `NewArray` sinking, and merged `Object.<init>` hoisting.
  - Cut `mobywatel` Tier-1 `verify.rejected` `10,403 -> 7,985` (`-23.2%`, `1.75%`, `-49.9%` since v0.4), `hink` `975 -> 594` (`-39.1%`), `heavy-obfuscate11.dex` `903 -> 555` (`-38.5%`, hidden absorbed `539 -> 59`), and `kotlin_fixtures_r8_under_java` `29 -> 7` — with **`0` surviving mutations** across `1,261` Java + `644` Kotlin mutations.
- **Docs & Examples**: updated `README.md`, `docs/VM.md`, `docs/DAEMON.md`, and added 3 new real-world showcases in `examples/` (`headless-apk-unpacker.md`, `dex-arm64-runidbg-coemulation.md`, `dexguard-heavy-obfuscation.md`).
- **Verification**: full `./scripts/check.sh --apk` green (`3,477/3,477` dev, `267/267` release oracles/deobf/mutation, `63/63` real-APK = **`3,807/3,807` passed, 0 failed**, `192/192` neutrality, 0 clippy/rustdoc warnings).

## [0.7.0] - 2026-12-14

Wave 15 release: one-command `dexrs unpack <apk> -o <dir>`, pure-Rust sandbox collections (`HashMap`/`LinkedHashMap`/`HashSet`/`LinkedList`), offline C2 & process capture sinks (`captured_events`), `--capture-call` buffer tap, persistent multi-turn MCP/LSP eval sessions (32 MCP tools), and a `-34.7%` sound `mobywatel` verifier rejection push.

### Highlights

- **One-Command Malware Unpacker, Pure-Rust Collections & Offline C2/Process Sinks (`dexrs-vm`, `dexrs`)**
  - Added **`dexrs unpack <apk> -o <dir>`** (`crates/dexrs/src/commands/unpack.rs`): auto-discovers `AndroidManifest.xml`'s `Application` / `appComponentFactory`, instantiates the `Application` subclass in pure Rust (zero `javac`/`d8`), runs `attachBaseContext(ctx)` (and optional `--run-on-create` reusing the same `Application` instance via `save_new:`/`reuse:` + `Application.onCreate()` no-op), atomically dumps all recovered DEX/JAR/VFS artifacts, and writes `unpack-report.json`.
  - Added pure-Rust sandbox collections (`HashMap`, `LinkedHashMap`, `HashSet`, `LinkedHashSet`, `LinkedList`, `Map$Entry`, `Arrays.asList`, `Collections.{empty*,singleton*,unmodifiable*,synchronized*}`) storing arbitrary program & Android objects with zero IPC and shift-fuel accounting.
  - Added offline C2 & process capture sinks (`EvalMode::Sandbox` only — never touches real network or host OS): `URL`, `URLConnection`, `HttpURLConnection`/`HttpsURLConnection` (bounded header caps, O(|slice|) incremental body capture, and `--mock-http` / `http_mocks`), `InetAddress` (RFC 5737 `198.51.100.1`), `Socket`, `Runtime.exec`, and `ProcessBuilder`/`Process` → `captured_events`.
  - Added `--capture-call <pattern>` argument/return buffer tapping and `--arg context:` / `--arg new:<Lpkg/Cls;>` shorthands to `dexrs eval`.
- **Persistent Multi-Turn MCP/LSP Eval Sessions (`dexrs-plugin`, `dexrs-server`, `dexrs`)**
  - Added **3 new MCP tools** (`eval_session_open`, `eval_session_call`, `eval_session_close` — **29 → 32 tools**) and **3 matching LSP methods** (`dexrs/evalSessionOpen`, `dexrs/evalSessionCall`, `dexrs/evalSessionClose`).
  - Backed by a zero-`unsafe` bounded background worker pool (`EvalSessionPool`, max 8 sessions, 10-min idle auto-reap, `JoinHandle` + `Drop` cleanup, zero-copy `Arc<ServerApkContext>`, `close_project` / expired-call pruning, and disabled on remote HTTP servers).
  - Wired `capture_calls`, `http_mocks`, and bounded `captured_events` across MCP, LSP, and CLI.
- **Core Decompiler & Verifier Push (`dexrs-verify`, `dexrs-idioms`, `dexrs-decompile`)**
  - Cut `mobywatel` Tier-1 `verify.rejected` by **`-34.7%`** (`15,931 → 10,403`), Tier-1 `no_lowering` by **`-99.4%`** (`1,593 → 10`), and hidden regenerated rejected by **`-89.7%`** (`341 → 35`); cut `hink` Tier-1 rejected by **`-8.6%`** (`1,067 → 975`) and hidden regenerated by **`-90.0%`** (`40 → 4`).
  - Fixed a real checkcast-elision soundness bug in `crates/dexrs-idioms/src/expr/generic_cast.rs` (preserving erasure casts on super receivers/fields/erased arrays/null comparisons), plus hardened R8-obfuscated enums & `$ENTRIES`, static-context `outer_field`, nested `$a$a` `OuterThis`, `$WhenMappings`, `<init>` field forwarding, and linear `try`-block `StringBuilder` packing — **0 surviving mutations** across all Java (`1,261`) and Kotlin (`644`) mutation sensitivity tests.
- **Verification**: full `./scripts/check.sh --apk` green (`3,444/3,444` dev, `265/265` release oracles/deobf, `63/63` real-APK = **`3,772/3,772` passed, 0 failed**, `192/192` neutrality, 0 clippy/rustdoc warnings).

## [0.6.0] - 2026-12-14

Waves 12–14A release: bidirectional DEX ↔ ARM64 `.so` JNI co-emulation via `runidbg`, stateful `SandboxSession`, pure-Rust APK signing cert extraction, in-memory VFS & `ZipFile`, dynamic stage-2 DEX/JAR capture (`--dump-artifacts`, `captured_artifacts`), live ART `ClassLoader`/`DexPathList`/`DexFile` contract + guest-memory DEX scanner, reflective framework invocation & `Field.set*`, malware environment models, unlimited/filtered call tracing, and full typed array CLI literals.

### Highlights

- **Bidirectional DEX ↔ ARM64 `.so` Co-Emulation (`dexrs-vm`, `dexrs-plugin`, `dexrs-server`, `dexrs`)**
  - Added `JniBridgeHost` / `JniVmView` in `dexrs-vm` and `RunidbgBridge` (`crates/dexrs/src/commands/runidbg.rs`, zero `unsafe`, zero new crates) driving `runidbg-cli` over private mode-`0600` POSIX FIFOs inside an exclusive mode-`0700` workspace (`--runidbg`, `--runidbg-path`, MCP/LSP `use_runidbg` gated off on remote HTTP sessions).
  - Supports `System.loadLibrary` / `System.load` + `ACC_NATIVE` (`RegisterNatives` & `Java_*`), synchronous re-entrant ARM64 → DEX JNI callbacks on the live heap & statics, exact 64-bit `BigInt` `long` register preservation, exact overload dispatch, fail-closed FP ABI checks, automatic O(1) generation-checked VFS mirroring (with `vfs_unlink` and mode-`0600` host staging for files `> 4 MiB`), `base.apk` mounting in `emu.vfs`, and post-call SIMD guest-memory `dex\n035`–`041` scanning (header + Adler-32 verified in JS and Rust).
- **In-Memory Virtual Filesystem, Pure-Rust `ZipFile`, & Dynamic Stage-2 DEX Capture**
  - Added `SandboxVfs` (`crates/dexrs-vm/src/vfs.rs`, `Rc<[u8]>` zero-copy buffers, `128` files / `32 MiB` cap, `/data/data/<pkg>` ↔ `/data/user/0/<pkg>` aliasing, fuel-bounded zip-bomb protection): `File`, `FileOutputStream`, `FileInputStream`, `BufferedInputStream`/`BufferedOutputStream`, pure-Rust `ByteArrayOutputStream`, `File.toPath()` + `Files.{readAllBytes,exists}` + `Paths.get`, `ZipFile`/`ZipEntry` (stored + DEFLATE via workspace `miniz_oxide`), virtual APK mount at `getPackageCodePath()`, `Resources.openRawResource`, and metadata-only `apk_entry_size`.
  - Added `InMemoryDexClassLoader`, `DexClassLoader`, `PathClassLoader`, `BaseDexClassLoader`, and `DexFile` capture into `EvalReport::artifacts`, atomic symlink-safe CLI `--dump-artifacts <dir>` (mode `0700`, `create_new` + `rename`, flat sanitized filenames), and MCP/LSP `captured_artifacts` (with `2 MiB` cumulative inline Base64 cap).
- **Live ART `DexFile` Contract, Reflective Framework Invocation, & Malware Environment (`EvalMode::Sandbox` only)**
  - Added live ART `ClassLoader` → `DexPathList` (`pathList`) → `DexPathList$Element[]` (`dexElements`) → `DexFile` (`dexFile`, `mFileName`, `mCookie: long[]`, `getName()`, `entries()Ljava/util/Enumeration;`) graph accessible from Java reflection, `iget`, and JNI, plus `ActivityThread` and `UserHandle`.
  - Added stateful `SandboxSession` (`--setup-call` / MCP `setup_calls`), `DeviceProfile` (`pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`), pure-Rust v2/v3 + v1 PKCS#7 APK signing cert extraction (`crates/dexrs-plugin/src/apk_cert.rs`), core Android models (`Build`, `Context`, `Application`, `PackageManager`/`PackageInfo`/`Signature`, `SharedPreferences`, bounded `JSONObject`/`JSONArray`, `Bundle`, `Intent`, `Uri`, `Settings$Secure`, `Debug`, `Process`, `SystemProperties`, deterministic virtual clock, inline `Thread.start()`/`Handler.post()`, pure-Rust `ArrayList`/`Iterator`/`Arrays.sort`).
  - Added reflective framework `Method.invoke` / `Constructor.newInstance`, `Field.set*` (with `final` & receiver checks and catchable `pending_exception`), `Class.forName(name, true, loader)` `<clinit>`, `Class` introspection helpers, and fixed remote `JdkSession` `InputStream.read([B)` copy-back via `readNBytes(I)[B`.
- **Analyst Ergonomics: Unlimited/Filtered Tracing, Typed Array Prefixes, & Invoke Diagnostics**
  - Raised default trace cap `512 → 8,192`, added unlimited local `--trace-limit <N|0|none|unlimited>` (remote HTTP capped at `32,768`; 1 fuel/entry), pre-buffer `--trace-program-only`, `--trace-include`, and `--trace-exclude` across CLI/MCP/LSP, and unified CLI `--trace` `"args"` parity with MCP `trace_calls`.
  - Added typed CLI array prefixes (`longs:`, `shorts:`, `chars:`, `chars:codes:`, `booleans:`, `floats:`, `doubles:`, `strings:`) for `--arg`/`--mock` and actionable `invoke-virtual` on `private`/`static` diagnostics.
- **Verification**: full `./scripts/check.sh --apk` green (`3,398` dev nextest + doctests, `265/265` release oracles/deobf, `63/63` real-APK, `192/192` neutrality, 0 clippy/rustdoc warnings), plus live end-to-end unpack of a real RC4+ZIP+`InMemoryDexClassLoader` APK and live NDK ARM64 ↔ DEX `interface5(DexFile)` guest-heap DEX recovery.

## [0.5.0] - 2026-12-13

Wave 11 release: `dexrs-vm` sandbox supercharge with pure-Rust `MD5`/`SHA-1`/`CRC32`/`Adler32`, `jdkhelper` JCE superclass canonicalization, non-mutating `--overlay` (`.dex`/`.java`) + `--wire` method wiring, `Ldexrs/Vm;` bridge intrinsics, universal `\uXXXX`/renamed-symbol/homoglyph resolution, structured `missing_env` diagnostics, and full MCP/LSP `eval_method` parity.

### Highlights

- **Pure-Rust Crypto & `jdkhelper` Superclass Canonicalization (`dexrs-vm`, `tools/jdkhelper`)**
  - Added pure-Rust RFC 1321 `MD5`, FIPS 180-4 `SHA-1`, and `java.util.zip.CRC32`/`Adler32` (with sessionless `new-instance`, API 33 gating on `Checksum.update([B)V`, and `ArrayIndexOutOfBoundsException` throw classification) with zero new external crates.
  - Fixed `tools/jdkhelper/src/jdkhelper/SessionStore.java` (`whitelistedClassDescriptor`) to walk superclasses up to whitelisted public API classes (fixing `MessageDigest$Delegate$CloneableDelegate`, `sun.nio.cs.UTF_8`, etc.; **3,188/3,188** JVM self-tests).
- **Non-Mutating Overlays, Method Wiring & `SandboxHookHost` (`dexrs-vm`, `dexrs-plugin`, `dexrs-server`, `dexrs`)**
  - Added `SandboxHookHost` trait and declarative `MethodWire` redirects (`--wire <target>=<replacement>`, MCP/LSP `wires`) with re-entry guard, strict parameter/return type validation, and `InvokeKind::Super`/`Direct` protection — zero mutation of target APK/DEX bytecode.
  - Added repeatable `--overlay <file.dex|file.java>` (CLI) and `overlays` (`dex_path`/`java_path`/`java_source` in MCP/LSP): auto-compiles `.java` overlays via isolated `javac --release 11 -proc:none -implicit:none -sourcepath "" -J-Xmx256m` + `d8` in exclusive mode-`0700` temp dirs with 30s timeout, 64 KiB/stream cap, source-line redaction on `java_path`, remote-HTTP host-path gating, and strict class-name collision refusal.
- **Built-in `Ldexrs/Vm;` Bridge & Universal Unicode/Renamed-Symbol Ergonomics**
  - Added 8 sandbox-only `Ldexrs/Vm;` intrinsics (`callStatic`, `callVirtual`, `callDirect`, `newInstance`, `getStatic`, `setStatic`, `getField`, `setField`) plus auto-injected compile-only `dexrs/Vm.java` stub so `.java` overlays can invoke Cyrillic, Greek, Arabic-diacritic, Java-keyword (`short`), or `private` target members in pure ASCII without DEX string-table patching.
  - Added single-pass `\uXXXX` Unicode escape decoding across CLI and MCP/LSP `eval_method`, analyst-renamed class/method resolution from `project.renames`, and confusable Cyrillic/Greek homoglyph + exact-name signature suggestions on `SymbolNotFound`.
- **Zero-Boilerplate Sandbox Environment & Full MCP/LSP Parity**
  - Added default silent `android.util.Log`, `System.out`/`err` `PrintStream`, and `Throwable.printStackTrace()` stubs in `EvalMode::Sandbox` (`--no-silent-logging` to disable; `PureFold` untouched), read-only program reflection (`Class.getDeclaredMethods/getMethods/getDeclaredFields/getFields`, `Method`/`Field`/`Constructor.getModifiers()`), and structured `MissingEnv` (`missing_env`) diagnostics.
  - Flipped MCP/LSP `eval_method` `use_jdk_helper` default to **`true`**, propagated `min_sdk` into `dexrs-vm` and `JdkSession`, cached `embedded_framework()` in `OnceLock`, and dropped unused `build_xrefs()` in `eval.rs`.
- **Verification**: full `./scripts/check.sh --apk` green (`3,341/3,341` dev, `260/260` release oracle/deobf, `63/63` real-APK, `192/192` neutrality, `3,188/3,188` JVM self-tests, 0 clippy/rustdoc warnings).

## [0.4.1] - 2026-12-13

Wave 10 release: NP Manager interprocedural deobfuscation crack, in-source `R.*` resource annotations (LSP / MCP / CLI `--resolve-resources`), Wave 9B Kotlin Compose & verifier rejection push (`-25.8%` rejections on `mobywatel`), and `O(N)` placement tail fix (`4.45×` faster on 8k unplaced classes).

### Highlights

- **NP Manager & `cfg-deobf` deobfuscation (`dexrs-vm`, `dexrs-deobf`)**
  - Exact small-set `StaticIntRange` (`≤ 8` values) + `KnownBits32` exact-image evaluation.
  - Interprocedural read-only static array getter verification (`§4.4`, `cfg-deobf`-gated, fail-closed on subclass `MethodHandle`/reflection/mutating callers) + sound per-field pre-store `during` refinement (`strict_field_during` callback provenance).
  - `StrConst` phi bridge unflattening in `cfg/unflatten.rs` (guarded by `<clinit>`-chain purity, `is_reducible`, and `dexrs_ir::verify`).
  - On real NP Manager APK (`com.zasmvbx.android.*`): `MainActivity` shrank `2,456 → 1,114` lines (`switch` `34 → 6`, `35` strings decrypted), `FirebaseService` shrank `1,512 → 1,080` lines (`switch` `15 → 7`, `41` strings decrypted), **0** `irreducible`/`malformed`/Tier-3 fallbacks across all 1,481 units.
- **In-source `R.*` resource annotations (`dexrs-ast`, `dexrs-decompile`, `dexrs-server`, `dexrs`)**
  - Added compact sorted `ResourceAnnotations` (`MAX_RESOURCE_ID = 0x7FFF_FFFF`, 32 MiB OOM cap, BiDi/nested-`/*`/`\uXXXX` sanitized, verifier-invariant, `--no-default-features` neutral) emitting `0x7f010000 /* R.string.api_key = "hello" */` in Java and Kotlin.
  - Auto-enabled in `dexrs-server` (LSP + MCP, with `CACHE_FORMAT_VERSION = 2` / `dxu-v2` cache invalidation) and via `--resolve-resources` on CLI `dexrs decompile` and `dexrs export`.
- **Wave 9B Kotlin Compose & verifier push (`dexrs-kotlin`, `dexrs-verify`)**
  - On `mobywatel` (`--target kotlin --verify report`): total `verify.rejected` dropped `14,521 → 10,774` (**`-25.8%`**), Kotlin Tier-1 rejections dropped `7.03% → 4.70%` (**`-33.1%`**), hidden absorbed **`-60.1%`**, hidden regenerated **`-44.1%`**, Java Tier-1 **`-12.8%`**; 100% mutation kill rate and all K01/`hink` invariants preserved.
- **`dexrs-decompile` placement tail & `dexrs-idioms` scaling (`finish.rs`, `anonymous.rs`)**
  - `FastPlacementIndex` + incremental `ReachGraph` + batched `retype_all` cut 8,000-unplaced-class scaling from `31.87×` (`11.40 s`) to **`8.15×` (`2.56 s`, 4.45× faster)** and `anon-many-held` by **`-39.7%`** with 0 regressions across 545,793 checked bodies.
- **Verification**: full `./scripts/check.sh --apk` green (`3,300/3,300` dev, `254/254` release oracle/deobf, `63/63` real-APK, `192/192` neutrality, 0 clippy/rustdoc warnings).

## [0.4.0] - 2026-12-12

Wave 9A verifier accuracy push, extracted pure-Rust SSA sandbox (`dexrs-vm`), control-flow deobfuscation plugin (`cfg-deobf`), `jdkhelper` Protocol v2 sessions, interactive `dexrs eval` (CLI / MCP #29 / LSP `dexrs/eval`), manifest-driven `min-sdk`, and real-world [`examples/`](examples/README.md) showcase.

### Highlights

- **Wave 9A — Verifier-driven fallback & accuracy push (`dexrs-verify`, `dexrs-decompile`, `dexrs-idioms`, `dexrs-kotlin`)**
  - On 151 MiB `mobywatel` (`--target kotlin --verify enforce`): Tier-1 verified methods increased `257,854 → 270,679` (**`+12,825`**), `relower:*` rejections dropped `29,281 → 13,360` (**`-54.4%`**), `relower: catch` **`-92.0%`**, `class-level fallback: enum` `1,006 → 180` (**`-82.1%`**), wall time `85.7 s → 81.4 s`; `hink` Java Tier-1 rejections dropped `8.15% → 5.33%`.
  - Fixed `dexrs$sneaky` try-catch unwrapping, generic return/field erasure + bridge entry casts, catch-free diamond `NewInstance`/`CheckCast` sinking, constructor prologue Rule 4, synchronized/`<clinit>`-safe linear accessor inlining, Kotlin `$default` constructor `this` + `InvokeKind::Direct`, Kotlin `object` backing fields & delegated getters, R8-aware `DefaultConstructorMarker`, bytecode-only non-null proofs, and R8 Kotlin 1.9/2.0 `$ENTRIES` recovery (`1,272` sites on `mobywatel`).
- **Pure-Rust SSA VM (`dexrs-vm`) & `jdkhelper` Protocol v2**
  - Extracted `crates/dexrs-vm` with strict two-mode policy separation (`EvalMode::PureFold` for sound deterministic deobfuscation vs `EvalMode::Sandbox` for interactive execution), try/catch unwinding, iterative fueled `<clinit>`, ART-safe `Throwable.getStackTrace()`, and deterministic locale-independent `String.format`.
  - Added backward-compatible `jdkhelper` Protocol v2 (`session_open`/`session_call`/`session_close` with `IO_MEM`/`ZIP`/`CRYPTO_EXT`/`COLLECTIONS` allowlist rows, zip-bomb draining, pre-invocation byte charging, and fail-closed restart handling).
- **Control-flow deobfuscation plugin (`cfg-deobf 0.1.0`) & `string-decrypt` upgrades**
  - Added `cfg-deobf` (standalone `--plugins cfg-deobf` or composed `--plugins string-decrypt,cfg-deobf`): 32-bit wrapping-sound `KnownBits32` (with `mul`/`div`/`rem` interval bounds), whole-program `StaticIntRange` + strict-vs-trusting dead-write static promotion, 0-arg `()I` helper ranges, 1-arg `hashCode()` state-ID proxy folding, post-promotion `<clinit>` `fill-array-data` table recovery, and Braun SSA switch-dispatcher unflattening gated by Hecht-Ullman CFG reducibility (`is_reducible`) and `dexrs_ir::verify`.
  - CLI `dexrs decompile` and `dexrs export` now auto-default `string-decrypt.min-sdk` from binary `AndroidManifest.xml` (including bounded stored-AXML fallback for tampered-ZIP APKs) whenever not explicitly set via `-P` (`PluginOptions::is_explicit`).
- **Interactive sandbox evaluation (`dexrs eval`, MCP #29 `eval_method`, LSP `dexrs/eval`)**
  - Added `dexrs eval` CLI with typed/bare args, `--mock`, `--caller`, `--trace`, and `--json`, plus server-side `EvalService` wiring and MCP/LSP endpoints (`docs/VM.md`).
  - Fixed `dexrs lsp` `handle_initialize` to skip workspace auto-discovery when `initial_spec` or `initializationOptions` already supplied a project spec.
- **Examples & verification**
  - Added [`examples/`](examples/README.md) with 6 real-world before/after showcases (SHA-256 indexed, no binaries/links) and trimmed root `README.md`.
  - Verified with full `./scripts/check.sh --apk`: `54/54` preflight, `clippy -D warnings`, `rustdoc`, `192/192` `--no-default-features` neutrality, `3,261/3,261` dev tests, `252/252` release oracle/deobf tests, and `63/63` real-APK tests.

## [0.3.2] - 2026-12-12

Wave 8 performance release & Stage D5 benchmark harness: **30.1% faster** verified Kotlin batch export (`1.43×`), **39.9% lower** verification overhead (`1.66×`), **21.9% faster** unverified Kotlin export (`1.28×`), and zero-dependency `cargo bench` suites for both batch pipeline and interactive server workloads.

### Highlights

- **Measured head-to-head speedups (`v0.3.1` → `v0.3.2`, 151 MiB / 112,887-class / 539,184-method `mobywatel` APK, 8 threads)**
  - Verified Kotlin export (`--target kotlin --verify enforce`): `122.6 s → 85.7 s` (**`-30.1%`, 1.43× faster**; pure verification overhead `55.6 s → 33.4 s`, **`-39.9%`**, `budgets_hit: {}`).
  - Unverified Kotlin export (`--target kotlin --verify off`): `67.0 s → 52.3 s` (**`-21.9%`, 1.28× faster**).
  - Java export (`--target java --verify off`): `28.2 s → 26.3 s` (**`-6.9%`**, 100% deterministic, `192/192` `--no-default-features` neutrality).
  - Worst-case single-class tail (`t74.c4` cold CLI Kotlin decompile): `7.86 s → 5.24 s` (**`-33.3%`, 1.50× faster**).
- **Planning & indexing (`dexrs-decompile::plan`, `dexrs-kotlin::plan`)**
  - Accelerated `aliases::compute` (`~3×` faster) and `facts::compute` (`4.6×` faster), and fused 11 `runtime.rs` program sweeps into a single `ProgramScan` while preserving exact K01 census counts.
- **Re-lowering verifier (`dexrs-verify`, `dexrs-decompile::verifier`)**
  - Added `KotlinVerifyMethodIndex` (eliminating repeated 539k-method linear scans in `kotlin/expr.rs`), `UnitCanonCache`, dirty-tracked `indices_clean`, `u64` bitmask non-null dataflow, `compare_single_block`, and flat `HalfDom`.
  - Plumbed `stage_added_refs` through `KotlinVerifyInput` so `count_method_call_sites_in_program` and `find_other_field_reader` stay `O(|callers|)` via xrefs while remaining sound under `IrStage` plugins (`100%` mutation kills & negative tests preserved).
- **Pass driver & per-method tail latency (`dexrs-idioms`, `dexrs-kotlin`, `dexrs-decompile::finish`)**
  - Added monotonic `Plan::instance_id()` ABA-proof cache keys for `OverloadLease` and Kotlin `CacheLease`, `BreakIndex` + zero-clone precheck in `labels.rs`, faster `narrow`/`copies` passes, `PlacementIndex`, lazy fingerprinting in `Pass::run_tracking`, `enum_unboxing` subclass lookup, and multi-lambda `init` stubbing.
- **Stage D5 zero-dependency `cargo bench` suites (`dexrs-decompile::pipeline`, `dexrs-server::interactive`)**
  - Added `crates/dexrs-decompile/benches/pipeline.rs` and `crates/dexrs-server/benches/interactive.rs` (`harness = false`, staying strictly within the 4-crate dependency allowlist) with `DEXRS_APKS`, `--filter`, and `--iters` support (`docs/TESTING.md`, `docs/ROADMAP.md`).

## [0.3.1] - 2026-12-12

Wave 7 Kotlin/coroutine/Compose/`kotlinc` recovery (`95.2%` d8 / `94.1%` R8 fixture recompilation), **7.4× faster** Kotlin planning with cancellable background pre-planning, and opt-in eager background LSP export (`--export-all` / `exportAll` / `dexrs/exportAll`).

### Highlights

- **Interactive Kotlin plan speedup & background pre-planning**
  - Parallelized `dexrs_kotlin::languages` (`deps`, `Round 0` with deterministic fuel folding + sequential tail fallback, `compute_jvm_default_modes`, `compute_concat_modes`) with dense O(1) `ClassUnitMap`, cutting `languages` on the 145 MiB / 112,887-class `mobywatel` APK from `3,842 ms` to **`518 ms` (7.4× faster)**.
  - Replaced `BTreeSet`/`BTreeMap` empty-method wakeups in `plan/throws.rs` with a dense active-seed fixpoint (`ensure_planned` Kotlin `7.51 s → 3.44 s`, Java `3.03 s → 2.06 s`).
  - Added `plan_cancellable` / `languages_cancellable` wired to `ProjectActor::shutdown` for prompt exit, and enabled background `schedule_plan` on MCP open/startup to match LSP.
- **Wave 7 Kotlin, coroutines, Compose 1.8+, & `--kotlin-stripped` recovery**
  - **Stdlib idioms & `kotlinc 2.4.21` recompilation (`90.4% → 95.2%` d8, `90.0% → 94.1%` R8)**: recovered `buildList`/`buildMap`/`buildSet` (including `List.removeAt`), `Closeable.use` (`closeFinally`), `kotlin.Result` idioms (`getOrThrow`, `getOrDefault`, `getOrNull`, `exceptionOrNull`), `MapsKt.mapCapacity`, `ProgressionUtilKt.getProgressionLastElement`, `throwIndexOverflow`/`throwCountOverflow`, `KotlinNothingValueException` tail pruning, `uppercase(locale)`/`lowercase(locale)`, `kotlin.arrayOf`, `SequencesKt.sumOf*`, `Pair`/`Triple.copy`, and `@JvmName` facade calls — **0 `INVISIBLE_REFERENCE`**, **0 `DEPRECATION_ERROR`**, **100% V2 tier-1 pass & mutation kills**, and **0 execution diffs**.
  - **R8 & stripped coroutines**: recognized R8 1-arg `throw-ISE(String)` RBI outline helpers + dominating-block RBI strings (`ChatGPT` `dispatch default not RBI throw` `2,348 → 58`, `-97.5%`), labelless 0-suspension-point R8 `SuspendLambda`s (`636 → 37`), `ContinuationImpl` value-class/`Result`/`Nothing` boxing tails, R8-narrowed suspend return types, hoisted entry non-prologue instructions (`IR rebuild failed` `255 → 0`), and non-synthetic `$r8$lambda$` nested helpers (`morphe` isolated machine inversions `0 → 1,320/1,531 = 86.2%`).
  - **Stripped Kotlin & `<clinit>` (`--kotlin-stripped=auto`)**: single-creator unit joining for enclosing-stripped coroutine machines/lambdas/companions (`MMRL` `sl_outside` `605 → 10`, `ChatGPT` `443 → 23`), structural facade `<clinit>` folding, ctor-less `object` recovery, and stripped `$stable`/`Parcelable.CREATOR` handling (`KernelSU_Next` `49.3% → 60.3%`, `MMRL` `38.6% → 55.7%`, `ChatGPT` `38.1% → 52.2%+`, `hink` = `0`, `mobywatel` all 21 K01 census counts exact).
  - **Compose 1.8+**: global `shouldExecute` (`(ZI)Z`/`(IZ)Z`), `skipToGroupEnd`, `traceEventEnd`, `startDefaults`/`endDefaults`/`getDefaultsInvalid`, `endReplaceGroup`/`endMovableGroup` role resolution, R8 `If`-dispatched merged restart lambdas (`ChatGPT` `121 → 6`, `-95%`), shared `updateScope` Phi tails, R8-stripped `@Composable` arity-delta recovery, and `mobywatel` Compose refusal buckets cut `93–100%` with **0 Compose V2 rejections**.
- **Eager background LSP export (`--export-all` / `exportAll` / `dexrs/exportAll`)**
  - Added dedicated per-project background export worker (`dexrs-exp-<id>`) exporting all planned `.kt`/`.java` files into `srcRoot` in parallel without blocking fast-lane queries or evicting the interactive RAM LRU, with edit invalidation and prompt shutdown abort.
  - Exposed `srcRoot` on `ProjectSummary` and `export` progress on `dexrs/status`, added `dexrs lsp --export-all`, `initializationOptions.exportAll`, `workspace/didChangeConfiguration`, and `dexrs/exportAll`.
  - Silenced spurious `-32602` errors on non-project / unnamed buffer URIs for `documentSymbol`, `inlayHint`, `codeLens`, and `semanticTokens/full`.

## [0.3.0] - 2026-12-11

Major Kotlin & coroutine decompilation leap (Waves 4–6), opt-in metadata-stripped R8 Kotlin recovery (`--kotlin-stripped`), lightweight `resources.arsc` resolution across LSP and MCP, and **33–62% faster** batch decompilation with 100% byte-identical Java output.

### Highlights

- **Batch decompilation performance (33–62% faster, zero new dependencies, 100% deterministic)**
  - `dexrs-idioms`: zero-clone `rewrite_code` + borrow-free `UnitIndexTable`, fused `walk::count_and_nesting`, short-circuiting `walk::any_expr`/`any_stmt`, and 128-bit non-cryptographic `FastHash128` in `driver::fingerprints`.
  - `dexrs-kotlin`: precomputed per-package facade extension property map (eliminating `O(U × R × C)` full-program scans in `properties.rs`), Kotlin `OverloadCache`, single-`Cx` warm-`memo` reuse with `declared_epoch` and inline `FxHasher`, and zero-allocation `kotlin_builtin`.
  - `dexrs-verify`: lazy `Copy` `CanonProv`, zero-clone `canonicalise_kotlin_roles`, and `Program::instance_id()`-keyed `CanonCache`.
  - `dexrs-decompile`: fast throw-free bytecode/CFG summariser in `plan/throws.rs` (`plan` ~40% faster), longest-unit-first (LPT) scheduling, gated nested `par_iter()`, directory pre-creation, parallel Kotlin group assembly/writes, and direct `unit_path`.
  - Measured wall-clock speedups: 151 MB production APK (`mobywatel`) `kotlin_apk` `plan` `15.7 s → 9.5 s` (`-39.5%`), `export` `352.2 s → 134.1 s` (**`-61.9%`, 2.63× faster**); 6-thread CLI exports `-44.8%` (`mobywatel`), `-41.1%` (`deliveroo`), `-39.8%` (`inpost`), `-38.5%` (`mBank`), `-36.2%` (`app-debug`), `-32.9%` (`pass-base`), `-32.8%` (`KernelSU_Next` Java).
- **Multi-APK Kotlin, coroutine, & Compose 1.7+/1.8+ recovery (Waves 4–6)**
  - **Coroutines**: exact suspend return nullability (excluding `kotlin/Result` and nullable `@JvmInline value class` underlying types), `LocalDecl::origin` & cross-method provenance for folded lambdas, exact `KCall`/`KNew` `UseSite` operand slots, member-extension `kcall_params_of` fix, `kotlinx.coroutines` unintercepted `uCont` builder fix + `kotlinx-coroutines*`/`kotlin-stdlib` library-bytecode `(E6)` handling, R8-renamed `SpillingKt.nullOutSpilledVariable` / `DefaultConstructorMarker` / `k = 4` facade forwarders / `$DefaultImpls` / bridge overrides / subclass `access$` forwarders / local `suspend fun`s, value-class `unbox-impl` in `create()`, and strict V2 `canon_orig` / `absorbed_suspend_impl` / `$default` verification (`mobywatel` V2 `coroutine-exit-test` rejections `41 → 0`).
  - **Kotlin forms, `<clinit>`, & Compose 1.7+/1.8+**: `ExprKind::Spread` (`*arr` for vararg calls/constructors), `ExprKind::ComposeConsume` (`Composer.consume(L) → L.current`), strong-skipping compound `remember` invalidation tests, secondary `startReplaceableGroup`/`endReplaceableGroup`, `k = 3` Compose singleton holders with top-level D8 lambdas, R8-renamed `Companion` detection, `@Parcelize` `CREATOR` folding, enum `$VALUES` / `static final` `StaticGet` CSE / dead `EnumEntriesList` / single-value `<clinit>` diamonds, framework SAM detection (`program.framework()`), single-site anonymous-class K1 exemption, and `widen_uncasted_erased_locals`.
  - **Measured multi-APK recovery**:
    - `mobywatel`: Kotlin units `87.7% → 90.5%` (`21,364 / 23,620`), coroutines **`47.3% → 75.8%`** (`8,475 / 11,187`; `suspend_lambda` `82.6%`, `continuation` `57.0%`, `D3 = 0`).
    - `inpost`: Kotlin units `81.7% → 87.3%`, coroutines **`11.4% → 46.4%`** (`4.1×`).
    - `deliveroo`: Kotlin units `85.2% → 88.4%`, coroutines **`11.4% → 31.8%`** (`2.8×`).
    - `pass-base` (`95.3%`), `chatgpt` (`94.3%`), `mBank` (`92.1%`), `app-debug` (`91.3%` units, `2.6×` coroutines).
    - 20-set `kotlinc 2.4.21` recompilation: d8 **`76.3% → 90.4%`** (`397/439`), `.r8` **`76.1% → 90.0%`** (`395/439`); all 20 sets pass the 40% per-set bar; `100.0%` V2 tier-1 acceptance and `0` execution-equivalence diffs.
- **Opt-in metadata-stripped R8 Kotlin recovery (`--kotlin-stripped[=off|auto|all]`)**
  - Structural Kotlin candidate detection, pure-static `FileFacade` & structural `companion` recovery, metadata-free structural `suspend` inference + JVM-fallback `build_suspend_fun_decl`, metadata-free `@Composable` & `$default` folding, and R8 `RuntimeMap` hardening (partial `FunctionFamily` merge, renamed `CoroutineSingletons` / `Unit` fields, R8-shrunk Compose lambda factories, reversed `checkNotNull(String, Object)V`).
  - Zero candidates on Java APKs (`hink` = `0` under `off`/`auto`/`all`) and zero drift under default `--kotlin-stripped=off`, while recovering `766` Kotlin units on `KernelSU_Next`, `2,484` on `Proton Mail`, `3,707` on `Wise`, and `5,037` on `ChatGPT` (`2.6×`).
- **Lightweight `resources.arsc` resolution (`dexrs-server`, LSP, MCP tool #28)**
  - Zero-dependency hostile-safe `RES_TABLE_TYPE` parser (`arsc.rs`) supporting standard, `OFFSET16`, `SPARSE`, Android 13 `FLAG_COMPACT`, and feature-split `typeIdOffset`, lazily parsed on the compute lane without impacting Level-1 cold open (`5,538` entries on `hink`, `17,011` on `mobywatel` resolving `0x7f170007 → @xml/network_security_config`).
  - Wired into LSP hover & UTF-16 inlay hints for `0x7fXXXXXX` / decimal resource IDs, `dexrs/resolveResource`, `dexrs/searchResources`, `dexrs/manifest`, `dexrs/info`, MCP `get_apk_info`, and MCP tool #28 `resolve_resource`.

## [0.2.0] - 2026-12-10

Phase 5 (`D0–D6`): multi-project on-demand decompiler engine, persistent content-addressed disk cache, binary AXML decoder, Thompson NFA package filters, extended RE queries, ProGuard/Tiny v2/JOBF mappings, full LSP 3.17 server, MCP `2025-03-26` server, and shared multi-client daemon (`docs/DAEMON.md`).

### Highlights

- **Unified feature-gated server crate (`crates/dexrs-server`, Cargo feature `server`)**
  - Strictly layered above `dexrs-decompile` (stripped cleanly by `--no-default-features` with `192/192` fixtures byte-identical), `#![forbid(unsafe_code)]`, `#![deny(clippy::print_stdout)]`, MSRV 1.85, zero new external dependencies.
  - Multi-project stack-scoped actor engine (`ProjectManager`) with dedicated fast and compute lanes, immutable blob snapshots (never `mmap`ing live user-writable paths), LRU resident-project eviction with transparent reactivation, and atomic content-addressed `.dxu` / `.dxs` disk cache with `.active.<pid>` cross-process leases.
  - Persistent lockfile-merged `.dexrs-project.json` sidecar storing user renames (classes, fields, methods, parameters, locals), comments (classes, fields, methods, bytecode offsets), and package filters — shared live across editors and AI agents.
- **LSP 3.17 server (`dexrs lsp`)**
  - Full LSP 3.17 navigation, hover, `workspace/symbol` + `workspaceSymbol/resolve`, bounded `references`, call & type hierarchies, `semanticTokens/full`, inlay hints, code lenses, diagnostics, `prepareRename` / `rename` (both generic `WorkspaceEdit` and `dexrsReload: true` atomic disk reload), lazy `didOpen` materialization, and **27 `dexrs/*` extensions** (`dexrs/openProject`, `dexrs/smali`, `dexrs/fromSmali`, `dexrs/ir`, `dexrs/reconfigureBuffer`, `dexrs/manifest`, `dexrs/listPackages`, `dexrs/getFilters`/`setFilters`/`togglePreset`/`addExcludePackage`, `dexrs/searchStrings`, `dexrs/searchConstants`, `dexrs/findCalls`, `dexrs/findCallPath`, `dexrs/importMappings`/`exportMappings`, `dexrs/setComment`, etc.).
  - Live 1 s revision-tracked background `.dexrs-project.json` watcher proactively pushing `dexrs/buffersReloaded` (or `workspace/applyEdit` for generic clients) and `workspace/*/refresh` when external MCP or editor sessions commit edits.
- **MCP `2025-03-26` server (`dexrs mcp`)**
  - Stdio (newline-delimited JSON-RPC 2.0) and pure-std hardened loopback Streamable HTTP (`--http 127.0.0.1:<port>`, endpoint `/mcp`, `Host`/`Origin` validation, CSPRNG `Mcp-Session-Id`, optional `--allow-remote` + `--auth-token`).
  - **27 token-bounded tools** with MCP `2025-03-26` `ToolAnnotations` (`open_project`, `list_projects`, `close_project`, `get_apk_info`, `read_archive_entry`, `list_packages`, `list_classes`, `get_class_outline`, `decompile_class`, `decompile_method`, `disassemble_method`, `search_symbols`, `search_strings`, `search_constants`, `find_calls`, `find_call_path`, `get_xrefs`, `get_call_graph`, `get_type_hierarchy`, `find_fallbacks`, `get_edits`, `rename_symbol`, `set_comment`, `get_filters`, `set_filters`, `import_mappings`, `export_mappings`), `dexrs://` resources & templates, and `triage_apk` / `trace_method` prompts.
  - On-the-fly `target` (`java` | `kotlin`) switching on `decompile_class` and `decompile_method` without opening a second project.
- **Shared multi-client daemon (`dexrs serve`)**
  - Hosts one `Arc<ProjectManager>` across separate `0600` Unix sockets (inside a `0700` directory) and/or Streamable HTTP, with transparent `--connect <socket>` proxying from `dexrs lsp` and `dexrs mcp`.
- **High-leverage RE modules (`axml`, `filter`, `index_ext`, `mappings`)**
  - Zero-dependency binary `AndroidManifest.xml` & generic binary XML (AXML) decoder with UTF-16LE/UTF-8 string-pool offset-aliasing OOM caps, `RES_XML_RESOURCE_MAP_TYPE` resource-ID recovery, `launcher_activities`, `deep_links`, and automatic `string-decrypt.min-sdk` defaulting from manifest `minSdkVersion`.
  - Zero-dependency linear-time Thompson NFA regex engine (`<= 256 B` / `<= 512` states, zero ReDoS) powering per-package filters/presets (`android_libs`, `google_gms`, `kotlin_std`, `third_party`, `app_only`), dense `AllowedClassBitSet`, and `search_strings` `match_mode: "regex"`.
  - Lazy parallel `ConstantIndex` + `search_constants` (integers, unsigned 32-bit hex, ranges, floats, ALU literals, switch keys, `fill-array-data` & static byte arrays), pattern-based `find_calls` (defined & external framework methods), and bounded bidirectional BFS `find_call_path`.
  - ProGuard/R8 (two-pass reverse type mapping), Tiny v2, and JADX JOBF mapping import and round-trip export.
- **Interactive performance (measured on 144.7 MiB / 112,887-class / 539,184-method production APK)**
  - Level-1 cold open `1.70 s`, `search_symbols` `5.51 ms`, `list_packages` `2.38 ms`, `get_xrefs` `0.51 ms`, cold single-unit decompile median `2.81 ms`, warm RAM `0.018 ms`, warm `.dxu` `0.11 ms`, live `rename_symbol` (incremental `replan_aliases`) `44.74 ms`.

## [0.1.0] - 2026-12-09

First public release of `dexrs`, completing Phases 0–4 of [`docs/ROADMAP.md`](docs/ROADMAP.md).

### Highlights

- **Format, disassembly & program model (Phases 0–2)**
  - Zero-copy DEX `035–041` parser and APK/multidex container reader (`dexrs-insn`, `dexrs-format`, `dexrs-container`) with `#![forbid(unsafe_code)]` across library crates and only 4 external runtime dependencies (`memmap2`, `miniz_oxide`, `sha2`, `rayon`).
  - `baksmali`-exact smali disassembler (`dexrs-smali`) with opt-in DEX code-unit offset tags (`dexrs disasm --offsets`).
  - Cross-DEX symbol interning, class hierarchy, member resolution, reverse-reference index (`dexrs-model`), and JVM class-file / `android.jar` framework class-set reader (`dexrs-classfile`, `dexrs classset`).
  - Verified SSA IR lifter (`dexrs-lift`, `dexrs-ir`) with explicit exception edges, dominance frontiers, and bounded fuel budgets.
- **Java decompiler & readability (Phase 3, R1, E1, R2)**
  - Constraint-based type inference (`dexrs-types`), region-based control-flow structuring (`dexrs-structure`), language-neutral typed AST with source maps (`dexrs-ast`), and javac/d8/R8 idiom recovery (`dexrs-idioms`).
  - Exact control-flow readability passes (`R2`: `multi-catch`, jump-to-return, nested condition folding, return sinking, `else-if` chains, inverted guards, declaration narrowing, widened `for` init).
  - Explicit fallback tiers (`expr → stmt → IR listing → smali`) plus separate `tiers.hollowed` accounting for proven packer-hollowed / ART-verifier-rejected bodies (`0.079%` plain Java fallback rate across 321 packer/obfuscation APKs).
  - Deterministic parallel export (`dexrs export`, byte-identical at 1 vs 16 threads) with interactive stderr progress (`--no-progress`) and machine-readable `--progress=json`.
- **Zero-overhead plugin architecture & first-party plugins (`dexrs-plugin`, `dexrs-deobf`, `dexrs-naming`)**
  - Compile-time feature-gated plugins with byte-identical neutrality when disabled or compiled out (`--no-default-features`).
  - `string-decrypt` (`dexrs-deobf`): fuel-bounded static constant/array evaluator, emulated JDK/JCE decryption (`Cipher`, `Mac`, `MessageDigest`, `Base64`, `BigInteger`) with optional isolated JVM helper, and reflective call/field de-indirection.
  - `smart-naming` (`dexrs-naming`): hierarchy-aware variable, field, class, and accessor naming.
- **Navigation index (`N1`)**
  - Opt-in `dexrs export --nav` emitting `nav.jsonl` v1 with exact UTF-16 identifier spans, resolved targets, per-method tiers, rename provenance, and string-decrypt fold records (zero overhead when off).
- **First-class Kotlin decompilation & coroutine/Compose recovery (Phase 4: `K0–K5`)**
  - `kotlin.Metadata` protobuf decoder and structural R8-obfuscation-resilient Kotlin runtime role resolver (`dexrs-kotlin`).
  - Recovery of `data class`, `object`, `companion`, properties, `by` delegation, default arguments, `when`, string templates, null-safety, lambdas, function references, and Jetpack Compose boilerplate (`remember`, `key`, singleton holders, `$stable`, restart/replace groups).
  - Coroutine state-machine inversion back to `suspend fun` and suspend lambdas (including loops, `try/catch`, `suspendCoroutine`, `suspendCancellableCoroutine`, and `suspendCoroutineUninterceptedOrReturn`) plus 4 R8 inversions (merged continuations, outlines, enum unboxing, inlined accessors).
  - `76.3%` d8 / `76.1%` R8 Kotlin fixture method recompilation under `kotlinc 2.4.21` with `0` execution-equivalence diffs.
- **Java & Kotlin re-lowering equivalence verifier (Phase 4: `V1`, `V2`)**
  - Independent AST → SSA re-lowering, canonicalisation, and simulation-based equivalence checking (`--verify off|report|enforce`, defaulting to `off` for Java and `enforce` for Kotlin).
  - `100.0%` tier-1 acceptance on all Java (`1,733/1,733`) and Kotlin (`333/333` d8, `360/360` R8, `23/23` Compose with `20` `AcceptedCanonical`) fixtures, `16/16` negative coroutine/Compose soundness checks, and `1,886/1,886` (`100%`) mutation-test kills (`1,261` Java + `625` Kotlin).
- **Development process documentation**
  - [`docs/PROCESS.md`](docs/PROCESS.md) and [`docs/process/`](docs/process/README.md) document the multi-agent orchestration loop, blind review schemas, oracle gates, wins, and losses.

### Planned next (Phase 5)

- Persistent content-addressed cache daemon
- On-demand LSP and MCP transports
- Persistent user renames, type overrides, and comments
- Per-method latency tuning (`<= 200 ms` budget) and `cargo bench` tracking
