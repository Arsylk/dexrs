package jdkhelper;

import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The JVM helper of dexrs's {@code string-decrypt} ({@code docs/DEOBF.md} §3.4): evaluates
 * whitelisted JDK members on constant values for the deobfuscation stage, one persistent
 * process per run, over length-prefixed JSON frames ({@link Server}).
 *
 * <pre>
 *   java -cp &lt;classes&gt; jdkhelper.Main serve       the frame loop on standard input and output
 *   java -cp &lt;classes&gt; jdkhelper.Main version     the hello object, as JSON
 *   java -cp &lt;classes&gt; jdkhelper.Main self-test   every check, as JSON; status 1 when one fails
 *   java -cp &lt;classes&gt; jdkhelper.Main whitelist   the table with its API levels and sources
 * </pre>
 *
 * A usage error exits with status 2. Over {@code java.base} only.
 */
public final class Main {
    private Main() {}

    /** The helper's version: the client refuses another ({@code HELPER_VERSION} in dexrs). */
    static final String VERSION = "1";
    /** The protocol of the frames ({@code HELPER_PROTOCOL} in dexrs). */
    static final int PROTOCOL = 1;
    /** The Protocol v2 stateful session version ({@code HELPER_SESSION_PROTOCOL} in dexrs). */
    static final int SESSION_PROTOCOL = 2;

    /** The handshake's answer: what the helper is and the JDK it runs on. */
    static Map<String, Object> hello() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("helper", "dexrs-jdkhelper");
        m.put("version", VERSION);
        m.put("protocol", (long) PROTOCOL);
        m.put("session_protocol", (long) SESSION_PROTOCOL);
        m.put("vendor", System.getProperty("java.vendor"));
        m.put("jdk", System.getProperty("java.version"));
        m.put("unicode", Unicode.jdkUnicode());
        return m;
    }

    /**
     * Runs a command.
     *
     * @param args the command
     * @throws Exception when standard output cannot be written
     */
    public static void main(String[] args) throws Exception {
        PrintStream out = new PrintStream(System.out, true, StandardCharsets.UTF_8);
        String cmd = args.length == 1 ? args[0] : "";
        switch (cmd) {
            case "serve":
                serve();
                return;
            case "version":
                out.println(Json.write(hello()));
                return;
            case "self-test": {
                // On a thread like the serve loop's, whose stack the regex bounds rely on.
                SelfTest.Result[] result = new SelfTest.Result[1];
                onServeStack(() -> {
                    SelfTest.Result r = SelfTest.run(true);
                    SessionStore.runSelfTests(r);
                    result[0] = r;
                });
                SelfTest.Result r = result[0];
                Map<String, Object> m = new LinkedHashMap<>();
                m.put("passed", (long) r.passed);
                m.put("failed", r.failed);
                out.print(Json.pretty(m));
                out.flush();
                System.exit(r.failed.isEmpty() ? 0 : 1);
                return;
            }
            case "whitelist":
                out.print(Json.pretty(whitelist()));
                return;
            default:
                System.err.println("usage: jdkhelper.Main serve|version|self-test|whitelist");
                System.exit(2);
        }
    }

    /** The stack of the thread that serves frames: what {@link Regex#MAX_FRAMES} is half of. */
    static final long SERVE_STACK = 1L << 29;

    /** A task that may throw. */
    interface Task {
        void run() throws Exception;
    }

    /**
     * Runs {@code task} on a thread with a {@link #SERVE_STACK} stack (so that a regex within
     * {@link Regex}'s bounds never overflows it; the self-test checks the deepest one); an error
     * ends the process with a non-zero status, never a reply: 3 for a frame that cannot be
     * read, 70 for anything else.
     */
    static void onServeStack(Task task) throws InterruptedException {
        Throwable[] failure = new Throwable[1];
        Thread t = new Thread(null, () -> {
            try {
                task.run();
            } catch (Throwable e) {
                failure[0] = e;
            }
        }, "jdkhelper", SERVE_STACK);
        t.start();
        t.join();
        if (failure[0] != null) {
            System.err.println("jdkhelper: " + failure[0]);
            System.err.flush();
            Runtime.getRuntime().halt(failure[0] instanceof Server.FrameException ? 3 : 70);
        }
    }

    /** The frame loop on standard input and output, on the serve thread. */
    private static void serve() throws InterruptedException {
        onServeStack(() -> Server.serve(System.in, System.out));
        System.exit(0);
    }

    private static Map<String, Object> whitelist() {
        List<Object> rows = new ArrayList<>();
        for (Whitelist.Row r : Whitelist.rows()) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("member", r.key());
            m.put("family", r.family.name());
            m.put("call", (r.use & Whitelist.CALL) != 0);
            m.put("build", (r.use & Whitelist.BUILD) != 0);
            m.put("session", (r.use & Whitelist.SESSION) != 0);
            m.put("since", (long) r.since);
            rows.add(m);
        }
        Map<String, Object> cites = new LinkedHashMap<>();
        for (Map.Entry<Whitelist.Family, String> e : Whitelist.CITES.entrySet()) {
            cites.put(e.getKey().name(), e.getValue());
        }
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("rows", rows);
        m.put("refused", new LinkedHashMap<String, Object>(Whitelist.REFUSED));
        m.put("sources", cites);
        return m;
    }
}
