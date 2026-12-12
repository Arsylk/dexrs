# Vultur Spyware: `fill-array-data` `char[]` String Obfuscation

- **Sample:** Vultur APK
- **SHA-256:** `f4d7e9ec4eda034c29b8d73d479084658858f56e67909c2ffedf9223d7ca9bd2`
- **Class / Method:** `com.appsmastersafey.lib.AcService.<clinit>()`
- **Command:**
  ```bash
  dexrs decompile sample.apk \
    --class com.appsmastersafey.lib.AcService \
    --plugins string-decrypt
  ```

## What `dexrs` did

1. Read `minSdkVersion = 26` automatically from binary `AndroidManifest.xml`.
2. Reconstructed each local `new-array [C` + `fill-array-data` payload in SSA IR.
3. Folded `String.valueOf(char[])` into constant UTF-16 string literals in `dexrs-vm`.
4. Eliminated unused `String.valueOf(new char[]{...})` decoy expressions after proving they cannot throw, leaving only live static field initializers (`50+` strings recovered in `AcService` and `167` methods folded across the APK).

## Raw decompile (without plugins)

```java
static {
    String.valueOf(new char[]{'a', 'd', 'm', 'i', 'n', '_', 'o', 'p', 'e', 'n', 'e', 'd'});
    String.valueOf(new char[]{'a', 'd', 'm', 'i', 'n', ':', 'a', 'c', 't', 'i', 'v', 'a', 't', 'e', 'd'});
    String.valueOf(new char[]{'a', 'd', 'm', 'i', 'n', ':', 'a', 'p', 'p', ':', 'c', 'l', 'i', 'c', 'k', 'e', 'd'});
    f = String.valueOf(new char[]{'c', 'o', 'm', 'p', 'l', 'e', 't', 'e'});
    g = String.valueOf(new char[]{'s', 'a', 'm', 's', '_', 'a', 'c', 'c', '_', 's', 't', 'a', 'r', 't'});
    String.valueOf(new char[]{'s', 'a', 'm', 's', '_', 'a', 'c', 'c', '_', 'e', 'n', 'd'});
    String.valueOf(new char[]{'p', 'e', 'r', 'm', 'i', 's', 's', 'i', 'o', 'n', 's', ':', 'w', 'r', 'i', 't', 'e', '_', 's', 't', 'o', 'r', 'a', 'g', 'e', ':', 'r', 'e', 'q', 'u', 'e', 's', 't', 'e', 'd'});
    String.valueOf(new char[]{'p', 'e', 'r', 'm', 'i', 's', 's', 'i', 'o', 'n', 's', ':', 'w', 'r', 'i', 't', 'e', '_', 's', 't', 'o', 'r', 'a', 'g', 'e', ':', 'g', 'r', 'a', 'n', 't', 'e', 'd'});
    String.valueOf(new char[]{'p', 'e', 'r', 'm', 'i', 's', 's', 'i', 'o', 'n', 's', ':', 'r', 'e', 'c', 'o', 'r', 'd', '_', 'a', 'u', 'd', 'i', 'o', ':', 'r', 'e', 'q', 'u', 'e', 's', 't', 'e', 'd'});
    String.valueOf(new char[]{'p', 'e', 'r', 'm', 'i', 's', 's', 'i', 'o', 'n', 's', ':', 'r', 'e', 'c', 'o', 'r', 'd', '_', 'a', 'u', 'd', 'i', 'o', ':', 'g', 'r', 'a', 'n', 't', 'e', 'd'});
    String.valueOf(new char[]{'c', 'l', 'o', 's', 'e', '_', 'd', 'i', 'a', 'l', 'o', 'g', ':', 's', 'h', 'o', 'w', 'e', 'd'});
    h = String.valueOf(new char[]{'u', 'n', 'i', 'n', 's', 't', 'a', 'l', 'l', 'e', 'd', ':', 's', 'h', 'o', 'w', 'e', 'd'});
}
```

## Plugin-deobfuscated output

```java
/*
 * dex-rs deobf: 5 folds; strings: "settings_openned", "vnc_enabled", "complete", "sams_acc_start", "uninstalled:showed"
 */
static {
    d = "settings_openned";
    e = "vnc_enabled";
    f = "complete";
    g = "sams_acc_start";
    h = "uninstalled:showed";
}
```
