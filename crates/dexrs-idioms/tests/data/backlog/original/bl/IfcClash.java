package bl;

// The DEX's order: note("clash") runs before A is stored (in a lambda, a synthetic method);
// the interface declares dexrs$clinit itself, so the export's helper is dexrs$clinit$2.
public interface IfcClash {
    String A = ((java.util.function.Supplier<String>) () -> {
        Log.note("clash");
        return "k";
    }).get();

    static String dexrs$clinit() {
        return "declared";
    }
}
