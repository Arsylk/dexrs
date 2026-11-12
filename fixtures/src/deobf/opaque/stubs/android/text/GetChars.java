package android.text;

/**
 * Host stub (compile + oracle only; not in the dex): AOSP's interface, frameworks/base
 * core/java/android/text/GetChars.java at android-5.0.0_r1 and android-17.0.0_r1 (which adds the
 * @RavenwoodKeepWholeClass annotation the host lacks). TextUtils.getChars and the four-argument
 * TextUtils.indexOf test for it.
 */
public interface GetChars
extends CharSequence
{
	/**
	 * Exactly like String.getChars(): copy chars <code>start</code>
	 * through <code>end - 1</code> from this CharSequence into <code>dest</code>
	 * beginning at offset <code>destoff</code>.
	 */
	public void getChars(int start, int end, char[] dest, int destoff);
}
