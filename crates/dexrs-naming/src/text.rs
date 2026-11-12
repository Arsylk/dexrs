//! Names from the string arguments of known calls (`TypeNameInference.java` of
//! `jadx-smart-var-naming` 1.1.2): keys of keyed lookups, system service names and
//! reflectively looked-up member names.

use dexrs_ast::is_reserved_word;

use crate::known::capitalize_first;

/// jadx's `NameMapper.isValidAndPrintable`: a Java identifier that is no reserved word and
/// whose every character is printable ASCII (U+0020 to U+007E), so `[A-Za-z_$][A-Za-z0-9_$]*`.
/// Every proposal the plugin makes passes it.
#[must_use]
pub fn is_valid_and_printable(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    let start = |b: u8| b.is_ascii_alphabetic() || b == b'_' || b == b'$';
    s.is_ascii()
        && start(first)
        && bytes.all(|b| start(b) || b.is_ascii_digit())
        && !is_reserved_word(s)
}

/// The variable name a string key gives (`TypeNameInference.keyStringToVarBase`): the key
/// trimmed (Java's `trim`, code units up to U+0020), a namespace dropped (`android.`,
/// `androidx.`, `com.`, `org.` or `net.` up to the last `.`), then its runs of ASCII letters
/// and digits joined in camel case (a run of capitals alone in lower case), `value` put
/// before a leading digit and `Value` after a reserved word: `c2_url` gives `c2Url`,
/// `com.bad.sample.DEVICE_ID` gives `deviceId`, `class` gives `classValue`.
#[must_use]
pub fn key_to_var_base(key: &str) -> Option<String> {
    let trimmed = key.trim_matches(|c: char| c <= ' ');
    let clean = trim_key_namespace(trimmed);
    if clean.is_empty() {
        return None;
    }
    let mut name = String::with_capacity(clean.len());
    let mut token = String::new();
    for c in clean.chars() {
        if c.is_ascii_alphanumeric() {
            token.push(c);
        } else {
            append_key_token(&mut name, &mut token);
        }
    }
    append_key_token(&mut name, &mut token);
    if name.is_empty() {
        return None;
    }
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert_str(0, "value");
    }
    if is_reserved_word(&name) {
        name.push_str("Value");
    }
    is_valid_and_printable(&name).then_some(name)
}

/// `key` without a leading `android.`, `androidx.`, `com.`, `org.` or `net.` namespace: the
/// part after its last `.`.
fn trim_key_namespace(key: &str) -> &str {
    let namespaced = ["android.", "androidx.", "com.", "org.", "net."]
        .iter()
        .any(|p| key.starts_with(p));
    match key.rfind('.') {
        Some(i) if namespaced && i > 0 => key.get(i + 1..).unwrap_or(""),
        _ => key,
    }
}

/// Appends the run `token` to `name` in camel case and clears it.
fn append_key_token(name: &mut String, token: &mut String) {
    if token.is_empty() {
        return;
    }
    let first = name.is_empty();
    let has_lower = token.bytes().any(|b| b.is_ascii_lowercase());
    let has_upper = token.bytes().any(|b| b.is_ascii_uppercase());
    let normalized = if has_upper && !has_lower {
        token.to_ascii_lowercase()
    } else {
        token.clone()
    };
    if first {
        name.push_str(&crate::known::lower_first(&normalized));
    } else {
        name.push_str(&capitalize_first(&normalized));
    }
    token.clear();
}

/// `prefix` before `base` in camel case, unless `base` already starts with it followed by a
/// capital (`TypeNameInference.withBooleanPrefix`): `has` and `token` give `hasToken`.
pub(crate) fn with_boolean_prefix(prefix: &str, base: &str) -> String {
    if let Some(rest) = base.strip_prefix(prefix) {
        if rest.starts_with(|c: char| c.is_ascii_uppercase()) {
            return base.to_owned();
        }
    }
    format!("{prefix}{}", capitalize_first(base))
}

/// `base` and `suffix`, when that is valid and printable.
pub(crate) fn with_suffix(base: &str, suffix: &str) -> Option<String> {
    let name = format!("{base}{suffix}");
    is_valid_and_printable(&name).then_some(name)
}

/// The variable name of a reflective lookup of the member named `member`
/// (`TypeNameInference.reflectionMemberNameToVarBase`): the name and `suffix` (`Method` or
/// `Field`) when valid and printable, else the name with every character that cannot stand
/// in an identifier dropped and the next one capitalised (`member` before a leading
/// identifier part that cannot start one), and `suffix`: `do-work` gives `doWorkMethod`,
/// `1field` gives `member1fieldField`.
///
/// Java's identifier classes are approximated outside ASCII: an alphanumeric character
/// counts as an identifier part and any other as a separator. A kept non-ASCII character
/// makes the result unprintable, so no name results either way, except where Java keeps a
/// character this treats as a separator (currency symbols, connecting punctuation and
/// combining marks outside ASCII), for which this proposes a name where the plugin did not.
#[must_use]
pub fn member_to_var_base(member: &str, suffix: &str) -> Option<String> {
    if member.is_empty() {
        return None;
    }
    let direct = format!("{member}{suffix}");
    if is_valid_and_printable(&direct) {
        return Some(direct);
    }
    let sanitized = sanitize_member_name(member)?;
    with_suffix(&sanitized, suffix)
}

/// Whether `c` may start a Java identifier (approximated outside ASCII).
fn is_identifier_start(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphabetic() || c == '$' || c == '_'
    } else {
        c.is_alphabetic()
    }
}

/// Whether `c` may stand in a Java identifier and is printable (approximated outside ASCII).
fn is_identifier_part(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || c == '$' || c == '_'
    } else {
        c.is_alphanumeric()
    }
}

/// `TypeNameInference.sanitizeMemberName`.
fn sanitize_member_name(member: &str) -> Option<String> {
    let mut out = String::with_capacity(member.len());
    let mut capitalize_next = false;
    for c in member.chars() {
        if out.is_empty() {
            if is_identifier_start(c) {
                out.push(c);
            } else if is_identifier_part(c) {
                out.push_str("member");
                out.push(c);
            }
            continue;
        }
        if is_identifier_part(c) {
            out.push(if capitalize_next {
                c.to_ascii_uppercase()
            } else {
                c
            });
            capitalize_next = false;
        } else {
            capitalize_next = true;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The variable name of `getSystemService(name)`: the plugin's table of 43 services, else
/// the key's name and `Service` (`TypeNameInference.varNameForSystemService`).
#[must_use]
pub fn system_service_name(service: &str) -> Option<String> {
    if let Some(known) = known_service(service) {
        return Some(known.to_owned());
    }
    let base = key_to_var_base(service)?;
    with_suffix(&base, "Service")
}

/// The plugin's table of system services (`buildSystemServiceNames`).
fn known_service(service: &str) -> Option<&'static str> {
    Some(match service {
        "accessibility" => "accessibilityManager",
        "account" => "accountManager",
        "activity" => "activityManager",
        "alarm" => "alarmManager",
        "appops" => "appOpsManager",
        "audio" => "audioManager",
        "battery" => "batteryManager",
        "bluetooth" => "bluetoothManager",
        "camera" => "cameraManager",
        "captioning" => "captioningManager",
        "carrier_config" => "carrierConfigManager",
        "clipboard" => "clipboardManager",
        "connectivity" => "connectivityManager",
        "device_policy" => "devicePolicyManager",
        "download" => "downloadManager",
        "euicc" => "euiccManager",
        "fingerprint" => "fingerprintManager",
        "hardware_properties" => "hardwarePropertiesManager",
        "input_method" => "inputMethodManager",
        "job_scheduler" => "jobScheduler",
        "keyguard" => "keyguardManager",
        "layout_inflater" => "layoutInflater",
        "location" => "locationManager",
        "media_projection" => "mediaProjectionManager",
        "media_router" => "mediaRouter",
        "network_stats" => "networkStatsManager",
        "nfc" => "nfcManager",
        "notification" => "notificationManager",
        "phone" => "telephonyManager",
        "power" => "powerManager",
        "search" => "searchManager",
        "sensor" => "sensorManager",
        "shortcut" => "shortcutManager",
        "storage" => "storageManager",
        "telecom" => "telecomManager",
        "textservices" => "textServicesManager",
        "uimode" => "uiModeManager",
        "usb" => "usbManager",
        "user" => "userManager",
        "vibrator" => "vibrator",
        "wifi" => "wifiManager",
        "wifi_p2p" => "wifiP2pManager",
        "window" => "windowManager",
        _ => return None,
    })
}

/// What a keyed lookup returns (`TypeNameInference.KeyedLookupMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyMode {
    /// The value under the key: the key's name.
    Value,
    /// Whether the key is present: `has<Key>`.
    Has,
    /// Whether the value is null: `is<Key>Null`.
    IsNull,
}

/// The keyed lookup that method `name` of class `class` (a dotted binary name) is, if any
/// (`TypeNameInference.keyedLookupMode`).
pub(crate) fn key_mode(class: &str, name: &str) -> Option<KeyMode> {
    match class {
        "android.content.Intent" => {
            if name == "hasExtra" {
                Some(KeyMode::Has)
            } else {
                (name.starts_with("get") && name.ends_with("Extra")).then_some(KeyMode::Value)
            }
        }
        "android.os.Bundle" | "android.os.BaseBundle" | "android.os.PersistableBundle" => {
            if name == "containsKey" {
                Some(KeyMode::Has)
            } else {
                name.starts_with("get").then_some(KeyMode::Value)
            }
        }
        "android.content.SharedPreferences" => {
            if name == "contains" {
                Some(KeyMode::Has)
            } else {
                name.starts_with("get").then_some(KeyMode::Value)
            }
        }
        "org.json.JSONObject" => match name {
            "has" => Some(KeyMode::Has),
            "isNull" => Some(KeyMode::IsNull),
            _ => (name.starts_with("get") || name.starts_with("opt")).then_some(KeyMode::Value),
        },
        _ if is_string_keyed_map(class) => match name {
            "containsKey" => Some(KeyMode::Has),
            "get" | "getOrDefault" => Some(KeyMode::Value),
            _ => None,
        },
        _ => None,
    }
}

/// The map classes whose lookups name their results.
fn is_string_keyed_map(class: &str) -> bool {
    matches!(
        class,
        "java.util.Map"
            | "java.util.HashMap"
            | "java.util.LinkedHashMap"
            | "java.util.TreeMap"
            | "java.util.Hashtable"
            | "java.util.concurrent.ConcurrentHashMap"
            | "android.util.ArrayMap"
    ) || class.starts_with("androidx.collection.")
}

/// The variable name keyed lookup `mode` gives for `key`.
pub(crate) fn keyed_name(mode: KeyMode, key: &str) -> Option<String> {
    let base = key_to_var_base(key)?;
    match mode {
        KeyMode::Value => Some(base),
        KeyMode::Has => Some(with_boolean_prefix("has", &base)),
        KeyMode::IsNull => with_suffix(&with_boolean_prefix("is", &base), "Null"),
    }
}

/// The suffix of a reflective member lookup, method `name` of class `class` (dotted)
/// returning `ret` (a descriptor): `Method` for `Class.getMethod` and
/// `Class.getDeclaredMethod` returning `java.lang.reflect.Method`, `Field` for
/// `Class.getField` and `Class.getDeclaredField` returning `java.lang.reflect.Field`
/// (`TypeNameInference.reflectionLookupSuffix`).
pub(crate) fn reflection_suffix(class: &str, name: &str, ret: &str) -> Option<&'static str> {
    if class != "java.lang.Class" {
        return None;
    }
    match name {
        "getMethod" | "getDeclaredMethod" if ret == "Ljava/lang/reflect/Method;" => Some("Method"),
        "getField" | "getDeclaredField" if ret == "Ljava/lang/reflect/Field;" => Some("Field"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // KnownTypeNamesTest.reflectionMemberNamesUseLookupString
    #[test]
    fn reflection_member_names_use_the_lookup_string() {
        assert_eq!(
            member_to_var_base("parseInt", "Method").as_deref(),
            Some("parseIntMethod")
        );
        assert_eq!(
            member_to_var_base("access$_T15566", "Method").as_deref(),
            Some("access$_T15566Method")
        );
        assert_eq!(
            member_to_var_base("out", "Field").as_deref(),
            Some("outField")
        );
    }

    // KnownTypeNamesTest.reflectionMemberNamesAreSanitized
    #[test]
    fn reflection_member_names_are_sanitized() {
        assert_eq!(
            member_to_var_base("do-work", "Method").as_deref(),
            Some("doWorkMethod")
        );
        assert_eq!(
            member_to_var_base("1field", "Field").as_deref(),
            Some("member1fieldField")
        );
        assert_eq!(
            member_to_var_base("<clinit>", "Method").as_deref(),
            Some("clinitMethod")
        );
        assert_eq!(member_to_var_base("", "Method"), None);
        // A kept non-ASCII letter is not printable: no name.
        assert_eq!(member_to_var_base("été", "Method"), None);
        // Nothing usable at all.
        assert_eq!(member_to_var_base("--", "Field"), None);
    }

    // KnownTypeNamesTest.keyStringsAreNormalizedForLocalNames
    #[test]
    fn key_strings_are_normalized_for_local_names() {
        assert_eq!(key_to_var_base("c2_url").as_deref(), Some("c2Url"));
        assert_eq!(
            key_to_var_base("android.intent.extra.TEXT").as_deref(),
            Some("text")
        );
        assert_eq!(
            key_to_var_base("com.bad.sample.DEVICE_ID").as_deref(),
            Some("deviceId")
        );
        assert_eq!(key_to_var_base("class").as_deref(), Some("classValue"));
        assert_eq!(key_to_var_base(""), None);
        assert_eq!(
            key_to_var_base("  user-name \t").as_deref(),
            Some("userName")
        );
        assert_eq!(
            key_to_var_base("42answer").as_deref(),
            Some("value42answer")
        );
        assert_eq!(key_to_var_base("--").as_deref(), None);
        assert_eq!(key_to_var_base("org.").as_deref(), None);
        assert_eq!(key_to_var_base("x.y.z").as_deref(), Some("xYZ"));
    }

    // KnownTypeNamesTest.systemServiceLookupInfersManagerName and the fallback.
    #[test]
    fn system_services_come_from_the_table_or_their_key() {
        assert_eq!(
            system_service_name("connectivity").as_deref(),
            Some("connectivityManager")
        );
        assert_eq!(
            system_service_name("phone").as_deref(),
            Some("telephonyManager")
        );
        assert_eq!(
            system_service_name("my_thing").as_deref(),
            Some("myThingService")
        );
        assert_eq!(system_service_name("--"), None);
    }

    // KnownTypeNamesTest.keyedLookupsInferNamesFromStringKeys
    #[test]
    fn keyed_lookups_infer_names_from_string_keys() {
        let name = |class: &str, method: &str, key: &str| {
            key_mode(class, method).and_then(|m| keyed_name(m, key))
        };
        assert_eq!(
            name("android.content.Intent", "getStringExtra", "c2_url").as_deref(),
            Some("c2Url")
        );
        assert_eq!(
            name("android.os.Bundle", "containsKey", "payload_ready").as_deref(),
            Some("hasPayloadReady")
        );
        assert_eq!(
            name("android.content.SharedPreferences", "getString", "bot_id").as_deref(),
            Some("botId")
        );
        assert_eq!(
            name("org.json.JSONObject", "isNull", "device_id").as_deref(),
            Some("isDeviceIdNull")
        );
        assert_eq!(
            name("java.util.Map", "get", "command").as_deref(),
            Some("command")
        );
        assert_eq!(
            name("android.content.Intent", "hasExtra", "hasFlag").as_deref(),
            Some("hasFlag")
        );
        assert_eq!(
            name("androidx.collection.SimpleArrayMap", "get", "k").as_deref(),
            Some("k")
        );
        assert_eq!(name("android.content.Intent", "putExtra", "k"), None);
        assert_eq!(name("java.util.Map", "put", "k"), None);
        assert_eq!(name("com.example.Map", "get", "k"), None);
    }

    #[test]
    fn reflection_lookups_need_the_reflective_return_type() {
        assert_eq!(
            reflection_suffix("java.lang.Class", "getMethod", "Ljava/lang/reflect/Method;"),
            Some("Method")
        );
        assert_eq!(
            reflection_suffix(
                "java.lang.Class",
                "getDeclaredField",
                "Ljava/lang/reflect/Field;"
            ),
            Some("Field")
        );
        assert_eq!(
            reflection_suffix("java.lang.Class", "getMethod", "Ljava/lang/Object;"),
            None
        );
        assert_eq!(
            reflection_suffix(
                "java.lang.Object",
                "getMethod",
                "Ljava/lang/reflect/Method;"
            ),
            None
        );
    }

    #[test]
    fn valid_and_printable_is_ascii_java() {
        assert!(is_valid_and_printable("a$b_1"));
        assert!(!is_valid_and_printable("1a"));
        assert!(!is_valid_and_printable("élan"));
        assert!(!is_valid_and_printable("class"));
        assert!(!is_valid_and_printable("_"));
        assert!(!is_valid_and_printable(""));
        assert!(!is_valid_and_printable("a b"));
    }
}
