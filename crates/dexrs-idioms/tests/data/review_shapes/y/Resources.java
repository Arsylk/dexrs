package y;

/** try-with-resources whose body assigns a variable read after it. */
public class Resources {
    static class R implements AutoCloseable {
        final String n;

        R(String n) {
            this.n = n;
        }

        int read() {
            return n.length();
        }

        @Override
        public void close() {
        }
    }

    public static int twr(String n) {
        try (R r = new R(n)) {
            int x = r.read();
            return x * 2;
        }
    }

    public static int twr4(String n) {
        int y;
        try (R r = new R(n)) {
            y = r.read();
        }
        int z = y * 3;
        return z + y;
    }
}
