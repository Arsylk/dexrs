package ov;

import java.lang.reflect.Method;

/** Reflective shapes: (Class[]) null lookups, a void target, and the valueOf/unbox pair. */
public final class Refl {
	private Refl() {
	}

	public static String trimVia(String s) {
		try {
			Method m = String.class.getMethod("trim", (Class[]) null);
			return (String) m.invoke(s, (Object[]) null);
		} catch (Exception e) {
			return null;
		}
	}

	public static void clearVia(StringBuilder sb) throws Exception {
		Method m = StringBuilder.class.getMethod("setLength", int.class);
		m.invoke(sb, 0);
	}

	public static int unbox(String s) {
		return Integer.valueOf(Integer.parseInt(s)).intValue();
	}

	public static boolean unboxBool(String s) {
		Boolean b = Boolean.valueOf("x".equals(s));
		return b.booleanValue();
	}
}
