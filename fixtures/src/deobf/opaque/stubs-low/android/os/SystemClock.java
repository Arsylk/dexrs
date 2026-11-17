package android.os;

/**
 * Oracle stub of docs/DEOBF.md section 13.4 (compile + oracle only; never dexed): the low end
 * of the clock's range the stage models (section 11.1), a constant, so values that depend on it
 * are deterministic under this stub set. It overrides stubs/android/os/SystemClock.java (the
 * stub sets are layered: stubs-low/ first, then stubs/). dexrs-deobf's tests/stubs.rs checks the
 * value against the stage's range table.
 */
public class SystemClock {
	public static long uptimeMillis() {
		return 1L;
	}
}
