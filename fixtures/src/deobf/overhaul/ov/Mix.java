package ov;

/** Int-width arithmetic: overflow, wrapped modulo, shift masking, int negation of MIN_VALUE. */
public final class Mix {
	private Mix() {
	}

	public static int hashMod(int x) {
		int h = x * 0x9E3779B9;
		return h % 100;
	}

	public static int overflowBranch(int x) {
		int a = x + 1;
		return a < 0 ? 1 : 2;
	}

	public static int shiftMask(int x, int n) {
		return x << n;
	}

	public static int negMin(int x) {
		return -x;
	}

	public static long longMix(long x) {
		return (x * 6364136223846793005L + 1442695040888963407L) >>> 33;
	}

	/** switch-driven decoder (packed-switch) */
	public static String sw(int k) {
		switch (k) {
			case 1:
				return Xor.dec("\u001d\u001f\u000e", 0x7a);
			case 2:
				return Xor.dec("\u0011\u001f\u0003", 0x7a);
			case 7:
				return Xor.dec("\u0010\u001d", 0x7a);
			default:
				return "none";
		}
	}

	/** sparse-switch-driven decoder */
	public static String sparse(int k) {
		switch (k) {
			case 100:
				return "hundred";
			case 5000:
				return "five-k";
			case -3:
				return "minus-three";
			default:
				return "other";
		}
	}

	/** long loop counter: compiles to cmp-long + if */
	public static String longLoop(long n, String s) {
		StringBuilder sb = new StringBuilder();
		for (long i = 0; i < n; i++) {
			sb.append(s.charAt((int) (i % s.length())));
		}
		return sb.toString();
	}
}
