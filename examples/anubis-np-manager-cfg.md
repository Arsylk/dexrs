# Anubis / NP Manager: Switch Flattening, Opaque Predicates, and `dexrs eval`

- **Sample:** Anubis APK protected with NP Manager (tampered ZIP compression header, Arabic-diacritic identifiers, flattened switch dispatcher, dead-branch static decoy writes)
- **SHA-256:** `d17d2f0ab340d52c83e59d3d7d6636d92e15f23a9a70b4f402c5af54cfc291af`
- **Class / Method:** `com.tjmonh.android.MainActivity.t(String)`
- **Commands:**
  ```bash
  # Static deobfuscation (string-decrypt + cfg-deobf)
  dexrs decompile sample.apk \
    --class com.tjmonh.android.MainActivity \
    --plugins string-decrypt,cfg-deobf \
    -P string-decrypt.min-sdk=21

  # Interactive sandbox evaluation on a sample Base64 input
  dexrs eval sample.apk \
    --method "Lcom/tjmonh/android/MainActivity;->t(Ljava/lang/String;)Ljava/lang/String;" \
    --arg "str:aHR0cHM6Ly9leGFtcGxlLmNvbQ=="
  ```

## What `dexrs` did

1. **Whole-program `StaticIntRange` analysis (`cfg-deobf`):** NP Manager writes decoy integers (for example, `C496.f1295 = 93`, `C1130.f4238 = 50`) inside unreachable switch arms so naive constant propagation treats those static fields as mutable. `dexrs` tracks sound closed `[min, max]` intervals and known-bit masks across all writes, proving predicates like `(C683.ۤۦۥۨ | (ۤۦۣۨ.f793 + 6613)) > 0`, `(C1057.ۨۤۨۧ | (C1058.f3780 ^ 0xFFFFE7F8)) < 0`, and `C683.ۤۦۥۨ / (C405.ۣۨۧۧ ^ 0xCD0) == 0` constant, then promotes fields whose decoy writes are all proven dead.
2. **State-ID proxy folding (`string-decrypt`):** Folded `Object.hashCode()` proxy calls (`C409.m2797("۠ۢۨ")`, `C323.m1696("۠ۤۧ")`, `C660.m6028("ۦۦ")`, `ۥۥۡ.ۨۡۨۤ("ۥ۟ۦ")`) and constant string/int helpers (`C358.ۤۨۢ()` -> `""`, `C729.ۣۢۡۨ ^ 0x112` -> `5`).
3. **Partial dispatcher unflattening (`cfg-deobf`):** Rewired the entry transition and resolved constant state edges directly to their target blocks (`case 1747750`, `return str2`, `return str3`, `case 56512`) while preserving the `sparse-switch` self-trampoline for remaining dynamic edges and verifying SSA invariants with `dexrs_ir::verify`.
4. **Interactive execution (`dexrs eval`):** Executed `MainActivity.t` directly inside the pure-Rust sandbox (running `<clinit>`, loading the 475-entry `short[]` table, decoding `"UTF-8"`, and invoking `android.util.Base64.decode`), returning `"https://example.com"` in 5,744 fuel steps with zero target bytecode executed on a JVM.

## Raw decompile (without plugins)

```java
public static String t(String str) {
    int i = C409.m2797("۠ۢۨ");
    int i2 = i;
    int i3 = 0;
    String str2 = null;
    String str3 = null;
    boolean z2 = false;
    while (true) {
        String str4;
        label3: {
            String str5;
            label4: {
                switch (i2) {
                    case 56326:
                        i2 = C683.ۤۦۥۨ * ۡۨۤ.f690 + 1573403;
                        continue;
                    case 56512:
                        if (z2) {
                            String str6;
                            if ((C683.ۤۦۥۨ | (ۤۦۣۨ.f793 + 6613)) > 0) {
                                str6 = "ۥ۟ۦ";
                            } else {
                                C1179.m10617();
                                str6 = "ۣۧۥ";
                            }
                            i2 = ۥۥۡ.ۨۡۨۤ(str6);
                            continue;
                        }
                    case 1754443:
                        if ((C1057.ۨۤۨۧ | (C1058.f3780 ^ 0xFFFFE7F8)) < 0) {
                            str4 = "ۢ۠ۧ";
                            break label3;
                        }
                        C496.f1295 = 93;
                        i2 = C376.m1786("ۤۡ");
                        continue;
                    case 1747750: {
                        boolean z3 = C1130.m10383(str);
                        int i4 = 0x1AB760 ^ (C1052.f3755 % ۢۦۢۧ.f111);
                        i2 = i4;
                        z2 = z3;
                        continue;
                    }
                    case 1747811:
                        return str2;
                    case 1748857:
                        i2 = C323.m1696("۠ۤۧ");
                        continue;
                    case 1749609:
                        i3 = C1053.ۤۤۦۣ;
                        if ((C729.ۣۢۡۨ ^ (C1179.ۣۧۧۨ + 5093)) > 0) {
                            str4 = "ۢۧ۠";
                            break label3;
                        }
                        C134.m666();
                        i2 = C660.m6028("ۦۦ");
                        continue;
                    case 1749819: {
                        int i5 = i3 ^ 0xE9;
                        try {
                            byte[] arr = C1058.ۥۣۡۤ(str, i5);
                            str2 = new String(arr, ۡۨۤ.m1588(C405.m1849(m6996(), 18, C729.ۣۢۡۨ ^ 0x112, 899)));
                        } catch (Exception e2) {
                            return str3;
                        }
                        if (C1129.ۤۡۡۡ() > 0) {
                            break;
                        }
                        i2 = ۦۦۣۦ.m1509("ۢ۠ۧ");
                        continue;
                    }
                    case 1750534:
                        str3 = C358.ۤۨۢ();
                        if (ۥۥۡ.f2371 < 0) {
                            str5 = "ۦۦ";
                            break label4;
                        }
                        C1107.ۦۥۤۡ();
                        break;
                    case 1752460:
                        return str3;
                    case 1754505:
                        if (C683.ۤۦۥۨ / (C405.ۣۨۧۧ ^ 0xCD0) == 0) {
                            i2 = ۥۨۢ.f628 + C641.f1925 + 1748074;
                            continue;
                        }
                        C1130.f4238 = 50;
                        str4 = "ۣۣۡ";
                        break label3;
                    default:
                        continue;
                }
                str5 = "۠ۤۧ";
            }
            i2 = C628.m5619(str5);
        }
        i2 = C1058.m9410(str4);
    }
}
```

## Plugin-deobfuscated output

```java
/*
 * dex-rs deobf: 11 folds; strings: ""
 */
public static String t(String str) {
    int i = 0;
    String str2 = null;
    String str3 = null;
    label4: while (true) {
        boolean z2 = C1130.m10383(str);
        int i2 = 0x1AB760 ^ (C1052.f3755 % ۢۦۢۧ.f111);
        while (true) {
            String str4;
            label6: {
                String str5;
                String str6;
                label7: {
                    switch (i2) {
                        case 56326:
                            i2 = C683.ۤۦۥۨ * ۡۨۤ.f690 + 1573403;
                            continue;
                        case 1747750:
                            continue label4;
                        case 1747811:
                            return str2;
                        case 1748857:
                            return str2;
                        case 1749609:
                            i = C1053.ۤۤۦۣ;
                            if ((C729.ۣۢۡۨ ^ (C1179.ۣۧۧۨ + 5093)) > 0) {
                                str4 = "ۢۧ۠";
                                break label6;
                            }
                            C134.m666();
                        case 56512:
                            if (z2) {
                                return str3;
                            }
                        case 1754443:
                            str4 = "ۢ۠ۧ";
                            break label6;
                        case 1749819: {
                            int i3 = i ^ 0xE9;
                            try {
                                byte[] arr = C1058.ۥۣۡۤ(str, i3);
                                str2 = new String(arr, ۡۨۤ.m1588(C405.m1849(m6996(), 18, 5, 899)));
                            } catch (Exception e2) {
                                return str3;
                            }
                            break;
                        }
                        case 1750534:
                            if (ۥۥۡ.f2371 < 0) {
                                str5 = "ۦۦ";
                                str6 = "";
                                break label7;
                            }
                            C1107.ۦۥۤۡ();
                            str3 = "";
                            break;
                        ...
```

## Interactive evaluation (`dexrs eval`)

```text
status: returned
value: "https://example.com"
mutated_statics:
  Lcom/tjmonh/android/MainActivity;->short:[S = short[475] [515, 524, ...]
fuel_used: 5744
```
