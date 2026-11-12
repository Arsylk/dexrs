package android.view;

/**
 * Host stub (compile + oracle only; not in the dex). The plugin's stub
 * (opaque-src/stubs/android/view/ViewConfiguration.java), returning AOSP's defaults:
 * frameworks/base core/java/android/view/ViewConfiguration.java. The deprecated static
 * getTouchSlop() returns TOUCH_SLOP, 8, at android-5.0.0_r1 and android-17.0.0_r1;
 * getDoubleTapTimeout() returns DOUBLE_TAP_TIMEOUT, 300, at android-5.0.0_r1, and at
 * android-17.0.0_r1 a value read from the device's resources. Both are device ranges
 * (docs/DEOBF.md §11.1): the stage folds them only in the device-ranges mode, which runs against
 * the stubs-low and stubs-high sets (§13.4).
 */
public class ViewConfiguration {
	public static int getTouchSlop() {
		return 8;
	}

	public static int getDoubleTapTimeout() {
		return 300;
	}
}
