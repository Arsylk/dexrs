# Examples

Real-world before-and-after decompilation examples showing `dexrs`'s built-in plugins (`string-decrypt`, `cfg-deobf`, `smart-naming`), interactive sandbox evaluator (`dexrs eval`), and Kotlin/coroutine recovery.

No malware binaries, APKs, or external sample links are hosted or linked in this repository. Each page records the sample's SHA-256 hash, target class/method, exact command, raw output without plugins, deobfuscated output, and the steps performed.

| Example | Technique / Obfuscator | Sample SHA-256 (prefix) | Plugins / Tool | Result |
|---|---|---|---|---|
| [AliCrackme_1 (`Check.check`)](alicrackme-reflection-bigint.md) | Byte-array XOR + `BigInteger` + chained reflection | `aab9efacc11e` | `string-decrypt,smart-naming` | 5,578 lines collapsed to 61 lines of recompilable Java |
| [Jiagu DEX Loader (`d.j1`)](jiagu-aes-reflection-loader.md) | Hex/XOR decryptor + `String.format` + reflection + junk calls | `eca8f53f5c42` | `string-decrypt,cfg-deobf` | 59 strings recovered in `d.j1`, exposing `"AES/CBC/PKCS5Padding"` and key `"h042000000000000"` |
| [Alien (`alsoguilt`)](alien-xor-loop.md) | Multi-loop dead arithmetic + XOR `byte[]` -> `new String(byte[])` | `39ccc5d7009a` | `string-decrypt,cfg-deobf` | 45-line loop collapsed to `return "cuvudshdhdfhdfh";` (184 methods folded across APK) |
| [Vultur (`AcService.<clinit>`)](vultur-char-arrays.md) | `fill-array-data` `char[]` literal obfuscation + dead calls | `f4d7e9ec4eda` | `string-decrypt` | 50+ strings recovered in `AcService` (167 methods folded across APK) |
| [Anubis / NP Manager (`MainActivity.t`)](anubis-np-manager-cfg.md) | Flattened switch dispatcher + decoy static writes + `hashCode()` state IDs | `d17d2f0ab340` | `string-decrypt,cfg-deobf` + `dexrs eval` | Opaque branches pruned, constant transitions unflattened, live payload decrypted via `dexrs eval` |
| [DexGuard / Heavy Obfuscation](dexguard-heavy-obfuscation.md) | `% 128` parity counters, `PointF.length` / `TextUtils.indexOf`, hibyte `String`, MBA predicates, irreducible loops | `89349ca706d2` / `4e8c64eb2fbc` | `string-decrypt,cfg-deobf` | `heavy-obfuscate11.dex`: `0` enum & irreducible fallbacks (`103 -> 0`), `% 128` counters `-100%`; `heavy-obfuscate18.dex`: `9,466` cleaned (`+124%`) |
| [Headless Malware Unpacking (`dexrs unpack`)](headless-apk-unpacker.md) | RC4 + ZIP + `Application.attachBaseContext` stage-2 dropper, offline C2/process capture, `--overlay`/`--wire` | `e985cac8fa7d` | `dexrs unpack` / `dexrs eval` | One-command pure-Rust unpack recovers 4,652-byte `dex v035` stage-2 payload with zero overlays |
| [DEX ↔ ARM64 `.so` Co-Emulation (`--runidbg`)](dex-arm64-runidbg-coemulation.md) | `RegisterNatives` / `Java_*` JNI, re-entrant ARM64 → DEX callbacks, `base.apk` VFS mount, guest-heap DEX scan | End-to-end JNI workflow | `dexrs eval --runidbg` | Bidirectional ARM64 ↔ DEX execution over private FIFOs with automatic guest-heap DEX recovery |
| [Kotlin & Coroutines](kotlin-and-coroutines.md) | `kotlin.Metadata`, properties, `suspend` state machines, `iterator` builders | Fixture DEX | `--target kotlin` | Idiomatic Kotlin declarations and inverted coroutines |
