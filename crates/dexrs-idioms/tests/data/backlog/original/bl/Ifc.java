package bl;

// The DEX's order, field by field: each initialiser runs what the DEX's <clinit> runs after
// the previous store and before its own (A stored, then peekIfc() sees A set and B unset).
// The statements run in lambdas (synthetic methods, no subjects of their own), not in the
// export's helpers.
public interface Ifc {
    String A = Log.make("a");

    java.util.List B = ((java.util.function.Supplier<java.util.List>) () -> {
        Log.peekIfc();
        return new java.util.ArrayList();
    }).get();

    int C = ((java.util.function.IntSupplier) () -> {
        Log.note("c");
        return Log.count();
    }).getAsInt();
}
