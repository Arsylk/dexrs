package fx.java.strings;

/** String constants that stress MUTF-8, string switches and StringBuilder chains. */
public class Strings {

    public static final String ASCII = "plain ascii";
    /** Two-byte MUTF-8 sequences. */
    public static final String LATIN = "h\u00e9llo w\u00f6rld \u00f1 \u0101 \u03a9";
    /** Three-byte sequences. */
    public static final String CJK = "\u65e5\u672c\u8a9e\u30c6\u30ad\u30b9\u30c8 \u20ac \u2713";
    /** Surrogate pairs: each code point is two three-byte sequences in MUTF-8. */
    public static final String EMOJI = "smile \ud83d\ude00 flag \ud83c\uddf5\ud83c\uddf1 end";
    /** Highest surrogate pair, lowest pair, and a lone high surrogate. */
    public static final String SURROGATES = "\udbff\udfff\ud800\udc00\ud800";
    /** Embedded NUL is encoded as C0 80, not as a zero byte. */
    public static final String NUL = "a\u0000b";
    public static final String ONLY_NUL = "\u0000";
    public static final String CONTROLS = "\t\n\r\u0001\u001f\"\\'\u007f";
    public static final String MAX_CHARS = "\uffff\ufffe\u0080\u07ff\u0800";
    public static final String EMPTY = "";
    public static final String SPACE = " ";
    /** A string longer than any single-byte length field. */
    public static final String LONG = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            + "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /** Concatenation of every primitive and an object: a StringBuilder chain after desugaring. */
    public static String concat(String a, int b, long c, char d, boolean e, Object f, double g, float h) {
        return a + b + c + d + e + f + g + h;
    }

    /** Concatenation with constants folded by javac. */
    public static String withConstants(int n) {
        return "n=" + n + ", ascii=" + ASCII + ", nul=" + NUL + 1 + 2L + 3.0f;
    }

    /** Explicit StringBuilder chain with every append overload. */
    public static String builder(String a, char[] cs) {
        return new StringBuilder(16)
                .append(a)
                .append('x')
                .append(1)
                .append(2L)
                .append(1.5f)
                .append(2.5)
                .append(true)
                .append((Object) null)
                .append(cs)
                .append(cs, 0, 1)
                .append((CharSequence) a, 0, 1)
                .insert(0, "<")
                .reverse()
                .toString();
    }

    /** Switch on strings whose hash codes collide and strings outside ASCII. */
    public static int onString(String s) {
        switch (s) {
            case "":
                return 0;
            case "Aa":
                return 1;
            case "BB":
                return 2;
            case "\u65e5\u672c":
                return 3;
            case "\ud83d\ude00":
                return 4;
            case "a\u0000b":
                return 5;
            default:
                return -1;
        }
    }

    /** Comparisons and searches. */
    public static boolean compare(String a, String b) {
        return a.equals(b) || a.equalsIgnoreCase(b) || a.compareTo(b) < 0 || a.contains(b) || a.startsWith(b);
    }

    /** Character access and arithmetic. */
    public static int digitSum(String s) {
        int sum = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c >= '0' && c <= '9') {
                sum += c - '0';
            }
        }
        return sum;
    }

    /** Code point iteration handles surrogate pairs. */
    public static int codePoints(String s) {
        int n = 0;
        for (int i = 0; i < s.length(); ) {
            int cp = s.codePointAt(i);
            i += Character.charCount(cp);
            n++;
        }
        return n;
    }

    /** Repetition through a builder in a loop. */
    public static String repeat(String s, int n) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < n; i++) {
            sb.append(s);
        }
        return sb.toString();
    }

    /** Formatting, interning, conversions. */
    public static String misc(int n, char[] cs, byte[] bytes) {
        String a = String.format("%d-%s", n, ASCII);
        String b = String.valueOf(cs).intern();
        String c = new String(bytes, java.nio.charset.StandardCharsets.UTF_8);
        String d = Integer.toString(n) + Integer.toHexString(n) + Long.toString(n);
        return a + b + c + d + LONG.substring(0, 4) + LONG.length();
    }

    /** All the constants read back, so the strings are referenced from code too. */
    public static String[] all() {
        return new String[] {
            ASCII, LATIN, CJK, EMOJI, SURROGATES, NUL, ONLY_NUL, CONTROLS, MAX_CHARS, EMPTY, SPACE, LONG,
        };
    }

    /** String literals used only inline. */
    public static String inline(boolean f) {
        return f ? "inline \u00e9\u4e2d\ud83d\ude00" : "other\u0000inline";
    }
}
