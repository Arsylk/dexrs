// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package ri;

/**
 * An interface whose initialisation the oracle observes: it counts in {@link Use#log}. It
 * declares no default method, so initialising a class that implements it does not initialise
 * it (JLS 12.4.1).
 */
public interface Iface {
    /** Not a constant variable: reading it initialises the interface. */
    int Y = Use.mark(100);

    /** The method called by reflection. */
    int get();
}
