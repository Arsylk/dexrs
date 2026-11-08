package y;

/** Overload sets that a generic method, a private method and a receiver's own overloads shape. */
public class Overloads {
    public static <T> String m(T t) {
        return "gen";
    }

    public static String m(String s) {
        return "str";
    }

    public static String gen() {
        return m((Object) "s");
    }

    private String who() {
        return "outer-private";
    }

    public static class Sub extends Overloads {
        public String who() {
            return "sub-public";
        }
    }

    public static String call(Sub s) {
        return ((Overloads) s).who();
    }

    public static class Other {
        public static String call(Sub s) {
            return ((Overloads) s).who();
        }
    }

    public static class Base {
        String foo(Object o) {
            return "obj";
        }
    }

    public static class Derived extends Base {
        String foo(int i) {
            return "int";
        }

        String foo(String s) {
            return "str";
        }
    }

    public static String box(int i) {
        Base b = new Derived();
        return b.foo(Integer.valueOf(i));
    }

    public static String recv() {
        Base b = new Derived();
        return b.foo("s");
    }
}
