package javacheck;

import com.sun.source.util.JavacTask;
import com.sun.source.util.TaskEvent;
import com.sun.source.util.TaskListener;
import java.io.File;
import java.io.IOException;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeSet;
import javax.lang.model.element.TypeElement;
import javax.lang.model.util.Elements;
import javax.tools.Diagnostic;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.StandardLocation;
import javax.tools.ToolProvider;

/**
 * The {@code parse} and {@code compile} commands: one in-process javac task over a source set
 * with the options of docs/DECOMPILE.md section 13.2, every diagnostic reported with UTF-16
 * positions.
 */
final class Javac {
    private Javac() {}

    /**
     * The options of section 13.2 that come before the set's javac.flags, in order. The
     * classpath and the output directory follow the flags.
     */
    static final List<String> BASE_OPTIONS = List.of("--release", "17", "-proc:none", "-encoding", "UTF-8",
            "-parameters", "-implicit:none", "-Xmaxerrs", "1000000", "-Xmaxwarns", "0",
            "-XDshould-stop.ifError=FLOW");

    /** One javac task over the sources of an input document. */
    private static final class Task {
        final JavaCompiler compiler;
        final DiagnosticCollector<JavaFileObject> diagnostics = new DiagnosticCollector<>();
        final StandardJavaFileManager files;
        final List<String> options = new ArrayList<>(BASE_OPTIONS);
        final Map<URI, String> names = new HashMap<>();
        final List<JavaFileObject> units = new ArrayList<>();
        final List<String> sources;
        JavacTask task;

        Task(Map<String, Object> in, String output) throws Main.InputException {
            compiler = ToolProvider.getSystemJavaCompiler();
            if (compiler == null) {
                throw new Main.InputException("no system Java compiler: javacheck needs a JDK, not a JRE");
            }
            files = compiler.getStandardFileManager(diagnostics, Locale.ROOT, StandardCharsets.UTF_8);
            sources = Json.strings(in, "sources");
            options.addAll(Json.strings(in, "flags"));
            List<String> classpath = Json.strings(in, "classpath");
            try {
                if (classpath.isEmpty()) {
                    // No -cp: an empty user class path, not javac's default of "." or $CLASSPATH.
                    files.setLocation(StandardLocation.CLASS_PATH, List.of());
                } else {
                    options.add("-cp");
                    options.add(String.join(File.pathSeparator, classpath));
                }
            } catch (IOException e) {
                throw new Main.InputException("cannot set the class path: " + e.getMessage(), e);
            }
            if (output != null) {
                try {
                    Files.createDirectories(Paths.get(output));
                } catch (IOException e) {
                    throw new Main.InputException("cannot create " + output + ": " + e.getMessage(), e);
                }
                options.add("-d");
                options.add(output);
            }
            Iterator<String> given = sources.iterator();
            for (JavaFileObject f : files.getJavaFileObjectsFromStrings(sources)) {
                names.put(f.toUri().normalize(), given.next());
                units.add(f);
            }
            try {
                task = (JavacTask) compiler.getTask(null, files, diagnostics, options, null, units);
            } catch (IllegalArgumentException e) {
                throw new Main.InputException("javac rejected the options " + options + ": " + e.getMessage(), e);
            }
        }

        String nameOf(JavaFileObject f) {
            if (f == null) {
                return null;
            }
            String n = names.get(f.toUri().normalize());
            return n != null ? n : f.getName();
        }
    }

    /** The {@code parse} command: {@code JavacTask.parse} of every source, syntax errors per unit. */
    static Map<String, Object> parse(Map<String, Object> in) throws Main.InputException {
        Task t = new Task(in, null);
        try {
            t.task.parse();
        } catch (IOException e) {
            throw new Main.InputException("cannot read the sources: " + e.getMessage(), e);
        }
        Map<String, List<Object>> perSource = new LinkedHashMap<>();
        for (String s : t.sources) {
            perSource.putIfAbsent(s, new ArrayList<>());
        }
        List<Object> other = new ArrayList<>();
        Map<JavaFileObject, CharSequence> contents = new HashMap<>();
        for (Diagnostic<? extends JavaFileObject> d : t.diagnostics.getDiagnostics()) {
            Map<String, Object> m = diagnostic(d, t, contents);
            String source = t.nameOf(d.getSource());
            if (source != null && perSource.containsKey(source) && d.getKind() == Diagnostic.Kind.ERROR) {
                perSource.get(source).add(m);
            } else {
                other.add(m);
            }
        }
        List<Object> units = new ArrayList<>();
        for (Map.Entry<String, List<Object>> e : perSource.entrySet()) {
            Map<String, Object> u = new LinkedHashMap<>();
            u.put("source", e.getKey());
            u.put("ok", e.getValue().isEmpty());
            u.put("errors", e.getValue());
            units.add(u);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("java", Main.version());
        out.put("options", new ArrayList<Object>(t.options));
        out.put("units", units);
        out.put("other", other);
        return out;
    }

    /** The {@code compile} command: one javac round, every diagnostic, the classes written. */
    static Map<String, Object> compile(Map<String, Object> in) throws Main.InputException {
        String output = Json.string(Json.required(in, "output", "a compile input"), "output");
        Task t = new Task(in, output);
        Elements elements = t.task.getElements();
        TreeSet<String> written = new TreeSet<>();
        t.task.addTaskListener(new TaskListener() {
            @Override
            public void finished(TaskEvent e) {
                TypeElement type = e.getTypeElement();
                if (e.getKind() == TaskEvent.Kind.GENERATE && type != null) {
                    written.add(elements.getBinaryName(type).toString());
                }
            }
        });
        boolean success = t.task.call();
        List<Object> diagnostics = new ArrayList<>();
        Map<JavaFileObject, CharSequence> contents = new HashMap<>();
        long errors = 0;
        long warnings = 0;
        for (Diagnostic<? extends JavaFileObject> d : t.diagnostics.getDiagnostics()) {
            diagnostics.add(diagnostic(d, t, contents));
            if (d.getKind() == Diagnostic.Kind.ERROR) {
                errors++;
            } else if (d.getKind() == Diagnostic.Kind.WARNING || d.getKind() == Diagnostic.Kind.MANDATORY_WARNING) {
                warnings++;
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("java", Main.version());
        out.put("options", new ArrayList<Object>(t.options));
        out.put("success", success);
        out.put("errors", errors);
        out.put("warnings", warnings);
        out.put("classes_written", !written.isEmpty());
        out.put("classes", new ArrayList<Object>(written));
        out.put("diagnostics", diagnostics);
        return out;
    }

    /** One diagnostic as section 13.2 needs it: code, kind, source, UTF-16 range, line, column, text. */
    private static Map<String, Object> diagnostic(Diagnostic<? extends JavaFileObject> d, Task t,
            Map<JavaFileObject, CharSequence> contents) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("code", d.getCode());
        m.put("kind", d.getKind().name());
        m.put("source", t.nameOf(d.getSource()));
        m.put("start", position(d.getStartPosition()));
        m.put("end", position(d.getEndPosition()));
        m.put("position", position(d.getPosition()));
        m.put("line", position(d.getLineNumber()));
        m.put("column", position(d.getColumnNumber()));
        Long utf16Column = null;
        if (d.getSource() != null && d.getPosition() >= 0) {
            CharSequence text = contents.computeIfAbsent(d.getSource(), f -> {
                try {
                    return f.getCharContent(true);
                } catch (IOException e) {
                    return null;
                }
            });
            if (text != null && d.getPosition() <= text.length()) {
                int pos = (int) d.getPosition();
                int lineStart = pos;
                while (lineStart > 0 && text.charAt(lineStart - 1) != '\n' && text.charAt(lineStart - 1) != '\r') {
                    lineStart--;
                }
                utf16Column = (long) (pos - lineStart + 1);
            }
        }
        m.put("column_utf16", utf16Column);
        m.put("message", d.getMessage(Locale.ROOT));
        return m;
    }

    private static Long position(long p) {
        return p == Diagnostic.NOPOS || p < 0 ? null : p;
    }
}
