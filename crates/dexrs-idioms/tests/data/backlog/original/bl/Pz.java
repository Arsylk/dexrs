package bl;

// The smali's anonymous class bl.Pz$1 is named by another unit (PzUse), so the export makes
// it a member class under a name the alias table derives (C<id>, its field f<id>); the test
// writes those names in place of __ANON__ and __FIELD__, so that the subjects and the
// projection of make()'s result (a named class and its fields) match.
public class Pz {
    public static Runnable make(String s) {
        return new __ANON__(s);
    }

    static class __ANON__ implements Runnable {
        final String __FIELD__;

        __ANON__(String s) {
            __FIELD__ = s;
        }

        public void run() {
            System.out.println(__FIELD__);
        }
    }
}
