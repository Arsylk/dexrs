package javacheck;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * javacheck: the oracle tooling of docs/DECOMPILE.md section 13 that needs a JDK but not the
 * decompiler. Every subcommand reads one JSON document and writes one; README.md specifies them.
 *
 * <pre>
 * java -cp tools/javacheck/build/classes javacheck.Main parse     input.json [-o output.json]
 * java -cp tools/javacheck/build/classes javacheck.Main compile   input.json [-o output.json]
 * java -cp tools/javacheck/build/classes javacheck.Main exec      input.json [-o output.json]
 * java -cp tools/javacheck/build/classes javacheck.Main probe     input.json [-o output.json]
 * java -cp tools/javacheck/build/classes javacheck.Main version
 * java -cp tools/javacheck/build/classes javacheck.Main self-test
 * </pre>
 *
 * The input is a file, or standard input when the path is {@code -}. Exit status: 0 when the
 * command ran (javac errors and execution differences are results, not failures), 1 for input
 * that cannot be read or has the wrong shape, 2 for a usage error, 3 for a failed self-test or
 * an internal error.
 */
public final class Main {
    private Main() {}

    static final String USAGE = "usage: javacheck parse|compile|exec|probe <input.json|-> [-o output.json]\n"
            + "       javacheck version | self-test";

    /** Input that cannot be used: bad JSON, a missing member, an unreadable file. */
    static final class InputException extends Exception {
        private static final long serialVersionUID = 1L;

        InputException(String message) {
            super(message);
        }

        InputException(String message, Throwable cause) {
            super(message, cause);
        }
    }

    /** A command line javacheck does not understand. */
    static final class UsageException extends Exception {
        private static final long serialVersionUID = 1L;

        UsageException(String message) {
            super(message);
        }
    }

    public static void main(String[] args) {
        int status;
        try {
            status = run(args);
        } catch (UsageException e) {
            System.err.println("javacheck: " + e.getMessage());
            System.err.println(USAGE);
            status = 2;
        } catch (InputException | Json.ShapeException e) {
            System.err.println("javacheck: " + e.getMessage());
            status = 1;
        } catch (Exception | Error e) {
            System.err.println("javacheck: internal error");
            e.printStackTrace();
            status = 3;
        }
        System.exit(status);
    }

    private static int run(String[] args) throws Exception {
        if (args.length == 0) {
            throw new UsageException("no command");
        }
        String command = args[0];
        if (!List.of("parse", "compile", "exec", "probe", "version", "self-test").contains(command)) {
            throw new UsageException("unknown command " + command);
        }
        if (command.equals("version") || command.equals("self-test")) {
            if (args.length != 1) {
                throw new UsageException(command + " takes no arguments");
            }
            if (command.equals("version")) {
                System.out.print(Json.pretty(version()));
                return 0;
            }
            return SelfTest.run() ? 0 : 3;
        }
        String input = null;
        String output = null;
        for (int i = 1; i < args.length; i++) {
            if (args[i].equals("-o")) {
                if (i + 1 >= args.length) {
                    throw new UsageException("-o needs a path");
                }
                output = args[++i];
            } else if (input == null) {
                input = args[i];
            } else {
                throw new UsageException("unexpected argument " + args[i]);
            }
        }
        if (input == null) {
            throw new UsageException(command + " needs an input path or -");
        }
        Map<String, Object> in = readInput(input);
        Map<String, Object> out;
        switch (command) {
            case "parse":
                out = Javac.parse(in);
                break;
            case "compile":
                out = Javac.compile(in);
                break;
            case "exec":
                out = Exec.run(in);
                break;
            case "probe":
                out = Probe.run(in);
                break;
            default:
                throw new UsageException("unknown command " + command);
        }
        writeOutput(out, output);
        return 0;
    }

    private static Map<String, Object> readInput(String path) throws InputException {
        String text;
        try {
            if (path.equals("-")) {
                InputStream in = System.in;
                text = new String(in.readAllBytes(), StandardCharsets.UTF_8);
            } else {
                text = Files.readString(Paths.get(path), StandardCharsets.UTF_8);
            }
        } catch (IOException e) {
            throw new InputException("cannot read " + path + ": " + e.getMessage(), e);
        }
        try {
            return Json.object(Json.parse(text), "the input");
        } catch (Json.ParseException e) {
            throw new InputException(path + ": " + e.getMessage(), e);
        }
    }

    /** Writes the result as indented JSON to standard output or, through a temporary file, to {@code path}. */
    private static void writeOutput(Map<String, Object> out, String path) throws InputException {
        String text = Json.pretty(out);
        if (path == null) {
            System.out.print(text);
            System.out.flush();
            return;
        }
        Path target = Paths.get(path).toAbsolutePath();
        try {
            Path tmp = Files.createTempFile(target.getParent(), ".javacheck-", ".json");
            try {
                Files.writeString(tmp, text, StandardCharsets.UTF_8);
                Files.move(tmp, target, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
            } finally {
                Files.deleteIfExists(tmp);
            }
        } catch (IOException e) {
            throw new InputException("cannot write " + path + ": " + e.getMessage(), e);
        }
    }

    /** The running JDK: what every result reports under "java". */
    static Map<String, Object> version() {
        Map<String, Object> v = new LinkedHashMap<>();
        v.put("version", Runtime.version().toString());
        v.put("feature", (long) Runtime.version().feature());
        v.put("vendor", System.getProperty("java.vendor"));
        v.put("vm", System.getProperty("java.vm.name"));
        v.put("home", System.getProperty("java.home"));
        return v;
    }
}
