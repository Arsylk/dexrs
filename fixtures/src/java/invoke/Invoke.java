package fx.java.invoke;

/** Every invoke kind: static, virtual, interface, super, direct, and their /range forms. */
public class Invoke {

    public interface Shape {
        double area();

        default String name() {
            return "shape";
        }

        int combine(int a, long b, Object c, double d, int e, String f);
    }

    public static class Base {
        protected int v;

        public Base() {
            this(1);
        }

        public Base(int v) {
            this.v = v;
        }

        public Base(int a, long b, Object c, double d, int e, String f) {
            this.v = a + (int) b + (int) d + e + f.length() + (c == null ? 0 : 1);
        }

        public int get() {
            return v;
        }

        public static int twice(int x) {
            return x * 2;
        }

        public int many(int a, long b, Object c, double d, int e, String f) {
            return a + (int) b + (int) d + e + f.length() + (c == null ? 0 : 1);
        }

        private int secret() {
            return v * 7;
        }

        public int callSecret() {
            return secret();
        }
    }

    public static class Derived extends Base implements Shape {
        public Derived() {
            super();
        }

        public Derived(int v) {
            super(v);
        }

        public Derived(int a, long b, Object c, double d, int e, String f) {
            super(a, b, c, d, e, f);
        }

        @Override
        public int get() {
            return super.get() + 1;
        }

        @Override
        public int many(int a, long b, Object c, double d, int e, String f) {
            return super.many(a, b, c, d, e, f) + 1;
        }

        @Override
        public double area() {
            return v * 1.5;
        }

        @Override
        public String name() {
            return Shape.super.name() + "!";
        }

        @Override
        public int combine(int a, long b, Object c, double d, int e, String f) {
            return many(a, b, c, d, e, f);
        }

        @Override
        public String toString() {
            return super.toString() + v;
        }
    }

    /** invoke-static. */
    public static int callStatic(int x) {
        return Base.twice(x) + Math.abs(x);
    }

    /** invoke-virtual. */
    public static int callVirtual(Base b) {
        return b.get() + b.hashCode();
    }

    /** invoke-interface. */
    public static double callInterface(Shape s) {
        return s.area() + s.name().length();
    }

    /** invoke-direct: constructors and private methods. */
    public static int callDirect() {
        Base b = new Base();
        Base c = new Base(5);
        return b.callSecret() + c.get();
    }

    /** More than five argument registers: invoke-static/range. */
    public static int sixArgs(int a, int b, int c, int d, int e, int f) {
        return a + b + c + d + e + f;
    }

    public static int callStaticRange(int x) {
        return sixArgs(x, x + 1, x + 2, x + 3, x + 4, x + 5);
    }

    /** Wide and object parameters mixed; wide values take two registers, so this needs /range too. */
    public static long wideMix(int a, long b, double c, Object d, int e) {
        return a + b + (long) c + (d == null ? 0 : 1) + e;
    }

    public static long callWideMix(int x, Object o) {
        return wideMix(x, x * 2L, x * 0.5, o, x);
    }

    /** invoke-virtual/range, invoke-interface/range, invoke-direct/range and invoke-super/range. */
    public static int callRanges(Derived d, Shape s, Object o) {
        int v = d.many(1, 2L, o, 3.0, 4, "five");
        int i = s.combine(1, 2L, o, 3.0, 4, "five");
        Derived made = new Derived(1, 2L, o, 3.0, 4, "five");
        return v + i + made.get();
    }

    /** Varargs calls: empty, one and several arguments, and an explicit array. */
    public static int sum(int... xs) {
        int s = 0;
        for (int x : xs) {
            s += x;
        }
        return s;
    }

    public static int callVarargs(int[] arr) {
        return sum() + sum(1) + sum(1, 2, 3) + sum(arr);
    }

    /** Varargs with a leading fixed parameter and object elements. */
    public static String join(String sep, Object... parts) {
        StringBuilder sb = new StringBuilder();
        for (Object p : parts) {
            if (sb.length() > 0) {
                sb.append(sep);
            }
            sb.append(p);
        }
        return sb.toString();
    }

    public static String callJoin() {
        return join(",", 1, "two", 3.0, null);
    }

    /** Chained calls on the returned object. */
    public static String chain(StringBuilder sb) {
        return sb.append(1).append("x").append(2L).reverse().toString();
    }

    /** Calls on java.lang.Object methods. */
    public static boolean objectMethods(Object a, Object b) {
        return a.equals(b) && a.hashCode() == b.hashCode() && a.toString().equals(b.toString());
    }

    /** Static call with a wide return and a wide argument. */
    public static long wideReturn(long x) {
        return Long.highestOneBit(x) + Math.max(x, 1L);
    }

    /** Ignored return values. */
    public static void ignoreResults(Base b, Shape s) {
        b.get();
        s.area();
        Base.twice(3);
        new Base(2);
    }

    /** Call through a superclass reference to an overriding method. */
    public static int polymorphic(boolean derived) {
        Base b = derived ? new Derived(2) : new Base(2);
        return b.get();
    }

    /** Static method invoked through an instance expression still compiles to invoke-static. */
    public static int staticViaInstance(Base b) {
        return b.twice(4);
    }

    /** Recursion. */
    public static int factorial(int n) {
        return n <= 1 ? 1 : n * factorial(n - 1);
    }

    /** Interface default method called through the interface type and through the class. */
    public static String names(Derived d, Shape s) {
        return d.name() + s.name();
    }
}
