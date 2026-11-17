package android.view;

/**
 * Oracle stub of docs/DEOBF.md section 13.4 (compile + oracle only; never dexed): the high end
 * of every device range the stage models for this class (section 11.1), which a fold in the
 * device-ranges mode must agree with. It overrides stubs/android/view/ViewConfiguration.java
 * (the stub sets are layered: stubs-high/ first, then stubs/). dexrs-deobf's tests/stubs.rs
 * checks every value against the stage's range table.
 */
public class ViewConfiguration {
	public static int getTouchSlop() {
		return 255;
	}

	public static int getDoubleTapTimeout() {
		return 65535;
	}
}
