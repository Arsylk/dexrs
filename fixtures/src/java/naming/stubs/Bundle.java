package android.os;

/** A stand-in for the framework class (see Intent). */
public final class Bundle extends BaseBundle {
    public int getInt(String key) {
        String v = values.get(key);
        return v == null ? 0 : v.length();
    }
}
