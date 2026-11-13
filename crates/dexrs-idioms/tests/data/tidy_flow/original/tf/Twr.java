package tf;

import java.io.IOException;

/**
 * A try-with-resources whose catch clause breaks out of a labeled block: the statement after
 * the try is its continuation. The resource's close() runs after the body like a finally, so
 * the continuation may not move into the body (g7(7): close() throws, out stays 49).
 */
public class Twr {
    static final class Res implements AutoCloseable {
        private final int n;

        Res(int n) {
            this.n = n;
        }

        int work(int x) {
            return x * 2;
        }

        @Override
        public void close() throws IOException {
            if (n == 7) {
                throw new IOException("close");
            }
        }
    }

    public static int g7(int n) {
        int out = n * 7;
        L: {
            try (Res r = new Res(n)) {
                n = r.work(n);
            } catch (IOException e) {
                break L;
            }
            out = n + 5;
        }
        return out;
    }
}
