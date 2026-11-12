package ov;

/** A static table filled through a call from {@code <clinit>}: the raw-array reconstruction sees only zeros. */
public final class Tables {
	static final int[] KEY = new int[4];

	static {
		fill(KEY);
	}

	private static void fill(int[] k) {
		for (int i = 0; i < k.length; i++) {
			k[i] = i * 3 + 1;
		}
	}

	private Tables() {
	}

	public static int viaCall() {
		return KEY[2] ^ 5;
	}
}
