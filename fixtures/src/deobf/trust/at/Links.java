// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package at;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.concurrent.atomic.AtomicReferenceFieldUpdater;

/**
 * An {@code AtomicReferenceFieldUpdater} held in a static (kotlinx.atomicfu, guava's
 * {@code AbstractFuture}), its field found by reflection: the first volatile field of
 * {@code Node}. The updater writes only volatile instance fields (docs/DEOBF.md section 4.3,
 * section 3.6 P18); the lookup that finds the field may obtain any field of {@code Node}, its
 * table included (section 4.4), which only trust-statics sets aside (section 4.1 (b)).
 */
public final class Links {
    static final AtomicReferenceFieldUpdater<Node, Object> STATE = updater();

    private Links() {
    }

    private static AtomicReferenceFieldUpdater<Node, Object> updater() {
        for (Field f : Node.class.getDeclaredFields()) {
            if (Modifier.isVolatile(f.getModifiers())) {
                return AtomicReferenceFieldUpdater.newUpdater(Node.class, Object.class, f.getName());
            }
        }
        throw new IllegalStateException("no volatile field");
    }

    public static Object swap(Node node, Object update) {
        return STATE.getAndSet(node, update);
    }
}
