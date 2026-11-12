package fx.java.naming;

import java.util.Comparator;

/**
 * Member names under --rename-short with the smart-naming plugin (docs/PLUGINS.md sections 6.3
 * and 6.4): the short names below are renamed, and the plugin proposes the new ones. The
 * comments give the expected printed names.
 */
public class Members {
    /** Of the obfuscated Runnable `ac`, which prints as RunnableImpl: runnableImpl. */
    ac t;
    /** A string: str. */
    String s;
    /** A thread: thread. */
    Thread th;

    public Members(int n) {
        t = new ac(n);
        s = "m" + n;
        th = null;
    }

    public int use() {
        t.run();
        return t.count + s.length() + (th == null ? 0 : 1);
    }

    /** A nested obfuscated Comparator: ComparatorImpl. */
    static class q implements Comparator<String> {
        @Override
        public int compare(String a, String b) {
            return a.length() - b.length();
        }
    }
}

/** A second obfuscated Runnable: RunnableImpl and its class number, the first name taken. */
class ae implements Runnable {
    int runs;

    @Override
    public void run() {
        runs++;
    }
}

/** Verified trivial accessors: getValue, setValue, getTotal, setTotal. */
class Box {
    private String value;
    private static int total;

    String a() {
        return value;
    }

    void b(String v) {
        value = v;
    }

    static int c() {
        return total;
    }

    static void d(int t) {
        total = t;
    }
}

/** Refused: a() is overridden, so its override group has two members. */
class Base1 {
    int count;

    int a() {
        return count;
    }
}

class Sub1 extends Base1 {
    @Override
    int a() {
        return count + 1;
    }
}

/** Refused: setName(int) has the setter's arity (an overload). */
class Ov {
    String name;

    void b(String n) {
        name = n;
    }

    void setName(int x) {
        name = "#" + x;
    }
}

/** Refused: getSize() is taken in a supertype. */
class Sup2 {
    int getSize() {
        return 0;
    }
}

class Kid2 extends Sup2 {
    int size;

    int e() {
        return size;
    }
}

/** Refused: getLevel() is taken in a subtype. */
class Par3 {
    int level;

    int f() {
        return level;
    }
}

class Ch3 extends Par3 {
    int getLevel() {
        return 9;
    }
}

/** Refused: getMode() is taken in a subtype's other supertype. */
interface HasMode {
    int getMode();
}

class P4 {
    int mode;

    int g() {
        return mode;
    }
}

abstract class C4 extends P4 implements HasMode {
}

/** Refused: setTag(String...) is a variable-arity method no setter call may reach. */
class Va {
    String tag;

    void h(String t) {
        tag = t;
    }

    void setTag(String... tags) {
        tag = tags.length + "";
    }
}
