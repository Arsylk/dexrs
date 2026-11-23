package ktcheck;

import com.intellij.lang.LighterASTNode;
import com.intellij.lang.PsiBuilder;
import com.intellij.lang.impl.PsiBuilderFactoryImpl;
import com.intellij.lang.impl.PsiBuilderImpl;
import com.intellij.openapi.util.Ref;
import com.intellij.psi.TokenType;
import com.intellij.psi.tree.IElementType;
import com.intellij.util.diff.FlyweightCapableTreeStructure;
import java.io.File;
import java.io.IOException;
import java.net.URISyntaxException;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.security.CodeSource;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.Deque;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import org.jetbrains.kotlin.cli.common.ExitCode;
import org.jetbrains.kotlin.cli.common.arguments.K2JVMCompilerArguments;
import org.jetbrains.kotlin.cli.common.messages.CompilerMessageSeverity;
import org.jetbrains.kotlin.cli.common.messages.CompilerMessageSourceLocation;
import org.jetbrains.kotlin.cli.common.messages.MessageCollector;
import org.jetbrains.kotlin.cli.jvm.K2JVMCompiler;
import org.jetbrains.kotlin.config.KotlinCompilerVersion;
import org.jetbrains.kotlin.config.Services;
import org.jetbrains.kotlin.lexer.KotlinLexer;
import org.jetbrains.kotlin.parsing.KotlinLightParser;
import org.jetbrains.kotlin.parsing.KotlinParserDefinition;

/**
 * The {@code parse} and {@code compile} commands: Kotlin LightTree parsing for syntax checks and
 * in-process {@link K2JVMCompiler} compilation with {@code -Xrender-internal-diagnostic-names},
 * reporting every diagnostic with UTF-16 offsets and its kotlinc factory name.
 */
final class Kotlinc {
    private Kotlinc() {}

    /** Matches kotlinc's {@code [FACTORY_NAME] message} prefix under -Xrender-internal-diagnostic-names. */
    private static final Pattern FACTORY_PREFIX =
            Pattern.compile("^\\[([A-Z][A-Z0-9_]*)\\]\\s*(.*)$", Pattern.DOTALL);

    static String compilerVersion() {
        String v = KotlinCompilerVersion.getVersion();
        return v != null ? v : "unknown";
    }

    static String compilerJarPath() {
        CodeSource cs = K2JVMCompiler.class.getProtectionDomain().getCodeSource();
        if (cs == null) {
            return null;
        }
        URL url = cs.getLocation();
        if (url == null) {
            return null;
        }
        try {
            return Paths.get(url.toURI()).toString();
        } catch (URISyntaxException | IllegalArgumentException e) {
            return url.toString();
        }
    }

    /** Line-start index over a UTF-16 {@link String} for line/column <-> UTF-16 offset conversion. */
    static final class LineIndex {
        private final int length;
        private final int[] starts;

        LineIndex(String text) {
            this.length = text.length();
            int lines = 1;
            for (int i = 0; i < length; i++) {
                char c = text.charAt(i);
                if (c == '\n') {
                    lines++;
                } else if (c == '\r' && (i + 1 >= length || text.charAt(i + 1) != '\n')) {
                    lines++;
                }
            }
            this.starts = new int[lines];
            int line = 0;
            this.starts[line++] = 0;
            for (int i = 0; i < length; i++) {
                char c = text.charAt(i);
                if (c == '\n') {
                    this.starts[line++] = i + 1;
                } else if (c == '\r' && (i + 1 >= length || text.charAt(i + 1) != '\n')) {
                    this.starts[line++] = i + 1;
                }
            }
        }

        /** 0-based UTF-16 offset for 1-based line and 1-based UTF-16 column, or null if invalid. */
        Long offsetOf(int line, int column) {
            if (line < 1 || line > starts.length) {
                return null;
            }
            int col = Math.max(column, 1);
            int base = starts[line - 1];
            int off = base + (col - 1);
            if (off < 0) {
                off = 0;
            } else if (off > length) {
                off = length;
            }
            return (long) off;
        }

        /** 1-based line number for 0-based UTF-16 offset. */
        int lineOf(int offset) {
            int clamped = Math.max(0, Math.min(offset, length));
            int idx = Arrays.binarySearch(starts, clamped);
            if (idx >= 0) {
                return idx + 1;
            }
            int insertion = -idx - 1;
            return Math.max(1, insertion);
        }

        /** 1-based UTF-16 column for 0-based UTF-16 offset on {@code line} (1-based). */
        int columnOf(int offset, int line) {
            int clamped = Math.max(0, Math.min(offset, length));
            int base = starts[Math.max(0, Math.min(line - 1, starts.length - 1))];
            return clamped - base + 1;
        }
    }

    // ---------------------------------------------------------------------------------------
    // parse

    /**
     * The {@code parse} command: runs kotlinc's LightTree parser ({@link KotlinLightParser}) on
     * every source file and reports syntax errors per unit with UTF-16 ranges.
     */
    static Map<String, Object> parse(Map<String, Object> in) throws Main.InputException {
        List<String> sources = Json.strings(in, "sources");
        List<Object> units = new ArrayList<>();
        for (String source : sources) {
            Path path = Main.parsePath(source, "source");
            String text;
            try {
                text = Files.readString(path, StandardCharsets.UTF_8);
            } catch (IOException e) {
                throw new Main.InputException("cannot read " + source + ": " + e.getMessage(), e);
            }
            List<Object> errors = parseOne(source, text, source.endsWith(".kts"));
            Map<String, Object> u = new LinkedHashMap<>();
            u.put("source", source);
            u.put("ok", errors.isEmpty());
            u.put("errors", errors);
            units.add(u);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("kotlin", compilerVersion());
        out.put("java", Main.javaVersion());
        out.put("units", units);
        out.put("other", new ArrayList<Object>());
        return out;
    }

    /** Parses one Kotlin source text with {@link KotlinLightParser} and returns syntax diagnostics. */
    private static List<Object> parseOne(String source, String text, boolean isScript) {
        PsiBuilder builder = new PsiBuilderFactoryImpl().createBuilder(
                new KotlinParserDefinition(), new KotlinLexer(), text);
        FlyweightCapableTreeStructure<LighterASTNode> tree =
                KotlinLightParser.INSTANCE.parse(builder, isScript);
        LineIndex index = new LineIndex(text);
        List<Object> errors = new ArrayList<>();
        LighterASTNode root = tree.getRoot();
        if (root == null) {
            return errors;
        }
        // Iterative pre-order walk so deeply nested inputs never overflow the JVM stack.
        Deque<LighterASTNode> stack = new ArrayDeque<>();
        Deque<Boolean> inErrorStack = new ArrayDeque<>();
        stack.push(root);
        inErrorStack.push(Boolean.FALSE);
        Ref<LighterASTNode[]> childrenRef = new Ref<>();
        while (!stack.isEmpty()) {
            LighterASTNode node = stack.pop();
            boolean inError = inErrorStack.pop();
            IElementType type = node.getTokenType();
            boolean isErrNode = type == TokenType.ERROR_ELEMENT;
            if (isErrNode) {
                String msg = PsiBuilderImpl.getErrorMessage(node);
                if (msg == null || msg.isEmpty()) {
                    msg = "Syntax error";
                }
                errors.add(syntaxDiagnostic(source, node.getStartOffset(), node.getEndOffset(), msg, index));
            } else if (type == TokenType.BAD_CHARACTER && !inError) {
                errors.add(syntaxDiagnostic(source, node.getStartOffset(), node.getEndOffset(),
                        "Unexpected character", index));
            }
            childrenRef.set(null);
            int count = tree.getChildren(node, childrenRef);
            LighterASTNode[] children = childrenRef.get();
            if (children != null && count > 0) {
                boolean childInError = inError || isErrNode;
                for (int i = Math.min(count, children.length) - 1; i >= 0; i--) {
                    LighterASTNode child = children[i];
                    if (child != null) {
                        stack.push(child);
                        inErrorStack.push(childInError);
                    }
                }
            }
        }
        return errors;
    }

    private static Map<String, Object> syntaxDiagnostic(String source, int start, int end,
            String message, LineIndex index) {
        int line = index.lineOf(start);
        int col = index.columnOf(start, line);
        int lineEnd = index.lineOf(end);
        int colEnd = index.columnOf(end, lineEnd);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("factory", "SYNTAX");
        m.put("code", "SYNTAX");
        m.put("severity", "ERROR");
        m.put("kind", "ERROR");
        m.put("source", source);
        m.put("start", (long) start);
        m.put("end", (long) end);
        m.put("position", (long) start);
        m.put("line", (long) line);
        m.put("column", (long) col);
        m.put("line_end", (long) lineEnd);
        m.put("column_end", (long) colEnd);
        m.put("column_utf16", (long) col);
        m.put("message", message);
        return m;
    }

    // ---------------------------------------------------------------------------------------
    // compile

    /**
     * The {@code compile} command: one {@link K2JVMCompiler#exec} invocation with the request's
     * options, returning every diagnostic with UTF-16 offsets and factory name and the classes
     * written to {@code output}.
     */
    static Map<String, Object> compile(Map<String, Object> in) throws Main.InputException {
        String output = Json.string(Json.required(in, "output", "a compile input"), "output");
        List<String> sources = Json.strings(in, "sources");
        if (sources.isEmpty()) {
            throw new Main.InputException("compile requires at least one source");
        }
        List<String> classpath = Json.strings(in, "classpath");
        List<String> plugins = Json.strings(in, "plugins");
        List<String> flags = Json.strings(in, "flags");
        String jvmTarget = Json.optString(in, "jvm_target", null);
        String moduleName = Json.optString(in, "module_name", null);
        String jvmDefault = Json.optString(in, "jvm_default", null);
        String stringConcat = Json.optString(in, "string_concat", null);
        String assertions = Json.optString(in, "assertions", null);

        Path outPath = Main.parsePath(output, "output");
        try {
            Files.createDirectories(outPath);
        } catch (IOException e) {
            throw new Main.InputException("cannot create " + output + ": " + e.getMessage(), e);
        }

        // Map normalized absolute paths back to the exact strings given in "sources".
        Map<Path, String> sourceNames = new HashMap<>();
        for (String s : sources) {
            Path norm = Main.parsePath(s, "source").toAbsolutePath().normalize();
            sourceNames.putIfAbsent(norm, s);
            try {
                sourceNames.putIfAbsent(norm.toRealPath(), s);
            } catch (IOException e) {
                // Missing file will be reported by kotlinc.
            }
        }

        List<String> commonOptions = new ArrayList<>();
        commonOptions.add("-no-stdlib");
        commonOptions.add("-no-reflect");
        commonOptions.add("-Xrender-internal-diagnostic-names");
        if (jvmTarget != null) {
            commonOptions.add("-jvm-target");
            commonOptions.add(jvmTarget);
        } else if (!hasFlag(flags, "-jvm-target")) {
            commonOptions.add("-jvm-target");
            commonOptions.add("17");
        }
        if (moduleName != null) {
            commonOptions.add("-module-name");
            commonOptions.add(moduleName);
        }
        if (jvmDefault != null) {
            commonOptions.add("-jvm-default=" + jvmDefault);
        }
        if (stringConcat != null) {
            commonOptions.add("-Xstring-concat=" + stringConcat);
        }
        if (assertions != null) {
            commonOptions.add("-Xassertions=" + assertions);
        }
        for (String plugin : plugins) {
            commonOptions.add("-Xplugin=" + plugin);
        }
        if (!classpath.isEmpty()) {
            commonOptions.add("-classpath");
            commonOptions.add(String.join(File.pathSeparator, classpath));
        }
        commonOptions.addAll(flags);

        List<String> reportedOptions = new ArrayList<>(commonOptions.size() + 2);
        reportedOptions.addAll(commonOptions);
        reportedOptions.add("-d");
        reportedOptions.add(output);

        // Compile into a fresh staging directory so only .class files emitted by this
        // invocation are reported in "classes" and pre-existing files in outPath are never
        // mistaken for newly written output.
        Path stageDir = createStageDir(outPath);
        try {
            List<String> argv = new ArrayList<>(commonOptions.size() + 2 + sources.size());
            argv.addAll(commonOptions);
            argv.add("-d");
            argv.add(stageDir.toString());
            argv.addAll(sources);

            Collector collector = new Collector();
            K2JVMCompiler compiler = new K2JVMCompiler();
            K2JVMCompilerArguments args = compiler.createArguments();
            try {
                compiler.parseArguments(argv.toArray(new String[0]), args);
            } catch (IllegalArgumentException e) {
                throw new Main.InputException(
                        "kotlinc rejected the options " + reportedOptions + ": " + e.getMessage(), e);
            }
            ExitCode exitCode = compiler.exec(collector, Services.EMPTY, args);

            Map<Path, LineIndex> indexes = new HashMap<>();
            List<Object> diagnostics = new ArrayList<>();
            long errors = 0;
            long warnings = 0;
            for (RawDiag d : collector.diags) {
                if (!isReportable(d.severity)) {
                    continue;
                }
                diagnostics.add(compileDiagnostic(d, sourceNames, indexes));
                if (d.severity.isError()) {
                    errors++;
                } else if (d.severity.isWarning()) {
                    warnings++;
                }
            }

            boolean success = exitCode == ExitCode.OK && errors == 0;
            if (exitCode == ExitCode.INTERNAL_ERROR || exitCode == ExitCode.OOM_ERROR) {
                throw new IllegalStateException("kotlinc ended with " + exitCode + ": " + firstError(diagnostics));
            }
            if (!success && errors == 0) {
                throw new IllegalStateException(
                        "kotlinc compile ended abnormally (" + exitCode + ") without reporting an error");
            }

            TreeSet<String> classes = new TreeSet<>();
            if (success) {
                classes = listClasses(stageDir);
                try {
                    moveTree(stageDir, outPath);
                } catch (IOException e) {
                    throw new Main.InputException(
                            "cannot write classes to " + output + ": " + e.getMessage(), e);
                }
            }
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("kotlin", compilerVersion());
            out.put("java", Main.javaVersion());
            out.put("options", new ArrayList<Object>(reportedOptions));
            out.put("exit_code", exitCode.name());
            out.put("success", success);
            out.put("errors", errors);
            out.put("warnings", warnings);
            out.put("classes_written", !classes.isEmpty());
            out.put("classes", new ArrayList<Object>(classes));
            out.put("diagnostics", diagnostics);
            return out;
        } finally {
            deleteTree(stageDir);
        }
    }

    private static Path createStageDir(Path outPath) throws Main.InputException {
        Path abs = outPath.toAbsolutePath().normalize();
        Path parent = abs.getParent();
        if (parent != null && Files.isDirectory(parent)) {
            try {
                return Files.createTempDirectory(parent, ".ktcheck-out-");
            } catch (IOException e) {
                // Fall back to system temp directory if parent is not writable.
            }
        }
        try {
            return Files.createTempDirectory("ktcheck-out-");
        } catch (IOException e) {
            throw new Main.InputException("cannot create staging directory: " + e.getMessage(), e);
        }
    }

    private static void moveTree(Path srcRoot, Path dstRoot) throws IOException {
        List<Path> paths;
        try (Stream<Path> walk = Files.walk(srcRoot)) {
            paths = walk.collect(Collectors.toList());
        }
        for (Path src : paths) {
            if (src.equals(srcRoot)) {
                continue;
            }
            Path rel = srcRoot.relativize(src);
            Path dst = dstRoot.resolve(rel);
            if (Files.isDirectory(src)) {
                Files.createDirectories(dst);
            } else {
                Path parent = dst.getParent();
                if (parent != null) {
                    Files.createDirectories(parent);
                }
                try {
                    Files.move(src, dst, StandardCopyOption.REPLACE_EXISTING);
                } catch (IOException e) {
                    Files.copy(src, dst, StandardCopyOption.REPLACE_EXISTING);
                }
            }
        }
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

    private static boolean hasFlag(List<String> flags, String name) {
        for (String f : flags) {
            if (f.equals(name) || f.startsWith(name + "=")) {
                return true;
            }
        }
        return false;
    }

    private static boolean isReportable(CompilerMessageSeverity s) {
        return s.isError() || s.isWarning();
    }

    private static String firstError(List<Object> diagnostics) {
        for (Object o : diagnostics) {
            if (o instanceof Map) {
                Object msg = ((Map<?, ?>) o).get("message");
                if (msg != null) {
                    return msg.toString();
                }
            }
        }
        return "no diagnostic";
    }

    private static final class RawDiag {
        final CompilerMessageSeverity severity;
        final String message;
        final CompilerMessageSourceLocation location;

        RawDiag(CompilerMessageSeverity severity, String message, CompilerMessageSourceLocation location) {
            this.severity = severity;
            this.message = message;
            this.location = location;
        }
    }

    private static final class Collector implements MessageCollector {
        final List<RawDiag> diags = new ArrayList<>();
        private boolean hasErrors;

        @Override
        public void clear() {
            diags.clear();
            hasErrors = false;
        }

        @Override
        public void report(CompilerMessageSeverity severity, String message,
                CompilerMessageSourceLocation location) {
            if (severity.isError()) {
                hasErrors = true;
            }
            diags.add(new RawDiag(severity, message != null ? message : "", location));
        }

        @Override
        public boolean hasErrors() {
            return hasErrors;
        }
    }

    private static Map<String, Object> compileDiagnostic(RawDiag d, Map<Path, String> sourceNames,
            Map<Path, LineIndex> indexes) {
        String factory = null;
        String msg = d.message;
        Matcher matcher = FACTORY_PREFIX.matcher(msg);
        if (matcher.matches()) {
            factory = matcher.group(1);
            msg = matcher.group(2);
        }
        String kind;
        if (d.severity.isError()) {
            kind = "ERROR";
        } else if (d.severity.isWarning()) {
            kind = "WARNING";
        } else {
            kind = "OTHER";
        }

        String source = null;
        Long start = null;
        Long end = null;
        Long line = null;
        Long col = null;
        Long lineEnd = null;
        Long colEnd = null;

        CompilerMessageSourceLocation loc = d.location;
        if (loc != null) {
            String rawPath = loc.getPath();
            Path norm = null;
            if (rawPath != null && !rawPath.isEmpty()) {
                try {
                    norm = Paths.get(rawPath).toAbsolutePath().normalize();
                    source = sourceNames.getOrDefault(norm, rawPath);
                } catch (IllegalArgumentException e) {
                    source = rawPath;
                }
            }
            int l = loc.getLine();
            int c = loc.getColumn();
            int le = loc.getLineEnd();
            int ce = loc.getColumnEnd();
            if (l > 0) {
                line = (long) l;
            }
            if (c > 0) {
                col = (long) c;
            }
            if (le > 0) {
                lineEnd = (long) le;
            }
            if (ce > 0) {
                colEnd = (long) ce;
            }
            if (norm != null && l > 0) {
                LineIndex idx = lineIndexFor(norm, indexes);
                if (idx != null) {
                    start = idx.offsetOf(l, c > 0 ? c : 1);
                    if (le > 0 && ce > 0) {
                        end = idx.offsetOf(le, ce);
                    } else if (start != null) {
                        end = start;
                    }
                    if (start != null && end != null && end < start) {
                        end = start;
                    }
                }
            }
        }

        Map<String, Object> m = new LinkedHashMap<>();
        m.put("factory", factory);
        m.put("code", factory);
        m.put("severity", d.severity.name());
        m.put("kind", kind);
        m.put("source", source);
        m.put("start", start);
        m.put("end", end);
        m.put("position", start);
        m.put("line", line);
        m.put("column", col);
        m.put("line_end", lineEnd);
        m.put("column_end", colEnd);
        m.put("column_utf16", col);
        m.put("message", msg);
        return m;
    }

    private static LineIndex lineIndexFor(Path path, Map<Path, LineIndex> cache) {
        if (cache.containsKey(path)) {
            return cache.get(path);
        }
        LineIndex idx = null;
        try {
            String text = Files.readString(path, StandardCharsets.UTF_8);
            idx = new LineIndex(text);
        } catch (IOException e) {
            // Leave offsets null if file cannot be read.
        }
        cache.put(path, idx);
        return idx;
    }

    private static TreeSet<String> listClasses(Path outDir) throws Main.InputException {
        TreeSet<String> written = new TreeSet<>();
        if (!Files.isDirectory(outDir)) {
            return written;
        }
        try (Stream<Path> walk = Files.walk(outDir)) {
            walk.filter(p -> Files.isRegularFile(p) && p.getFileName().toString().endsWith(".class"))
                    .forEach(p -> {
                        Path rel = outDir.relativize(p);
                        String s = rel.toString().replace(File.separatorChar, '.');
                        if (s.endsWith(".class")) {
                            s = s.substring(0, s.length() - ".class".length());
                        }
                        written.add(s);
                    });
        } catch (IOException e) {
            throw new Main.InputException("cannot scan " + outDir + ": " + e.getMessage(), e);
        }
        return written;
    }
}
