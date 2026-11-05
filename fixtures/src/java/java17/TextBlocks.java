package fx.java.java17;

/**
 * Text blocks: indentation stripping, trailing spaces, escapes, line continuation, quotes,
 * non-ASCII content, and text blocks combined with values at run time.
 */
public final class TextBlocks {

    private TextBlocks() {
    }

    /** Incidental indentation is stripped; the closing delimiter sets the margin. */
    public static String poem() {
        return """
            Roses are red,
              violets are blue,
            text blocks are strings
            and so are you.
            """;
    }

    /** Escapes: newline, tab, the space escape, a line continuation, quotes and backslash. */
    public static String escapes() {
        return """
            tab:\there
            kept trailing:\s\s
            joined \
            line
            "quoted" and \"""triple\""" and \\ back
            unicode: é é ∑ 😀
            """;
    }

    /** A text block without a final newline, used as a format string. */
    public static String json(String name, int age) {
        String template = """
            {
              "name": "%s",
              "age": %d
            }""";
        return String.format(template, name, age);
    }

    /** A text block concatenated with run-time values. */
    public static String sql(String table, int limit) {
        return """
            SELECT *
            FROM\s""" + table + """

            LIMIT\s""" + limit;
    }

    public static int lineCount(int extra) {
        return poem().split("\n").length + escapes().split("\n").length + extra;
    }

    /** A text block and the equivalent literal are the same constant. */
    public static boolean sameAsLiteral() {
        String block = """
            a
            b""";
        return block == "a\nb" && block.equals("a\n" + "b");
    }
}
