package r;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;

/**
 * Reflective calls for the de-indirection tests of docs/DEOBF.md §8.2, one shape per
 * condition, compiled by tests/stage.rs with javac --release 17 and d8 --min-api 21.
 */
public final class R {
	static int hits;

	public R() {
	}

	// ---- Targets.

	public static int add(int a, int b) {
		return a + b;
	}

	public static long widen(long a) {
		return a + 1;
	}

	public static String echo(String s) {
		return s;
	}

	private static int secret(int a) {
		return a * 3;
	}

	public int inst(int a) {
		return a + 7;
	}

	public static void sink(int a) {
		hits += a;
	}

	public static Integer boxed(int a) {
		return Integer.valueOf(a + 1);
	}

	// ---- (6) first case: the evaluator runs the target to normal completion.

	/** Constant arguments: the call is made direct and its box collapses. */
	public static int constArgs() throws Exception {
		Method m = R.class.getMethod("add", int.class, int.class);
		return (Integer) m.invoke(null, 2, 3);
	}

	/** Its primitive result read as an Object: boxed back. */
	public static Object asObject() throws Exception {
		Method m = R.class.getMethod("add", int.class, int.class);
		return m.invoke(null, 2, 3);
	}

	// ---- (6) second case: the call's handler only rethrows the cause.

	public static int iteHandler(int x) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		try {
			return (Integer) m.invoke(null, x, 2);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	/** Neither case: the target may throw and nothing unwraps it. */
	public static int noHandler(int x) throws Exception {
		Method m = R.class.getMethod("add", int.class, int.class);
		return (Integer) m.invoke(null, x, 2);
	}

	/** A handler that catches what the target can throw. */
	public static int broadHandler(int x) {
		try {
			Method m = R.class.getMethod("add", int.class, int.class);
			return (Integer) m.invoke(null, x, 2);
		} catch (Exception e) {
			return -1;
		}
	}

	/** A handler that does more than rethrow the cause. */
	public static int loggingHandler(int x) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		try {
			return (Integer) m.invoke(null, x, 2);
		} catch (InvocationTargetException e) {
			hits++;
			throw e.getCause();
		}
	}

	// ---- (1) resolution.

	public static int unresolved(int x) throws Throwable {
		Method m = R.class.getMethod("missing", int.class);
		try {
			return (Integer) m.invoke(null, x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	public static int computedName(String name) throws Throwable {
		Method m = R.class.getMethod(name, int.class, int.class);
		try {
			return (Integer) m.invoke(null, 1, 2);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	// ---- (2) access: a private target from its own class, and from another (Other.java).

	public static int ownSecret(int x) throws Throwable {
		Method m = R.class.getDeclaredMethod("secret", int.class);
		m.setAccessible(true);
		try {
			return (Integer) m.invoke(null, x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	// ---- (3) the receiver: its static type, and null.

	public static int instRecv(R r, int x) throws Throwable {
		Method m = R.class.getMethod("inst", int.class);
		try {
			return (Integer) m.invoke(r, x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	public static int instObject(Object r, int x) throws Throwable {
		Method m = R.class.getMethod("inst", int.class);
		try {
			return (Integer) m.invoke(r, x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	public static int instNew(int x) throws Throwable {
		Method m = R.class.getMethod("inst", int.class);
		try {
			return (Integer) m.invoke(new R(), x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	// ---- (4) the arguments.

	/** A wrapper of another type for a primitive: accepted only by widening (P17). */
	public static long widened(int x) throws Throwable {
		Method m = R.class.getMethod("widen", long.class);
		try {
			return (Long) m.invoke(null, Integer.valueOf(x));
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	/** null for a primitive parameter. */
	public static int nullPrimitive() throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		try {
			return (Integer) m.invoke(null, null, 2);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	/** A reference argument whose static type the parameter does not accept. */
	public static String wrongReference(Object o) throws Throwable {
		Method m = R.class.getMethod("echo", String.class);
		try {
			return (String) m.invoke(null, o);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	/** A reference argument of the parameter's type, and a null one. */
	public static String reference(String s) throws Throwable {
		Method m = R.class.getMethod("echo", String.class);
		try {
			return (String) m.invoke(null, s) + m.invoke(null, (Object) null);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	/** The argument count does not match. */
	public static int arity(int x) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		try {
			return (Integer) m.invoke(null, x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	/** An argument array built before a loop and passed in the loop: refused. */
	public static int inLoop(int n) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		Object[] args = {n, 2};
		int sum = 0;
		try {
			for (int i = 0; i < n; i++) {
				sum += (Integer) m.invoke(null, args);
			}
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
		return sum;
	}

	/** An argument array another call may write before the reflective one: refused. */
	public static int escaping(int x) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		Object[] args = {x, 2};
		touch(args);
		try {
			return (Integer) m.invoke(null, args);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	static void touch(Object[] a) {
		a[0] = 9;
	}

	/** An unboxed argument: a box the method receives, not proven non-null. */
	public static int boxArg(Integer b) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		try {
			return (Integer) m.invoke(null, b, 2);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	// ---- (5) the invoke kind, and a void target.

	public static void voidTarget(int x) throws Throwable {
		Method m = R.class.getMethod("sink", int.class);
		try {
			m.invoke(null, x);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	public static int viaInterface(Runnable r) throws Throwable {
		Method m = Runnable.class.getMethod("run");
		try {
			m.invoke(r);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
		return 0;
	}

	// ---- Peeling: Method.invoke of Method.invoke, each layer unwrapped.

	public static int peeled(int x) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		Method inv = Method.class.getMethod("invoke", Object.class, Object[].class);
		try {
			return (Integer) inv.invoke(m, null, new Object[] {x, 2});
		} catch (InvocationTargetException e) {
			try {
				throw e.getCause();
			} catch (InvocationTargetException e2) {
				throw e2.getCause();
			}
		}
	}

	/** One unwrapping handler for two layers: the inner exception escapes wrapped. */
	public static int peeledOnce(int x) throws Throwable {
		Method m = R.class.getMethod("add", int.class, int.class);
		Method inv = Method.class.getMethod("invoke", Object.class, Object[].class);
		try {
			return (Integer) inv.invoke(m, null, new Object[] {x, 2});
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	// ---- Recursion: a result of one reflective call as another's argument and handle.

	public static int nested(int x) throws Throwable {
		Method valueOf = Integer.class.getMethod("valueOf", int.class);
		Method m = R.class.getMethod("add", int.class, int.class);
		try {
			return (Integer) m.invoke(null, (Integer) valueOf.invoke(null, x), 2);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	public static int handleByReflection(int x) throws Throwable {
		Method getMethod = Class.class.getMethod("getMethod", String.class, Class[].class);
		try {
			Method m = (Method) getMethod.invoke(R.class, "add", new Class[] {int.class, int.class});
			return (Integer) m.invoke(null, x, 2);
		} catch (InvocationTargetException e) {
			throw e.getCause();
		}
	}

	// ---- A framework target (P16) on a receiver proven non-null.

	public static String clearLocal() throws Exception {
		StringBuilder sb = new StringBuilder("ab");
		Method m = StringBuilder.class.getMethod("setLength", int.class);
		m.invoke(sb, 0);
		return sb.append('c').toString();
	}

	public static void clearVia(StringBuilder sb) throws Exception {
		Method m = StringBuilder.class.getMethod("setLength", int.class);
		m.invoke(sb, 0);
	}

	/** A target that cannot throw, in a try range whose handler catches something else. */
	public static Object guarded() {
		try {
			Method m = R.class.getMethod("add", int.class, int.class);
			return m.invoke(null, 2, 3);
		} catch (ReflectiveOperationException e) {
			return null;
		}
	}

	// ---- (6) first case: what the evaluated path names and initialises.

	/**
	 * A target whose class's initialisation fails: Method.invoke throws the
	 * ExceptionInInitializerError unwrapped, as the direct call does, so the call is made
	 * direct, but its block keeps the handler that catches it.
	 */
	public static String initFails() {
		Method m;
		try {
			m = Boom.class.getMethod("f");
		} catch (NoSuchMethodException e) {
			return "nsme";
		}
		try {
			m.invoke(null);
			return "ok";
		} catch (Throwable t) {
			return "caught " + t.getClass().getName();
		}
	}

	public static void viaBoom() {
		Boom.f();
	}

	/**
	 * A target whose path starts an initialisation that fails: Method.invoke wraps the
	 * error in InvocationTargetException, the direct call would not.
	 */
	public static int initFailsInside() throws Exception {
		Method m = R.class.getMethod("viaBoom");
		try {
			m.invoke(null);
			return 1;
		} catch (InvocationTargetException e) {
			return 2;
		}
	}

	public static void enc() {
		java.util.Base64.getEncoder();
	}

	/**
	 * A target that names an API-26 member, at min-sdk 21: on an older device it throws a
	 * linkage error, which Method.invoke wraps.
	 */
	public static String apiLevel() {
		try {
			Method m = R.class.getMethod("enc");
			m.invoke(null);
			return "new device";
		} catch (InvocationTargetException e) {
			return "old device: " + e.getCause();
		} catch (Exception e) {
			return "other";
		}
	}

	/**
	 * A peeled layer whose inner argument array holds primitives: the outer Method.invoke
	 * cannot pass it as an Object[] and throws IllegalArgumentException.
	 */
	public static String peelPrimitive() throws Throwable {
		Method m = R.class.getMethod("echo", String.class);
		Method inv = Method.class.getMethod("invoke", Object.class, Object[].class);
		try {
			inv.invoke(m, null, new int[1]);
			return "direct";
		} catch (InvocationTargetException e) {
			try {
				throw e.getCause();
			} catch (InvocationTargetException e2) {
				throw e2.getCause();
			}
		}
	}

	@SuppressWarnings("unchecked")
	static <T extends Throwable> void sneak(Throwable t) throws T {
		throw (T) t;
	}

	/** Throws an IOException it does not declare. */
	public static String sneaky() {
		R.<RuntimeException>sneak(new java.io.IOException("x"));
		return "ok";
	}

	/**
	 * Another handler of the call catches a checked exception the program target does not
	 * declare but throws: in the original the unwrapping handler rethrows it past that one.
	 */
	public static String sneakyCaller(boolean flag) throws Throwable {
		Method m = R.class.getMethod("sneaky");
		try {
			Object r = m.invoke(null);
			if (flag) {
				throw new java.io.IOException("y");
			}
			return (String) r;
		} catch (InvocationTargetException e) {
			throw e.getCause();
		} catch (java.io.IOException e) {
			return "caught";
		}
	}

	// ---- A JDK member only the JVM helper evaluates (docs/DEOBF.md §3.4).

	public static String big() {
		return new java.math.BigInteger("12").toString();
	}

	// ---- The collapse of Boxed.valueOf(x).xxxValue().

	public static int unbox(String s) {
		return Integer.valueOf(Integer.parseInt(s)).intValue();
	}

	public static long unboxOther(int x) {
		return Integer.valueOf(x).longValue();
	}

	// ---- Reflective scaffolding (§7.3).

	public static void scaffold() throws Exception {
		R.class.getDeclaredMethod("secret", int.class).setAccessible(true);
		R.class.getMethod("add", int.class, int.class);
	}

	public static void frameworkScaffold() throws Exception {
		String.class.getMethod("trim");
	}

	public static void forNames() throws Exception {
		Class.forName("java.lang.String");
		Class.forName("r.R");
	}
}
