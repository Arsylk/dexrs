// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package tp;

import java.lang.reflect.Field;

/**
 * The deliberate violation of trust-statics (docs/DEOBF.md section 13.1): the static
 * initialiser fills a decoy key table, and {@link #install} replaces it through a
 * {@code Field.set} whose name is computed at run time. With trust-statics the stage folds
 * reads of the decoy, wrong by design once {@link #installed} has run (it returns 5678 where
 * the folded code returns 1234); with trust-statics=false the write may reach every field of
 * this class (section 4.3) and nothing folds. The table is not final: the JVM refuses a
 * {@code Field.set} of a static final field even after {@code setAccessible(true)}.
 */
public final class Tamper {
    private static long[] KEY = new long[3];

    static {
        KEY[0] = 923166002L;
        KEY[1] = 1492555893L;
        KEY[2] = 1498874886L;
    }

    private Tamper() {
    }

    /** 1234 with the decoy table, 5678 once {@link #installed} ran. */
    public static int secret() {
        return (int) KEY[1] ^ 1492556967;
    }

    public static void install(String field, long[] table) throws ReflectiveOperationException {
        Field f = Tamper.class.getDeclaredField(field);
        f.setAccessible(true);
        f.set(null, table);
    }

    /** Replaces the table, then reads it: 5678. */
    public static int installed() throws ReflectiveOperationException {
        char[] name = {'Y', 'E', 'K'};
        for (int i = 0, j = name.length - 1; i < j; i++, j--) {
            char c = name[i];
            name[i] = name[j];
            name[j] = c;
        }
        install(new String(name), new long[] {923166002L, 1492552329L, 1498874886L});
        return secret();
    }
}
