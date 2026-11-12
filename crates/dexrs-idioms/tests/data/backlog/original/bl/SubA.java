package bl;

// What R8's staticized methods do: an invoke-super through the parameter. Java has no other
// form for it than an instance helper of the class calling super.
public class SubA extends SupA {
    public String greet(int i) {
        return "B";
    }

    public void bump() {
        count += 100;
    }

    public String risky(String s) throws java.io.IOException {
        return "sub";
    }

    public static String callGreet(SubA s, int i) {
        return s.dexrs$super$greet(i);
    }

    public static int callBump(SubA s) {
        s.dexrs$super$bump();
        s.dexrs$super$bump();
        return s.count;
    }

    public static String callRisky(SubA s, String x) throws java.io.IOException {
        return s.dexrs$super$risky(x);
    }

    private String dexrs$super$greet(int i) {
        return super.greet(i);
    }

    private void dexrs$super$bump() {
        super.bump();
    }

    private String dexrs$super$risky(String s) throws java.io.IOException {
        return super.risky(s);
    }
}
