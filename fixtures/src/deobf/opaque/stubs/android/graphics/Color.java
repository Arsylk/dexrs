package android.graphics;

/**
 * Host stub (compile + oracle only; not in the dex). The plugin's stub
 * (opaque-src/stubs/android/graphics/Color.java), whose bodies are AOSP's: frameworks/base
 * graphics/java/android/graphics/Color.java at android-17.0.0_r1 (blue(int), rgb(int, int, int));
 * android-5.0.0_r1 has the same expressions, rgb with (0xFF << 24) for 0xff000000.
 */
public class Color {
	public static int blue(int color) {
		return color & 0xFF;
	}

	public static int rgb(int red, int green, int blue) {
		return 0xff000000 | (red << 16) | (green << 8) | blue;
	}
}
