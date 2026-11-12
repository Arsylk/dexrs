package android.os;

import java.util.HashMap;
import java.util.Map;

/** A stand-in for the framework class (see Intent). */
public class BaseBundle {
    final Map<String, String> values = new HashMap<>();

    public void putString(String key, String value) {
        values.put(key, value);
    }

    public String getString(String key) {
        return values.get(key);
    }

    public boolean containsKey(String key) {
        return values.containsKey(key);
    }
}
