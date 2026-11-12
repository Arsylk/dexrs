package obf;

/** Decodes through a scratch object and trims the buffer with {@code System.arraycopy}. */
public final class Codec {

	public static byte[] decode(String hex) {
		HexSink sink = new HexSink(new byte[hex.length()]);
		for (int i = 0; i < hex.length(); i++) {
			char c = hex.charAt(i);
			int v = c <= '9' ? c - '0' : (c - 'a') + 10;
			sink.push(v);
		}
		byte[] trimmed = new byte[sink.op];
		System.arraycopy(sink.out, 0, trimmed, 0, sink.op);
		return trimmed;
	}

	private Codec() {
	}
}
