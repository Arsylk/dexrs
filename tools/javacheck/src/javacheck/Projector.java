package javacheck;

import java.io.ByteArrayOutputStream;
import java.io.OutputStream;
import java.lang.annotation.Annotation;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Comparator;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.function.Predicate;
import java.util.regex.Pattern;
import java.util.zip.CRC32;

/**
 * The loader-neutral projection of docs/DECOMPILE.md section 13.3: a value observed in one
 * loader becomes a JSON tree that compares equal to the projection of the same value in
 * another loader. README.md lists the forms.
 */
final class Projector {
    /** Set-class instances are expanded to this many levels. */
    static final int MAX_OBJECT_DEPTH = 3;
    /** Arrays, lists, sets and maps keep at most this many elements. */
    static final int MAX_ELEMENTS = 256;
    /** Sets and maps are sorted over at most this many elements before the cut. */
    static final int MAX_SORTED = 4096;
    /** Strings keep at most this many UTF-16 units. */
    static final int MAX_STRING = 65536;
    /** Nodes per projector (one call and side) before the rest is cut. */
    static final int NODE_BUDGET = 100_000;
    /** Containers nested deeper than this are cut. */
    static final int MAX_NESTING = 64;
    /** Applications of one functional value. */
    static final int MAX_APPLICATIONS = 512;

    private static final Pattern LOADER = Pattern.compile("\\s*\\([^()]*\\bloader\\b[^()]*\\)");
    private static final Pattern HEX = Pattern.compile("@[0-9a-f]+");
    private static final Pattern LAMBDA = Pattern.compile("\\$\\$Lambda(\\$\\d+)?/0x[0-9a-f]+");
    private static final Pattern FRAME_LINE = Pattern.compile("(\\tat [^\\n]*\\([^():\\n]+):\\d+\\)");

    private final ClassLoader side;
    private final Predicate<Throwable> isFallback;
    /** The loader over the original classes that functional values' domains follow, or null. */
    private final ClassLoader original;
    private boolean fallback;
    private int budget = NODE_BUDGET;
    private final IdentityHashMap<Object, Boolean> path = new IdentityHashMap<>();

    /** A projector for values of one side, whose set classes {@code side} defines. */
    Projector(ClassLoader side) {
        this(side, Child::isFallback);
    }

    /**
     * A projector for values of one side, whose set classes {@code side} defines; {@code
     * isFallback} judges what that side's code throws while the projection runs it.
     */
    Projector(ClassLoader side, Predicate<Throwable> isFallback) {
        this(side, isFallback, null);
    }

    /**
     * A projector for values of one side, whose set classes {@code side} defines; {@code
     * isFallback} judges what that side's code throws while the projection runs it, and the
     * domains a functional value is applied to follow the declarations of the original
     * classes in {@code original} (null: those in {@code side}), so that they are the same on
     * every side (see {@link Domain#sealedInOriginal}).
     */
    Projector(ClassLoader side, Predicate<Throwable> isFallback, ClassLoader original) {
        this.side = side;
        this.isFallback = isFallback;
        this.original = original;
    }

    /** The projection of {@code v}. */
    Object project(Object v) {
        return value(v, 0, false, 0);
    }

    /**
     * Whether the side's code threw the dex-rs fallback while this projector ran it: applying
     * a functional value, iterating or printing a JDK subclass, reading a message or a cause.
     * Such a throw is part of what the recompiled run throws (section 13.3's fallback-reached),
     * even though the projection records it as a leaf.
     */
    boolean fallback() {
        return fallback;
    }

    /** Notes a throwable that the side's code threw during the projection. */
    private void saw(Throwable t) {
        if (!fallback && isFallback.test(t)) {
            fallback = true;
        }
    }

    /** A Throwable: class, sanitised message, and the classes of its causes. */
    Map<String, Object> throwable(Throwable t) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("throwable", designation(t.getClass()));
        String msg;
        try {
            msg = t.getMessage();
        } catch (VirtualMachineError e) {
            throw e;
        } catch (Throwable e) {
            saw(e);
            msg = "<getMessage threw " + designation(e.getClass()) + ">";
        }
        m.put("message", message(msg));
        List<Object> causes = new ArrayList<>();
        IdentityHashMap<Throwable, Boolean> seen = new IdentityHashMap<>();
        seen.put(t, Boolean.TRUE);
        for (Throwable c = cause(t); c != null && causes.size() < 32 && seen.put(c, Boolean.TRUE) == null;
                c = cause(c)) {
            causes.add(designation(c.getClass()));
        }
        m.put("causes", causes);
        return m;
    }

    /** The cause of {@code t}, or null when there is none or set code overriding getCause threw. */
    private Throwable cause(Throwable t) {
        try {
            return t.getCause();
        } catch (VirtualMachineError e) {
            throw e;
        } catch (Throwable e) {
            saw(e);
            return null;
        }
    }

    /** A message with identity hashes and loader descriptions removed. */
    static String message(String m) {
        if (m == null) {
            return null;
        }
        String s = LOADER.matcher(m).replaceAll("");
        s = LAMBDA.matcher(s).replaceAll("\\$\\$Lambda");
        return HEX.matcher(s).replaceAll("");
    }

    /**
     * Text a value holds, with only lambda class suffixes removed: identity hashes are 1 under
     * {@code -XX:hashCode=2} and loaders print alike on every side, so unlike a message this
     * text keeps {@code @} followed by hex digits and parenthesised text.
     */
    static String content(String s) {
        return LAMBDA.matcher(s).replaceAll("\\$\\$Lambda");
    }

    /** Captured output with the line numbers of stack frames and lambda class suffixes removed. */
    static String output(String s) {
        String t = FRAME_LINE.matcher(s).replaceAll("$1)");
        return LAMBDA.matcher(t).replaceAll("\\$\\$Lambda");
    }

    /** Whether a class has no stable name: hidden (lambdas), synthetic, anonymous or local. */
    static boolean unnamed(Class<?> c) {
        if (c.isHidden() || c.isSynthetic()) {
            return true;
        }
        try {
            return c.isAnonymousClass() || c.isLocalClass();
        } catch (VirtualMachineError e) {
            throw e;
        } catch (Throwable e) {
            return false;
        }
    }

    /**
     * The loader-neutral name of a class: its binary name, {@code proxy:<interfaces>} for a
     * proxy, {@code anonymous:<super>:<interfaces>} for an unnamed class, {@code <component>[]}
     * for an array.
     */
    static String designation(Class<?> c) {
        if (c.isArray()) {
            return designation(c.getComponentType()) + "[]";
        }
        if (Proxy.isProxyClass(c)) {
            return "proxy:" + interfaces(c);
        }
        if (!c.isPrimitive() && unnamed(c)) {
            Class<?> sup = c.getSuperclass();
            return "anonymous:" + (sup == null ? "" : designation(sup)) + ":" + interfaces(c);
        }
        return LAMBDA.matcher(c.getName()).replaceAll("\\$\\$Lambda");
    }

    private static String interfaces(Class<?> c) {
        List<String> names = new ArrayList<>();
        for (Class<?> i : c.getInterfaces()) {
            names.add(designation(i));
        }
        names.sort(null);
        return String.join(",", names);
    }

    private boolean isSet(Class<?> c) {
        return c.getClassLoader() == side;
    }

    private static Map<String, Object> tagged(String tag, Object value) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put(tag, value);
        return m;
    }

    private static String cut(String s) {
        if (s.length() <= MAX_STRING) {
            return s;
        }
        return s.substring(0, MAX_STRING) + "...[" + s.length() + " units, hash " + s.hashCode() + "]";
    }

    private Object value(Object v, int depth, boolean applied, int nesting) {
        if (v == null) {
            return null;
        }
        if (--budget < 0) {
            return "budget-exceeded";
        }
        if (nesting > MAX_NESTING) {
            return "nesting-limit";
        }
        if (v instanceof Boolean) {
            return "boolean:" + v;
        }
        if (v instanceof Character) {
            return String.format("char:U+%04X", (int) (Character) v);
        }
        if (v instanceof Byte) {
            return "byte:" + v;
        }
        if (v instanceof Short) {
            return "short:" + v;
        }
        if (v instanceof Integer) {
            return "int:" + v;
        }
        if (v instanceof Long) {
            return "long:" + v;
        }
        if (v instanceof Float) {
            float f = (Float) v;
            return "float:" + f + "#" + String.format("%08x", Float.floatToIntBits(f));
        }
        if (v instanceof Double) {
            double d = (Double) v;
            return "double:" + d + "#" + String.format("%016x", Double.doubleToLongBits(d));
        }
        if (v instanceof String) {
            return "String:" + cut((String) v);
        }
        if (v instanceof Class) {
            return "Class:" + designation((Class<?>) v);
        }
        if (v instanceof Enum) {
            Enum<?> e = (Enum<?>) v;
            return "enum:" + designation(e.getDeclaringClass()) + "." + e.name() + "#" + e.ordinal();
        }
        if (v instanceof Throwable) {
            return throwable((Throwable) v);
        }
        Class<?> c = v.getClass();
        if (path.containsKey(v)) {
            return tagged("cycle", designation(c));
        }
        if (c.isArray()) {
            return array(v, c, depth, applied, nesting);
        }
        if (v instanceof Annotation) {
            Map<String, Object> m = tagged("annotation", designation(((Annotation) v).annotationType()));
            try {
                m.put("text", message(v.toString()));
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable e) {
                // An element naming a class that cannot be loaded, for example.
                m.put("unreadable", designation(e.getClass()));
            }
            return m;
        }
        Method sam = (unnamed(c) || Proxy.isProxyClass(c)) ? functionalOf(c) : null;
        if (sam != null) {
            return function(v, c, sam, depth, applied, nesting);
        }
        if (Proxy.isProxyClass(c)) {
            return tagged("proxy", designation(c));
        }
        if (isSet(c)) {
            return object(v, c, depth, applied, nesting);
        }
        return jdk(v, c, depth, applied, nesting);
    }

    /** The one-method interface an unnamed class implements (the first by name), or null. */
    static Method functionalOf(Class<?> c) {
        Class<?>[] ifaces = c.getInterfaces().clone();
        Arrays.sort(ifaces, Comparator.comparing(Class::getName));
        for (Class<?> i : ifaces) {
            Method m;
            try {
                m = Domain.functionalMethod(i);
            } catch (VirtualMachineError e) {
                throw e;
            } catch (LinkageError | RuntimeException e) {
                // Methods whose signatures name a class that cannot be loaded: not a usable
                // functional interface.
                m = null;
            }
            if (m != null) {
                return m;
            }
        }
        return null;
    }

    private Object array(Object v, Class<?> c, int depth, boolean applied, int nesting) {
        path.put(v, Boolean.TRUE);
        int n = Array.getLength(v);
        List<Object> elements = new ArrayList<>();
        for (int i = 0; i < Math.min(n, MAX_ELEMENTS); i++) {
            elements.add(value(Array.get(v, i), depth, applied, nesting + 1));
        }
        path.remove(v);
        Map<String, Object> m = tagged("array", designation(c.getComponentType()));
        m.put("length", (long) n);
        m.put("elements", elements);
        return m;
    }

    private Object object(Object v, Class<?> c, int depth, boolean applied, int nesting) {
        String des = designation(c);
        Map<String, Object> m = tagged("object", des);
        if (depth >= MAX_OBJECT_DEPTH) {
            m.put("fields", "depth-limit");
            return m;
        }
        path.put(v, Boolean.TRUE);
        Map<String, Object> fields = new LinkedHashMap<>();
        Class<?> k = c;
        for (; k != null && k != Object.class && isSet(k); k = k.getSuperclass()) {
            String prefix = k == c ? "" : designation(k) + ".";
            Field[] fs;
            try {
                fs = k.getDeclaredFields();
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable e) {
                fields.put(prefix + "<fields>", tagged("unreadable", designation(e.getClass())));
                continue;
            }
            Arrays.sort(fs, Comparator.comparing(Field::getName));
            for (Field f : fs) {
                if (Modifier.isStatic(f.getModifiers()) || f.isSynthetic()) {
                    continue;
                }
                Object fv;
                try {
                    f.setAccessible(true);
                    fv = f.get(v);
                } catch (VirtualMachineError e) {
                    throw e;
                } catch (Throwable e) {
                    fields.put(prefix + f.getName(), tagged("unreadable", designation(e.getClass())));
                    continue;
                }
                fields.put(prefix + f.getName(), value(fv, depth + 1, applied, nesting + 1));
            }
        }
        if (k != null && k != Object.class && k != Record.class && k != Enum.class) {
            fields.put("super:" + designation(k), jdk(v, k, depth, applied, nesting + 1));
        }
        path.remove(v);
        m.put("fields", fields);
        return m;
    }

    private Object jdk(Object v, Class<?> c, int depth, boolean applied, int nesting) {
        String des = designation(c);
        try {
            if (v instanceof Map) {
                path.put(v, Boolean.TRUE);
                Map<?, ?> map = (Map<?, ?>) v;
                List<Object> entries = new ArrayList<>();
                for (Map.Entry<?, ?> e : map.entrySet()) {
                    if (entries.size() >= MAX_SORTED) {
                        break;
                    }
                    entries.add(List.of(nullable(value(e.getKey(), depth, applied, nesting + 1)),
                            nullable(value(e.getValue(), depth, applied, nesting + 1))));
                }
                path.remove(v);
                Map<String, Object> m = tagged("map", des);
                m.put("size", (long) map.size());
                m.put("entries", sortedCut(entries));
                return m;
            }
            if (v instanceof Collection) {
                path.put(v, Boolean.TRUE);
                Collection<?> col = (Collection<?>) v;
                boolean unordered = v instanceof Set;
                List<Object> elements = new ArrayList<>();
                for (Object e : col) {
                    if (elements.size() >= (unordered ? MAX_SORTED : MAX_ELEMENTS)) {
                        break;
                    }
                    elements.add(value(e, depth, applied, nesting + 1));
                }
                path.remove(v);
                Map<String, Object> m = tagged(unordered ? "set" : "list", des);
                m.put("size", (long) col.size());
                m.put("elements", unordered ? sortedCut(elements) : elements);
                return m;
            }
            if (v instanceof Optional) {
                Optional<?> o = (Optional<?>) v;
                Map<String, Object> m = tagged("optional", des);
                m.put("value", o.isPresent() ? value(o.get(), depth, applied, nesting + 1) : "empty");
                return m;
            }
            if (v instanceof CharSequence || v instanceof Number) {
                Map<String, Object> m = tagged("jdk", des);
                m.put("text", cut(content(v.toString())));
                return m;
            }
        } catch (VirtualMachineError e) {
            throw e;
        } catch (Throwable e) {
            // A set class extending a JDK class runs its own code here (iteration, toString).
            saw(e);
            path.remove(v);
            Map<String, Object> m = tagged("jdk", des);
            m.put("unreadable", designation(e.getClass()));
            return m;
        }
        return tagged("jdk", des);
    }

    private static Object nullable(Object v) {
        return v == null ? "null" : v;
    }

    /** A multiset in canonical order (by compact JSON text), cut to {@link #MAX_ELEMENTS}. */
    private static List<Object> sortedCut(List<Object> items) {
        List<Object> copy = new ArrayList<>(items);
        Map<Object, String> text = new IdentityHashMap<>();
        for (Object o : copy) {
            text.put(o, Json.write(o));
        }
        copy.sort(Comparator.comparing(text::get));
        return copy.size() > MAX_ELEMENTS ? new ArrayList<>(copy.subList(0, MAX_ELEMENTS)) : copy;
    }

    private Object function(Object v, Class<?> c, Method sam, int depth, boolean applied, int nesting) {
        Map<String, Object> m = tagged("function", designation(c));
        if (applied) {
            return m;
        }
        Domain.Ctx ctx = new Domain.Ctx(side, x -> false, original);
        Class<?>[] params = sam.getParameterTypes();
        List<List<Domain.Val>> doms = new ArrayList<>();
        for (Class<?> p : params) {
            List<Domain.Val> d = Domain.forType(p, null, Domain.Consts.NONE, ctx);
            if (d == null) {
                m.put("applied", "no domain for " + p.getTypeName());
                return m;
            }
            doms.add(d);
        }
        int[] sizes = new int[doms.size()];
        for (int i = 0; i < sizes.length; i++) {
            sizes[i] = doms.get(i).size();
        }
        List<int[]> tuples = Domain.cover(sizes, MAX_APPLICATIONS, MAX_APPLICATIONS).tuples;
        try {
            sam.setAccessible(true);
        } catch (RuntimeException e) {
            m.put("applied", "inaccessible");
            return m;
        }
        path.put(v, Boolean.TRUE);
        List<Object> apps = new ArrayList<>();
        for (int[] t : tuples) {
            if (apps.size() >= MAX_APPLICATIONS) {
                break;
            }
            List<Domain.Val> vals = new ArrayList<>();
            List<Object> shows = new ArrayList<>();
            for (int i = 0; i < t.length; i++) {
                vals.add(doms.get(i).get(t[i]));
                shows.add(doms.get(i).get(t[i]).show());
            }
            Map<String, Object> app = tagged("args", shows);
            Domain.Built b = Domain.build(vals, side);
            if (b.failedAt >= 0) {
                saw(b.failure);
                app.put("build-failed", throwable(b.failure));
            } else {
                try {
                    app.put("returned", value(sam.invoke(v, b.values), depth, true, nesting + 1));
                } catch (InvocationTargetException e) {
                    Throwable x = e.getCause();
                    if (x instanceof VirtualMachineError) {
                        throw (VirtualMachineError) x;
                    }
                    saw(x);
                    app.put("threw", throwable(x));
                } catch (VirtualMachineError e) {
                    throw e;
                } catch (Throwable e) {
                    saw(e);
                    app.put("threw", throwable(e));
                }
            }
            apps.add(app);
        }
        path.remove(v);
        m.put("applied", apps);
        return m;
    }

    /** A bounded sink for {@code System.out} or {@code System.err} during one call. */
    static final class Sink extends OutputStream {
        static final int MAX = 65536;
        private final ByteArrayOutputStream kept = new ByteArrayOutputStream();
        private final CRC32 crc = new CRC32();
        private long total;

        @Override
        public synchronized void write(int b) {
            total++;
            crc.update(b);
            if (kept.size() < MAX) {
                kept.write(b);
            }
        }

        @Override
        public synchronized void write(byte[] b, int off, int len) {
            total += len;
            crc.update(b, off, len);
            int room = MAX - kept.size();
            if (room > 0) {
                kept.write(b, off, Math.min(room, len));
            }
        }

        /** What was written, decoded as UTF-8 and sanitised by {@link Projector#output}. */
        synchronized String text() {
            String s = output(new String(kept.toByteArray(), StandardCharsets.UTF_8));
            if (total > MAX) {
                s += "...[" + total + " bytes, crc32 " + String.format("%08x", crc.getValue()) + "]";
            }
            return s;
        }
    }
}
