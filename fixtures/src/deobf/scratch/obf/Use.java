package obf;

/** Constant call sites — everything they need is compile-time known. */
public class Use {

	public static String first() {
		return Api.get("2c56172e411028130a2841183f50116b5c1b21561a3f131f245f1d", "4b3379");
	}

	/** A second key, to prove the key is read per call site rather than cached globally. */
	public static String second() {
		return Api.get("09345a153f5d5a3a5c0371491f231919305516714a13255c", "7a5139");
	}

	/** Not foldable: the payload only exists at runtime, so this call must be left alone. */
	public static String dynamic(String runtimeValue) {
		return Api.get(runtimeValue, "4b3379");
	}
}
