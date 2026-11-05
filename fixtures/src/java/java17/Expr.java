package fx.java.java17;

/**
 * A top-level sealed interface whose permitted subtypes are records nested in it (javac infers
 * the permits list), evaluated recursively with pattern-matching instanceof.
 */
public sealed interface Expr {

    record Const(int value) implements Expr {
    }

    record Neg(Expr operand) implements Expr {
    }

    record Add(Expr left, Expr right) implements Expr {
    }

    record Mul(Expr left, Expr right) implements Expr {
    }

    static int eval(Expr e) {
        if (e instanceof Const c) {
            return c.value();
        }
        if (e instanceof Neg n) {
            return -eval(n.operand());
        }
        if (e instanceof Add a) {
            return eval(a.left()) + eval(a.right());
        }
        if (e instanceof Mul m) {
            return eval(m.left()) * eval(m.right());
        }
        throw new IllegalArgumentException("unknown expression " + e);
    }

    static String show(Expr e) {
        if (e instanceof Const c) {
            return Integer.toString(c.value());
        } else if (e instanceof Neg n) {
            return "-" + show(n.operand());
        } else if (e instanceof Add a) {
            return "(" + show(a.left()) + " + " + show(a.right()) + ")";
        } else if (e instanceof Mul m) {
            return show(m.left()) + " * " + show(m.right());
        } else {
            return "?";
        }
    }

    /** a + b * -c */
    static Expr sample(int a, int b, int c) {
        return new Add(new Const(a), new Mul(new Const(b), new Neg(new Const(c))));
    }

    static int evalSample(int a, int b, int c) {
        return eval(sample(a, b, c));
    }

    static String showSample(int a, int b, int c) {
        return show(sample(a, b, c)) + " = " + evalSample(a, b, c);
    }
}
