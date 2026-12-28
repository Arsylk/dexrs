# Headless Malware Unpacking (`dexrs unpack`), Overlays, and Offline C2 Capture

- **Sample:** Multi-stage Android dropper APK (`Hmeatoyster` `Application` subclass, dead-junk instance field arithmetic, RC4-encrypted asset payload unpacked into an embedded ZIP/DEX and loaded dynamically)
- **SHA-256:** `e985cac8fa7df9b51bc4548e7db71af65d664d17db26fb932b3b2d401e1def16`
- **Entry Point:** Auto-discovered from binary `AndroidManifest.xml` (`Lcom/glass/wild/Hmeatoyster;->attachBaseContext(Landroid/content/Context;)V`)
- **Commands:**
  ```bash
  # One-command headless unpack (zero overlays, zero javac/d8, pure Rust)
  dexrs unpack sample.apk -o ./unpacked

  # Inspect the recovered stage-2 DEX archive immediately with dexrs
  dexrs info ./unpacked/00_vfs_file_enql.jpeg
  dexrs decompile ./unpacked/00_vfs_file_enql.jpeg --plugins string-decrypt,cfg-deobf
  ```

## What `dexrs` did

1. **Manifest-driven entry discovery:** Decoded binary `AndroidManifest.xml` to locate `package="com.example.dummy"` and `android:name="com.glass.wild.Hmeatoyster"`, then instantiated `Hmeatoyster` in pure Rust without compiling a Java harness.
2. **Android Packer SDK & in-memory VFS:** Modeled `Application.attachBaseContext(Context)`, `ContextImpl` / `AssetManager` / `PackageManager` / `Resources` / `ActivityThread`, and `SandboxVfs` (`/data/user/0/com.example.dummy/app_nest/enql.jpeg`) entirely in memory with zero host filesystem or network I/O.
3. **Pure-Rust stage-2 recovery:** Executed 5.17M fuel steps of RC4 decryption and `FileOutputStream` writes inside `dexrs-vm`, atomically writing the recovered 2,519-byte ZIP archive (`00_vfs_file_enql.jpeg`, SHA-256 `b5a061fb...`) containing the 4,652-byte `dex v035` stage-2 payload (`5` classes, `18` methods, `156` instructions, verified checksum) alongside `unpack-report.json`.

## Live `dexrs unpack` output

```text
apk: sample.apk
package: com.example.dummy
application: Lcom/glass/wild/Hmeatoyster;
status: refused
refusal: reflection (unknown-class)
recovered_dexes: none
captured_artifacts:
  [00] vfs_file /data/user/0/com.example.dummy/app_nest/enql.jpeg (2519 bytes, head=504b030414000000080057416b5daac8) -> ./unpacked/00_vfs_file_enql.jpeg
report: ./unpacked/unpack-report.json
fuel_used: 5167916
```

Inspecting the recovered artifact directly:

```text
file       : ./unpacked/00_vfs_file_enql.jpeg
kind       : ZIP archive
size       : 2519 bytes (read into memory)
sha256     : b5a061fbb3cb7a90f59e2c34d1cd86c6ba28627633dd5f67d119f3fb630f6eb9
archive    : 1 entries
dex files  : 1
entry #0 classes.dex: version 035, 4652 bytes (inflated)
  string_ids 89, type_ids 30, proto_ids 22, field_ids 9, method_ids 45, class_defs 5
  classes with code: 5 of 5 (5 with class data)
  methods with code: 18 of 18 declared
  instructions: 156 decoded in 334 code units
  checksum: ok
  verify: ok (0.44 ms)
```

## Advanced sandbox recipes (`dexrs eval`)

When a dropper also checks C2 responses, runs shell commands, or needs a custom non-mutating hook before dumping its payload:

```bash
# Mock an offline HTTP C2 response, tap decrypted buffers, and dump captured artifacts
dexrs eval sample.apk \
  --method "Lcom/example/Dropper;->fetchStage2(Landroid/content/Context;)V" \
  --arg "context:" \
  --mock-http "https://c2.example/cfg=200:eyJ1cmwiOiJodHRwczovL2MyLmV4YW1wbGUvc3RhZ2UyLmRleCJ9" \
  --capture-call "*->doFinal(*" \
  --dump-artifacts ./unpacked \
  --device pixel8pro \
  --json

# Attach a non-mutating .java overlay (with Ldexrs/Vm; bridge) and wire a method redirect
dexrs eval sample.apk \
  --overlay ./Hooks.java \
  --wire "Lcom/example/Check;->isEmulator()Z=LHooks;->notEmulator()Z" \
  --method "Lcom/example/Loader;->unpack(Landroid/content/Context;)V" \
  --arg "context:" \
  --trace --trace-program-only --trace-limit unlimited
```

A framework class the sandbox does not model can come from an overlay too, and single calls from `--mock`. This gets an app past the registration of a network callback:

```java
// NetworkRequest.java
package android.net;

public class NetworkRequest {
    public static class Builder {
        public Builder addCapability(int capability) { return this; }
        public Builder removeCapability(int capability) { return this; }
        public Builder addTransportType(int type) { return this; }
        public NetworkRequest build() { return new NetworkRequest(); }
    }
}
```

```bash
dexrs unpack sample.apk -o ./unpacked --runidbg --run-on-create \
  --overlay ./NetworkRequest.java \
  --mock 'Landroid/net/ConnectivityManager$NetworkCallback;-><init>()V=void' \
  --mock 'Landroid/net/ConnectivityManager;->registerNetworkCallback(Landroid/net/NetworkRequest;Landroid/net/ConnectivityManager$NetworkCallback;)V=void'
```

All C2 URLs, HTTP request headers/bodies, DNS lookups (`198.51.100.1`), `Socket` connects, and `Runtime.exec` / `ProcessBuilder` commands are recorded offline into `captured_events` without ever touching the host network or OS. For multi-step analysis from an AI client or editor, MCP exposes persistent sandbox sessions via `eval_session_open`, `eval_session_call`, and `eval_session_close`.
