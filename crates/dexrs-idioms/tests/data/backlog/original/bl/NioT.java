package bl;

public class NioT {
    public int n;

    public NioT(int i) throws java.io.IOException {
        if (i < 0) {
            throw new java.io.IOException();
        }
        n = i;
    }

    public NioT(String s) {
    }
}
