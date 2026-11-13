// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package at;

/** A node of a lock-free list: a volatile instance field written through an updater, and a key table. */
public final class Node {
    static long[] K = new long[2];

    static {
        K[0] = 1402344027L;
        K[1] = 91529591L;
    }

    volatile Object state;
}
