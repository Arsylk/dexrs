package bl;

public class SubClash extends SupA {
    public String dexrs$super$greet(int i) {
        return "declared";
    }

    public static String callGreet(SubClash s, int i) {
        return s.dexrs$super$greet$2(i);
    }

    public String greetOther(SubClash s, int i) {
        return s.dexrs$super$greet$2(i);
    }

    private String dexrs$super$greet$2(int i) {
        return super.greet(i);
    }
}
