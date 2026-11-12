package bl;

// d8 kept A's value in a register for B; A holds it for the rest of the initialiser.
public interface IfcReg {
    String A = Log.make("r");

    String B = dexrs$clinit();

    private static String dexrs$clinit() {
        Log.note("mid");
        return String.valueOf(A.length());
    }
}
