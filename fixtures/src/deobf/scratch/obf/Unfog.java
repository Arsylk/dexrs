package obf;

import java.nio.charset.StandardCharsets;

/**
 * A "namespace" instance: it declares no state at all, so its methods never consult {@code this} and
 * stay interpretable even when the receiver is an unresolved singleton read from a static field.
 */
public final class Unfog {

	public String unwrap(byte[] value, byte[] key) {
		return new String(xor(value, key), StandardCharsets.UTF_8);
	}

	private static byte[] xor(byte[] value, byte[] key) {
		byte[] out = new byte[value.length];
		for (int i = 0; i < value.length; i++) {
			out[i] = (byte) (value[i] ^ key[i % key.length]);
		}
		return out;
	}
}
