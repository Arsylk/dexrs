// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package pb;

import java.lang.reflect.Field;

/**
 * A message class written through an Unsafe offset of a {@code Field} the caller supplies:
 * nothing in the program looks this class up, so only the Unsafe write could reach it, and
 * that write reaches instance fields only (docs/DEOBF.md section 4.3, section 3.6 P18). Its
 * table folds with and without trust-statics.
 */
public final class Wire {
    static long[] K = new long[2];

    static {
        K[0] = 1020981928L;
        K[1] = 1936251704L;
    }

    Object payload_;

    public static void set(Wire target, Field field, Object value) {
        if (target == null || field.getDeclaringClass() != Wire.class || field.getType() != Object.class) {
            throw new IllegalArgumentException("not an Object field of a Wire");
        }
        UnsafeUtil.UNSAFE.putObject(target, UnsafeUtil.objectFieldOffset(field), value);
    }
}
