package r;

/**
 * A class whose initialisation fails (ExceptionInInitializerError), for docs/DEOBF.md
 * §8.2 (6) and §7.1 (c).
 */
public final class Boom {
	static int v = Integer.parseInt("x");

	private Boom() {
	}

	public static void f() {
	}
}
