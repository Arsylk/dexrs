// dex-rs deobfuscation fixture, set trust (docs/DEOBF.md section 13.1); fixtures/src/deobf/README.md.
package gs;

import java.lang.reflect.Field;

/**
 * gson's reflective binding ({@code ReflectiveTypeAdapterFactory}): every declared field of the
 * target's run-time class whose name is one of {@code names} is set by reflection. The facts
 * cannot name that class beyond {@code Bean} and its subclasses, nor the field.
 */
public final class Binder {
    private Binder() {
    }

    public static int bind(Bean target, String[] names, Object[] values) throws IllegalAccessException {
        int bound = 0;
        for (Field f : target.getClass().getDeclaredFields()) {
            for (int i = 0; i < names.length && i < values.length; i++) {
                if (f.getName().equals(names[i])) {
                    f.setAccessible(true);
                    f.set(target, values[i]);
                    bound++;
                }
            }
        }
        return bound;
    }
}
