package org.json;

import java.util.HashMap;
import java.util.Map;

/** A stand-in for the library class (see android.content.Intent). */
public class JSONObject {
    private final Map<String, Object> map = new HashMap<>();

    public JSONObject put(String key, Object value) {
        map.put(key, value);
        return this;
    }

    public boolean has(String key) {
        return map.containsKey(key);
    }

    public boolean isNull(String key) {
        return map.get(key) == null;
    }

    public String optString(String key) {
        Object v = map.get(key);
        return v == null ? "" : v.toString();
    }
}
