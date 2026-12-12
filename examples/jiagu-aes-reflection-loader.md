# Jiagu DEX Loader: Hex/XOR Decryptor, `String.format`, and Reflection

- **Sample:** Unpacked DEX loader (Korean-Jamo obfuscated class `d.j1`)
- **SHA-256:** `eca8f53f5c42c625a545052d6123c9091d15724fd02b385b3bedf57b617f4c50`
- **Class / Method:** `d.j1.ㅏ(byte[])` (payload AES-CBC decryptor) and `d.j1.attachBaseContextEx(Context)`
- **Command:**
  ```bash
  dexrs decompile sample.dex \
    --class d.j1 \
    --plugins string-decrypt,cfg-deobf \
    -P string-decrypt.min-sdk=21
  ```
  *(Raw `.dex` files have no `AndroidManifest.xml`, so `-P string-decrypt.min-sdk=21` specifies the target API level; on APKs, `dexrs` reads `minSdkVersion` from `AndroidManifest.xml` automatically.)*

## What `dexrs` did

1. Executed the hex-to-bytes XOR decryptor `d.j1.l4(String)` in `dexrs-vm`, including its internal `String.format("%s%s", "\\", "u")` and `StringBuilder` Unicode-escape decoding.
2. Propagated decrypted strings into `String.format("%-16s", "h042")` -> `"h042            "` and `.replace(" ", "0")` -> `"h042000000000000"`, exposing the 16-byte AES key/IV directly as a string literal.
3. Folded `Class.forName(l4(...))` into `Cipher.class` and decrypted `"getInstance"`, `"AES/CBC/PKCS5Padding"`, `"init"`, and `"doFinal"`.
4. Identified `v270()` and `r7408()` as pure unused decoy calls and stripped them.
5. Across `d.j1`, recovered **59 encrypted strings** (package name, `.jiagu` paths, ABI library names, `ActivityThread`/`LoadedApk` reflection targets, and the AES key).

## Raw decompile (without plugins)

```java
public static byte[] ㅏ(byte[] arr) {
    byte[] arr2;
    try {
        v270();
        String str = l4("012b03293b030d87");
        Object[] arr3 = new Object[1];
        v270();
        r7408();
        arr3[0] = l4("056c67e727");
        String str2 = String.format(str, arr3);
        v270();
        r7408();
        v270();
        byte[] arr4 = str2.replace(" ", "0").getBytes(StandardCharsets.UTF_8);
        v270();
        SecretKeySpec secretKeySpec = new SecretKeySpec(arr4, "AES");
        IvParameterSpec ivParameterSpec = new IvParameterSpec(arr4);
        v270();
        Class<?> cls = Class.forName(l4("06fb39fc397feab9fd3f7d7cbaeab13b7d7b38fd"));
        v270();
        r7408();
        String str3 = l4("058dcdef48ac0fef4dac0dcd");
        Method method = cls.getMethod(str3, new Class[]{String.class});
        Object[] arr5 = new Object[1];
        v270();
        arr5[0] = l4("036b4bfb187b737b18e33b7bfbc8e36a42422a125a");
        Object obj = method.invoke(null, arr5);
        v270();
        String str4 = l4("04f787f726");
        Method method2 = cls.getMethod(str4, new Class[]{int.class, Key.class, AlgorithmParameterSpec.class});
        Integer num = 2;
        method2.invoke(obj, new Object[]{num, secretKeySpec, ivParameterSpec});
        v270();
        r7408();
        String str5 = l4("01a9bfedb3bda3b9");
        Method method3 = cls.getMethod(str5, new Class[]{byte[].class});
        arr2 = ㅓ((byte[]) method3.invoke(obj, new Object[]{arr}));
    } catch (Exception e) {
        v270();
        return null;
    }
    v270();
    return arr2;
}
```

## Plugin-deobfuscated output

```java
/*
 * dex-rs deobf: 7 folds; strings: "h042000000000000", "getInstance", "AES/CBC/PKCS5Padding", "init", "doFinal"
 */
public static byte[] ㅏ(byte[] arr) {
    try {
        Charset charset = StandardCharsets.UTF_8;
        byte[] arr2 = "h042000000000000".getBytes(charset);
        SecretKeySpec secretKeySpec = new SecretKeySpec(arr2, "AES");
        IvParameterSpec ivParameterSpec = new IvParameterSpec(arr2);
        Method method = Cipher.class.getMethod("getInstance", new Class[]{String.class});
        Object obj = method.invoke(null, new Object[]{"AES/CBC/PKCS5Padding"});
        Method method2 = Cipher.class.getMethod("init", new Class[]{int.class, Key.class, AlgorithmParameterSpec.class});
        Integer num = 2;
        method2.invoke(obj, new Object[]{num, secretKeySpec, ivParameterSpec});
        Method method3 = Cipher.class.getMethod("doFinal", new Class[]{byte[].class});
        return ㅓ((byte[]) method3.invoke(obj, new Object[]{arr}));
    } catch (Exception e) {
        return null;
    }
}
```
