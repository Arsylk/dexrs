package obf;

/** Static facade delegating to a stateless singleton, with both payloads carried as encoded text. */
public final class Api {

	static final Unfog IMPL = new Unfog();

	public static String get(String value, String key) {
		return IMPL.unwrap(Codec.decode(value), Codec.decode(key));
	}
}
