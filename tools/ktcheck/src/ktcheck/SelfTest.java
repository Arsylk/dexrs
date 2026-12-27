package ktcheck;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * Self-tests of ktcheck ({@code ktcheck self-test}), covering JSON, version, parse (UTF-16
 * offsets including surrogate pairs), compile (clean, diagnostics with factory names and UTF-16
 * ranges, {@code -Xstring-concat=inline}, mixed Kotlin+Java sources), and two {@code @Composable}
 * compilations in one JVM with the bundled Compose compiler plugin.
 */
final class SelfTest {
    private SelfTest() {}

    private int passed;
    private int failed;

    static boolean run() {
        SelfTest t = new SelfTest();
        Path scratch = null;
        try {
            scratch = Files.createTempDirectory("ktcheck-selftest-");
            t.testJson();
            t.testVersion();
            t.testParse(scratch);
            t.testCompile(scratch);
            t.testStringConcatAndMixed(scratch);
            t.testComposePlugin(scratch);
        } catch (Throwable e) {
            t.failed++;
            System.err.println("FAIL uncaught: " + e);
            e.printStackTrace();
        } finally {
            if (scratch != null) {
                deleteTree(scratch);
            }
        }
        if (t.failed > 0) {
            System.err.println("ktcheck: self-test: " + t.failed + " failed, " + t.passed + " passed");
            return false;
        }
        System.out.println("ktcheck: self-test: " + t.passed + " checks passed");
        return true;
    }

    private void check(String name, boolean ok) {
        if (ok) {
            passed++;
        } else {
            failed++;
            System.err.println("FAIL " + name);
        }
    }

    private void checkEq(String name, Object want, Object got) {
        if (want == null ? got == null : want.equals(got)) {
            passed++;
        } else {
            failed++;
            System.err.println("FAIL " + name + ": want=" + want + ", got=" + got);
        }
    }

    private void testJson() throws Exception {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("a", "hi\n😀");
        m.put("n", 42L);
        m.put("ok", Boolean.TRUE);
        m.put("list", List.of("x", "y"));
        String encoded = Json.write(m);
        Object decoded = Json.parse(encoded);
        checkEq("json roundtrip", m, decoded);
        boolean threw = false;
        try {
            Json.parse("{bad");
        } catch (Json.ParseException e) {
            threw = true;
        }
        check("json rejects malformed", threw);
    }

    private void testVersion() {
        Map<String, Object> v = Main.version();
        check("version has kotlin", v.get("kotlin") instanceof String && !((String) v.get("kotlin")).isEmpty());
        check("version has compiler jar", v.get("compiler") instanceof String
                && ((String) v.get("compiler")).endsWith("kotlin-compiler.jar"));
        check("version has java", v.get("java") instanceof Map);
    }

    private void testParse(Path scratch) throws Exception {
        Path good = scratch.resolve("Good.kt");
        Files.writeString(good, "package p\nfun ok(x: Int): Int = x + 1\n", StandardCharsets.UTF_8);
        Path bad = scratch.resolve("Bad.kt");
        // Surrogate pair (😀 = 2 UTF-16 code units, 1 code point, 4 UTF-8 bytes) on the same line
        // before the syntax error so UTF-16 offset and column are verified directly.
        String badText = "package p\nval s = \"😀\"; fun broken( {\n";
        Files.writeString(bad, badText, StandardCharsets.UTF_8);

        Map<String, Object> in = new LinkedHashMap<>();
        in.put("sources", List.of(good.toString(), bad.toString()));
        Map<String, Object> out = Kotlinc.parse(in);
        List<Object> units = Json.array(out.get("units"), "units");
        checkEq("parse unit count", 2, units.size());
        Map<String, Object> u0 = Json.object(units.get(0), "u0");
        checkEq("parse good ok", Boolean.TRUE, u0.get("ok"));
        checkEq("parse good errors empty", 0, Json.array(u0.get("errors"), "errors").size());

        Map<String, Object> u1 = Json.object(units.get(1), "u1");
        checkEq("parse bad not ok", Boolean.FALSE, u1.get("ok"));
        List<Object> errs = Json.array(u1.get("errors"), "errors");
        check("parse bad has errors", !errs.isEmpty());
        Map<String, Object> first = Json.object(errs.get(0), "first");
        checkEq("parse error factory", "SYNTAX", first.get("factory"));
        checkEq("parse error severity", "ERROR", first.get("severity"));
        checkEq("parse error source", bad.toString(), first.get("source"));
        checkEq("parse error line", 2L, first.get("line"));
        int line2Start = badText.indexOf("val s");
        // KotlinLightParser places the missing-parameter ERROR_ELEMENT right after '('.
        int wantStart = badText.indexOf('(') + 1;
        int wantCol = wantStart - line2Start + 1;
        checkEq("parse error utf16 start", (long) wantStart, first.get("start"));
        checkEq("parse error utf16 end", (long) wantStart, first.get("end"));
        checkEq("parse error utf16 column", (long) wantCol, first.get("column_utf16"));
        checkEq("parse error column", (long) wantCol, first.get("column"));

        // Invalid path with NUL byte must raise InputException (status 1), not InvalidPathException (status 3).
        boolean badPathRejected = false;
        try {
            Map<String, Object> badIn = new LinkedHashMap<>();
            badIn.put("sources", List.of("/tmp/bad\u0000path.kt"));
            Kotlinc.parse(badIn);
        } catch (Main.InputException e) {
            badPathRejected = true;
        }
        check("parse rejects NUL path as InputException", badPathRejected);
    }

    private void testCompile(Path scratch) throws Exception {
        Path stdlib = findStdlib();
        check("found kotlin-stdlib", stdlib != null && Files.isRegularFile(stdlib));
        if (stdlib == null) {
            return;
        }
        Path good = scratch.resolve("Ok.kt");
        Files.writeString(good, "package selftest\nfun add(a: Int, b: Int): Int = a + b\n", StandardCharsets.UTF_8);
        Path outOk = scratch.resolve("out-ok");
        Map<String, Object> inOk = new LinkedHashMap<>();
        inOk.put("sources", List.of(good.toString()));
        inOk.put("classpath", List.of(stdlib.toString()));
        inOk.put("output", outOk.toString());
        Map<String, Object> resOk = Kotlinc.compile(inOk);
        checkEq("compile ok success", Boolean.TRUE, resOk.get("success"));
        checkEq("compile ok errors", 0L, resOk.get("errors"));
        checkEq("compile ok classes_written", Boolean.TRUE, resOk.get("classes_written"));
        List<Object> classes = Json.array(resOk.get("classes"), "classes");
        check("compile ok wrote OkKt", classes.contains("selftest.OkKt"));

        // Compile with two errors and a same-line surrogate pair before unknownSym into the
        // already-populated outOk directory: verify factory names, exact UTF-16 offsets/columns,
        // and that pre-existing .class files in outOk are NOT reported as written.
        Path bad = scratch.resolve("Err.kt");
        String badText = "package selftest\n"
                + "fun f(x: Int): String = x\n"
                + "fun g() { val e = \"😀\"; val a = unknownSym }\n";
        Files.writeString(bad, badText, StandardCharsets.UTF_8);
        Map<String, Object> inErr = new LinkedHashMap<>();
        inErr.put("sources", List.of(bad.toString()));
        inErr.put("classpath", List.of(stdlib.toString()));
        inErr.put("output", outOk.toString());
        Map<String, Object> resErr = Kotlinc.compile(inErr);
        checkEq("compile bad not success", Boolean.FALSE, resErr.get("success"));
        checkEq("compile bad classes_written false despite stale output", Boolean.FALSE,
                resErr.get("classes_written"));
        checkEq("compile bad classes empty despite stale output", List.of(), resErr.get("classes"));
        check("compile bad has >=2 errors", ((Long) resErr.get("errors")) >= 2L);
        List<Object> diags = Json.array(resErr.get("diagnostics"), "diagnostics");
        boolean sawMismatch = false;
        boolean sawUnresolved = false;
        int line3Start = badText.indexOf("fun g()");
        int wantSymStart = badText.indexOf("unknownSym");
        int wantSymEnd = wantSymStart + "unknownSym".length();
        int wantSymCol = wantSymStart - line3Start + 1;
        for (Object o : diags) {
            Map<String, Object> d = Json.object(o, "diag");
            Object factory = d.get("factory");
            if ("RETURN_TYPE_MISMATCH".equals(factory)) {
                sawMismatch = true;
                checkEq("mismatch source", bad.toString(), d.get("source"));
                checkEq("mismatch line", 2L, d.get("line"));
            } else if ("UNRESOLVED_REFERENCE".equals(factory)) {
                sawUnresolved = true;
                checkEq("unresolved line", 3L, d.get("line"));
                checkEq("unresolved utf16 start", (long) wantSymStart, d.get("start"));
                checkEq("unresolved utf16 end", (long) wantSymEnd, d.get("end"));
                checkEq("unresolved utf16 column", (long) wantSymCol, d.get("column_utf16"));
                checkEq("unresolved column", (long) wantSymCol, d.get("column"));
            }
        }
        check("compile bad factory RETURN_TYPE_MISMATCH", sawMismatch);
        check("compile bad factory UNRESOLVED_REFERENCE", sawUnresolved);

        // Compiling a second valid file into outOk reports only the newly written class.
        Path good2 = scratch.resolve("Ok2.kt");
        Files.writeString(good2, "package selftest\nfun sub(a: Int, b: Int): Int = a - b\n",
                StandardCharsets.UTF_8);
        Map<String, Object> inOk2 = new LinkedHashMap<>();
        inOk2.put("sources", List.of(good2.toString()));
        inOk2.put("classpath", List.of(stdlib.toString()));
        inOk2.put("output", outOk.toString());
        Map<String, Object> resOk2 = Kotlinc.compile(inOk2);
        checkEq("compile ok2 success", Boolean.TRUE, resOk2.get("success"));
        checkEq("compile ok2 classes only new", List.of("selftest.Ok2Kt"), resOk2.get("classes"));
        check("compile ok2 preserved OkKt on disk",
                Files.isRegularFile(outOk.resolve("selftest").resolve("OkKt.class")));

        // Invalid compiler flag and NUL output path must raise InputException (status 1).
        boolean badFlagRejected = false;
        try {
            Map<String, Object> badFlag = new LinkedHashMap<>();
            badFlag.put("sources", List.of(good.toString()));
            badFlag.put("classpath", List.of(stdlib.toString()));
            badFlag.put("flags", List.of("--bogus"));
            badFlag.put("output", scratch.resolve("out-badflag").toString());
            Kotlinc.compile(badFlag);
        } catch (Main.InputException e) {
            badFlagRejected = true;
        }
        check("compile rejects --bogus flag as InputException", badFlagRejected);

        boolean badOutRejected = false;
        try {
            Map<String, Object> badOut = new LinkedHashMap<>();
            badOut.put("sources", List.of(good.toString()));
            badOut.put("output", "/tmp/bad\u0000out");
            Kotlinc.compile(badOut);
        } catch (Main.InputException e) {
            badOutRejected = true;
        }
        check("compile rejects NUL output as InputException", badOutRejected);
    }

    private void testStringConcatAndMixed(Path scratch) throws Exception {
        Path stdlib = findStdlib();
        if (stdlib == null) {
            return;
        }
        Path j = scratch.resolve("Helper.java");
        Files.writeString(j, "package mix;\npublic class Helper { public static int twice(int x) { return x * 2; } }\n",
                StandardCharsets.UTF_8);
        Path k = scratch.resolve("Use.kt");
        Files.writeString(k, "package mix\nfun show(x: Int): String = \"v=${Helper.twice(x)}\"\n",
                StandardCharsets.UTF_8);
        Path outDir = scratch.resolve("out-mix");
        Map<String, Object> in = new LinkedHashMap<>();
        in.put("sources", List.of(k.toString(), j.toString()));
        in.put("classpath", List.of(stdlib.toString()));
        in.put("flags", List.of("-Xstring-concat=inline", "-nowarn"));
        in.put("output", outDir.toString());
        Map<String, Object> res = Kotlinc.compile(in);
        checkEq("mixed + -Xstring-concat=inline success", Boolean.TRUE, res.get("success"));
        List<Object> classes = Json.array(res.get("classes"), "classes");
        check("mixed wrote UseKt", classes.contains("mix.UseKt"));
    }

    private void testComposePlugin(Path scratch) throws Exception {
        Path stdlib = findStdlib();
        Path plugin = findComposePlugin();
        Path runtime = findComposeRuntime(scratch);
        check("found compose-compiler-plugin.jar", plugin != null && Files.isRegularFile(plugin));
        check("found compose runtime classes.jar", runtime != null && Files.isRegularFile(runtime));
        if (stdlib == null || plugin == null || runtime == null) {
            return;
        }
        for (int round = 1; round <= 2; round++) {
            Path src = scratch.resolve("Comp" + round + ".kt");
            Files.writeString(src,
                    "package comp" + round + "\n"
                            + "import androidx.compose.runtime.Composable\n"
                            + "import androidx.compose.runtime.remember\n"
                            + "@Composable fun Greeting(name: String, count: Int = 1) {\n"
                            + "    val tag = remember(name) { \"$name:$count\" }\n"
                            + "    println(tag)\n"
                            + "}\n",
                    StandardCharsets.UTF_8);
            Path outDir = scratch.resolve("out-comp" + round);
            Map<String, Object> in = new LinkedHashMap<>();
            in.put("sources", List.of(src.toString()));
            in.put("classpath", List.of(stdlib.toString(), runtime.toString()));
            in.put("flags", List.of("-Xplugin=" + plugin, "-nowarn"));
            in.put("output", outDir.toString());
            Map<String, Object> res = Kotlinc.compile(in);
            checkEq("compose round " + round + " success", Boolean.TRUE, res.get("success"));
            Path cls = outDir.resolve("comp" + round).resolve("Comp" + round + "Kt.class");
            check("compose round " + round + " wrote class", Files.isRegularFile(cls));
            if (Files.isRegularFile(cls)) {
                String raw = new String(Files.readAllBytes(cls), StandardCharsets.ISO_8859_1);
                check("compose round " + round + " plugin transformed @Composable",
                        raw.contains("Landroidx/compose/runtime/Composer;I"));
            }
        }
    }

    private static Path findStdlib() {
        String env = System.getenv("KOTLIN_STDLIB");
        if (env != null && !env.isEmpty() && Files.isRegularFile(Paths.get(env))) {
            return Paths.get(env);
        }
        String jar = Kotlinc.compilerJarPath();
        if (jar != null) {
            Path beside = Paths.get(jar).getParent().resolve("kotlin-stdlib.jar");
            if (Files.isRegularFile(beside)) {
                return beside;
            }
        }
        Path fallback = Paths.get("/usr/share/kotlin/lib/kotlin-stdlib.jar");
        return Files.isRegularFile(fallback) ? fallback : null;
    }

    private static Path findComposePlugin() {
        String env = System.getenv("KTCHECK_COMPOSE_PLUGIN");
        if (env != null && !env.isEmpty() && Files.isRegularFile(Paths.get(env))) {
            return Paths.get(env);
        }
        String jar = Kotlinc.compilerJarPath();
        if (jar != null) {
            Path beside = Paths.get(jar).getParent().resolve("compose-compiler-plugin.jar");
            if (Files.isRegularFile(beside)) {
                return beside;
            }
        }
        Path fallback = Paths.get("/usr/share/kotlin/lib/compose-compiler-plugin.jar");
        return Files.isRegularFile(fallback) ? fallback : null;
    }

    private static Path findComposeRuntime(Path scratch) throws IOException {
        String env = System.getenv("KTCHECK_COMPOSE_RUNTIME");
        if (env != null && !env.isEmpty() && Files.isRegularFile(Paths.get(env))) {
            return Paths.get(env);
        }
        // Check Gradle cache for androidx.compose.runtime:runtime-android:1.7.6@aar.
        String cache = System.getenv("GRADLE_CACHE");
        if (cache == null || cache.isEmpty()) {
            Path homeCache = Paths.get(System.getProperty("user.home"), ".gradle/caches/modules-2/files-2.1");
            Path sharedCache = Paths.get("target-shared/gradle");
            cache = (Files.isDirectory(homeCache.resolve("androidx.compose.runtime")) || !Files.isDirectory(sharedCache))
                    ? homeCache.toString()
                    : sharedCache.toString();
        }
        Path dir = Paths.get(cache, "androidx.compose.runtime", "runtime-android", "1.7.6");
        if (Files.isDirectory(dir)) {
            try (Stream<Path> walk = Files.walk(dir, 2)) {
                Path aar = walk.filter(p -> Files.isRegularFile(p) && p.getFileName().toString().endsWith(".aar"))
                        .sorted()
                        .findFirst()
                        .orElse(null);
                if (aar != null) {
                    Path extracted = scratch.resolve("runtime-android-1.7.6.jar");
                    try (ZipFile zip = new ZipFile(aar.toFile())) {
                        ZipEntry entry = zip.getEntry("classes.jar");
                        if (entry != null) {
                            try (InputStream is = zip.getInputStream(entry)) {
                                Files.copy(is, extracted);
                            }
                            return extracted;
                        }
                    }
                }
            }
        }
        return null;
    }

    private static void deleteTree(Path root) {
        try (Stream<Path> walk = Files.walk(root)) {
            walk.sorted(Comparator.reverseOrder()).forEach(p -> {
                try {
                    Files.deleteIfExists(p);
                } catch (IOException e) {
                    // Best-effort cleanup.
                }
            });
        } catch (IOException e) {
            // Best-effort cleanup.
        }
    }
}
