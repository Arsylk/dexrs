package fx.java.java17;

/**
 * Switch expressions: old-style labels with yield, arrow arms with blocks that yield, several
 * labels per arm, string, char and enum subjects, an exhaustive enum switch without default,
 * throwing arms, nesting, a switch as an argument, and yield out of a loop and a try.
 */
public final class SwitchExpressions {

    private SwitchExpressions() {
    }

    public enum Level {
        LOW, MID, HIGH
    }

    /** Old-style labels, fallthrough between labels, and a block that yields. */
    public static int yieldColon(int x) {
        return switch (x) {
            case 1:
                yield 10;
            case 2:
            case 3: {
                int t = x * 7;
                yield t + 1;
            }
            case 4:
                if (x > 3) {
                    yield 40;
                }
                yield -40;
            default:
                yield -x;
        };
    }

    /** Arrow arms with several labels and a block arm. */
    public static String arrowBlock(int x) {
        String s = switch (x) {
            case 0 -> "zero";
            case 1, 2, 3 -> "small";
            case 4, 5, 6 -> {
                String base = "medium";
                yield x == 5 ? base.toUpperCase(java.util.Locale.ROOT) : base;
            }
            default -> {
                if (x < 0) {
                    yield "negative";
                }
                yield "large";
            }
        };
        return s + "/" + s.length();
    }

    /** A string subject: the hash switch of javac inside a switch expression. */
    public static int stringYield(String s) {
        return switch (s) {
            case "one" -> 1;
            case "two" -> 2;
            case "Aa", "BB" -> {
                int h = s.hashCode();
                yield h;
            }
            default -> s.length() * -1;
        };
    }

    /** A char subject with a throwing default arm. */
    public static int charYield(char c) {
        return switch (c) {
            case 'a', 'e', 'i', 'o', 'u' -> 1;
            case 'y' -> 2;
            case ' ', '\n' -> 0;
            default -> throw new IllegalArgumentException("not a vowel: " + (int) c);
        };
    }

    /** An exhaustive enum switch without default: javac adds the throwing default itself. */
    public static int enumYield(Level level) {
        return switch (level) {
            case LOW -> 1;
            case MID -> {
                int base = 10;
                yield base * 2;
            }
            case HIGH -> 100;
        };
    }

    public static int enumByName(String name) {
        return enumYield(Level.valueOf(name));
    }

    /** A switch expression nested in an arm of another one. */
    public static int nested(int a, int b) {
        return switch (a) {
            case 0 -> switch (b) {
                case 0 -> 0;
                case 1 -> 1;
                default -> 2;
            };
            case 1 -> {
                int inner = switch (b & 3) {
                    case 0:
                        yield 10;
                    case 1:
                        yield 11;
                    default:
                        yield 12;
                };
                yield inner + a;
            }
            default -> -1;
        };
    }

    /** A switch expression as a method argument and as an operand. */
    public static long asArgument(int x) {
        return Math.max(switch (x % 3) {
            case 0 -> 3L;
            case 1 -> 30L;
            default -> -3L;
        }, 5L) + switch (x) {
            case 7 -> 1;
            default -> 0;
        };
    }

    /** Yield after a loop inside an arm, with a bounded trip count. */
    public static int loopArm(int kind, int n) {
        return switch (kind) {
            case 0 -> {
                int sum = 0;
                for (int i = 0; i < (n & 15); i++) {
                    sum += i;
                }
                yield sum;
            }
            case 1 -> {
                int k = n & 7;
                while (k > 0 && k % 5 != 0) {
                    k--;
                }
                yield k;
            }
            default -> n;
        };
    }

    /** Yield from both a try block and its catch clause. */
    public static int tryArm(int kind, String s) {
        return switch (kind) {
            case 0 -> {
                try {
                    yield Integer.parseInt(s);
                } catch (NumberFormatException e) {
                    yield -1;
                }
            }
            case 1 -> s == null ? 0 : s.length();
            default -> throw new IllegalStateException("kind " + kind);
        };
    }

    /** A switch expression that yields a boolean. */
    public static boolean booleanResult(int x) {
        boolean even = switch (x & 1) {
            case 0 -> true;
            default -> false;
        };
        return even ^ (x < 0);
    }
}
