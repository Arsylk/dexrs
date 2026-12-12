# Alien Banking Trojan: Multi-Loop Dead Arithmetic and XOR `byte[]` Folding

- **Sample:** Alien APK
- **SHA-256:** `39ccc5d7009aefac18891c70a16b857b98481d6f69800075e31900c4dc9ef000`
- **Class / Method:** `com.escape.glad.KOyHcFlPkGkDeNkIsPkZtApXrQtAiCwKqZdYgYlAlLk.alsoguilt()`
- **Command:**
  ```bash
  dexrs decompile sample.apk \
    --class com.escape.glad.KOyHcFlPkGkDeNkIsPkZtApXrQtAiCwKqZdYgYlAlLk \
    --plugins string-decrypt,cfg-deobf
  ```

## What `dexrs` did

1. Read `minSdkVersion = 20` automatically from binary `AndroidManifest.xml`, proving `new String(byte[])` uses UTF-8 (`API >= 9`).
2. Recognized `alsoguilt()` as a pure zero-argument string builder with no observable side effects.
3. Evaluated all 5 loops, decoy arithmetic, and 3-byte repeating XOR key in `dexrs-vm` under deterministic fuel limits.
4. Replaced the entire 45-line method body with a single constant return (`184` similar methods folded across the APK).

## Raw decompile (without plugins)

```java
public static String alsoguilt() {
    int i = 5;
    int i2 = 9001;
    while (i < 22) {
        i++;
        i2 += 4178;
    }
    byte[] arr = new byte[]{0x39, 0x33, 0x5A, 0x2F, 0x22, 0x5F, 0x32, 0x22, 0x44, 0x3E, 0x20, 0x44, 0x3E, 0x20, 0x44};
    int i3 = i2 / 7155 - 4233 - 534 + 18785;
    byte[] arr2 = new byte[15];
    int i4 = -4185 - i2 * i3;
    byte[] arr3 = new byte[]{0x5A, 0x46, 0x2C};
    int i5 = 9;
    int i6 = 4233;
    while (i5 < 35) {
        i5++;
        i6 += i4 + i3 - 0;
    }
    if (i4 != i3) {
        i3 = i6 + 44 - 36 - i4 - i3;
    }
    if (i6 < i3) {
        i4 += 44 - 84 / i3 - i6;
    }
    int i7 = 0;
    while (i7 < 40) {
        i7++;
        i6 += i4 - i3 + 8;
    }
    int i8 = 0;
    while (i8 < 15) {
        int i9 = 9233 - i4;
        byte b = arr[i8];
        i4 = i3 + 6864;
        byte b2 = arr3[i8 % 3];
        i3 = 37017 + i9 / i4;
        arr2[i8] = (byte) (((i4 - i3 + i9) * 0 + b + ((i9 / i9 / 1) ^ 1) + i9 % i9) ^ b2);
        i8++;
        i6 = 91372 + (i4 * i3 + 66104);
    }
    int i10 = 11;
    while (i10 < 33) {
        int i11 = i4 / i6 + i3 * 14;
        i10++;
        i4 = i11;
    }
    return new String(arr2);
}
```

## Plugin-deobfuscated output

```java
/*
 * dex-rs deobf: 1 folds; strings: "cuvudshdhdfhdfh"
 */
public static String alsoguilt() {
    return "cuvudshdhdfhdfh";
}
```
