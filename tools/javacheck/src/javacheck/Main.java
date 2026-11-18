package javacheck;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;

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
 * java -cp tools/javacheck/build/classes javacheck.Main serve
 * </pre>
 *
 * The input is a file, or standard input when the path is {@code -}. Exit status: 0 when the
 * command ran (javac errors and execution differences are results, not failures), 1 for input
 * that cannot be read or has the wrong shape, 2 for a usage error, 3 for a failed self-test or
 * an internal error.
 *
 * <p>{@code serve} runs parse, compile, exec and probe requests one after another in this JVM
 * (README.md, "serve"); each answers what the one-shot command would have printed and exited
 * with.
 */
public final class Main {
    private Main() {}

    static final String USAGE = "usage: javacheck parse|compile|exec|probe <input.json|-> [-o output.json]\n"
            + "       javacheck version | self-test | serve";

    /** The commands {@code serve} runs: those that read one input and write one result. */
    static final List<String> SERVED = List.of("parse", "compile", "exec", "probe");

    /**
     * Where a child JVM ({@code exec}'s and {@code probe}'s) writes its standard error: this
     * process's own standard error for a one-shot command; under {@code serve}, the request's
     * standard error file, set for the request and reset after it.
     */
    static volatile ProcessBuilder.Redirect childStderr = ProcessBuilder.Redirect.INHERIT;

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
        if (args.length == 1 && args[0].equals("serve")) {
            System.exit(serve());
        }
        System.exit(execute(args));
    }

    /**
     * Runs one command line and returns its exit status, reporting failures on {@code
     * System.err} as the one-shot command does.
     */
    static int execute(String[] args) {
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
        System.out.flush();
        System.err.flush();
        return status;
    }

    // ---------------------------------------------------------------------------------------
    // serve

    /**
     * The {@code serve} command: reads one request per line from standard input, {@code
     * {"command": .., "input": .., "stdout": .., "stderr": ..}}, runs {@code javacheck <command>
     * <input>} with standard output written to the file {@code stdout} (truncated) and standard
     * error appended to the file {@code stderr}, its child JVMs' standard error included, and
     * answers one line {@code {"status": <exit status>}} on standard output once both files are
     * complete. Nothing else is written to standard output. The end of standard input ends the
     * process at once, a request in progress included, so a server never outlives the process
     * that feeds it. After an internal error (status 3) the server answers and exits: the
     * failure may have left this JVM in a state no later request should see.
     */
    private static int serve() {
        PrintStream protocol = new PrintStream(new FileOutputStream(FileDescriptor.out), true,
                StandardCharsets.UTF_8);
        PrintStream serverErr = System.err;
        Charset outCharset = consoleCharset("stdout.encoding");
        Charset errCharset = consoleCharset("stderr.encoding");
        // Only the protocol reaches the real standard output, and only requests the real
        // standard input.
        System.setOut(serverErr);
        BlockingQueue<String> requests = new LinkedBlockingQueue<>();
        InputStream stdin = new FileInputStream(FileDescriptor.in);
        System.setIn(InputStream.nullInputStream());
        Thread reader = new Thread(() -> {
            try (BufferedReader r = new BufferedReader(new InputStreamReader(stdin, StandardCharsets.UTF_8))) {
                String line;
                while ((line = r.readLine()) != null) {
                    requests.add(line);
                }
            } catch (Throwable e) {
                // The feeding process is gone, or this thread cannot read it any more (an
                // OutOfMemoryError): either way no request can come.
            } finally {
                // End now, even in the middle of a request, so that a server never outlives
                // its feeder. A child JVM still running stops by itself once its standard
                // input closes.
                Runtime.getRuntime().halt(0);
            }
        }, "javacheck-serve-requests");
        reader.setDaemon(true);
        reader.start();
        protocol.println("{\"ready\":true}");
        while (true) {
            String next;
            try {
                next = requests.take();
            } catch (InterruptedException e) {
                // Nothing interrupts this thread; take the next request.
                continue;
            }
            Map<String, Object> answer = new LinkedHashMap<>();
            int status = -1;
            try {
                Map<String, Object> req = Json.object(Json.parse(next), "a request");
                String command = Json.string(Json.required(req, "command", "a request"), "command");
                String input = Json.string(Json.required(req, "input", "a request"), "input");
                String stdout = Json.string(Json.required(req, "stdout", "a request"), "stdout");
                String stderr = Json.string(Json.required(req, "stderr", "a request"), "stderr");
                if (!SERVED.contains(command) || input.equals("-")) {
                    throw new Json.ShapeException("serve runs " + SERVED + " on an input file, not " + command
                            + " on " + input);
                }
                status = serveOne(command, input, stdout, stderr, outCharset, errCharset, serverErr);
                answer.put("status", (long) status);
            } catch (Json.ParseException | Json.ShapeException | IOException e) {
                answer.put("error", "bad request: " + e.getMessage());
            }
            protocol.println(Json.write(answer));
            if (status == 3) {
                return 3;
            }
        }
    }

    /** One request of {@link #serve}: the command run with its standard streams on the two files. */
    private static int serveOne(String command, String input, String stdout, String stderr, Charset outCharset,
            Charset errCharset, PrintStream serverErr) throws IOException {
        // A request starts with the state a fresh process has: no pending interrupt, and the
        // streams of its own.
        Thread.interrupted();
        try (PrintStream out = new PrintStream(new FileOutputStream(stdout, false), false, outCharset);
                PrintStream err = new PrintStream(new FileOutputStream(stderr, true), true, errCharset)) {
            System.setOut(out);
            System.setErr(err);
            childStderr = ProcessBuilder.Redirect.appendTo(new File(stderr));
            try {
                return execute(new String[] {command, input});
            } finally {
                childStderr = ProcessBuilder.Redirect.INHERIT;
                System.setOut(serverErr);
                System.setErr(serverErr);
                out.flush();
                err.flush();
            }
        }
    }

    /**
     * The charset of {@code System.out} or {@code System.err} of a one-shot run: the {@code
     * stdout.encoding} or {@code stderr.encoding} property (JDK 19 and later), else the {@code
     * sun.} one, else the default charset (JDK 17 and 18).
     */
    private static Charset consoleCharset(String property) {
        String name = System.getProperty(property);
        if (name == null) {
            name = System.getProperty("sun." + property);
        }
        if (name != null) {
            try {
                return Charset.forName(name);
            } catch (IllegalArgumentException e) {
                // As the JDK does for an unsupported name.
            }
        }
        return Charset.defaultCharset();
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
