package android.text;

/**
 * Host stub (compile + oracle only; not in the dex). The plugin's stub
 * (opaque-src/stubs/android/text/TextUtils.java) with AOSP's bodies: frameworks/base
 * core/java/android/text/TextUtils.java at android-17.0.0_r1, the same at android-5.0.0_r1
 * (getTrimmedLength(CharSequence), getChars(CharSequence, int, int, char[], int),
 * indexOf(CharSequence, char), indexOf(CharSequence, char, int),
 * indexOf(CharSequence, char, int, int)). The plugin's stub computed getTrimmedLength as
 * s.toString().trim().length(), which is the same for a String. In the four-argument indexOf,
 * AOSP takes its 500-unit buffer from a one-slot cache (obtain and recycle, around
 * ArrayUtils.newUnpaddedCharArray); this port allocates it, which gives the same results, since
 * getChars fills the first count units before they are read.
 */
public class TextUtils {
	public static void getChars(CharSequence s, int start, int end,
								char[] dest, int destoff) {
		Class<? extends CharSequence> c = s.getClass();

		if (c == String.class)
			((String) s).getChars(start, end, dest, destoff);
		else if (c == StringBuffer.class)
			((StringBuffer) s).getChars(start, end, dest, destoff);
		else if (c == StringBuilder.class)
			((StringBuilder) s).getChars(start, end, dest, destoff);
		else if (s instanceof GetChars)
			((GetChars) s).getChars(start, end, dest, destoff);
		else {
			for (int i = start; i < end; i++)
				dest[destoff++] = s.charAt(i);
		}
	}

	public static int getTrimmedLength(CharSequence s) {
		int len = s.length();

		int start = 0;
		while (start < len && s.charAt(start) <= ' ') {
			start++;
		}

		int end = len;
		while (end > start && s.charAt(end - 1) <= ' ') {
			end--;
		}

		return end - start;
	}

	public static int indexOf(CharSequence s, char ch) {
		return indexOf(s, ch, 0);
	}

	public static int indexOf(CharSequence s, char ch, int start) {
		Class<? extends CharSequence> c = s.getClass();

		if (c == String.class)
			return ((String) s).indexOf(ch, start);

		return indexOf(s, ch, start, s.length());
	}

	public static int indexOf(CharSequence s, char ch, int start, int end) {
		Class<? extends CharSequence> c = s.getClass();

		if (s instanceof GetChars || c == StringBuffer.class ||
			c == StringBuilder.class || c == String.class) {
			final int INDEX_INCREMENT = 500;
			char[] temp = new char[INDEX_INCREMENT];

			while (start < end) {
				int segend = start + INDEX_INCREMENT;
				if (segend > end)
					segend = end;

				getChars(s, start, segend, temp, 0);

				int count = segend - start;
				for (int i = 0; i < count; i++) {
					if (temp[i] == ch) {
						return i + start;
					}
				}

				start = segend;
			}

			return -1;
		}

		for (int i = start; i < end; i++)
			if (s.charAt(i) == ch)
				return i;

		return -1;
	}
}
