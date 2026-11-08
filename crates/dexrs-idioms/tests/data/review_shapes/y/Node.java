package y;

/**
 * Local and anonymous classes that capture a variable of the enclosing class's own type,
 * next to the outer instance (instance methods) and without one (static methods).
 */
public class Node {
    final int v;

    public Node(int v) {
        this.v = v;
    }

    public Runnable link(Node other) {
        return new Runnable() {
            @Override
            public void run() {
                System.out.println(v + " " + other.v);
            }
        };
    }

    public int local(Node other) {
        class L {
            int g() {
                return other.v * 10 + v;
            }
        }
        return new L().g();
    }

    public static Runnable staticAnon(String s, Node other) {
        return new Runnable() {
            @Override
            public void run() {
                System.out.println(s + other.v);
            }
        };
    }

    public static int staticLocal(Node other) {
        class S {
            int g() {
                return other.v * 3;
            }
        }
        return new S().g();
    }
}
