package tx;

/** The request that started the constant locals pass: one literal into three fields. */
public class Flags {
    boolean prop1;
    boolean prop2;
    boolean prop3;

    void fn() {
        boolean bool1 = true;
        this.prop1 = bool1;
        this.prop2 = bool1;
        this.prop3 = bool1;
    }
}
