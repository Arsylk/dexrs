package fx.java.trycatch;

import java.io.IOException;

/** Exception handling: nesting, finally, multi-catch, shared handlers, rethrow and resources. */
public class TryCatch {

    static int counter;

    /** A resource whose close can throw. */
    public static class Res implements AutoCloseable {
        final int value;
        final boolean failOnClose;

        public Res(int value, boolean failOnClose) {
            this.value = value;
            this.failOnClose = failOnClose;
        }

        public int value() {
            return value;
        }

        @Override
        public void close() throws IOException {
            if (failOnClose) {
                throw new IOException("close");
            }
        }
    }

    /** One try, one catch. */
    public static int simple(String s) {
        try {
            return Integer.parseInt(s);
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    /** Try nested inside try, with the inner catch rethrowing into the outer. */
    public static int nested(String s) {
        try {
            try {
                return Integer.parseInt(s);
            } catch (NumberFormatException e) {
                if (s.isEmpty()) {
                    throw new IllegalStateException("empty", e);
                }
                return -1;
            }
        } catch (IllegalStateException e) {
            return -2;
        }
    }

    /** finally on the normal path only: the handler is a catch-all. */
    public static int finallyNoException(int a) {
        int r = 0;
        try {
            r = a * 2;
        } finally {
            r += 1;
        }
        return r;
    }

    /** catch and finally together; the finally code is duplicated on every path. */
    public static int finallyWithException(String s) {
        try {
            return Integer.parseInt(s);
        } catch (NumberFormatException e) {
            return -1;
        } finally {
            counter++;
        }
    }

    /** finally containing its own try. */
    public static int nestedFinally(Res r) {
        try {
            return r.value();
        } finally {
            try {
                r.close();
            } catch (IOException e) {
                counter--;
            } finally {
                counter++;
            }
        }
    }

    /** Multi-catch: one handler for two exception types. */
    public static int multiCatch(String s) {
        try {
            return Integer.parseInt(s.trim());
        } catch (NumberFormatException | NullPointerException e) {
            return e.getMessage() == null ? -1 : -2;
        }
    }

    /** Two separate try blocks whose handlers catch the same types. */
    public static int sharedHandlers(String a, String b) {
        int x;
        try {
            x = Integer.parseInt(a);
        } catch (NumberFormatException e) {
            x = 0;
        }
        int y;
        try {
            y = Integer.parseInt(b);
        } catch (NumberFormatException e) {
            y = 0;
        }
        return x + y;
    }

    /** Several catch clauses ordered from specific to general. */
    public static int ordered(Object o) {
        try {
            return ((String) o).length() / ((String) o).indexOf('x');
        } catch (ArithmeticException e) {
            return 1;
        } catch (ClassCastException e) {
            return 2;
        } catch (NullPointerException e) {
            return 3;
        } catch (RuntimeException e) {
            return 4;
        }
    }

    /** Catch-all through Throwable. */
    public static int catchAll(Runnable r) {
        try {
            r.run();
        } catch (Throwable t) {
            return 1;
        }
        return 0;
    }

    /** A try block that encloses a whole loop. */
    public static int tryAroundLoop(int[] xs) {
        int acc = 0;
        try {
            for (int i = 0; i < xs.length; i++) {
                acc += 100 / xs[i];
            }
        } catch (ArithmeticException e) {
            return -acc;
        }
        return acc;
    }

    /** A try block inside the loop body, continuing after a caught exception. */
    public static int tryInsideLoop(String[] xs) {
        int acc = 0;
        for (String s : xs) {
            try {
                acc += Integer.parseInt(s);
            } catch (NumberFormatException e) {
                continue;
            }
            acc++;
        }
        return acc;
    }

    /** Plain rethrow of the caught exception. */
    public static void rethrow(Runnable r) {
        try {
            r.run();
        } catch (RuntimeException e) {
            counter++;
            throw e;
        }
    }

    /** Wrapping and throwing a new exception from the handler. */
    public static int wrap(String s) {
        try {
            return Integer.parseInt(s);
        } catch (NumberFormatException e) {
            throw new IllegalArgumentException("bad: " + s, e);
        }
    }

    /** Throwing from inside a finally overrides the pending exception. */
    public static int throwInFinally(int x) {
        try {
            return 10 / x;
        } finally {
            if (x < 0) {
                throw new IllegalArgumentException("negative");
            }
        }
    }

    /** Exception caught, then a different one thrown in the handler, caught by the outer try. */
    public static int handlerThrows(String s) {
        try {
            try {
                return Integer.parseInt(s);
            } catch (NumberFormatException e) {
                throw new UnsupportedOperationException(e);
            }
        } catch (UnsupportedOperationException e) {
            return -1;
        }
    }

    /** try-with-resources on one resource. */
    public static int oneResource(Res r) throws IOException {
        try (Res x = r) {
            return x.value();
        }
    }

    /** try-with-resources on two resources with a catch and a finally. */
    public static int twoResources(Res a, Res b) {
        try (Res x = a; Res y = b) {
            return x.value() + y.value();
        } catch (IOException e) {
            return -1;
        } finally {
            counter++;
        }
    }

    /** A checked exception declared and propagated. */
    public static int checked(Res r) throws IOException {
        r.close();
        return r.value();
    }

    /** Throw without a try. */
    public static void alwaysThrows(String msg) {
        throw new IllegalStateException(msg);
    }

    /** Handler that uses the exception object. */
    public static String message(String s) {
        try {
            Integer.parseInt(s);
            return "ok";
        } catch (NumberFormatException e) {
            String m = e.getMessage();
            return m == null ? "none" : m;
        }
    }

    /** Return value computed before the finally runs, then the finally modifies state. */
    public static int finallyAfterReturnValue(int[] cell) {
        try {
            return cell[0];
        } finally {
            cell[0] = 0;
        }
    }

    /** Synchronized and try interleaved: monitor-exit in a catch-all handler. */
    public static int lockedTry(Object lock, String s) {
        synchronized (lock) {
            try {
                return Integer.parseInt(s);
            } catch (NumberFormatException e) {
                return 0;
            }
        }
    }

    /** Deeply nested tries, each level catching a different type. */
    public static int deep(Object o, String s, int[] xs) {
        try {
            try {
                try {
                    try {
                        return xs[((String) o).length()] / Integer.parseInt(s);
                    } catch (ArrayIndexOutOfBoundsException e) {
                        return 1;
                    }
                } catch (ClassCastException e) {
                    return 2;
                }
            } catch (NumberFormatException e) {
                return 3;
            }
        } catch (ArithmeticException e) {
            return 4;
        }
    }
}
