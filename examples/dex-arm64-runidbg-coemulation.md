# Bidirectional DEX ↔ ARM64 `.so` Co-Emulation (`--runidbg`)

When an Android packer or obfuscated SDK delegates key derivation, signature verification, or stage-2 DEX decryption to an `arm64-v8a` JNI library (`lib/<abi>/*.so`), `dexrs eval --runidbg` bridges `dexrs-vm` directly to [`runidbg-cli`](https://github.com/Arsylk/runidbg) over private mode-`0600` POSIX FIFOs inside an exclusive mode-`0700` workspace—with zero `unsafe` code in `dexrs` and zero target bytecode executed on a JVM.

## Prerequisites

1. Build `runidbg-cli` from [`Arsylk/runidbg`](https://github.com/Arsylk/runidbg) on the matching `multithread_coop_sched` branch (bridge API 4, `cargo build --bin runidbg-cli`), and put it on `PATH`, set `RUNIDBG_CLI=/path/to/runidbg-cli`, or pass `--runidbg-path <path>`. Releases of upstream runidbg do not have what the bridge needs, and `dexrs` refuses them.
2. Target APK/DEX containing `lib/arm64-v8a/*.so` (or a standalone DEX paired with `--native-lib`).

## Command

```bash
# Run a Java/Kotlin entrypoint that calls System.loadLibrary(...) and ACC_NATIVE methods,
# allowing the ARM64 .so to call back into Java via JNI and scanning guest heap for DEX files
dexrs eval protected.apk \
  --runidbg \
  --method "Lcom/example/NativeLoader;->initAndDecrypt(Landroid/content/Context;)Ljava/lang/String;" \
  --arg "context:" \
  --device pixel8pro \
  --dump-artifacts ./recovered-dex \
  --trace --trace-program-only \
  --json
```

In Neovim (`dexrs.nvim`), place the cursor on any method (including an `ACC_NATIVE` method) and run:

```vim
:Dexrs eval --runidbg --trace --program-only
```

Press `d` in the eval scratch buffer to decode and save recovered `dynamic_dex` artifacts to disk and open them immediately in a second `dexrs lsp` project.

## How the co-emulation loop works

```text
dexrs-vm (pure-Rust DEX SSA sandbox)
  │  1. System.loadLibrary("native-lib") -> stages arm64-v8a .so + mounts base.apk in emu.vfs
  │  2. Syncs SandboxVfs files (generation-checked O(1) delta; >4 MiB via mode-0600 host staging)
  │  3. Dispatches ACC_NATIVE (RegisterNatives or Java_* symbol) over mode-0600 POSIX FIFO
  ▼
runidbg-cli (ARM64 Unicorn emulation)
  │  4. Executes ARM64 instructions; JNI Call*Method / Get*Field / Set*Field / FindClass
  │     round-trip synchronously back into dexrs-vm on the live heap, statics, and ART DexFile graph
  │  5. Post-call SIMD guest-heap scan locates hidden `dex\n035`..`041` payloads
  │     (verified by DEX header + Adler-32 checksum in both JS and Rust)
  ▼
dexrs-vm -> EvalReport { value, trace, captured_artifacts, captured_events }
```

## Capabilities verified end-to-end

- **Live ART `DexFile` & `ContextImpl` JNI parity:** Native packers walking `ContextImpl -> LoadedApk -> PathClassLoader -> DexPathList.dexElements -> DexFile` (`mCookie`, `mFileName`, `getName()`, `entries()`) or mutating Java fields via JNI `Get*Field`/`Set*Field` operate directly on the live `dexrs-vm` heap.
- **Exact ABI fidelity:** 64-bit `long` values survive JS round-trips via `BigInt` strings without precision loss, overloaded methods resolve by exact JNI descriptor, and unsupported floating-point varargs fail closed instead of mis-dispatching.
- **VFS mirroring in both directions:** Files dropped by Java (`FileOutputStream`) are immediately readable by ARM64 `open`/`read` syscalls, and hidden DEX payloads decrypted into ARM64 guest memory are automatically extracted and validated into `--dump-artifacts` / `captured_artifacts`.
- **Safe defaults:** `use_runidbg` is opt-in and automatically refused on remote HTTP MCP sessions.
