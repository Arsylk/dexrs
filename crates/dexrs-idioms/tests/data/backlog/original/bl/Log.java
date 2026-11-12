package bl;

public class Log {
    public static int n;

    public static String make(String s) {
        int i = n;
        n = i + 1;
        return s + i;
    }

    public static void note(String s) {
        System.out.println(s);
        n++;
    }

    public static int count() {
        return n;
    }

    public static void peekIfc() {
        System.out.println(Ifc.A + Ifc.B);
    }

    public static Object npe() {
        throw null;
    }
}
