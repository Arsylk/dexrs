package fx.java.interfaces;

/** Interfaces with constants, default, static and private methods, and the classes that use them. */
public class Interfaces {

    public interface Shape {
        int SIDES = 0;
        String NAME = "shape";
        double UNIT = 1.0;

        double area();

        default String describe() {
            return name() + ":" + fmt(area());
        }

        default String name() {
            return NAME;
        }

        default String tagged() {
            return secretTag() + name();
        }

        static Shape unit() {
            return new Shape() {
                @Override
                public double area() {
                    return UNIT;
                }
            };
        }

        static String fmt(double d) {
            return String.valueOf(d);
        }

        private String secretTag() {
            return "#" + SIDES;
        }

        private static int secretStatic() {
            return SIDES + 1;
        }

        static int countSides() {
            return secretStatic();
        }
    }

    public interface Named {
        default String name() {
            return "named";
        }
    }

    /** Diamond: both super-interfaces provide name(), the class picks and combines them. */
    public static class Square implements Shape, Named {
        final double side;

        public Square(double side) {
            this.side = side;
        }

        @Override
        public double area() {
            return side * side;
        }

        @Override
        public String name() {
            return Shape.super.name() + "/" + Named.super.name();
        }
    }

    /** Abstract class implementing an interface and overriding a default method. */
    public abstract static class Poly implements Shape {
        public abstract int sides();

        @Override
        public String describe() {
            return sides() + " sides";
        }
    }

    public static class Tri extends Poly {
        @Override
        public int sides() {
            return 3;
        }

        @Override
        public double area() {
            return 0.5;
        }
    }

    /** Functional interface with a default combinator. */
    @FunctionalInterface
    public interface IntOp {
        int apply(int a, int b);

        default IntOp andThen(IntOp next) {
            IntOp self = this;
            return new IntOp() {
                @Override
                public int apply(int a, int b) {
                    return next.apply(self.apply(a, b), b);
                }
            };
        }
    }

    /** Marker interface. */
    public interface Marker {
    }

    /** Generic interface extending another. */
    public interface Source<T> extends Comparable<Source<T>> {
        T get();

        @Override
        default int compareTo(Source<T> o) {
            return get().hashCode() - o.get().hashCode();
        }
    }

    /** Interface with a nested class and a nested interface. */
    public interface Outer {
        class Impl implements Outer {
        }

        interface Inner extends Outer {
        }
    }

    public static class Plus implements IntOp, Marker {
        @Override
        public int apply(int a, int b) {
            return a + b;
        }
    }

    /** invoke-interface on abstract and default methods. */
    public static String useShapes(Shape... shapes) {
        StringBuilder sb = new StringBuilder();
        for (Shape s : shapes) {
            sb.append(s.describe()).append(s.tagged()).append(s.area());
        }
        return sb.toString();
    }

    /** invoke-static on interface methods and interface constants. */
    public static String useStatics() {
        return Shape.unit().describe() + Shape.fmt(Shape.UNIT) + Shape.countSides() + Shape.NAME + Shape.SIDES;
    }

    public static int useOps(IntOp op) {
        return op.andThen(new Plus()).apply(1, 2) + new Plus().andThen(op).apply(3, 4);
    }

    public static boolean isMarker(Object o) {
        return o instanceof Marker && !(o instanceof Outer.Inner);
    }

    public static int useAll() {
        return useShapes(new Square(2), new Tri(), Shape.unit()).length() + useStatics().length() + useOps(new Plus())
                + (isMarker(new Plus()) ? 1 : 0) + (new Outer.Impl() instanceof Outer ? 1 : 0);
    }
}
