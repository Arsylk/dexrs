package jdkhelper;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * A small JSON reader and writer (RFC 8259) over plain Java values: {@code null}, {@link Boolean},
 * {@link String}, {@link Long} (integers that fit), {@link BigInteger} (larger integers),
 * {@link Double} (numbers with a fraction or an exponent), {@link List} and {@link Map} with
 * string keys in insertion order. Strings may hold lone surrogates: the writer escapes every
 * UTF-16 unit outside printable ASCII as {@code \}{@code uXXXX}, so its output is plain ASCII
 * and survives any transport, and the reader turns such escapes back into the same units.
 */
final class Json {
    private Json() {}

    /** The deepest nesting the reader accepts. */
    static final int MAX_DEPTH = 1000;
    /**
     * The most values (objects, arrays and scalars) one {@link #parse} builds, and the most
     * objects and arrays: a frame's tree stays well inside the helper's fixed heap (a boxed
     * scalar costs about 50 bytes, an object about 250), so a frame past them is refused while
     * it is read, never answered with an out-of-memory error. The client's caps on a request
     * (dexrs's {@code MAX_REQUEST_ELEMENTS} and {@code MAX_REQUEST_VALUES}) keep every frame it
     * sends below both.
     */
    static final long MAX_VALUES = 1L << 24;
    /** See {@link #MAX_VALUES}. */
    static final long MAX_CONTAINERS = 1L << 20;

    /** Malformed JSON text, with the UTF-16 offset where reading stopped. */
    static class ParseException extends Exception {
        private static final long serialVersionUID = 1L;

        ParseException(String message, int at) {
            super(message + " at offset " + at);
        }
    }

    /** A JSON text with more values than {@link #MAX_VALUES} or {@link #MAX_CONTAINERS}. */
    static final class TooLarge extends ParseException {
        private static final long serialVersionUID = 1L;

        TooLarge(String message, int at) {
            super(message, at);
        }
    }

    /** A JSON value of the wrong shape for what a caller expected. */
    static final class ShapeException extends RuntimeException {
        private static final long serialVersionUID = 1L;

        ShapeException(String message) {
            super(message);
        }
    }

    /** Reads one JSON value that makes up all of {@code text} (surrounding whitespace allowed). */
    static Object parse(String text) throws ParseException {
        Reader r = new Reader(text);
        r.skipWhitespace();
        Object value = r.value(0);
        r.skipWhitespace();
        if (r.pos != text.length()) {
            throw new ParseException("trailing characters", r.pos);
        }
        return value;
    }

    private static final class Reader {
        private final String s;
        private int pos;
        private long values;
        private long containers;

        Reader(String s) {
            this.s = s;
        }

        void skipWhitespace() {
            while (pos < s.length()) {
                char c = s.charAt(pos);
                if (c != ' ' && c != '\t' && c != '\n' && c != '\r') {
                    return;
                }
                pos++;
            }
        }

        Object value(int depth) throws ParseException {
            if (depth > MAX_DEPTH) {
                throw new ParseException("nesting deeper than " + MAX_DEPTH, pos);
            }
            if (++values > MAX_VALUES) {
                throw new TooLarge("more than " + MAX_VALUES + " JSON values", pos);
            }
            if (pos >= s.length()) {
                throw new ParseException("unexpected end of input", pos);
            }
            char c = s.charAt(pos);
            switch (c) {
                case '{':
                    return object(depth);
                case '[':
                    return array(depth);
                case '"':
                    return string();
                case 't':
                    literal("true");
                    return Boolean.TRUE;
                case 'f':
                    literal("false");
                    return Boolean.FALSE;
                case 'n':
                    literal("null");
                    return null;
                default:
                    if (c == '-' || (c >= '0' && c <= '9')) {
                        return number();
                    }
                    throw new ParseException("unexpected character '" + c + "'", pos);
            }
        }

        private void literal(String word) throws ParseException {
            if (!s.startsWith(word, pos)) {
                throw new ParseException("expected " + word, pos);
            }
            pos += word.length();
        }

        private void expect(char c) throws ParseException {
            if (pos >= s.length() || s.charAt(pos) != c) {
                throw new ParseException("expected '" + c + "'", pos);
            }
            pos++;
        }

        private void container() throws ParseException {
            if (++containers > MAX_CONTAINERS) {
                throw new TooLarge("more than " + MAX_CONTAINERS + " JSON objects and arrays", pos);
            }
        }

        private Map<String, Object> object(int depth) throws ParseException {
            container();
            expect('{');
            Map<String, Object> out = new LinkedHashMap<>();
            skipWhitespace();
            if (pos < s.length() && s.charAt(pos) == '}') {
                pos++;
                return out;
            }
            while (true) {
                skipWhitespace();
                int at = pos;
                String key = string();
                skipWhitespace();
                expect(':');
                skipWhitespace();
                Object v = value(depth + 1);
                if (out.containsKey(key)) {
                    throw new ParseException("duplicate key \"" + key + "\"", at);
                }
                out.put(key, v);
                skipWhitespace();
                if (pos < s.length() && s.charAt(pos) == ',') {
                    pos++;
                    continue;
                }
                expect('}');
                return out;
            }
        }

        private List<Object> array(int depth) throws ParseException {
            container();
            expect('[');
            List<Object> out = new ArrayList<>();
            skipWhitespace();
            if (pos < s.length() && s.charAt(pos) == ']') {
                pos++;
                return out;
            }
            while (true) {
                skipWhitespace();
                out.add(value(depth + 1));
                skipWhitespace();
                if (pos < s.length() && s.charAt(pos) == ',') {
                    pos++;
                    continue;
                }
                expect(']');
                return out;
            }
        }

        private String string() throws ParseException {
            expect('"');
            StringBuilder b = new StringBuilder();
            while (true) {
                if (pos >= s.length()) {
                    throw new ParseException("unterminated string", pos);
                }
                char c = s.charAt(pos++);
                if (c == '"') {
                    return b.toString();
                }
                if (c < 0x20) {
                    throw new ParseException("control character in string", pos - 1);
                }
                if (c != '\\') {
                    b.append(c);
                    continue;
                }
                if (pos >= s.length()) {
                    throw new ParseException("unterminated escape", pos);
                }
                char e = s.charAt(pos++);
                switch (e) {
                    case '"':
                    case '\\':
                    case '/':
                        b.append(e);
                        break;
                    case 'b':
                        b.append('\b');
                        break;
                    case 'f':
                        b.append('\f');
                        break;
                    case 'n':
                        b.append('\n');
                        break;
                    case 'r':
                        b.append('\r');
                        break;
                    case 't':
                        b.append('\t');
                        break;
                    case 'u':
                        if (pos + 4 > s.length()) {
                            throw new ParseException("short \\u escape", pos);
                        }
                        int unit = 0;
                        for (int i = 0; i < 4; i++) {
                            int d = Character.digit(s.charAt(pos + i), 16);
                            if (d < 0) {
                                throw new ParseException("bad \\u escape", pos);
                            }
                            unit = unit * 16 + d;
                        }
                        pos += 4;
                        b.append((char) unit);
                        break;
                    default:
                        throw new ParseException("bad escape \\" + e, pos - 1);
                }
            }
        }

        private Object number() throws ParseException {
            int start = pos;
            if (s.charAt(pos) == '-') {
                pos++;
            }
            int intStart = pos;
            while (pos < s.length() && s.charAt(pos) >= '0' && s.charAt(pos) <= '9') {
                pos++;
            }
            if (pos == intStart) {
                throw new ParseException("digit expected", pos);
            }
            if (s.charAt(intStart) == '0' && pos - intStart > 1) {
                throw new ParseException("leading zero", intStart);
            }
            boolean integral = true;
            if (pos < s.length() && s.charAt(pos) == '.') {
                integral = false;
                pos++;
                int f = pos;
                while (pos < s.length() && s.charAt(pos) >= '0' && s.charAt(pos) <= '9') {
                    pos++;
                }
                if (pos == f) {
                    throw new ParseException("digit expected after '.'", pos);
                }
            }
            if (pos < s.length() && (s.charAt(pos) == 'e' || s.charAt(pos) == 'E')) {
                integral = false;
                pos++;
                if (pos < s.length() && (s.charAt(pos) == '+' || s.charAt(pos) == '-')) {
                    pos++;
                }
                int f = pos;
                while (pos < s.length() && s.charAt(pos) >= '0' && s.charAt(pos) <= '9') {
                    pos++;
                }
                if (pos == f) {
                    throw new ParseException("digit expected in exponent", pos);
                }
            }
            String text = s.substring(start, pos);
            if (!integral) {
                return Double.valueOf(text);
            }
            if (pos - intStart <= 18) {
                return Long.parseLong(text);
            }
            BigInteger big = new BigInteger(text);
            return big.bitLength() < 64 ? (Object) big.longValue() : big;
        }
    }

    /** The compact JSON text of {@code value}: no whitespace, ASCII only. */
    static String write(Object value) {
        StringBuilder b = new StringBuilder();
        write(b, value, null, 0);
        return b.toString();
    }

    /** The JSON text of {@code value} indented by two spaces per level, with a final newline. */
    static String pretty(Object value) {
        StringBuilder b = new StringBuilder();
        write(b, value, "  ", 0);
        b.append('\n');
        return b.toString();
    }

    private static void newline(StringBuilder b, String indent, int level) {
        if (indent != null) {
            b.append('\n');
            for (int i = 0; i < level; i++) {
                b.append(indent);
            }
        }
    }

    private static boolean scalar(Object v) {
        return !(v instanceof Map) && !(v instanceof List);
    }

    private static void write(StringBuilder b, Object v, String indent, int level) {
        if (v == null) {
            b.append("null");
        } else if (v instanceof String) {
            quote(b, (String) v);
        } else if (v instanceof Boolean || v instanceof Long || v instanceof Integer
                || v instanceof BigInteger || v instanceof Short || v instanceof Byte) {
            b.append(v);
        } else if (v instanceof Double || v instanceof Float) {
            double d = ((Number) v).doubleValue();
            if (Double.isNaN(d) || Double.isInfinite(d)) {
                throw new IllegalArgumentException("JSON has no " + d);
            }
            b.append(d);
        } else if (v instanceof Map) {
            Map<?, ?> m = (Map<?, ?>) v;
            if (m.isEmpty()) {
                b.append("{}");
                return;
            }
            b.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> e : m.entrySet()) {
                if (!first) {
                    b.append(',');
                }
                first = false;
                newline(b, indent, level + 1);
                quote(b, String.valueOf(e.getKey()));
                b.append(indent == null ? ":" : ": ");
                write(b, e.getValue(), indent, level + 1);
            }
            newline(b, indent, level);
            b.append('}');
        } else if (v instanceof List) {
            List<?> l = (List<?>) v;
            if (l.isEmpty()) {
                b.append("[]");
                return;
            }
            boolean flat = indent == null || l.stream().allMatch(Json::scalar);
            b.append('[');
            boolean first = true;
            for (Object e : l) {
                if (!first) {
                    b.append(flat && indent != null ? ", " : ",");
                }
                first = false;
                if (!flat) {
                    newline(b, indent, level + 1);
                }
                write(b, e, indent, level + 1);
            }
            if (!flat) {
                newline(b, indent, level);
            }
            b.append(']');
        } else {
            throw new IllegalArgumentException("not a JSON value: " + v.getClass().getName());
        }
    }

    private static final char[] HEX = "0123456789abcdef".toCharArray();

    /**
     * The text of a frame: {@code bytes} decoded as UTF-8, strictly (a malformed sequence is a
     * {@link ParseException}, never a replacement character).
     */
    static String utf8(byte[] bytes) throws ParseException {
        // Checked in place, then decoded once: a CharsetDecoder would hold a char buffer twice
        // the frame's size next to the frame and the string.
        int i = 0;
        while (i < bytes.length) {
            int b = bytes[i] & 0xff;
            int n;
            int lo = 0x80;
            int hi = 0xbf;
            if (b < 0x80) {
                i++;
                continue;
            } else if (b >= 0xc2 && b <= 0xdf) {
                n = 1;
            } else if (b >= 0xe0 && b <= 0xef) {
                n = 2;
                if (b == 0xe0) {
                    lo = 0xa0;
                } else if (b == 0xed) {
                    hi = 0x9f;
                }
            } else if (b >= 0xf0 && b <= 0xf4) {
                n = 3;
                if (b == 0xf0) {
                    lo = 0x90;
                } else if (b == 0xf4) {
                    hi = 0x8f;
                }
            } else {
                throw new ParseException("malformed UTF-8", i);
            }
            if (i + n >= bytes.length) {
                throw new ParseException("malformed UTF-8", i);
            }
            for (int k = 1; k <= n; k++) {
                int c = bytes[i + k] & 0xff;
                if (k == 1 ? c < lo || c > hi : c < 0x80 || c > 0xbf) {
                    throw new ParseException("malformed UTF-8", i);
                }
            }
            i += n + 1;
        }
        return new String(bytes, java.nio.charset.StandardCharsets.UTF_8);
    }

    /** Appends {@code s} as a JSON string, escaping every unit outside printable ASCII. */
    static void quote(StringBuilder b, String s) {
        b.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"':
                    b.append("\\\"");
                    break;
                case '\\':
                    b.append("\\\\");
                    break;
                case '\n':
                    b.append("\\n");
                    break;
                case '\r':
                    b.append("\\r");
                    break;
                case '\t':
                    b.append("\\t");
                    break;
                case '\b':
                    b.append("\\b");
                    break;
                case '\f':
                    b.append("\\f");
                    break;
                default:
                    if (c < 0x20 || c > 0x7e) {
                        b.append("\\u");
                        for (int shift = 12; shift >= 0; shift -= 4) {
                            b.append(HEX[(c >> shift) & 0xf]);
                        }
                    } else {
                        b.append(c);
                    }
            }
        }
        b.append('"');
    }

    // ---------------------------------------------------------------------------------------
    // Typed access for readers of input documents.

    /** {@code v} as an object, or a {@link ShapeException} naming {@code what}. */
    @SuppressWarnings("unchecked")
    static Map<String, Object> object(Object v, String what) {
        if (v instanceof Map) {
            return (Map<String, Object>) v;
        }
        throw new ShapeException(what + " must be an object");
    }

    /** {@code v} as an array, or a {@link ShapeException} naming {@code what}. */
    @SuppressWarnings("unchecked")
    static List<Object> array(Object v, String what) {
        if (v instanceof List) {
            return (List<Object>) v;
        }
        throw new ShapeException(what + " must be an array");
    }

    /** {@code v} as a string, or a {@link ShapeException} naming {@code what}. */
    static String string(Object v, String what) {
        if (v instanceof String) {
            return (String) v;
        }
        throw new ShapeException(what + " must be a string");
    }

    /** {@code v} as a 64-bit integer, or a {@link ShapeException} naming {@code what}. */
    static long integer(Object v, String what) {
        if (v instanceof Long) {
            return (Long) v;
        }
        throw new ShapeException(what + " must be an integer between -2^63 and 2^63-1");
    }

    /** The member {@code key} of {@code o} as a list of strings; empty when absent or null. */
    static List<String> strings(Map<String, Object> o, String key) {
        Object v = o.get(key);
        List<String> out = new ArrayList<>();
        if (v == null) {
            return out;
        }
        for (Object e : array(v, key)) {
            out.add(string(e, key + " element"));
        }
        return out;
    }

    /** The member {@code key} of {@code o} as a string; {@code fallback} when absent or null. */
    static String optString(Map<String, Object> o, String key, String fallback) {
        Object v = o.get(key);
        return v == null ? fallback : string(v, key);
    }

    /** The member {@code key} of {@code o} as an integer; {@code fallback} when absent or null. */
    static long optInteger(Map<String, Object> o, String key, long fallback) {
        Object v = o.get(key);
        return v == null ? fallback : integer(v, key);
    }

    /** The member {@code key} of {@code o}, which must be present. */
    static Object required(Map<String, Object> o, String key, String what) {
        if (!o.containsKey(key) || o.get(key) == null) {
            throw new ShapeException(what + " lacks \"" + key + "\"");
        }
        return o.get(key);
    }
}
