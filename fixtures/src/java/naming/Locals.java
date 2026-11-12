package fx.java.naming;

import android.content.Intent;
import android.content.SharedPreferences;
import android.os.BaseBundle;
import android.os.Bundle;
import android.os.PersistableBundle;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.Map;
import java.util.Properties;
import java.util.concurrent.atomic.AtomicInteger;
import org.json.JSONObject;

/**
 * One site per local-name rule of the smart-naming plugin (docs/PLUGINS.md section 6.3). Each
 * local is read twice so that it survives as a variable; the comment gives the name the
 * plugin proposes where no debug info names it (the release and R8 variants).
 */
public class Locals {

    /** A context with a string-keyed service lookup; the rule needs no android.* class. */
    public static class Ctx {
        public Object getSystemService(String name) {
            return name.length() > 4 ? name : null;
        }
    }

    public String secretValue = "hidden";

    /** getSystemService from the table: connectivityManager. */
    public static String knownService(Ctx ctx) {
        Object manager = ctx.getSystemService("connectivity");
        return manager == null ? "none" : manager.toString();
    }

    /** getSystemService outside the table: myThingService. */
    public static String otherService(Ctx ctx) {
        Object service = ctx.getSystemService("my_thing");
        return service == null ? "none" : service.toString();
    }

    /** Class.getMethod: parseIntMethod. */
    public static String methodLookup() throws Exception {
        Method method = Integer.class.getMethod("parseInt", String.class);
        return method.getName() + method.getParameterCount();
    }

    /** Class.getDeclaredField: secretValueField. */
    public static String fieldLookup() throws Exception {
        Field field = Locals.class.getDeclaredField("secretValue");
        return field.getName() + field.getModifiers();
    }

    /** Intent.getStringExtra: c2Url; Intent.hasExtra: hasPayload. */
    public static String intent(Intent intent) {
        String url = intent.getStringExtra("c2_url");
        boolean present = intent.hasExtra("payload");
        if (present) {
            System.out.println(present);
        }
        return url == null ? "none" + present : url + url.length();
    }

    /** Bundle.containsKey: hasPayloadReady; Bundle.getString: botId. */
    public static String bundle(Bundle bundle) {
        boolean ready = bundle.containsKey("payload_ready");
        String id = bundle.getString("bot_id");
        if (ready) {
            System.out.println(ready);
        }
        return id == null ? "none" + ready : id + id.length();
    }

    /** BaseBundle.getString: userName. */
    public static String baseBundle(BaseBundle bundle) {
        String name = bundle.getString("user-name");
        return name == null ? "none" : name + name.length();
    }

    /** PersistableBundle.getString: text (the namespace is trimmed). */
    public static String persistableBundle(PersistableBundle bundle) {
        String text = bundle.getString("android.intent.extra.TEXT");
        return text == null ? "none" : text + text.length();
    }

    /** SharedPreferences.getString: token; SharedPreferences.contains: hasDeviceId. */
    public static String prefs(SharedPreferences prefs) {
        String token = prefs.getString("token", null);
        boolean known = prefs.contains("com.bad.sample.DEVICE_ID");
        if (known) {
            System.out.println(known);
        }
        return token == null ? "none" + known : token + token.length();
    }

    /** JSONObject.isNull: isDeviceIdNull; JSONObject.has: hasCommand; optString: label. */
    public static String json(JSONObject json) {
        boolean missing = json.isNull("device_id");
        boolean present = json.has("command");
        String label = json.optString("label");
        if (missing) {
            System.out.println(present);
        }
        if (present) {
            System.out.println(missing);
        }
        return label + label.length() + missing + present;
    }

    /**
     * Map.get: command; Map.containsKey: hasTarget; HashMap.getOrDefault: classValue. The
     * values are Objects: a cast's result is defined by the cast, which names nothing.
     */
    public static String map(Map<String, Object> map, HashMap<String, Object> hash) {
        Object command = map.get("command");
        boolean target = map.containsKey("target");
        Object other = hash.getOrDefault("class", "x");
        if (target) {
            System.out.println(target);
        }
        return "" + command + command + target + other + other.hashCode();
    }

    /** An array: strArr. */
    public static String array(String text) {
        String[] parts = text.split(",");
        return parts.length + parts[0];
    }

    /** A local of an obfuscated type extending Worker: worker. */
    public static String hierarchyClass(int n) {
        ab job = new ab(n);
        job.work();
        return job.toString() + job.hashCode();
    }

    /** A local of an obfuscated type implementing Runnable: runnableImpl. */
    public static int hierarchyInterface(int n) {
        ac task = new ac(n);
        task.run();
        return task.count + task.hashCode();
    }

    /** Debug-info names the printer does not take (restricted identifiers): counter, props. */
    public static String restricted(int n) {
        AtomicInteger var = new AtomicInteger(n);
        Properties record = new Properties();
        record.setProperty("n", var.toString());
        var.incrementAndGet();
        return record.getProperty("n") + var.get();
    }

    /** Two locals of one base: str1 and str2 with numbering on, str and str2 off. */
    public static String duplicates(String a, String b) {
        String first = a.trim();
        String second = b.trim();
        return first + second + first.length() + second.length();
    }
}

/** A worker with a meaningful name. */
class Worker {
    int done;

    void work() {
        done++;
    }
}

/** An obfuscated subclass of Worker. */
class ab extends Worker {
    final int size;

    ab(int size) {
        this.size = size;
    }

    @Override
    public String toString() {
        return "ab" + size + done;
    }
}

/** An obfuscated Runnable. */
class ac implements Runnable {
    int count;

    ac(int count) {
        this.count = count;
    }

    @Override
    public void run() {
        count++;
    }
}
