package fx.java.java17;

/**
 * Sealed hierarchies: a sealed interface with an explicit permits list, a sealed abstract class
 * whose permitted subclasses javac infers from this file, a final, a non-sealed and a record
 * subclass, and code that tells them apart with pattern-matching instanceof.
 */
public final class Shapes {

    private Shapes() {
    }

    /** A sealed interface naming its permitted subtypes. */
    public sealed interface Shape permits Circle, Square, Poly {
        double area();

        default String label() {
            return "shape";
        }
    }

    /** A record subtype: records are implicitly final. */
    public record Circle(double r) implements Shape {
        @Override
        public double area() {
            return 3.0 * r * r;
        }

        @Override
        public String label() {
            return "circle";
        }
    }

    /** A final class subtype. */
    public static final class Square implements Shape {
        private final double side;

        public Square(double side) {
            this.side = side;
        }

        public double side() {
            return side;
        }

        @Override
        public double area() {
            return side * side;
        }
    }

    /** A sealed abstract class without a permits clause: javac infers it from this file. */
    public abstract static sealed class Poly implements Shape {
        protected final int sides;

        protected Poly(int sides) {
            this.sides = sides;
        }

        public int sides() {
            return sides;
        }
    }

    /** A final subclass of the sealed class. */
    public static final class Triangle extends Poly {
        private final double base;
        private final double height;

        public Triangle(double base, double height) {
            super(3);
            this.base = base;
            this.height = height;
        }

        @Override
        public double area() {
            return base * height / 2;
        }
    }

    /** A non-sealed subclass, open to further extension. */
    public static non-sealed class Quad extends Poly {
        protected final double w;
        protected final double h;

        public Quad(double w, double h) {
            super(4);
            this.w = w;
            this.h = h;
        }

        @Override
        public double area() {
            return w * h;
        }
    }

    /** A plain subclass of the non-sealed class. */
    public static class Kite extends Quad {
        public Kite(double w, double h) {
            super(w, h);
        }

        @Override
        public double area() {
            return super.area() / 2;
        }

        @Override
        public String label() {
            return "kite";
        }
    }

    /** Builds one shape of each kind from plain values. */
    public static Shape make(int kind, double a, double b) {
        switch (kind) {
            case 0:
                return new Circle(a);
            case 1:
                return new Square(a);
            case 2:
                return new Triangle(a, b);
            case 3:
                return new Quad(a, b);
            default:
                return new Kite(a, b);
        }
    }

    public static double area(int kind, double a, double b) {
        return make(kind, a, b).area();
    }

    /** Pattern-matching instanceof over every subtype, most specific first. */
    public static String describe(Shape s) {
        if (s instanceof Circle c) {
            return "circle r=" + c.r();
        } else if (s instanceof Square sq) {
            return "square side=" + sq.side();
        } else if (s instanceof Kite k) {
            return "kite " + k.w + "x" + k.h;
        } else if (s instanceof Poly p && p.sides() == 3) {
            return "triangle " + p.label();
        } else if (s instanceof Poly p) {
            return "poly sides=" + p.sides();
        }
        return "none";
    }

    public static String describeKind(int kind, int size) {
        return describe(make(kind, size, size + 1));
    }

    public static int sides(int kind) {
        Shape s = make(kind, 1, 2);
        return s instanceof Poly p ? p.sides() : 0;
    }
}
