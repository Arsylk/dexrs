# AliCrackme_1: `BigInteger` + Chained Reflection Collapse

- **Sample:** `AliCrackme_1.apk`
- **SHA-256:** `aab9efacc11e9d7e80307a3da29451516f3e3efc6b6386b5693b2e498dac9125`
- **Class / Method:** `k2015.a1.Check.check(String)`
- **Command:**
  ```bash
  dexrs decompile sample.apk \
    --class k2015.a1.Check \
    --plugins string-decrypt,smart-naming \
    -P string-decrypt.min-sdk=21
  ```

## What `dexrs` did

1. Reconstructed local mutable `byte[]` buffers and evaluated in-place arithmetic mutations in `dexrs-vm`.
2. Delegated `BigInteger` arithmetic (`new BigInteger(byte[])`, `.divide(...)`, `.toByteArray()`) to the isolated `jdkhelper` (`java.base` allowlist, zero target bytecode loaded).
3. Folded `new String(byte[], "UTF-8")` into constant class and method names.
4. Resolved chained `Class.forName(...)`, `Class.getMethod(...)`, `setAccessible(true)`, and `Method.invoke(...)` back into direct Java calls.
5. Eliminated dead reflection setup and renamed locals from inferred types via `smart-naming`, reducing the method from **5,578 lines** to **61 lines** of recompilable Java.

## Raw decompile (without plugins)

Excerpt from the 5,578-line raw method:

```java
byte[] arr = new byte[]{0x21, (byte) 0xA1, 0x74, (byte) 0xFE, 0x5E, ...};
arr[1] -= arr[12];
BigInteger bigInteger = new BigInteger(arr);
Class<?> cls = Class.forName(new String(
    bigInteger.divide(BigInteger.valueOf((long) (arr[11] + 60))).toByteArray(), "UTF-8"));
Method method = cls.getMethod(..., null);
method.setAccessible(true);
char[] arr3 = (char[]) method.invoke(str, new Object[0]);
```

## Plugin-deobfuscated output

```java
/*
 * dex-rs deobf: 32 folds; strings: "9527", "4680", "1290"
 */
public static boolean check(String str1) {
    MathContext mathContext = MathContext.DECIMAL64;
    long j1 = (long) Integer.parseInt(str1);
    BigDecimal bigDecimal1 = BigDecimal.valueOf(0L, 0);
    BigDecimal bigDecimal2 = BigDecimal.valueOf(4L, 0);
    if (System.out == null) {
        return "9527".equals(str1);
    }
    int i = 1;
    String str2 = str1;
    String str3 = null;
    long j2 = j1;
    BigDecimal bigDecimal3 = bigDecimal1;
    while (i < 1001) {
        str3 = str2.toString();
        BigDecimal bigDecimal4 = bigDecimal3.add(
            bigDecimal2.divide(BigDecimal.valueOf((long) i, 0), mathContext), mathContext);
        BigDecimal bigDecimal5 = bigDecimal4.add(
            bigDecimal2.divide(BigDecimal.valueOf((long) -(i + 2), 0), mathContext), mathContext);
        j2 += (long) i;
        i += 4;
        bigDecimal3 = bigDecimal5;
    }
    str2.hashCode();
    long j3 = bigDecimal3.scaleByPowerOfTen(
        (int) (7L + (1L + j2) * j2 * (2L + j2) % 6L)).longValue();
    return j3 % 1000000L + 124750L == j2;
}
```
