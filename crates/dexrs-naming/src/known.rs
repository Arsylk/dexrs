//! The plugin's known-types table and the helpers that derive a base name from a class's
//! simple name (`KnownTypeNames.java` of `jadx-smart-var-naming` 1.1.2).

/// The base name the table gives type `fqn`, a dotted binary name (`java.util.Map$Entry`)
/// or a source name (`java.util.Map.Entry`); `None` for a type the table does not list.
/// The table is keyed by the source name, so a `$` is read as `.` (`KnownTypeNames.lookup`).
#[must_use]
pub fn known_type_name(fqn: &str) -> Option<&'static str> {
    if fqn.is_empty() {
        return None;
    }
    if fqn.contains('$') {
        table(&fqn.replace('$', "."))
    } else {
        table(fqn)
    }
}

/// The number of types the table lists.
pub const KNOWN_TYPE_COUNT: usize = 188;

/// The table itself, by source name.
#[allow(
    clippy::too_many_lines,
    clippy::match_same_arms,
    reason = "the plugin's table, in its order and groups"
)]
fn table(fqn: &str) -> Option<&'static str> {
    Some(match fqn {
        // java.lang
        "java.lang.String" | "java.lang.CharSequence" => "str",
        "java.lang.StringBuilder" | "java.lang.StringBuffer" => "sb",
        "java.lang.Object" => "obj",
        "java.lang.Class" => "cls",
        "java.lang.Throwable" => "th",
        "java.lang.Exception" | "java.lang.RuntimeException" => "exc",
        "java.lang.Error" => "err",
        "java.lang.Thread" => "thread",
        "java.lang.Runnable" => "runnable",
        "java.lang.Number" | "java.lang.Integer" => "num",
        "java.lang.Boolean" => "bool",
        "java.lang.Short" => "sh",
        "java.lang.Character" => "ch",
        "java.lang.Byte" => "b",
        "java.lang.Float" => "f",
        "java.lang.Long" => "l",
        "java.lang.Double" => "d",
        // java.util
        "java.util.List" | "java.util.ArrayList" | "java.util.LinkedList" => "list",
        "java.util.Set" | "java.util.HashSet" | "java.util.LinkedHashSet" | "java.util.TreeSet" => {
            "set"
        }
        "java.util.Map"
        | "java.util.HashMap"
        | "java.util.LinkedHashMap"
        | "java.util.TreeMap"
        | "java.util.SortedMap"
        | "java.util.concurrent.ConcurrentHashMap" => "map",
        "java.util.Map.Entry" => "entry",
        "java.util.Collection" => "collection",
        "java.util.Iterator" | "java.util.ListIterator" => "it",
        "java.util.Enumeration" => "en",
        "java.util.Queue" => "queue",
        "java.util.Deque" => "deque",
        "java.util.Stack" => "stack",
        "java.util.Date" => "date",
        "java.util.Calendar" => "calendar",
        "java.util.Locale" => "locale",
        "java.util.Random" => "random",
        "java.util.UUID" => "uuid",
        "java.util.Optional" => "opt",
        "java.util.Scanner" => "scanner",
        "java.util.Comparator" => "comparator",
        "java.util.Properties" => "props",
        "java.util.Timer" => "timer",
        // concurrency
        "java.util.concurrent.Callable" => "callable",
        "java.util.concurrent.Executor"
        | "java.util.concurrent.ExecutorService"
        | "java.util.concurrent.ScheduledExecutorService" => "executor",
        "java.util.concurrent.Future" => "future",
        "java.util.concurrent.CountDownLatch" => "latch",
        "java.util.concurrent.TimeUnit" => "unit",
        "java.util.concurrent.atomic.AtomicInteger" | "java.util.concurrent.atomic.AtomicLong" => {
            "counter"
        }
        "java.util.concurrent.atomic.AtomicBoolean" => "flag",
        "java.util.concurrent.atomic.AtomicReference" => "ref",
        // io / nio / net
        "java.io.File" => "file",
        "java.io.InputStream" | "java.io.FileInputStream" | "java.io.ByteArrayInputStream" => "in",
        "java.io.OutputStream" | "java.io.FileOutputStream" | "java.io.ByteArrayOutputStream" => {
            "out"
        }
        "java.io.Reader" | "java.io.BufferedReader" | "java.io.InputStreamReader" => "reader",
        "java.io.Writer" | "java.io.BufferedWriter" => "writer",
        "java.io.IOException" => "e",
        "java.nio.ByteBuffer" => "buffer",
        "java.nio.charset.Charset" => "charset",
        "java.net.URL" => "url",
        "java.net.URI" => "uri",
        "java.net.Socket" => "socket",
        "java.net.HttpURLConnection" => "connection",
        // reflection
        "java.lang.reflect.Method" => "method",
        "java.lang.reflect.Field" => "field",
        "java.lang.reflect.Constructor" => "constructor",
        "java.lang.annotation.Annotation" => "annotation",
        // json
        "org.json.JSONObject" | "com.google.gson.JsonObject" => "json",
        "org.json.JSONArray" | "com.google.gson.JsonArray" => "jsonArray",
        "com.google.gson.Gson" => "gson",
        // kotlin
        "kotlin.coroutines.Continuation" => "continuation",
        // android: app / content / os
        "android.content.Context" => "context",
        "android.app.Activity" => "activity",
        "android.app.Application" => "application",
        "android.app.Service" => "service",
        "android.app.Fragment" | "androidx.fragment.app.Fragment" => "fragment",
        "androidx.fragment.app.FragmentManager" => "fragmentManager",
        "android.app.Dialog" | "android.app.AlertDialog" => "dialog",
        "android.app.Notification" => "notification",
        "android.app.PendingIntent" => "pendingIntent",
        "android.app.ActivityManager" => "activityManager",
        "android.app.NotificationManager" => "notificationManager",
        "android.os.Bundle" => "bundle",
        "android.os.Handler" => "handler",
        "android.os.Message" => "msg",
        "android.os.Looper" => "looper",
        "android.os.Parcel" => "parcel",
        "android.os.Parcelable" => "parcelable",
        "android.os.IBinder" => "binder",
        "android.os.Build" => "build",
        "android.content.Intent" => "intent",
        "android.content.IntentFilter" => "filter",
        "android.content.ContentValues" => "values",
        "android.content.ContentResolver" => "resolver",
        "android.content.SharedPreferences" => "prefs",
        "android.content.SharedPreferences.Editor" => "editor",
        "android.content.BroadcastReceiver" => "receiver",
        "android.content.ComponentName" => "componentName",
        "android.content.res.Resources" => "res",
        "android.content.res.Resources.Theme" => "theme",
        "android.content.res.TypedArray" => "typedArray",
        "android.content.res.Configuration" => "config",
        "android.content.pm.PackageManager" => "pm",
        "android.content.pm.PackageInfo" => "packageInfo",
        "android.content.pm.ApplicationInfo" => "appInfo",
        "android.content.pm.ResolveInfo" => "resolveInfo",
        // android: view / widget
        "android.view.View" => "view",
        "android.view.ViewGroup" => "viewGroup",
        "android.view.ViewParent" => "parent",
        "android.view.Menu" => "menu",
        "android.view.MenuItem" => "item",
        "android.view.MotionEvent" | "android.view.KeyEvent" => "event",
        "android.view.LayoutInflater" => "inflater",
        "android.view.Window" => "window",
        "android.view.Surface" => "surface",
        "android.view.SurfaceView" => "surfaceView",
        "android.widget.TextView" => "textView",
        "android.widget.EditText" => "editText",
        "android.widget.Button" | "android.widget.ImageButton" => "button",
        "android.widget.ImageView" => "imageView",
        "android.widget.CheckBox" => "checkBox",
        "android.widget.RadioButton" => "radioButton",
        "android.widget.ProgressBar" => "progressBar",
        "android.widget.SeekBar" => "seekBar",
        "android.widget.ListView" => "listView",
        "android.widget.GridView" => "gridView",
        "android.widget.Spinner" => "spinner",
        "android.widget.Toast" => "toast",
        "android.widget.LinearLayout"
        | "android.widget.RelativeLayout"
        | "android.widget.FrameLayout" => "layout",
        "androidx.recyclerview.widget.RecyclerView" => "recyclerView",
        "androidx.recyclerview.widget.RecyclerView.ViewHolder" => "holder",
        // android: net / graphics / util / db
        "android.net.Uri" => "uri",
        "android.net.ConnectivityManager" => "connectivityManager",
        "android.graphics.Canvas" => "canvas",
        "android.graphics.Paint" => "paint",
        "android.graphics.Bitmap" => "bitmap",
        "android.graphics.Rect" | "android.graphics.RectF" => "rect",
        "android.graphics.Point" => "point",
        "android.graphics.Color" => "color",
        "android.graphics.Matrix" => "matrix",
        "android.graphics.Typeface" => "typeface",
        "android.graphics.drawable.Drawable" | "android.graphics.drawable.BitmapDrawable" => {
            "drawable"
        }
        "android.util.AttributeSet" => "attrs",
        "android.util.Log" => "log",
        "android.util.SparseArray" => "array",
        "android.util.DisplayMetrics" => "metrics",
        "android.util.Pair" => "pair",
        "android.database.Cursor" => "cursor",
        "android.database.sqlite.SQLiteDatabase" => "db",
        "android.database.sqlite.SQLiteOpenHelper" => "dbHelper",
        "android.location.Location" => "location",
        "android.location.LocationManager" => "locationManager",
        "android.text.Editable" => "editable",
        "android.text.SpannableString" | "android.text.SpannableStringBuilder" => "spannable",
        "android.animation.Animator" | "android.animation.ValueAnimator" => "animator",
        "android.view.animation.Animation" => "animation",
        "android.media.MediaPlayer" => "mediaPlayer",
        _ => return None,
    })
}

/// Every entry of the plugin's table with its name, in the plugin's order (generated from
/// `KnownTypeNames.java`), for the tests.
#[cfg(test)]
pub(crate) const KNOWN_TYPES: [(&str, &str); KNOWN_TYPE_COUNT] = [
    ("java.lang.String", "str"),
    ("java.lang.CharSequence", "str"),
    ("java.lang.StringBuilder", "sb"),
    ("java.lang.StringBuffer", "sb"),
    ("java.lang.Object", "obj"),
    ("java.lang.Class", "cls"),
    ("java.lang.Throwable", "th"),
    ("java.lang.Exception", "exc"),
    ("java.lang.RuntimeException", "exc"),
    ("java.lang.Error", "err"),
    ("java.lang.Thread", "thread"),
    ("java.lang.Runnable", "runnable"),
    ("java.lang.Number", "num"),
    ("java.lang.Integer", "num"),
    ("java.lang.Boolean", "bool"),
    ("java.lang.Short", "sh"),
    ("java.lang.Character", "ch"),
    ("java.lang.Byte", "b"),
    ("java.lang.Float", "f"),
    ("java.lang.Long", "l"),
    ("java.lang.Double", "d"),
    ("java.util.List", "list"),
    ("java.util.ArrayList", "list"),
    ("java.util.LinkedList", "list"),
    ("java.util.Set", "set"),
    ("java.util.HashSet", "set"),
    ("java.util.LinkedHashSet", "set"),
    ("java.util.TreeSet", "set"),
    ("java.util.Map", "map"),
    ("java.util.HashMap", "map"),
    ("java.util.LinkedHashMap", "map"),
    ("java.util.TreeMap", "map"),
    ("java.util.SortedMap", "map"),
    ("java.util.concurrent.ConcurrentHashMap", "map"),
    ("java.util.Map.Entry", "entry"),
    ("java.util.Collection", "collection"),
    ("java.util.Iterator", "it"),
    ("java.util.ListIterator", "it"),
    ("java.util.Enumeration", "en"),
    ("java.util.Queue", "queue"),
    ("java.util.Deque", "deque"),
    ("java.util.Stack", "stack"),
    ("java.util.Date", "date"),
    ("java.util.Calendar", "calendar"),
    ("java.util.Locale", "locale"),
    ("java.util.Random", "random"),
    ("java.util.UUID", "uuid"),
    ("java.util.Optional", "opt"),
    ("java.util.Scanner", "scanner"),
    ("java.util.Comparator", "comparator"),
    ("java.util.Properties", "props"),
    ("java.util.Timer", "timer"),
    ("java.util.concurrent.Callable", "callable"),
    ("java.util.concurrent.Executor", "executor"),
    ("java.util.concurrent.ExecutorService", "executor"),
    ("java.util.concurrent.ScheduledExecutorService", "executor"),
    ("java.util.concurrent.Future", "future"),
    ("java.util.concurrent.CountDownLatch", "latch"),
    ("java.util.concurrent.TimeUnit", "unit"),
    ("java.util.concurrent.atomic.AtomicInteger", "counter"),
    ("java.util.concurrent.atomic.AtomicLong", "counter"),
    ("java.util.concurrent.atomic.AtomicBoolean", "flag"),
    ("java.util.concurrent.atomic.AtomicReference", "ref"),
    ("java.io.File", "file"),
    ("java.io.InputStream", "in"),
    ("java.io.OutputStream", "out"),
    ("java.io.FileInputStream", "in"),
    ("java.io.FileOutputStream", "out"),
    ("java.io.ByteArrayInputStream", "in"),
    ("java.io.ByteArrayOutputStream", "out"),
    ("java.io.Reader", "reader"),
    ("java.io.Writer", "writer"),
    ("java.io.BufferedReader", "reader"),
    ("java.io.BufferedWriter", "writer"),
    ("java.io.InputStreamReader", "reader"),
    ("java.io.IOException", "e"),
    ("java.nio.ByteBuffer", "buffer"),
    ("java.nio.charset.Charset", "charset"),
    ("java.net.URL", "url"),
    ("java.net.URI", "uri"),
    ("java.net.Socket", "socket"),
    ("java.net.HttpURLConnection", "connection"),
    ("java.lang.reflect.Method", "method"),
    ("java.lang.reflect.Field", "field"),
    ("java.lang.reflect.Constructor", "constructor"),
    ("java.lang.annotation.Annotation", "annotation"),
    ("org.json.JSONObject", "json"),
    ("org.json.JSONArray", "jsonArray"),
    ("com.google.gson.Gson", "gson"),
    ("com.google.gson.JsonObject", "json"),
    ("com.google.gson.JsonArray", "jsonArray"),
    ("kotlin.coroutines.Continuation", "continuation"),
    ("android.content.Context", "context"),
    ("android.app.Activity", "activity"),
    ("android.app.Application", "application"),
    ("android.app.Service", "service"),
    ("android.app.Fragment", "fragment"),
    ("androidx.fragment.app.Fragment", "fragment"),
    ("androidx.fragment.app.FragmentManager", "fragmentManager"),
    ("android.app.Dialog", "dialog"),
    ("android.app.AlertDialog", "dialog"),
    ("android.app.Notification", "notification"),
    ("android.app.PendingIntent", "pendingIntent"),
    ("android.app.ActivityManager", "activityManager"),
    ("android.app.NotificationManager", "notificationManager"),
    ("android.os.Bundle", "bundle"),
    ("android.os.Handler", "handler"),
    ("android.os.Message", "msg"),
    ("android.os.Looper", "looper"),
    ("android.os.Parcel", "parcel"),
    ("android.os.Parcelable", "parcelable"),
    ("android.os.IBinder", "binder"),
    ("android.os.Build", "build"),
    ("android.content.Intent", "intent"),
    ("android.content.IntentFilter", "filter"),
    ("android.content.ContentValues", "values"),
    ("android.content.ContentResolver", "resolver"),
    ("android.content.SharedPreferences", "prefs"),
    ("android.content.SharedPreferences.Editor", "editor"),
    ("android.content.BroadcastReceiver", "receiver"),
    ("android.content.ComponentName", "componentName"),
    ("android.content.res.Resources", "res"),
    ("android.content.res.Resources.Theme", "theme"),
    ("android.content.res.TypedArray", "typedArray"),
    ("android.content.res.Configuration", "config"),
    ("android.content.pm.PackageManager", "pm"),
    ("android.content.pm.PackageInfo", "packageInfo"),
    ("android.content.pm.ApplicationInfo", "appInfo"),
    ("android.content.pm.ResolveInfo", "resolveInfo"),
    ("android.view.View", "view"),
    ("android.view.ViewGroup", "viewGroup"),
    ("android.view.ViewParent", "parent"),
    ("android.view.Menu", "menu"),
    ("android.view.MenuItem", "item"),
    ("android.view.MotionEvent", "event"),
    ("android.view.KeyEvent", "event"),
    ("android.view.LayoutInflater", "inflater"),
    ("android.view.Window", "window"),
    ("android.view.Surface", "surface"),
    ("android.view.SurfaceView", "surfaceView"),
    ("android.widget.TextView", "textView"),
    ("android.widget.EditText", "editText"),
    ("android.widget.Button", "button"),
    ("android.widget.ImageView", "imageView"),
    ("android.widget.ImageButton", "button"),
    ("android.widget.CheckBox", "checkBox"),
    ("android.widget.RadioButton", "radioButton"),
    ("android.widget.ProgressBar", "progressBar"),
    ("android.widget.SeekBar", "seekBar"),
    ("android.widget.ListView", "listView"),
    ("android.widget.GridView", "gridView"),
    ("android.widget.Spinner", "spinner"),
    ("android.widget.Toast", "toast"),
    ("android.widget.LinearLayout", "layout"),
    ("android.widget.RelativeLayout", "layout"),
    ("android.widget.FrameLayout", "layout"),
    ("androidx.recyclerview.widget.RecyclerView", "recyclerView"),
    (
        "androidx.recyclerview.widget.RecyclerView.ViewHolder",
        "holder",
    ),
    ("android.net.Uri", "uri"),
    ("android.net.ConnectivityManager", "connectivityManager"),
    ("android.graphics.Canvas", "canvas"),
    ("android.graphics.Paint", "paint"),
    ("android.graphics.Bitmap", "bitmap"),
    ("android.graphics.Rect", "rect"),
    ("android.graphics.RectF", "rect"),
    ("android.graphics.Point", "point"),
    ("android.graphics.Color", "color"),
    ("android.graphics.Matrix", "matrix"),
    ("android.graphics.Typeface", "typeface"),
    ("android.graphics.drawable.Drawable", "drawable"),
    ("android.graphics.drawable.BitmapDrawable", "drawable"),
    ("android.util.AttributeSet", "attrs"),
    ("android.util.Log", "log"),
    ("android.util.SparseArray", "array"),
    ("android.util.DisplayMetrics", "metrics"),
    ("android.util.Pair", "pair"),
    ("android.database.Cursor", "cursor"),
    ("android.database.sqlite.SQLiteDatabase", "db"),
    ("android.database.sqlite.SQLiteOpenHelper", "dbHelper"),
    ("android.location.Location", "location"),
    ("android.location.LocationManager", "locationManager"),
    ("android.text.Editable", "editable"),
    ("android.text.SpannableString", "spannable"),
    ("android.text.SpannableStringBuilder", "spannable"),
    ("android.animation.Animator", "animator"),
    ("android.animation.ValueAnimator", "animator"),
    ("android.view.animation.Animation", "animation"),
    ("android.media.MediaPlayer", "mediaPlayer"),
];

/// The length of `s` in UTF-16 code units, Java's `String.length()`.
pub(crate) fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// A variable name derived from a class's simple name (`KnownTypeNames.fromName`): an
/// all-capitals name in lower case (`URL` gives `url`), else the name with its first
/// character in lower case when that changes it (`Context` gives `context`), else the name
/// and `Var` when it is shorter than 3 code units, else none. Upper and lower case are
/// mapped in ASCII only (`docs/PLUGINS.md` §6.3; the plugin used the default locale).
#[must_use]
pub fn name_from_class_name(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    if name.to_ascii_uppercase() == name {
        return Some(name.to_ascii_lowercase());
    }
    let lowered = lower_first(name);
    if lowered != name {
        return Some(lowered);
    }
    if utf16_len(name) < 3 {
        return Some(format!("{name}Var"));
    }
    None
}

/// A usable variable name for a class's simple name (`KnownTypeNames.fromCheckedClass`):
/// [`name_from_class_name`], else the name in lower case with the characters a binary name
/// may hold but an identifier may not replaced (`StringUtils.escape`), and `Var` appended
/// when that leaves the name unchanged.
#[must_use]
pub fn name_from_checked_class(short_name: &str) -> String {
    if let Some(n) = name_from_class_name(short_name) {
        return n;
    }
    let lower = escape(&short_name.to_ascii_lowercase());
    if lower == short_name {
        format!("{lower}Var")
    } else {
        lower
    }
}

/// jadx's `StringUtils.escape`: `.`, `/`, `;`, `$`, space, `,` and `<` become `_`, `[`
/// becomes `A`, and `]`, `>`, `?` and `*` are dropped.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '.' | '/' | ';' | '$' | ' ' | ',' | '<' => out.push('_'),
            '[' => out.push('A'),
            ']' | '>' | '?' | '*' => {}
            _ => out.push(c),
        }
    }
    out
}

/// `s` with its first character in lower case (ASCII).
pub(crate) fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => {
            let mut out = String::with_capacity(s.len());
            out.push(c.to_ascii_lowercase());
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// `s` with its first character in upper case (ASCII; `StringUtils.capitalizeFirstChar`).
#[must_use]
pub fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => {
            let mut out = String::with_capacity(s.len());
            out.push(c.to_ascii_uppercase());
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// Whether a class's simple name carries meaning rather than obfuscator or deobfuscator
/// noise (`KnownTypeNames.isMeaningfulShortName`): it is at least 3 code units long, and
/// it is neither a letter followed by digits (`a1`, `C0001`, `p000`), nor one to three
/// lower-case letters followed by digits or nothing (`a`, `abc`, `ab12`), nor jadx's
/// generated `C<digits>..` form with an optional `Interface`, `Abstract` or `Enum` prefix
/// and at least three digits (`C0534eo`, `InterfaceC0828sg`). dexrs's own derived names
/// (`C5`, `C412`) are not meaningful either.
#[must_use]
pub fn is_meaningful_short_name(short_name: &str) -> bool {
    if utf16_len(short_name) < 3 {
        return false;
    }
    let b = short_name.as_bytes();
    // [A-Za-z][0-9]+
    if b.len() >= 2
        && b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1..).is_some_and(|r| r.iter().all(u8::is_ascii_digit))
    {
        return false;
    }
    // [a-z]{1,3}[0-9]*
    let lower = b.iter().take_while(|c| c.is_ascii_lowercase()).count();
    if (1..=3).contains(&lower)
        && b.get(lower..)
            .is_some_and(|r| r.iter().all(u8::is_ascii_digit))
    {
        return false;
    }
    // (Interface|Abstract|Enum)?C[0-9]{3,}.*  (`.` matches no line terminator)
    let rest = ["Interface", "Abstract", "Enum"]
        .iter()
        .find_map(|p| short_name.strip_prefix(p))
        .filter(|r| r.starts_with('C'))
        .unwrap_or(short_name);
    if let Some(after_c) = rest.strip_prefix('C') {
        let digits = after_c.bytes().take_while(u8::is_ascii_digit).count();
        let tail = after_c.get(digits..).unwrap_or("");
        let no_terminator = !tail.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']);
        if digits >= 3 && no_terminator {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    // KnownTypeNamesTest.knownTypesResolveToExpectedNames
    #[test]
    fn known_types_resolve_to_expected_names() {
        assert_eq!(known_type_name("android.content.Context"), Some("context"));
        assert_eq!(known_type_name("android.app.Activity"), Some("activity"));
        assert_eq!(
            known_type_name("android.app.Application"),
            Some("application")
        );
        assert_eq!(known_type_name("android.os.Handler"), Some("handler"));
        assert_eq!(known_type_name("java.util.List"), Some("list"));
        assert_eq!(known_type_name("java.util.Set"), Some("set"));
        assert_eq!(known_type_name("java.util.Map"), Some("map"));
        assert_eq!(known_type_name("java.lang.String"), Some("str"));
        assert_eq!(known_type_name("java.lang.Thread"), Some("thread"));
        assert_eq!(known_type_name("java.lang.Runnable"), Some("runnable"));
    }

    // KnownTypeNamesTest.innerClassNamesAreNormalized
    #[test]
    fn inner_class_names_are_normalized() {
        assert_eq!(
            known_type_name("android.content.SharedPreferences$Editor"),
            Some("editor")
        );
        assert_eq!(known_type_name("java.util.Map$Entry"), Some("entry"));
    }

    // KnownTypeNamesTest.unknownTypeReturnsNull
    #[test]
    fn unknown_type_returns_none() {
        assert_eq!(known_type_name("com.example.SomethingCustom"), None);
        assert_eq!(known_type_name(""), None);
    }

    // KnownTypeNamesTest.fromNameFollowsCoreHeuristic
    #[test]
    fn from_name_follows_core_heuristic() {
        assert_eq!(name_from_class_name("Context").as_deref(), Some("context"));
        assert_eq!(name_from_class_name("UUID").as_deref(), Some("uuid"));
        assert_eq!(
            name_from_class_name("OnClickListener").as_deref(),
            Some("onClickListener")
        );
        assert_eq!(name_from_class_name("ab").as_deref(), Some("abVar"));
        assert_eq!(name_from_class_name("abc"), None);
        assert_eq!(name_from_class_name(""), None);
        assert_eq!(name_from_class_name("A1").as_deref(), Some("a1"));
    }

    // KnownTypeNamesTest.meaningfulShortNameDetectsObfuscation
    #[test]
    fn meaningful_short_name_detects_obfuscation() {
        for s in ["a", "ab", "abc", "a1", "C0001", "p000"] {
            assert!(!is_meaningful_short_name(s), "{s}");
        }
        for s in ["C0534eo", "InterfaceC0828sg", "AbstractC0748nx"] {
            assert!(!is_meaningful_short_name(s), "{s}");
        }
        for s in ["Context", "OnClickListener", "URL"] {
            assert!(is_meaningful_short_name(s), "{s}");
        }
        // dexrs's derived names, and the boundaries of the patterns.
        assert!(!is_meaningful_short_name("C5"));
        assert!(!is_meaningful_short_name("C412"));
        assert!(!is_meaningful_short_name("EnumC123x"));
        assert!(is_meaningful_short_name("C12x"));
        assert!(is_meaningful_short_name("abcd"));
        assert!(is_meaningful_short_name("abc1x"));
        assert!(is_meaningful_short_name("C123\n"));
        assert!(is_meaningful_short_name("Interface"));
    }

    #[test]
    fn checked_class_names_are_always_usable() {
        assert_eq!(name_from_checked_class("Context"), "context");
        assert_eq!(name_from_checked_class("abc"), "abcVar");
        assert_eq!(name_from_checked_class("a$b1"), "a_b1");
        assert_eq!(name_from_checked_class("ab"), "abVar");
        assert_eq!(name_from_checked_class("RunnableImpl"), "runnableImpl");
        assert_eq!(name_from_checked_class("C412"), "c412");
    }

    #[test]
    fn the_table_holds_every_entry_once() {
        let mut seen = std::collections::BTreeSet::new();
        for (k, v) in KNOWN_TYPES {
            assert!(seen.insert(k), "{k} twice");
            assert_eq!(known_type_name(k), Some(v), "{k}");
        }
        assert_eq!(seen.len(), KNOWN_TYPE_COUNT);
        assert_eq!(
            known_type_name("android.content.res.Resources$Theme"),
            Some("theme")
        );
        assert_eq!(known_type_name("java.io.IOException"), Some("e"));
    }
}
