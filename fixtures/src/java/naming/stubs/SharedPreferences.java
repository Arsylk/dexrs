package android.content;

/** A stand-in for the framework interface (see Intent). */
public interface SharedPreferences {
    String getString(String key, String defValue);

    boolean contains(String key);
}
