package bl;

public class CallThn {
    public static String run() {
        try {
            new ThnCalled();
            return "made";
        } catch (NullPointerException e) {
            return "npe";
        }
    }
}
