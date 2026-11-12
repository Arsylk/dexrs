package bl;

public class SupA {
    public int count;

    public String greet(int i) {
        return "A" + i;
    }

    public void bump() {
        count++;
    }

    public String risky(String s) throws java.io.IOException {
        if (s == null) {
            throw new java.io.IOException("null");
        }
        return s;
    }
}
