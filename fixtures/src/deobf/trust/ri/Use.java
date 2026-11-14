// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package ri;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;

/**
 * Reflective calls of instance methods whose declaring class has an observable static
 * initialiser (docs/DEOBF.md section 8.2 (3), decision D2 of plugin run P4c). On ART,
 * Method.invoke initialises the declaring class before it checks the receiver; a direct call
 * on a null receiver initialises nothing, and a direct call of an interface method never
 * initialises the interface. The call is made direct only where the receiver is proven non-null
 * and the declaring class is a class, or where the declaring class's initialisation is
 * guaranteed at the call.
 */
public final class Use {
    /** What the static initialisers of Target (1), Iface (100) and Impl (1000) added. */
    static int log;

    private Use() {
    }

    /** Adds k to the log and returns it. */
    static int mark(int k) {
        log += k;
        return k;
    }

    /** Stays reflective: t may be null and nothing here initialises Target. */
    public static int maybeNull(Target t) throws Exception {
        Method m = Target.class.getMethod("value");
        return (Integer) m.invoke(t);
    }

    /** Made direct: the receiver is a new instance of the class. */
    public static int fresh() throws Exception {
        Target t = new Target();
        Method m = Target.class.getMethod("value");
        return (Integer) m.invoke(t);
    }

    /** Made direct: the read of Target.K initialises Target before the call. */
    public static int afterRead(Target t) throws Exception {
        int k = Target.K;
        Method m = Target.class.getMethod("value");
        return k + (Integer) m.invoke(t);
    }

    /**
     * Stays reflective: the receiver is a new instance, but the target is an interface's
     * method, and the interface's initialisation, which Method.invoke starts, is not
     * guaranteed here.
     */
    public static int viaInterface() throws Throwable {
        Iface i = new Impl();
        Method m = Iface.class.getMethod("get");
        try {
            return (Integer) m.invoke(i);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }

    /** Made direct: the read of Iface.Y initialises the interface before the call. */
    public static int viaInterfaceAfterRead() throws Throwable {
        int y = Iface.Y;
        Iface i = new Impl();
        Method m = Iface.class.getMethod("get");
        try {
            return y + (Integer) m.invoke(i);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }
}
