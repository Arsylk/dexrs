# Framework class sets

`android-37.dxcs` is the class set the decompiler embeds as its framework
knowledge (`docs/DECOMPILE.md` §3): the declarations of every class of the
Android SDK's `android-37.0/android.jar`, as `dexrs classset` reads them, and
`dexrs_decompile::embedded_framework()` returns it.

## Format

The file is one zlib stream (RFC 1950: a 2-byte header, raw deflate, an
Adler-32 trailer), written by `miniz_oxide` 0.8 at level 10. It inflates to a
class set in the format of `dexrs_model::classset` (version 1, starting with
`DXCS`), which `ClassSet::from_bytes` reads:

```rust
let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, 256 << 20)?;
let set = dexrs_model::ClassSet::from_bytes(raw)?;
```

`dexrs::commands::load_class_set` reads a set file compressed or not, telling
the two apart by the first bytes (`DXCS`, or a zlib header).

| | bytes | SHA-256 |
|---|---|---|
| input `android-37.0/android.jar` (SDK Platform 37.0, revision 2) | 43,044,472 | `bf1b4387cc7ca94fc6ef684f040d9d16fbf16248e181819f020736ea2053f177` |
| `android-37.dxcs` as committed | 1,241,146 | `2d3bb6ca093f63ae577c6f965e8ff4010b292fe64473a59f762e76430bc16d31` |
| `android-37.dxcs` inflated | 6,385,937 | `5d93ed183eb6435472ba2204136ab5afc49d3b40ffb45afa5b259b1d5a63ecb2` |

It holds 6,440 classes, 33,019 fields, 64,543 methods and 82,669 strings, with
the label `android-37.0/android.jar`. No constant value of the jar holds an
unpaired surrogate, so nothing was left out.

## Regenerating

From the workspace root, with the SDK at `/opt/android-sdk` (or another
`$ANDROID_HOME`):

```sh
cargo run --release -p dexrs -- classset \
    /opt/android-sdk/platforms/android-37.0/android.jar \
    --label android-37.0/android.jar --compress \
    -o assets/framework/android-37.dxcs
```

The command is deterministic: the same jar and the same `dexrs` give the same
bytes. The zlib stream depends on the `miniz_oxide` version in `Cargo.lock`
(0.8.9 wrote this one); after a bump that changes it, run the command again
and update the table above. The test `apk_asset_is_what_the_documented_command_writes`
(`crates/dexrs/tests/classset_framework.rs`, run by `scripts/check.sh --apk`)
builds the set again with these options and compares it with the committed
file byte for byte.

## The platform-matched set of the tests

The oracles do not use this file. javac `--release 17` takes the JDK packages
from its release-17 platform, so the tests decompile with a set built from the
release-17 declarations of the running JDK's `lib/ct.sym` followed by the same
`android.jar`:

```sh
dexrs classset "$JAVA_HOME/lib/ct.sym" \
    /opt/android-sdk/platforms/android-37.0/android.jar \
    --release 17 -o platform.dxcs
```

`dexrs_testkit::platform_class_set()` (feature `classset`) builds it once per
test process into `target-shared/classsets/`, uncompressed.
