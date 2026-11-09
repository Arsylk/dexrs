import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import javax.tools.Diagnostic;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

/**
 * Compiles source files with the system Java compiler and prints every diagnostic with its
 * positions, which javac counts in UTF-16 code units of the file.
 *
 * <p>Usage: {@code java DiagDump.java <out-dir> [-option]... <file.java>...}, the options
 * added to the fixed ones. Output: one line per
 * diagnostic, tab-separated: kind, code, file name, start, preferred position, end,
 * message (line breaks replaced by spaces); then {@code OK} or {@code FAILED}.
 */
public class DiagDump {
    public static void main(String[] args) throws Exception {
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        DiagnosticCollector<JavaFileObject> diags = new DiagnosticCollector<>();
        StandardJavaFileManager fm =
                compiler.getStandardFileManager(diags, null, StandardCharsets.UTF_8);
        List<File> files = new ArrayList<>();
        List<String> options = new ArrayList<>(
                List.of("--release", "17", "-encoding", "UTF-8", "-Xlint:none", "-proc:none", "-d", args[0]));
        for (int i = 1; i < args.length; i++) {
            if (args[i].startsWith("-")) {
                options.add(args[i]);
            } else {
                files.add(new File(args[i]));
            }
        }
        boolean ok = compiler
                .getTask(null, fm, diags, options, null, fm.getJavaFileObjectsFromFiles(files))
                .call();
        for (Diagnostic<? extends JavaFileObject> d : diags.getDiagnostics()) {
            String file = d.getSource() == null ? "-" : new File(d.getSource().toUri()).getName();
            System.out.println(d.getKind() + "\t" + d.getCode() + "\t" + file + "\t"
                    + d.getStartPosition() + "\t" + d.getPosition() + "\t" + d.getEndPosition()
                    + "\t" + d.getMessage(null).replace('\n', ' ').replace('\r', ' '));
        }
        System.out.println(ok ? "OK" : "FAILED");
    }
}
