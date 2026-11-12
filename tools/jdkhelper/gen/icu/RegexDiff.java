package jdkhelper;

import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.TreeMap;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The regex differential check of the JVM helper ({@code docs/DEOBF.md} §3.6, P9;
 * {@code gen/icu_regex_check.sh}): random patterns and inputs, those {@link Regex} accepts
 * (its subset and its static bounds) answered by OpenJDK's engine over the helper's budgeted
 * input and by ICU4C ({@code icu_regex.c}, run as a child), compared on what the helper's
 * answers are made of: whether the whole input matches, and, for a pattern that cannot match
 * the empty string, every match of the find loop with the span of each group outside a
 * quantifier. Then the deep cases: patterns at the largest input the stack bounds accept, so
 * that ICU's backtrack stack is checked where the bounds allow the most.
 *
 * <pre>
 *   java -cp &lt;helper classes&gt;:&lt;this&gt; jdkhelper.RegexDiff &lt;icu_regex&gt; &lt;cases&gt; &lt;seed&gt; [time limit]
 * </pre>
 *
 * Prints a summary as JSON on standard output: the cases, how many the helper accepted and
 * compared, the refusals by reason, and the first differences; exits with status 1 when there
 * is a difference.
 */
public final class RegexDiff {
    private RegexDiff() {}

    private static final String LITERALS = "abc";
    private static final String PUNCT = " !\"#%&',-/:;<=>@_`~";
    private static final String QUOTED = "().*+?[]{}|^$\\:-&#";
    private static final String CLASS_PUNCT = "!#%,/;<=>@_~:";

    private static Random rnd;

    private static char pick(String s) {
        return s.charAt(rnd.nextInt(s.length()));
    }

    private static String alternation(int depth) {
        StringBuilder b = new StringBuilder(sequence(depth));
        int alts = rnd.nextInt(10) < 7 ? 0 : 1 + rnd.nextInt(2);
        for (int i = 0; i < alts; i++) {
            b.append('|').append(sequence(depth));
        }
        return b.toString();
    }

    private static String sequence(int depth) {
        StringBuilder b = new StringBuilder();
        int atoms = rnd.nextInt(depth == 0 ? 5 : 4);
        for (int i = 0; i < atoms; i++) {
            b.append(atom(depth));
            if (rnd.nextInt(10) < 4) {
                b.append(quantifier());
            }
        }
        return b.toString();
    }

    private static String atom(int depth) {
        int k = rnd.nextInt(100);
        if (k < 40) {
            return String.valueOf(pick(LITERALS));
        } else if (k < 46) {
            return String.valueOf(pick(PUNCT));
        } else if (k < 52) {
            return "\\" + pick(QUOTED);
        } else if (k < 68) {
            return bracket();
        } else if (k < 88 && depth < 4) {
            return (rnd.nextBoolean() ? "(" : "(?:") + alternation(depth + 1) + ")";
        } else if (k < 94) {
            return rnd.nextBoolean() ? "^" : "$";
        } else {
            return String.valueOf(pick(LITERALS));
        }
    }

    private static String bracket() {
        if (rnd.nextInt(20) == 0) {
            // What ICU reads as a POSIX class and OpenJDK as a set of characters.
            String[] names = {"digit", "alpha", "L", "a", "ab", ";"};
            return "[:" + names[rnd.nextInt(names.length)] + ":]";
        }
        StringBuilder b = new StringBuilder("[");
        int items = 1 + rnd.nextInt(3);
        for (int i = 0; i < items; i++) {
            int k = rnd.nextInt(10);
            if (k < 5) {
                b.append(pick(LITERALS));
            } else if (k < 7) {
                char lo = pick(LITERALS);
                char hi = (char) (lo + rnd.nextInt('c' - lo + 1));
                b.append(lo).append('-').append(hi);
            } else if (k < 9) {
                b.append(pick(CLASS_PUNCT));
            } else {
                b.append('\\').append(pick(QUOTED));
            }
        }
        return b.append(']').toString();
    }

    private static String quantifier() {
        String q;
        switch (rnd.nextInt(6)) {
            case 0:
                q = "*";
                break;
            case 1:
                q = "+";
                break;
            case 2:
                q = "?";
                break;
            case 3:
                q = "{" + rnd.nextInt(3) + "}";
                break;
            case 4:
                q = "{" + rnd.nextInt(3) + ",}";
                break;
            default: {
                int n = rnd.nextInt(3);
                q = "{" + n + "," + (n + rnd.nextInt(3)) + "}";
            }
        }
        return rnd.nextInt(4) == 0 ? q + "?" : q;
    }

    private static String input(String pattern) {
        StringBuilder alphabet = new StringBuilder(LITERALS);
        for (int i = 0; i < pattern.length(); i++) {
            char c = pattern.charAt(i);
            if (PUNCT.indexOf(c) >= 0 || QUOTED.indexOf(c) >= 0) {
                alphabet.append(c);
            }
        }
        StringBuilder b = new StringBuilder();
        int n = rnd.nextInt(11);
        for (int i = 0; i < n; i++) {
            b.append(pick(alphabet.toString()));
        }
        return b.toString();
    }

    /** One case the helper accepted, with OpenJDK's answer in the harness's notation. */
    private static final class Case {
        final String pattern;
        final String input;
        final String java;

        Case(String pattern, String input, String java) {
            this.pattern = pattern;
            this.input = input;
            this.java = java;
        }
    }

    private static final Map<String, Integer> refused = new TreeMap<>();

    private static void refuse(String reason) {
        String key = reason.replaceAll("[0-9]+", "N").replaceAll("`.`", "`c`");
        refused.merge(key, 1, Integer::sum);
    }

    /** OpenJDK's answer for {@code p} over {@code in}, or null when the helper refuses it. */
    private static String java(String p, String in) {
        Regex.Shape s;
        try {
            s = Regex.shape(p);
            s.checkStacks(in.length());
        } catch (Wire.Refusal e) {
            refuse(e.getMessage());
            return null;
        }
        try {
            Pattern c = Pattern.compile(p);
            StringBuilder b = new StringBuilder();
            b.append(c.matcher(new Regex.Budgeted(in, Regex.BUDGET)).matches() ? "1" : "0").append(" |");
            if (!s.matchesEmpty) {
                Matcher m = c.matcher(new Regex.Budgeted(in, Regex.BUDGET));
                while (m.find()) {
                    b.append(' ').append(m.start()).append(',').append(m.end());
                    for (int g = 1; g <= m.groupCount(); g++) {
                        b.append(',').append(m.start(g)).append(',').append(m.end(g));
                    }
                }
            }
            return b.append(" | ok").toString();
        } catch (Regex.BudgetExceeded e) {
            refuse("budget");
            return null;
        }
    }

    /** ICU's answer in the same form: the groups of a quantifier, and the finds of a pattern that can match empty, dropped. */
    private static String icu(String line, String p) {
        if (line.startsWith("!")) {
            return line;
        }
        Regex.Shape s;
        try {
            s = Regex.shape(p);
        } catch (Wire.Refusal e) {
            throw new IllegalStateException(e);
        }
        String[] parts = line.split(" \\| ", -1);
        if (parts.length != 3) {
            return line;
        }
        String matches = parts[0].trim();
        StringBuilder b = new StringBuilder(matches).append(" |");
        if (!s.matchesEmpty) {
            for (String f : parts[1].trim().split(" ")) {
                if (!f.isEmpty()) {
                    b.append(' ').append(f);
                }
            }
        }
        return b.append(" | ").append(parts[2].trim()).toString();
    }

    /** Masks the spans of the quantified groups in a find list ({@code s,e,g1s,g1e,..}). */
    private static String mask(String answer, Regex.Shape s) {
        if (s.quantified.isEmpty()) {
            return answer;
        }
        String[] parts = answer.split(" \\| ", -1);
        if (parts.length != 3) {
            return answer;
        }
        StringBuilder b = new StringBuilder(parts[0]).append(" |");
        for (String f : parts[1].trim().split(" ")) {
            if (f.isEmpty()) {
                continue;
            }
            String[] xs = f.split(",");
            for (int g : s.quantified) {
                if (2 * g + 1 < xs.length) {
                    xs[2 * g] = "q";
                    xs[2 * g + 1] = "q";
                }
            }
            b.append(' ').append(String.join(",", xs));
        }
        return b.append(" | ").append(parts[2]).toString();
    }

    /** The deep cases: each template at the largest input the bounds accept. */
    private static List<String[]> deep() {
        List<String[]> out = new ArrayList<>();
        String[][] templates = {
            {"(?:a|b)*c", "ab", "c"},
            {"(a|b)*c", "ab", "c"},
            {"(?:ab|cd)*e", "abcd", "e"},
            {"(a|b)+?c", "ab", "c"},
            {"(?:a(b|c))*d", "abac", "d"},
            {"([a-c]+),([a-c]+)", "abc", ",c"},
            {"(?:(?:(?:a|b)))*c", "ab", "c"},
            {"(?:a|b){0,1000}c", "ab", "c"},
            {"[a-c]*d", "abc", "d"},
            {"(a)(b)(c)(?:a|b|c)*d", "abc", "d"},
            {"(?:(?:(b)+)+)+c", "b", "c"},
            {"(?:(?:(b)+?)+)*c", "b", "c"},
            {"(?:(?:(b)|(c))(?:(b)|(c))?)+d", "bc", "d"},
        };
        for (int g = 1; g <= 12; g++) {
            out.add(deepest("(".repeat(g) + "b" + ")".repeat(g) + "*c", "b", "c"));
            out.add(deepest("(".repeat(g) + "b|a" + ")".repeat(g) + "*c", "ab", "c"));
            out.add(deepest("(?:" + "(".repeat(g) + "b" + ")".repeat(g) + ")+c", "b", "c"));
            out.add(deepest("(?:" + "(?:".repeat(g) + "a|b" + ")".repeat(g) + ")*c", "ab", "c"));
            // An empty first alternative keeps ICU's backtrack frame for the second one.
            out.add(deepest("(?:" + "(?:|(b))".repeat(g) + "d)+e", "d", "e"));
        }
        for (String[] t : templates) {
            out.add(deepest(t[0], t[1], t[2]));
        }
        return out;
    }

    private static String[] deepest(String p, String unit, String tail) {
        Regex.Shape s;
        try {
            s = Regex.shape(p);
        } catch (Wire.Refusal e) {
            throw new IllegalStateException(p + ": " + e.getMessage());
        }
        int lo = 0;
        int hi = Regex.MAX_INPUT;
        while (lo < hi) {
            int mid = (lo + hi + 1) >>> 1;
            try {
                s.checkStacks(mid);
                lo = mid;
            } catch (Wire.Refusal e) {
                hi = mid - 1;
            }
        }
        int reps = Math.max(0, (lo - tail.length()) / unit.length());
        return new String[] {p, unit.repeat(reps) + tail};
    }

    public static void main(String[] args) throws Exception {
        String harness = args[0];
        int cases = Integer.parseInt(args[1]);
        long seed = Long.parseLong(args[2]);
        String limit = args.length > 3 ? args[3] : "5000";
        rnd = new Random(seed);
        List<Case> accepted = new ArrayList<>();
        int generated = 0;
        while (generated < cases) {
            String p = alternation(0);
            for (int i = 0; i < 4 && generated < cases; i++, generated++) {
                String in = input(p);
                String j = java(p, in);
                if (j != null) {
                    accepted.add(new Case(p, in, j));
                }
            }
        }
        int deepCases = 0;
        for (String[] d : deep()) {
            String j = java(d[0], d[1]);
            if (j != null) {
                accepted.add(new Case(d[0], d[1], j));
                deepCases++;
            }
        }
        Process icu = new ProcessBuilder(harness, limit).redirectError(ProcessBuilder.Redirect.INHERIT).start();
        Thread feeder = new Thread(() -> {
            try (Writer w = new BufferedWriter(new OutputStreamWriter(icu.getOutputStream(), StandardCharsets.US_ASCII))) {
                for (Case c : accepted) {
                    w.write(c.pattern);
                    w.write('\t');
                    w.write(c.input);
                    w.write('\n');
                }
            } catch (IOException e) {
                throw new IllegalStateException(e);
            }
        });
        feeder.start();
        List<String> diffs = new ArrayList<>();
        int differences = 0;
        try (BufferedReader r = new BufferedReader(new InputStreamReader(icu.getInputStream(), StandardCharsets.US_ASCII))) {
            for (Case c : accepted) {
                String line = r.readLine();
                if (line == null) {
                    throw new IllegalStateException("the ICU harness stopped early");
                }
                Regex.Shape s = Regex.shape(c.pattern);
                String want = mask(c.java, s);
                String got = mask(icu(line, c.pattern), s);
                if (!want.equals(got)) {
                    differences++;
                    if (diffs.size() < 20) {
                        String in = c.input.length() > 40 ? c.input.substring(0, 20) + "..(" + c.input.length() + ")" : c.input;
                        diffs.add("pattern " + c.pattern + " input \"" + in + "\": OpenJDK " + abbreviate(want)
                                + ", ICU " + abbreviate(got));
                    }
                }
            }
        }
        feeder.join();
        int status = icu.waitFor();
        StringBuilder out = new StringBuilder("{\n");
        out.append("  \"seed\": ").append(seed).append(",\n");
        out.append("  \"generated\": ").append(generated).append(",\n");
        out.append("  \"compared\": ").append(accepted.size()).append(",\n");
        out.append("  \"deep\": ").append(deepCases).append(",\n");
        out.append("  \"differences\": ").append(differences).append(",\n");
        out.append("  \"refused\": ").append(Json.write(new java.util.LinkedHashMap<String, Object>(refusedAsLongs()))).append(",\n");
        List<Object> ds = new ArrayList<>(diffs);
        out.append("  \"first\": ").append(Json.write(ds)).append("\n}");
        System.out.println(out);
        System.exit(differences == 0 && status == 0 ? 0 : 1);
    }

    private static Map<String, Object> refusedAsLongs() {
        Map<String, Object> m = new TreeMap<>();
        for (Map.Entry<String, Integer> e : refused.entrySet()) {
            m.put(e.getKey(), (long) e.getValue());
        }
        return m;
    }

    private static String abbreviate(String s) {
        return s.length() > 200 ? s.substring(0, 200) + ".." : s;
    }
}
