package r;

import java.lang.reflect.Method;

/** Reflective calls from a class other than the target's (DEOBF §8.1's checks one by one). */
public class Refl {
    public static int privateWithAccess() throws Exception {
        Method m = Target.class.getDeclaredMethod("secret", int.class);
        m.setAccessible(true);
        return (Integer) m.invoke(null, 20);
    }

    public static int privateWithoutAccess() throws Exception {
        Method m = Target.class.getDeclaredMethod("secret", int.class);
        return (Integer) m.invoke(null, 20);
    }

    public static int maybeAccessible(boolean flag) throws Exception {
        Method m = Target.class.getDeclaredMethod("secret", int.class);
        if (flag) {
            m.setAccessible(true);
        }
        return (Integer) m.invoke(null, 20);
    }

    public static int accessibleThenNot() throws Exception {
        Method m = Target.class.getDeclaredMethod("secret", int.class);
        m.setAccessible(true);
        m.setAccessible(false);
        return (Integer) m.invoke(null, 20);
    }

    public static int publicStatic() throws Exception {
        return (Integer) Target.class.getMethod("twice", int.class).invoke(null, 21);
    }

    public static int protectedSamePackage() throws Exception {
        return (Integer) Target.class.getDeclaredMethod("prot", int.class).invoke(null, 1);
    }

    public static int instance() throws Exception {
        return (Integer) Target.class.getMethod("inst", int.class).invoke(new Target(), 1);
    }

    public static int virtualDispatch() throws Exception {
        return (Integer) Target.class.getMethod("inst", int.class).invoke(new Sub(), 1);
    }

    public static int nullReceiver() throws Exception {
        return (Integer) Target.class.getMethod("inst", int.class).invoke(null, 1);
    }

    public static int wrongReceiver() throws Exception {
        return (Integer) Target.class.getMethod("inst", int.class).invoke("x", 1);
    }

    public static long widening() throws Exception {
        return (Long) Target.class.getMethod("wide", long.class).invoke(null, 41);
    }

    public static int nullPrimitive() throws Exception {
        return (Integer) Target.class.getMethod("twice", int.class).invoke(null, (Object) null);
    }

    public static int wrongCount() throws Exception {
        return (Integer) Target.class.getMethod("twice", int.class).invoke(null);
    }

    public static int wrongType() throws Exception {
        return (Integer) Target.class.getMethod("twice", int.class).invoke(null, "21");
    }

    public static int throwing() throws Exception {
        return (Integer) Target.class.getMethod("boom", int.class).invoke(null, 1);
    }

    public static int notThrowing() throws Exception {
        return (Integer) Target.class.getMethod("boom", int.class).invoke(null, 0);
    }

    public static Object abstractNew() throws Exception {
        return Abs.class.getConstructor().newInstance();
    }

    public static int newInstance() throws Exception {
        return Target.class.getConstructor(int.class).newInstance(9).f;
    }

    public static String newString() throws Exception {
        return String.class.getConstructor(char[].class).newInstance(new char[] {'h', 'i'});
    }

    public static int fieldStatic() throws Exception {
        return Target.class.getField("S").getInt(null);
    }

    public static int fieldInstance() throws Exception {
        return Target.class.getField("f").getInt(new Target(4));
    }

    public static long fieldWidened() throws Exception {
        return Target.class.getField("f").getLong(new Target(4));
    }

    public static int fieldNullReceiver() throws Exception {
        return Target.class.getField("f").getInt(null);
    }

    public static String className() throws Exception {
        return Class.forName("r.Target").getName();
    }

    public static String frameworkInvoke() throws Exception {
        return (String) Class.forName("java.lang.String").getMethod("valueOf", int.class).invoke(null, 42);
    }

    public static int unresolved() throws Exception {
        return (Integer) Target.class.getMethod("nope", int.class).invoke(null, 1);
    }
}
