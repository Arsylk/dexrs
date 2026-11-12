package ov;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Objects;
import java.util.Random;

/** Call sites the test asserts on (one method per behaviour). */
public final class Use {
	private Use() {
	}

	// --- virtual dispatch gate ---------------------------------------------------------------
	public static int viaBase(Base b) {
		return b.code();
	}

	public static int viaFinal(FinalBase f) {
		return f.code();
	}

	// --- int-width arithmetic ----------------------------------------------------------------
	public static int hashMod() {
		return Mix.hashMod(12345);
	}

	public static int overflow() {
		return Mix.overflowBranch(Integer.MAX_VALUE);
	}

	public static int shift33() {
		return Mix.shiftMask(1, 33);
	}

	public static int negMin() {
		return Mix.negMin(Integer.MIN_VALUE);
	}

	public static long longMix() {
		return Mix.longMix(42L);
	}

	// --- switch / cmp-long ---------------------------------------------------------------------
	public static String sw1() {
		return Mix.sw(1);
	}

	public static String sw7() {
		return Mix.sw(7);
	}

	public static String swDefault() {
		return Mix.sw(3);
	}

	public static String sparse() {
		return Mix.sparse(5000) + "/" + Mix.sparse(-3) + "/" + Mix.sparse(1);
	}

	public static String longLoop() {
		return Mix.longLoop(5L, "ab");
	}

	// --- mutable static table ----------------------------------------------------------------
	public static int tableViaCall() {
		return Tables.viaCall();
	}

	// --- StringBuilder control flow -----------------------------------------------------------
	public static String builderCond(boolean c) {
		StringBuilder sb = new StringBuilder("a");
		if (c) {
			sb.append("b");
		}
		return sb.toString();
	}

	public static String builderLoop(int n) {
		StringBuilder sb = new StringBuilder();
		for (int i = 0; i < n; i++) {
			sb.append("x");
		}
		return sb.toString();
	}

	public static String builderLinear() {
		StringBuilder sb = new StringBuilder("a");
		sb.append("b");
		sb.append(1);
		return sb.toString();
	}

	public static String builderTwice() {
		StringBuilder sb = new StringBuilder();
		sb.append("ab");
		String first = sb.toString();
		return first + sb.length();
	}

	public static String builderAsArg(int n) {
		StringBuilder inner = new StringBuilder();
		for (int i = 0; i < n; i++) {
			inner.append("i");
		}
		StringBuilder outer = new StringBuilder("tag:");
		outer.append((Object) inner);
		return outer.toString();
	}

	// --- strings -------------------------------------------------------------------------------
	public static String emoji() {
		return Xor.dec("😀C", 0);
	}

	public static String rot() {
		return Xor.dec("\u0012\u001f\u0016\u0016\u0015", 0x7a);
	}

	// --- reflection ----------------------------------------------------------------------------
	public static String trimmed() {
		return Refl.trimVia("  padded  ");
	}

	public static void clear(StringBuilder sb) throws Exception {
		Refl.clearVia(sb);
	}

	public static int unbox(String s) {
		return Refl.unbox(s);
	}

	public static boolean unboxBool(String s) {
		return Refl.unboxBool(s);
	}

	// --- new JDK handlers ----------------------------------------------------------------------
	public static int seededRandom() {
		Random r = new Random(42L);
		return r.nextInt(1000);
	}

	public static String sha256Head() {
		try {
			MessageDigest md = MessageDigest.getInstance("SHA-256");
			byte[] d = md.digest("abc".getBytes(StandardCharsets.UTF_8));
			return Integer.toHexString(d[0] & 0xff) + Integer.toHexString(d[1] & 0xff);
		} catch (Exception e) {
			return null;
		}
	}

	public static int charSequenceLen() {
		CharSequence c = "hello";
		return c.length();
	}

	public static void requireStatement() {
		Objects.requireNonNull("x", "never null");
	}

	public static boolean regexOk() {
		return "aaaa".matches("a+");
	}

	public static boolean regexBomb() {
		return "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!".matches("(a+)+$");
	}

	public static String upper() {
		return "title".toUpperCase();
	}

	public static String bytesRoundTrip() {
		return new String("café".getBytes(), 0, 5);
	}

	public static String appendChar() {
		StringBuilder sb = new StringBuilder();
		sb.append((Object) Character.valueOf('a'));
		return sb.toString();
	}
}
