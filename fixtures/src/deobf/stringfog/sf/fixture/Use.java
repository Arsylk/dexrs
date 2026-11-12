package sf.fixture;

import com.yausername.youtubedl_android.StringFog;

/**
 * Call sites in the exact shape emitted by the StringFog gradle plugin: a static
 * {@code StringFog.decrypt(byte[], byte[])} with two inline byte-array literals.
 */
public class Use {
	public static String param() {
		return StringFog.decrypt(new byte[] { -39, 97 },
				new byte[] { -80, 5, 64, -54, 32, 100, -51, -128 });
	}

	public static String action() {
		return StringFog.decrypt(
				new byte[] { -47, 107, 36, -72, 79, 13, -87, -82, -39, 107, 52, -81, 78, 16, -29, -31, -45, 113, 41, -91, 78, 74, -101,
						-55, -11, 82 },
				new byte[] { -80, 5, 64, -54, 32, 100, -51, -128 });
	}

	/** Second key, to prove the key is read per call site rather than cached globally. */
	public static String secret() {
		return StringFog.decrypt(
				new byte[] { 64, -104, 96, -106, -73, 122, 4, -17, 84, -52, 97, -102, -70, 111, 7, -12, 19, -102, 115, -109, -84, 120 },
				new byte[] { 51, -20, 18, -1, -39, 29, 98, -128 });
	}

	/** Calls the impl directly, bypassing the static facade. */
	public static String viaImpl() {
		return new com.github.megatronking.stringfog.xor.StringFogImpl().decrypt(new byte[] { -39, 97 },
				new byte[] { -80, 5, 64, -54, 32, 100, -51, -128 });
	}
}
