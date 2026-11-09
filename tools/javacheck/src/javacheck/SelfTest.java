package javacheck;

import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * {@code javacheck self-test}: checks of the parts that need no child JVM and no compiler: the
 * JSON reader and writer, tuple generation, the domain of primitive types, exec's classification
 * of a tuple, the projection of scalars, message sanitising, the signature reader and the diff. Prints one line per failed
 * check and a summary; returns whether all passed.
 */
final class SelfTest {
    private SelfTest() {}

    private static int checks;
    private static final List<String> FAILURES = new ArrayList<>();

    private static void check(boolean ok, String what) {
        checks++;
        if (!ok) {
            FAILURES.add(what);
        }
    }

    private static void equal(Object actual, Object expected, String what) {
        check(String.valueOf(actual).equals(String.valueOf(expected)), what + ": got " + actual + ", want " + expected);
    }

    static boolean run() {
        json();
        tuples();
        domains();
        classification();
        projection();
        signatures();
        diffs();
        for (String f : FAILURES) {
            System.out.println("FAIL " + f);
        }
        System.out.println("javacheck self-test: " + (checks - FAILURES.size()) + " of " + checks + " checks passed");
        return FAILURES.isEmpty();
    }

    private static void json() {
        try {
            String text = "{\"a\":[1,-2,3.5,true,false,null],\"s\":\"x\\ud800y\\u00e9\\n\\\"\",\"big\":"
                    + "18446744073709551616,\"o\":{}}";
            Object v = Json.parse(text);
            Map<String, Object> m = Json.object(v, "doc");
            equal(Json.write(m.get("a")), "[1,-2,3.5,true,false,null]", "json array");
            String s = (String) m.get("s");
            check(s.length() == 6 && s.charAt(1) == '\ud800' && s.charAt(3) == '\u00e9', "json lone surrogate kept");
            equal(Json.write(s), "\"x\\ud800y\\u00e9\\n\\\"\"", "json escapes non-ASCII units");
            equal(Json.write(m.get("big")), "18446744073709551616", "json big integer");
            equal(Json.write(Json.parse(Json.write(v))), Json.write(v), "json round trip");
            equal(Json.pretty(List.of(1L, 2L)), "[1, 2]\n", "json pretty flat array");
        } catch (Json.ParseException e) {
            check(false, "json parse: " + e.getMessage());
        }
        for (String bad : new String[] {"", "{", "[1,]", "{\"a\" 1}", "01", "\"\\x\"", "nul", "[1] 2",
            "{\"a\":1,\"a\":2}", "\"\u0001\""}) {
            boolean threw = false;
            try {
                Json.parse(bad);
            } catch (Json.ParseException e) {
                threw = true;
            }
            check(threw, "json rejects " + Json.write(bad));
        }
        // Balanced documents, so that only the depth bound can reject them: n nested arrays put
        // the innermost at depth n - 1, and the reader accepts depths up to MAX_DEPTH.
        String atBound = nested(Json.MAX_DEPTH + 1);
        try {
            Json.parse(atBound);
            check(true, "json nesting at the bound");
        } catch (Json.ParseException e) {
            check(false, "json nesting at the bound: " + e.getMessage());
        }
        for (int n : new int[] {Json.MAX_DEPTH + 2, Json.MAX_DEPTH + 50}) {
            String reason = "accepted";
            try {
                Json.parse(nested(n));
            } catch (Json.ParseException e) {
                reason = e.getMessage();
            }
            check(reason.startsWith("nesting deeper than " + Json.MAX_DEPTH),
                    "json bounds nesting of " + n + " arrays: " + reason);
        }
    }

    /** {@code n} nested arrays, opened and closed: {@code [[...]]}. */
    private static String nested(int n) {
        StringBuilder s = new StringBuilder();
        for (int i = 0; i < n; i++) {
            s.append('[');
        }
        for (int i = 0; i < n; i++) {
            s.append(']');
        }
        return s.toString();
    }

    private static void tuples() {
        List<int[]> p = Domain.tuples(new int[] {2, 3}, 512);
        equal(p.size(), 6, "product size");
        equal(p.get(0)[0] + "," + p.get(0)[1] + ";" + p.get(1)[0] + "," + p.get(1)[1], "0,0;0,1", "product order");
        equal(Domain.tuples(new int[] {}, 512).size(), 1, "no parameters: one tuple");
        equal(Domain.tuples(new int[] {3, 0}, 512).size(), 0, "an empty domain: no tuple");
        equal(Domain.tuples(new int[] {600}, 512).size(), 600, "one position over the bound: every value");
        int[][] shapes = {{7, 7, 7, 7}, {10, 9, 8, 7, 6, 5}, {2, 30, 2, 30}, {67, 7}, {13, 13, 13, 13, 13, 13, 13},
            {40, 3, 3, 3, 3, 3, 3, 3, 3}};
        for (int[] s : shapes) {
            List<int[]> t = Domain.tuples(s, 512);
            long product = 1;
            for (int x : s) {
                product *= x;
            }
            check(Domain.coversAllPairs(s, t), "all pairs covered for " + java.util.Arrays.toString(s));
            if (product > 512) {
                check(t.size() < product, "all-pairs is smaller than the product for " + java.util.Arrays.toString(s));
                List<int[]> again = Domain.tuples(s, 512);
                boolean same = again.size() == t.size();
                for (int i = 0; same && i < t.size(); i++) {
                    same = java.util.Arrays.equals(t.get(i), again.get(i));
                }
                check(same, "all-pairs is deterministic for " + java.util.Arrays.toString(s));
            } else {
                equal(t.size(), product, "full product for " + java.util.Arrays.toString(s));
            }
            Domain.Cover c = Domain.cover(s, 512, 2048);
            check(c.cap == 0 && c.tuples.size() == t.size(), "no cap within the budget for " + java.util.Arrays.toString(s));
        }
        // The tuple budget: two or three positions with the domains of a method with 50 or 100
        // integer constants, and one position over the budget.
        int[][] large = {{157, 157}, {307, 307, 307}, {5000}, {157, 2, 157, 3}};
        for (int[] s : large) {
            String shape = java.util.Arrays.toString(s);
            Domain.Cover c = Domain.cover(s, 512, 2048);
            check(c.cap > 0 && c.tuples.size() <= 2048, "the budget caps " + shape + ": cap " + c.cap + ", "
                    + c.tuples.size() + " tuples");
            int[] used = Domain.capped(s, c.cap);
            boolean inRange = true;
            for (int[] x : c.tuples) {
                for (int i = 0; i < x.length; i++) {
                    inRange &= x[i] < used[i];
                }
            }
            check(inRange && Domain.coversAllPairs(used, c.tuples), "the capped cover of " + shape
                    + " covers all pairs of the capped domains");
            Domain.Cover larger = new Domain.Cover(Domain.tuples(Domain.capped(s, c.cap + 1), 512), c.cap + 1);
            check(larger.tuples.size() > 2048, "the cap of " + shape + " is the largest that fits");
            Domain.Cover again = Domain.cover(s, 512, 2048);
            check(again.cap == c.cap && again.tuples.size() == c.tuples.size(), "the cap is deterministic for " + shape);
        }
        equal(Domain.cover(new int[] {157, 157}, 512, 2048).cap, 45, "cap of two 157-value domains");
    }

    private static List<String> shows(List<Domain.Val> d) {
        List<String> out = new ArrayList<>();
        for (Domain.Val v : d) {
            out.add(v.show());
        }
        return out;
    }

    private static void domains() {
        Domain.Consts none = Domain.Consts.NONE;
        Domain.Ctx ctx = new Domain.Ctx(SelfTest.class.getClassLoader(), v -> false);
        equal(shows(Domain.forType(int.class, null, none, ctx)),
                "[int:0, int:1, int:-1, int:7, int:42, int:-2147483648, int:2147483647]", "int domain");
        Domain.Consts k = new Domain.Consts(new long[] {100, 200, 1000, Long.MAX_VALUE}, new char[] {'q'},
                new String[] {"hello", ""}, null);
        equal(shows(Domain.forType(byte.class, null, k, ctx)),
                "[byte:0, byte:1, byte:-1, byte:7, byte:42, byte:-128, byte:127, byte:100, byte:99, byte:101]",
                "byte domain keeps the constants that fit");
        equal(shows(Domain.forType(long.class, null, k, ctx)).size(), 7 + 3 * 3 + 1, "long neighbours stay in range");
        equal(shows(Domain.forType(char.class, null, k, ctx)),
                "[char:U+0000, char:U+0061, char:U+0078, char:U+0020, char:U+000A, char:U+00E9, char:U+FFFF, char:U+0071]",
                "char domain");
        equal(shows(Domain.forType(String.class, null, k, ctx)),
                "[null, String:, String:abc, String:42, String:-7, String: 5 , String:hello]", "string domain");
        equal(shows(Domain.forType(boolean[].class, null, none, ctx)),
                "[null, boolean[]{}, boolean[]{boolean:true,boolean:false,boolean:true}]", "boolean[] domain");
        equal(shows(Domain.forType(int[][].class, null, none, ctx)).get(2),
                "int[][]{int[]{},int[]{int:1,int:-1,int:7},null}", "int[][] domain");
        equal(shows(Domain.forType(Object.class, null, none, ctx)),
                "[null, String:abc, Integer:7, int[]{int:1,int:2,int:3}]", "Object domain");
        equal(shows(Domain.forType(Integer.class, null, none, ctx)).size(), 8, "Integer domain");
        equal(Domain.forType(double.class, null, none, ctx).size(), 10, "double domain");
        equal(shows(Domain.forType(Runnable.class, null, none, ctx)),
                "[null, proxy-fixed:java.lang.Runnable, proxy-throwing:java.lang.Runnable]", "functional domain");
        check(Domain.forType(java.util.Map.class, null, none, ctx) == null, "Map has no domain");
        check(Domain.forType(StringBuilder[].class, null, none, ctx) == null, "StringBuilder[] has no domain");
        equal(shows(Domain.forType(List.class, null, none, ctx)),
                "[null, ArrayList[], ArrayList[Integer:0,Integer:1,Integer:-1]]", "raw List domain");
        check(Domain.functionalMethod(java.util.Comparator.class) != null, "Comparator is functional");
        check(Domain.functionalMethod(java.util.Iterator.class) == null, "Iterator is not");
        equal(Domain.fixed(int.class), 7, "fixed int");
        equal(Domain.fixed(String.class), "abc", "fixed String");
        sealed(none, ctx);
    }

    /** A sealed one-method interface: no Proxy can implement it. */
    sealed interface SealedFn permits SealedImpl {
        int apply(int x);
    }

    /** The one class {@link SealedFn} permits. */
    static final class SealedImpl implements SealedFn {
        @Override
        public int apply(int x) {
            return x;
        }
    }

    /** An unsealed one-method interface. */
    interface OpenFn {
        int apply(int x);
    }

    /**
     * A sealed interface (Shapes.describe(Shapes$Shape) of the java17 fixture set): the JDK
     * refuses to proxy it, so its domain holds null only, as a set class, outside the set and for
     * a JDK interface; an unsealed one keeps both proxies.
     */
    private static void sealed(Domain.Consts none, Domain.Ctx ctx) {
        boolean refused = false;
        try {
            Proxy.newProxyInstance(SelfTest.class.getClassLoader(), new Class<?>[] {SealedFn.class},
                    new Domain.ProxyHandler(SealedFn.class.getName(), false));
        } catch (IllegalArgumentException e) {
            refused = true;
        }
        check(refused, "the JDK refuses a Proxy of a sealed interface");
        check(Domain.functionalMethod(SealedFn.class) != null, "SealedFn is functional");
        equal(shows(Domain.forType(SealedFn.class, null, none, ctx)), "[null]", "sealed set interface: null only");
        equal(shows(Domain.forType(OpenFn.class, null, none, ctx)), "[null, proxy-fixed:javacheck.SelfTest$OpenFn, "
                + "proxy-throwing:javacheck.SelfTest$OpenFn]", "unsealed set interface: both proxies");
        Domain.Ctx outside = new Domain.Ctx(ClassLoader.getPlatformClassLoader(), v -> false);
        check(!outside.isSet(SealedFn.class), "SealedFn is outside a platform-loader set");
        equal(shows(Domain.forType(SealedFn.class, null, none, outside)), "[null]",
                "sealed interface outside the set: null only");
        equal(shows(Domain.forType(OpenFn.class, null, none, outside)).size(), 3,
                "unsealed interface outside the set: both proxies");
        equal(shows(Domain.forType(java.lang.constant.ConstantDesc.class, null, none, ctx)), "[null]",
                "JDK sealed one-method interface: null only");
        check(Domain.hasDomain(SealedFn.class, outside) && Domain.hasDomain(SealedFn.class, ctx),
                "a sealed interface keeps its domain");
        Domain.Ctx viaOriginal = new Domain.Ctx(ctx.setLoader, v -> false, ctx.setLoader);
        check(Domain.sealedInOriginal(SealedFn.class, viaOriginal) && !Domain.sealedInOriginal(OpenFn.class, viaOriginal),
                "sealing read through the original loader");
    }

    /**
     * Exec's classification of one tuple. Only an original that timed out, exhausted the VM or
     * died diverges; {@code build-failed} is an outcome compared like any other on every side,
     * since building a receiver or a set-class argument runs set code (a constructor that guards
     * re-instantiation throws on the original and must throw on R too).
     */
    private static void classification() {
        Map<String, Object> guard = Map.of("position", 0L, "threw",
                Map.of("class", "java.lang.IllegalStateException", "message", "one registry per process"));
        Map<String, Object> failedBuild = Map.of("build-failed", guard);
        Map<String, Object> returned = Map.of("returned", "int:2");

        Classified c = classify(observed(failedBuild), observed(failedBuild), observed(returned), false);
        equal(c.counts(), "executed 1 differences 1 diverges 0 nondet 0", "original build-failed, R returned");
        check(!c.rFailure, "original build-failed, R returned: not an R failure");
        equal(c.components(), "[outcome]", "original build-failed, R returned: the outcome differs");

        c = classify(observed(failedBuild), observed(failedBuild), observed(failedBuild), false);
        equal(c.counts(), "executed 1 differences 0 diverges 0 nondet 0", "build-failed alike on every side");

        c = classify(observed(returned), observed(returned), observed(failedBuild), false);
        equal(c.counts(), "executed 1 differences 1 diverges 0 nondet 0", "R alone build-failed");

        Exec.SideResult timeout = new Exec.SideResult();
        timeout.timeout = true;
        c = classify(observed(failedBuild), observed(failedBuild), timeout, true);
        equal(c.counts(), "executed 1 differences 1 diverges 0 nondet 0",
                "original build-failed, R timed out after its re-run");
        check(c.rFailure, "original build-failed, R timed out: an R failure counted");

        Exec.SideResult o1Timeout = new Exec.SideResult();
        o1Timeout.timeout = true;
        c = classify(o1Timeout, observed(returned), observed(failedBuild), false);
        equal(c.counts(), "executed 0 differences 0 diverges 1 nondet 0", "O1 timed out: original-diverges");
        Exec.SideResult o2Error = new Exec.SideResult();
        o2Error.vmError = "java.lang.OutOfMemoryError";
        c = classify(observed(returned), o2Error, observed(returned), false);
        equal(c.counts(), "executed 0 differences 0 diverges 1 nondet 0", "O2 exhausted the VM: original-diverges");

        c = classify(observed(failedBuild), observed(returned), observed(returned), false);
        equal(c.counts(), "executed 0 differences 0 diverges 0 nondet 1",
                "O1 alone build-failed: the outcome is nondeterministic, not a divergence");
    }

    /** What {@link #classify} counted for one tuple. */
    private static final class Classified {
        final Exec.Subject sub;
        final List<Object> differences;
        final boolean rFailure;

        Classified(Exec.Subject sub, List<Object> differences, boolean rFailure) {
            this.sub = sub;
            this.differences = differences;
            this.rFailure = rFailure;
        }

        String counts() {
            Exec.Counts k = sub.counts;
            return "executed " + k.executed + " differences " + k.differences + " diverges " + k.originalDiverges
                    + " nondet " + k.nondeterministic;
        }

        List<Object> components() {
            List<Object> out = new ArrayList<>();
            for (Object d : differences) {
                for (Object comp : (List<?>) ((Map<?, ?>) d).get("components")) {
                    out.add(((Map<?, ?>) comp).get("component"));
                }
            }
            return out;
        }
    }

    /** Classifies one tuple of a fresh subject {@code sg.Use.use(Lsg/Registry;I)I}. */
    private static Classified classify(Exec.SideResult o1, Exec.SideResult o2, Exec.SideResult r,
            boolean afterRerun) {
        Exec.Config cfg = new Exec.Config();
        cfg.differenceLimit = 32;
        Exec.Runner runner = new Exec.Runner(cfg, null, System.nanoTime());
        Map<String, Object> id = new java.util.LinkedHashMap<>();
        id.put("class", "sg.Use");
        id.put("name", "use");
        id.put("descriptor", "(Lsg/Registry;I)I");
        id.put("kind", "method");
        Exec.Subject sub = new Exec.Subject(id);
        Exec.TupleResult tr = new Exec.TupleResult();
        tr.sides[0] = o1;
        tr.sides[1] = o2;
        tr.sides[2] = r;
        List<Object> differences = new ArrayList<>();
        boolean rFailure = runner.classify(sub, 0, tr, false, afterRerun, false, differences);
        return new Classified(sub, differences, rFailure);
    }

    private static Exec.SideResult observed(Map<String, Object> outcome) {
        Exec.SideResult r = new Exec.SideResult();
        r.obs = new java.util.LinkedHashMap<>();
        r.obs.put("outcome", outcome);
        return r;
    }

    private static void projection() {
        Projector p = new Projector(SelfTest.class.getClassLoader());
        equal(p.project(-0.0f), "float:-0.0#80000000", "float -0.0");
        equal(p.project(Float.intBitsToFloat(0x7fc00001)), "float:NaN#7fc00000", "NaN is canonical");
        equal(p.project(Double.NaN), "double:NaN#7ff8000000000000", "double NaN");
        equal(p.project('a'), "char:U+0061", "char");
        equal(p.project(7), "int:7", "int");
        equal(Json.write(p.project(new int[] {1, 2})),
                "{\"array\":\"int\",\"length\":2,\"elements\":[\"int:1\",\"int:2\"]}", "array");
        equal(Json.write(p.project(new java.util.HashSet<>(List.of("b", "a")))),
                "{\"set\":\"java.util.HashSet\",\"size\":2,\"elements\":[\"String:a\",\"String:b\"]}", "set");
        List<Object> self = new ArrayList<>();
        self.add(self);
        equal(Json.write(p.project(self)),
                "{\"list\":\"java.util.ArrayList\",\"size\":1,\"elements\":[{\"cycle\":\"java.util.ArrayList\"}]}",
                "cycle");
        equal(Projector.message("class a.B cannot be cast to class a.C (a.B and a.C are in unnamed module of loader "
                + "java.net.URLClassLoader @6d06d69c)"), "class a.B cannot be cast to class a.C", "loader text removed");
        equal(Projector.message("x@1f2e y"), "x y", "identity hash removed");
        equal(Projector.output("e\n\tat a.B.c(B.java:12)\n"), "e\n\tat a.B.c(B.java)\n", "frame line removed");
        equal(Projector.message("a.B$$Lambda/0x0000123 and a.B$$Lambda$14/0x00ff"), "a.B$$Lambda and a.B$$Lambda",
                "lambda suffix removed");
        java.util.function.IntUnaryOperator f = x -> x + 1;
        Object fp = p.project(f);
        check(Json.write(fp).startsWith("{\"function\":\"anonymous:java.lang.Object:java.util.function.IntUnaryOperator\""),
                "a lambda is a function: " + Json.write(fp));
        check(Json.write(fp).contains("\"args\":[\"int:7\"],\"returned\":\"int:8\""), "a function is applied");
        Map<String, Object> t = p.throwable(new IllegalStateException("bad@12ab", new ArithmeticException()));
        equal(Json.write(t), "{\"throwable\":\"java.lang.IllegalStateException\",\"message\":\"bad\","
                + "\"causes\":[\"java.lang.ArithmeticException\"]}", "throwable");
        check(Child.isFallback(new RuntimeException(new UnsupportedOperationException("dex-rs: forced"))),
                "fallback in the cause chain");
        check(!Child.isFallback(new UnsupportedOperationException("other")), "other UOE is not the fallback");
        fallbacks();

        // CharSequence and Number text is compared as it is: '@' and hex digits are content.
        Projector q = new Projector(SelfTest.class.getClassLoader());
        equal(Json.write(q.project(new StringBuilder("id@1"))), "{\"jdk\":\"java.lang.StringBuilder\",\"text\":\"id@1\"}",
                "StringBuilder text kept");
        check(!Json.write(q.project(new StringBuilder("id@1"))).equals(Json.write(q.project(new StringBuilder("id@3")))),
                "StringBuilder texts differing after '@' differ");
        equal(Json.write(q.project(new StringBuilder("f (in loader x)"))),
                "{\"jdk\":\"java.lang.StringBuilder\",\"text\":\"f (in loader x)\"}", "parenthesised text kept");
    }

    /** The fallback seen while the projection runs side code, and through class initialisation. */
    private static void fallbacks() {
        Child.Fallbacks fb = new Child.Fallbacks();
        Projector p = new Projector(SelfTest.class.getClassLoader(), fb);
        java.util.function.IntUnaryOperator ok = x -> x + 1;
        p.project(ok);
        check(!p.fallback(), "a function that returns is no fallback");
        java.util.function.IntUnaryOperator other = x -> {
            throw new IllegalStateException("x");
        };
        p.project(other);
        check(!p.fallback(), "a function throwing something else is no fallback");
        java.util.function.IntUnaryOperator falls = x -> {
            throw new UnsupportedOperationException("dex-rs: forced");
        };
        p.project(falls);
        check(p.fallback(), "a function whose body falls back flags the projection");

        Projector m = new Projector(SelfTest.class.getClassLoader(), new Child.Fallbacks());
        Throwable badMessage = new IllegalStateException() {
            private static final long serialVersionUID = 1L;

            @Override
            public String getMessage() {
                throw new UnsupportedOperationException("dex-rs: forced");
            }
        };
        m.throwable(badMessage);
        check(m.fallback(), "a getMessage that falls back flags the projection");
        Projector l = new Projector(SelfTest.class.getClassLoader(), new Child.Fallbacks());
        List<Object> list = new ArrayList<>(List.of(1)) {
            private static final long serialVersionUID = 1L;

            @Override
            public java.util.Iterator<Object> iterator() {
                throw new UnsupportedOperationException("dex-rs: forced");
            }
        };
        l.project(list);
        check(l.fallback(), "iteration that falls back flags the projection");

        // HotSpot's record of a static initialiser that fell back, as the cause of the
        // NoClassDefFoundError of every later access.
        Child.Fallbacks fresh = new Child.Fallbacks();
        NoClassDefFoundError later = new NoClassDefFoundError("Could not initialize class p.C$N");
        later.initCause(new ExceptionInInitializerError(
                "Exception java.lang.UnsupportedOperationException: dex-rs: forced [in thread \"javacheck-call\"]"));
        check(fresh.test(later), "HotSpot's record of a fallback in an initialiser");
        NoClassDefFoundError otherInit = new NoClassDefFoundError("Could not initialize class p.D");
        otherInit.initCause(new ExceptionInInitializerError("Exception java.lang.ArithmeticException: / by zero"));
        check(!fresh.test(otherInit), "another initialiser failure is no fallback");
        // A class whose initialiser failed because a fallback was thrown under it: the first
        // failure names it on the stack, the later NoClassDefFoundError only by name.
        UnsupportedOperationException first = new UnsupportedOperationException("dex-rs: forced");
        first.setStackTrace(new StackTraceElement[] {new StackTraceElement("p.M", "<clinit>", "M.java", 3),
            new StackTraceElement("p.Q", "<clinit>", "Q.java", 4), new StackTraceElement("p.C", "f", "C.java", 9)});
        NoClassDefFoundError q = new NoClassDefFoundError("Could not initialize class p.Q");
        q.initCause(new ExceptionInInitializerError("Exception java.lang.ExceptionInInitializerError"));
        check(!fresh.test(q), "an initialiser failure not seen as a fallback is none");
        check(fresh.test(new ExceptionInInitializerError(first)), "the first failure is the fallback");
        check(fresh.test(q), "a later access to a class whose initialiser fell back");
        check(!new Child.Fallbacks().test(q), "the history is per loader");
    }

    private static void signatures() {
        Domain.Sig.Method m = Domain.Sig.parseMethod(
                "<T:Ljava/lang/Number;U::Ljava/lang/Comparable<TU;>;>(Ljava/util/List<TT;>;"
                        + "Ljava/util/List<+Ljava/lang/String;>;Ljava/util/Collection<*>;[ILjava/util/List<TU;>;"
                        + "La/Outer<TT;>.Inner<Ljava/lang/Long;>;)V^Ljava/io/IOException;");
        equal(m.params.size(), 6, "signature arity");
        equal(m.bounds.keySet(), "[T, U]", "type parameters");
        ClassLoader l = SelfTest.class.getClassLoader();
        Class<?>[] e = Domain.signatureElements(
                "<T:Ljava/lang/Number;U::Ljava/lang/Comparable<TU;>;>(Ljava/util/List<TT;>;"
                        + "Ljava/util/List<+Ljava/lang/String;>;Ljava/util/Collection<*>;[ILjava/util/List<TU;>;)V",
                5, SelfTest.class, l);
        check(e != null && e[0] == Number.class && e[1] == String.class && e[2] == Integer.class && e[3] == null
                && e[4] == Comparable.class, "signature elements");
        check(Domain.signatureElements("(Ljava/util/List<Ljava/lang/String;>;)V", 2, SelfTest.class, l) == null,
                "arity mismatch ignores the signature");
        check(Domain.signatureElements("(Ljava/util/List", 1, SelfTest.class, l) == null, "truncated signature");
        equal(m.params.get(5).name, "a.Outer$Inner", "inner class signature");
    }

    private static void diffs() {
        List<Object> lines = new ArrayList<>();
        Exec.diff("outcome", Map.of("returned", "int:7"), Map.of("returned", "int:8"), lines);
        equal(lines, "[outcome.returned: int:7 | int:8]", "diff of a leaf");
        lines.clear();
        Exec.diff("argument 0", List.of("int:1", "int:2"), List.of("int:1"), lines);
        equal(lines, "[argument 0.size: 2 | 1, argument 0[1]: int:2 | <absent>]", "diff of a list");
    }
}
