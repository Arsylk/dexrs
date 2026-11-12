package bl;

// A `throw null` body the program calls: the exception comes before NSide's constructor runs.
public class ThnCalled extends NSide {
    public ThnCalled() {
        super((String) Log.npe());
    }
}
