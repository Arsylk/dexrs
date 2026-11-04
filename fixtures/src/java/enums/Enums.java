package fx.java.enums;

import java.util.EnumMap;
import java.util.EnumSet;

/** Enums with fields, constructors, constant bodies, interfaces, and the code that uses them. */
public class Enums {

    /** The simplest enum. */
    public enum Simple {
        A, B, C
    }

    /** Enum with no constants at all. */
    public enum Empty {
    }

    /** Enum with fields and a constructor. */
    public enum Planet {
        MERCURY(3.303e+23, 2.4397e6),
        VENUS(4.869e+24, 6.0518e6),
        EARTH(5.976e+24, 6.37814e6);

        private final double mass;
        private final double radius;

        Planet(double mass, double radius) {
            this.mass = mass;
            this.radius = radius;
        }

        public double surfaceGravity() {
            return 6.67300E-11 * mass / (radius * radius);
        }
    }

    /** Enum with an abstract method implemented per constant: each constant is its own class. */
    public enum Op {
        PLUS("+") {
            @Override
            public int apply(int a, int b) {
                return a + b;
            }
        },
        TIMES("*") {
            @Override
            public int apply(int a, int b) {
                return a * b;
            }
        },
        MINUS("-") {
            @Override
            public int apply(int a, int b) {
                return a - b;
            }

            @Override
            public String toString() {
                return "minus";
            }
        };

        private final String symbol;

        Op(String symbol) {
            this.symbol = symbol;
        }

        public abstract int apply(int a, int b);

        public String symbol() {
            return symbol;
        }
    }

    /** Enum implementing an interface, with a static field and a static initializer. */
    public enum Mode implements Runnable {
        ON, OFF;

        static final Mode DEFAULT;
        int runs;

        static {
            DEFAULT = OFF;
        }

        @Override
        public void run() {
            runs++;
        }

        public Mode flip() {
            return this == ON ? OFF : ON;
        }
    }

    /** Single constant with an instance initializer. */
    public enum Single {
        ONLY;

        public int x;

        {
            x = 1;
        }
    }

    /** switch over an enum: synthetic $SwitchMap$ table. */
    public static int switchOver(Simple s) {
        switch (s) {
            case A:
                return 1;
            case B:
                return 2;
            default:
                return 0;
        }
    }

    /** A second switch over a different enum in the same class shares the synthetic holder. */
    public static int switchOverPlanet(Planet p) {
        switch (p) {
            case EARTH:
                return 3;
            case VENUS:
                return 2;
            case MERCURY:
                return 1;
        }
        return 0;
    }

    /** valueOf and values. */
    public static Simple parse(String s) {
        return Simple.valueOf(s);
    }

    public static int count() {
        return Simple.values().length + Empty.values().length;
    }

    /** name, ordinal, compareTo, equals and == on enums. */
    public static String describe(Planet p, Planet q) {
        return p.name() + p.ordinal() + p.compareTo(q) + p.equals(q) + (p == q) + p.surfaceGravity();
    }

    /** Enum constants as values and arguments. */
    public static Op pick(boolean t) {
        return t ? Op.PLUS : Op.TIMES;
    }

    public static int applyAll(int a, int b) {
        int r = 0;
        for (Op op : Op.values()) {
            r += op.apply(a, b) + op.symbol().length();
        }
        return r;
    }

    /** EnumSet and EnumMap. */
    public static int collections() {
        EnumSet<Simple> set = EnumSet.of(Simple.A, Simple.C);
        EnumMap<Simple, Integer> map = new EnumMap<>(Simple.class);
        map.put(Simple.B, 2);
        return set.size() + map.size();
    }

    /** Enum used as a field and a static constant. */
    public Simple current = Simple.A;
    public static final Mode START = Mode.ON;

    public Mode toggle() {
        current = current == Simple.A ? Simple.B : Simple.A;
        START.run();
        return START.flip();
    }
}
