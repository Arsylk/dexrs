package g;

import java.util.Base64;

/** The same initialiser under a handler for Exception, which no LinkageError reaches. */
public class InitE {
    static String K;

    static {
        try {
            K = new String(Base64.getDecoder().decode("aGVsbG8="), "UTF-8");
        } catch (Exception e) {
            K = "old";
        }
    }
}
