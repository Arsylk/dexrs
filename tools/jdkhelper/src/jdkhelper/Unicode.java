package jdkhelper;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/**
 * The Unicode rules of the table methods ({@code docs/DEOBF.md} §3.4, §3.6 P6, P8): which
 * Android releases implement a Unicode version the lists cover, and which code points each
 * method refuses.
 *
 * <p><b>The floor (P8).</b> The ICU and Unicode version of each release, read from
 * {@code external/icu4c} {@code common/unicode/uvernum.h} and {@code uchar.h} (tags up to
 * android-4.4) and {@code external/icu} {@code icu4c/source/common/unicode/uvernum.h} and
 * {@code uchar.h} (from android-5.0.0_r1) at the first tag of each API level, is
 * {@link #ICU_BY_API}. API 9 and 10 implement Unicode 5.2 (ICU 4.4.1); API 11 to 13
 * (Honeycomb) have no source tag; API 14 (android-4.0.1_r1, ICU 4.6) is the first release
 * that implements Unicode 6.0, and every later one implements a later version. libcore's
 * {@code Character} sends the table methods to ICU at every tag from 14 on, apart from ASCII
 * and Latin-1 fast paths that agree with the UCD and the hard-coded whitespace lists below.
 * From API 29 ICU is part of an updatable module, so a release may run a newer ICU than its
 * tag; the lists span every UCD version from 6.0.0 to {@link UcdData#LAST}, so any version in
 * that span answers alike.
 *
 * <p><b>What each method reads.</b> libcore's natives ({@code java_lang_Character.cpp},
 * {@code ojluni/src/main/native/Character.cpp}) call {@code u_isdigit}, {@code u_isalpha},
 * {@code u_isalnum}, {@code u_istitle}, {@code u_isdefined}, {@code u_charType},
 * {@code u_charDirection}, {@code u_digit}, {@code u_toupper}, {@code u_tolower},
 * {@code u_totitle}, {@code u_hasBinaryProperty(UCHAR_ALPHABETIC)}, {@code u_isWhitespace} and
 * {@code u_isJavaSpaceChar}: the general category, the bidi class, the decimal digit value,
 * the simple case mappings and Alphabetic, as OpenJDK's {@code CharacterData} does.
 * {@code isUpperCase} and {@code isLowerCase} call {@code u_isupper} and {@code u_islower}
 * (General_Category only, where OpenJDK adds Other_Uppercase and Other_Lowercase) and
 * {@code getNumericValue} calls {@code u_getNumericValue} (Unihan numeric values included):
 * those are refused ({@link Whitelist#REFUSED}). libcore's {@code isWhitespace} and
 * {@code isSpaceChar} test BMP code points against hard-coded lists that disagree with the
 * UCD at some tags: U+200B is whitespace and a space character at API 14 to 18, U+205F is
 * neither there, and U+180E is both from API 19 to 36; those three are refused.
 *
 * <p><b>Strings (P6, the helper's part).</b> libcore's {@code CaseMapper} sends the
 * languages {@code tr}, {@code az} and {@code lt} to ICU and {@code el} to ICU's
 * {@code el-Upper} transliterator; every other language maps a string without surrogates char
 * by char (U+0130 is sent to ICU, U+03A3 gets libcore's own final-sigma test) with
 * {@code Character.toLowerCase} or {@code toUpperCase} and its own table of uppercase
 * expansions, which {@code ucd_lists.py} compares with SpecialCasing.txt. OpenJDK tailors
 * {@code tr}, {@code az} and {@code lt} only. So a case conversion folds for any other
 * language than those four, on a string without surrogates, without U+0130 and U+03A3 when
 * lowercasing, and without a character of the lists.
 */
final class Unicode {
    private Unicode() {}

    /** The first API level whose table methods implement Unicode 6.0 or later (P8). */
    static final int FLOOR_API = 14;

    /** The highest API level whose release is known ({@link #ICU_BY_API}). */
    static final int KNOWN_API = 37;

    /** API level, ICU version, Unicode version, the tag they were read at. */
    static final String[][] ICU_BY_API = {
        {"9", "4.4.1", "5.2", "android-2.3_r1"},
        {"10", "4.4.1", "5.2", "android-2.3.3_r1"},
        {"14", "4.6", "6.0", "android-4.0.1_r1"},
        {"15", "4.6", "6.0", "android-4.0.3_r1"},
        {"16", "4.8.1.1", "6.0", "android-4.1.1_r1"},
        {"17", "4.8.1.1", "6.0", "android-4.2_r1"},
        {"18", "50.1.1", "6.2", "android-4.3_r1"},
        {"19", "51.1.0.1", "6.2", "android-4.4_r1"},
        {"20", "51.1.0.1", "6.2", "android-4.4w_r1"},
        {"21", "53.1.0.1", "6.3", "android-5.0.0_r1"},
        {"22", "53.1.0.1", "6.3", "android-5.1.0_r1"},
        {"23", "55.1", "7.0", "android-6.0.0_r1"},
        {"24", "56.1", "8.0", "android-7.0.0_r1"},
        {"25", "56.1", "8.0", "android-7.1.0_r1"},
        {"26", "58.2", "9.0", "android-8.0.0_r1"},
        {"27", "58.2", "9.0", "android-8.1.0_r1"},
        {"28", "60.2", "10.0", "android-9.0.0_r1"},
        {"29", "63.2", "11.0", "android-10.0.0_r1"},
        {"30", "66.1", "13.0", "android-11.0.0_r1"},
        {"31", "68.2", "13.0", "android-12.0.0_r1"},
        {"32", "68.2", "13.0", "android-12.1.0_r1"},
        {"33", "70.1", "14.0", "android-13.0.0_r1"},
        {"34", "72.1", "15.0", "android-14.0.0_r1"},
        {"35", "75.1", "15.1", "android-15.0.0_r1"},
        {"36", "76.1", "16.0", "android-16.0.0_r1"},
        {"37", "78.3", "17.0", "android-17.0.0_r1"},
    };

    /** The Unicode version of each JDK feature release the lists are known to cover. */
    private static final Map<Integer, String> JDK_UNICODE = new TreeMap<>(Map.ofEntries(
            Map.entry(17, "13.0"), Map.entry(18, "13.0"), Map.entry(19, "14.0"), Map.entry(20, "15.0"),
            Map.entry(21, "15.0"), Map.entry(22, "15.1"), Map.entry(23, "15.1"), Map.entry(24, "16.0"),
            Map.entry(25, "16.0"), Map.entry(26, "17.0")));

    /** Set while the self-test checks the answers a JDK the lists do not know gives. */
    private static volatile boolean unknownJdk;

    /**
     * The Unicode version of the running JDK, or null when it is not known to be covered: then
     * every table method is refused ({@link #checkRelease}), and the rest of the helper runs.
     */
    static String jdkUnicode() {
        return unknownJdk ? null : JDK_UNICODE.get(Runtime.version().feature());
    }

    /**
     * Runs {@code checks} as if the running JDK were a release {@link #JDK_UNICODE} does not
     * know, so that the self-test proves the next JDK still gets a helper. The helper answers one
     * request at a time, so nothing else sees the switch.
     */
    static synchronized void asIfUnknownJdk(Runnable checks) {
        boolean was = unknownJdk;
        unknownJdk = true;
        try {
            checks.run();
        } finally {
            unknownJdk = was;
        }
    }

    /** The code points libcore's hard-coded whitespace lists disagree on (see the class comment). */
    static final int[] LIBCORE_WHITESPACE = {0x180e, 0x200b, 0x205f};

    /** A sorted list of disjoint code point ranges. */
    static final class Ranges {
        final int[] lo;
        final int[] hi;

        Ranges(String[] chunks) {
            List<int[]> rs = new ArrayList<>();
            for (String chunk : chunks) {
                for (String part : chunk.trim().split(" ")) {
                    if (part.isEmpty()) {
                        continue;
                    }
                    int dash = part.indexOf('-');
                    int a = Integer.parseInt(dash < 0 ? part : part.substring(0, dash), 16);
                    int b = dash < 0 ? a : Integer.parseInt(part.substring(dash + 1), 16);
                    rs.add(new int[] {a, b});
                }
            }
            lo = new int[rs.size()];
            hi = new int[rs.size()];
            for (int i = 0; i < lo.length; i++) {
                lo[i] = rs.get(i)[0];
                hi[i] = rs.get(i)[1];
            }
        }

        boolean contains(int cp) {
            int i = Arrays.binarySearch(lo, cp);
            if (i >= 0) {
                return true;
            }
            int k = -i - 2;
            return k >= 0 && cp <= hi[k];
        }

        /** Whether the ranges are sorted, disjoint and inside the code space. */
        boolean wellFormed() {
            for (int i = 0; i < lo.length; i++) {
                if (lo[i] > hi[i] || hi[i] > 0x10ffff || lo[i] < 0 || i > 0 && lo[i] <= hi[i - 1]) {
                    return false;
                }
            }
            return true;
        }

        int count() {
            int n = 0;
            for (int i = 0; i < lo.length; i++) {
                n += hi[i] - lo[i] + 1;
            }
            return n;
        }
    }

    static final Ranges UNASSIGNED_6_0 = new Ranges(UcdData.UNASSIGNED_6_0);
    static final Ranges GC = new Ranges(UcdData.GC);
    static final Ranges BIDI = new Ranges(UcdData.BIDI);
    static final Ranges DIGIT = new Ranges(UcdData.DIGIT);
    static final Ranges UPPER = new Ranges(UcdData.UPPER);
    static final Ranges LOWER = new Ranges(UcdData.LOWER);
    static final Ranges TITLE = new Ranges(UcdData.TITLE);
    static final Ranges ALPHA = new Ranges(UcdData.ALPHA);
    static final Ranges SPECIAL_UPPER = new Ranges(UcdData.SPECIAL_UPPER);
    static final Ranges SPECIAL_LOWER = new Ranges(UcdData.SPECIAL_LOWER);

    /** The lists a Character method reads, by name. */
    static Ranges[] lists(String method) {
        switch (method) {
            case "isDigit": case "isLetter": case "isLetterOrDigit": case "isTitleCase":
            case "isDefined": case "getType": case "isJavaIdentifierStart":
            case "isJavaIdentifierPart": case "isWhitespace": case "isSpaceChar":
                return new Ranges[] {GC};
            case "isAlphabetic":
                return new Ranges[] {GC, ALPHA};
            case "getDirectionality":
                return new Ranges[] {GC, BIDI};
            case "digit":
                return new Ranges[] {GC, DIGIT};
            case "toUpperCase":
                return new Ranges[] {UPPER};
            case "toLowerCase":
                return new Ranges[] {LOWER};
            case "toTitleCase":
                return new Ranges[] {TITLE, UPPER};
            default:
                return null;
        }
    }

    /** Refuses unless the Unicode tables may be read for {@code api}: the floor and the known releases. */
    static void checkRelease(Exec.Api api) throws Wire.Refusal {
        if (api.min < FLOOR_API) {
            throw new Wire.Refusal("Unicode tables below API " + FLOOR_API + " are not Unicode 6.0 (§3.6 P8)");
        }
        if (api.max > KNOWN_API) {
            throw new Wire.Refusal("the Unicode version of API " + api.max + " is not known");
        }
        if (jdkUnicode() == null) {
            throw new Wire.Refusal("the helper JDK's Unicode version is not known to be within UCD "
                    + UcdData.FIRST + " to " + UcdData.LAST);
        }
    }

    /** Refuses code point {@code cp} for Character method {@code method}. */
    static void checkCodePoint(String method, int cp) throws Wire.Refusal {
        Ranges[] rs = lists(method);
        if (rs == null) {
            throw new Wire.Refusal("Character." + method + " has no Unicode list");
        }
        if (cp < 0 || cp > 0x10ffff) {
            throw new Wire.Refusal("not a code point");
        }
        if (UNASSIGNED_6_0.contains(cp)) {
            throw new Wire.Refusal(String.format("U+%04X is unassigned in Unicode 6.0", cp));
        }
        for (Ranges r : rs) {
            if (r.contains(cp)) {
                throw new Wire.Refusal(String.format(
                        "a property Character.%s reads of U+%04X changed between Unicode %s and %s",
                        method, cp, UcdData.FIRST, UcdData.LAST));
            }
        }
        if ((method.equals("isWhitespace") || method.equals("isSpaceChar"))
                && Arrays.binarySearch(LIBCORE_WHITESPACE, cp) >= 0) {
            throw new Wire.Refusal(String.format("libcore's %s disagrees with the UCD on U+%04X at some release", method, cp));
        }
    }

    /** Refuses string {@code s} for a case conversion ({@code upper} or lower) under {@code language}. */
    static void checkCase(String s, String language, boolean upper) throws Wire.Refusal {
        switch (language) {
            case "tr": case "az": case "lt": case "el":
                throw new Wire.Refusal("the locale `" + language + "` tailors case mapping (§3.5)");
            default:
                break;
        }
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (Character.isSurrogate(c)) {
                throw new Wire.Refusal("libcore sends a string with surrogates to ICU with its locale");
            }
            if (UNASSIGNED_6_0.contains(c)) {
                throw new Wire.Refusal(String.format("U+%04X is unassigned in Unicode 6.0", (int) c));
            }
            boolean changed = upper ? UPPER.contains(c) || SPECIAL_UPPER.contains(c)
                    : LOWER.contains(c) || SPECIAL_LOWER.contains(c) || c == 0x130 || c == 0x3a3;
            if (changed) {
                throw new Wire.Refusal(String.format("the case mapping of U+%04X differs between releases", (int) c));
            }
        }
    }

    /** Refuses string {@code s} for strip, stripLeading, stripTrailing and isBlank. */
    static void checkWhitespace(String s) throws Wire.Refusal {
        for (int i = 0; i < s.length(); ) {
            int cp = s.codePointAt(i);
            checkCodePoint("isWhitespace", cp);
            i += Character.charCount(cp);
        }
    }
}
