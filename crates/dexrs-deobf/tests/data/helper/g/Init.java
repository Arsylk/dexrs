package g;

import java.util.Base64;

/** A class initialiser naming java.util.Base64 (API 26) under a handler for Throwable. */
public class Init {
    static String K;

    static {
        try {
            K = new String(Base64.getDecoder().decode("aGVsbG8="), "UTF-8");
        } catch (Throwable t) {
            K = "old";
        }
    }
}
