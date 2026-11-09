package javacheck;

import java.lang.invoke.MethodType;
import java.lang.reflect.Array;
import java.lang.reflect.Constructor;
import java.lang.reflect.Executable;
import java.lang.reflect.Field;
import java.lang.reflect.GenericArrayType;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Proxy;
import java.lang.reflect.Type;
import java.lang.reflect.TypeVariable;
import java.lang.reflect.WildcardType;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Predicate;

/**
 * The argument domain of docs/DECOMPILE.md section 13.3: the values each parameter type takes,
 * described independently of any class loader ({@link Val}) and built in each loader on
 * demand, and the tuples over them (the full product up to a bound, otherwise a deterministic
 * all-pairs cover).
 */
final class Domain {
    private Domain() {}

    // ---------------------------------------------------------------------------------------
    // Values

    /** A value of the domain: a loader-neutral recipe, built in one loader per call and side. */
    abstract static class Val {
        /** The value in {@code loader}: set classes are looked up there by name. */
        abstract Object build(ClassLoader loader) throws Throwable;

        /** A loader-neutral rendering for reports. */
        abstract String show();

        @Override
        public final String toString() {
            return show();
        }
    }

    /** {@code null}. */
    static final Val NULL = new Val() {
        @Override
        Object build(ClassLoader loader) {
            return null;
        }

        @Override
        String show() {
            return "null";
        }
    };

    /** A primitive value or its box: {@code type} is the primitive's descriptor character. */
    static final class Prim extends Val {
        final char type;
        final long bits;
        final boolean boxed;

        Prim(char type, long bits, boolean boxed) {
            this.type = type;
            this.bits = bits;
            this.boxed = boxed;
        }

        static Prim ofFloat(float f, boolean boxed) {
            return new Prim('F', Float.floatToRawIntBits(f), boxed);
        }

        static Prim ofDouble(double d, boolean boxed) {
            return new Prim('D', Double.doubleToRawLongBits(d), boxed);
        }

        Prim boxed() {
            return new Prim(type, bits, true);
        }

        @Override
        Object build(ClassLoader loader) {
            switch (type) {
                case 'Z':
                    return bits != 0;
                case 'B':
                    return (byte) bits;
                case 'S':
                    return (short) bits;
                case 'C':
                    return (char) bits;
                case 'I':
                    return (int) bits;
                case 'J':
                    return bits;
                case 'F':
                    return Float.intBitsToFloat((int) bits);
                default:
                    return Double.longBitsToDouble(bits);
            }
        }

        @Override
        String show() {
            Object v = build(null);
            String name = boxed ? boxName(type) : primName(type);
            if (type == 'C') {
                return name + ":" + String.format("U+%04X", (int) (char) bits);
            }
            return name + ":" + v;
        }

        @Override
        public boolean equals(Object o) {
            return o instanceof Prim && ((Prim) o).type == type && ((Prim) o).bits == bits
                    && ((Prim) o).boxed == boxed;
        }

        @Override
        public int hashCode() {
            return Long.hashCode(bits) * 31 + type;
        }
    }

    /** A string constant. */
    static final class Str extends Val {
        final String value;

        Str(String value) {
            this.value = value;
        }

        @Override
        Object build(ClassLoader loader) {
            return value;
        }

        @Override
        String show() {
            return "String:" + value;
        }
    }

    /** An array of a JDK component type with the given elements. */
    static final class ArrayVal extends Val {
        final Class<?> component;
        final List<Val> elements;

        ArrayVal(Class<?> component, List<Val> elements) {
            this.component = component;
            this.elements = elements;
        }

        @Override
        Object build(ClassLoader loader) throws Throwable {
            Object a = Array.newInstance(component, elements.size());
            for (int i = 0; i < elements.size(); i++) {
                Array.set(a, i, elements.get(i).build(loader));
            }
            return a;
        }

        @Override
        String show() {
            StringBuilder b = new StringBuilder(component.getTypeName()).append("[]{");
            for (int i = 0; i < elements.size(); i++) {
                b.append(i > 0 ? "," : "").append(elements.get(i).show());
            }
            return b.append('}').toString();
        }
    }

    /** An {@link ArrayList} of the given elements. */
    static final class ListVal extends Val {
        final List<Val> elements;

        ListVal(List<Val> elements) {
            this.elements = elements;
        }

        @Override
        Object build(ClassLoader loader) throws Throwable {
            List<Object> l = new ArrayList<>();
            for (Val e : elements) {
                l.add(e.build(loader));
            }
            return l;
        }

        @Override
        String show() {
            StringBuilder b = new StringBuilder("ArrayList[");
            for (int i = 0; i < elements.size(); i++) {
                b.append(i > 0 ? "," : "").append(elements.get(i).show());
            }
            return b.append(']').toString();
        }
    }

    /** The constant {@code name} of the enum class {@code cls}. */
    static final class EnumVal extends Val {
        final String cls;
        final String name;

        EnumVal(String cls, String name) {
            this.cls = cls;
            this.name = name;
        }

        @Override
        Object build(ClassLoader loader) throws Throwable {
            Field f = Class.forName(cls, false, loader).getDeclaredField(name);
            f.setAccessible(true);
            return f.get(null);
        }

        @Override
        String show() {
            return "enum:" + cls + "." + name;
        }
    }

    /** A {@link Proxy} of a one-method interface that returns a fixed value or throws. */
    static final class ProxyVal extends Val {
        final String iface;
        final boolean throwing;

        ProxyVal(String iface, boolean throwing) {
            this.iface = iface;
            this.throwing = throwing;
        }

        @Override
        Object build(ClassLoader loader) throws Throwable {
            Class<?> c = Class.forName(iface, false, loader);
            return Proxy.newProxyInstance(loader, new Class<?>[] {c}, new ProxyHandler(iface, throwing));
        }

        @Override
        String show() {
            return (throwing ? "proxy-throwing:" : "proxy-fixed:") + iface;
        }
    }

    /** The behaviour of the domain's proxies, the same in every loader. */
    static final class ProxyHandler implements InvocationHandler {
        final String iface;
        final boolean throwing;

        ProxyHandler(String iface, boolean throwing) {
            this.iface = iface;
            this.throwing = throwing;
        }

        @Override
        public Object invoke(Object proxy, Method m, Object[] args) throws Throwable {
            if (m.getDeclaringClass() == Object.class) {
                switch (m.getName()) {
                    case "hashCode":
                        return 1;
                    case "equals":
                        return args != null && args.length == 1 && proxy == args[0];
                    default:
                        return "javacheck-proxy:" + iface;
                }
            }
            if (m.isDefault()) {
                return InvocationHandler.invokeDefault(proxy, m, args);
            }
            if (throwing) {
                throw new IllegalStateException("javacheck: throwing proxy of " + iface);
            }
            return fixed(m.getReturnType());
        }
    }

    /** What a fixed-value proxy returns for a method of return type {@code t}. */
    static Object fixed(Class<?> t) {
        if (t == void.class) {
            return null;
        }
        if (t == boolean.class || t == Boolean.class) {
            return Boolean.TRUE;
        }
        if (t == byte.class || t == Byte.class) {
            return (byte) 7;
        }
        if (t == short.class || t == Short.class) {
            return (short) 7;
        }
        if (t == int.class || t == Integer.class) {
            return 7;
        }
        if (t == long.class || t == Long.class) {
            return 7L;
        }
        if (t == char.class || t == Character.class) {
            return 'x';
        }
        if (t == float.class || t == Float.class) {
            return 1.5f;
        }
        if (t == double.class || t == Double.class) {
            return 1.5d;
        }
        if (t == String.class || t == CharSequence.class || t == Object.class) {
            return "abc";
        }
        if (t == List.class || t == Collection.class || t == Iterable.class) {
            return new ArrayList<Object>();
        }
        if (t.isArray()) {
            return Array.newInstance(t.getComponentType(), 0);
        }
        if (t.isEnum()) {
            Object[] constants = t.getEnumConstants();
            return constants != null && constants.length > 0 ? constants[0] : null;
        }
        return null;
    }

    /** An instance of a set class built with the constructor {@code descriptor}. */
    static final class NewVal extends Val {
        final String cls;
        final String descriptor;
        final List<Val> args;

        NewVal(String cls, String descriptor, List<Val> args) {
            this.cls = cls;
            this.descriptor = descriptor;
            this.args = args;
        }

        String key() {
            return cls + "." + "<init>" + descriptor;
        }

        @Override
        Object build(ClassLoader loader) throws Throwable {
            Class<?> c = Class.forName(cls, false, loader);
            Constructor<?> ctor = null;
            for (Constructor<?> k : c.getDeclaredConstructors()) {
                if (descriptor(k).equals(descriptor)) {
                    ctor = k;
                }
            }
            if (ctor == null) {
                throw new NoSuchMethodException(cls + ".<init>" + descriptor);
            }
            ctor.setAccessible(true);
            Object[] a = new Object[args.size()];
            for (int i = 0; i < a.length; i++) {
                a[i] = args.get(i).build(loader);
            }
            try {
                return ctor.newInstance(a);
            } catch (InvocationTargetException e) {
                throw e.getCause();
            }
        }

        @Override
        String show() {
            StringBuilder b = new StringBuilder("new ").append(cls).append('(');
            for (int i = 0; i < args.size(); i++) {
                b.append(i > 0 ? "," : "").append(args.get(i).show());
            }
            return b.append(')').toString();
        }
    }

    // ---------------------------------------------------------------------------------------
    // Constants of a method, from the Rust side

    /** The integer, char and string constants and the generic signature of one method. */
    static final class Consts {
        static final Consts NONE = new Consts(new long[0], new char[0], new String[0], null);

        final long[] ints;
        final char[] chars;
        final String[] strings;
        final String signature;

        Consts(long[] ints, char[] chars, String[] strings, String signature) {
            this.ints = ints;
            this.chars = chars;
            this.strings = strings;
            this.signature = signature;
        }

        /** The constants of a {@code methods} entry of the exec input; {@link #NONE} for null. */
        static Consts of(Map<String, Object> m) {
            if (m == null) {
                return NONE;
            }
            List<Object> ints = m.get("ints") == null ? List.of() : Json.array(m.get("ints"), "ints");
            List<Object> chars = m.get("chars") == null ? List.of() : Json.array(m.get("chars"), "chars");
            long[] i = new long[ints.size()];
            for (int k = 0; k < i.length; k++) {
                i[k] = Json.integer(ints.get(k), "ints element");
            }
            char[] c = new char[chars.size()];
            for (int k = 0; k < c.length; k++) {
                long v = Json.integer(chars.get(k), "chars element");
                if (v < 0 || v > 0xFFFF) {
                    throw new Json.ShapeException("chars element " + v + " is not a UTF-16 unit");
                }
                c[k] = (char) v;
            }
            String[] s = Json.strings(m, "strings").toArray(new String[0]);
            return new Consts(i, c, s, Json.optString(m, "signature", null));
        }
    }

    // ---------------------------------------------------------------------------------------
    // Domains

    /** What a domain is computed against. */
    static final class Ctx {
        /** The loader of the set classes (only reflected on; no code runs in it). */
        final ClassLoader setLoader;
        /** Whether an instance recipe can be built (the child probes it in a fresh loader). */
        final Predicate<NewVal> probe;
        /**
         * A loader over the original classes, whose declarations decide what the domain of a set
         * class may hold (see {@link Domain#sealedInOriginal}), so that a domain computed in a
         * side's loader is the same on every side; the set loader itself when null.
         */
        final ClassLoader original;

        Ctx(ClassLoader setLoader, Predicate<NewVal> probe) {
            this(setLoader, probe, null);
        }

        Ctx(ClassLoader setLoader, Predicate<NewVal> probe, ClassLoader original) {
            this.setLoader = setLoader;
            this.probe = probe;
            this.original = original;
        }

        boolean isSet(Class<?> c) {
            return c != null && !c.isPrimitive() && !c.isArray() && c.getClassLoader() == setLoader;
        }
    }

    static final Class<?>[] BOXES = {Boolean.class, Byte.class, Short.class, Character.class, Integer.class,
        Long.class, Float.class, Double.class};

    static boolean isBox(Class<?> c) {
        return Arrays.asList(BOXES).contains(c);
    }

    static Class<?> unbox(Class<?> c) {
        if (c == Boolean.class) {
            return boolean.class;
        }
        if (c == Byte.class) {
            return byte.class;
        }
        if (c == Short.class) {
            return short.class;
        }
        if (c == Character.class) {
            return char.class;
        }
        if (c == Integer.class) {
            return int.class;
        }
        if (c == Long.class) {
            return long.class;
        }
        if (c == Float.class) {
            return float.class;
        }
        return double.class;
    }

    static char typeChar(Class<?> p) {
        return MethodType.methodType(p).toMethodDescriptorString().charAt(2);
    }

    static String primName(char t) {
        switch (t) {
            case 'Z':
                return "boolean";
            case 'B':
                return "byte";
            case 'S':
                return "short";
            case 'C':
                return "char";
            case 'I':
                return "int";
            case 'J':
                return "long";
            case 'F':
                return "float";
            default:
                return "double";
        }
    }

    static String boxName(char t) {
        switch (t) {
            case 'Z':
                return "Boolean";
            case 'B':
                return "Byte";
            case 'S':
                return "Short";
            case 'C':
                return "Character";
            case 'I':
                return "Integer";
            case 'J':
                return "Long";
            case 'F':
                return "Float";
            default:
                return "Double";
        }
    }

    static boolean isListLike(Class<?> c) {
        return c == List.class || c == Collection.class || c == Iterable.class;
    }

    /** The innermost component of an array class, or the class itself. */
    static Class<?> innermost(Class<?> c) {
        Class<?> k = c;
        while (k.isArray()) {
            k = k.getComponentType();
        }
        return k;
    }

    /** Whether arrays of this innermost component have a domain. */
    static boolean arrayEligible(Class<?> inner) {
        return inner.isPrimitive() || inner == String.class || inner == Object.class || isBox(inner);
    }

    /** The domain of a primitive type with the method's constants. */
    static List<Val> primitive(Class<?> p, Consts k, boolean boxed) {
        char t = typeChar(p);
        List<Val> out = new ArrayList<>();
        switch (t) {
            case 'Z':
                out.add(new Prim('Z', 0, boxed));
                out.add(new Prim('Z', 1, boxed));
                return out;
            case 'C': {
                LinkedHashSet<Character> cs = new LinkedHashSet<>();
                for (char c : new char[] {'\0', 'a', 'x', ' ', '\n', 'é', '￿'}) {
                    cs.add(c);
                }
                for (char c : k.chars) {
                    cs.add(c);
                }
                for (char c : cs) {
                    out.add(new Prim('C', c, boxed));
                }
                return out;
            }
            case 'F': {
                float[] fs = {0f, -0f, 1f, -1f, 1.5f, Float.MIN_VALUE, Float.MAX_VALUE, Float.NaN,
                    Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY};
                for (float f : fs) {
                    out.add(Prim.ofFloat(f, boxed));
                }
                return out;
            }
            case 'D': {
                double[] ds = {0d, -0d, 1d, -1d, 1.5d, Double.MIN_VALUE, Double.MAX_VALUE, Double.NaN,
                    Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY};
                for (double d : ds) {
                    out.add(Prim.ofDouble(d, boxed));
                }
                return out;
            }
            default:
                break;
        }
        long min;
        long max;
        switch (t) {
            case 'B':
                min = Byte.MIN_VALUE;
                max = Byte.MAX_VALUE;
                break;
            case 'S':
                min = Short.MIN_VALUE;
                max = Short.MAX_VALUE;
                break;
            case 'I':
                min = Integer.MIN_VALUE;
                max = Integer.MAX_VALUE;
                break;
            default:
                min = Long.MIN_VALUE;
                max = Long.MAX_VALUE;
        }
        LinkedHashSet<Long> vs = new LinkedHashSet<>(List.of(0L, 1L, -1L, 7L, 42L, min, max));
        for (long c : k.ints) {
            if (c >= min && c <= max) {
                vs.add(c);
            }
            if (c > min && c - 1 <= max) {
                vs.add(c - 1);
            }
            if (c < max && c + 1 >= min) {
                vs.add(c + 1);
            }
        }
        for (long v : vs) {
            out.add(new Prim(t, v, boxed));
        }
        return out;
    }

    /** The string domain with the method's constants. */
    static List<Val> strings(Consts k) {
        List<Val> out = new ArrayList<>();
        out.add(NULL);
        LinkedHashSet<String> ss = new LinkedHashSet<>(List.of("", "abc", "42", "-7", " 5 "));
        ss.addAll(Arrays.asList(k.strings));
        for (String s : ss) {
            out.add(new Str(s));
        }
        return out;
    }

    /** Three elements of a component domain: its values at positions 1, 2 and 3 (wrapping). */
    static List<Val> three(List<Val> d) {
        List<Val> out = new ArrayList<>();
        for (int i = 1; i <= 3; i++) {
            out.add(d.get(i % d.size()));
        }
        return out;
    }

    /** {@code [1, 2, 3]} as an {@code int[]}, the array member of the Object domain. */
    static ArrayVal intArray123() {
        return new ArrayVal(int.class, List.of(new Prim('I', 1, false), new Prim('I', 2, false),
                new Prim('I', 3, false)));
    }

    /**
     * The domain of a parameter of erased type {@code t} (generic type {@code generic}, or null
     * when unknown), or null when the type has none.
     */
    static List<Val> forType(Class<?> t, Type generic, Consts k, Ctx ctx) {
        if (t.isPrimitive()) {
            return t == void.class ? null : primitive(t, k, false);
        }
        if (t == String.class) {
            return strings(k);
        }
        if (t == Object.class) {
            return List.of(NULL, new Str("abc"), new Prim('I', 7, true), intArray123());
        }
        if (isBox(t)) {
            List<Val> out = new ArrayList<>();
            out.add(NULL);
            for (Val v : primitive(unbox(t), k, true)) {
                out.add(v);
            }
            return out;
        }
        if (t.isArray()) {
            if (!arrayEligible(innermost(t))) {
                return null;
            }
            Class<?> component = t.getComponentType();
            List<Val> cd = forType(component, null, k, ctx);
            if (cd == null) {
                return null;
            }
            return List.of(NULL, new ArrayVal(component, List.of()), new ArrayVal(component, three(cd)));
        }
        if (isListLike(t)) {
            Class<?> element = generic == null ? Integer.class : elementClass(generic, 0);
            List<Val> ed = element == null ? null : forType(element, null, k, ctx);
            List<Val> out = new ArrayList<>();
            out.add(NULL);
            out.add(new ListVal(List.of()));
            if (ed != null) {
                out.add(new ListVal(three(ed)));
            }
            return out;
        }
        if (ctx.isSet(t)) {
            List<Val> out = new ArrayList<>();
            out.add(NULL);
            if (t.isEnum()) {
                for (String name : enumConstants(t)) {
                    out.add(new EnumVal(t.getName(), name));
                }
            } else if (t.isInterface()) {
                if (!t.isAnnotation() && functionalMethod(t) != null && !sealedInOriginal(t, ctx)) {
                    out.add(new ProxyVal(t.getName(), false));
                    out.add(new ProxyVal(t.getName(), true));
                }
            } else {
                out.addAll(instances(t, ctx));
            }
            return out;
        }
        if (t.isInterface() && !t.isAnnotation() && functionalMethod(t) != null) {
            if (sealedInOriginal(t, ctx)) {
                return List.of(NULL);
            }
            return List.of(NULL, new ProxyVal(t.getName(), false), new ProxyVal(t.getName(), true));
        }
        return null;
    }

    /**
     * Whether the original declares the interface {@code t} sealed. No {@link Proxy} can
     * implement a sealed interface (JDK 17 and newer refuse it), so the original can never
     * receive one and the domain offers none. A DEX below min-api 34 carries no
     * PermittedSubclasses, so the decompiled interface is unsealed (docs/DECOMPILE.md section
     * 9): the decision is the original's, looked up by name in {@link Ctx#original} when the
     * domain is computed in another side's loader, so every side gets the same domain. A class
     * the original lacks is judged by itself; one whose sealing cannot be read counts as sealed.
     */
    static boolean sealedInOriginal(Class<?> t, Ctx ctx) {
        Class<?> o = t;
        if (ctx.original != null && ctx.isSet(t) && t.getClassLoader() != ctx.original) {
            try {
                o = Class.forName(t.getName(), false, ctx.original);
            } catch (ClassNotFoundException | LinkageError e) {
                o = t;
            }
        }
        try {
            return o.isSealed();
        } catch (LinkageError | RuntimeException e) {
            return true;
        }
    }

    /** Whether {@link #forType} gives {@code t} a domain, without building it. */
    static boolean hasDomain(Class<?> t, Ctx ctx) {
        if (t.isPrimitive()) {
            return t != void.class;
        }
        if (t == String.class || t == Object.class || isBox(t) || isListLike(t) || ctx.isSet(t)) {
            return true;
        }
        if (t.isArray()) {
            return arrayEligible(innermost(t));
        }
        return t.isInterface() && !t.isAnnotation() && functionalMethod(t) != null;
    }

    /** The first value of a domain: zero or false for primitives, null otherwise. */
    static Val firstValue(Class<?> t) {
        if (!t.isPrimitive()) {
            return NULL;
        }
        char c = typeChar(t);
        if (c == 'F') {
            return Prim.ofFloat(0f, false);
        }
        if (c == 'D') {
            return Prim.ofDouble(0d, false);
        }
        return new Prim(c, 0, false);
    }

    /** The names of the enum constants of {@code t} in declaration order, without initialising it. */
    static List<String> enumConstants(Class<?> t) {
        List<String> out = new ArrayList<>();
        for (Field f : t.getDeclaredFields()) {
            if (f.isEnumConstant()) {
                out.add(f.getName());
            }
        }
        return out;
    }

    /**
     * The instances of a concrete set class: one per constructor (by descriptor) whose parameters
     * all have a domain, built with the first value of each (so every set-class argument is
     * null), kept when the probe builds it.
     */
    static List<Val> instances(Class<?> t, Ctx ctx) {
        List<Val> out = new ArrayList<>();
        if (t.isInterface() || t.isEnum() || Modifier.isAbstract(t.getModifiers())) {
            return out;
        }
        List<Constructor<?>> ctors = new ArrayList<>(Arrays.asList(t.getDeclaredConstructors()));
        ctors.sort(Comparator.comparing(Domain::descriptor));
        for (Constructor<?> c : ctors) {
            if (c.isSynthetic()) {
                continue;
            }
            List<Val> args = new ArrayList<>();
            boolean ok = true;
            for (Class<?> p : c.getParameterTypes()) {
                if (!hasDomain(p, ctx)) {
                    ok = false;
                    break;
                }
                args.add(firstValue(p));
            }
            if (!ok) {
                continue;
            }
            NewVal v = new NewVal(t.getName(), descriptor(c), args);
            if (ctx.probe.test(v)) {
                out.add(v);
            }
        }
        return out;
    }

    /** The receivers of an instance method of {@code t}: its enum constants, or its instances. */
    static List<Val> receivers(Class<?> t, Ctx ctx) {
        List<Val> out = new ArrayList<>();
        if (t.isEnum()) {
            for (String name : enumConstants(t)) {
                out.add(new EnumVal(t.getName(), name));
            }
            return out;
        }
        return instances(t, ctx);
    }

    /** The one abstract method of a one-method interface, or null. */
    static Method functionalMethod(Class<?> t) {
        if (!t.isInterface() || t.isAnnotation()) {
            return null;
        }
        List<Method> abstracts = new ArrayList<>();
        for (Method m : t.getMethods()) {
            if (Modifier.isAbstract(m.getModifiers()) && !isObjectMethod(m)) {
                abstracts.add(m);
            }
        }
        if (abstracts.isEmpty()) {
            return null;
        }
        // Several abstract methods are one when they share the name and arity (a generic method
        // and its specialisation in a subinterface); prefer the one t declares itself.
        abstracts.sort(Comparator.comparing((Method m) -> m.getDeclaringClass() == t ? 0 : 1)
                .thenComparing(m -> m.getDeclaringClass().getName())
                .thenComparing(Domain::descriptor));
        Method first = abstracts.get(0);
        for (Method m : abstracts) {
            if (!m.getName().equals(first.getName()) || m.getParameterCount() != first.getParameterCount()) {
                return null;
            }
        }
        return first;
    }

    private static boolean isObjectMethod(Method m) {
        try {
            Object.class.getMethod(m.getName(), m.getParameterTypes());
            return true;
        } catch (NoSuchMethodException e) {
            return false;
        }
    }

    /** The JVM descriptor of a method or constructor. */
    static String descriptor(Executable e) {
        Class<?> ret = e instanceof Method ? ((Method) e).getReturnType() : void.class;
        return MethodType.methodType(ret, e.getParameterTypes()).toMethodDescriptorString();
    }

    // ---------------------------------------------------------------------------------------
    // Element types of List, Collection and Iterable parameters

    /**
     * The element class a list parameter of generic type {@code g} holds: its type argument,
     * the bound of a type variable or wildcard, and {@code Integer} when raw or unbounded.
     */
    static Class<?> elementClass(Type g, int depth) {
        if (g instanceof ParameterizedType) {
            Type[] args = ((ParameterizedType) g).getActualTypeArguments();
            if (args.length == 1) {
                return bound(args[0], depth + 1);
            }
        }
        return Integer.class;
    }

    private static Class<?> bound(Type t, int depth) {
        if (depth > 32) {
            return Integer.class;
        }
        if (t instanceof Class) {
            return (Class<?>) t;
        }
        if (t instanceof ParameterizedType) {
            Type raw = ((ParameterizedType) t).getRawType();
            return raw instanceof Class ? (Class<?>) raw : Integer.class;
        }
        if (t instanceof GenericArrayType) {
            Class<?> c = bound(((GenericArrayType) t).getGenericComponentType(), depth + 1);
            return Array.newInstance(c, 0).getClass();
        }
        if (t instanceof WildcardType) {
            WildcardType w = (WildcardType) t;
            if (w.getLowerBounds().length > 0) {
                return bound(w.getLowerBounds()[0], depth + 1);
            }
            Type upper = w.getUpperBounds().length > 0 ? w.getUpperBounds()[0] : Object.class;
            return upper == Object.class ? Integer.class : bound(upper, depth + 1);
        }
        if (t instanceof TypeVariable) {
            Type[] bounds = ((TypeVariable<?>) t).getBounds();
            Type b = bounds.length > 0 ? bounds[0] : Object.class;
            return b == Object.class ? Integer.class : bound(b, depth + 1);
        }
        return Integer.class;
    }

    /**
     * The element classes of the list parameters of a method from the generic signature the
     * Rust side passed (DEX {@code dalvik.annotation.Signature}), resolved in {@code loader};
     * method type variables through the signature's own bounds, class type variables through
     * reflection on {@code declaring}. Null when the signature does not parse or does not have
     * {@code arity} parameters; an element is null for a parameter that is not parameterised.
     */
    static Class<?>[] signatureElements(String signature, int arity, Class<?> declaring, ClassLoader loader) {
        Sig.Method m;
        try {
            m = Sig.parseMethod(signature);
        } catch (IllegalArgumentException e) {
            return null;
        }
        if (m.params.size() != arity) {
            return null;
        }
        Class<?>[] out = new Class<?>[arity];
        for (int i = 0; i < arity; i++) {
            Sig p = m.params.get(i);
            if (p.kind == 'L' && p.args.size() == 1) {
                out[i] = resolve(p.args.get(0), m.bounds, declaring, loader, 0);
            }
        }
        return out;
    }

    private static Class<?> resolve(Sig s, Map<String, Sig> methodBounds, Class<?> declaring, ClassLoader loader,
            int depth) {
        if (depth > 32) {
            return Integer.class;
        }
        switch (s.kind) {
            case '*':
                return Integer.class;
            case '+': {
                Class<?> c = resolve(s.args.get(0), methodBounds, declaring, loader, depth + 1);
                return c == Object.class ? Integer.class : c;
            }
            case '-':
                return resolve(s.args.get(0), methodBounds, declaring, loader, depth + 1);
            case 'T': {
                Sig b = methodBounds.get(s.name);
                if (b != null) {
                    Class<?> c = resolve(b, methodBounds, declaring, loader, depth + 1);
                    return c == Object.class ? Integer.class : c;
                }
                for (Class<?> k = declaring; k != null; k = k.getEnclosingClass()) {
                    for (TypeVariable<?> v : k.getTypeParameters()) {
                        if (v.getName().equals(s.name)) {
                            return bound(v, depth + 1);
                        }
                    }
                    if (Modifier.isStatic(k.getModifiers())) {
                        break;
                    }
                }
                return Integer.class;
            }
            case '[': {
                Class<?> c = resolve(s.args.get(0), methodBounds, declaring, loader, depth + 1);
                return Array.newInstance(c, 0).getClass();
            }
            case 'L':
                try {
                    return Class.forName(s.name, false, loader);
                } catch (ClassNotFoundException | LinkageError e) {
                    return Integer.class;
                }
            default:
                return MethodType.fromMethodDescriptorString("()" + s.kind, null).returnType();
        }
    }

    /** A JVM generic signature node (JVMS 4.7.9.1), as much as element types need. */
    static final class Sig {
        /** 'L' class, 'T' type variable, '[' array, '*' '+' '-' wildcards, or a primitive's char. */
        final char kind;
        /** The binary class name ('L') or the variable name ('T'). */
        final String name;
        /** Type arguments ('L'), the component ('['), or the wildcard bound ('+', '-'). */
        final List<Sig> args;

        Sig(char kind, String name, List<Sig> args) {
            this.kind = kind;
            this.name = name;
            this.args = args;
        }

        /** A method signature: formal type parameters with their first bound, and parameters. */
        static final class Method {
            final Map<String, Sig> bounds = new LinkedHashMap<>();
            final List<Sig> params = new ArrayList<>();
        }

        static Method parseMethod(String s) {
            int[] pos = {0};
            Method m = new Method();
            if (peek(s, pos) == '<') {
                pos[0]++;
                while (peek(s, pos) != '>') {
                    int colon = s.indexOf(':', pos[0]);
                    if (colon <= pos[0]) {
                        throw new IllegalArgumentException("bad type parameter in " + s);
                    }
                    String name = s.substring(pos[0], colon);
                    pos[0] = colon;
                    Sig first = null;
                    while (peek(s, pos) == ':') {
                        pos[0]++;
                        if (peek(s, pos) == ':') {
                            continue;
                        }
                        Sig b = type(s, pos, 0);
                        if (first == null) {
                            first = b;
                        }
                    }
                    m.bounds.put(name, first == null ? new Sig('L', "java.lang.Object", List.of()) : first);
                }
                pos[0]++;
            }
            if (peek(s, pos) != '(') {
                throw new IllegalArgumentException("no parameter list in " + s);
            }
            pos[0]++;
            while (peek(s, pos) != ')') {
                m.params.add(type(s, pos, 0));
            }
            pos[0]++;
            if (peek(s, pos) == 'V') {
                pos[0]++;
            } else {
                type(s, pos, 0);
            }
            while (pos[0] < s.length() && s.charAt(pos[0]) == '^') {
                pos[0]++;
                type(s, pos, 0);
            }
            if (pos[0] != s.length()) {
                throw new IllegalArgumentException("trailing characters in " + s);
            }
            return m;
        }

        private static char peek(String s, int[] pos) {
            if (pos[0] >= s.length()) {
                throw new IllegalArgumentException("truncated signature " + s);
            }
            return s.charAt(pos[0]);
        }

        private static Sig type(String s, int[] pos, int depth) {
            if (depth > 64) {
                throw new IllegalArgumentException("signature nests too deep");
            }
            char c = peek(s, pos);
            switch (c) {
                case 'Z':
                case 'B':
                case 'S':
                case 'C':
                case 'I':
                case 'J':
                case 'F':
                case 'D':
                    pos[0]++;
                    return new Sig(c, null, List.of());
                case '[':
                    pos[0]++;
                    return new Sig('[', null, List.of(type(s, pos, depth + 1)));
                case 'T': {
                    int end = s.indexOf(';', pos[0]);
                    if (end < 0) {
                        throw new IllegalArgumentException("unterminated type variable in " + s);
                    }
                    String name = s.substring(pos[0] + 1, end);
                    pos[0] = end + 1;
                    return new Sig('T', name, List.of());
                }
                case 'L': {
                    pos[0]++;
                    StringBuilder name = new StringBuilder();
                    List<Sig> args = new ArrayList<>();
                    while (true) {
                        char d = peek(s, pos);
                        if (d == ';') {
                            pos[0]++;
                            break;
                        }
                        if (d == '<') {
                            pos[0]++;
                            args = new ArrayList<>();
                            while (peek(s, pos) != '>') {
                                char w = peek(s, pos);
                                if (w == '*') {
                                    pos[0]++;
                                    args.add(new Sig('*', null, List.of()));
                                } else if (w == '+' || w == '-') {
                                    pos[0]++;
                                    args.add(new Sig(w, null, List.of(type(s, pos, depth + 1))));
                                } else {
                                    args.add(type(s, pos, depth + 1));
                                }
                            }
                            pos[0]++;
                        } else if (d == '.') {
                            // An inner class of a parameterised outer class: its arguments are
                            // the inner class's own.
                            pos[0]++;
                            name.append('$');
                            args = new ArrayList<>();
                        } else if (d == '/') {
                            pos[0]++;
                            name.append('.');
                        } else {
                            pos[0]++;
                            name.append(d);
                        }
                    }
                    return new Sig('L', name.toString(), args);
                }
                default:
                    throw new IllegalArgumentException("unexpected '" + c + "' in " + s);
            }
        }
    }

    // ---------------------------------------------------------------------------------------
    // The plan of one subject

    /** The domain of one subject: callable or why not, and the values of each position. */
    static final class Plan {
        boolean callable;
        String reason;
        /** The receiver (when the subject is an instance method) first, then each parameter. */
        final List<List<Val>> positions = new ArrayList<>();
        /** Indices into {@link #positions} of parameters whose post-call state is observed. */
        final List<Integer> observedArgs = new ArrayList<>();
        boolean hasReceiver;

        static Plan not(String reason) {
            Plan p = new Plan();
            p.callable = false;
            p.reason = reason;
            return p;
        }
    }

    /** Whether the post-call state of a parameter of this type is observed. */
    static boolean observed(Class<?> t, Ctx ctx) {
        return t.isArray() || t == Object.class || isListLike(t) || (ctx.isSet(t) && !t.isEnum() && !t.isInterface());
    }

    /**
     * The plan of a method or constructor {@code e} of {@code declaring} (reflected in the
     * set loader of {@code ctx}), or of class initialisation when {@code e} is null.
     */
    static Plan plan(Class<?> declaring, Executable e, Consts k, Ctx ctx) {
        Plan p = new Plan();
        p.callable = true;
        if (e == null) {
            return p;
        }
        if (e instanceof Constructor) {
            if (declaring.isEnum()) {
                return Plan.not("enum constructor");
            }
            if (Modifier.isAbstract(declaring.getModifiers()) || declaring.isInterface()) {
                return Plan.not("constructor of an abstract class");
            }
        } else {
            int mods = e.getModifiers();
            if (Modifier.isAbstract(mods)) {
                return Plan.not("abstract method");
            }
            if (!Modifier.isStatic(mods)) {
                List<Val> r = receivers(declaring, ctx);
                if (r.isEmpty()) {
                    return Plan.not(declaring.isInterface() ? "instance method of an interface"
                            : Modifier.isAbstract(declaring.getModifiers()) ? "instance method of an abstract class"
                            : "no receiver: no constructor builds an instance");
                }
                p.positions.add(r);
                p.hasReceiver = true;
            }
        }
        Class<?>[] params = e.getParameterTypes();
        Type[] generic = genericParameterTypes(e, params.length);
        Class<?>[] fromSignature = k.signature == null ? null
                : signatureElements(k.signature, params.length, declaring, ctx.setLoader);
        for (int i = 0; i < params.length; i++) {
            List<Val> d;
            if (fromSignature != null && isListLike(params[i])) {
                Class<?> element = fromSignature[i] == null ? Integer.class : fromSignature[i];
                d = forType(params[i], null, k, ctx);
                List<Val> ed = forType(element, null, k, ctx);
                d = new ArrayList<>(d.subList(0, 2));
                if (ed != null) {
                    d.add(new ListVal(three(ed)));
                }
            } else {
                d = forType(params[i], generic == null ? null : generic[i], k, ctx);
            }
            if (d == null) {
                return Plan.not("no domain for parameter " + i + " of type " + params[i].getTypeName());
            }
            if (observed(params[i], ctx)) {
                p.observedArgs.add(p.positions.size());
            }
            p.positions.add(d);
        }
        return p;
    }

    private static Type[] genericParameterTypes(Executable e, int arity) {
        try {
            Type[] g = e.getGenericParameterTypes();
            return g.length == arity ? g : null;
        } catch (RuntimeException | LinkageError err) {
            return null;
        }
    }

    // ---------------------------------------------------------------------------------------
    // Tuples

    /** The tuples of one subject and the cap that kept them within the tuple budget. */
    static final class Cover {
        /** The tuples, as value indices; every index is below {@link #cap} when it is set. */
        final List<int[]> tuples;
        /** 0, or the number of leading values of each domain the tuples use. */
        final int cap;

        Cover(List<int[]> tuples, int cap) {
            this.tuples = tuples;
            this.cap = cap;
        }
    }

    /**
     * The tuples over positions of the given sizes within {@code budget} tuples: {@link
     * #tuples(int[], int)} when that holds at most {@code budget} tuples, otherwise the same
     * over every domain cut to its first {@code L} values (base values first, then the method's
     * constants in the order given), {@code L} the largest cut whose tuples fit the budget. The
     * product and the all-pairs cover grow with the product of the two largest domains, so
     * without the cut a method with many constants and two integer parameters would have tens
     * of thousands of tuples.
     */
    static Cover cover(int[] sizes, int max, int budget) {
        int cap = cap(sizes, max, budget);
        return new Cover(tuples(capped(sizes, cap), max), cap);
    }

    /** The sizes with every one above {@code cap} lowered to it (unchanged for cap 0). */
    static int[] capped(int[] sizes, int cap) {
        int[] out = sizes.clone();
        if (cap > 0) {
            for (int i = 0; i < out.length; i++) {
                out[i] = Math.min(out[i], cap);
            }
        }
        return out;
    }

    /** 0 when the tuples of {@code sizes} fit {@code budget}, else the largest cut that fits. */
    static int cap(int[] sizes, int max, int budget) {
        int largest = 0;
        for (int s : sizes) {
            if (s <= 0) {
                return 0;
            }
            largest = Math.max(largest, s);
        }
        if (count(sizes, max, budget) <= budget) {
            return 0;
        }
        // A cut of 1 always fits (one tuple). Every value lo takes was checked, so lo fits.
        int lo = 1;
        int hi = largest - 1;
        while (lo < hi) {
            int mid = lo + (hi - lo + 1) / 2;
            if (count(capped(sizes, mid), max, budget) <= budget) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        return lo;
    }

    /**
     * The number of tuples {@link #tuples(int[], int)} gives for {@code sizes}, or {@code over +
     * 1} when the two largest sizes alone exceed {@code over} (the cover holds their product).
     */
    private static long count(int[] sizes, int max, long over) {
        long product = 1;
        for (int s : sizes) {
            product = Math.min(product * s, (long) max + 1);
        }
        if (product <= max) {
            return product;
        }
        if (sizes.length == 1) {
            return sizes[0];
        }
        long a = 0;
        long b = 0;
        for (int s : sizes) {
            if (s > a) {
                b = a;
                a = s;
            } else if (s > b) {
                b = s;
            }
        }
        if (a * b > over) {
            return over + 1;
        }
        return allPairs(sizes).size();
    }

    /**
     * The tuples over positions of the given sizes, as value indices: the full product in
     * odometer order (the last position fastest) when it has at most {@code max} tuples,
     * otherwise a deterministic all-pairs cover in which every pair of values of every two
     * positions, and so every value in every position, occurs at least once. Not bounded:
     * {@link #cover} applies the tuple budget.
     */
    static List<int[]> tuples(int[] sizes, int max) {
        long product = 1;
        for (int s : sizes) {
            if (s <= 0) {
                return List.of();
            }
            product = Math.min(product * s, (long) max + 1);
        }
        if (product <= max) {
            return product(sizes);
        }
        return allPairs(sizes);
    }

    static List<int[]> product(int[] sizes) {
        List<int[]> out = new ArrayList<>();
        int[] idx = new int[sizes.length];
        while (true) {
            out.add(idx.clone());
            int i = sizes.length - 1;
            while (i >= 0 && ++idx[i] == sizes[i]) {
                idx[i] = 0;
                i--;
            }
            if (i < 0) {
                return out;
            }
        }
    }

    /**
     * IPOG (in-parameter-order) all-pairs generation over the positions sorted by size, largest
     * first: the product of the first two, then for each further position a greedy horizontal
     * growth (each tuple takes the value covering most uncovered pairs, the lowest on a tie)
     * and a vertical growth (new tuples for the pairs still uncovered). Unset positions take
     * value 0. No randomness: the same sizes give the same tuples.
     */
    static List<int[]> allPairs(int[] sizes) {
        int k = sizes.length;
        if (k == 0) {
            List<int[]> one = new ArrayList<>();
            one.add(new int[0]);
            return one;
        }
        if (k == 1) {
            List<int[]> out = new ArrayList<>();
            for (int v = 0; v < sizes[0]; v++) {
                out.add(new int[] {v});
            }
            return out;
        }
        Integer[] order = new Integer[k];
        for (int i = 0; i < k; i++) {
            order[i] = i;
        }
        Arrays.sort(order, (a, b) -> sizes[b] != sizes[a] ? Integer.compare(sizes[b], sizes[a]) : Integer.compare(a, b));
        int[] s = new int[k];
        for (int i = 0; i < k; i++) {
            s[i] = sizes[order[i]];
        }
        List<int[]> rows = new ArrayList<>();
        for (int a = 0; a < s[0]; a++) {
            for (int b = 0; b < s[1]; b++) {
                int[] t = new int[k];
                Arrays.fill(t, -1);
                t[0] = a;
                t[1] = b;
                rows.add(t);
            }
        }
        for (int i = 2; i < k; i++) {
            boolean[][][] covered = new boolean[i][][];
            for (int j = 0; j < i; j++) {
                covered[j] = new boolean[s[j]][s[i]];
            }
            for (int[] t : rows) {
                int best = 0;
                int bestGain = -1;
                for (int v = 0; v < s[i]; v++) {
                    int gain = 0;
                    for (int j = 0; j < i; j++) {
                        if (t[j] >= 0 && !covered[j][t[j]][v]) {
                            gain++;
                        }
                    }
                    if (gain > bestGain) {
                        best = v;
                        bestGain = gain;
                    }
                }
                t[i] = best;
                for (int j = 0; j < i; j++) {
                    if (t[j] >= 0) {
                        covered[j][t[j]][best] = true;
                    }
                }
            }
            List<int[]> added = new ArrayList<>();
            for (int j = 0; j < i; j++) {
                for (int vj = 0; vj < s[j]; vj++) {
                    for (int vi = 0; vi < s[i]; vi++) {
                        if (covered[j][vj][vi]) {
                            continue;
                        }
                        int[] found = null;
                        for (int[] t : added) {
                            if (t[i] == vi && (t[j] == -1 || t[j] == vj)) {
                                found = t;
                                break;
                            }
                        }
                        if (found == null) {
                            found = new int[k];
                            Arrays.fill(found, -1);
                            found[i] = vi;
                            added.add(found);
                        }
                        found[j] = vj;
                        covered[j][vj][vi] = true;
                    }
                }
            }
            rows.addAll(added);
        }
        List<int[]> out = new ArrayList<>(rows.size());
        for (int[] t : rows) {
            int[] r = new int[k];
            for (int i = 0; i < k; i++) {
                r[order[i]] = Math.max(t[i], 0);
            }
            out.add(r);
        }
        return out;
    }

    /** Whether {@code tuples} cover every pair of values of every two positions. */
    static boolean coversAllPairs(int[] sizes, List<int[]> tuples) {
        for (int a = 0; a < sizes.length; a++) {
            for (int b = a + 1; b < sizes.length; b++) {
                Set<Long> seen = new java.util.HashSet<>();
                for (int[] t : tuples) {
                    seen.add((long) t[a] * sizes[b] + t[b]);
                }
                if (seen.size() != sizes[a] * sizes[b]) {
                    return false;
                }
            }
        }
        for (int a = 0; a < sizes.length; a++) {
            Set<Integer> seen = new java.util.HashSet<>();
            for (int[] t : tuples) {
                seen.add(t[a]);
            }
            if (seen.size() != sizes[a]) {
                return false;
            }
        }
        return true;
    }

    /** Builds a tuple's values in {@code loader}; on failure, which position failed and why. */
    static final class Built {
        final Object[] values;
        final int failedAt;
        final Throwable failure;

        Built(Object[] values, int failedAt, Throwable failure) {
            this.values = values;
            this.failedAt = failedAt;
            this.failure = failure;
        }
    }

    static Built build(List<Val> tuple, ClassLoader loader) {
        Object[] out = new Object[tuple.size()];
        for (int i = 0; i < out.length; i++) {
            try {
                out[i] = tuple.get(i).build(loader);
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable t) {
                return new Built(out, i, t);
            }
        }
        return new Built(out, -1, null);
    }
}
