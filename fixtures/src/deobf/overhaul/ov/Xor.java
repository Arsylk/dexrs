package ov;

/** The plain helper every fixture routes its literals through (a loop + xor: the simplest pure decoder). */
public final class Xor {
	private Xor() {
	}

	public static String dec(String s, int k) {
		char[] c = s.toCharArray();
		for (int i = 0; i < c.length; i++) {
			c[i] = (char) (c[i] ^ k);
		}
		return new String(c);
	}

	/** Host-side encoder used only by {@code Gen} to build the fixture's ciphertext. */
	public static String enc(String s, int k) {
		return dec(s, k);
	}
}
