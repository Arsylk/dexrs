package op;

import java.nio.ByteBuffer;

import android.graphics.Color;
import android.os.SystemClock;
import android.text.TextUtils;
import android.view.KeyEvent;
import android.view.ViewConfiguration;

/**
 * The shapes of a commercial Android string protector, one per behaviour: an out-param decoder
 * ({@code a(c, n, off, Object[] out)}) whose call sites hide their arguments behind framework queries,
 * write-only and parity-invariant counters threaded through the decoder, and a char pool unpacked from a
 * string literal by a class-init helper. The negative cases at the bottom must stay un-folded.
 */
public final class Guarded {
	private static int $10 = 0;
	private static int $11 = 1; // $11 stays odd and $10 even: every update adds an odd constant
	private static int $12 = 1; // like $11, but peek() hands its exact value out
	private static int $20 = 0;
	private static int $21 = 1; // bump() stores an even value into it: no parity invariant
	private static char[] POOL;
	private static long KEY;
	private static char[] LOOP;

	static {
		init$0();
		LOOP = new char[4];
		for (int i = 0; i < LOOP.length; i++) {
			LOOP[i] = (char) (i + 'a'); // filled in a loop: the reconstruction must not guess it
		}
	}

	/** Outlined from &lt;clinit&gt; and called only from there. */
	static void init$0() {
		char[] c = new char[29];
		try {
			ByteBuffer.wrap("\u0047\u00b0\u0032\u00b0\u00ad\u0094\u0018\u00fc\u0093\u00db\u000e\u006e\u00e5\u00ee\u0090\u00f3\u000f\u00d1\u00ba\u00b1\u0031\u009e\u00ac\u0063\u005b\u0046\u00e6\u0048\u0093\u005b\u000c\u0075\u00b9\u000f\u0032\u0036\u00af\u00cc\u0058\u00e5\u00d5\u00c3\u004e\u00a6\u00fb\u00a6\u0075\u001f\u00ee\u005f\u009b\u000c\u0014\u002c\u0081\u00cd\u003a\u00e9".getBytes("ISO-8859-1")).asCharBuffer().get(c, 0, 29);
			POOL = c;
			KEY = 0x5DEECE66DL;
		} catch (java.io.UnsupportedEncodingException e) {
			throw new IllegalStateException(e);
		}
	}

	private static void a(char c, int n, int off, Object[] out) {
		long[] t = new long[n];
		$10 = ($11 + 83) % 128;
		for (int k = 0; k < n; k++) {
			int p = $11 + 63;
			$10 = p % 128;
			if (p % 2 != 0) {
				k = n; // opaque predicate: $11 is odd, so p is even and this never runs
			} else {
				t[k] = ((char) (POOL[off + k] ^ KEY)) ^ (k * -615753959914638052L) ^ c;
			}
		}
		char[] r = new char[n];
		for (int k = 0; k < n; k++) {
			r[k] = (char) t[k];
			$11 = ($10 + 111) % 128;
		}
		out[0] = new String(r);
	}

	public static String use1() {
		Object[] o = new Object[1];
		a((char) (TextUtils.getTrimmedLength("") + 41397), 6 - (ViewConfiguration.getTouchSlop() >> 8), Color.blue(0), o);
		return ((String) o[0]).intern();
	}

	public static String use2() {
		Object[] o = new Object[1];
		// (byte) 0x770FF is -1: the narrowing must survive the fold
		a((char) (((byte) KeyEvent.getModifierMetaStateMask()) + 1000), 7, 6 - TextUtils.indexOf("", '0') - 1, o);
		return ((String) o[0]).intern();
	}

	public static String use3() {
		Object[] o = new Object[1];
		a((char) (Color.rgb(0, 0, 0) + 16777284), 16 - (ViewConfiguration.getDoubleTapTimeout() >> 16), 13, o);
		return ((String) o[0]).intern();
	}

	/** A slot array stored into a caller's array before it is filled: the store and the fill stay. */
	public static void escapingSlot(Object[] box, int n) {
		Object[] o = new Object[1];
		a((char) (TextUtils.getTrimmedLength("") + 41397), 6 - (ViewConfiguration.getTouchSlop() >> 8), Color.blue(0), o);
		int[] slot = new int[n];
		box[0] = slot;
		slot[0] = 7;
		box[1] = ((String) o[0]).intern();
	}

	// ---- must not fold ----

	/** The clock has no single value and % does not collapse its range. */
	public static String notOpaque() {
		Object[] o = new Object[1];
		a((char) (SystemClock.uptimeMillis() % 7), 6, 0, o);
		return (String) o[0];
	}

	private static void b(char c, int n, int off, Object[] out) {
		char[] r = new char[n];
		for (int k = 0; k < n; k++) {
			int p = $12 + 63;
			if (p % 2 != 0) {
				k = n;
			} else {
				r[k] = (char) (POOL[off + k] ^ c);
			}
			$12 = p % 128;
		}
		out[0] = new String(r);
	}

	/** $12's exact value escapes here, so its parity tests are not a private invariant. */
	public static int peek() {
		return $12;
	}

	public static String observedCounter() {
		Object[] o = new Object[1];
		b('x', 3, 0, o);
		return (String) o[0];
	}

	private static void d(char c, int n, int off, Object[] out) {
		char[] r = new char[n];
		for (int k = 0; k < n; k++) {
			int p = $21 + 63;
			if (p % 2 != 0) {
				k = n;
			} else {
				r[k] = (char) (POOL[off + k] ^ c);
			}
			$20 = p % 128;
		}
		out[0] = new String(r);
	}

	public static void bump() {
		$21 = $20 + 2; // an even store into the "odd" counter
	}

	public static String brokenParity() {
		Object[] o = new Object[1];
		d('x', 3, 0, o);
		return (String) o[0];
	}

	private static void e(int n, Object[] out) {
		char[] r = new char[n];
		for (int k = 0; k < n; k++) {
			r[k] = LOOP[k];
		}
		out[0] = new String(r);
	}

	public static String loopPool() {
		Object[] o = new Object[1];
		e(4, o);
		return (String) o[0];
	}

	// ---- singleton S-box (the Blowfish decoders' shape) ----

	private static void s(int[] data, int n, Object[] out) {
		char[] r = new char[n];
		for (int k = 0; k < n; k++) {
			r[k] = (char) (data[k] - Sbox.f(k));
		}
		out[0] = new String(r);
	}

	public static String use4() {
		Object[] o = new Object[1];
		s(new int[] { 141, 128, 143, 156, 75, 145, 143 }, 7, o);
		return ((String) o[0]).intern();
	}

	private static void l(int[] data, int n, Object[] out) {
		char[] r = new char[n];
		for (int k = 0; k < n; k++) {
			r[k] = (char) (data[k] - Leaky.f(k));
		}
		out[0] = new String(r);
	}

	/** Leaky's table can change after construction: its singleton must not be read as a constant. */
	public static String leakySingleton() {
		Object[] o = new Object[1];
		l(new int[] { 113, 107, 104, 115 }, 4, o);
		return (String) o[0];
	}
}
