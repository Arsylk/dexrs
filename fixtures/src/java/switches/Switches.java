package fx.java.switches;

/** switch statements in every shape: packed, sparse, string, enum, fallthrough and degenerate. */
public class Switches {

    public enum Color {
        RED, GREEN, BLUE, ALPHA
    }

    /** Dense keys: packed-switch. */
    public static int packed(int x) {
        switch (x) {
            case 0:
                return 10;
            case 1:
                return 11;
            case 2:
                return 12;
            case 3:
                return 13;
            case 4:
                return 14;
            default:
                return -1;
        }
    }

    /** Dense keys starting below zero. */
    public static int packedNegative(int x) {
        switch (x) {
            case -3:
                return 1;
            case -2:
                return 2;
            case -1:
                return 3;
            case 0:
                return 4;
            case 1:
                return 5;
            case 2:
                return 6;
            default:
                return 0;
        }
    }

    /** Spread-out keys: sparse-switch. */
    public static int sparse(int x) {
        switch (x) {
            case -1000:
                return 1;
            case 1:
                return 2;
            case 100:
                return 3;
            case 1000:
                return 4;
            case 100000:
                return 5;
            case Integer.MAX_VALUE:
                return 6;
            default:
                return 0;
        }
    }

    /** Dense keys with gaps small enough to stay packed. */
    public static int packedWithHoles(int x) {
        switch (x) {
            case 10:
                return 1;
            case 12:
                return 2;
            case 13:
                return 3;
            case 16:
                return 4;
            default:
                return 0;
        }
    }

    /** String switch: hashCode lookup then equals; "Aa" and "BB" share a hash code. */
    public static int onString(String s) {
        switch (s) {
            case "":
                return 0;
            case "one":
                return 1;
            case "two":
                return 2;
            case "Aa":
                return 3;
            case "BB":
                return 4;
            case "three":
                return 5;
            default:
                return -1;
        }
    }

    /** Enum switch goes through the synthetic $SwitchMap$ ordinal table. */
    public static int onEnum(Color c) {
        switch (c) {
            case RED:
                return 0xff0000;
            case GREEN:
                return 0x00ff00;
            case BLUE:
                return 0x0000ff;
            default:
                return 0;
        }
    }

    /** Fallthrough between cases. */
    public static int fallthrough(int x) {
        int y = 0;
        switch (x) {
            case 1:
                y += 1;
            case 2:
                y += 2;
                break;
            case 3:
                y += 3;
            case 4:
            case 5:
                y += 45;
                break;
            default:
                y = -1;
        }
        return y;
    }

    /** Only a default label. */
    public static int defaultOnly(int x) {
        switch (x) {
            default:
                return x * 2;
        }
    }

    /** A single case becomes a plain comparison. */
    public static int singleCase(int x) {
        switch (x) {
            case 7:
                return 1;
        }
        return 0;
    }

    /** Two cases, no default. */
    public static int twoCases(int x) {
        int r = 0;
        switch (x) {
            case 5:
                r = 50;
                break;
            case 500:
                r = 5000;
                break;
        }
        return r;
    }

    /** Switch on a char. */
    public static int onChar(char c) {
        switch (c) {
            case 'a':
            case 'e':
            case 'i':
            case 'o':
            case 'u':
                return 1;
            case ' ':
                return 2;
            case '\n':
                return 3;
            default:
                return 0;
        }
    }

    /** Switch on a byte and a short use the same int opcodes. */
    public static int onNarrow(byte b, short s) {
        int r;
        switch (b) {
            case -1:
                r = 1;
                break;
            case 1:
                r = 2;
                break;
            default:
                r = 0;
        }
        switch (s) {
            case 256:
                r += 10;
                break;
            case 512:
                r += 20;
                break;
            default:
                r += 30;
        }
        return r;
    }

    /** Nested switches. */
    public static int nested(int a, int b) {
        switch (a) {
            case 0:
                switch (b) {
                    case 0:
                        return 1;
                    case 1:
                        return 2;
                    default:
                        return 3;
                }
            case 1:
                switch (b) {
                    case 0:
                        return 4;
                    default:
                        return 5;
                }
            default:
                return 0;
        }
    }

    /** Switch inside a loop with break and continue interplay. */
    public static int inLoop(int[] xs) {
        int acc = 0;
        for (int x : xs) {
            switch (x) {
                case 0:
                    continue;
                case 1:
                    acc += 1;
                    break;
                case 2:
                    acc += 2;
                    break;
                default:
                    acc -= 1;
            }
            acc *= 2;
        }
        return acc;
    }

    /** Arrow-form switch expression (Java 14+). */
    public static String expression(int x) {
        return switch (x) {
            case 1 -> "one";
            case 2, 3 -> "few";
            default -> {
                String s = "many";
                yield s + x;
            }
        };
    }

    /** Switch expression on an enum, exhaustive without default. */
    public static int enumExpression(Color c) {
        return switch (c) {
            case RED -> 1;
            case GREEN -> 2;
            case BLUE -> 3;
            case ALPHA -> 4;
        };
    }

    /** Case bodies that share a merge point. */
    public static int shared(int x, int y) {
        int r;
        switch (x) {
            case 1:
                r = y + 1;
                break;
            case 2:
                r = y * 2;
                break;
            case 3:
                r = y - 3;
                break;
            default:
                r = y;
                break;
        }
        return r * r;
    }
}
