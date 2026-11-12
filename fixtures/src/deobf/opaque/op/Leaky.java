package op;

/** Same shape as {@link Sbox}, but {@link #poke} can rewrite the table of an already-built instance. */
public final class Leaky {
	static final Leaky INSTANCE = new Leaky();

	final int[] t = { 5, 6, 7, 8 };

	public void poke() {
		t[0] = 0;
	}

	static int f(int x) {
		return INSTANCE.t[x & 3];
	}
}
