package android.view;

/**
 * Host stub (compile + oracle only; not in the dex). The plugin's stub
 * (opaque-src/stubs/android/view/KeyEvent.java): AOSP's getModifierMetaStateMask() returns
 * META_MODIFIER_MASK, the or of META_SHIFT_ON (0x1), META_SHIFT_LEFT_ON (0x40),
 * META_SHIFT_RIGHT_ON (0x80), META_ALT_ON (0x2), META_ALT_LEFT_ON (0x10), META_ALT_RIGHT_ON
 * (0x20), META_CTRL_ON (0x1000), META_CTRL_LEFT_ON (0x2000), META_CTRL_RIGHT_ON (0x4000),
 * META_META_ON (0x10000), META_META_LEFT_ON (0x20000), META_META_RIGHT_ON (0x40000),
 * META_SYM_ON (0x4) and META_FUNCTION_ON (0x8), which is 0x770FF: frameworks/base
 * core/java/android/view/KeyEvent.java at android-17.0.0_r1 and android-5.0.0_r1.
 */
public class KeyEvent {
	public static int getModifierMetaStateMask() {
		return 0x770FF;
	}
}
