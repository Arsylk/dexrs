// Type definitions for unified `dexrs eval <apk> --script <file.js>` and
// `dexrs unpack <apk> -o <dir> --script <file.js>` session scripts.
// One script file controls the shared tmpfs VFS, dexrs-vm (Java/DEX), and runidbg (ARM64 native).
// In `dexrs unpack --script`, if the script only installs hooks without calling `dex.unpack()`,
// the unpack lifecycle runs automatically after the script while all Java/native hooks remain live.

declare namespace console {
  function log(...values: unknown[]): void;
  function warn(...values: unknown[]): void;
  function error(...values: unknown[]): void;
}

declare function hex(bytes: Uint8Array): string;

declare namespace fs {
  function readBytes(path: string): Uint8Array;
  function readText(path: string): string;
  function writeBytes(path: string, bytes: Uint8Array): void;
  function writeText(path: string, text: string): void;
  function exists(path: string): boolean;
}

type PresetName =
  | "clean-device"
  | "root-clean"
  | "telemetry-noop"
  | "net-offline"
  | "all-permissions"
  | "dexguard";

type DeviceName = "pixel8pro" | "pixel5" | "s24ultra" | "xiaomi14";

/** Unified tmpfs VFS shared in real time between dexrs-vm (Java) and runidbg (ARM64 native). */
declare const vfs: {
  /** Confined host path of the shared 0700 tmpfs rootfs. */
  readonly root: string | null;
  /** Emulated Android package name across both VMs (auto-creates /data/user/0/<pkg>/...). */
  pkg: string;
  /** Apply a built-in composable preset across both VMs. */
  preset(name: PresetName): void;
  /** Write a file directly into the shared rootfs (immediately visible to Java and native). */
  write(guestPath: string, data: string | Uint8Array | number[]): void;
  /** Read raw bytes from the shared rootfs (or null if missing/hidden). */
  read(guestPath: string): Uint8Array | null;
  /** Read UTF-8 text from the shared rootfs (or null if missing/hidden). */
  readText(guestPath: string): string | null;
  /** Whether a file or directory exists (honors whiteouts and /data/data -> /data/user/0). */
  exists(guestPath: string): boolean;
  /** List direct children of a directory (or null if not a directory). */
  list(guestPath: string): string[] | null;
  /** Unlink a file from the shared rootfs. */
  unlink(guestPath: string): boolean;
  /** Whiteout/hide a path across both VMs (even built-in /system or /proc entries). */
  hide(guestPath: string): void;
  /** Create a directory (and parents) in the shared rootfs. */
  mkdir(guestPath: string): boolean;
  /** Set an Android system property (`ro.*`, `persist.*`, etc.) for Java and native code; an empty value hides it. */
  setProperty(key: string, value: string): void;
  /** Switch emulated device profile across both VMs. */
  setDevice(preset: DeviceName): void;
  /** Override `getauxval(type)` in runidbg. */
  setAuxv(atType: number, value: number | bigint): void;
  /** Override `popen(cmd, mode)` output in runidbg. */
  setPopenOutput(cmd: string, output: string | Uint8Array): void;
};

interface DexHookAction {
  readonly __dexrs_action: "proceed" | "return" | "throw";
}

interface DexHookCall {
  readonly class: string;
  readonly name: string;
  readonly sig: string;
  readonly isStatic: boolean;
  readonly args: unknown[];
  /** Proceed with normal Java/DEX execution. */
  proceed(): DexHookAction;
  /** Short-circuit and return `val` without running the target method. */
  returnValue(val: unknown): DexHookAction;
  /** Throw a Java exception (e.g. `"java.lang.SecurityException"`). */
  throw(exceptionClass: string, message?: string): DexHookAction;
}

interface DexHookCallbacks {
  onEnter?: (call: DexHookCall) => unknown;
  onLeave?: (call: DexHookCall, retval: unknown) => unknown;
}

interface DexCallResult {
  ok: boolean;
  status: "returned" | "void" | "threw" | "refused" | "error";
  value: unknown;
  threwClass: string | null;
  threwMessage: string | null;
  refusal: string | null;
  fuelUsed: number;
}

interface DexArtifactMeta {
  kind: string;
  path: string;
  size: number;
}

interface DexUnpackPhase {
  method: string;
  status: "returned" | "void" | "threw" | "refused";
  threw_class: string | null;
  threw_message: string | null;
  refusal: string | null;
  fuel_used: number;
}

interface DexUnpackResult {
  appClass: string | null;
  status: string;
  fuelUsed: number;
  threwClass: string | null;
  threwMessage: string | null;
  refusal: string | null;
  phases: DexUnpackPhase[];
  artifacts: DexArtifactMeta[];
}

interface DexReloadStage2Result {
  /** Number of new stage-2 DEX payloads added in this reload. */
  added: number;
  /** Cumulative number of reloaded stage-2 DEX payloads active in the VM. */
  stage2Count: number;
  /** Total DEX files loaded in the rebuilt `Program`. */
  dexCount: number;
  /** Total class definitions visible in the rebuilt `Program`. */
  classCount: number;
  /** Total class descriptors defined by the newly added stage-2 DEX payloads. */
  newClassCount: number;
  /** Up to 1,024 class descriptors from the newly added stage-2 DEX payloads. */
  classes: string[];
}

/** Java / DEX VM controller (`dexrs-vm`). */
declare const dex: {
  /** Sentinel representing a live emulated `android.content.Context` argument. */
  context(): { readonly __dexrs_context: true };
  /** Sentinel constructing a 0-arg instance of `className` (`com.pkg.Foo` or `Lcom/pkg/Foo;`). */
  newInstance(className: string): { readonly __dexrs_new: string };
  /**
   * Register a method/field mock or wildcard noop.
   * Examples:
   * - `dex.mock("com.pkg.Guard.isRooted()Z", false)`
   * - `dex.mock("io.sentry.**", "noop")`
   * - `dex.mock("Landroid/os/Build$VERSION;->SDK_INT:I=34")`
   */
  mock(spec: string, value?: unknown): void;
  /** Redirect calls from `target` to `replacement` (same signature). */
  wire(target: string, replacement?: string): void;
  /**
   * Hook a Java/DEX method with live JS `onEnter`/`onLeave` callbacks (backed by `SandboxHookHost`).
   * Target accepts `Lcom/pkg/Foo;->bar(I)Z`, `com.pkg.Foo.bar(I)Z`, or overload-wildcard `com.pkg.Foo.bar`.
   * The VM waits for the callback, so `dex.*` calls throw inside it.
   */
  hook(target: string, handlerOrCallbacks: ((call: DexHookCall) => unknown) | DexHookCallbacks): number;
  /** Invoke a DEX method and return its unwrapped JS value (throws on Java exception/refusal). */
  call(methodRef: string, args?: unknown[]): unknown;
  /** Invoke a DEX method without throwing, returning full status/value/threw/refusal info. */
  tryCall(methodRef: string, args?: unknown[]): DexCallResult;
  /** Run manifest `Application.attachBaseContext(Context)` (and optional `onCreate()`). */
  unpack(opts?: { appClass?: string; runOnCreate?: boolean }): DexUnpackResult;
  /** List all captured dynamic DEX/JAR/VFS artifacts so far. */
  artifacts(): DexArtifactMeta[];
  /**
   * Rebuild the live `dexrs-vm` `Program` with newly unpacked/captured stage-2 DEX payloads
   * (from dynamic `ClassLoader` artifacts, VFS files, optional `opts.paths`, and `native.scanDex()`
   * unless `scanNative: false`), keeping the live `runidbg` subprocess, shared `tmpfs` VFS,
   * mocks, wires, presets, and `dex.hook(...)` callbacks intact.
   */
  reloadStage2(opts?: { scanNative?: boolean; paths?: string[] }): DexReloadStage2Result;
};

/** ARM64 native emulator controller (`runidbg`). */
declare const native: {
  /** Direct handle to the live `runidbg` `Emu` instance (`emu.hook`, `emu.mem`, `emu.jni`, `emu.regs`, `emu.vfs`). */
  readonly emu: any;
  /*
   * Debug the run with gdb: `native.emu.gdb.listen("127.0.0.1:1234", { breakAt: "libfoo.so!0x4e30" })`
   * at the top of the script. `dexrs` prints the gdb command once native code gets there.
   */
  /** Run `fn(emu, mod, libName)` right after `emu.load(...)` and BEFORE `JNI_OnLoad`. */
  onLoad(libOrRegex: string | RegExp | "*", fn: (emu: any, mod: any, libName: string) => void): void;
  /** Run `fn(emu, mod, libName)` right after `JNI_OnLoad` finishes. */
  onAfterLoad(libOrRegex: string | RegExp | "*", fn: (emu: any, mod: any, libName: string) => void): void;
  /** Manually load an ELF `.so` from staged APK libs or from a guest VFS path. */
  load(libNameOrVfsPath: string): any;
  /** Convenience wrapper for `emu.hook.importReplace(symbolName, fn)`. */
  importReplace(symbolName: string, fn: (ctx: any) => number | bigint | boolean | void): any;
  /** Convenience wrapper for `emu.hook.import(symbolName, callbacks)`. */
  importHook(symbolName: string, callbacks: any): any;
  /** Scan guest ARM64 memory for valid DEX payloads. */
  scanDex(): Array<{ addr: string; size: number; adler32: number; host_path: string }>;
};

declare const emu: any;
