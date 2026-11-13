// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package pb;

/**
 * A generated message class: its fields are written through Unsafe offsets that the schema
 * finds by name ({@link Schema}), and it holds a key table. The lookup by a name the facts
 * cannot read may obtain any field of this class, the table included (docs/DEOBF.md section
 * 4.4); only trust-statics sets that aside (section 4.1 (b)).
 */
public final class Msg {
    static long[] K = new long[2];

    static {
        K[0] = 1015469140L;
        K[1] = 986560349L;
    }

    Object name_;

    Object value_;
}
