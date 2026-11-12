package javacheck;

import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.stream.Stream;
import java.util.zip.ZipFile;

/**
 * The {@code exec} command: the execution-equivalence harness of docs/DECOMPILE.md section
 * 13.3. This process drives a child JVM ({@link Child}) with the stated flags, restarts it after
 * a timeout or a VirtualMachineError, re-runs recompiled-side failures with ten times the
 * deadline and four times the memory, classifies every call and lists every difference. Its cost
 * is bounded: a subject has at most {@code tuple_budget} tuples, its recompiled-side failures are
 * re-run only until one persists and end the subject at {@link #R_FAILURE_LIMIT}, and an optional
 * {@code budget_ms} ends the whole run, leaving the rest marked.
 */
final class Exec {
    private Exec() {}

    /** The flags of the child JVM, as section 13.3 states them. */
    static final List<String> CHILD_FLAGS = List.of("-XX:+UnlockExperimentalVMOptions", "-XX:hashCode=2",
            "-XX:-ShowCodeDetailsInExceptionMessages", "-Xmx512m", "-Xss4m");
    /** The flags of the child that re-runs a recompiled-side failure: four times the memory. */
    static final List<String> RERUN_FLAGS = List.of("-XX:+UnlockExperimentalVMOptions", "-XX:hashCode=2",
            "-XX:-ShowCodeDetailsInExceptionMessages", "-Xmx2048m", "-Xss4m");
    static final String[] SIDES = {"O1", "O2", "R"};

    /**
     * The options {@code jvm_options} may give the child (docs/TESTING.md "Plugin phase oracles"):
     * system properties, {@code -D<property>[=<value>]}, each one argument, appended after the
     * fixed flags; the deobfuscation oracles pass the encoding and the locale this way. No VM
     * option ({@code -X}, {@code -XX:}): those can end the VM before it runs the child
     * ({@code -Xinternalversion}, {@code -XX:VMOptionsFile=}), put classes ahead of every loader
     * ({@code -Xbootclasspath/a:}) or override a fixed flag, since the last setting wins
     * ({@code -XX:hashCode=0}). Nor a property of the platform's own namespaces ({@code java.},
     * {@code jdk.}, {@code sun.} but {@code sun.jnu.encoding}), which the launcher and the VM read
     * at startup to choose the class path, the system class loader, the modules or the security
     * manager, and several of which end the VM.
     */
    static List<String> jvmOptions(Map<String, Object> in) {
        List<String> out = Json.strings(in, "jvm_options");
        for (String o : out) {
            String why = jvmOptionRefusal(o);
            if (why != null) {
                throw new Json.ShapeException("jvm_options: " + Json.write(o) + " " + why);
            }
        }
        return out;
    }

    /** Why {@code o} is not a {@code jvm_options} entry, or null when it is one. */
    static String jvmOptionRefusal(String o) {
        if (!o.startsWith("-D")) {
            return "is not a -D<property>[=<value>] option (no VM options)";
        }
        int eq = o.indexOf('=');
        String name = o.substring(2, eq < 0 ? o.length() : eq);
        if (name.isEmpty()) {
            return "names no property";
        }
        for (int i = 0; i < name.length(); i++) {
            char c = name.charAt(i);
            if (!(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '.' || c == '_'
                    || c == '-')) {
                return "names a property outside [A-Za-z0-9._-]";
            }
        }
        if (o.indexOf('\0') >= 0) {
            return "holds a NUL";
        }
        boolean platform = name.startsWith("java.") || name.startsWith("jdk.")
                || (name.startsWith("sun.") && !name.equals("sun.jnu.encoding"));
        if (platform) {
            return "sets a property of the platform's own (java., jdk., sun.), which the launcher and the VM"
                    + " read at startup";
        }
        return null;
    }

    /** {@code fixed} followed by {@code options}: the flags a child runs with. */
    static List<String> flags(List<String> fixed, List<String> options) {
        List<String> out = new ArrayList<>(fixed);
        out.addAll(options);
        return out;
    }

    // ---------------------------------------------------------------------------------------
    // Input

    /** One set of the input. */
    static final class SetSpec {
        String name;
        List<String> original;
        List<String> recompiled;
        List<String> drivers;
        /** The run's stubs, then the set's own: appended to every loader of the child. */
        List<String> stubs;
        Set<String> removedUnits;
        Set<String> tainted = new TreeSet<>();
        /**
         * Subjects whose results depend on a source the caller knows to vary (the deobfuscation
         * sets' clock stub, docs/DEOBF.md section 13.1): every component of theirs counts as
         * nondeterministic, whatever the two original runs happened to give.
         */
        Set<String> nondeterministic = new TreeSet<>();
        Map<String, Map<String, Object>> methods = new HashMap<>();
    }

    static String key(String cls, String name, String descriptor) {
        return cls + "." + name + descriptor;
    }

    /**
     * Recompiled-side failures (a timeout, a VirtualMachineError or a silent death of R where
     * the original completed) after which a subject's remaining tuples are abandoned: each costs
     * the deadline and a child start, so a recompiled method that never returns would otherwise
     * cost that for every tuple.
     */
    static final int R_FAILURE_LIMIT = 4;

    static final class Config {
        String variant;
        long deadlineMs;
        int maxTuples;
        int tupleBudget;
        int differenceLimit;
        long budgetMs;
        String java;
        /** Options of the child JVM after the fixed flags (and of the child that re-runs). */
        List<String> jvmOptions;
        List<SetSpec> sets = new ArrayList<>();

        static Config of(Map<String, Object> in) {
            Config c = new Config();
            c.variant = Json.optString(in, "variant", "");
            c.deadlineMs = Json.optInteger(in, "deadline_ms", 2000);
            long maxTuples = Json.optInteger(in, "max_tuples", 512);
            long tupleBudget = Json.optInteger(in, "tuple_budget",
                    Math.min(Integer.MAX_VALUE, 4 * Math.max(0, Math.min(maxTuples, Integer.MAX_VALUE))));
            c.differenceLimit = (int) Json.optInteger(in, "difference_limit", 32);
            c.budgetMs = Json.optInteger(in, "budget_ms", 0);
            c.java = Json.optString(in, "java", Paths.get(System.getProperty("java.home"), "bin", "java").toString());
            c.jvmOptions = jvmOptions(in);
            List<String> runStubs = Json.strings(in, "stubs");
            if (c.deadlineMs <= 0 || maxTuples <= 0 || maxTuples > Integer.MAX_VALUE || c.differenceLimit < 0
                    || c.budgetMs < 0) {
                throw new Json.ShapeException("deadline_ms and max_tuples must be positive (max_tuples below 2^31), "
                        + "difference_limit and budget_ms >= 0");
            }
            if (tupleBudget < maxTuples || tupleBudget > Integer.MAX_VALUE) {
                throw new Json.ShapeException("tuple_budget must be at least max_tuples and below 2^31");
            }
            c.maxTuples = (int) maxTuples;
            c.tupleBudget = (int) tupleBudget;
            for (Object o : Json.array(Json.required(in, "sets", "an exec input"), "sets")) {
                Map<String, Object> s = Json.object(o, "a set");
                SetSpec spec = new SetSpec();
                spec.name = Json.string(Json.required(s, "name", "a set"), "name");
                spec.original = Json.strings(s, "original");
                spec.recompiled = Json.strings(s, "recompiled");
                spec.drivers = Json.strings(s, "drivers");
                spec.stubs = new ArrayList<>(runStubs);
                spec.stubs.addAll(Json.strings(s, "stubs"));
                spec.removedUnits = new TreeSet<>(Json.strings(s, "removed_units"));
                if (spec.original.isEmpty()) {
                    throw new Json.ShapeException("set " + spec.name + " has no original classes");
                }
                Object tainted = s.get("fallback_tainted");
                if (tainted != null) {
                    for (Object t : Json.array(tainted, "fallback_tainted")) {
                        Map<String, Object> m = Json.object(t, "a fallback_tainted entry");
                        spec.tainted.add(key(Json.string(Json.required(m, "class", "a tainted entry"), "class"),
                                Json.string(Json.required(m, "name", "a tainted entry"), "name"),
                                Json.string(Json.required(m, "descriptor", "a tainted entry"), "descriptor")));
                    }
                }
                Object nondet = s.get("nondeterministic");
                if (nondet != null) {
                    for (Object t : Json.array(nondet, "nondeterministic")) {
                        Map<String, Object> m = Json.object(t, "a nondeterministic entry");
                        spec.nondeterministic.add(key(
                                Json.string(Json.required(m, "class", "a nondeterministic entry"), "class"),
                                Json.string(Json.required(m, "name", "a nondeterministic entry"), "name"),
                                Json.string(Json.required(m, "descriptor", "a nondeterministic entry"), "descriptor")));
                    }
                }
                Object methods = s.get("methods");
                if (methods != null) {
                    for (Object t : Json.array(methods, "methods")) {
                        Map<String, Object> m = Json.object(t, "a methods entry");
                        Domain.Consts.of(m);
                        spec.methods.put(key(Json.string(Json.required(m, "class", "a methods entry"), "class"),
                                Json.string(Json.required(m, "name", "a methods entry"), "name"),
                                Json.string(Json.required(m, "descriptor", "a methods entry"), "descriptor")), m);
                    }
                }
                c.sets.add(spec);
            }
            return c;
        }
    }

    // ---------------------------------------------------------------------------------------
    // The child process

    /** The child exited, or sent nothing before the watchdog fired. */
    static final class ChildGone extends Exception {
        private static final long serialVersionUID = 1L;
        final boolean timedOut;

        ChildGone(boolean timedOut, String message) {
            super(message);
            this.timedOut = timedOut;
        }
    }

    static final class ChildProc {
        private static final Object EOF = new Object();
        private final Process process;
        private final BufferedWriter stdin;
        private final BlockingQueue<Object> lines = new LinkedBlockingQueue<>();

        ChildProc(String java, List<String> flags) throws IOException, ChildGone {
            List<String> cmd = new ArrayList<>();
            cmd.add(java);
            cmd.addAll(flags);
            cmd.add("-cp");
            cmd.add(System.getProperty("java.class.path"));
            cmd.add("javacheck.Child");
            ProcessBuilder pb = new ProcessBuilder(cmd);
            pb.redirectError(ProcessBuilder.Redirect.INHERIT);
            process = pb.start();
            stdin = new BufferedWriter(new OutputStreamWriter(process.getOutputStream(), StandardCharsets.UTF_8));
            InputStream out = process.getInputStream();
            Thread reader = new Thread(() -> {
                try (BufferedReader r = new BufferedReader(new InputStreamReader(out, StandardCharsets.UTF_8))) {
                    String line;
                    while ((line = r.readLine()) != null) {
                        if (line.startsWith(Child.MARK)) {
                            lines.add(line.substring(Child.MARK.length()));
                        }
                    }
                } catch (IOException e) {
                    // The child is gone; EOF below says so.
                } finally {
                    lines.add(EOF);
                }
            }, "javacheck-child-reader");
            reader.setDaemon(true);
            reader.start();
            Map<String, Object> ready = next(120_000);
            if (!Boolean.TRUE.equals(ready.get("ready"))) {
                kill();
                throw new ChildGone(false, "the child did not start: " + Json.write(ready));
            }
        }

        void send(Map<String, Object> request) throws ChildGone {
            try {
                stdin.write(Json.write(request));
                stdin.write('\n');
                stdin.flush();
            } catch (IOException e) {
                throw new ChildGone(false, "cannot write to the child: " + e.getMessage());
            }
        }

        Map<String, Object> next(long timeoutMs) throws ChildGone {
            Object o;
            try {
                o = lines.poll(timeoutMs, TimeUnit.MILLISECONDS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new ChildGone(false, "interrupted");
            }
            if (o == null) {
                throw new ChildGone(true, "no answer from the child in " + timeoutMs + " ms");
            }
            if (o == EOF) {
                throw new ChildGone(false, "the child exited" + exitStatus());
            }
            try {
                return Json.object(Json.parse((String) o), "a child line");
            } catch (Json.ParseException e) {
                throw new ChildGone(false, "unreadable line from the child: " + e.getMessage());
            }
        }

        private String exitStatus() {
            try {
                if (process.waitFor(5, TimeUnit.SECONDS)) {
                    return " with status " + process.exitValue();
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
            return "";
        }

        void kill() {
            process.destroyForcibly();
            try {
                process.waitFor(30, TimeUnit.SECONDS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }
    }

    // ---------------------------------------------------------------------------------------
    // Per-call results

    /** What one side of one tuple produced. */
    static final class SideResult {
        Map<String, Object> obs;
        boolean timeout;
        String vmError;
        boolean fallback;

        boolean failed() {
            return timeout || vmError != null;
        }

        Object describe() {
            if (timeout) {
                return "timeout";
            }
            if (vmError != null) {
                return "vm-error:" + vmError;
            }
            return obs;
        }
    }

    /** The three sides of one tuple. */
    static final class TupleResult {
        final SideResult[] sides = new SideResult[3];
        List<Object> args = List.of();

        boolean complete() {
            return sides[0] != null && sides[1] != null && sides[2] != null;
        }
    }

    /** Counts of calls, the unit of section 13.3's per-set table. */
    static final class Counts {
        long calls;
        long executed;
        long nondeterministic;
        long originalDiverges;
        long fallbackReached;
        long fallbackTainted;
        long unitExcluded;
        long abandoned;
        long differences;

        void add(Counts o) {
            calls += o.calls;
            executed += o.executed;
            nondeterministic += o.nondeterministic;
            originalDiverges += o.originalDiverges;
            fallbackReached += o.fallbackReached;
            fallbackTainted += o.fallbackTainted;
            unitExcluded += o.unitExcluded;
            abandoned += o.abandoned;
            differences += o.differences;
        }

        void put(Map<String, Object> m) {
            m.put("calls", calls);
            m.put("executed", executed);
            m.put("nondeterministic", nondeterministic);
            m.put("original_diverges", originalDiverges);
            m.put("fallback_reached", fallbackReached);
            m.put("fallback_tainted", fallbackTainted);
            m.put("unit_excluded", unitExcluded);
            m.put("abandoned", abandoned);
            m.put("differences", differences);
        }
    }

    /** One subject: identity, status and counts. */
    static final class Subject {
        final String cls;
        final String name;
        final String descriptor;
        final String kind;
        final boolean driver;
        String status = "run";
        String reason;
        boolean callable;
        List<Object> sizes = List.of();
        long cap;
        long tuples;
        final Counts counts = new Counts();
        long recorded;
        /** The time budget cut this subject: unrun, or some of its tuples abandoned. */
        boolean cutByBudget;
        /** For class initialisation: whether the DEX has a {@code <clinit>} (a methods entry). */
        Boolean clinit;
        /** Declared nondeterministic by the input: never compared. */
        boolean declaredNondeterministic;

        Subject(Map<String, Object> m) {
            cls = (String) m.get("class");
            name = (String) m.get("name");
            descriptor = (String) m.get("descriptor");
            kind = (String) m.get("kind");
            driver = Boolean.TRUE.equals(m.get("driver"));
        }

        String key() {
            return Exec.key(cls, name, descriptor);
        }

        Map<String, Object> identity() {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("class", cls);
            m.put("name", name);
            m.put("descriptor", descriptor);
            m.put("kind", kind);
            return m;
        }
    }

    // ---------------------------------------------------------------------------------------
    // The run

    static Map<String, Object> run(Map<String, Object> in) throws Exception {
        Config cfg = Config.of(in);
        long start = System.nanoTime();
        Path work = Files.createTempDirectory("javacheck-exec-");
        Runner runner = new Runner(cfg, work, start);
        try {
            List<Object> sets = new ArrayList<>();
            Counts total = new Counts();
            long[] subjects = new long[TOTAL_SUBJECT_COUNTS];
            for (int i = 0; i < cfg.sets.size(); i++) {
                sets.add(runner.runSet(cfg.sets.get(i), i, total, subjects));
            }
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("java", Main.version());
            out.put("variant", cfg.variant);
            out.put("child_flags", new ArrayList<Object>(flags(CHILD_FLAGS, cfg.jvmOptions)));
            out.put("jvm_options", new ArrayList<Object>(cfg.jvmOptions));
            out.put("deadline_ms", cfg.deadlineMs);
            out.put("max_tuples", (long) cfg.maxTuples);
            out.put("tuple_budget", (long) cfg.tupleBudget);
            out.put("budget_ms", cfg.budgetMs);
            out.put("budget_exhausted", runner.budgetExhausted);
            Map<String, Object> totals = new LinkedHashMap<>();
            totals.put("subjects", subjects[0]);
            totals.put("callable", subjects[1]);
            totals.put("subjects_executed", subjects[2]);
            totals.put("subjects_missing", subjects[3]);
            totals.put("subjects_unrun", subjects[4]);
            totals.put("coverage_callable", subjects[5]);
            totals.put("coverage_executed", subjects[6]);
            total.put(totals);
            out.put("totals", totals);
            Map<String, Object> child = new LinkedHashMap<>();
            child.put("starts", runner.starts);
            child.put("restarts", runner.restarts);
            child.put("reruns", runner.reruns);
            out.put("child", child);
            out.put("sets", sets);
            out.put("elapsed_ms", (System.nanoTime() - start) / 1_000_000);
            return out;
        } finally {
            runner.close();
            deleteTree(work);
        }
    }

    static void deleteTree(Path p) {
        if (!Files.exists(p)) {
            return;
        }
        try (Stream<Path> s = Files.walk(p)) {
            s.sorted(Comparator.reverseOrder()).forEach(f -> {
                try {
                    Files.deleteIfExists(f);
                } catch (IOException e) {
                    // Leave it: a temporary file that outlives the run is harmless.
                }
            });
        } catch (IOException e) {
            // As above.
        }
    }

    /** Subject counts kept over all sets: subjects, callable, executed, missing, unrun, coverage. */
    static final int TOTAL_SUBJECT_COUNTS = 7;

    static final class Runner {
        final Config cfg;
        final Path work;
        final long start;
        ChildProc child;
        Map<String, Object> setConfig;
        final Set<String> failedProbes = new TreeSet<>();
        long starts;
        long restarts;
        long reruns;
        /** The time budget of the run ran out: every later subject is left unrun. */
        boolean budgetExhausted;

        Runner(Config cfg, Path work, long start) {
            this.cfg = cfg;
            this.work = work;
            this.start = start;
        }

        /** Whether the run's time budget (budget_ms, none when 0) has run out. */
        boolean outOfTime() {
            if (!budgetExhausted && cfg.budgetMs > 0 && (System.nanoTime() - start) / 1_000_000 >= cfg.budgetMs) {
                budgetExhausted = true;
            }
            return budgetExhausted;
        }

        /** Counts the subject's tuples from {@code from} on as abandoned, saying why. */
        private static void abandon(Subject sub, long from, String why) {
            long n = sub.tuples - from;
            if (n > 0) {
                sub.counts.abandoned += n;
                sub.reason = "abandoned " + n + " of " + sub.tuples + " tuples: " + why;
            }
        }

        void close() {
            if (child != null) {
                child.kill();
                child = null;
            }
        }

        private long lineTimeout(long deadline) {
            return deadline * 2 + 30_000;
        }

        private Map<String, Object> configMessage() {
            Map<String, Object> m = new LinkedHashMap<>(setConfig);
            m.put("failed_probes", new ArrayList<Object>(failedProbes));
            return m;
        }

        /** A configured child: the running one, or a new one with the current set's configuration. */
        ChildProc child() throws IOException, ChildGone {
            if (child != null) {
                return child;
            }
            starts++;
            ChildProc c = new ChildProc(cfg.java, flags(CHILD_FLAGS, cfg.jvmOptions));
            c.send(configMessage());
            awaitOk(c, lineTimeout(cfg.deadlineMs));
            child = c;
            return c;
        }

        private static void awaitOk(ChildProc c, long timeout) throws ChildGone {
            Map<String, Object> m = c.next(timeout);
            if (!Boolean.TRUE.equals(m.get("ok"))) {
                c.kill();
                throw new ChildGone(false, "the child refused the set: " + Json.write(m));
            }
        }

        /**
         * Gives the running child, if any, the current set's configuration: one child serves
         * every set of the variant, and its set request resets everything but the JVM.
         */
        private void reconfigure() {
            if (child == null) {
                return;
            }
            try {
                child.send(configMessage());
                awaitOk(child, lineTimeout(cfg.deadlineMs));
            } catch (ChildGone g) {
                close();
            }
        }

        void restart() {
            if (child != null) {
                child.kill();
                child = null;
            }
            restarts++;
        }

        private void noteProbe(Map<String, Object> m) {
            Object key = m.get("probe");
            if (key instanceof String && (Boolean.TRUE.equals(m.get("timeout")) || m.get("vm_error") != null)) {
                failedProbes.add((String) key);
            }
        }

        Map<String, Object> runSet(SetSpec s, int index, Counts total, long[] subjectTotals) throws IOException {
            long start = System.nanoTime();
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("name", s.name);
            failedProbes.clear();
            List<Object> r0 = new ArrayList<>(s.recompiled);
            r0.addAll(s.drivers);
            setConfig = new LinkedHashMap<>();
            setConfig.put("op", "set");
            setConfig.put("original", new ArrayList<Object>(s.original));
            setConfig.put("drivers", new ArrayList<Object>(s.drivers));
            setConfig.put("r", r0);
            setConfig.put("stubs", new ArrayList<Object>(s.stubs));
            setConfig.put("deadline_ms", cfg.deadlineMs);
            reconfigure();
            Map<String, Object> en;
            try {
                ChildProc c = child();
                c.send(Map.of("op", "enumerate"));
                en = c.next(lineTimeout(cfg.deadlineMs) * 4);
            } catch (ChildGone g) {
                close();
                out.put("error", "cannot enumerate the original classes: " + g.getMessage());
                return out;
            }
            if (en.get("error") != null) {
                close();
                out.put("error", "cannot enumerate the original classes: " + en.get("error"));
                return out;
            }
            List<Object> classes = Json.array(en.get("classes"), "classes");
            Map<String, String> outermost = new HashMap<>();
            Set<String> originalNames = new TreeSet<>();
            Set<String> tops = new TreeSet<>();
            for (Object o : classes) {
                Map<String, Object> c = Json.object(o, "a class");
                String name = (String) c.get("name");
                outermost.put(name, (String) c.get("outermost"));
                originalNames.add(name);
                tops.add((String) c.get("outermost"));
            }
            // R holds the original class files of removed units, ahead of the recompiled ones.
            Path overlay = work.resolve("overlay-" + index);
            boolean anyRemoved = false;
            for (Object o : classes) {
                Map<String, Object> c = Json.object(o, "a class");
                if (!s.removedUnits.contains((String) c.get("outermost")) || Boolean.TRUE.equals(c.get("driver"))) {
                    continue;
                }
                anyRemoved = true;
                int origin = (int) Json.integer(c.get("origin"), "origin");
                copyClass(Paths.get(s.original.get(origin)), (String) c.get("entry"), overlay);
            }
            List<Object> r = new ArrayList<>();
            if (anyRemoved) {
                r.add(overlay.toString());
            }
            r.addAll(r0);
            setConfig.put("r", r);
            reconfigure();
            List<Object> unknownRemoved = new ArrayList<>();
            for (String u : s.removedUnits) {
                if (!tops.contains(u)) {
                    unknownRemoved.add(u);
                }
            }
            TreeSet<String> rOnly = new TreeSet<>();
            for (String p : s.recompiled) {
                for (String name : Child.classFiles(Paths.get(p)).keySet()) {
                    if (!originalNames.contains(name)) {
                        rOnly.add(name);
                    }
                }
            }

            List<Object> differences = new ArrayList<>();
            List<Object> summaries = new ArrayList<>();
            Counts counts = new Counts();
            long[] subj = new long[11];
            boolean cut = false;
            Map<String, long[]> byKind = new TreeMap<>();
            for (Object o : Json.array(en.get("subjects"), "subjects")) {
                Subject sub = new Subject(Json.object(o, "a subject"));
                boolean excluded = s.removedUnits.contains(outermost.getOrDefault(sub.cls, sub.cls)) && !sub.driver;
                if (outOfTime()) {
                    sub.status = "unrun";
                    sub.reason = "the exec time budget (budget_ms " + cfg.budgetMs + ") ran out";
                    sub.cutByBudget = true;
                } else {
                    runSubject(s, sub, excluded, differences);
                }
                cut |= sub.cutByBudget;
                counts.add(sub.counts);
                // Section 13.3's coverage: methods and constructors, and class initialisation
                // of the classes whose DEX has a <clinit> (a methods entry for it, section
                // 13.1's denominator); drivers are not part of the program.
                boolean clinit = s.methods.containsKey(key(sub.cls, "<clinit>", "()V"));
                if (sub.kind.equals("class-init")) {
                    sub.clinit = clinit;
                }
                if (!sub.driver && (!sub.kind.equals("class-init") || clinit)) {
                    if (sub.callable) {
                        subj[9]++;
                    }
                    if (sub.counts.executed > 0) {
                        subj[10]++;
                    }
                }
                long[] k = byKind.computeIfAbsent(sub.kind, x -> new long[3]);
                k[0]++;
                subj[0]++;
                if (sub.callable) {
                    subj[1]++;
                    k[1]++;
                }
                if (sub.counts.executed > 0) {
                    subj[2]++;
                    k[2]++;
                }
                switch (sub.status) {
                    case "not-callable":
                        subj[3]++;
                        break;
                    case "unit-excluded":
                        subj[4]++;
                        break;
                    case "missing":
                        subj[5]++;
                        break;
                    case "error":
                        subj[6]++;
                        break;
                    case "unrun":
                        subj[8]++;
                        break;
                    default:
                        break;
                }
                if (s.tainted.contains(sub.key())) {
                    subj[7]++;
                }
                summaries.add(summary(sub));
            }
            total.add(counts);
            subjectTotals[0] += subj[0];
            subjectTotals[1] += subj[1];
            subjectTotals[2] += subj[2];
            subjectTotals[3] += subj[5];
            subjectTotals[4] += subj[8];
            subjectTotals[5] += subj[9];
            subjectTotals[6] += subj[10];

            Map<String, Object> c = new LinkedHashMap<>();
            c.put("subjects", subj[0]);
            c.put("callable", subj[1]);
            c.put("subjects_executed", subj[2]);
            c.put("subjects_not_callable", subj[3]);
            c.put("subjects_unit_excluded", subj[4]);
            c.put("subjects_missing", subj[5]);
            c.put("subjects_error", subj[6]);
            c.put("subjects_tainted", subj[7]);
            c.put("subjects_unrun", subj[8]);
            c.put("coverage_callable", subj[9]);
            c.put("coverage_executed", subj[10]);
            counts.put(c);
            out.put("counts", c);
            out.put("budget_exhausted", cut);
            Map<String, Object> kinds = new LinkedHashMap<>();
            for (Map.Entry<String, long[]> e : byKind.entrySet()) {
                Map<String, Object> k = new LinkedHashMap<>();
                k.put("subjects", e.getValue()[0]);
                k.put("callable", e.getValue()[1]);
                k.put("subjects_executed", e.getValue()[2]);
                kinds.put(e.getKey(), k);
            }
            out.put("by_kind", kinds);
            out.put("differences", differences);
            out.put("r_only_classes", new ArrayList<Object>(rOnly));
            out.put("removed_units_unknown", unknownRemoved);
            out.put("class_errors", en.get("errors"));
            out.put("failed_probes", new ArrayList<Object>(failedProbes));
            out.put("subjects", summaries);
            out.put("elapsed_ms", (System.nanoTime() - start) / 1_000_000);
            return out;
        }

        private static Map<String, Object> summary(Subject sub) {
            Map<String, Object> m = sub.identity();
            m.put("status", sub.status);
            if (sub.reason != null) {
                m.put("reason", sub.reason);
            }
            if (sub.clinit != null) {
                m.put("clinit", sub.clinit);
            }
            m.put("domain_sizes", sub.sizes);
            if (sub.cap > 0) {
                m.put("domain_cap", sub.cap);
            }
            m.put("tuples", sub.tuples);
            sub.counts.put(m);
            return m;
        }

        private static void copyClass(Path origin, String entry, Path overlay) throws IOException {
            Path target = overlay.resolve(entry);
            Files.createDirectories(target.getParent());
            if (Files.isDirectory(origin)) {
                Files.copy(origin.resolve(entry), target);
            } else {
                try (ZipFile z = new ZipFile(origin.toFile()); InputStream in = z.getInputStream(z.getEntry(entry))) {
                    Files.copy(in, target);
                }
            }
        }

        private Map<String, Object> request(Subject sub, Map<String, Object> consts, int from, int to, String mode,
                long deadline) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("op", "subject");
            m.putAll(sub.identity());
            m.put("from", (long) from);
            m.put("to", (long) to);
            m.put("mode", mode);
            m.put("deadline_ms", deadline);
            m.put("max_tuples", (long) cfg.maxTuples);
            m.put("tuple_budget", (long) cfg.tupleBudget);
            m.put("consts", consts);
            return m;
        }

        /** Where a request stood: the last side reported, so that a silent death can be placed. */
        private static final class Cursor {
            int t;
            int side = -1;

            Cursor(int from) {
                t = from;
            }

            void saw(int tt, int s) {
                t = tt;
                side = s;
            }

            /** The (tuple, side) that was running when the child stopped answering. */
            int[] next() {
                return side < 0 ? new int[] {t, 0} : side == 2 ? new int[] {t + 1, 0} : new int[] {t, side + 1};
            }
        }

        private void runSubject(SetSpec s, Subject sub, boolean excluded, List<Object> differences) {
            Map<String, Object> consts = s.methods.get(sub.key());
            boolean tainted = s.tainted.contains(sub.key());
            sub.declaredNondeterministic = s.nondeterministic.contains(sub.key());
            Map<Integer, TupleResult> pending = new HashMap<>();
            int from = 0;
            int segStart = 0;
            boolean haveDomain = false;
            int domainCrashes = 0;
            String lastProbe = null;
            // Recompiled-side failures so far, and whether one persisted through its re-run:
            // after that, later ones are not re-run (the subject already has a difference).
            int rFailures = 0;
            boolean persisted = false;
            while (true) {
                Cursor cur = new Cursor(from);
                int[] failure = null;
                boolean timedOut = false;
                try {
                    ChildProc c = child();
                    c.send(request(sub, consts, from, -1, excluded ? "domain" : "run", cfg.deadlineMs));
                    while (true) {
                        Map<String, Object> m = c.next(lineTimeout(cfg.deadlineMs));
                        if (m.containsKey("probe_begin")) {
                            lastProbe = (String) m.get("probe_begin");
                            continue;
                        }
                        if (m.containsKey("probe")) {
                            lastProbe = null;
                            noteProbe(m);
                            continue;
                        }
                        if (m.containsKey("error")) {
                            sub.status = "error";
                            sub.reason = "child error: " + m.get("error");
                            continue;
                        }
                        if (m.containsKey("end")) {
                            break;
                        }
                        if (m.containsKey("domain")) {
                            Map<String, Object> d = Json.object(m.get("domain"), "domain");
                            if (!haveDomain) {
                                haveDomain = true;
                                sub.callable = Boolean.TRUE.equals(d.get("callable"));
                                sub.reason = (String) d.get("reason");
                                sub.sizes = Json.array(d.get("sizes"), "sizes");
                                sub.cap = d.get("cap") == null ? 0 : Json.integer(d.get("cap"), "cap");
                                sub.tuples = Json.integer(d.get("count"), "count");
                                if (excluded) {
                                    sub.status = "unit-excluded";
                                    sub.counts.calls = sub.tuples;
                                    sub.counts.unitExcluded = sub.tuples;
                                } else if (!sub.callable) {
                                    sub.status = "not-callable";
                                } else {
                                    sub.counts.calls = sub.tuples;
                                }
                            }
                            if (m.get("missing") != null && !excluded) {
                                sub.status = "missing";
                                sub.reason = (String) m.get("missing");
                                sub.counts.differences++;
                                Map<String, Object> diff = new LinkedHashMap<>();
                                diff.put("subject", sub.identity());
                                diff.put("missing", m.get("missing"));
                                differences.add(diff);
                            }
                            continue;
                        }
                        if (m.containsKey("vm_error") && !m.containsKey("t")) {
                            throw new ChildGone(false, "the child ran out of resources: " + m.get("vm_error"));
                        }
                        int t = (int) Json.integer(m.get("t"), "t");
                        int side = List.of(SIDES).indexOf((String) m.get("side"));
                        cur.saw(t, side);
                        TupleResult tr = pending.computeIfAbsent(t, x -> new TupleResult());
                        if (m.get("args") != null) {
                            tr.args = Json.array(m.get("args"), "args");
                        }
                        SideResult sr = new SideResult();
                        sr.timeout = Boolean.TRUE.equals(m.get("timeout"));
                        sr.vmError = (String) m.get("vm_error");
                        sr.fallback = Boolean.TRUE.equals(m.get("fallback"));
                        if (m.get("obs") != null) {
                            sr.obs = Json.object(m.get("obs"), "obs");
                        }
                        tr.sides[side] = sr;
                        if (sr.failed()) {
                            failure = new int[] {t, side};
                            timedOut = sr.timeout;
                            break;
                        }
                        if (side == 2) {
                            classify(sub, t, tr, tainted, false, false, differences);
                            pending.remove(t);
                            if (t + 1 < sub.tuples && outOfTime()) {
                                // The child is in the middle of the subject: stop it there.
                                close();
                                abandon(sub, t + 1, "the exec time budget (budget_ms " + cfg.budgetMs
                                        + ") ran out");
                                sub.cutByBudget = true;
                                return;
                            }
                        }
                    }
                } catch (ChildGone g) {
                    if (!haveDomain) {
                        // The child died before the domain was known: in a probe, or reflecting.
                        restart();
                        if (lastProbe != null) {
                            failedProbes.add(lastProbe);
                            lastProbe = null;
                        }
                        if (++domainCrashes > 8) {
                            sub.status = "error";
                            sub.reason = "the child died computing the domain: " + g.getMessage();
                            return;
                        }
                        continue;
                    }
                    failure = cur.next();
                    timedOut = g.timedOut;
                } catch (IOException e) {
                    restart();
                    sub.status = "error";
                    sub.reason = "cannot start the child: " + e.getMessage();
                    return;
                }
                if (failure == null) {
                    return;
                }
                restart();
                int t = failure[0];
                int side = failure[1];
                if (t >= sub.tuples) {
                    return;
                }
                TupleResult tr = pending.computeIfAbsent(t, x -> new TupleResult());
                if (tr.sides[side] == null) {
                    SideResult sr = new SideResult();
                    sr.timeout = timedOut;
                    sr.vmError = timedOut ? null : "the child exited";
                    tr.sides[side] = sr;
                }
                if (side < 2) {
                    // The original timed out, exhausted the VM or died: R is not asked about
                    // the tuple. An original that reported build-failed (set code threw while
                    // building the receiver or an argument) did complete, so R's failure on
                    // that tuple takes the branch below: re-run, then compared.
                    sub.counts.originalDiverges++;
                } else {
                    rFailures++;
                    if (tainted) {
                        sub.counts.fallbackTainted++;
                    } else if (persisted) {
                        // An earlier failure of this subject persisted through its re-run: count
                        // this one as it stands rather than pay for another re-run.
                        classify(sub, t, tr, tainted, false, true, differences);
                    } else {
                        TupleResult again = rerun(sub, consts, segStart, t);
                        if (again != null && again.complete()) {
                            again.args = tr.args;
                            persisted = classify(sub, t, again, tainted, true, false, differences);
                        } else {
                            persisted = classify(sub, t, tr, tainted, true, false, differences);
                        }
                    }
                }
                pending.remove(t);
                from = t + 1;
                segStart = from;
                if (from >= sub.tuples) {
                    return;
                }
                if (rFailures >= R_FAILURE_LIMIT) {
                    abandon(sub, from, rFailures + " recompiled-side failures (timeout, VirtualMachineError or "
                            + "death) where the original completed");
                    return;
                }
                if (outOfTime()) {
                    abandon(sub, from, "the exec time budget (budget_ms " + cfg.budgetMs + ") ran out");
                    sub.cutByBudget = true;
                    return;
                }
            }
        }

        /** Runs tuples segStart..t again in a child with four times the memory and ten times the deadline. */
        private TupleResult rerun(Subject sub, Map<String, Object> consts, int segStart, int t) {
            reruns++;
            long deadline = cfg.deadlineMs * 10;
            ChildProc big = null;
            TupleResult tr = new TupleResult();
            try {
                starts++;
                big = new ChildProc(cfg.java, flags(RERUN_FLAGS, cfg.jvmOptions));
                Map<String, Object> conf = configMessage();
                conf.put("deadline_ms", deadline);
                big.send(conf);
                awaitOk(big, lineTimeout(deadline));
                big.send(request(sub, consts, segStart, t, "run", deadline));
                Cursor cur = new Cursor(segStart);
                try {
                    while (true) {
                        Map<String, Object> m = big.next(lineTimeout(deadline));
                        if (m.containsKey("end")) {
                            break;
                        }
                        if (m.containsKey("probe") || m.containsKey("probe_begin") || m.containsKey("domain")) {
                            continue;
                        }
                        if (!m.containsKey("t")) {
                            break;
                        }
                        int tt = (int) Json.integer(m.get("t"), "t");
                        int side = List.of(SIDES).indexOf((String) m.get("side"));
                        cur.saw(tt, side);
                        if (tt != t) {
                            if (Boolean.TRUE.equals(m.get("timeout")) || m.get("vm_error") != null) {
                                return null;
                            }
                            continue;
                        }
                        SideResult sr = new SideResult();
                        sr.timeout = Boolean.TRUE.equals(m.get("timeout"));
                        sr.vmError = (String) m.get("vm_error");
                        sr.fallback = Boolean.TRUE.equals(m.get("fallback"));
                        if (m.get("obs") != null) {
                            sr.obs = Json.object(m.get("obs"), "obs");
                        }
                        tr.sides[side] = sr;
                        if (sr.failed()) {
                            break;
                        }
                    }
                } catch (ChildGone g) {
                    int[] at = cur.next();
                    if (at[0] == t && tr.sides[at[1]] == null) {
                        SideResult sr = new SideResult();
                        sr.timeout = g.timedOut;
                        sr.vmError = g.timedOut ? null : "the child exited";
                        tr.sides[at[1]] = sr;
                    }
                }
                if ((tr.sides[0] != null && tr.sides[0].failed()) || (tr.sides[1] != null && tr.sides[1].failed())) {
                    return fillOriginalFailure(tr);
                }
                return tr.complete() ? tr : null;
            } catch (IOException | ChildGone e) {
                return null;
            } finally {
                if (big != null) {
                    big.kill();
                }
            }
        }

        /** A re-run whose original side failed: the tuple counts as original-diverges. */
        private static TupleResult fillOriginalFailure(TupleResult tr) {
            for (int i = 0; i < 3; i++) {
                if (tr.sides[i] == null) {
                    SideResult sr = new SideResult();
                    sr.timeout = true;
                    tr.sides[i] = sr;
                }
            }
            return tr;
        }

        /**
         * Classifies one tuple whose three sides are known (a missing side counts as a failure).
         * Returns whether it counted a recompiled-side failure as a difference. {@code
         * rerunSkipped} marks such a failure counted without a re-run. Only an original that
         * timed out, exhausted the VM or died diverges; {@code build-failed} is an outcome like
         * any other, on every side: building a receiver or a set-class argument runs the set's
         * constructors and static initialisers, whose behaviour is the recompiled code's to
         * reproduce.
         */
        boolean classify(Subject sub, int t, TupleResult tr, boolean tainted, boolean afterRerun,
                boolean rerunSkipped, List<Object> differences) {
            SideResult o1 = tr.sides[0];
            SideResult o2 = tr.sides[1];
            SideResult r = tr.sides[2];
            if (o1 == null || o2 == null || o1.failed() || o2.failed()) {
                sub.counts.originalDiverges++;
                return false;
            }
            if (r == null || r.failed()) {
                if (tainted) {
                    sub.counts.fallbackTainted++;
                    return false;
                }
                sub.counts.executed++;
                sub.counts.differences++;
                Map<String, Object> comp = new LinkedHashMap<>();
                comp.put("component", "outcome");
                comp.put("original", o1.obs.get("outcome"));
                comp.put("recompiled", r == null ? "no result" : r.describe());
                comp.put("diff", List.of("outcome: " + brief(o1.obs.get("outcome")) + " | "
                        + brief(r == null ? "no result" : r.describe())));
                record(sub, t, tr, List.of(comp), afterRerun, rerunSkipped, differences);
                return true;
            }
            if (r.fallback) {
                sub.counts.fallbackReached++;
                return false;
            }
            if (tainted) {
                sub.counts.fallbackTainted++;
                return false;
            }
            if (sub.declaredNondeterministic) {
                sub.counts.nondeterministic++;
                return false;
            }
            Set<String> keys = new LinkedHashSet<>(o1.obs.keySet());
            keys.addAll(o2.obs.keySet());
            Set<String> nondet = new TreeSet<>();
            Map<String, String> o1Text = new HashMap<>();
            for (String k : keys) {
                String a = text(o1.obs, k);
                if (!a.equals(text(o2.obs, k))) {
                    nondet.add(k);
                }
                o1Text.put(k, a);
            }
            if (!nondet.isEmpty()) {
                sub.counts.nondeterministic++;
            }
            List<Object> comps = new ArrayList<>();
            boolean compared = false;
            for (String k : o1.obs.keySet()) {
                if (nondet.contains(k)) {
                    continue;
                }
                compared = true;
                if (!o1Text.get(k).equals(text(r.obs, k))) {
                    Map<String, Object> comp = new LinkedHashMap<>();
                    comp.put("component", k);
                    comp.put("original", o1.obs.get(k));
                    comp.put("recompiled", r.obs.containsKey(k) ? r.obs.get(k) : "absent");
                    List<Object> lines = new ArrayList<>();
                    diff(k, o1.obs.get(k), r.obs.containsKey(k) ? r.obs.get(k) : "absent", lines);
                    comp.put("diff", lines);
                    comps.add(comp);
                }
            }
            if (!compared) {
                return false;
            }
            sub.counts.executed++;
            if (!comps.isEmpty()) {
                sub.counts.differences++;
                record(sub, t, tr, comps, afterRerun, false, differences);
            }
            return false;
        }

        private void record(Subject sub, int t, TupleResult tr, List<Object> comps, boolean afterRerun,
                boolean rerunSkipped, List<Object> differences) {
            if (cfg.differenceLimit > 0 && sub.recorded >= cfg.differenceLimit) {
                return;
            }
            sub.recorded++;
            Map<String, Object> d = new LinkedHashMap<>();
            d.put("subject", sub.identity());
            d.put("tuple", (long) t);
            d.put("arguments", tr.args);
            if (afterRerun) {
                d.put("rerun", true);
            }
            if (rerunSkipped) {
                d.put("rerun_skipped", true);
            }
            d.put("components", comps);
            differences.add(d);
        }
    }

    private static String text(Map<String, Object> obs, String key) {
        return obs.containsKey(key) ? Json.write(obs.get(key)) : "<absent>";
    }

    /** At most this many lines of diff per component. */
    static final int MAX_DIFF_LINES = 40;

    static String brief(Object v) {
        String s = v instanceof String ? (String) v : Json.write(v);
        return s.length() > 200 ? s.substring(0, 200) + "..." : s;
    }

    /** The leaves where two projections differ, as {@code path: original | recompiled} lines. */
    static void diff(String path, Object a, Object b, List<Object> out) {
        if (out.size() >= MAX_DIFF_LINES) {
            return;
        }
        if (Json.write(a).equals(Json.write(b))) {
            return;
        }
        if (a instanceof Map && b instanceof Map) {
            Map<?, ?> ma = (Map<?, ?>) a;
            Map<?, ?> mb = (Map<?, ?>) b;
            Set<Object> keys = new LinkedHashSet<>(ma.keySet());
            keys.addAll(mb.keySet());
            for (Object k : keys) {
                diff(path + "." + k, ma.containsKey(k) ? ma.get(k) : "<absent>", mb.containsKey(k) ? mb.get(k) : "<absent>",
                        out);
            }
            return;
        }
        if (a instanceof List && b instanceof List) {
            List<?> la = (List<?>) a;
            List<?> lb = (List<?>) b;
            if (la.size() != lb.size()) {
                out.add(path + ".size: " + la.size() + " | " + lb.size());
            }
            for (int i = 0; i < Math.max(la.size(), lb.size()); i++) {
                diff(path + "[" + i + "]", i < la.size() ? la.get(i) : "<absent>", i < lb.size() ? lb.get(i) : "<absent>",
                        out);
            }
            return;
        }
        if (out.size() < MAX_DIFF_LINES) {
            out.add(path + ": " + brief(a) + " | " + brief(b));
        }
    }
}
