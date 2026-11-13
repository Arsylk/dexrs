package r;

/** The JVM side of the reflection tests: `name=value` or `name!exception`. Never dexed. */
public class RunR {
    interface Case {
        Object run() throws Exception;
    }

    static void out(String name, Case c) {
        try {
            Object v = c.run();
            System.out.println(name + "=" + v);
        } catch (Throwable t) {
            System.out.println(name + "!" + t.getClass().getName());
        }
    }

    public static void main(String[] args) {
        out("privateWithAccess", Refl::privateWithAccess);
        out("privateWithoutAccess", Refl::privateWithoutAccess);
        out("maybeAccessibleTrue", () -> Refl.maybeAccessible(true));
        out("maybeAccessibleFalse", () -> Refl.maybeAccessible(false));
        out("accessibleThenNot", Refl::accessibleThenNot);
        out("publicStatic", Refl::publicStatic);
        out("protectedSamePackage", Refl::protectedSamePackage);
        out("instance", Refl::instance);
        out("virtualDispatch", Refl::virtualDispatch);
        out("nullReceiver", Refl::nullReceiver);
        out("wrongReceiver", Refl::wrongReceiver);
        out("widening", Refl::widening);
        out("nullPrimitive", Refl::nullPrimitive);
        out("wrongCount", Refl::wrongCount);
        out("wrongType", Refl::wrongType);
        out("throwing", Refl::throwing);
        out("notThrowing", Refl::notThrowing);
        out("abstractNew", Refl::abstractNew);
        out("newInstance", Refl::newInstance);
        out("newString", Refl::newString);
        out("fieldStatic", Refl::fieldStatic);
        out("fieldInstance", Refl::fieldInstance);
        out("fieldWidened", Refl::fieldWidened);
        out("fieldNullReceiver", Refl::fieldNullReceiver);
        out("className", Refl::className);
        out("frameworkInvoke", Refl::frameworkInvoke);
        out("unresolved", Refl::unresolved);
    }
}
