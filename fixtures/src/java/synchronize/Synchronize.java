package fx.java.synchronize;

/** monitor-enter/monitor-exit from synchronized blocks and the ACC_SYNCHRONIZED method flag. */
public class Synchronize {

    private final Object lock = new Object();
    private int count;
    private static int total;

    /** Synchronized block on a field. */
    public void block() {
        synchronized (lock) {
            count++;
        }
    }

    /** Synchronized block on this. */
    public int blockOnThis(int x) {
        synchronized (this) {
            count += x;
            return count;
        }
    }

    /** Synchronized block on a class literal. */
    public static void blockOnClass() {
        synchronized (Synchronize.class) {
            total++;
        }
    }

    /** Synchronized instance method: no monitor opcodes, only the access flag. */
    public synchronized void method() {
        count++;
    }

    /** Synchronized static method locks the class. */
    public static synchronized int staticMethod(int x) {
        total += x;
        return total;
    }

    /** Two nested monitors on different objects. */
    public void nested(Object a, Object b) {
        synchronized (a) {
            count++;
            synchronized (b) {
                count++;
            }
            count++;
        }
    }

    /** Early return from inside the block still releases the monitor. */
    public int returnInside(int x) {
        synchronized (lock) {
            if (x > 0) {
                return x;
            }
            count = x;
        }
        return count;
    }

    /** A call that may throw inside the block: the catch-all handler releases the monitor. */
    public void callInside(Runnable r) {
        synchronized (lock) {
            r.run();
        }
    }

    /** Synchronized block containing its own try/catch. */
    public int blockWithTry(String s) {
        synchronized (lock) {
            try {
                return Integer.parseInt(s);
            } catch (NumberFormatException e) {
                return -1;
            }
        }
    }

    /** try/finally containing the synchronized block. */
    public void tryAroundBlock(Runnable r) {
        try {
            synchronized (lock) {
                r.run();
            }
        } finally {
            count++;
        }
    }

    /** Monitor acquired in every iteration of a loop. */
    public int blockInLoop(int n) {
        for (int i = 0; i < n; i++) {
            synchronized (lock) {
                count += i;
            }
        }
        return count;
    }

    /** Lock object computed by an expression. */
    public void onExpression(Synchronize other) {
        synchronized (other == null ? lock : other.lock) {
            count++;
        }
    }

    /** Wait and notify inside a monitor. */
    public void waitNotify() throws InterruptedException {
        synchronized (lock) {
            while (count == 0) {
                lock.wait();
            }
            lock.notifyAll();
        }
    }

    /** Synchronized method that also throws. */
    public synchronized void methodThrows(boolean fail) {
        if (fail) {
            throw new IllegalStateException("fail");
        }
        count++;
    }
}
