package cl;

/**
 * The host of the hand-built bodies of tests/tidy_charlit.rs: the tests re-declare host and
 * hostChar with the bodies they write; the other members are what those bodies call (and
 * the fields and enum constants they re-declare with initialisers). Never recompiled.
 */
public class Hand {
    char f;

    static int host(char c, int i, Character ch, boolean z) {
        return c + i + ch + (z ? 1 : 0);
    }

    static char hostChar(char c, int i) {
        return (char) (c + i);
    }

    static String over(int i) {
        return "int";
    }

    static String over(char c) {
        return "char";
    }

    static String only(char c) {
        return "only";
    }

    static String wide(int i) {
        return "wide";
    }

    /** Two overloads of one arity, told apart by the second argument's type. */
    static String pick(char c, Object o) {
        return "object";
    }

    static String pick(char c, String s) {
        return "string";
    }

    /** A char-to-char method without overloads, for nested call arguments. */
    static char twice(char a, char b) {
        return a;
    }

    /** A function type a lambda of the hand-built bodies can have. */
    static Object get(java.util.function.Supplier<Object> s) {
        return s.get();
    }

    /** The initialisers of the hand-built field members. */
    static char sc;
    static int si;
    static char[] sa;
}

/** A receiver chain: app takes an int, appc a char. */
class Chain {
    Chain app(int i) {
        return this;
    }

    Chain appc(char c) {
        return this;
    }
}

/** An enum whose constant passes a char to its constructor. */
enum Letter {
    A('A');

    final char c;

    Letter(char c) {
        this.c = c;
    }
}

/** The superclass of Sub; build.sh leaves it out of the DEX file. */
class Gone {
}

/**
 * A class whose hierarchy the program cannot describe (its superclass is missing): the
 * overload set of its methods is incomplete.
 */
class Sub extends Gone {
    static String part(char c) {
        return "part";
    }
}
