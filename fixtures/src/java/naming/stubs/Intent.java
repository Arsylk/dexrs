package android.content;

import java.util.HashMap;
import java.util.Map;

/**
 * A stand-in for the framework class (the fixture build compiles without android.jar, and the
 * execution oracle runs without it): the smart-naming plugin keys its lookups on this name
 * (docs/PLUGINS.md section 6.3).
 */
public class Intent {
    private final Map<String, String> extras = new HashMap<>();

    public Intent putExtra(String key, String value) {
        extras.put(key, value);
        return this;
    }

    public String getStringExtra(String key) {
        return extras.get(key);
    }

    public boolean hasExtra(String key) {
        return extras.containsKey(key);
    }
}
