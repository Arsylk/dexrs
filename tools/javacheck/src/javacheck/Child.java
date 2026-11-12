package javacheck;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.PrintStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.lang.reflect.Constructor;
import java.lang.reflect.Executable;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Predicate;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * The child JVM of the {@code exec} command (docs/DECOMPILE.md section 13.3). It reads one
 * request per line from standard input and answers with lines on the file descriptor that was
 * standard output when it started, each prefixed with {@link #MARK}; {@code System.out} and
 * {@code System.err} are replaced so that code under test cannot reach that channel by
 * accident. A timeout or a {@link VirtualMachineError} ends the process right after the line
 * that reports it, since a running thread cannot be stopped safely: the parent restarts it.
 */
public final class Child {
    private Child() {}

    /** The prefix of every protocol line. */
    static final String MARK = "\u0001jc ";

    private static final PrintStream DISCARD = new PrintStream(OutputStream.nullOutputStream());
    private static PrintStream proto;

    private static URL[] oUrls = new URL[0];
    private static URL[] rUrls = new URL[0];
    private static List<Path> originals = List.of();
    private static List<Path> drivers = List.of();
    private static URLClassLoader meta;
    private static final Map<String, Boolean> PROBES = new HashMap<>();
    private static final Set<String> FAILED_PROBES = new HashSet<>();
    private static long deadlineMs = 2000;
    private static boolean haltAfterRequest;

    public static void main(String[] args) throws IOException {
        proto = new PrintStream(new FileOutputStream(FileDescriptor.out), false, StandardCharsets.UTF_8);
        InputStream requests = new FileInputStream(FileDescriptor.in);
        System.setOut(DISCARD);
        System.setErr(DISCARD);
        // Code under test that reads System.in sees an empty stream, not the requests.
        System.setIn(InputStream.nullInputStream());
        Map<String, Object> ready = new LinkedHashMap<>();
        ready.put("ready", true);
        ready.put("java", Main.version());
        emit(ready);
        BufferedReader in = new BufferedReader(new InputStreamReader(requests, StandardCharsets.UTF_8));
        String line;
        while ((line = in.readLine()) != null) {
            try {
                handle(Json.object(Json.parse(line), "request"));
            } catch (VirtualMachineError e) {
                Map<String, Object> m = new LinkedHashMap<>();
                m.put("vm_error", e.getClass().getName());
                emit(m);
                halt(5);
            } catch (Throwable t) {
                Map<String, Object> m = new LinkedHashMap<>();
                StringWriter w = new StringWriter();
                t.printStackTrace(new PrintWriter(w));
                m.put("error", w.toString());
                emit(m);
                emit(Map.of("end", true));
            }
            if (haltAfterRequest) {
                halt(4);
            }
        }
        halt(0);
    }

    private static void halt(int status) {
        proto.flush();
        Runtime.getRuntime().halt(status);
    }

    static void emit(Map<String, ?> m) {
        proto.print(MARK);
        proto.print(Json.write(m));
        proto.print('\n');
        proto.flush();
        if (proto.checkError()) {
            // The parent is gone (its end of the pipe closed): nobody reads the rest of the
            // subject, so stop instead of running its remaining tuples.
            Runtime.getRuntime().halt(6);
        }
    }

    private static void handle(Map<String, Object> req) throws Exception {
        String op = Json.string(Json.required(req, "op", "a request"), "op");
        switch (op) {
            case "set":
                set(req);
                break;
            case "enumerate":
                enumerate();
                break;
            case "subject":
                subject(req);
                break;
            case "probe":
                probeRecord(req);
                break;
            default:
                throw new IllegalArgumentException("unknown op " + op);
        }
    }

    // ---------------------------------------------------------------------------------------
    // Class files

    static URL[] urls(List<Path> paths) throws IOException {
        URL[] out = new URL[paths.size()];
        for (int i = 0; i < out.length; i++) {
            out[i] = paths.get(i).toUri().toURL();
        }
        return out;
    }

    /** The class files under a directory or in a JAR: binary name to entry path, sorted. */
    static TreeMap<String, String> classFiles(Path p) throws IOException {
        TreeMap<String, String> out = new TreeMap<>();
        if (Files.isDirectory(p)) {
            try (Stream<Path> s = Files.walk(p)) {
                s.filter(f -> f.toString().endsWith(".class") && Files.isRegularFile(f)).forEach(f -> {
                    String rel = p.relativize(f).toString().replace(File.separatorChar, '/');
                    out.put(binaryName(rel), rel);
                });
            }
        } else if (Files.isRegularFile(p)) {
            try (ZipFile z = new ZipFile(p.toFile())) {
                for (ZipEntry e : java.util.Collections.list(z.entries())) {
                    if (!e.isDirectory() && e.getName().endsWith(".class") && !e.getName().startsWith("META-INF/")) {
                        out.put(binaryName(e.getName()), e.getName());
                    }
                }
            }
        }
        return out;
    }

    static String binaryName(String entry) {
        return entry.substring(0, entry.length() - ".class".length()).replace('/', '.');
    }

    // ---------------------------------------------------------------------------------------
    // Requests

    private static List<Path> paths(Map<String, Object> req, String key) {
        List<Path> out = new ArrayList<>();
        for (String s : Json.strings(req, key)) {
            out.add(Paths.get(s));
        }
        return out;
    }

    private static void set(Map<String, Object> req) throws IOException {
        originals = paths(req, "original");
        drivers = paths(req, "drivers");
        // The stubs follow everything else in every loader: O1, O2, R, the probes' fresh loaders
        // and the reflection-only one. They are never enumerated, so they are never subjects.
        List<Path> stubs = paths(req, "stubs");
        List<Path> o = new ArrayList<>(originals);
        o.addAll(drivers);
        o.addAll(stubs);
        oUrls = urls(o);
        List<Path> r = paths(req, "r");
        r.addAll(stubs);
        rUrls = urls(r);
        deadlineMs = Json.optInteger(req, "deadline_ms", 2000);
        meta = new URLClassLoader(oUrls, ClassLoader.getPlatformClassLoader());
        PROBES.clear();
        FAILED_PROBES.clear();
        FAILED_PROBES.addAll(Json.strings(req, "failed_probes"));
        emit(Map.of("ok", true));
    }

    private static boolean named(Class<?> c) {
        try {
            return !c.isSynthetic() && !c.isHidden() && !c.isAnonymousClass() && !c.isLocalClass();
        } catch (LinkageError e) {
            return false;
        }
    }

    /**
     * The binary name of the outermost class enclosing {@code c} (named {@code name}): from
     * reflection, or, when {@code c} is null (it could not be loaded) or its enclosing classes
     * cannot be read, the part of the name before the first {@code $} of its simple name.
     */
    static String outermost(Class<?> c, String name) {
        if (c != null) {
            Class<?> cur = c;
            try {
                for (int i = 0; i < 64; i++) {
                    Class<?> e = cur.getEnclosingClass();
                    if (e == null) {
                        return cur.getName();
                    }
                    cur = e;
                }
                return cur.getName();
            } catch (LinkageError e) {
                // Fall back to the name below.
            }
        }
        int dollar = name.indexOf('$', name.lastIndexOf('.') + 1);
        return dollar > 0 ? name.substring(0, dollar) : name;
    }

    private static Map<String, Object> subjectEntry(String cls, String name, String descriptor, String kind,
            boolean driver) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("class", cls);
        m.put("name", name);
        m.put("descriptor", descriptor);
        m.put("kind", kind);
        if (driver) {
            m.put("driver", true);
        }
        return m;
    }

    private static void enumerate() throws IOException {
        List<Object> classes = new ArrayList<>();
        List<Map<String, Object>> subjects = new ArrayList<>();
        List<Object> errors = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        List<Path> all = new ArrayList<>(originals);
        all.addAll(drivers);
        for (int origin = 0; origin < all.size(); origin++) {
            boolean driver = origin >= originals.size();
            for (Map.Entry<String, String> e : classFiles(all.get(origin)).entrySet()) {
                String name = e.getKey();
                if (!seen.add(name) || name.endsWith("module-info") || name.endsWith("package-info")) {
                    continue;
                }
                Map<String, Object> info = new LinkedHashMap<>();
                info.put("name", name);
                info.put("origin", (long) origin);
                info.put("entry", e.getValue());
                if (driver) {
                    info.put("driver", true);
                }
                Class<?> c;
                try {
                    c = Class.forName(name, false, meta);
                } catch (ClassNotFoundException | LinkageError err) {
                    info.put("outermost", outermost(null, name));
                    info.put("named", false);
                    classes.add(info);
                    errors.add(Map.of("class", name, "error", Projector.message(err.toString())));
                    continue;
                }
                boolean isNamed = named(c);
                info.put("outermost", outermost(c, name));
                info.put("named", isNamed);
                classes.add(info);
                if (!isNamed) {
                    continue;
                }
                subjects.add(subjectEntry(name, "<clinit>", "()V", "class-init", driver));
                try {
                    for (Constructor<?> k : c.getDeclaredConstructors()) {
                        if (!k.isSynthetic()) {
                            subjects.add(subjectEntry(name, "<init>", Domain.descriptor(k), "constructor", driver));
                        }
                    }
                    for (Method m : c.getDeclaredMethods()) {
                        if (!m.isSynthetic() && !m.isBridge()) {
                            subjects.add(subjectEntry(name, m.getName(), Domain.descriptor(m), "method", driver));
                        }
                    }
                } catch (LinkageError err) {
                    errors.add(Map.of("class", name, "error", Projector.message(err.toString())));
                }
            }
        }
        subjects.sort(Comparator.comparing((Map<String, Object> m) -> (String) m.get("class"))
                .thenComparing(m -> (String) m.get("name"))
                .thenComparing(m -> (String) m.get("descriptor")));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("classes", classes);
        out.put("subjects", subjects);
        out.put("errors", errors);
        emit(out);
    }

    /** The method or constructor {@code name}{@code descriptor} of {@code c}, or null. */
    static Executable find(Class<?> c, String name, String descriptor) {
        if (name.equals("<init>")) {
            for (Constructor<?> k : c.getDeclaredConstructors()) {
                if (Domain.descriptor(k).equals(descriptor)) {
                    return k;
                }
            }
            return null;
        }
        Executable found = null;
        for (Method m : c.getDeclaredMethods()) {
            if (m.getName().equals(name) && Domain.descriptor(m).equals(descriptor)) {
                if (found == null || (((Method) found).isBridge() && !m.isBridge())) {
                    found = m;
                }
            }
        }
        return found;
    }

    /** Why the subject is not in R, or null when it is. */
    private static String missingInR(ClassLoader r, String cls, String name, String descriptor, String kind) {
        Class<?> rc;
        try {
            rc = Class.forName(cls, false, r);
        } catch (ClassNotFoundException e) {
            return "class " + cls + " is not in R";
        } catch (LinkageError e) {
            return "class " + cls + " cannot be loaded in R: " + Projector.message(e.toString());
        }
        if (kind.equals("class-init")) {
            return null;
        }
        try {
            if (find(rc, name, descriptor) == null) {
                return "R's " + cls + " has no " + name + descriptor;
            }
        } catch (LinkageError e) {
            return "the members of R's " + cls + " cannot be read: " + Projector.message(e.toString());
        }
        return null;
    }

    private static void subject(Map<String, Object> req) throws Exception {
        String cls = Json.string(Json.required(req, "class", "a subject"), "class");
        String name = Json.string(Json.required(req, "name", "a subject"), "name");
        String descriptor = Json.string(Json.required(req, "descriptor", "a subject"), "descriptor");
        String kind = Json.string(Json.required(req, "kind", "a subject"), "kind");
        int from = (int) Json.optInteger(req, "from", 0);
        int to = (int) Json.optInteger(req, "to", -1);
        boolean run = Json.optString(req, "mode", "run").equals("run");
        long deadline = Json.optInteger(req, "deadline_ms", deadlineMs);
        int maxTuples = (int) Json.optInteger(req, "max_tuples", 512);
        int tupleBudget = (int) Math.min(Integer.MAX_VALUE,
                Math.max(maxTuples, Json.optInteger(req, "tuple_budget", 4L * maxTuples)));
        Domain.Consts consts = Domain.Consts.of(req.get("consts") == null ? null
                : Json.object(req.get("consts"), "consts"));

        Domain.Plan plan;
        Class<?> mc = null;
        try {
            mc = Class.forName(cls, false, meta);
            Executable me = kind.equals("class-init") ? null : find(mc, name, descriptor);
            if (!kind.equals("class-init") && me == null) {
                plan = Domain.Plan.not("not found in the original");
            } else {
                Domain.Ctx ctx = new Domain.Ctx(meta, v -> probe(v, deadline));
                plan = Domain.plan(mc, me, consts, ctx);
            }
        } catch (ClassNotFoundException | LinkageError | RuntimeException e) {
            plan = Domain.Plan.not("cannot reflect on the original: " + Projector.message(e.toString()));
        }
        int[] sizes = new int[plan.positions.size()];
        for (int i = 0; i < sizes.length; i++) {
            sizes[i] = plan.positions.get(i).size();
        }
        Domain.Cover cover = plan.callable ? Domain.cover(sizes, maxTuples, tupleBudget)
                : new Domain.Cover(List.of(), 0);
        List<int[]> tuples = cover.tuples;
        Map<String, Object> domain = new LinkedHashMap<>();
        domain.put("callable", plan.callable);
        domain.put("reason", plan.reason);
        domain.put("count", (long) tuples.size());
        List<Object> sizeList = new ArrayList<>();
        for (int s : sizes) {
            sizeList.add((long) s);
        }
        domain.put("sizes", sizeList);
        if (cover.cap > 0) {
            domain.put("cap", (long) cover.cap);
        }
        domain.put("receiver", plan.hasReceiver);
        Map<String, Object> head = new LinkedHashMap<>();
        head.put("domain", domain);
        if (!run) {
            emit(head);
            emit(Map.of("end", true));
            return;
        }
        // Every subject is looked up in R, whether or not the domain can call it: section 13.3
        // makes any subject missing in R a difference.
        URLClassLoader r = new URLClassLoader(rUrls, ClassLoader.getPlatformClassLoader());
        String missing = missingInR(r, cls, name, descriptor, kind);
        if (missing != null || !plan.callable) {
            if (missing != null) {
                head.put("missing", missing);
            }
            emit(head);
            emit(Map.of("end", true));
            closeQuietly(r);
            return;
        }
        URLClassLoader o1 = new URLClassLoader(oUrls, ClassLoader.getPlatformClassLoader());
        URLClassLoader o2 = new URLClassLoader(oUrls, ClassLoader.getPlatformClassLoader());
        emit(head);
        int last = to < 0 ? tuples.size() - 1 : Math.min(to, tuples.size() - 1);
        String[] sides = {"O1", "O2", "R"};
        ClassLoader[] loaders = {o1, o2, r};
        // What each side's loader has seen of the fallback, for the whole subject (its static
        // state lives as long as the loader).
        Fallbacks[] fallbacks = {new Fallbacks(), new Fallbacks(), new Fallbacks()};
        for (int t = Math.max(from, 0); t <= last; t++) {
            int[] idx = tuples.get(t);
            List<Domain.Val> vals = new ArrayList<>();
            List<Object> shows = new ArrayList<>();
            for (int i = 0; i < idx.length; i++) {
                Domain.Val v = plan.positions.get(i).get(idx[i]);
                vals.add(v);
                shows.add(v.show());
            }
            for (int s = 0; s < 3; s++) {
                Call call = new Call(cls, name, descriptor, kind, loaders[s], vals, plan, fallbacks[s]);
                Thread th = new Thread(null, call, "javacheck-call", 0);
                th.setDaemon(true);
                th.setContextClassLoader(loaders[s]);
                th.start();
                th.join(deadline);
                Map<String, Object> line = new LinkedHashMap<>();
                line.put("t", (long) t);
                line.put("side", sides[s]);
                if (s == 0) {
                    line.put("args", shows);
                }
                if (th.isAlive()) {
                    line.put("timeout", true);
                    emit(line);
                    halt(3);
                }
                if (call.vme != null) {
                    line.put("vm_error", call.vme.getClass().getName());
                    emit(line);
                    halt(5);
                }
                if (call.internal != null) {
                    StringWriter w = new StringWriter();
                    call.internal.printStackTrace(new PrintWriter(w));
                    throw new IllegalStateException("internal error observing " + sides[s] + ": " + w);
                }
                line.put("obs", call.obs);
                if (call.fallback) {
                    line.put("fallback", true);
                }
                emit(line);
            }
        }
        emit(Map.of("end", true));
        closeQuietly(o1);
        closeQuietly(o2);
        closeQuietly(r);
    }

    private static void closeQuietly(URLClassLoader l) {
        try {
            l.close();
        } catch (IOException e) {
            // Nothing to do: the loader is dropped either way.
        }
    }

    // ---------------------------------------------------------------------------------------
    // The probe command (docs/DEOBF.md section 13.2)

    /**
     * Answers one fold record of the {@code probe} command over fresh loaders on the original
     * classes and the stubs, ending the process right after a timeout or a VirtualMachineError
     * as a subject's tuple does.
     */
    private static void probeRecord(Map<String, Object> req) {
        Map<String, Object> answer;
        try {
            answer = Probe.answer(req, oUrls, deadlineMs);
        } catch (RuntimeException e) {
            answer = new LinkedHashMap<>();
            answer.put("status", "failed");
            answer.put("reason", "the request cannot be read: " + e.getMessage());
        }
        emit(answer);
        if (answer.containsKey("timeout")) {
            halt(3);
        }
        if (answer.containsKey("vm_error")) {
            halt(5);
        }
    }

    // ---------------------------------------------------------------------------------------
    // Probes of instance recipes

    private static boolean probe(Domain.NewVal v, long deadline) {
        String key = v.key();
        Boolean known = PROBES.get(key);
        if (known != null) {
            return known;
        }
        if (FAILED_PROBES.contains(key)) {
            PROBES.put(key, false);
            return false;
        }
        emit(Map.of("probe_begin", key));
        URLClassLoader fresh = new URLClassLoader(oUrls, ClassLoader.getPlatformClassLoader());
        Throwable[] failure = new Throwable[1];
        Thread th = new Thread(null, () -> {
            try {
                v.build(fresh);
            } catch (Throwable t) {
                failure[0] = t;
            }
        }, "javacheck-probe", 0);
        th.setDaemon(true);
        th.setContextClassLoader(fresh);
        th.start();
        boolean ok;
        try {
            th.join(deadline);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("probe", key);
        if (th.isAlive()) {
            ok = false;
            m.put("timeout", true);
            haltAfterRequest = true;
        } else if (failure[0] instanceof VirtualMachineError) {
            ok = false;
            m.put("vm_error", failure[0].getClass().getName());
            haltAfterRequest = true;
        } else {
            ok = failure[0] == null;
            if (!ok) {
                m.put("threw", failure[0].getClass().getName());
            }
            closeQuietly(fresh);
        }
        m.put("ok", ok);
        emit(m);
        PROBES.put(key, ok);
        return ok;
    }

    // ---------------------------------------------------------------------------------------
    // One call on one side

    /**
     * Whether the cause chain of {@code t} holds the dex-rs fallback, judged without any
     * history: {@link Fallbacks#test} on a fresh instance.
     */
    static boolean isFallback(Throwable t) {
        return new Fallbacks().test(t);
    }

    /**
     * Recognises the dex-rs fallback (docs/DECOMPILE.md section 11) in what one side's code
     * threw, for section 13.3's fallback-reached. One instance serves one side's loader for one
     * subject, because a class whose static initialiser fell back stays erroneous in that loader:
     * the first access throws an ExceptionInInitializerError caused by the fallback, every later
     * one a NoClassDefFoundError "Could not initialize class X" that carries at most HotSpot's
     * textual record of the first exception. A throwable is the fallback when its cause chain
     * holds
     *
     * <ul>
     *   <li>an UnsupportedOperationException whose message starts with {@code dex-rs:};
     *   <li>an ExceptionInInitializerError whose message starts with {@code Exception
     *       java.lang.UnsupportedOperationException: dex-rs:} (HotSpot's record, the cause of the
     *       NoClassDefFoundError; checked on JDK 21 and 25); or
     *   <li>a NoClassDefFoundError "Could not initialize class X" for a class X whose static
     *       initialiser was on the stack of a fallback this instance saw before (this covers a
     *       class whose initialiser failed because another class's initialiser fell back, where
     *       HotSpot's record names only the ExceptionInInitializerError).
     * </ul>
     */
    static final class Fallbacks implements Predicate<Throwable> {
        private static final String RECORD = "Exception java.lang.UnsupportedOperationException: dex-rs:";
        private static final String NOT_INITIALISED = "Could not initialize class ";
        private final Set<String> failedInit = java.util.Collections.synchronizedSet(new HashSet<>());

        @Override
        public boolean test(Throwable t) {
            IdentityHashMap<Throwable, Boolean> seen = new IdentityHashMap<>();
            for (Throwable x = t; x != null && seen.size() < 64 && seen.put(x, Boolean.TRUE) == null; x = cause(x)) {
                String m = message(x);
                if (m == null) {
                    continue;
                }
                if ((x instanceof UnsupportedOperationException && m.startsWith("dex-rs:"))
                        || (x instanceof ExceptionInInitializerError && m.startsWith(RECORD))) {
                    record(x);
                    return true;
                }
                if (x instanceof NoClassDefFoundError && m.startsWith(NOT_INITIALISED)
                        && failedInit.contains(m.substring(NOT_INITIALISED.length()).trim())) {
                    return true;
                }
            }
            return false;
        }

        /** Remembers every class whose static initialiser is on the stack of a fallback. */
        private void record(Throwable x) {
            StackTraceElement[] frames;
            try {
                frames = x.getStackTrace();
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable e) {
                return;
            }
            for (StackTraceElement f : frames) {
                if (f != null && "<clinit>".equals(f.getMethodName())) {
                    failedInit.add(f.getClassName());
                }
            }
        }

        private static String message(Throwable x) {
            try {
                return x.getMessage();
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable e) {
                // A message that cannot be read is not the fallback's.
                return null;
            }
        }

        private static Throwable cause(Throwable x) {
            try {
                return x.getCause();
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable e) {
                return null;
            }
        }
    }

    /** One call of a subject on one side, run on a thread of its own under the deadline. */
    static final class Call implements Runnable {
        private final String cls;
        private final String name;
        private final String descriptor;
        private final String kind;
        private final ClassLoader loader;
        private final List<Domain.Val> vals;
        private final Domain.Plan plan;
        private final Fallbacks fallbacks;
        volatile Map<String, Object> obs;
        volatile VirtualMachineError vme;
        volatile Throwable internal;
        volatile boolean fallback;

        Call(String cls, String name, String descriptor, String kind, ClassLoader loader, List<Domain.Val> vals,
                Domain.Plan plan, Fallbacks fallbacks) {
            this.cls = cls;
            this.name = name;
            this.descriptor = descriptor;
            this.kind = kind;
            this.loader = loader;
            this.vals = vals;
            this.plan = plan;
            this.fallbacks = fallbacks;
        }

        @Override
        public void run() {
            Projector.Sink out = new Projector.Sink();
            Projector.Sink err = new Projector.Sink();
            PrintStream po = new PrintStream(out, true, StandardCharsets.UTF_8);
            PrintStream pe = new PrintStream(err, true, StandardCharsets.UTF_8);
            System.setOut(po);
            System.setErr(pe);
            try {
                Projector pj = new Projector(loader, fallbacks, meta);
                Map<String, Object> m = observe(pj);
                // A fallback thrown by the side's code while the projection ran it (a
                // functional value applied, a collection iterated, a message read).
                if (pj.fallback()) {
                    fallback = true;
                }
                po.flush();
                pe.flush();
                m.put("stdout", out.text());
                m.put("stderr", err.text());
                obs = m;
            } catch (VirtualMachineError e) {
                vme = e;
            } catch (Throwable t) {
                internal = t;
            } finally {
                System.setOut(DISCARD);
                System.setErr(DISCARD);
            }
        }

        private Map<String, Object> threw(Projector pj, Throwable t) {
            if (fallbacks.test(t)) {
                fallback = true;
            }
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("threw", pj.throwable(t));
            return m;
        }

        private Map<String, Object> observe(Projector pj) {
            Map<String, Object> comps = new LinkedHashMap<>();
            Map<String, Object> outcome;
            Class<?> c = null;
            Executable member = null;
            Domain.Built b = null;
            try {
                c = Class.forName(cls, false, loader);
                member = kind.equals("class-init") ? null : find(c, name, descriptor);
                if (!kind.equals("class-init") && member == null) {
                    throw new NoSuchMethodError(cls + "." + name + descriptor);
                }
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable t) {
                comps.put("outcome", threw(pj, t));
                return comps;
            }
            b = Domain.build(vals, loader);
            if (b.failedAt >= 0) {
                outcome = new LinkedHashMap<>();
                Map<String, Object> f = new LinkedHashMap<>();
                f.put("position", (long) b.failedAt);
                f.put("threw", pj.throwable(b.failure));
                if (fallbacks.test(b.failure)) {
                    fallback = true;
                }
                outcome.put("build-failed", f);
                comps.put("outcome", outcome);
            } else {
                try {
                    Object ret;
                    if (kind.equals("class-init")) {
                        Class.forName(cls, true, loader);
                        ret = null;
                    } else if (member instanceof Constructor) {
                        Constructor<?> k = (Constructor<?>) member;
                        k.setAccessible(true);
                        ret = k.newInstance(b.values);
                    } else {
                        Method m = (Method) member;
                        m.setAccessible(true);
                        Object recv = plan.hasReceiver ? b.values[0] : null;
                        Object[] args = plan.hasReceiver ? Arrays.copyOfRange(b.values, 1, b.values.length) : b.values;
                        ret = m.invoke(recv, args);
                    }
                    outcome = new LinkedHashMap<>();
                    outcome.put("returned", pj.project(ret));
                } catch (InvocationTargetException e) {
                    Throwable x = e.getCause();
                    if (x instanceof VirtualMachineError) {
                        throw (VirtualMachineError) x;
                    }
                    outcome = threw(pj, x);
                } catch (VirtualMachineError e) {
                    throw e;
                } catch (Throwable x) {
                    outcome = threw(pj, x);
                }
                comps.put("outcome", outcome);
                int shift = plan.hasReceiver ? 1 : 0;
                if (plan.hasReceiver) {
                    comps.put("receiver", pj.project(b.values[0]));
                }
                for (int idx : plan.observedArgs) {
                    comps.put("argument " + (idx - shift), pj.project(b.values[idx]));
                }
            }
            List<Class<?>> owners = new ArrayList<>();
            owners.add(c);
            if (!kind.equals("class-init")) {
                nested(c, owners, 0);
            }
            owners.sort(Comparator.comparing(Class::getName));
            for (Class<?> k : owners) {
                statics(k, pj, comps);
            }
            return comps;
        }

        private static void nested(Class<?> c, List<Class<?>> out, int depth) {
            if (depth > 8) {
                return;
            }
            Class<?>[] inner;
            try {
                inner = c.getDeclaredClasses();
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable t) {
                return;
            }
            for (Class<?> k : inner) {
                out.add(k);
                nested(k, out, depth + 1);
            }
        }

        private void statics(Class<?> k, Projector pj, Map<String, Object> comps) {
            String owner = Projector.designation(k);
            Field[] fs;
            try {
                fs = k.getDeclaredFields();
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable t) {
                comps.put("static " + owner, threw(pj, t));
                return;
            }
            Arrays.sort(fs, Comparator.comparing(Field::getName));
            for (Field f : fs) {
                if (!Modifier.isStatic(f.getModifiers()) || f.isSynthetic()) {
                    continue;
                }
                String key = "static " + owner + "." + f.getName();
                try {
                    f.setAccessible(true);
                    comps.put(key, pj.project(f.get(null)));
                } catch (VirtualMachineError e) {
                    throw e;
                } catch (Throwable t) {
                    comps.put(key, threw(pj, t));
                }
            }
        }
    }
}
