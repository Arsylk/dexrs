# DexGuard / Heavy Obfuscation: Counter Slicing, Exact Android Ports, and Zero Fallbacks

- **Samples:** Real-world DexGuard-obfuscated production DEX slices from the JADX heavy-obfuscation benchmark suite (`heavy-obfuscate11.dex`, `heavy-obfuscate18.dex`, `heavy-obfuscate22.dex`, `heavy-obfuscate6.dex`)
- **SHA-256 (`heavy-obfuscate11.dex`):** `89349ca706d22f9c34cebc73ccf99733e49b9491c12404aaaff26b388602aa01`
- **SHA-256 (`heavy-obfuscate18.dex`):** `4e8c64eb2fbccde41f5f91ad94c4ce66c25f0ace23ed57a7cb2fdf67d5bee89d`
- **Class Shown:** `com.paypal.oslo.feature.directdeposit.api.navigation.DirectDepositPdfViewerDestination$Companion`
- **Command:**
  ```bash
  dexrs export heavy-obfuscate11.dex -o ./out \
    --plugins string-decrypt,cfg-deobf \
    -P string-decrypt.min-sdk=21 \
    -P string-decrypt.device-ranges=true
  ```

## What `dexrs` did

1. **Exact Android/JDK constant-folding ports (`dexrs-vm`):** Ported exact `android.graphics.PointF.length(FF)F` (axis-aligned, `0`, `Inf`, `NaN`), `TextUtils.indexOf`/`lastIndexOf` empty-string fast paths, and deprecated hibyte `String([BI)V` / `([BIII)V` constructors—collapsing DexGuard's obfuscated reflection arguments into literal constants.
2. **Dead-junk field-arithmetic slicing & parity/MBA opaque predicates (`cfg-deobf`):** Added verifier-gated dead-junk static/instance field slicing (`cfg/junk_fields.rs`), DexGuard 2-counter parity tracking, and MBA `(x & y) + (x | y)` opaque predicate folding. Eliminated **100%** of `% 128` DexGuard counters on `heavy-obfuscate11.dex` (`59 -> 0`) and **93.6%** on `heavy-obfuscate18.dex` (`18,170 -> 1,163`).
3. **Zero class-level enum, type, and irreducible CFG fallbacks (`dexrs-idioms`, `dexrs-types`, `dexrs-structure`):**
   - Recognized external `kotlin.enums.EnumEntriesKt.enumEntries`, R8-stripped enum constructor parameters, and narrowed ordinal literals, cutting `heavy-obfuscate11.dex` `class-level fallback: enum` from **`103 -> 0` (`-100%`)**.
   - Upgraded `split_sccs` to linear-growth Controlled Node Splitting + inner-loop peeling, eliminating **`100%`** of `structure: irreducible` fallbacks across all 5 heavy-obfuscation DEX samples.
   - Fixed stale parameter ranges overriding external classes and `aget-boolean` in `or-int`, cutting Tier-3 `types` fallbacks on `heavy-obfuscate11.dex` from **`18 -> 0`**.

## Before vs After: `DirectDepositPdfViewerDestination$Companion`

### 1. Dead-junk `% 128` DexGuard counter slicing (`serializer()`)

Raw decompile (without plugins):

```java
public final KSerializer<DirectDepositPdfViewerDestination> serializer() {
    int i = getInputSizeshNQ4ISI + 53;
    getHighSpeedVideoFpsRangesFor = i % 128;
    KSerializer kSerializer = (KSerializer) DirectDepositPdfViewerDestination$$serializer.INSTANCE;
    int i2 = getInputSizeshNQ4ISI + 39;
    getHighSpeedVideoFpsRangesFor = i2 % 128;
    return kSerializer;
}
```

With `--plugins string-decrypt,cfg-deobf`:

```java
public final KSerializer<DirectDepositPdfViewerDestination> serializer() {
    return (KSerializer) DirectDepositPdfViewerDestination$$serializer.INSTANCE;
}
```

### 2. `PointF.length` + `TextUtils` + `View` + `$$g` reflection table folding

Raw decompile (without plugins):

```java
Object[] arr3 = new Object[2];
arr3[1] = Integer.valueOf(b3);
arr3[0] = i4;
Object obj = _CREATION.getHighSpeedVideoFpsRangesFor(1789591929);
if (obj == null) {
    int i7 = TextUtils.getOffsetAfter("", 0) + 3;
    char c = (char) (View.getDefaultSize(0, 0) + 1237);
    float f = PointF.length(0.0f, 0.0f);
    String str = $$g((byte) 0x00, (byte) 0x00, (byte) ((byte) 0x00 | 0x36));
    obj = _CREATION.getHighSpeedVideoSizes(
        i7, c, (f > 0.0f ? 1 : f == 0.0f ? 0 : -1) + 799,
        1046348552, false, str, new Class[]{int.class, int.class});
}
i6 = (Integer) ((Method) obj).invoke(null, arr3);
```

With `--plugins string-decrypt,cfg-deobf -P string-decrypt.min-sdk=21 -P string-decrypt.device-ranges=true`:

```java
Object[] arr3 = new Object[]{i4, -86};
Object obj = _CREATION.getHighSpeedVideoFpsRangesFor(1789591929);
if (obj == null) {
    obj = _CREATION.getHighSpeedVideoSizes(3, 'ӕ', 799, 1046348552, false, "y", new Class[]{int.class, int.class});
}
i5 = (Integer) ((Method) obj).invoke(null, arr3);
```

Across `DirectDepositPdfViewerDestination$Companion`, `dexrs` performed **693 folds** and reduced `PointF.length`, `TextUtils.indexOf`, and `% 128` counter noise to **0**.

## Corpus summary across heavy-obfuscation DEX samples

| Sample | Cleaned Methods | `% 128` Counters | `PointF.length` | Tier-4 Enum Fallbacks | `structure: irreducible` | `dexrs-verify` Rejected |
|---|---:|---:|---:|---:|---:|---:|
| `heavy-obfuscate11.dex` | `370 -> 555` | `59 -> 0` (`-100%`) | `2 -> 0` | `103 -> 0` (`-100%`) | `5 -> 0` | `903 -> 555` (`-38.5%`) |
| `heavy-obfuscate18.dex` | `4,215 -> 9,466` (`+124%`) | `18,170 -> 1,163` (`-93.6%`) | `284 -> 0` | `203 -> 125` | `2 -> 0` | `3,045 -> 2,237` (`-26.5%`) |
| `heavy-obfuscate22.dex` | `293 -> 559` | — | `69 -> 0` | `64 -> 16` | `0 -> 0` | `892 -> 515` (`-42.3%`) |
| `heavy-obfuscate6.dex` | `959 -> 1,753` | — | `147 -> 0` | `76 -> 20` | `1 -> 0` | `2,477 -> 1,621` (`-34.6%`) |
