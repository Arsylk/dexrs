package bl;

public class PrivBase {
    public int n;

    private PrivBase() {
    }

    public PrivBase(int n) {
        this.n = n;
    }

    public static PrivBase make() {
        return new PrivBase();
    }
}
