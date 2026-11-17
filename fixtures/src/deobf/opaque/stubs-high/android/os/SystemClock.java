package android.os;

/**
 * Oracle stub of docs/DEOBF.md section 13.4 (compile + oracle only; never dexed): the high end
 * of the clock's range the stage models (section 11.1), a constant, so values that depend on it
 * are deterministic under this stub set. It overrides stubs/android/os/SystemClock.java (the
 * stub sets are layered: stubs-high/ first, then stubs/). dexrs-deobf's tests/stubs.rs checks the
 * value against the stage's range table.
 */
public class SystemClock {
	public static long uptimeMillis() {
		return Long.MAX_VALUE;
	}
}
