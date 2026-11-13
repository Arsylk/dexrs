package r;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;

/** A class other than the target's: a private target is not accessible from here (§8.2 (2)). */
public final class Other {
	private Other() {
	}

	public static int otherSecret(int x) throws Throwable {
		Method m = R.class.getDeclaredMethod("secret", int.class);
		m.setAccessible(true);
		try {
			return (Integer) m.invoke(null, x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	public static int otherAdd(int x) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		try {
			return (Integer) m.invoke(null, x, 2);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}
}
