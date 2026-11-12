package jdkhelper;

import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The regex methods of {@code String} in the subset ICU4C (Android's engine from Gingerbread on,
 * libcore's {@code Pattern} documentation) and OpenJDK agree on ({@code docs/DEOBF.md} §3.4,
 * §3.6 P9), run over a character sequence that counts reads and refuses past
 * {@link #BUDGET}.
 *
 * <p><b>The subset.</b> Input, pattern and replacement are printable ASCII (U+0020 to U+007E).
 * The pattern uses only literal characters (letters, digits, space and
 * {@code !"#%&',-/:;<=>@_`~}), a backslash followed by a printable character that is neither a
 * letter nor a digit (a quoted character in both engines), bracket classes of letters, digits,
 * {@code !#%,/;<=>@_~}, quoted characters and ranges {@code a-z} (no negation, no nesting, no
 * {@code &&}, no unquoted space, quote, {@code :} or {@code -} outside a range, since ICU's set
 * syntax gives some of those a meaning: {@code [:digit:]} is a POSIX class there and a set of
 * five characters in OpenJDK), the quantifiers {@code * + ? {n} {n,} {n,m}} (n, m up to 1000),
 * each greedy or reluctant ({@code ?}), capturing and non-capturing ({@code (?:}) groups nested
 * at most {@link #MAX_NESTING} deep, alternation, and {@code ^} and {@code $} without flags; no
 * {@code .}, no predefined, POSIX or property class, no back reference, no inline flag. A
 * quantifier applies only to an atom that cannot match the empty string, and at most one
 * alternative of an alternation can match it: a loop over an empty match runs without reading
 * the input in OpenJDK (so the read budget does not bound it) and never ends in ICU when it is
 * reluctant and the match fails, and two empty alternatives in a row double the paths the
 * engine tries without a read. For {@code split}, {@code replaceAll} and {@code replaceFirst}
 * the pattern cannot match the empty string (the engines and libcore's {@code Splitter} differ
 * on empty matches). A replacement uses only {@code $d} (one digit naming a group of the
 * pattern, not followed by a digit) and backslash escapes, and every group it names stands
 * outside every quantifier and takes part in every match: libcore's
 * {@code Matcher.appendEvaluated} reads one digit and appends {@code "null"} for a group that
 * did not match below API 30, and OpenJDK reads as many digits as name a group and appends
 * nothing.
 *
 * <p><b>Sources (P9).</b> libcore's {@code String.matches}, {@code replaceAll},
 * {@code replaceFirst} and {@code split} are {@code Pattern.compile(regex)} over the input at
 * every tag from API 14 to 37 ({@link Whitelist#TAGS}); {@code Pattern.split} is Harmony's
 * {@code Splitter.split} up to API 23 (an empty input gives {@code [""]}, trailing empty
 * strings go only when the limit is 0) and OpenJDK's loop from API 24 (the zero-length leading
 * match it skips cannot occur in the subset); {@code Matcher.appendEvaluated} reads {@code $}
 * and one digit, appends {@code group(d)} (the text {@code "null"} for a group without a match
 * up to API 29, nothing from API 30) and drops a {@code $} before another character, and from
 * API 34 apps targeting 34 get OpenJDK's {@code appendExpandedReplacement}. The operators of the
 * subset are those of the ICU User Guide's "Regular Expressions" (unicode-org.github.io, read
 * 2026-11-12) with the meaning OpenJDK's {@code Pattern} gives them. libcore compiles a pattern
 * with {@code RegexPattern::compile} and {@code UREGEX_ERROR_ON_UNKNOWN_ESCAPES}, matches with
 * {@code RegexMatcher::matches} and {@code find} over a region of the whole input, and sets no
 * stack or time limit ({@code external/icu} {@code android_icu4j/libcore_bridge/src/native/}
 * {@code com_android_icu_util_regex_{Pattern,Matcher}Native.cpp} at android-14.0.0_r1);
 * {@code gen/icu_regex_check.sh} calls ICU4C the same way and compares it with this class on
 * random patterns and inputs of the subset and on the deepest patterns the bounds accept. ICU
 * is the engine from Gingerbread on (libcore's {@code Pattern} documentation). API 11 to 13
 * have no tag, so the floor is 14.
 *
 * <p><b>Bounds.</b> Every read of the input counts against {@link #BUDGET}; past it the call is
 * refused, the same way on every run. The other bounds are static, a function of the pattern's
 * shape and the input's length only, so a refusal never depends on the machine or the JIT. The
 * pattern is at most {@link #MAX_PATTERN} characters and {@link #MAX_NODES} engine nodes
 * ({@link Shape#nodes}); the input at most {@link #MAX_INPUT} characters. OpenJDK's engine
 * recurses once per node it passes, and since every loop iteration reads, it passes each node at
 * most once between two reads: its depth stays below (input length + 2) × nodes, which must stay
 * within {@link #MAX_FRAMES} (2^20 frames of at most 256 bytes, half of the serve thread's
 * 512 MiB stack; an interpreted frame of these methods measured 131 to 138 bytes on JDK 25, a
 * C1 or C2 frame less). The same argument bounds the work between two reads by the node count,
 * so a call makes at most (BUDGET + input length + 2) × nodes node visits. ICU's backtrack frame
 * has 2 slots, 3 per capture group and one per loop counter; it saves one at each quantifier
 * iteration and alternative it enters and keeps them until the match ends, and past 2,000,000
 * slots (its default limit) it reports {@code U_REGEX_STACK_OVERFLOW}, which libcore's
 * {@code MatcherNative} turns into a failed match. So (input length + 2) × (quantifiers +
 * alternatives + 1) × (2 + 3 × capture groups + 2 × quantifiers) must stay within
 * {@link #MAX_ICU_SLOTS}, about half the limit.
 */
final class Regex {
    private Regex() {}

    /** Character reads one call may make (the plugin's {@code BoundedRegex.BUDGET}). */
    static final int BUDGET = 2_000_000;
    /** The longest pattern compiled. */
    static final int MAX_PATTERN = 8192;
    /** The longest input matched. */
    static final int MAX_INPUT = 65536;
    /** The deepest group nesting. */
    static final int MAX_NESTING = 16;
    /** The most engine nodes a pattern may have ({@link Shape#nodes}). */
    static final int MAX_NODES = 1024;
    /** The bound on OpenJDK's recursion: (input length + 2) × nodes. */
    static final long MAX_FRAMES = 1L << 20;
    /** The bound on ICU's backtrack stack, in slots: half its default limit of 2,000,000. */
    static final long MAX_ICU_SLOTS = 1L << 20;
    /** The bound on the product of nested counted quantifiers' lowest counts. */
    static final long MAX_REPEAT = MAX_INPUT;
    /** The floor of the regex rows. */
    static final int FLOOR_API = 14;

    /** Thrown inside the engine when a call runs out of reads. */
    static final class BudgetExceeded extends RuntimeException {
        private static final long serialVersionUID = 1L;

        BudgetExceeded() {
            super("regex read budget exceeded", null, false, false);
        }
    }

    /** A view of a string that charges every {@code charAt} against a budget. */
    static final class Budgeted implements CharSequence {
        private final String s;
        private long left;

        Budgeted(String s, long budget) {
            this.s = s;
            this.left = budget;
        }

        @Override
        public int length() {
            return s.length();
        }

        @Override
        public char charAt(int index) {
            if (--left < 0) {
                throw new BudgetExceeded();
            }
            return s.charAt(index);
        }

        @Override
        public CharSequence subSequence(int start, int end) {
            return s.substring(start, end);
        }

        @Override
        public String toString() {
            return s;
        }
    }

    /**
     * A pattern of the subset: the groups, whether it can match the empty string, and the
     * counts the bounds read.
     */
    static final class Shape {
        /** The capturing groups. */
        int groups;
        boolean matchesEmpty;
        /** Groups that stand inside a quantifier, their own included. */
        final List<Integer> quantified = new ArrayList<>();
        /**
         * OpenJDK's nodes, counted high: one per literal, quoted character, class and anchor,
         * two per group (its head and tail) and per quantifier (a loop and its prologue, or a
         * {@code Curly} and its atom), one per {@code |} and per alternation (its join), and
         * four for the matcher's own (start, end, accept).
         */
        int nodes;
        /** The quantifiers. */
        int quantifiers;
        /** The {@code |} of every alternation. */
        int alternatives;

        /** Refuses an input of {@code n} characters whose match could outgrow an engine's stack. */
        void checkStacks(int n) throws Wire.Refusal {
            long frames = ((long) n + 2) * nodes;
            if (frames > MAX_FRAMES) {
                throw new Wire.Refusal("the pattern's " + nodes + " nodes over an input of " + n
                        + " characters could recurse past OpenJDK's stack bound");
            }
            long icu = ((long) n + 2) * ((long) quantifiers + alternatives + 1)
                    * (2L + 3L * groups + 2L * quantifiers);
            if (icu > MAX_ICU_SLOTS) {
                throw new Wire.Refusal("the pattern over an input of " + n
                        + " characters could overflow ICU's backtrack stack");
            }
        }
    }

    private static boolean printable(String s) {
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c < 0x20 || c > 0x7e) {
                return false;
            }
        }
        return true;
    }

    private static final String LITERAL_PUNCT = " !\"#%&',-/:;<=>@_`~";
    private static final String CLASS_PUNCT = "!#%,/;<=>@_~";

    private static boolean alnum(char c) {
        return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9';
    }

    /** Parses {@code p} as a pattern of the subset. */
    static Shape shape(String p) throws Wire.Refusal {
        if (p.length() > MAX_PATTERN) {
            throw new Wire.Refusal("the pattern is longer than " + MAX_PATTERN + " characters");
        }
        if (!printable(p)) {
            throw new Wire.Refusal("the pattern is not printable ASCII");
        }
        Parser r = new Parser(p);
        Shape s = new Shape();
        r.shape = s;
        int min = r.alternation(0);
        if (r.pos != p.length()) {
            throw new Wire.Refusal("`" + p.charAt(r.pos) + "` at " + r.pos + " is outside the regex subset");
        }
        s.groups = r.groups;
        s.matchesEmpty = min == 0;
        s.nodes += 4;
        if (s.nodes > MAX_NODES) {
            throw new Wire.Refusal("the pattern has more than " + MAX_NODES + " nodes");
        }
        return s;
    }

    private static final class Parser {
        final String p;
        int pos;
        int groups;
        Shape shape;

        Parser(String p) {
            this.p = p;
        }

        boolean at(char c) {
            return pos < p.length() && p.charAt(pos) == c;
        }

        Wire.Refusal outside(String what) {
            return new Wire.Refusal(what + " at " + pos + " is outside the regex subset");
        }

        /**
         * The largest product of the lowest counts of nested quantifiers in what
         * {@link #alternation} or {@link #sequence} read last.
         */
        long repeat;

        /** The shortest match of an alternation at nesting {@code depth}. */
        int alternation(int depth) throws Wire.Refusal {
            if (depth > MAX_NESTING) {
                throw outside("nesting deeper than " + MAX_NESTING);
            }
            int min = sequence(depth);
            long most = repeat;
            int empty = min == 0 ? 1 : 0;
            boolean branches = false;
            while (at('|')) {
                if (!branches) {
                    // The alternation's join.
                    shape.nodes++;
                    branches = true;
                }
                shape.nodes++;
                shape.alternatives++;
                int bar = pos++;
                int alt = sequence(depth);
                most = Math.max(most, repeat);
                if (alt == 0 && ++empty > 1) {
                    throw new Wire.Refusal("a second alternative that can match the empty string at "
                            + bar + " is outside the regex subset");
                }
                min = Math.min(min, alt);
            }
            repeat = most;
            return min;
        }

        /** The shortest match of a sequence at nesting {@code depth}. */
        int sequence(int depth) throws Wire.Refusal {
            int min = 0;
            long most = 1;
            while (pos < p.length() && !at('|') && !at(')')) {
                int groupsBefore = groups;
                int atomMin;
                long inner = 1;
                boolean anchor = false;
                char c = p.charAt(pos);
                if (c == '^' || c == '$') {
                    pos++;
                    atomMin = 0;
                    anchor = true;
                } else if (c == '(') {
                    pos++;
                    if (at('?')) {
                        if (pos + 1 < p.length() && p.charAt(pos + 1) == ':') {
                            pos += 2;
                        } else {
                            throw outside("a `(?` construct");
                        }
                    } else {
                        groups++;
                    }
                    // The group's head and tail.
                    shape.nodes++;
                    atomMin = alternation(depth + 1);
                    inner = repeat;
                    if (!at(')')) {
                        throw outside("an unclosed group");
                    }
                    pos++;
                } else if (c == '[') {
                    pos++;
                    bracket();
                    atomMin = 1;
                } else if (c == '\\') {
                    if (pos + 1 >= p.length() || alnum(p.charAt(pos + 1))) {
                        throw outside("a backslash escape other than a quoted punctuation character");
                    }
                    pos += 2;
                    atomMin = 1;
                } else if (alnum(c) || LITERAL_PUNCT.indexOf(c) >= 0) {
                    pos++;
                    atomMin = 1;
                } else {
                    throw outside("`" + c + "`");
                }
                shape.nodes++;
                int at = pos;
                int lowest = quantifier(anchor);
                if (lowest >= 0) {
                    if (atomMin == 0) {
                        throw new Wire.Refusal("a quantifier at " + at + " over an atom that can match "
                                + "the empty string is outside the regex subset");
                    }
                    shape.nodes += 2;
                    shape.quantifiers++;
                    for (int g = groupsBefore + 1; g <= groups; g++) {
                        shape.quantified.add(g);
                    }
                    inner *= Math.max(lowest, 1);
                    if (inner > MAX_REPEAT) {
                        throw new Wire.Refusal("nested quantifiers at " + at + " whose lowest counts multiply "
                                + "past " + MAX_REPEAT + " are outside the regex subset");
                    }
                    atomMin = (int) Math.min((long) atomMin * lowest, 1 << 20);
                }
                most = Math.max(most, inner);
                min = Math.min(min + atomMin, 1 << 20);
            }
            repeat = most;
            return min;
        }

        /** The quantifier's lowest count, -1 when there is none. */
        int quantifier(boolean anchor) throws Wire.Refusal {
            if (pos >= p.length()) {
                return -1;
            }
            char c = p.charAt(pos);
            int lowest;
            if (c == '*' || c == '?') {
                pos++;
                lowest = 0;
            } else if (c == '+') {
                pos++;
                lowest = 1;
            } else if (c == '{') {
                pos++;
                int n = count();
                int m = n;
                if (at(',')) {
                    pos++;
                    m = at('}') ? Integer.MAX_VALUE : count();
                }
                if (!at('}') || m < n) {
                    throw outside("a counted quantifier");
                }
                pos++;
                lowest = n;
            } else {
                return -1;
            }
            if (anchor) {
                throw outside("a quantified anchor");
            }
            if (at('?')) {
                pos++;
            }
            if (pos < p.length() && "*+?{".indexOf(p.charAt(pos)) >= 0) {
                throw outside("a second quantifier");
            }
            return lowest;
        }

        int count() throws Wire.Refusal {
            int start = pos;
            while (pos < p.length() && Character.isDigit(p.charAt(pos)) && pos - start < 4) {
                pos++;
            }
            if (pos == start) {
                throw outside("a counted quantifier");
            }
            int n = Integer.parseInt(p.substring(start, pos));
            if (n > 1000) {
                throw outside("a count above 1000");
            }
            return n;
        }

        void bracket() throws Wire.Refusal {
            int items = 0;
            while (true) {
                if (pos >= p.length()) {
                    throw outside("an unclosed class");
                }
                if (at(']')) {
                    if (items == 0) {
                        throw outside("an empty class");
                    }
                    pos++;
                    return;
                }
                int lo = classChar();
                if (at('-') && pos + 1 < p.length() && p.charAt(pos + 1) != ']') {
                    pos++;
                    int hi = classChar();
                    if (hi < lo) {
                        throw outside("a reversed range");
                    }
                }
                items++;
            }
        }

        int classChar() throws Wire.Refusal {
            char c = p.charAt(pos);
            if (c == '\\') {
                if (pos + 1 >= p.length() || alnum(p.charAt(pos + 1))) {
                    throw outside("a backslash escape in a class");
                }
                pos += 2;
                return p.charAt(pos - 1);
            }
            if (alnum(c) || CLASS_PUNCT.indexOf(c) >= 0) {
                pos++;
                return c;
            }
            throw outside("`" + c + "` in a class");
        }
    }

    /** Checks replacement {@code r} for a pattern of {@code s}; returns the groups it names. */
    static List<Integer> replacement(String r, Shape s) throws Wire.Refusal {
        if (!printable(r)) {
            throw new Wire.Refusal("the replacement is not printable ASCII");
        }
        List<Integer> named = new ArrayList<>();
        for (int i = 0; i < r.length(); i++) {
            char c = r.charAt(i);
            if (c == '\\') {
                if (++i >= r.length()) {
                    throw new Wire.Refusal("the replacement ends in a backslash");
                }
            } else if (c == '$') {
                if (i + 1 >= r.length() || !Character.isDigit(r.charAt(i + 1))) {
                    throw new Wire.Refusal("a `$` in the replacement that is not `$d`");
                }
                int g = r.charAt(++i) - '0';
                if (i + 1 < r.length() && Character.isDigit(r.charAt(i + 1))) {
                    throw new Wire.Refusal("`$d` followed by a digit");
                }
                if (g > s.groups) {
                    throw new Wire.Refusal("the replacement names group " + g + " of " + s.groups);
                }
                if (s.quantified.contains(g)) {
                    throw new Wire.Refusal("the replacement names group " + g + ", which is quantified");
                }
                named.add(g);
            }
        }
        return named;
    }

    /** Checks the input and the API range of every regex call. */
    private static void common(String input, Exec.Api api) throws Wire.Refusal {
        if (api.min < FLOOR_API) {
            throw new Wire.Refusal("regex folds from API " + FLOOR_API + " (§3.6 P9)");
        }
        if (input.length() > MAX_INPUT) {
            throw new Wire.Refusal("the input is longer than " + MAX_INPUT + " characters");
        }
        if (!printable(input)) {
            throw new Wire.Refusal("the input is not printable ASCII");
        }
    }

    static boolean matches(String input, String regex, Exec.Api api) throws Wire.Refusal {
        common(input, api);
        shape(regex).checkStacks(input.length());
        try {
            return Pattern.compile(regex).matcher(new Budgeted(input, BUDGET)).matches();
        } catch (BudgetExceeded e) {
            throw new Wire.Refusal(e.getMessage());
        }
    }

    static String replace(String input, String regex, String repl, boolean all, Exec.Api api)
            throws Wire.Refusal {
        common(input, api);
        Shape s = shape(regex);
        if (s.matchesEmpty) {
            throw new Wire.Refusal("the pattern can match the empty string");
        }
        s.checkStacks(input.length());
        List<Integer> named = replacement(repl, s);
        try {
            Matcher m = Pattern.compile(regex).matcher(new Budgeted(input, BUDGET));
            StringBuilder out = new StringBuilder();
            int last = 0;
            while (m.find()) {
                for (int g : named) {
                    if (m.group(g) == null) {
                        throw new Wire.Refusal("group " + g + " takes no part in a match");
                    }
                }
                out.append(input, last, m.start());
                for (int i = 0; i < repl.length(); i++) {
                    char c = repl.charAt(i);
                    if (c == '\\') {
                        out.append(repl.charAt(++i));
                    } else if (c == '$') {
                        out.append(m.group(repl.charAt(++i) - '0'));
                    } else {
                        out.append(c);
                    }
                }
                last = m.end();
                if (out.length() > Exec.MAX_SIZE) {
                    throw new Wire.Refusal("the result is longer than 2^22");
                }
                if (!all) {
                    break;
                }
            }
            out.append(input, last, input.length());
            if (out.length() > Exec.MAX_SIZE) {
                throw new Wire.Refusal("the result is longer than 2^22");
            }
            return out.toString();
        } catch (BudgetExceeded e) {
            throw new Wire.Refusal(e.getMessage());
        }
    }

    static String[] split(String input, String regex, int limit, Exec.Api api) throws Wire.Refusal {
        common(input, api);
        Shape s = shape(regex);
        if (s.matchesEmpty) {
            throw new Wire.Refusal("the pattern can match the empty string");
        }
        s.checkStacks(input.length());
        try {
            return Pattern.compile(regex).split(new Budgeted(input, BUDGET), limit);
        } catch (BudgetExceeded e) {
            throw new Wire.Refusal(e.getMessage());
        }
    }
}
