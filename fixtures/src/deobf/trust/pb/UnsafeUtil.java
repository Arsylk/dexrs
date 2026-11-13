// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package pb;

import java.lang.reflect.Field;
import sun.misc.Unsafe;

/**
 * protobuf-lite's {@code UnsafeUtil}: the {@code sun.misc.Unsafe} instance, read reflectively,
 * and the offsets of the fields the schemas write. A write whose offset does not resolve may
 * reach an instance field of the value's kind of the classes its object may be an instance
 * of, never a static one, which no offset of Android's Unsafe names (docs/DEOBF.md section
 * 4.3, section 3.6 P18). Nothing in the program names {@code staticFieldOffset} or
 * {@code staticFieldBase}. No method takes an offset as an argument: every offset written
 * through is one {@code objectFieldOffset} returned for a field of the written object's class,
 * so that execution equivalence never writes through an offset it made up.
 */
final class UnsafeUtil {
    static final Unsafe UNSAFE = load();

    private UnsafeUtil() {
    }

    private static Unsafe load() {
        try {
            Field f = Unsafe.class.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            return (Unsafe) f.get(null);
        } catch (ReflectiveOperationException e) {
            return null;
        }
    }

    static long objectFieldOffset(Field f) {
        return UNSAFE.objectFieldOffset(f);
    }
}
