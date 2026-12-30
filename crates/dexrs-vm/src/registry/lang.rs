//! `java.lang` and `java.util` classes whose state is small: `Locale`, `Enum` (with
//! `java.math.RoundingMode`), `Currency`, `Collator`, `ThreadLocal`, `StackTraceElement`,
//! `Character`, `TimeUnit`, the atomic field updaters and the statics of
//! `java.lang.reflect.Proxy`.

use std::rc::Rc;

use dexrs_plugin::{BuildStep, MemberRef, WireValue};

use super::builtins::make_native;
use super::support::{Handled, IAE, NPE, arg, int, long, ret_bool, ret_int, void, with};
use super::{ClassDef, NativeHandle};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::stack::StackFrame;
use crate::value::{ArrData, EvalValue, Obj, ObjId};

// ---------------------------------------------------------------------------
// Locale
// ---------------------------------------------------------------------------

/// A `Locale`'s members; the heap object is an [`Obj::Locale`], which the `String` and
/// `Formatter` emulations read.
#[derive(Debug)]
pub struct Locale {
    language: String,
    country: String,
}

impl Locale {
    fn tag(&self) -> String {
        match (self.language.as_str(), self.country.as_str()) {
            (l, "") => l.to_owned(),
            (l, c) => format!("{l}_{c}"),
        }
    }
}

native_object!(Locale, _s => "Ljava/util/Locale;",
    fn to_java_string(&self) -> Option<String> {
        Some(self.tag())
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<Self>()?;
        Some(self.language == other.language && self.country == other.country)
    }
    fn java_hash_code(&self) -> Option<i32> {
        // `BaseLocale.hashCode`: language, script, region, variant.
        let parts = [self.language.as_str(), "", self.country.as_str(), ""];
        Some(parts.iter().fold(0i32, |h, part| {
            let units: Vec<u16> = part.encode_utf16().collect();
            h.wrapping_mul(31).wrapping_add(crate::jdk::java_hash(&units))
        }))
    }
);

impl Evaluator<'_, '_> {
    fn put_locale(&mut self, id: ObjId, l: Locale) -> EvalResult<()> {
        let tag: Rc<str> = Rc::from(l.tag());
        match self.heap.get_mut(id) {
            Some(slot) => *slot = Obj::Locale(tag),
            None => return refuse(Reason::Unmodelled, "Locale receiver"),
        }
        if let Some(sb) = &mut self.sandbox {
            sb.android
                .objects
                .insert(id, AndroidObj::Native(make_native(l)));
        }
        Ok(())
    }

    fn new_locale(&mut self, language: &str, country: &str) -> EvalResult<EvalValue> {
        self.charge(1)?;
        let id = self.heap.alloc(Obj::Locale(Rc::from("")))?;
        self.put_locale(
            id,
            Locale {
                language: language.to_owned(),
                country: country.to_owned(),
            },
        )?;
        Ok(EvalValue::Ref(id))
    }

    /// The locale of a new `LocaleList`.
    pub(crate) fn locale_now(&mut self) -> Handled {
        self.default_locale()
    }

    /// The locale `Locale.setDefault` set, else the one the device profile's system runs in.
    fn default_locale(&mut self) -> Handled {
        if let Some(set) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.locale.clone())
        {
            return Ok(Some(set));
        }
        self.device_locale()
    }

    /// The locale the device profile's system runs in, which `Locale.setDefault` does not change.
    pub(crate) fn device_locale(&mut self) -> Handled {
        let tag = self.policy.sandbox.device.locale();
        let (language, country) = tag.split_once('-').unwrap_or((tag, ""));
        self.new_locale(language, country).map(Some)
    }
}

/// The constants of `Locale`, each with its language and country.
const LOCALES: [(&str, &str, &str); 21] = [
    ("ENGLISH", "en", ""),
    ("FRENCH", "fr", ""),
    ("GERMAN", "de", ""),
    ("ITALIAN", "it", ""),
    ("JAPANESE", "ja", ""),
    ("KOREAN", "ko", ""),
    ("CHINESE", "zh", ""),
    ("SIMPLIFIED_CHINESE", "zh", "CN"),
    ("TRADITIONAL_CHINESE", "zh", "TW"),
    ("FRANCE", "fr", "FR"),
    ("GERMANY", "de", "DE"),
    ("ITALY", "it", "IT"),
    ("JAPAN", "ja", "JP"),
    ("KOREA", "ko", "KR"),
    ("CHINA", "zh", "CN"),
    ("TAIWAN", "zh", "TW"),
    ("PRC", "zh", "CN"),
    ("UK", "en", "GB"),
    ("US", "en", "US"),
    ("CANADA", "en", "CA"),
    ("ROOT", "", ""),
];

fn locale_constant(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
) -> EvalResult<EvalValue> {
    match LOCALES.iter().find(|l| l.0 == name) {
        Some((_, language, country)) => ev.new_locale(language, country),
        None => refuse(Reason::Unmodelled, "Locale constant"),
    }
}

fn locale_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let language = ev.read_str_req(&arg(args, 1), "Locale(null)")?;
    let country = if desc == "(Ljava/lang/String;)V" {
        String::new()
    } else {
        ev.read_str_req(&arg(args, 2), "Locale(_, null)")?
    };
    let id = ev.object_id(recv)?;
    ev.put_locale(
        id,
        Locale {
            language: language.to_ascii_lowercase(),
            country: country.to_ascii_uppercase(),
        },
    )
}

fn locale_text(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let text = with::<Locale, _>(h, |l| match name {
        "getLanguage" => l.language.clone(),
        "getCountry" => l.country.clone(),
        "toLanguageTag" if l.language.is_empty() => "und".to_owned(),
        "toLanguageTag" => l.tag().replace('_', "-"),
        "getISO3Language" => match l.language.as_str() {
            "en" => "eng".to_owned(),
            "" => String::new(),
            _ => "?".to_owned(),
        },
        "getVariant" | "getScript" => String::new(),
        _ => l.tag(),
    })?;
    if text == "?" {
        return refuse(Reason::Unmodelled, "Locale.getISO3Language");
    }
    ev.alloc_str(&text).map(Some)
}

class! {
    LOCALE = "Ljava/util/Locale;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Cloneable;", "Ljava/io/Serializable;"];
    new "(Ljava/lang/String;)V" => locale_init;
    new "(Ljava/lang/String;Ljava/lang/String;)V" => locale_init;
    new "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V" => locale_init;
    sget "ENGLISH" "Ljava/util/Locale;" => locale_constant;
    sget "FRENCH" "Ljava/util/Locale;" => locale_constant;
    sget "GERMAN" "Ljava/util/Locale;" => locale_constant;
    sget "ITALIAN" "Ljava/util/Locale;" => locale_constant;
    sget "JAPANESE" "Ljava/util/Locale;" => locale_constant;
    sget "KOREAN" "Ljava/util/Locale;" => locale_constant;
    sget "CHINESE" "Ljava/util/Locale;" => locale_constant;
    sget "SIMPLIFIED_CHINESE" "Ljava/util/Locale;" => locale_constant;
    sget "TRADITIONAL_CHINESE" "Ljava/util/Locale;" => locale_constant;
    sget "FRANCE" "Ljava/util/Locale;" => locale_constant;
    sget "GERMANY" "Ljava/util/Locale;" => locale_constant;
    sget "ITALY" "Ljava/util/Locale;" => locale_constant;
    sget "JAPAN" "Ljava/util/Locale;" => locale_constant;
    sget "KOREA" "Ljava/util/Locale;" => locale_constant;
    sget "CHINA" "Ljava/util/Locale;" => locale_constant;
    sget "TAIWAN" "Ljava/util/Locale;" => locale_constant;
    sget "PRC" "Ljava/util/Locale;" => locale_constant;
    sget "UK" "Ljava/util/Locale;" => locale_constant;
    sget "US" "Ljava/util/Locale;" => locale_constant;
    sget "CANADA" "Ljava/util/Locale;" => locale_constant;
    sget "ROOT" "Ljava/util/Locale;" => locale_constant;
    static "getDefault" "()Ljava/util/Locale;" => |ev, _, _, _, _| ev.default_locale();
    static "getDefault" "(Ljava/util/Locale$Category;)Ljava/util/Locale;" => |ev, _, _, _, _| {
        ev.default_locale()
    };
    static "setDefault" "(Ljava/util/Locale;)V" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let locale = arg(args, 0);
        ev.object_id(&locale)?;
        if let Some(sb) = &mut ev.sandbox {
            sb.android.locale = Some(locale);
        }
        Ok(None)
    };
    static "forLanguageTag" "(Ljava/lang/String;)Ljava/util/Locale;" => |ev, _, _, _, args| {
        let tag = ev.read_str_req(&arg(args, 0), "Locale.forLanguageTag(null)")?;
        let mut parts = tag.split('-');
        let language = parts.next().unwrap_or("").to_ascii_lowercase();
        let country = parts.next().unwrap_or("").to_ascii_uppercase();
        // Two letters, or three digits of UN M.49 (`en-150`).
        let region = matches!(country.len(), 0 | 2)
            || (country.len() == 3 && country.bytes().all(|b| b.is_ascii_digit()));
        if parts.next().is_some() || !region || language.len() > 3 {
            return refuse(Reason::Unmodelled, "Locale.forLanguageTag subtags");
        }
        ev.new_locale(&language, &country).map(Some)
    };
    fn "getLanguage" | "getCountry" | "toString" | "toLanguageTag" | "getISO3Language" | "getVariant"
        | "getScript" "()Ljava/lang/String;" => locale_text;
}

// ---------------------------------------------------------------------------
// Enum
// ---------------------------------------------------------------------------

/// The state of an enum constant: a program's, as `Enum(String, int)` gives it, or one of
/// `RoundingMode`.
#[derive(Debug)]
pub struct EnumState {
    name: EvalValue,
    ordinal: i32,
    /// The constant's name, for one of [`ROUNDING_MODES`].
    rounding: Option<&'static str>,
}

native_object!(EnumState, s => if s.rounding.is_some() { ROUNDING } else { "Ljava/lang/Enum;" },
    fn to_java_string(&self) -> Option<String> {
        self.rounding.map(str::to_owned)
    }
    fn session_recipe(&self) -> Option<WireValue> {
        self.rounding.map(|name| WireValue::Object {
            ty: ROUNDING.into(),
            build: vec![BuildStep {
                member: MemberRef::new(ROUNDING, name, ROUNDING),
                args: Vec::new(),
            }],
        })
    }
);

fn enum_state(
    ev: &mut Evaluator<'_, '_>,
    v: &EvalValue,
) -> EvalResult<(EvalValue, i32, Option<Rc<str>>)> {
    ev.object_id(v)?;
    let Some(h) = ev.native_of::<EnumState>(v) else {
        return refuse(Reason::Unmodelled, "enum constant");
    };
    let (name, ordinal) = with::<EnumState, _>(&h, |e| (e.name.clone(), e.ordinal))?;
    Ok((name, ordinal, ev.heap.runtime_desc(v)))
}

fn enum_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let this = EvalValue::Ref(id);
    let (text, ordinal, class) = enum_state(ev, &this)?;
    match name {
        "name" | "toString" => Ok(Some(text)),
        "ordinal" => ret_int(ordinal),
        "equals" => ret_bool(arg(args, 1) == this),
        "hashCode" => ret_int(crate::android_sandbox::sandbox_identity_hash(id)),
        "compareTo" => {
            let (_, other, _) = enum_state(ev, &arg(args, 1))?;
            ret_int(ordinal - other)
        }
        _ => {
            // getDeclaringClass(): a constant with a body has a class of its own below it.
            let Some(class) = class else {
                return refuse(Reason::Unmodelled, "enum class");
            };
            let p = ev.cx().program;
            let s = p.symbols();
            let declaring = s
                .lookup_type(&class)
                .and_then(|t| p.superclass(t))
                .map(|t| s.type_desc(t).to_owned())
                .filter(|d| d != "Ljava/lang/Enum;");
            Ok(Some(EvalValue::Class(
                declaring.map_or(class, |d| Rc::from(d.as_str())),
            )))
        }
    }
}

class! {
    ENUM = "Ljava/lang/Enum;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"];
    new "(Ljava/lang/String;I)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let state = EnumState {
            name: arg(args, 1),
            ordinal: int(args, 2)?,
            rounding: None,
        };
        ev.init_native_obj(recv, make_native(state))
    };
    static "valueOf" "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;" => |ev, _, _, _, args| {
        let EvalValue::Class(class) = arg(args, 0) else {
            return ev.throw_java(NPE, None);
        };
        let wanted = ev.read_str_opt(&arg(args, 1))?;
        let Some(wanted) = wanted else {
            return ev.throw_java(NPE, Some("Name is null"));
        };
        let values = ev
            .nested(|ev| ev.dispatch_member(&class, "values", &format!("()[{class}"), true, &[]))?
            .unwrap_or(EvalValue::Null);
        let constants = match ev.heap.array_of(&values)?.map(|a| &a.data) {
            Some(ArrData::L(v)) => v.clone(),
            _ => return refuse(Reason::Unmodelled, "enum values()"),
        };
        for c in constants {
            let (name, ..) = enum_state(ev, &c)?;
            if ev.read_str_opt(&name)?.as_deref() == Some(wanted.as_str()) {
                return Ok(Some(c));
            }
        }
        let canonical = crate::jdk::stack::binary_class_name(&class).replace('$', ".");
        let msg = format!("No enum constant {canonical}.{wanted}");
        ev.throw_java(IAE, Some(&msg))
    };
    fn "name" | "toString" "()Ljava/lang/String;" => enum_call;
    fn "ordinal" | "hashCode" "()I" => enum_call;
    fn "equals" "(Ljava/lang/Object;)Z" => enum_call;
    fn "compareTo" "(Ljava/lang/Object;)I" => enum_call;
    fn "compareTo" "(Ljava/lang/Enum;)I" => enum_call;
    fn "getDeclaringClass" "()Ljava/lang/Class;" => enum_call;
}

// ---------------------------------------------------------------------------
// RoundingMode
// ---------------------------------------------------------------------------

const ROUNDING: &str = "Ljava/math/RoundingMode;";

/// The constants of `RoundingMode`, by ordinal, which is also the value of the old
/// `BigDecimal.ROUND_*` constants.
const ROUNDING_MODES: [&str; 8] = [
    "UP",
    "DOWN",
    "CEILING",
    "FLOOR",
    "HALF_UP",
    "HALF_DOWN",
    "HALF_EVEN",
    "UNNECESSARY",
];

fn rounding_constant(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let Some((ordinal, &name)) = (0..).zip(&ROUNDING_MODES).find(|(_, n)| **n == name) else {
        return refuse(Reason::Unmodelled, "RoundingMode constant");
    };
    ev.singleton(&format!("rounding:{name}"), |ev| {
        let state = EnumState {
            name: ev.alloc_str(name)?,
            ordinal,
            rounding: Some(name),
        };
        ev.alloc_native(make_native(state))
    })
}

class! {
    /// `java.math.RoundingMode`. `BigDecimal` is the helper's, and gets a constant by its name.
    ROUNDING_MODE = "Ljava/math/RoundingMode;" extends "Ljava/lang/Enum;" implements [];
    sget "UP" "Ljava/math/RoundingMode;" => rounding_constant;
    sget "DOWN" "Ljava/math/RoundingMode;" => rounding_constant;
    sget "CEILING" "Ljava/math/RoundingMode;" => rounding_constant;
    sget "FLOOR" "Ljava/math/RoundingMode;" => rounding_constant;
    sget "HALF_UP" "Ljava/math/RoundingMode;" => rounding_constant;
    sget "HALF_DOWN" "Ljava/math/RoundingMode;" => rounding_constant;
    sget "HALF_EVEN" "Ljava/math/RoundingMode;" => rounding_constant;
    sget "UNNECESSARY" "Ljava/math/RoundingMode;" => rounding_constant;
    static "values" "()[Ljava/math/RoundingMode;" => |ev, class, _, _, _| {
        let modes = ROUNDING_MODES
            .iter()
            .map(|name| rounding_constant(ev, class, name, class))
            .collect::<EvalResult<Vec<_>>>()?;
        ev.charge(1)?;
        ev.heap
            .array("[Ljava/math/RoundingMode;", ArrData::L(modes))
            .map(Some)
    };
    static "valueOf" "(Ljava/lang/String;)Ljava/math/RoundingMode;" => |ev, _, _, _, args| {
        let args = [EvalValue::Class(Rc::from(ROUNDING)), arg(args, 0)];
        let desc = "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;";
        ev.dispatch_member("Ljava/lang/Enum;", "valueOf", desc, true, &args)
    };
    static "valueOf" "(I)Ljava/math/RoundingMode;" => |ev, class, _, _, args| {
        let mode = usize::try_from(int(args, 0)?).ok();
        match mode.and_then(|i| ROUNDING_MODES.get(i)) {
            Some(name) => rounding_constant(ev, class, name, class).map(Some),
            None => ev.throw_java(IAE, Some("argument out of range")),
        }
    };
}

// ---------------------------------------------------------------------------
// Currency
// ---------------------------------------------------------------------------

/// A `Currency`: its ISO 4217 code. `getInstance` keeps the object of each text it is
/// given, so equality is identity.
#[derive(Debug)]
pub struct Currency(String);

native_object!(Currency, _s => "Ljava/util/Currency;",
    fn to_java_string(&self) -> Option<String> {
        Some(self.0.clone())
    }
);

/// The symbols of CLDR in `en_US` and in `pl_PL`. The model refuses any other.
const CURRENCY_SYMBOLS: [(&str, &str, &str); 4] = [
    ("USD", "$", "USD"),
    ("EUR", "€", "€"),
    ("GBP", "£", "GBP"),
    ("PLN", "PLN", "zł"),
];

fn currency_text(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let code = with::<Currency, _>(h, |c| c.0.clone())?;
    if name != "getSymbol" {
        return ev.alloc_str(&code).map(Some);
    }
    let locale = if desc.starts_with("()") {
        ev.default_locale()?.unwrap_or(EvalValue::Null)
    } else {
        arg(args, 1)
    };
    ev.object_id(&locale)?;
    let tag = match ev.native_of::<Locale>(&locale) {
        Some(l) => with::<Locale, _>(&l, |l| l.tag())?,
        None => String::new(),
    };
    let symbols = CURRENCY_SYMBOLS.iter().find(|s| s.0 == code);
    match (symbols, tag.as_str()) {
        (Some((_, symbol, _)), "en_US") | (Some((_, _, symbol)), "pl_PL") => {
            ev.alloc_str(symbol).map(Some)
        }
        _ => refuse(Reason::Unmodelled, "Currency.getSymbol"),
    }
}

class! {
    CURRENCY = "Ljava/util/Currency;" extends "Ljava/lang/Object;" implements ["Ljava/io/Serializable;"];
    static "getInstance" "(Ljava/lang/String;)Ljava/util/Currency;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let code = arg(args, 0);
        if code.is_null() {
            return ev.throw_java(NPE, Some("The input currency code is null."));
        }
        let code = ev.read_str_req(&code, "Currency.getInstance(null)")?;
        // Android asks ICU, which takes any three letters, known or not.
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
            let message = "The input currency code is not 3-letter alphabetic code.";
            return ev.throw_java(IAE, Some(message));
        }
        ev.singleton(&format!("currency:{code}"), |ev| {
            ev.alloc_native(make_native(Currency(code.to_ascii_uppercase())))
        })
        .map(Some)
    };
    fn "getCurrencyCode" | "getSymbol" | "toString" "()Ljava/lang/String;" => currency_text;
    fn "getSymbol" "(Ljava/util/Locale;)Ljava/lang/String;" => currency_text;
}

// ---------------------------------------------------------------------------
// Collator
// ---------------------------------------------------------------------------

/// A `Collator` of `Collator.getInstance`: whether its locale sorts ASCII as the root does,
/// and its strength.
#[derive(Debug)]
pub struct Collator {
    plain: bool,
    strength: i32,
}

native_object!(Collator, _s => "Ljava/text/RuleBasedCollator;");

/// Languages whose CLDR collation leaves ASCII letters and digits in the root's order.
const PLAIN_COLLATION: [&str; 9] = ["", "de", "en", "es", "fr", "it", "nl", "pl", "pt"];

fn new_collator(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let locale = if desc.starts_with("()") {
        ev.default_locale()?.unwrap_or(EvalValue::Null)
    } else {
        arg(args, 0)
    };
    if locale.is_null() {
        return ev.throw_java(NPE, Some("locale == null"));
    }
    let plain = match ev.native_of::<Locale>(&locale) {
        Some(l) => with::<Locale, _>(&l, |l| PLAIN_COLLATION.contains(&l.language.as_str()))?,
        None => false,
    };
    // `TERTIARY`, ICU's default.
    let state = Collator { plain, strength: 2 };
    ev.alloc_native(make_native(state)).map(Some)
}

/// `compare` and `equals(String, String)`. The model knows spaces, ASCII digits and ASCII
/// letters, in this order, and refuses other text.
fn collate(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (plain, strength) = with::<Collator, _>(h, |c| (c.plain, c.strength))?;
    let (a, b) = (arg(args, 1), arg(args, 2));
    if a.is_null() || b.is_null() {
        return ev.throw_java(NPE, None);
    }
    let a = ev.read_str_req(&a, "Collator.compare(null, _)")?;
    let b = ev.read_str_req(&b, "Collator.compare(_, null)")?;
    ev.charge((a.len() + b.len()) as u64 / 16)?;
    let known = |s: &str| s.bytes().all(|c| c == b' ' || c.is_ascii_alphanumeric());
    if !(plain && known(&a) && known(&b)) {
        return refuse(Reason::Unmodelled, "Collator order of this text");
    }
    // Letters first without their case; from `TERTIARY` on, lower case before upper case.
    let base = |s: &str| s.to_ascii_lowercase();
    let mut order = base(&a).cmp(&base(&b));
    if strength >= 2 {
        order = order.then_with(|| b.cmp(&a));
    }
    if name == "equals" {
        return ret_bool(order.is_eq());
    }
    ret_int(order as i32)
}

class! {
    COLLATOR = "Ljava/text/Collator;" extends "Ljava/lang/Object;"
        implements ["Ljava/util/Comparator;", "Ljava/lang/Cloneable;"];
    static "getInstance" "()Ljava/text/Collator;" => new_collator;
    static "getInstance" "(Ljava/util/Locale;)Ljava/text/Collator;" => new_collator;
    fn "getStrength" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Collator, _>(h, |c| c.strength)?)
    };
    fn "setStrength" "(I)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let strength = int(args, 1)?;
        if !(0..=3).contains(&strength) {
            let message = format!("illegal strength value {strength}");
            return ev.throw_java(IAE, Some(&message));
        }
        with::<Collator, _>(h, |c| c.strength = strength)?;
        void()
    };
    fn "compare" "(Ljava/lang/String;Ljava/lang/String;)I" => collate;
    fn "compare" "(Ljava/lang/Object;Ljava/lang/Object;)I" => collate;
    fn "equals" "(Ljava/lang/String;Ljava/lang/String;)Z" => collate;
    // By the rules and settings of ICU's collator.
    fn "equals" "(Ljava/lang/Object;)Z" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        let other = arg(args, 1);
        if ev.native_of::<Collator>(&other).is_some() && other != EvalValue::Ref(id) {
            return refuse(Reason::Unmodelled, "Collator.equals");
        }
        ret_bool(other == EvalValue::Ref(id))
    };
    fn "hashCode" "()I" => |_, _, _, _, _, _| refuse(Reason::Unmodelled, "Collator.hashCode");
}

class! {
    RULE_BASED_COLLATOR = "Ljava/text/RuleBasedCollator;" extends "Ljava/text/Collator;" implements [];
}

// ---------------------------------------------------------------------------
// ThreadLocal
// ---------------------------------------------------------------------------

/// `ThreadLocal`: per-thread value map keyed by logical Java thread id.
#[derive(Debug)]
pub struct ThreadLocal {
    values: std::collections::BTreeMap<u64, EvalValue>,
    /// `withInitial`'s supplier.
    supplier: EvalValue,
}

native_object!(ThreadLocal, _s => "Ljava/lang/ThreadLocal;");

class! {
    THREAD_LOCAL = "Ljava/lang/ThreadLocal;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        let state = ThreadLocal {
            values: std::collections::BTreeMap::new(),
            supplier: EvalValue::Null,
        };
        ev.init_native_obj(recv, make_native(state))
    };
    static "withInitial" "(Ljava/util/function/Supplier;)Ljava/lang/ThreadLocal;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let supplier = arg(args, 0);
        ev.object_id(&supplier)?;
        ev.alloc_native(make_native(ThreadLocal {
            values: std::collections::BTreeMap::new(),
            supplier,
        }))
        .map(Some)
    };
    fn "get" "()Ljava/lang/Object;" => |ev, id, h, _, _, _| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        if let Some(v) = with::<ThreadLocal, _>(h, |t| t.values.get(&tid).cloned())? {
            return Ok(Some(v));
        }
        let this = EvalValue::Ref(id);
        let first = ev
            .java_call(&this, "initialValue", "()Ljava/lang/Object;", &[])?
            .unwrap_or(EvalValue::Null);
        with::<ThreadLocal, _>(h, |t| {
            t.values.insert(tid, first.clone());
        })?;
        Ok(Some(first))
    };
    fn "initialValue" "()Ljava/lang/Object;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let supplier = with::<ThreadLocal, _>(h, |t| t.supplier.clone())?;
        if supplier.is_null() {
            return Ok(Some(EvalValue::Null));
        }
        ev.java_call(&supplier, "get", "()Ljava/lang/Object;", &[])
    };
    fn "set" "(Ljava/lang/Object;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        with::<ThreadLocal, _>(h, |t| {
            t.values.insert(tid, arg(args, 1));
        })?;
        void()
    };
    fn "remove" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let tid = ev.current_java_tid();
        with::<ThreadLocal, _>(h, |t| {
            t.values.remove(&tid);
        })?;
        void()
    };
}

class! {
    INHERITABLE_THREAD_LOCAL = "Ljava/lang/InheritableThreadLocal;" extends "Ljava/lang/ThreadLocal;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        let state = ThreadLocal {
            values: std::collections::BTreeMap::new(),
            supplier: EvalValue::Null,
        };
        ev.init_native_obj(recv, make_native(state))
    };
}

// ---------------------------------------------------------------------------
// StackTraceElement
// ---------------------------------------------------------------------------

class! {
    /// The members are the shared emulation's (`jdk::stack`), over an [`Obj::StackTraceElement`].
    STACK_TRACE_ELEMENT = "Ljava/lang/StackTraceElement;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;"];
    new "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let class = ev.read_str_opt(&arg(args, 1))?;
        let method = ev.read_str_opt(&arg(args, 2))?;
        let file = ev.read_str_opt(&arg(args, 3))?;
        let (Some(class), Some(method)) = (class, method) else {
            return ev.throw_java(NPE, None);
        };
        let line = int(args, 4)?;
        let frame = StackFrame::new(
            format!("L{};", class.replace('.', "/")),
            method,
            file.map(String::into_boxed_str),
            line,
        );
        let id = ev.object_id(recv)?;
        match ev.heap.get_mut(id) {
            Some(slot) => *slot = Obj::StackTraceElement(frame),
            None => return refuse(Reason::Unmodelled, "StackTraceElement receiver"),
        }
        Ok(())
    };
}

// ---------------------------------------------------------------------------
// Character
// ---------------------------------------------------------------------------

/// `Character.getType` of a Latin-1 character.
fn latin1_type(c: u32) -> i32 {
    match c {
        0x00..=0x1f | 0x7f..=0x9f => 15,
        0x20 | 0xa0 => 12,
        0x30..=0x39 => 9,
        0x41..=0x5a | 0xc0..=0xd6 | 0xd8..=0xde => 1,
        0x61..=0x7a | 0xb5 | 0xdf..=0xf6 | 0xf8..=0xff => 2,
        0xaa | 0xba => 5,
        0x24 | 0xa2..=0xa5 => 26,
        0x28 | 0x5b | 0x7b => 21,
        0x29 | 0x5d | 0x7d => 22,
        0x2b | 0x3c..=0x3e | 0x7c | 0x7e | 0xac | 0xb1 | 0xd7 | 0xf7 => 25,
        0x2d => 20,
        0x5f => 23,
        0x5e | 0x60 | 0xa8 | 0xaf | 0xb4 | 0xb8 => 27,
        0xa6 | 0xa9 | 0xae | 0xb0 => 28,
        0xab => 29,
        0xbb => 30,
        0xad => 16,
        0xb2 | 0xb3 | 0xb9 | 0xbc..=0xbe => 11,
        _ => 24,
    }
}

/// A classification or conversion of a Latin-1 character, computed here; any other character
/// needs the Unicode tables of the JDK helper.
fn character(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let v = int(args, 0)?;
    let Some(c) = u32::try_from(v).ok().filter(|&c| c <= 0xff) else {
        return ev.session_member(class, name, desc, args);
    };
    let ty = latin1_type(c);
    let letter = matches!(ty, 1 | 2 | 5);
    let digit = ty == 9;
    let ignorable = matches!(c, 0..=8 | 0xe..=0x1b | 0x7f..=0x9f | 0xad);
    let start = letter || matches!(ty, 26 | 23);
    let upper = match c {
        0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe => c - 32,
        0xff => 0x178,
        0xb5 => 0x39c,
        _ => c,
    };
    let radix_digit = match c {
        0x30..=0x39 => Some(c - 0x30),
        0x41..=0x5a => Some(c - 0x41 + 10),
        0x61..=0x7a => Some(c - 0x61 + 10),
        _ => None,
    };
    match name {
        "getType" => ret_int(ty),
        "isDefined" => ret_bool(true),
        "isTitleCase" => ret_bool(false),
        "isDigit" => ret_bool(digit),
        "isLetter" | "isAlphabetic" => ret_bool(letter),
        "isLetterOrDigit" => ret_bool(letter || digit),
        "isUpperCase" => ret_bool(ty == 1),
        "isLowerCase" => ret_bool(ty == 2 || ty == 5),
        "isSpaceChar" => ret_bool(ty == 12),
        "isWhitespace" => ret_bool(matches!(c, 9..=13 | 28..=32)),
        "isJavaIdentifierStart" => ret_bool(start),
        "isJavaIdentifierPart" => ret_bool(start || digit || ignorable),
        "toUpperCase" | "toTitleCase" => ret_int(upper as i32),
        "toLowerCase" => ret_int(if ty == 1 { c + 32 } else { c } as i32),
        "getNumericValue" => ret_int(match c {
            0xb2 | 0xb3 => c as i32 - 0xb0,
            0xb9 => 1,
            0xbc..=0xbe => -2,
            _ => radix_digit.map_or(-1, |d| d as i32),
        }),
        // digit(c, radix)
        _ => {
            let radix = int(args, 1)?;
            let d = radix_digit.map_or(-1, |d| d as i32);
            ret_int(if (2..=36).contains(&radix) && d < radix {
                d
            } else {
                -1
            })
        }
    }
}

class! {
    CHARACTER = "Ljava/lang/Character;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Comparable;", "Ljava/io/Serializable;"];
    new "(C)V" => super::small::box_init;
    static "getType" | "getNumericValue" "(C)I" => character;
    static "getType" | "getNumericValue" | "toUpperCase" | "toLowerCase" | "toTitleCase" "(I)I" => character;
    static "toUpperCase" | "toLowerCase" | "toTitleCase" "(C)C" => character;
    static "digit" "(CI)I" => character;
    static "digit" "(II)I" => character;
    static "isDefined" | "isDigit" | "isLetter" | "isLetterOrDigit" | "isUpperCase" | "isLowerCase"
        | "isTitleCase" | "isSpaceChar" | "isWhitespace" | "isJavaIdentifierStart"
        | "isJavaIdentifierPart" "(C)Z" => character;
    static "isDefined" | "isDigit" | "isLetter" | "isLetterOrDigit" | "isUpperCase" | "isLowerCase"
        | "isTitleCase" | "isSpaceChar" | "isWhitespace" | "isJavaIdentifierStart"
        | "isJavaIdentifierPart" | "isAlphabetic" "(I)Z" => character;
}

// ---------------------------------------------------------------------------
// AtomicReferenceFieldUpdater, AtomicIntegerFieldUpdater, AtomicLongFieldUpdater
// ---------------------------------------------------------------------------

/// The field an updater reads and writes.
#[derive(Debug)]
pub struct FieldUpdater {
    class: &'static str,
    owner: Rc<str>,
    field: String,
    ty: Rc<str>,
}

native_object!(FieldUpdater, s => s.class);

const REFERENCE_UPDATER: &str = "Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;";
const INTEGER_UPDATER: &str = "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;";
const LONG_UPDATER: &str = "Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;";

fn new_updater(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let class = match class {
        REFERENCE_UPDATER => REFERENCE_UPDATER,
        INTEGER_UPDATER => INTEGER_UPDATER,
        _ => LONG_UPDATER,
    };
    let EvalValue::Class(owner) = arg(args, 0) else {
        return ev.throw_java(NPE, None);
    };
    let (ty, name) = match (class, arg(args, 1)) {
        (REFERENCE_UPDATER, EvalValue::Class(ty)) => (ty, arg(args, 2)),
        (REFERENCE_UPDATER, _) => return ev.throw_java(NPE, None),
        (INTEGER_UPDATER, name) => (Rc::from("I"), name),
        (_, name) => (Rc::from("J"), name),
    };
    let field = ev.read_str_req(&name, "newUpdater field")?;
    if ev
        .resolve_vm_program_field(&owner, &field, &ty, false)
        .is_err()
    {
        let msg = format!("java.lang.NoSuchFieldException: {field}");
        return ev.throw_java("Ljava/lang/RuntimeException;", Some(&msg));
    }
    ev.alloc_native(make_native(FieldUpdater {
        class,
        owner,
        field,
        ty,
    }))
    .map(Some)
}

fn updater_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (owner, field, ty) = with::<FieldUpdater, _>(h, |u| {
        (Rc::clone(&u.owner), u.field.clone(), Rc::clone(&u.ty))
    })?;
    let id = ev.object_id(&arg(args, 1))?;
    let (fid, _) = ev.resolve_vm_program_field(&owner, &field, &ty, false)?;
    let Some(Obj::Scratch(o)) = ev.heap.get(id) else {
        return ev.throw_java("Ljava/lang/ClassCastException;", None);
    };
    let old = o
        .fields
        .get(&fid)
        .cloned()
        .unwrap_or_else(|| crate::sandbox::default_eval_of(&ty));
    let given = |i: usize| -> EvalResult<EvalValue> {
        match &*ty {
            "I" => int(args, i).map(EvalValue::I32),
            "J" => long(args, i).map(EvalValue::I64),
            _ => Ok(arg(args, i)),
        }
    };
    let sum = |d: i64| match &old {
        EvalValue::I32(v) => EvalValue::I32(v.wrapping_add(d as i32)),
        EvalValue::I64(v) => EvalValue::I64(v.wrapping_add(d)),
        _ => EvalValue::Null,
    };
    let delta = |i: usize| -> EvalResult<i64> {
        if &*ty == "J" {
            long(args, i)
        } else {
            int(args, i).map(i64::from)
        }
    };
    let (new, result) = match name {
        "get" => return Ok(Some(old)),
        "set" | "lazySet" => (given(2)?, None),
        "getAndSet" => (given(2)?, Some(old.clone())),
        "compareAndSet" | "weakCompareAndSet" => {
            let expected = given(2)?;
            let same = expected == old || (expected.is_null() && old.is_null() && ty.len() > 1);
            if !same {
                return ret_bool(false);
            }
            (given(3)?, Some(EvalValue::boolean(true)))
        }
        "getAndIncrement" => (sum(1), Some(old.clone())),
        "getAndDecrement" => (sum(-1), Some(old.clone())),
        "getAndAdd" => (sum(delta(2)?), Some(old.clone())),
        "incrementAndGet" => (sum(1), Some(sum(1))),
        "decrementAndGet" => (sum(-1), Some(sum(-1))),
        _ => {
            let d = delta(2)?;
            (sum(d), Some(sum(d)))
        }
    };
    if let Some(Obj::Scratch(o)) = ev.heap.get_mut(id) {
        o.fields.insert(fid, new);
    }
    Ok(result)
}

class! {
    ATOMIC_REFERENCE_FIELD_UPDATER = "Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;" extends "Ljava/lang/Object;" implements [];
    static "newUpdater" "(Ljava/lang/Class;Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;" => new_updater;
    fn "get" "(Ljava/lang/Object;)Ljava/lang/Object;" => updater_call;
    fn "set" | "lazySet" "(Ljava/lang/Object;Ljava/lang/Object;)V" => updater_call;
    fn "getAndSet" "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;" => updater_call;
    fn "compareAndSet" | "weakCompareAndSet" "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Z" => updater_call;
}

class! {
    ATOMIC_INTEGER_FIELD_UPDATER = "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;" extends "Ljava/lang/Object;" implements [];
    static "newUpdater" "(Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;" => new_updater;
    fn "get" | "getAndIncrement" | "getAndDecrement" | "incrementAndGet" | "decrementAndGet" "(Ljava/lang/Object;)I" => updater_call;
    fn "getAndSet" | "getAndAdd" | "addAndGet" "(Ljava/lang/Object;I)I" => updater_call;
    fn "set" | "lazySet" "(Ljava/lang/Object;I)V" => updater_call;
    fn "compareAndSet" | "weakCompareAndSet" "(Ljava/lang/Object;II)Z" => updater_call;
}

class! {
    ATOMIC_LONG_FIELD_UPDATER = "Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;" extends "Ljava/lang/Object;" implements [];
    static "newUpdater" "(Ljava/lang/Class;Ljava/lang/String;)Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;" => new_updater;
    fn "get" | "getAndIncrement" | "getAndDecrement" | "incrementAndGet" | "decrementAndGet" "(Ljava/lang/Object;)J" => updater_call;
    fn "getAndSet" | "getAndAdd" | "addAndGet" "(Ljava/lang/Object;J)J" => updater_call;
    fn "set" | "lazySet" "(Ljava/lang/Object;J)V" => updater_call;
    fn "compareAndSet" | "weakCompareAndSet" "(Ljava/lang/Object;JJ)Z" => updater_call;
}

class! {
    /// The class above every class made at run time; the calls are in `eval/proxy.rs`.
    PROXY = "Ljava/lang/reflect/Proxy;" extends "Ljava/lang/Object;" implements ["Ljava/io/Serializable;"];
    static "newProxyInstance" "(Ljava/lang/ClassLoader;[Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;" => |ev, _, _, _, args| {
        ev.new_proxy(&arg(args, 1), arg(args, 2)).map(Some)
    };
    static "getProxyClass" "(Ljava/lang/ClassLoader;[Ljava/lang/Class;)Ljava/lang/Class;" => |ev, _, _, _, args| {
        let class = ev.proxy_class_for(&arg(args, 1))?;
        Ok(Some(EvalValue::Class(class)))
    };
    static "isProxyClass" "(Ljava/lang/Class;)Z" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let class = ev.class_descriptor(args, 0)?;
        ret_bool(ev.proxy_interfaces(&class).is_some())
    };
    static "getInvocationHandler" "(Ljava/lang/Object;)Ljava/lang/reflect/InvocationHandler;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let proxy = arg(args, 0);
        ev.object_id_or_class(&proxy)?;
        match ev.proxy_handler(&proxy) {
            Some(handler) => Ok(Some(handler)),
            None => ev.throw_java(IAE, Some("not a proxy instance")),
        }
    };
}

/// The `Package` of a class. Android's class loaders make one for any name, without a manifest.
#[derive(Debug)]
pub struct Package(String);

native_object!(Package, _s => "Ljava/lang/Package;",
    fn java_hash_code(&self) -> Option<i32> {
        Some(crate::jdk::strings::java_hash(&self.0.encode_utf16().collect::<Vec<u16>>()))
    }
);

/// `Class.getPackage()` of the class `desc`: `null` for a primitive type, an array and a class
/// without a package.
pub(crate) fn package_of(ev: &mut Evaluator<'_, '_>, desc: &str) -> EvalResult<EvalValue> {
    let package = desc.strip_prefix('L').and_then(|d| d.rsplit_once('/'));
    let Some((path, _)) = package else {
        return Ok(EvalValue::Null);
    };
    let name = path.replace('/', ".");
    ev.singleton(&format!("package:{name}"), |ev| {
        ev.alloc_native(make_native(Package(name)))
    })
}

class! {
    PACKAGE = "Ljava/lang/Package;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/reflect/AnnotatedElement;"];
    fn "getName" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let name = with::<Package, _>(h, |p| p.0.clone())?;
        ev.alloc_str(&name).map(Some)
    };
    // It depends on the API level the app targets.
    fn "toString" "()Ljava/lang/String;" => |_, _, _, _, _, _| {
        refuse(Reason::Unmodelled, "Package.toString")
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &PACKAGE,
    &LOCALE,
    &ENUM,
    &ROUNDING_MODE,
    &CURRENCY,
    &COLLATOR,
    &RULE_BASED_COLLATOR,
    &THREAD_LOCAL,
    &INHERITABLE_THREAD_LOCAL,
    &STACK_TRACE_ELEMENT,
    &CHARACTER,
    &ATOMIC_REFERENCE_FIELD_UPDATER,
    &ATOMIC_INTEGER_FIELD_UPDATER,
    &ATOMIC_LONG_FIELD_UPDATER,
    &PROXY,
];
