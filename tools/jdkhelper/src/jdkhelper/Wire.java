package jdkhelper;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The value form of {@code docs/PLUGINS.md} §4.4 as the helper reads and writes it: decoding is
 * as strict as {@code dexrs_plugin::WireValue::from_json} (kinds, ranges, descriptors, the
 * fit of reference-array elements, nesting), so a value either side accepts means the same on
 * both. Strings are UTF-16 units; a lone surrogate crosses as a {@code \}{@code uXXXX} escape
 * both ways ({@link Json}).
 */
final class Wire {
    private Wire() {}

    /** The deepest nesting of values accepted, as {@code MAX_VALUE_DEPTH} of the Rust side. */
    static final int MAX_DEPTH = 256;

    /** What a decoded value is. */
    enum Kind {
        /** A primitive: {@link Val#v} is the boxed value (a {@code float} or {@code double} as itself). */
        PRIM,
        /** A string: {@link Val#v} is the {@link String}. */
        STRING,
        /** A class literal: {@link Val#v} is its descriptor. */
        CLASS,
        /** {@code null} of {@link Val#desc}. */
        NULL,
        /** A value the stage did not prove constant. */
        UNKNOWN,
        /** A primitive array: {@link Val#v} is the Java array. */
        PRIM_ARRAY,
        /** A reference array: {@link Val#v} is a {@code Val[]}. */
        REF_ARRAY,
        /** A JDK object: {@link Val#v} is its {@link Recipe}. */
        OBJECT,
        /** A Protocol v2 session handle: {@link Val#v} is its {@link Long} handle id. */
        HANDLE
    }

    /** A decoded value with its type descriptor. */
    static final class Val {
        final Kind kind;
        final String desc;
        final Object v;

        Val(Kind kind, String desc, Object v) {
            this.kind = kind;
            this.desc = desc;
            this.v = v;
        }

        /** The number of elements {@code docs/DEOBF.md} §3.3 counts for this value. */
        long size() {
            switch (kind) {
                case STRING:
                    return ((String) v).length();
                case PRIM_ARRAY:
                    return java.lang.reflect.Array.getLength(v);
                case REF_ARRAY:
                    return ((Val[]) v).length;
                default:
                    return 0;
            }
        }
    }

    /** A JDK object described by the calls that build it. */
    static final class Recipe {
        final String type;
        final List<Step> steps;

        Recipe(String type, List<Step> steps) {
            this.type = type;
            this.steps = steps;
        }
    }

    /** One call (or static field read) of a recipe. */
    static final class Step {
        final String cls;
        final String name;
        final String desc;
        final List<Val> args;

        Step(String cls, String name, String desc, List<Val> args) {
            this.cls = cls;
            this.name = name;
            this.desc = desc;
            this.args = args;
        }
    }

    /** A request or value the helper refuses, with the reason (a deterministic reply). */
    static final class Refusal extends Exception {
        private static final long serialVersionUID = 1L;

        Refusal(String reason) {
            super(reason, null, false, false);
        }
    }

    // -----------------------------------------------------------------------------------
    // Descriptors (the DEX readers' rule, as dexrs_plugin::value checks them)

    /** The length of the type descriptor at {@code s[i..]}, or -1. */
    static int typeLen(String s, int i, boolean allowVoid) {
        int start = i;
        int dims = 0;
        while (i < s.length() && s.charAt(i) == '[') {
            dims++;
            i++;
        }
        if (dims > 255 || i >= s.length()) {
            return -1;
        }
        char c = s.charAt(i);
        switch (c) {
            case 'Z': case 'B': case 'S': case 'C': case 'I': case 'J': case 'F': case 'D':
                return i + 1 - start;
            case 'V':
                return dims == 0 && allowVoid ? 1 : -1;
            case 'L': {
                int end = s.indexOf(';', i);
                if (end < 0) {
                    return -1;
                }
                String name = s.substring(i + 1, end);
                if (name.isEmpty()) {
                    return -1;
                }
                for (String seg : name.split("/", -1)) {
                    if (seg.isEmpty()) {
                        return -1;
                    }
                    for (int k = 0; k < seg.length(); k++) {
                        char ch = seg.charAt(k);
                        if (ch == '.' || ch == ';' || ch == '[' || ch < 0x20 || ch == 0x7f) {
                            return -1;
                        }
                    }
                }
                return end + 1 - start;
            }
            default:
                return -1;
        }
    }

    static boolean isType(String s, boolean allowVoid) {
        return typeLen(s, 0, allowVoid) == s.length();
    }

    static boolean isReference(String s) {
        return (s.startsWith("L") || s.startsWith("[")) && isType(s, false);
    }

    /** The parameter descriptors of method descriptor {@code d}, or null when it is not one. */
    static List<String> params(String d) {
        if (!d.startsWith("(")) {
            return null;
        }
        List<String> out = new ArrayList<>();
        int i = 1;
        while (i < d.length() && d.charAt(i) != ')') {
            int n = typeLen(d, i, false);
            if (n < 0) {
                return null;
            }
            out.add(d.substring(i, i + n));
            i += n;
        }
        if (i >= d.length() || !isType(d.substring(i + 1), true)) {
            return null;
        }
        return out;
    }

    /** The return descriptor of method descriptor {@code d}. */
    static String returns(String d) {
        return d.substring(d.indexOf(')') + 1);
    }

    // -----------------------------------------------------------------------------------
    // Decoding

    static Val decode(Object json, int depth) throws Refusal {
        if (depth >= MAX_DEPTH) {
            throw new Refusal("malformed value: values nest too deep");
        }
        if (!(json instanceof Map)) {
            throw new Refusal("malformed value: not an object");
        }
        @SuppressWarnings("unchecked")
        Map<String, Object> o = (Map<String, Object>) json;
        String t = text(o, "t");
        if (t.startsWith("[")) {
            return array(t, o.get("v"), depth);
        }
        switch (t) {
            case "int":
                return primVal("I", (int) range(o, Integer.MIN_VALUE, Integer.MAX_VALUE));
            case "byte":
                return primVal("B", (byte) range(o, Byte.MIN_VALUE, Byte.MAX_VALUE));
            case "short":
                return primVal("S", (short) range(o, Short.MIN_VALUE, Short.MAX_VALUE));
            case "char":
                return primVal("C", (char) range(o, 0, 0xffff));
            case "float":
                return primVal("F", Float.intBitsToFloat((int) range(o, Integer.MIN_VALUE, Integer.MAX_VALUE)));
            case "long":
                return primVal("J", longText(o.get("v")));
            case "double":
                return primVal("D", Double.longBitsToDouble(longText(o.get("v"))));
            case "boolean": {
                Object v = o.get("v");
                if (!(v instanceof Boolean)) {
                    throw new Refusal("malformed value: a boolean's `v` is not true or false");
                }
                return primVal("Z", v);
            }
            case "string": {
                Object v = o.get("v");
                if (!(v instanceof String)) {
                    throw new Refusal("malformed value: a string's `v` is not a string");
                }
                return new Val(Kind.STRING, "Ljava/lang/String;", v);
            }
            case "class": {
                String d = text(o, "v");
                if (!isType(d, true)) {
                    throw new Refusal("malformed value: bad class descriptor");
                }
                return new Val(Kind.CLASS, "Ljava/lang/Class;", d);
            }
            case "null": {
                String d = text(o, "type");
                if (!isReference(d)) {
                    throw new Refusal("malformed value: `null` of a type that is not a reference");
                }
                return new Val(Kind.NULL, d, null);
            }
            case "unknown": {
                String d = text(o, "type");
                if (!isType(d, false)) {
                    throw new Refusal("malformed value: bad type of an unknown value");
                }
                return new Val(Kind.UNKNOWN, d, null);
            }
            case "object":
                return object(o, depth);
            default:
                throw new Refusal("malformed value: unknown kind `" + t + "`");
        }
    }

    private static Val primVal(String desc, Object v) {
        return new Val(Kind.PRIM, desc, v);
    }

    private static String text(Map<String, Object> o, String key) throws Refusal {
        Object v = o.get(key);
        if (!(v instanceof String)) {
            throw new Refusal("malformed value: `" + key + "` is not a string");
        }
        return (String) v;
    }

    private static long range(Map<String, Object> o, long lo, long hi) throws Refusal {
        return number(o.get("v"), lo, hi);
    }

    private static long number(Object v, long lo, long hi) throws Refusal {
        if (!(v instanceof Long) || (Long) v < lo || (Long) v > hi) {
            throw new Refusal("malformed value: a number out of its kind's range");
        }
        return (Long) v;
    }

    /** A canonical decimal string of a {@code long} ({@code "0"}, {@code "-5"}). */
    private static long longText(Object v) throws Refusal {
        if (!(v instanceof String)) {
            throw new Refusal("malformed value: a long is written as a decimal string");
        }
        String s = (String) v;
        int i = s.startsWith("-") ? 1 : 0;
        boolean digits = s.length() > i && s.chars().skip(i).allMatch(c -> c >= '0' && c <= '9');
        boolean canonical = digits && (s.charAt(i) != '0' || s.length() == i + 1) && !s.equals("-0");
        if (!canonical) {
            throw new Refusal("malformed value: `" + s + "` is not a canonical decimal");
        }
        try {
            return Long.parseLong(s);
        } catch (NumberFormatException e) {
            throw new Refusal("malformed value: a long out of range");
        }
    }

    private static Val array(String t, Object v, int depth) throws Refusal {
        if (!isType(t, false)) {
            throw new Refusal("malformed value: bad array kind `" + t + "`");
        }
        if (!(v instanceof List)) {
            throw new Refusal("malformed value: an array's `v` is not a list");
        }
        List<?> items = (List<?>) v;
        int n = items.size();
        switch (t) {
            case "[Z": {
                boolean[] a = new boolean[n];
                for (int i = 0; i < n; i++) {
                    Object e = items.get(i);
                    if (!(e instanceof Boolean)) {
                        throw new Refusal("malformed value: a boolean element");
                    }
                    a[i] = (Boolean) e;
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            case "[B": {
                byte[] a = new byte[n];
                for (int i = 0; i < n; i++) {
                    a[i] = (byte) number(items.get(i), Byte.MIN_VALUE, Byte.MAX_VALUE);
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            case "[C": {
                char[] a = new char[n];
                for (int i = 0; i < n; i++) {
                    a[i] = (char) number(items.get(i), 0, 0xffff);
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            case "[S": {
                short[] a = new short[n];
                for (int i = 0; i < n; i++) {
                    a[i] = (short) number(items.get(i), Short.MIN_VALUE, Short.MAX_VALUE);
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            case "[I": {
                int[] a = new int[n];
                for (int i = 0; i < n; i++) {
                    a[i] = (int) number(items.get(i), Integer.MIN_VALUE, Integer.MAX_VALUE);
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            case "[J": {
                long[] a = new long[n];
                for (int i = 0; i < n; i++) {
                    a[i] = longText(items.get(i));
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            case "[F": {
                float[] a = new float[n];
                for (int i = 0; i < n; i++) {
                    a[i] = Float.intBitsToFloat((int) number(items.get(i), Integer.MIN_VALUE, Integer.MAX_VALUE));
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            case "[D": {
                double[] a = new double[n];
                for (int i = 0; i < n; i++) {
                    a[i] = Double.longBitsToDouble(longText(items.get(i)));
                }
                return new Val(Kind.PRIM_ARRAY, t, a);
            }
            default: {
                String component = t.substring(1);
                Val[] a = new Val[n];
                for (int i = 0; i < n; i++) {
                    Val e = decode(items.get(i), depth + 1);
                    if (!mayFit(e, component)) {
                        throw new Refusal("malformed value: an element that does not fit " + t);
                    }
                    a[i] = e;
                }
                return new Val(Kind.REF_ARRAY, t, a);
            }
        }
    }

    /** The box descriptor of primitive descriptor {@code p}. */
    static String box(String p) {
        switch (p) {
            case "Z": return "Ljava/lang/Boolean;";
            case "B": return "Ljava/lang/Byte;";
            case "S": return "Ljava/lang/Short;";
            case "C": return "Ljava/lang/Character;";
            case "I": return "Ljava/lang/Integer;";
            case "J": return "Ljava/lang/Long;";
            case "F": return "Ljava/lang/Float;";
            case "D": return "Ljava/lang/Double;";
            default: return p;
        }
    }

    private static final List<String> NUMBER = List.of("Ljava/lang/Number;", "Ljava/io/Serializable;",
            "Ljava/lang/Comparable;", "Ljava/lang/constant/Constable;", "Ljava/lang/constant/ConstantDesc;");
    private static final List<String> BOX = List.of("Ljava/io/Serializable;", "Ljava/lang/Comparable;",
            "Ljava/lang/constant/Constable;");
    private static final List<String> STRING = List.of("Ljava/io/Serializable;", "Ljava/lang/Comparable;",
            "Ljava/lang/CharSequence;", "Ljava/lang/constant/Constable;", "Ljava/lang/constant/ConstantDesc;");
    private static final List<String> CLASS = List.of("Ljava/io/Serializable;",
            "Ljava/lang/reflect/GenericDeclaration;", "Ljava/lang/reflect/Type;",
            "Ljava/lang/reflect/AnnotatedElement;", "Ljava/lang/invoke/TypeDescriptor;",
            "Ljava/lang/invoke/TypeDescriptor$OfField;", "Ljava/lang/constant/Constable;");

    /** The supertypes other than {@code Object} of the final classes the value form names by kind. */
    private static List<String> finalSupertypes(String c) {
        switch (c) {
            case "Ljava/lang/Byte;": case "Ljava/lang/Short;": case "Ljava/lang/Integer;":
            case "Ljava/lang/Long;": case "Ljava/lang/Float;": case "Ljava/lang/Double;":
                return NUMBER;
            case "Ljava/lang/Boolean;": case "Ljava/lang/Character;":
                return BOX;
            case "Ljava/lang/String;":
                return STRING;
            case "Ljava/lang/Class;":
                return CLASS;
            default:
                return null;
        }
    }

    /**
     * Whether {@code e} may be stored in an array of {@code component}, as far as descriptors
     * decide: the rule of {@code may_fit} in {@code dexrs_plugin::value}.
     */
    private static boolean mayFit(Val e, String component) {
        String from;
        switch (e.kind) {
            case PRIM: from = box(e.desc); break;
            case STRING: from = "Ljava/lang/String;"; break;
            case CLASS: from = "Ljava/lang/Class;"; break;
            default: from = e.desc;
        }
        String to = component;
        while (true) {
            if (from.equals(to) || to.equals("Ljava/lang/Object;")) {
                return true;
            }
            boolean fa = from.startsWith("[");
            boolean ta = to.startsWith("[");
            if (fa && ta) {
                String f = from.substring(1);
                String t = to.substring(1);
                if (f.length() == 1 || t.length() == 1) {
                    return false;
                }
                from = f;
                to = t;
            } else if (fa) {
                return to.equals("Ljava/lang/Cloneable;") || to.equals("Ljava/io/Serializable;");
            } else if (ta) {
                return false;
            } else {
                List<String> sup = finalSupertypes(from);
                return sup == null || sup.contains(to);
            }
        }
    }

    private static Val object(Map<String, Object> o, int depth) throws Refusal {
        String type = text(o, "type");
        if (!isReference(type)) {
            throw new Refusal("malformed value: bad object type");
        }
        Object b = o.get("build");
        if (!(b instanceof List)) {
            throw new Refusal("malformed value: `build` is not a list");
        }
        List<Step> steps = new ArrayList<>();
        for (Object s : (List<?>) b) {
            if (!(s instanceof Map)) {
                throw new Refusal("malformed value: a build step is not an object");
            }
            @SuppressWarnings("unchecked")
            Map<String, Object> m = (Map<String, Object>) s;
            String[] member = member(m);
            steps.add(new Step(member[0], member[1], member[2], values(m.get("args"), depth + 2)));
        }
        return new Val(Kind.OBJECT, type, new Recipe(type, steps));
    }

    /** The class, name and descriptor of a member, checked as {@code MemberRef::check} checks them. */
    static String[] member(Map<String, Object> m) throws Refusal {
        String cls = text(m, "class");
        String name = text(m, "name");
        String desc = text(m, "descriptor");
        if (!isReference(cls)) {
            throw new Refusal("malformed member: bad class descriptor");
        }
        if (!memberName(name)) {
            throw new Refusal("malformed member: bad member name");
        }
        boolean ok = desc.startsWith("(") ? params(desc) != null : isType(desc, false);
        if (!ok) {
            throw new Refusal("malformed member: bad descriptor");
        }
        return new String[] {cls, name, desc};
    }

    private static boolean memberName(String n) {
        if (n.isEmpty()) {
            return false;
        }
        String inner = n;
        if (n.startsWith("<")) {
            if (!n.endsWith(">") || n.length() < 3) {
                return false;
            }
            inner = n.substring(1, n.length() - 1);
        }
        for (int i = 0; i < inner.length(); i++) {
            char c = inner.charAt(i);
            if (c == '.' || c == ';' || c == '[' || c == '/' || c == '<' || c == '>' || c < 0x20 || c == 0x7f) {
                return false;
            }
        }
        return true;
    }

    /** The values of list {@code v} at {@code depth}. */
    static List<Val> values(Object v, int depth) throws Refusal {
        if (!(v instanceof List)) {
            throw new Refusal("malformed request: `args` is not a list");
        }
        List<Val> out = new ArrayList<>();
        for (Object e : (List<?>) v) {
            out.add(decode(e, depth));
        }
        return out;
    }

    /**
     * Decodes a Protocol v2 session value: either a handle
     * ({@code {"t":"handle","id":<u64>,"class":"L...;"}}) or a plain wire value.
     */
    static Val decodeSession(Object json, int depth) throws Refusal {
        if (depth >= MAX_DEPTH) {
            throw new Refusal("malformed value: values nest too deep");
        }
        if (!(json instanceof Map)) {
            throw new Refusal("malformed value: not an object");
        }
        @SuppressWarnings("unchecked")
        Map<String, Object> o = (Map<String, Object>) json;
        String t = text(o, "t");
        if ("handle".equals(t)) {
            Object idObj = o.get("id");
            if (!(idObj instanceof Long) || (Long) idObj < 0) {
                throw new Refusal("malformed value: a handle's `id` is not a non-negative integer");
            }
            String cls = text(o, "class");
            if (!isReference(cls)) {
                throw new Refusal("malformed value: bad handle class `" + cls + "`");
            }
            return new Val(Kind.HANDLE, cls, idObj);
        }
        return decode(json, depth);
    }

    /** The Protocol v2 session values of list {@code v} at {@code depth}. */
    static List<Val> sessionValues(Object v, int depth) throws Refusal {
        if (!(v instanceof List)) {
            throw new Refusal("malformed request: `args` is not a list");
        }
        List<Val> out = new ArrayList<>();
        for (Object e : (List<?>) v) {
            out.add(decodeSession(e, depth));
        }
        return out;
    }

    // -----------------------------------------------------------------------------------
    // Encoding

    static Map<String, Object> kind(String t, String key, Object v) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("t", t);
        m.put(key, v);
        return m;
    }

    /** {@code d} with every NaN canonical, as every evaluator value is ({@code docs/DEOBF.md} §3.2). */
    static long doubleBits(double d) {
        return Double.isNaN(d) ? 0x7ff8000000000000L : Double.doubleToRawLongBits(d);
    }

    static int floatBits(float f) {
        return Float.isNaN(f) ? 0x7fc00000 : Float.floatToRawIntBits(f);
    }

    /** The value form of primitive {@code v} of descriptor {@code p}. */
    static Map<String, Object> prim(String p, Object v) {
        switch (p) {
            case "I": return kind("int", "v", (long) (Integer) v);
            case "B": return kind("byte", "v", (long) (Byte) v);
            case "S": return kind("short", "v", (long) (Short) v);
            case "C": return kind("char", "v", (long) (Character) v);
            case "Z": return kind("boolean", "v", v);
            case "J": return kind("long", "v", Long.toString((Long) v));
            case "F": return kind("float", "v", (long) floatBits((Float) v));
            case "D": return kind("double", "v", Long.toString(doubleBits((Double) v)));
            default: throw new IllegalArgumentException(p);
        }
    }

    static Map<String, Object> string(String s) {
        return kind("string", "v", s);
    }

    /** The value form of primitive array {@code a} of descriptor {@code t}. */
    static Map<String, Object> primArray(String t, Object a) {
        int n = java.lang.reflect.Array.getLength(a);
        List<Object> items = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            switch (t) {
                case "[Z": items.add(((boolean[]) a)[i]); break;
                case "[B": items.add((long) ((byte[]) a)[i]); break;
                case "[C": items.add((long) ((char[]) a)[i]); break;
                case "[S": items.add((long) ((short[]) a)[i]); break;
                case "[I": items.add((long) ((int[]) a)[i]); break;
                case "[J": items.add(Long.toString(((long[]) a)[i])); break;
                case "[F": items.add((long) floatBits(((float[]) a)[i])); break;
                case "[D": items.add(Long.toString(doubleBits(((double[]) a)[i]))); break;
                default: throw new IllegalArgumentException(t);
            }
        }
        return kind(t, "v", items);
    }

    static Map<String, Object> nullOf(String desc) {
        return kind("null", "type", desc);
    }

    /** A recipe step as JSON. */
    static Map<String, Object> step(String cls, String name, String desc, List<Object> args) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("class", cls);
        m.put("name", name);
        m.put("descriptor", desc);
        m.put("args", args);
        return m;
    }

    /** An object of {@code type} built by {@code steps}. */
    static Map<String, Object> object(String type, List<Object> steps) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("t", "object");
        m.put("type", type);
        m.put("build", steps);
        return m;
    }

    /** A Protocol v2 session handle value as JSON ({@code dexrs_plugin::eval::SessionValue}). */
    static Map<String, Object> handle(long id, String cls) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("t", "handle");
        m.put("id", id);
        m.put("class", cls);
        return m;
    }

    /** The JVM type descriptor of {@code c}. */
    static String classDescriptor(Class<?> c) {
        if (c.isPrimitive()) {
            if (c == boolean.class) return "Z";
            if (c == byte.class) return "B";
            if (c == short.class) return "S";
            if (c == char.class) return "C";
            if (c == int.class) return "I";
            if (c == long.class) return "J";
            if (c == float.class) return "F";
            if (c == double.class) return "D";
            if (c == void.class) return "V";
        }
        if (c.isArray()) {
            return c.getName().replace('.', '/');
        }
        return "L" + c.getName().replace('.', '/') + ";";
    }
}
