// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package pb;

import java.lang.reflect.Field;

/**
 * protobuf-lite's {@code MessageSchema}: the field names come from the message info (data),
 * are looked up on the message class ({@code reflectField}), and their offsets are kept in a
 * table that the setters write through.
 */
public final class Schema {
    private final long[] offsets;

    public Schema(String info) {
        String[] names = info.split(",");
        offsets = new long[names.length];
        for (int i = 0; i < names.length; i++) {
            offsets[i] = UnsafeUtil.objectFieldOffset(reflectField(names[i]));
        }
    }

    private static Field reflectField(String name) {
        try {
            return Msg.class.getDeclaredField(name);
        } catch (NoSuchFieldException e) {
            throw new RuntimeException("Field " + name + " not found in " + Msg.class.getName());
        }
    }

    public void setObject(Msg message, int field, Object value) {
        if (message == null) {
            throw new NullPointerException("message");
        }
        UnsafeUtil.UNSAFE.putObject(message, offsets[field], value);
    }
}
