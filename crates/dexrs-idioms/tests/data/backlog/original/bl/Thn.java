package bl;

public class Thn extends NB {
    public Thn(String s) {
        super(s);
    }

    // R8 proved it never called and left `throw null` without a super(..) call: the
    // exception is raised before NB's constructor would run.
    private Thn(int i) {
        super((String) Log.npe());
    }
}
