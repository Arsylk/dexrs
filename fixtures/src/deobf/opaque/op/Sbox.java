package op;

/**
 * An S-box holder like the protector's Blowfish tables: a {@code static final} instance built by its own
 * constructor and only read afterwards. {@code mix} writes the tables but runs only on an object under
 * construction (called on {@code this} from the constructor), and not at all for {@code INSTANCE}.
 */
public final class Sbox {
	static final Sbox INSTANCE = new Sbox(new int[2], false);

	final int[][] t;

	Sbox(int[] key, boolean schedule) {
		t = new int[][] { { 7, 11, 13, 17 }, { 19, 23, 29, 31 } };
		if (schedule) {
			mix(key);
		}
	}

	private void mix(int[] key) {
		for (int i = 0; i < t[0].length; i++) {
			t[0][i] ^= key[0];
		}
	}

	static int f(int x) {
		return INSTANCE.t[0][x & 3] + INSTANCE.t[1][(x >>> 2) & 3];
	}
}
