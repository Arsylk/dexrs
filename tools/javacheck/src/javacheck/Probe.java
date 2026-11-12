package javacheck;

import java.io.IOException;
import java.lang.invoke.MethodType;
import java.lang.reflect.Array;
import java.lang.reflect.Constructor;
import java.lang.reflect.Executable;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Paths;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The {@code probe} command (docs/DEOBF.md section 13.2, docs/TESTING.md "Plugin phase oracles"):
 * for every fold record the deobfuscation tests write, runs what produced the folded value on the
 * original classes and reports the section 13.3 projection of the result next to the projection
 * of the folded value.
 *
 * <p>A record's {@code root} is a fold root of docs/DEOBF.md section 12.2 in the value form of
 * {@code dexrs_plugin::json} (docs/PLUGINS.md section 4.4): a {@code call} is invoked
 * reflectively, a {@code static-element} reads that element of a static array field, a
 * {@code singleton-field} reads a field of the object a static field holds, each after
 * {@code Class.forName(name, true, loader)} in a fresh loader over the original classes and the
 * stubs. Each record runs twice, in two fresh loaders, in a child JVM started with the fixed
 * flags of {@code exec} and the run's {@code jvm_options}; results that differ between the two
 * are nondeterministic. An {@code unknown} argument that the evaluation did not use as a receiver
 * is passed as {@code null} or zero. Records the tests must not write (an {@code other} root, an
 * opaque receiver, an {@code unknown} argument used as a receiver, a call to a {@code void} method
 * other than a constructor, an {@code unknown} or {@code object} folded value) are refused, with the
 * reason, and not run.
 */
final class Probe {
    private Probe() {}

    /** The two runs of a record, each in a fresh loader. */
    static final String[] SIDES = {"O1", "O2"};

    /** Statuses, in the order the totals list them. */
    static final List<String> STATUSES = List.of("equal", "different", "nondeterministic", "refused", "failed");

    // ---------------------------------------------------------------------------------------
    // The command (the parent process)

    static Map<String, Object> run(Map<String, Object> in) throws Exception {
        long start = System.nanoTime();
        String java = Json.optString(in, "java", Paths.get(System.getProperty("java.home"), "bin", "java").toString());
        long deadlineMs = Json.optInteger(in, "deadline_ms", 2000);
        if (deadlineMs <= 0) {
            throw new Json.ShapeException("deadline_ms must be positive");
        }
        List<String> jvmOptions = Exec.jvmOptions(in);
        List<String> classes = Json.strings(in, "classes");
        if (classes.isEmpty()) {
            throw new Json.ShapeException("a probe input needs the original \"classes\"");
        }
        List<String> stubs = Json.strings(in, "stubs");
        List<Object> records = Json.array(Json.required(in, "records", "a probe input"), "records");
        List<String> flags = Exec.flags(Exec.CHILD_FLAGS, jvmOptions);

        Map<String, Object> setConfig = new LinkedHashMap<>();
        setConfig.put("op", "set");
        setConfig.put("original", new ArrayList<Object>(classes));
        setConfig.put("drivers", new ArrayList<Object>());
        setConfig.put("r", new ArrayList<Object>());
        setConfig.put("stubs", new ArrayList<Object>(stubs));
        setConfig.put("deadline_ms", deadlineMs);
        long lineTimeout = deadlineMs * SIDES.length + 30_000;

        Map<String, Long> counts = new LinkedHashMap<>();
        for (String s : STATUSES) {
            counts.put(s, 0L);
        }
        List<Object> results = new ArrayList<>();
        long starts = 0;
        long restarts = 0;
        Exec.ChildProc child = null;
        try {
            for (int i = 0; i < records.size(); i++) {
                Map<String, Object> rec = Json.object(records.get(i), "a record");
                Map<String, Object> out = new LinkedHashMap<>();
                Object id = rec.get("id");
                out.put("id", id == null ? (Object) (long) i : id);
                String refusal = refusal(rec);
                if (refusal != null) {
                    out.put("status", "refused");
                    out.put("reason", refusal);
                } else {
                    try {
                        if (child == null) {
                            starts++;
                            child = new Exec.ChildProc(java, flags);
                            child.send(setConfig);
                            Map<String, Object> ok = child.next(lineTimeout);
                            if (!Boolean.TRUE.equals(ok.get("ok"))) {
                                throw new Exec.ChildGone(false, "the child refused the classes: " + Json.write(ok));
                            }
                        }
                        Map<String, Object> req = new LinkedHashMap<>();
                        req.put("op", "probe");
                        req.put("root", rec.get("root"));
                        req.put("value", rec.get("value"));
                        child.send(req);
                        Map<String, Object> answer = child.next(lineTimeout);
                        if (answer.containsKey("timeout") || answer.containsKey("vm_error")) {
                            out.put("status", "failed");
                            out.put("reason", answer.containsKey("timeout")
                                    ? "side " + answer.get("side") + " did not finish within deadline_ms " + deadlineMs
                                    : "side " + answer.get("side") + " ended in " + answer.get("vm_error"));
                            child.kill();
                            child = null;
                            restarts++;
                        } else if (answer.containsKey("error")) {
                            // The child's own failure report, which an end line follows.
                            out.put("status", "failed");
                            out.put("reason", "the child failed: " + answer.get("error"));
                            child.next(lineTimeout);
                        } else {
                            for (Map.Entry<String, Object> e : answer.entrySet()) {
                                out.put(e.getKey(), e.getValue());
                            }
                        }
                    } catch (Exec.ChildGone g) {
                        out.put("status", "failed");
                        out.put("reason", g.getMessage());
                        if (child != null) {
                            child.kill();
                            child = null;
                        }
                        restarts++;
                    }
                }
                String status = (String) out.get("status");
                counts.merge(status, 1L, Long::sum);
                results.add(out);
            }
        } finally {
            if (child != null) {
                child.kill();
            }
        }
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("java", Main.version());
        result.put("child_flags", new ArrayList<Object>(flags));
        result.put("jvm_options", new ArrayList<Object>(jvmOptions));
        result.put("deadline_ms", deadlineMs);
        Map<String, Object> totals = new LinkedHashMap<>();
        totals.put("records", (long) records.size());
        totals.put("probed", counts.get("equal") + counts.get("different") + counts.get("nondeterministic"));
        totals.putAll(counts);
        result.put("totals", totals);
        Map<String, Object> ch = new LinkedHashMap<>();
        ch.put("starts", starts);
        ch.put("restarts", restarts);
        result.put("child", ch);
        result.put("records", results);
        result.put("elapsed_ms", (System.nanoTime() - start) / 1_000_000);
        return result;
    }

    // ---------------------------------------------------------------------------------------
    // What the tests must not write (docs/TESTING.md): checked on the shape alone

    /** Why {@code rec} is not probed, or null when it is. */
    static String refusal(Map<String, Object> rec) {
        Object r = rec.get("root");
        if (!(r instanceof Map)) {
            return "the record has no root";
        }
        Map<String, Object> root = Json.object(r, "root");
        Object kind = root.get("kind");
        if (!(kind instanceof String)) {
            return "the root has no kind";
        }
        Object value = rec.get("value");
        if (!(value instanceof Map)) {
            return "the record has no folded value";
        }
        String vt = kindOf(value);
        if (vt == null) {
            return "the folded value has no kind";
        }
        if (vt.equals("unknown")) {
            return "the folded value is unknown (a folded value is never opaque)";
        }
        if (vt.equals("object")) {
            return "the folded value is an object (that form belongs to JVM helper requests)";
        }
        switch ((String) kind) {
            case "other":
                return "root other: covered by execution equivalence only (docs/DEOBF.md section 13.2)";
            case "call": {
                for (String k : new String[] {"class", "name", "descriptor"}) {
                    if (!(root.get(k) instanceof String)) {
                        return "the call has no " + k;
                    }
                }
                String descriptor = (String) root.get("descriptor");
                if (!descriptor.startsWith("(")) {
                    return "the call's descriptor is not a method's";
                }
                if (descriptor.endsWith(")V") && !"<init>".equals(root.get("name"))) {
                    // The root of an out-param fold (docs/DEOBF.md sections 10.1, 12.2): the writer
                    // returns nothing and the record does not name the slot it filled.
                    return "a void call (an out-param writer) has no value: covered by execution equivalence only";
                }
                Object recv = root.get("receiver");
                if (recv != null) {
                    String rt = kindOf(recv);
                    if ("unknown".equals(rt)) {
                        return "the call has an opaque receiver: covered by execution equivalence only";
                    }
                    if ("object".equals(rt)) {
                        return "the call's receiver is an object (that form belongs to JVM helper requests)";
                    }
                }
                Object args = root.get("args");
                if (!(args instanceof List)) {
                    return "the call has no args";
                }
                for (Object a : (List<?>) args) {
                    String at = kindOf(a);
                    if (at == null) {
                        return "an argument has no kind";
                    }
                    if (at.equals("unknown") && a instanceof Map && Boolean.TRUE.equals(((Map<?, ?>) a).get("receiver"))) {
                        return "an unknown argument was used as a receiver: covered by execution equivalence only";
                    }
                    if (at.equals("object")) {
                        return "an argument is an object (that form belongs to JVM helper requests)";
                    }
                }
                return null;
            }
            case "static-element": {
                String m = member(root.get("field"), "field");
                if (m != null) {
                    return m;
                }
                Object idx = root.get("indices");
                if (!(idx instanceof List) || ((List<?>) idx).isEmpty()) {
                    return "the static element has no indices";
                }
                for (Object i : (List<?>) idx) {
                    if (!(i instanceof Long) || (Long) i < 0 || (Long) i > Integer.MAX_VALUE) {
                        return "an index is not an int of at least 0";
                    }
                }
                return null;
            }
            case "singleton-field": {
                String m = member(root.get("holder"), "holder");
                return m != null ? m : member(root.get("field"), "field");
            }
            default:
                return "unknown root kind " + kind;
        }
    }

    private static String member(Object m, String what) {
        if (!(m instanceof Map)) {
            return "the root has no " + what;
        }
        Map<?, ?> o = (Map<?, ?>) m;
        for (String k : new String[] {"class", "name", "descriptor"}) {
            if (!(o.get(k) instanceof String)) {
                return "the " + what + " has no " + k;
            }
        }
        return null;
    }

    private static String kindOf(Object v) {
        if (v instanceof Map && ((Map<?, ?>) v).get("t") instanceof String) {
            return (String) ((Map<?, ?>) v).get("t");
        }
        return null;
    }

    // ---------------------------------------------------------------------------------------
    // One record (in the child)

    /** A record that cannot be run as written: a missing class or member, a value that does not convert. */
    static final class Unprobeable extends Exception {
        private static final long serialVersionUID = 1L;

        Unprobeable(String message) {
            super(message);
        }
    }

    /** What the original threw. */
    static final class Thrown extends Exception {
        private static final long serialVersionUID = 1L;
        final transient Throwable thrown;

        Thrown(Throwable thrown) {
            super(null, null, false, false);
            this.thrown = thrown;
        }
    }

    /** One run of a record in its own loader, on a thread of its own under the deadline. */
    static final class Side implements Runnable {
        private final Map<String, Object> root;
        private final Object value;
        private final ClassLoader loader;
        private final boolean projectFolded;
        volatile Map<String, Object> outcome;
        volatile Object folded;
        volatile String foldedError;
        volatile String error;
        volatile VirtualMachineError vme;
        volatile Throwable internal;

        Side(Map<String, Object> root, Object value, ClassLoader loader, boolean projectFolded) {
            this.root = root;
            this.value = value;
            this.loader = loader;
            this.projectFolded = projectFolded;
        }

        @Override
        public void run() {
            try {
                Projector pj = new Projector(loader, Child::isFallback, loader);
                Class<?> type = null;
                try {
                    Result r = evaluate(root, loader);
                    type = r.type;
                    Map<String, Object> m = new LinkedHashMap<>();
                    m.put("returned", pj.project(r.value));
                    outcome = m;
                } catch (Thrown t) {
                    Map<String, Object> m = new LinkedHashMap<>();
                    m.put("threw", pj.throwable(t.thrown));
                    outcome = m;
                } catch (Unprobeable u) {
                    error = u.getMessage();
                }
                if (projectFolded && error == null) {
                    try {
                        if (type == null) {
                            type = resultType(root, loader);
                        }
                        folded = pj.project(toJava(value, type, loader, false, 0));
                    } catch (Unprobeable u) {
                        foldedError = u.getMessage();
                    }
                }
            } catch (VirtualMachineError e) {
                vme = e;
            } catch (Throwable t) {
                internal = t;
            }
        }
    }

    /** The value a root produced, with its static type. */
    static final class Result {
        final Object value;
        final Class<?> type;

        Result(Object value, Class<?> type) {
            this.value = value;
            this.type = type;
        }
    }

    /**
     * Runs one record twice and classifies it: the answer the child writes for a probe request.
     * A timeout or a VirtualMachineError is answered as such; the child then ends.
     */
    static Map<String, Object> answer(Map<String, Object> req, URL[] urls, long deadlineMs) {
        Map<String, Object> root = Json.object(req.get("root"), "root");
        Object value = req.get("value");
        Side[] sides = new Side[SIDES.length];
        for (int s = 0; s < SIDES.length; s++) {
            URLClassLoader loader = new URLClassLoader(urls, ClassLoader.getPlatformClassLoader());
            Side side = new Side(root, value, loader, s == 0);
            Thread th = new Thread(null, side, "javacheck-probe-call", 0);
            th.setDaemon(true);
            th.setContextClassLoader(loader);
            th.start();
            try {
                th.join(deadlineMs);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
            Map<String, Object> m = new LinkedHashMap<>();
            if (th.isAlive()) {
                m.put("timeout", true);
                m.put("side", SIDES[s]);
                return m;
            }
            if (side.vme != null) {
                m.put("vm_error", side.vme.getClass().getName());
                m.put("side", SIDES[s]);
                return m;
            }
            if (side.internal != null) {
                m.put("status", "failed");
                m.put("reason", "internal error on side " + SIDES[s] + ": " + side.internal);
                return m;
            }
            sides[s] = side;
            try {
                loader.close();
            } catch (IOException e) {
                // The loader is dropped either way.
            }
        }
        return classify(sides[0].outcome, sides[1].outcome, sides[0].folded, sides[0].foldedError,
                sides[0].error != null ? sides[0].error : sides[1].error);
    }

    /**
     * The status of a record from what its two runs gave ({@code o1}, {@code o2}: {@code
     * {"returned": ..}} or {@code {"threw": ..}}), the projection of the folded value (null with
     * {@code foldedError} when it does not convert to the result type) and a setup error.
     */
    static Map<String, Object> classify(Map<String, Object> o1, Map<String, Object> o2, Object folded,
            String foldedError, String error) {
        Map<String, Object> m = new LinkedHashMap<>();
        if (error != null) {
            m.put("status", "failed");
            m.put("reason", error);
            return m;
        }
        m.put("original", o1);
        if (!Json.write(o1).equals(Json.write(o2))) {
            m.put("status", "nondeterministic");
            m.put("reason", "the two runs of the original differ");
            m.put("original2", o2);
            return m;
        }
        if (foldedError != null) {
            m.put("status", "different");
            m.put("reason", "the folded value does not convert to the result type: " + foldedError);
            return m;
        }
        m.put("folded", folded);
        if (!o1.containsKey("returned")) {
            m.put("status", "different");
            m.put("reason", "the original throws");
            return m;
        }
        Object returned = o1.get("returned");
        if (Json.write(returned).equals(Json.write(folded))) {
            m.put("status", "equal");
        } else {
            m.put("status", "different");
            List<Object> diff = new ArrayList<>();
            Exec.diff("value", returned, folded, diff);
            m.put("diff", diff);
        }
        return m;
    }

    /** Runs the root in {@code loader}: invokes the call or reads the element or field. */
    static Result evaluate(Map<String, Object> root, ClassLoader loader) throws Unprobeable, Thrown {
        String kind = Json.string(root.get("kind"), "kind");
        switch (kind) {
            case "call":
                return call(root, loader);
            case "static-element": {
                Map<String, Object> f = Json.object(root.get("field"), "field");
                Field field = staticField(f, loader);
                Object v = get(field, null);
                Class<?> type = field.getType();
                for (Object o : Json.array(root.get("indices"), "indices")) {
                    long i = Json.integer(o, "index");
                    if (v == null) {
                        throw new Thrown(new NullPointerException("javacheck probe: a null array on the index path"));
                    }
                    if (!v.getClass().isArray()) {
                        throw new Unprobeable("index " + i + " into a value of " + v.getClass().getName());
                    }
                    int n = Array.getLength(v);
                    if (i >= n) {
                        throw new Thrown(new ArrayIndexOutOfBoundsException("Index " + i + " out of bounds for length " + n));
                    }
                    v = Array.get(v, (int) i);
                    type = type.isArray() ? type.getComponentType() : Object.class;
                }
                return new Result(v, type);
            }
            case "singleton-field": {
                Map<String, Object> h = Json.object(root.get("holder"), "holder");
                Map<String, Object> f = Json.object(root.get("field"), "field");
                Field holder = staticField(h, loader);
                Object obj = get(holder, null);
                if (obj == null) {
                    throw new Thrown(new NullPointerException("javacheck probe: the singleton is null"));
                }
                Class<?> owner = classOf(Json.string(f.get("class"), "class"), loader, false);
                Field field = findField(owner, Json.string(f.get("name"), "name"), Json.string(f.get("descriptor"), "descriptor"));
                if (Modifier.isStatic(field.getModifiers())) {
                    throw new Unprobeable("the singleton's field " + owner.getName() + "." + field.getName() + " is static");
                }
                if (!field.getDeclaringClass().isInstance(obj)) {
                    throw new Unprobeable("the singleton is a " + obj.getClass().getName() + ", which has no field "
                            + field.getDeclaringClass().getName() + "." + field.getName());
                }
                return new Result(get(field, obj), field.getType());
            }
            default:
                throw new Unprobeable("unknown root kind " + kind);
        }
    }

    /** The static type of what the root produces, without running it. */
    static Class<?> resultType(Map<String, Object> root, ClassLoader loader) throws Unprobeable {
        String kind = Json.string(root.get("kind"), "kind");
        switch (kind) {
            case "call": {
                String name = Json.string(root.get("name"), "name");
                if (name.equals("<init>")) {
                    return typeOf(Json.string(root.get("class"), "class"), loader);
                }
                return methodType(Json.string(root.get("descriptor"), "descriptor"), loader).returnType();
            }
            case "static-element": {
                Map<String, Object> f = Json.object(root.get("field"), "field");
                String d = Json.string(f.get("descriptor"), "descriptor");
                int n = Json.array(root.get("indices"), "indices").size();
                if (n > d.length() || !d.substring(0, n).chars().allMatch(c -> c == '[')) {
                    throw new Unprobeable("the field " + d + " has fewer than " + n + " dimensions");
                }
                return typeOf(d.substring(n), loader);
            }
            case "singleton-field":
                return typeOf(Json.string(Json.object(root.get("field"), "field").get("descriptor"), "descriptor"),
                        loader);
            default:
                throw new Unprobeable("unknown root kind " + kind);
        }
    }

    private static Result call(Map<String, Object> root, ClassLoader loader) throws Unprobeable, Thrown {
        String cls = Json.string(root.get("class"), "class");
        String name = Json.string(root.get("name"), "name");
        String descriptor = Json.string(root.get("descriptor"), "descriptor");
        Class<?> c = classOf(cls, loader, true);
        MethodType mt = methodType(descriptor, loader);
        List<Object> args = Json.array(root.get("args"), "args");
        if (args.size() != mt.parameterCount()) {
            throw new Unprobeable(args.size() + " arguments for " + descriptor);
        }
        Object[] values = new Object[args.size()];
        for (int i = 0; i < values.length; i++) {
            values[i] = toJava(args.get(i), mt.parameterType(i), loader, true, 0);
        }
        Executable e = name.equals("<init>") ? constructor(c, descriptor) : method(c, name, descriptor);
        try {
            e.setAccessible(true);
        } catch (RuntimeException denied) {
            // A member of a package that is not open: a public one is still callable.
        }
        try {
            if (e instanceof Constructor) {
                if (Modifier.isAbstract(c.getModifiers())) {
                    throw new Unprobeable("a constructor call of the abstract " + c.getName());
                }
                return new Result(((Constructor<?>) e).newInstance(values), c);
            }
            Method m = (Method) e;
            Object recv = null;
            if (!Modifier.isStatic(m.getModifiers())) {
                Object r = root.get("receiver");
                if (r == null) {
                    throw new Unprobeable("an instance call without a receiver");
                }
                recv = toJava(r, m.getDeclaringClass(), loader, false, 0);
                if (recv == null) {
                    throw new Thrown(new NullPointerException("javacheck probe: a null receiver"));
                }
            }
            if (m.getReturnType() == void.class) {
                throw new Unprobeable("a void call has no value");
            }
            return new Result(m.invoke(recv, values), m.getReturnType());
        } catch (InvocationTargetException x) {
            Throwable cause = x.getCause();
            if (cause instanceof VirtualMachineError) {
                throw (VirtualMachineError) cause;
            }
            throw new Thrown(cause);
        } catch (ExceptionInInitializerError x) {
            throw new Thrown(x);
        } catch (IllegalAccessException | IllegalArgumentException | InstantiationException x) {
            throw new Unprobeable("cannot call " + cls + "." + name + descriptor + ": " + x);
        }
    }

    private static Object get(Field f, Object obj) throws Unprobeable, Thrown {
        try {
            f.setAccessible(true);
        } catch (RuntimeException denied) {
            // A public field of a package that is not open is still readable.
        }
        try {
            return f.get(obj);
        } catch (ExceptionInInitializerError | NoClassDefFoundError x) {
            throw new Thrown(x);
        } catch (IllegalAccessException | IllegalArgumentException x) {
            throw new Unprobeable("cannot read " + f.getDeclaringClass().getName() + "." + f.getName() + ": " + x);
        }
    }

    private static Field staticField(Map<String, Object> f, ClassLoader loader) throws Unprobeable, Thrown {
        Class<?> c = classOf(Json.string(f.get("class"), "class"), loader, true);
        Field field = findField(c, Json.string(f.get("name"), "name"), Json.string(f.get("descriptor"), "descriptor"));
        if (!Modifier.isStatic(field.getModifiers())) {
            throw new Unprobeable("the field " + c.getName() + "." + field.getName() + " is not static");
        }
        return field;
    }

    // ---------------------------------------------------------------------------------------
    // Resolution (JVMS 5.4.3)

    /**
     * The class a type descriptor names, initialised when {@code init} (an initialisation error is
     * what the original throws), or an {@link Unprobeable} when it cannot be loaded.
     */
    static Class<?> classOf(String descriptor, ClassLoader loader, boolean init) throws Unprobeable, Thrown {
        String name;
        if (descriptor.startsWith("L") && descriptor.endsWith(";") && descriptor.length() > 2) {
            name = descriptor.substring(1, descriptor.length() - 1).replace('/', '.');
        } else if (descriptor.startsWith("[")) {
            name = descriptor.replace('/', '.');
        } else {
            throw new Unprobeable(descriptor + " is not a class or array descriptor");
        }
        try {
            return Class.forName(name, init, loader);
        } catch (ClassNotFoundException x) {
            throw new Unprobeable("no class " + name);
        } catch (ExceptionInInitializerError x) {
            throw new Thrown(x);
        } catch (LinkageError x) {
            if (init) {
                throw new Thrown(x);
            }
            throw new Unprobeable("cannot load " + name + ": " + x);
        }
    }

    /** The class of any type descriptor, primitives included; never initialised. */
    static Class<?> typeOf(String descriptor, ClassLoader loader) throws Unprobeable {
        switch (descriptor) {
            case "Z": return boolean.class;
            case "B": return byte.class;
            case "S": return short.class;
            case "C": return char.class;
            case "I": return int.class;
            case "J": return long.class;
            case "F": return float.class;
            case "D": return double.class;
            case "V": return void.class;
            default:
                try {
                    return classOf(descriptor, loader, false);
                } catch (Thrown t) {
                    throw new Unprobeable("cannot load " + descriptor + ": " + t.thrown);
                }
        }
    }

    static MethodType methodType(String descriptor, ClassLoader loader) throws Unprobeable {
        try {
            return MethodType.fromMethodDescriptorString(descriptor, loader);
        } catch (IllegalArgumentException | TypeNotPresentException x) {
            throw new Unprobeable("cannot read the descriptor " + descriptor + ": " + x.getMessage());
        }
    }

    private static Constructor<?> constructor(Class<?> c, String descriptor) throws Unprobeable {
        for (Constructor<?> k : c.getDeclaredConstructors()) {
            if (Domain.descriptor(k).equals(descriptor)) {
                return k;
            }
        }
        throw new Unprobeable(c.getName() + " has no constructor " + descriptor);
    }

    /** Method resolution: the class and its superclasses, then the superinterfaces breadth-first. */
    private static Method method(Class<?> c, String name, String descriptor) throws Unprobeable {
        for (Class<?> k = c; k != null; k = k.getSuperclass()) {
            Method m = declared(k, name, descriptor);
            if (m != null) {
                return m;
            }
        }
        Deque<Class<?>> queue = new ArrayDeque<>();
        Set<Class<?>> seen = new HashSet<>();
        for (Class<?> k = c; k != null; k = k.getSuperclass()) {
            for (Class<?> i : k.getInterfaces()) {
                queue.add(i);
            }
        }
        while (!queue.isEmpty()) {
            Class<?> i = queue.poll();
            if (!seen.add(i)) {
                continue;
            }
            Method m = declared(i, name, descriptor);
            if (m != null && !Modifier.isStatic(m.getModifiers())) {
                return m;
            }
            for (Class<?> j : i.getInterfaces()) {
                queue.add(j);
            }
        }
        throw new Unprobeable(c.getName() + " has no method " + name + descriptor);
    }

    private static Method declared(Class<?> k, String name, String descriptor) {
        Method found = null;
        for (Method m : k.getDeclaredMethods()) {
            if (m.getName().equals(name) && Domain.descriptor(m).equals(descriptor)
                    && (found == null || (found.isBridge() && !m.isBridge()))) {
                found = m;
            }
        }
        return found;
    }

    /** Field resolution: the class, its superinterfaces, then its superclass, recursively. */
    static Field findField(Class<?> c, String name, String descriptor) throws Unprobeable {
        Field f = field(c, name, descriptor, 0);
        if (f == null) {
            throw new Unprobeable(c.getName() + " has no field " + name + " " + descriptor);
        }
        return f;
    }

    private static Field field(Class<?> c, String name, String descriptor, int depth) {
        if (c == null || depth > 64) {
            return null;
        }
        for (Field f : c.getDeclaredFields()) {
            if (f.getName().equals(name) && descriptorOf(f.getType()).equals(descriptor)) {
                return f;
            }
        }
        for (Class<?> i : c.getInterfaces()) {
            Field f = field(i, name, descriptor, depth + 1);
            if (f != null) {
                return f;
            }
        }
        return field(c.getSuperclass(), name, descriptor, depth + 1);
    }

    static String descriptorOf(Class<?> c) {
        return MethodType.methodType(c).toMethodDescriptorString().substring(2);
    }

    // ---------------------------------------------------------------------------------------
    // The value form (docs/PLUGINS.md section 4.4) as Java values

    /**
     * {@code v}, a value of the value form, as a value of type {@code target} in {@code loader}:
     * a primitive target gets its box, a reference target the object. An integral value converts
     * to a primitive type whose range holds it (a DEX register holds a byte or a char as an int),
     * and widens as {@code Method.invoke} widens; a primitive for a reference type is boxed by its
     * own kind. With {@code argument}, an {@code unknown} value is {@code null} or zero.
     */
    static Object toJava(Object v, Class<?> target, ClassLoader loader, boolean argument, int depth) throws Unprobeable {
        if (depth > 256) {
            throw new Unprobeable("values nest more than 256 levels");
        }
        if (!(v instanceof Map)) {
            throw new Unprobeable("not a value: " + Exec.brief(v));
        }
        Map<?, ?> m = (Map<?, ?>) v;
        Object t = m.get("t");
        if (!(t instanceof String)) {
            throw new Unprobeable("a value without a kind");
        }
        String kind = (String) t;
        Object x = m.get("v");
        Object out;
        switch (kind) {
            case "unknown":
                if (!argument) {
                    throw new Unprobeable("an unknown value where a constant is needed");
                }
                return zero(target);
            case "object":
                throw new Unprobeable("an object value (JVM helper requests only)");
            case "null":
                if (target.isPrimitive()) {
                    throw new Unprobeable("null for " + target.getName());
                }
                return null;
            case "boolean":
                if (!(x instanceof Boolean)) {
                    throw new Unprobeable("a boolean value that is not true or false");
                }
                out = x;
                break;
            case "int":
            case "byte":
            case "short":
            case "char": {
                long n = number(x, kind);
                long[] range = range(kind);
                if (n < range[0] || n > range[1]) {
                    throw new Unprobeable(kind + " value " + n + " out of range");
                }
                if (target.isPrimitive()) {
                    return integral(n, target, kind);
                }
                out = kind.equals("int") ? (Object) (int) n : kind.equals("byte") ? (Object) (byte) n
                        : kind.equals("short") ? (Object) (short) n : (Object) (char) n;
                break;
            }
            case "long": {
                long n = decimal(x, kind);
                if (target == float.class) {
                    return (float) n;
                }
                if (target == double.class) {
                    return (double) n;
                }
                out = n;
                break;
            }
            case "float": {
                float f = Float.intBitsToFloat((int) number(x, kind));
                if (target == double.class) {
                    return (double) f;
                }
                out = f;
                break;
            }
            case "double":
                out = Double.longBitsToDouble(decimal(x, kind));
                break;
            case "string":
                if (!(x instanceof String)) {
                    throw new Unprobeable("a string value that is not a string");
                }
                out = x;
                break;
            case "class":
                if (!(x instanceof String)) {
                    throw new Unprobeable("a class value without a descriptor");
                }
                out = typeOf((String) x, loader);
                break;
            default:
                if (!kind.startsWith("[")) {
                    throw new Unprobeable("unknown value kind " + kind);
                }
                out = array(kind, x, loader, depth);
        }
        Class<?> box = target.isPrimitive() ? MethodType.methodType(target).wrap().returnType() : target;
        if (!box.isInstance(out)) {
            throw new Unprobeable("a " + kind + " value for " + target.getName());
        }
        return out;
    }

    private static Object array(String descriptor, Object items, ClassLoader loader, int depth) throws Unprobeable {
        Class<?> arrayClass = typeOf(descriptor, loader);
        if (!arrayClass.isArray()) {
            throw new Unprobeable(descriptor + " is not an array type");
        }
        if (!(items instanceof List)) {
            throw new Unprobeable("an array value without elements");
        }
        List<?> list = (List<?>) items;
        Class<?> component = arrayClass.getComponentType();
        Object arr = Array.newInstance(component, list.size());
        for (int i = 0; i < list.size(); i++) {
            Object e = list.get(i);
            Object element;
            if (component == boolean.class) {
                if (!(e instanceof Boolean)) {
                    throw new Unprobeable("a boolean[] element that is not a boolean");
                }
                element = e;
            } else if (component == byte.class || component == short.class || component == char.class
                    || component == int.class) {
                String k = component.getName();
                long n = number(e, k);
                long[] range = range(k);
                if (n < range[0] || n > range[1]) {
                    throw new Unprobeable(k + "[] element " + n + " out of range");
                }
                element = integral(n, component, k);
            } else if (component == long.class) {
                element = decimal(e, "long[] element");
            } else if (component == float.class) {
                element = Float.intBitsToFloat((int) number(e, "float[] element"));
            } else if (component == double.class) {
                element = Double.longBitsToDouble(decimal(e, "double[] element"));
            } else {
                element = toJava(e, component, loader, false, depth + 1);
            }
            Array.set(arr, i, element);
        }
        return arr;
    }

    private static long number(Object x, String what) throws Unprobeable {
        if (!(x instanceof Long)) {
            throw new Unprobeable("a " + what + " value that is not an integer");
        }
        return (Long) x;
    }

    /** A canonical decimal string (the form of long and double values) as a long. */
    private static long decimal(Object x, String what) throws Unprobeable {
        if (!(x instanceof String)) {
            throw new Unprobeable("a " + what + " value that is not a decimal string");
        }
        String s = (String) x;
        try {
            long n = Long.parseLong(s);
            if (!Long.toString(n).equals(s)) {
                throw new Unprobeable("a " + what + " value that is not canonical decimal: " + s);
            }
            return n;
        } catch (NumberFormatException e) {
            throw new Unprobeable("a " + what + " value that is not a decimal string: " + s);
        }
    }

    private static long[] range(String kind) {
        switch (kind) {
            case "byte": return new long[] {Byte.MIN_VALUE, Byte.MAX_VALUE};
            case "short": return new long[] {Short.MIN_VALUE, Short.MAX_VALUE};
            case "char": return new long[] {Character.MIN_VALUE, Character.MAX_VALUE};
            case "float":
            case "int": return new long[] {Integer.MIN_VALUE, Integer.MAX_VALUE};
            default: return new long[] {Long.MIN_VALUE, Long.MAX_VALUE};
        }
    }

    /** {@code n} as the box of the primitive {@code target}, if its range holds it. */
    private static Object integral(long n, Class<?> target, String kind) throws Unprobeable {
        if (target == boolean.class) {
            if (n == 0 || n == 1) {
                return n == 1;
            }
        } else if (target == byte.class) {
            if (n >= Byte.MIN_VALUE && n <= Byte.MAX_VALUE) {
                return (byte) n;
            }
        } else if (target == short.class) {
            if (n >= Short.MIN_VALUE && n <= Short.MAX_VALUE) {
                return (short) n;
            }
        } else if (target == char.class) {
            if (n >= Character.MIN_VALUE && n <= Character.MAX_VALUE) {
                return (char) n;
            }
        } else if (target == int.class) {
            return (int) n;
        } else if (target == long.class) {
            return n;
        } else if (target == float.class) {
            return (float) n;
        } else if (target == double.class) {
            return (double) n;
        }
        throw new Unprobeable("a " + kind + " value " + n + " for " + target.getName());
    }

    private static Object zero(Class<?> target) {
        if (!target.isPrimitive()) {
            return null;
        }
        return Array.get(Array.newInstance(target, 1), 0);
    }
}
