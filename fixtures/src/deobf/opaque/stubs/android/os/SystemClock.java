package android.os;

/**
 * Host stub (compile + oracle only; not in the dex). The plugin's stub
 * (opaque-src/stubs/android/os/SystemClock.java): a clock, not AOSP's code (docs/DEOBF.md
 * §13.1); values that depend on it are nondeterministic and excluded from comparison.
 */
public class SystemClock {
	public static long uptimeMillis() {
		return System.nanoTime() / 1_000_000L + 1;
	}
}
