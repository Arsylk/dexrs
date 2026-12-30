# `dexrs-vm` — Fuel-Bounded DEX Execution Kernel & Deobfuscation Sandbox

This document is the architectural contract for `crates/dexrs-vm`, its `dexrs-plugin` host traits, `tools/jdkhelper` Protocol v2, the `cfg-deobf` IR stage, `dexrs eval`, and `dexrs-server`'s `eval_method` / `dexrs/eval` integrations.

## 1. Crate Boundaries & Dependency Rules

`dexrs-vm` lives strictly between `dexrs-plugin` and the plugin/CLI crates (`docs/ARCHITECTURE.md` §2):

```text
dexrs (bin)          CLI (`dexrs eval`), `jdkhelper` process host (Protocol v1 + v2),
                     wires `EvalService` into `dexrs-server` hooks
  ├── dexrs-server   optional feature `server`: MCP `eval_method` + LSP `dexrs/eval`
  │                  via `dexrs_plugin::EvalService` (NO dep on `dexrs-vm` or `dexrs-deobf`)
  ├── dexrs-deobf    optional features `string-decrypt` / `cfg-deobf`:
  │                  `string-decrypt` & `cfg-deobf` IrStages over `dexrs-vm` (`PureFold`)
  └── dexrs-vm       pure-Rust fuel-bounded SSA DEX execution kernel
                     Deps: `dexrs-model`, `dexrs-ir`, `dexrs-plugin`, `sha2`, `miniz_oxide` ONLY
```

Hard invariants:
- `#![forbid(unsafe_code)]`, `#![deny(clippy::print_stdout)]`, MSRV 1.85, zero new external crates.
- `dexrs-vm` **never** spawns processes, opens sockets, or depends on `dexrs-decompile`, `dexrs-lift`, or `dexrs-server`. In `EvalMode::PureFold` it performs zero host filesystem I/O; in `EvalMode::Sandbox`, `SandboxVfs` stays strictly in-memory unless the caller explicitly attaches a confined `0700` `vfs_rw_root` directory (for two-process `tmpfs` VFS sharing with `runidbg`), with path-traversal and symlink checks enforced on every access.
- `--no-default-features` strips `dexrs-vm`, `dexrs-deobf`, `dexrs-naming`, and `dexrs-server` completely with `192/192` fixture neutrality preserved.

## 2. Two-Mode Execution Policy (`EvalMode`)

`dexrs-vm` enforces a hard policy split between automatic decompilation folding and interactive user-invoked evaluation:

| Aspect | `EvalMode::PureFold` | `EvalMode::Sandbox` |
|---|---|---|
| Consumers | `dexrs-deobf` (`string-decrypt`, `cfg-deobf`) | `dexrs eval`, MCP `eval_method`, LSP `dexrs/eval` |
| Soundness | Strict: every folded result must agree with Android `[min-sdk, max-sdk]` | Interactive RE: user args, mocks, APK metadata permitted |
| Exceptions / `try-catch` | Deterministic in-DEX throws & deterministic JDK exceptions (`NPE`, `AIOOBE`, `CCE`, `IAE`, `NFE`, `NegativeArraySize`, `ArithmeticException`, `StringIndexOutOfBounds`); API-divergent throws refuse | Full unwinding into matching `ir.try_ranges` handlers via `Program::is_subtype`, returning uncaught exception class/message/stack trace |
| `getStackTrace()` | Sandbox-only (`allow_synthetic_stack_trace: false` in `PureFold`; `Thread.getStackTrace()` / `Throwable.getStackTrace()` refuse unless an explicit caller frame is supplied) | Full synthetic call stack with optional `EvalRequest::caller` override |
| Static fields / `<clinit>` | `StaticStore::ImmutableFacts` (pre-scanned pure facts + `<clinit>` simulation overlay) | `StaticStore::LazyMutable` (JVMS lazy `<clinit>` on first access, isolated per sandbox run) |
| JVM delegate | Protocol v1 (`JdkOracle`, stateless, pure, reply-cached) | Protocol v2 (`JdkSession`, session-scoped `RemoteObj(u64)` handles, dropped on close) |
| APK context & mocks | Existing `platform.rs` / `min-sdk` pure constants only | Optional read-only `EvalApkContext` (`package_name`, `version_code`, `string_resource`, `read_asset`) + user `--mock` stubs |

## 3. `dexrs-plugin` Host Traits (Additive, Backward-Compatible)

All existing `JdkOracle` (Protocol v1) types remain unchanged. `dexrs-plugin` adds:

1. **Protocol v2 session delegate (`JdkSession`)**:
   - `SessionValue`: `Wire(WireValue)` or `Handle { id: u64, class: Box<str> }`.
   - `SessionCall { member: MemberRef, receiver: Option<SessionValue>, args: Vec<SessionValue> }`.
   - `SessionReply`: `Value(SessionValue)` | `Void` | `Threw { class: Box<str>, message: Option<Box<str>> }` | `Refused(Box<str>)`.
   - `JdkSession`: `open_session()`, `call(session, &SessionCall)`, `close_session(session)`.
2. **Server-neutral evaluation bridge (`EvalService`)**:
   - `EvalRequest { method, args, mocks, max_fuel, max_depth, use_jdk_helper, trace_calls, caller }` (`max_depth` bounded by `MAX_EVAL_DEPTH = 64` / `dexrs_vm::MAX_SANDBOX_DEPTH = 64`).
   - `EvalApkContext` trait methods: `package_name(&self) -> Option<&str>`, `version_code(&self) -> Option<i64>`, `string_resource(&self, res_id: u32) -> Option<String>`, `resource_entry(&self, res_id: u32) -> Option<EvalResourceEntry>` (package, type, name and value of any resource, for `Resources.getResourceName`, `getBoolean`, `getInteger`), `read_asset(&self, path: &str) -> Option<Vec<u8>>`, `manifest_components(&self) -> Vec<EvalManifestComponent>`, `application_meta_data(&self) -> Vec<(String, EvalMetaValue)>` and `application_icon(&self) -> Option<u32>` (what `PackageManager.getServiceInfo` and its siblings, `ApplicationInfo.metaData` and `ApplicationInfo.icon` answer from).
   - `EvalResponse { status, value, threw_class, threw_message, stack_trace, refusal, trace, mutated_statics, fuel_used }`.
   - `EvalService::eval_method(program, lift, apk_ctx, &EvalRequest) -> EvalResponse`.
   - `dexrs-server::HookFactory::eval_service(&self) -> Option<&dyn EvalService>` (defaulting to `None`).
   - Synthetic `Thread.getStackTrace()` / `Throwable.getStackTrace()` frames are Sandbox-only (enabled via `EvalMode::Sandbox`, with optional `EvalRequest::caller` frame prepended).

## 4. `tools/jdkhelper` Protocol v2 & Security Boundary

Protocol v1 (`hello`, `self-test`, `call`) is unchanged. Protocol v2 adds three framed JSON operations:
- `{"id": n, "op": "session_open", "api": {"min": .., "max": ..}}` → `{"id": n, "session": s}`
- `{"id": n, "op": "session_call", "session": s, "class": .., "name": .., "descriptor": .., "receiver": <SessionValue|null>, "args": [<SessionValue>, ..]}` → `{"id": n, ...SessionReply}`
- `{"id": n, "op": "session_close", "session": s}` → `{"id": n, "closed": true}`

Hard security boundary enforced inside `Whitelist.java`:
- **Never allowed**: `java.io.File`, `java.nio.file.*`, `java.net.*`, `java.lang.Runtime`/`Process*`, `java.lang.ClassLoader`/`MethodHandles`, `javax.script.*`, `setAccessible(true)`, arbitrary reflection.
- **Additional pure in-memory families for v2** (all public members of public classes, checked in `Whitelist.java`):
  - `IO_MEM`: `ByteArrayInputStream`, `ByteArrayOutputStream`, `DataInputStream`, `DataOutputStream`, `InputStreamReader`, `OutputStreamWriter`, `BufferedReader`, `StringReader`, `StringWriter`
  - `ZIP`: `Inflater`, `Deflater`, `GZIPInputStream`, `GZIPOutputStream`, `InflaterInputStream`, `DeflaterOutputStream`, `ZipInputStream`, `CRC32`, `Adler32`
  - `CRYPTO_EXT`: stateful `Cipher` (`init`/`update`/`doFinal`), `Mac`, `MessageDigest`, `SecretKeyFactory`, `KeyFactory`, `PBEKeySpec`, `GCMParameterSpec`, `X509EncodedKeySpec`, `PKCS8EncodedKeySpec`
  - `COLLECTIONS`: `ArrayList`, `LinkedList`, `HashMap`, `LinkedHashMap`, `TreeMap`, `HashSet`, `LinkedHashSet`, `BitSet`, `ArrayDeque`
- **What still runs there.** In `EvalMode::Sandbox` the registry (§8) answers for every stream, `java.util.zip`, `Cipher`/`Mac`/`SecretKeyFactory`, collection, NIO buffer and concurrency class in Rust, so a call crosses to the helper only for what Rust does not have: `BigInteger`/`BigDecimal` arithmetic, RSA and other public-key algorithms, `java.util.regex`, and date and number formatting. `--no-jdk-helper` therefore covers most packers.
- **`java.lang.Math` transcendentals.** The 18 methods of `MATH_TRANSCENDENTALS` (`pow`, `exp`, `log`, `hypot`, `sin`, ...) get `StrictMath`'s value in the sandbox. A device may give a value that differs from it, normally by no more than one ulp; that bound is not confirmed for ART (`docs/DEOBF.md` §3.6, P15). `EvalMode::PureFold` therefore still refuses them, and the helper refuses a request that names `java.lang.Math` itself. `pow` of integral arguments with a representable result is exact, runs in Rust and needs no helper.
- **`float` and `double` as text.** `Float.toString`, `Double.toString` and what is defined through them (`String.valueOf`, `StringBuilder.append` and `insert`, `Arrays.toString`, a boxed value's `toString`) give the shortest digits that read back as the same value, in Java's layout. This runs in Rust (`jdk/floats.rs::decimal_text`), in the sandbox only. A device may print other last digits for some values, as ART's algorithm is not known to agree (`docs/DEOBF.md` §3.6, P14), so `EvalMode::PureFold` still refuses all of them.
- **Constants.** `ZERO`, `ONE` and `TEN` of `BigInteger` and `BigDecimal` are objects of the helper session, the same one at each read. Without the helper they are unknown values.
- **Hard helper caps**: `MAX_SESSIONS = 4`, `MAX_HANDLES_PER_SESSION = 256`, `MAX_SESSION_BYTES = 128 MiB`, `2^24` elements per value, per-call deadline `5 s`, fixed `-Xmx` heap.

## 5. `cfg-deobf` IR Stage (`dexrs-deobf::cfg`)

Opt-in plugin `cfg-deobf` (Cargo feature `cfg-deobf` in `default`, sharing `dexrs-deobf`):
- **Standalone**: `--plugins cfg-deobf` runs control-flow deobfuscation alone.
- **Composable**: `--plugins string-decrypt,cfg-deobf` runs `cfg-deobf` + `string-decrypt` + post-pass `cfg-deobf` inside a single `IrStage` (preserving `HookSet`'s single-`IrStage` contract).
- **Passes (fuel-bounded, deterministic, verified by `dexrs-verify`)**:
  1. **Opaque predicate & constant-branch folding (`cfg/opaque.rs`)**: folds constant / algebraically tautological `If` and `Switch` terminators (wrapping-sound `KnownBits32`/`KnownBits64`, whole-program `StaticIntRange`, 2-counter `StaticKind::Parity`, MBA `(x & y) + (x | y)`, constant-folded pure expressions via `dexrs-vm`) into unconditional `Goto`s, pruning unreachable blocks and trimming phi predecessors cleanly.
  2. **Dead-junk field-arithmetic slicing (`cfg/junk_fields.rs`)**: verifier-gated removal of provably unobservable static (`StaticKind::Junk` / `StaticKind::Parity`) and non-`volatile` private primitive instance field writes (such as DexGuard `% 128` counters and `Hmeatoyster` junk fields) plus their dead pure arithmetic feeders.
  3. **Switch-dispatcher state-machine unflattening (`cfg/unflatten.rs`)**: detects OLLVM/DexGuard/NP Manager flattened dispatcher loops (including `StrConst` phi bridges), rewrites direct constant-state transitions to jump directly to the target case block, and contracts dead dispatcher blocks while preserving exception handlers and SSA invariants (`is_reducible` + `dexrs_ir::verify()`).

## 6. Headless Sandbox Capabilities (`EvalMode::Sandbox`, Waves 11–16)

Strictly isolated from `EvalMode::PureFold` (zero impact on automatic decompilation):

- **Non-mutating overlays & method wiring:** `--overlay <file.dex|file.java>` / `overlays` + `--wire <target>=<replacement>` / `wires` + built-in `Ldexrs/Vm;` bridge intrinsics (`callStatic`, `callVirtual`, `callDirect`, `newInstance`, `getStatic`/`setStatic`, `getField`/`setField`), with isolated `javac --release 11` + `d8` compilation in exclusive mode-`0700` temp dirs.
- **In-memory VFS, pure-Rust `ZipFile`, & dynamic stage-2 DEX capture:** `SandboxVfs` (`1024` files / `256 MiB` cap, `/data/data/<pkg>` ↔ `/data/user/0/<pkg>`), pure-Rust `ZipFile`/`ZipEntry` (`miniz_oxide`), `InMemoryDexClassLoader`/`DexClassLoader`/`PathClassLoader`/`DexFile` artifact capture, with the hidden `DexFile(ByteBuffer[], ClassLoader, DexPathList.Element[])` native code calls (`--dump-artifacts`, `captured_artifacts`), and one-command `dexrs unpack <apk> -o <dir>`.
- **Empirical Android Packer SDK (`android_packer_sdk.rs` & `android_sandbox.rs`):** live ART `ClassLoader` → `DexPathList` → `DexFile` graph, `ActivityThread`/`LoadedApk`/`ContextImpl`/`PackageManager`/`SigningInfo` (real v1/v2/v3 APK certs), `Resources.getIdentifier` (`O(log n)` `ResourceTable::lookup_identifier`), `AssetManager`, `DeviceProfile` (`pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`), pure-Rust collections (`HashMap`/`LinkedHashMap`/`HashSet`/`LinkedList`/`ArrayMap`/`SparseArray`), and offline C2/DNS/Socket/`Runtime.exec`/`ProcessBuilder` sinks (`captured_events`, `--mock-http`, `--capture-call`).
- **Bidirectional DEX ↔ ARM64 `.so` co-emulation (`--runidbg` / `RunidbgBridge`):** zero-`unsafe` FIFO bridge (`0600` FIFOs in `0700` workspace) to `runidbg-cli` supporting `RegisterNatives`/`Java_*`, re-entrant ARM64 → DEX JNI callbacks (including `ContextImpl`/`LoadedApk`/`DexFile` field parity), `base.apk` VFS mounting, and post-call SIMD guest-heap DEX (`dex\n035`–`041`) extraction.
- **Persistent multi-turn sessions (`EvalSessionPool`):** MCP `eval_session_{open,call,close}` and LSP `dexrs/evalSession{Open,Call,Close}` backed by bounded worker threads (max 8 sessions, 10-min idle reap, disabled on remote HTTP).

## 7. `ClassRegistry`, Unified `tmpfs` VFS, & Scripted Sessions (`v0.9.0`)

- **Single-source-of-truth `ClassRegistry` (`crates/dexrs-vm/src/registry/`):** every framework class is defined once as a `ClassDef` with the `class!` macro (§8), automatically driving `new-instance` constructibility, transitive `instance-of`/`check-cast`/`Class.getSuperclass()`, constructors, static/instance methods, static/instance fields, and `dexrs vm classes [--filter <pat>] [--all] [--json]` introspection (`--all` also surfaces the full `jdk::table` pure-Rust/helper/reflection catalog).
- **Guarded scalar arithmetic fast path (`crates/dexrs-vm/src/eval/fast_arith.rs`):** catch-free (`ir.meta.tries.is_empty()`) pure scalar/array loops compile to compact register-level bytecode with identical fuel and overflow/div-by-zero semantics.
- **Unified two-process `tmpfs` VFS (`SandboxPolicy::vfs_rw_root` ↔ `runidbg` `mountRoot`):** when `--runidbg` or `--script` is active, `dexrs` creates an exclusive `0700` `/dev/shm` `tmpfs` `rootfs/` mounted by both `SandboxVfs` and the separate `runidbg-cli` process with matching `/data/data/<pkg>` → `/data/user/0/<pkg>` canonicalization, synchronized whiteouts (`hide`, dropped on both sides when either creates the path again), `rename(2)` semantics for `File.renameTo`, and open-FD snapshot tracking (`Os.dup`/`Os.remove`/`/proc/self/fd/N`).
- **Composable presets & declarative scenarios (`dexrs-plugin::expand_eval_presets`):** shared single source of truth for `clean-device`, `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`, and `dexguard` across CLI (`--preset`), TOML (`--config`), JS (`vfs.preset`), MCP, and LSP, alongside wildcard mocks (`io.sentry.**=noop`), `--vfs`, `--pkg`, and inline `--java` probes.
- **Unified single-file JS sessions (`--script <solve.js>`, `docs/dexrs-session.d.ts`):** supported on both `dexrs eval` and `dexrs unpack`, exposing `vfs`, `dex` (`mock`, `wire`, live `SandboxHookHost` `hook`, `call`/`tryCall`, `unpack`, `artifacts`, `reloadStage2`), and `native` (`onLoad`, `onAfterLoad`, `load`, `importReplace`, `importHook`, `scanDex`). `dex.reloadStage2()` rebuilds `Program`/`SandboxSession` over unpacked/VFS/guest-memory DEX payloads while keeping `runidbg`, `tmpfs` VFS, mocks, wires, presets, and hooks live.

## 8. Framework Classes in the Registry (`v0.10.0`)

A framework class is one `class!` block in the module of its family, and nothing else: the block gives its superclass and interfaces, constructors, static and instance fields, and methods, and `ClassRegistry` derives the rest (§7). `registry/types.rs` holds one hierarchy row for each class that has no members there yet. A class has exactly one definition.

| Module | Classes |
|---|---|
| `io_in`, `io_out`, `io_text` | `InputStream`, `OutputStream`, `Reader` and `Writer` families, with `Data*`, `Buffered*`, `Pushback*`, `Sequence*`, `Checked*`, `Digest*`, `Cipher*`, `Print*` |
| `zip` | `Inflater`, `Deflater`, `GZIP*`, `Zip*Stream`, `ZipEntry` over the resumable inflater in `jdk/inflate.rs` |
| `crypto` | `Cipher` (AES, DES, DESede, RC4; ECB, CBC, CTR, CFB, OFB, GCM), `Mac`, `SecretKeyFactory`, `KeyGenerator`, key and parameter specs, over `jdk/cipher.rs` |
| `nio` | the seven typed buffers, their views, `CharBuffer` as a `CharSequence`, `FileChannel.MapMode` |
| `collections`, `maps` | lists, deques, sets, `PriorityQueue`, maps, `Collections`, `Arrays`, with the JDK's iteration order, load factors and fail-fast iterators |
| `concurrent`, `thread`, `timer` | executors, futures, latches, locks, atomics, `ThreadLocalRandom`, `Thread`, `HandlerThread`, `Looper`, `Handler`, `Message`, `Messenger`, `LockSupport`, `Timer`, `TimerTask` |
| `accounts` | `Account`, `AccountManager` with a store that starts empty. The app may manage accounts of every type, as if it had the authenticator for each, but no authenticator runs: `blockingGetAuthToken` without a stored token gives `null`, `getAuthToken` is refused, `removeAccount` always succeeds. An `AccountManagerCallback` is refused |
| `files`, `os`, `scanner` | `java.nio.file.Files`, `android.system.Os` with `OsConstants`, `Process`, `UserHandle`, `Binder`, `Scanner` over lines, whitespace and fixed delimiters |
| `text`, `timezone`, `clock` | `Date`, `Instant` (its numbers, its text and its ISO date in UTC), `Clock` (without `offset` and `tick`), `ZoneId` (its id, no rules), `SimpleDateFormat` (formatting only), `TimeZone` |
| `uri` | `android.net.Uri` and `Uri.Builder` with Android's encoding and parsing. A `Uri` is its text: `build()` refuses the few parts the text would read back differently, such as an empty query or a path that starts with `//` without an authority |
| `net` | `URLEncoder.encode` and `URLDecoder.decode` with a charset name or the default UTF-8. The overloads with a `Charset` are not modelled |
| `factories` | `SocketFactory`, `SSLSocketFactory`, `SSLContext`, `TrustManagerFactory`, `X509TrustManagerExtensions` and `ProxySelector` as objects with a class, an identity and a life cycle. There is no TLS (see below) |
| `service_loader` | `java.util.ServiceLoader` over the `META-INF/services` files of the APK, without `stream` and `findFirst` |
| `stream` | `Stream` over object arrays and the modelled collections, lazy and with early stops, `Collectors.toList` and `toSet`, `Optional`. The primitive streams, `sorted`, `distinct`, `flatMap`, `reduce` and an app's own `Collector` are refused, and so is `stream()` of an app class that implements `Collection` without a framework superclass. `count()` skips the `map` functions of a stream that knows its size, as Android does from API 34 on, at every API level |
| `sqlite` | `SQLiteOpenHelper` with its callbacks and versions, `SQLiteDatabase` with transactions. Changes to data are accepted and not run, reading a cursor is refused |
| `json` | `android.util.JsonWriter` over any `Writer` |
| `sun_misc` | `sun.misc.Unsafe`: `allocateInstance`, field and array offsets, `int`, `long`, `boolean` and object access |
| `throwable`, `lang`, `builtins`, `android` | exceptions, `Locale`, `Enum`, `RoundingMode`, `Currency`, `Collator`, `ThreadLocal`, `Character`, small classes, `File` and `DexPathList` factories |

**Lookup order.** Calls, reflection and JNI find the members of these classes in the same way, whatever order the definitions come in:

1. An app's own override, mocks, wires and hooks come before the registry, as for every framework call.
2. An instance method is looked up on the class, then on its superclasses, then on their interfaces. An interface's method hides that of its superinterfaces. If unrelated interfaces declare the same method and no class does, there is no answer, and the call is refused.
3. A static method is looked up on the class and its superclasses, never on interfaces.
4. `getMethod` names no return type. Of methods that differ only in that, it gives the one with the most specific type.
5. A constructor belongs to its own class. One the class does not declare is refused, also when a superclass has it or a JVM helper runs. An abstract class cannot be allocated, but an app's subclass may call its constructors.

Building the registry rejects a class or member that is defined twice, a cycle in the hierarchy, and a class listed as an interface. `LEGACY_CTORS` in `registry/types.rs` lists the constructors whose models are still in `android_sandbox` and `android_packer_sdk`.

**Identity of boxes.** In a session `valueOf`, autoboxing and reflection give one object for each value Android caches: -128 to 127 for `Integer`, `Long`, `Short` and `Byte`, 0 to 127 for `Character`, and both values of `Boolean`. `new Integer(5)` and every other box is an object of its own, so `==` has an answer. A box that came in as a value, such as an argument, a mock's result or one from the JVM helper, does not say which object it was: `==` with an equal box is refused. Exact folds have no such cache and refuse to compare boxes (`docs/DEOBF.md` §6.4).

The annotations of an app's classes, fields, methods and constructors are read from the DEX file (`eval/annotations.rs`). An annotation object is an instance of its annotation type that answers each element from the file or its default; `getClass()` of one, a `Proxy` on a device, is refused.

A lookup of a constructor, method or field on an app's class throws `NoSuchMethodException` or `NoSuchFieldException` when the class does not have it. If a public method may be a hidden one of a framework superclass, the lookup is in `missing_env` too. A framework class may have hidden constructors the class set does not list. A lookup of one gives a handle if the registry declares it. If not, it is refused and in `missing_env` for a class of the registry, and with a JVM helper gives a handle for any other class, where running it decides. `getConstructors` and `getDeclaredConstructors` of a framework class are empty. `Class.getSuperclass()` answers from the DEX file, then the class set, then the registry. `Class.getInterfaces()` answers from the first two and refuses a class only the registry has, which does not tell interfaces from other supertypes. The interfaces of an app's class are in declared order; those of a framework class are sorted by simple name, as the SDK's `android.jar` lists them.

Generic types (`eval/generics.rs`) come from the `Signature` annotations of the DEX files and the signatures of the class set, read with the parser of `dexrs-types`. `Field.getGenericType()`, the `getGeneric*` members of `Class`, `Method` and `Constructor` and `getTypeParameters()` give `ParameterizedType`, `GenericArrayType`, `WildcardType` and `TypeVariable` objects, and plain classes where there is no signature. They behave as Android's `libcore.reflect` classes, not the JDK's: a type without arguments of its own is its class, and an array in a signature is a `GenericArrayType` even for `String[]`. A class a signature names that is not there throws `TypeNotPresentException` when it is asked for, and is in `missing_env`. A malformed signature is refused, and so are the generic types of a framework method the program has no reference to.

`sun.misc.Unsafe` has offsets that are no addresses: one 8-byte slot for each instance field the app declares, superclass first, and ART's layout for arrays. An access that is not exactly one field or element of its type is refused, and so are `allocateInstance` and `objectFieldOffset` for framework classes. Two things differ from a device: `getUnsafe()` gives the object to an app's class, which gets a `SecurityException` on Android, and `ensureClassInitialized` exists and does nothing.

`Resources.getSystem()` gives the device's configuration and screen. Its members that read resources are refused, as the framework's own resources are not available. A `Configuration` has the device's locale until `setLocale`, whatever `Locale.setDefault` set, and one from `new Configuration()` has none. `Context.createConfigurationContext()` gives a new context whose resources have the device's configuration with the locale and layout direction of the given one, copied at the call. Strings do not follow that locale: an `EvalApkContext` gives one value for each resource.

`Resources.getString(int, Object...)` and `Context.getString(int, Object...)` give the text to `String.format` with the locale of the resources' configuration, not `Locale.getDefault()`. `String.format` runs in Rust (`jdk/strings.rs`) and refuses what it does not know for the locale: `%d` needs a language with ASCII digits, `%f` a known decimal separator. `%f` runs in the sandbox only and rounds the shortest decimal digits half up, as Java does. The `,` and `(` flags, `%e`, `%g`, `%a`, dates and arguments that could be `Formattable` (an app's own objects) are refused. A bad format throws the `IllegalFormatException` subclass Android throws. `getQuantityString` is not modelled, as `EvalApkContext` has no plurals.

A class `java.lang.reflect.Proxy` makes (`eval/proxy.rs`) is named `$Proxy0` and so on, in the package of an interface that is not public. There is one for each list of interfaces, whatever the class loader. Every interface call, default methods included, runs the handler's `invoke` with ART's rules: the `Method` is the same object each time and that of the most specific interface, a method without parameters gives a `null` array, a returned box is unboxed and widened, and a checked exception the method does not declare is wrapped in `UndeclaredThrowableException`. `equals`, `hashCode` and `toString` come with the `Method` of `Object`. The handler cannot block, as no framework callback can. A lookup of the proxy class's own members, its constructor for example, is not modelled, and `equals` and `hashCode` of a `Method` are refused, so a handler that uses one as a map key stops.

`ServiceLoader` reads `META-INF/services/<service>` from the APK and behaves as Android's class from API 34 on, at every API level: `hasNext()` finds the next class and its public constructor, `next()` runs the constructor, and `next()` throws the `ServiceConfigurationError` of a bad file, class or constructor. Provider classes are loaded through the given class loader, but service files inside a payload's own archive are not read. A `null` loader and `loadInstalled` give no providers, as the loaders they mean do not see the APK. Without an APK the lookup is refused.

HTTP clients collect socket factories, an `SSLContext` and the platform's trust manager when they are made, long before they connect. `registry/factories.rs` gives them these objects with the classes Android has (`com.android.org.conscrypt.OpenSSLSocketFactoryImpl`, `android.security.net.config.RootTrustManager`) and the checks of their life cycle: an `SSLContext` without `init` has no factory, and the default one refuses `init`. The defaults are one object for each session, `SSLContext.getSocketFactory()` makes a new one for each call. **dexrs implements no TLS.** `createSocket`, the certificate checks, cipher suites, `getAcceptedIssuers`, `ProxySelector.select` and a `TrustManagerFactory` over an app's `KeyStore` are refused, so nothing here ever looks like a connection or a certificate that was checked.

A `Timer` has one thread of the scheduler below, which ends with `cancel()` or with an exception a task lets through. A task whose time has come runs at once, as a started thread does. Any other waits until the clock gets there, which needs every thread to wait: unlike a delayed `Handler` message or executor task, it never moves the clock by itself, so a timeout that is cancelled in time does not fire. A periodic task ends with the fuel if nothing else ends it.

Rules every model follows:

- **State lives where Java keeps it.** A filter stream reads through the stream it wraps, a buffer view and `ByteBuffer.wrap(array)` share the array, and a map view reads the map. Copying state into a wrapper diverges from Java as soon as both are used.
- **Calls are virtual.** `Evaluator::java_call` runs the program's override first, then the model. A program subclass of `InputStream` or `HashMap` behaves inside `BufferedInputStream` or `putAll` as it does on a device, and calls the same members the JDK calls.
- **Exceptions carry libcore's class and message**, and are thrown in the order the original checks its arguments.
- **No model touches `EvalMode::PureFold`.** The registry is consulted in the sandbox only; the strict `jdk/` table stays the only source of folds.
- **Refuse rather than guess.** An unknown algorithm, charset or flag goes to the JVM helper or refuses.

The sandbox runs one guest thread at a time. Each Java thread has a stack of bytecode frames and its own `ThreadLocal` values. A newly started worker gets a turn immediately and can park on a monitor, latch, queue, join or timer. When another thread can run, the interpreter yields after 2,000 instructions. An idle scheduler advances the virtual clock to the next deadline. If no thread or timer can make progress, the refusal lists blocked threads and their wait reasons.

A thread interrupted during `Object.wait()` reacquires its monitor at the original hold count before receiving `InterruptedException`. Contended `ReentrantLock.lock()` keeps waiting on interrupt, while `lockInterruptibly()` can wake and throw.

Returning from the root method ends that evaluation. A persistent session can resume pending workers on a later call. Nested Rust framework callbacks and synchronous JNI callbacks cannot suspend an arbitrary Java stack. File locks still assume a single process.

An app's `Application` is bound as `LoadedApk.makeApplication` does: `attachBaseContext` gets a `ContextImpl`, which is no `ContextWrapper`, and `ActivityThread`, `LoadedApk` and `getApplicationContext()`, also of an `Activity` or `Service`, answer with the app's own instance. It is the context of a `ContentProvider` too, which has none in its constructor, as on a device. `ActivityThread.mInitialApplication` stays null until `attachBaseContext` has returned, as on a device. `Application.attach(Context)`, which packers call by reflection to start the app they carry, runs that app's `attachBaseContext`.

A class of a dynamically loaded DEX is visible only through the loader that holds it. When code replaces `DexPathList.dexElements`, the loader that owns the list finds the classes of the new elements. Once a packer merges its payload into the app's own loader, `loadClass` and `Class.forName` from app code find it too.

### One phone, one process

`crates/dexrs-vm/src/device.rs` holds everything the sandbox says about the phone and the app process. Java models read it, and `device_profile_to_json` sends all of it to runidbg, so a value has one source on both sides.

- **Device.** `DeviceProfile` has one table for each preset: `Build`, kernel, CPU cores, memory, screen, locale, time zone, operator. The values are those of a real public build, taken from its firmware (`build.prop`, the names in the factory image, the version string inside the published kernel). The comment above the tables names what is not published. `Build.SERIAL` is `unknown`, as for any app since Android 8.
- **Process.** pid 10420 (also the main thread's tid), ppid 1000, uid 10123 and the same gid, for `Os`, `Process`, `UserHandle`, `Binder` and `ApplicationInfo`. A second Java thread has a tid of its own.
- **System properties.** `DeviceProfile::system_properties` derives them from the table for `SystemProperties` and `getprop`. A property the phone has not, or that SELinux denies an untrusted app, reads as empty: `ro.serialno`, `ro.arch`, and on these Android versions `ro.debuggable` and `ro.secure`. (On Android 13 an app that targets API 30 or lower may still read the last two; the sandbox does not model that.) `vfs.setProperty` in a script sets a property for both sides.
- **Environment.** What init exports plus the `TMPDIR` of `ActivityThread`. The class path variables (`BOOTCLASSPATH` and its relatives) are missing.
- **Clock.** `VmClock` starts at 2025-01-01 00:00 UTC with one hour of uptime, and moves when it is read (1 ms) or slept on. `currentTimeMillis` and `java.time.Clock` give its wall time; `nanoTime`, `elapsedRealtime` and `uptimeMillis` are its uptime.
- **Heap.** `Runtime.maxMemory()` is `dalvik.vm.heapgrowthlimit`, 256 MiB. `android:largeHeap` is not read.
- **Time zones.** `TimeZone` knows the zones of the presets and some common ones with the daylight-saving rules since 2007, and refuses others. `ZoneId` has the same ids, without rules.

### Files

`File`, the file streams, `RandomAccessFile`, `Files`, `Scanner` and `Os` all ask `android_sandbox/files.rs`, which knows three places:

- **The app's storage**, `SandboxVfs`. `/data/data/<pkg>` is `/data/user/0/<pkg>`. `/data`, `/data/app` and `/data/data` exist and cannot be listed.
- **The installed package.** `sourceDir` is the APK, and `nativeLibraryDir` holds its arm64 libraries unless the manifest says `extractNativeLibs="false"`; then the directory is empty and a library lies at `base.apk!/lib/arm64-v8a/<lib>`. The app can read these files and not change them.
- **The rest of the device**: `/proc`, `/sys`, `/dev`, `/system`, `/vendor`, `/apex` and so on (`is_env_path`). With a native bridge, `JniBridgeHost::env_read`, `env_list` and `env_stat` answer, so Java and native code see the same bytes. Without one, `procfs.rs` makes the files apps commonly read: `/proc/self/{cmdline,comm,status,stat,statm,maps,mounts,mountinfo,cgroup,attr/current,task,fd}`, `/proc/{cpuinfo,meminfo}`, `/sys/devices/system/cpu` and the names of common system files. Reading the content of a system file such as `/system/bin/sh` then refuses.

What an app may not read follows AOSP's SELinux policy: `/proc/version`, `/proc/uptime`, `/proc/loadavg`, `/proc/stat` and `/proc/net/*` give `EACCES`. Failures carry Android's text, `/x: open failed: ENOENT (No such file or directory)`, and `ErrnoException.errno`. Nothing outside the app's storage is ever a captured artifact.

The sandbox is more lenient than a device in two ways: a stream creates missing parent directories, and the app can write to `/data/local/tmp` and `/tmp`.

## 9. The Native Bridge

`RunidbgHost` (`crates/dexrs/src/commands/runidbg.rs`) is the one `JniBridgeHost` over a `runidbg-cli` child, shared by `eval`, `unpack`, sessions and `--script`. It borrows the bridge only to send, receive or translate a frame, so Java that a JNI callback runs may call native methods and load libraries itself, to `MAX_JNI_REENTRY_DEPTH` (16) levels.

- **One version of runidbg.** The bridge script (`runidbg_bridge.js`) and `runidbg-cli` share a version number, `Emu.bridgeApi` there and `BRIDGE_API` here. The first frame carries it, and another number ends the command with an error that says which runidbg to build. This version requires API 5 (`bridge-v5` of [`Arsylk/runidbg`](https://github.com/Arsylk/runidbg)). Whoever changes something the bridge uses raises both numbers.
- **Background native workers.** Between synchronous native calls, `step_native` requests up to 50,000 ARM64 instructions. A worker yields on synchronization, a deferred JNI callback or the end of its slice. The `step_result` frame reports runnable workers or idle state and the earliest deadline. Java and native timers share the same clock. A callback carries the native TID so `Thread.currentThread()`, `ThreadLocal` and `Process.myTid()` distinguish workers even during nested callbacks. Other Java threads do not run while a synchronous native call executes ARM64 code.
- **Forked children.** The child of a `fork` runs first, on its own copy of the process, until it exits, calls `exec` or gets a signal that ends or stops it. `waitpid` then tells the parent, also about the `SIGTRAP` stop of a child that called `PTRACE_TRACEME` before `exec`. Files, pipes and shared memory keep what the child wrote. The program an `exec` names does not run. A child that still runs after 20 million instructions counts as one that ended well.
- **Waiting inside a JNI callback.** Java that native code calls runs on the same Java scheduler. It can park on a latch, monitor, sleep or timer, other Java threads run meanwhile, and the native caller continues when the callback returns. Native threads stay paused until then, because the bridge waits for that reply. A callback that only a native thread could release therefore ends the call with `JNI callback stalled`.
- **Thread reports.** A stalled callback or a native deadlock ends the evaluation with one report for both sides: every Java thread with its method, pc and wait reason, then runidbg's own thread dump. A stall is not turned into a default return value on the way back through native code.
- **One Java heap.** `dexrs-vm` answers for every object that came from Java, and it is asked first for constructors, static methods, static fields, `AllocObject` (skipping built-in promotion), and hierarchy queries (`GetSuperclass`, `IsAssignableFrom`, `IsInstanceOf`) via `host_owns_state()`, so `new ArrayList()` in native code is a real Java object. runidbg's own Java models answer only where `dexrs-vm` has no answer, and for pure functions (`String`, `Arrays`, `Base64`, `System.arraycopy`), clocks and `Build`, which is the same device profile on both sides. A Java exception counts as an answer.
- **Integer results.** The ARM64 bridge reads the low bits of X0 before converting a narrow JNI result to a JavaScript number. This preserves negative values even when native code sign-extends the result to 64 bits.
- **Arrays and direct buffers share identity and sync deltas.** Bridges advertising `JniBridgeHost::supports_bridged_memory()` receive primitive arrays tagged with `JniRef.array` (preserving cross-call `IsSameObject` identity, dirty tracking via `Heap::array_mut` / `ObjectTable::dirty_arrays`, and 3-way merge fallback inside forked children) and direct `ByteBuffer` views tagged with `JniRef.regionRef` backed by `RegionTable` / `runidbg::jni::region::RegionRegistry` at `BRIDGE_REGION_BASE` (128 MiB cap, 256 regions, non-`MAP_SHARED` so `Auto` handover and `fork()` COW rollback cleanly). Native→Java sync uses eager Rust-side 4 KiB-page 64-bit hash diffing (`regionScanMs` in `emu.diag.report()`), transferring modified spans and `> 8 KiB` primitive arrays over a private mode-`0600` `transfer.slab` (`FileExt::read_exact_at`/`write_all_at`, zero `unsafe` in `dex-rs`) or frame-scoped spill files. `dex.reloadStage2()` resets regions and bumps `session_epoch`.
- **Mapped files.** `FileChannel.map` supports `READ_ONLY`, `PRIVATE` (COW snapshot), and `READ_WRITE` (`RegionBacking::MappedFile` backed by `SandboxVfs::write_at` without truncation, with `MappedByteBuffer.{force,force(II),load,isLoaded}`). Writable `MAP_SHARED` backings in `runidbg` flush/reload across bridge boundaries so `FileChannel.map(READ_WRITE)` and native `mmap(MAP_SHARED)` stay coherent over the shared `rw_root`.
- **Objects cross by identity.** A Java object keeps one bridge id, so `IsSameObject` holds and a repeated crossing returns another local reference to the same handle.
- **One clock.** Every frame, in both directions, carries `clock: {wallMs, upMs}`, the time on the sending side. The receiver moves its own clock forward to it and never back. A sleep in native code therefore shows in Java and the other way round, also in nested callbacks, in `dex.hook` handlers and after `dex.reloadStage2()`.
- **One file system.** The two processes share the app's storage. `base.apk` and the APK's libraries are placed there under their real paths, as hard links to the staged libraries. For the rest of the device Java asks runidbg with the ops `env_read`, `env_list` and `env_stat`, also while native code waits in a JNI callback. `System.loadLibrary` gives runidbg the library's device path, as `System.load` does.
- **Assets.** When a library imports `AAssetManager_open`, the APK's assets (128 MiB at most) are staged under `/assets` for the guest.
  Through Java, `AssetManager` searches the app's APK and what `addAssetPath` added (the last first; a path that is no archive gives the cookie 0). `openFd` returns an `AssetFileDescriptor` over the archive with the entry's offset and length, and throws for a compressed entry, as Android does; `open` inflates it.
- **Descriptors.** The `getFd()` of a `ParcelFileDescriptor` is open in the emulated process under the same number, so native code can read it. Each side keeps its own file position. A descriptor from `Os.open` or a file stream exists in Java alone.
- **Replaced and traced calls.** Mocks, wires, `dex.hook` callbacks, captures and the Java trace apply to the framework and program methods native code calls as they do to those of the bytecode.
- **Engine.** Native code runs on runidbg's JIT (`backend: "auto"`), up to 11 times as fast as Unicorn. When a script hooks or traces native code or attaches gdb, or an instruction only Unicorn gets exactly right comes up, runidbg moves to Unicorn by itself, also in the middle of a call. Native code cannot tell the two apart. On hosts other than Linux x86-64, or with an older runidbg, it is Unicorn from the start.
- **Limits.** A native call may run for 20 seconds; `DEXRS_RUNIDBG_TIMEOUT_MS` changes that for one run. `DEXRS_RUNIDBG_MAX_INSNS` also limits its instructions, which are not limited by default because counting them makes Unicorn 2.4 times slower. `DEXRS_RUNIDBG_LOG=<file>` records the frames.
- **Call log.** Every libc function, JNI function and raw system call of native code is one line: arguments, result, `errno`, and the calling `library!0xoffset`. `unpack` keeps it in `<dir>/native-calls.log` and shows it live on a terminal; `eval --trace` prints it to standard error. A `trace_include` / `trace_exclude` entry that names a library (`libfoo.so`, `lib*.so`, or `[anon]` for unpacked code outside every library) filters by caller, and does not affect the Java trace: `--trace-include` / `--trace-exclude` for `eval`, scenario keys for both, with `trace = true` or `false` to force or stop the live output of `unpack`. Runtime libraries and functions such as `malloc` are left out, and a call site is only counted after 200 lines. A `--script` session can set functions, categories and more with `native.emu.calls.start({...})`.
- **gdb on a run.** A script starts it with `native.emu.gdb.listen("127.0.0.1:1234", { breakAt: "libfoo.so!0x4e30" })`, before the library loads; `breakAt` also takes `libfoo.so!symbol`, an address, or a list, and without it the first native code stops. When native code gets there, `dexrs` prints the gdb command to connect with and waits. Arguments, `JNIEnv` and memory are those of the run. `next` steps over a call into Java, which `dexrs-vm` answers as usual, and breakpoints also stop native code that Java calls back. Timeouts are off from then on. Java itself is not debugged; the call log shows what native code asks of it.
- **`dex.hook` callbacks** run while the VM waits for them, so they cannot call `dex.*`; a JNI call native code makes inside one is not serviced.

## 10. Limits

The `[limits]` table of `default.toml` sets what an evaluation may use. It holds for every command, including `mcp` and `lsp`, and is read at start. `0` means no limit. `--no-defaults` ignores it, as it does the rest of the file. The variables `DEXRS_RUNIDBG_TIMEOUT_MS` and `DEXRS_RUNIDBG_MAX_INSNS` win over `native_timeout_ms` and `native_instructions`.

```toml
[limits]
native_timeout_ms = 120_000
worker_instructions = 0
memory_dex_files = 256
```

| Key | Default | What it limits |
|---|---:|---|
| `native_timeout_ms` | 20_000 | Milliseconds one native call may take. |
| `native_instructions` | 0 | Instructions one native call may run. Counting them makes Unicorn 2.4 times slower. |
| `native_callbacks` | 262144 (256 Ki) | Calls into Java during one native call. |
| `worker_instructions` | 1_000_000_000 | Instructions one native worker thread may run. |
| `worker_yields` | 1024 | Times a worker may give up its turn early: a wait, a sleep or a call into Java. |
| `child_instructions` | 20_000_000 | Instructions a forked child may run before it counts as ended. |
| `hook_timeout_ms` | 30_000 | Milliseconds a `dex.hook` callback of a script may take. |
| `heap_elements` | 268435456 (256 Mi) | Elements all Java arrays, strings and objects may hold. |
| `collection_items` | 1048576 (1 Mi) | Entries of one collection or map. |
| `vfs_files` | 1024 | Files the app may create. |
| `vfs_bytes` | 268435456 (256 Mi) | Bytes of all files the app creates. |
| `zip_entries` | 16384 | Entries of a ZIP file the app opens. |
| `zip_entry_bytes` | 67108864 (64 Mi) | Bytes of one unpacked ZIP or APK entry. |
| `artifacts` | 128 | Files and DEX files one evaluation keeps for the report. |
| `dump_files` | 512 | Files `unpack` and `--dump-artifacts` write. |
| `dump_bytes` | 536870912 (512 Mi) | Bytes of all files `unpack` and `--dump-artifacts` write. |
| `memory_dex_files` | 64 | DEX files taken from native memory. |
| `memory_dex_bytes` | 134217728 (128 Mi) | Bytes of one DEX file taken from native memory. |
| `memory_dex_total_bytes` | 536870912 (512 Mi) | Bytes of all DEX files taken from native memory. |
| `memory_scan_ms` | 30_000 | Milliseconds the search of native memory for DEX files may take. |
| `stage2_rounds` | 4 | Times an evaluation starts again with the DEX files it recovered. |
| `events` | 256 | Captured events of one evaluation. |
| `event_body_bytes` | 262144 (256 Ki) | Bytes kept of the body of one event. |
| `event_total_bytes` | 4194304 (4 Mi) | Bytes kept of the bodies of all events. |
| `call_log_bytes` | 268435456 (256 Mi) | Bytes of a call log file. |
| `native_lib_bytes` | 67108864 (64 Mi) | Bytes of one native library of the APK. |
| `native_libs_bytes` | 268435456 (256 Mi) | Bytes of all native libraries given to runidbg. |
| `native_apk_bytes` | 268435456 (256 Mi) | Bytes of the APK given to runidbg. |
| `native_asset_bytes` | 134217728 (128 Mi) | Bytes of the assets given to runidbg. |
| `vfs_sync_files` | 512 | Files of the app copied to runidbg where the two do not share a directory. |
| `vfs_sync_bytes` | 268435456 (256 Mi) | Bytes of these files. |
| `overlay_bytes` | 33554432 (32 Mi) | Bytes of one `--overlay` DEX file. |
| `sessions` | 8 | Evaluation sessions open at a time (MCP, LSP). |
| `session_idle_s` | 600 | Seconds after which an unused session is closed. |

Fuel, call depth and trace length are options of the commands (`[eval]`, `[unpack]`). Call depth stays at 64 or less, and Java and native code can call into each other 16 deep, because deeper nesting would overflow the stack of dexrs itself. Limits that protect the parsers and protocols against hostile input are fixed.
