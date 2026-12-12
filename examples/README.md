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
| [Kotlin & Coroutines](kotlin-and-coroutines.md) | `kotlin.Metadata`, properties, `suspend` state machines, `iterator` builders | Fixture DEX | `--target kotlin` | Idiomatic Kotlin declarations and inverted coroutines |
