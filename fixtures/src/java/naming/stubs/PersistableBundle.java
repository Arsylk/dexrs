package android.os;

/** A stand-in for the framework class (see Intent). */
public final class PersistableBundle extends BaseBundle {
    public long getLong(String key) {
        String v = values.get(key);
        return v == null ? 0L : (long) v.hashCode();
    }
}
