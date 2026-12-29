//! `java.util.Date` and `java.text.SimpleDateFormat`, for formatting only. A pattern letter, a
//! locale or a time whose text is not certain refuses when it is formatted.

use std::fmt::Write as _;

use super::builtins::make_native;
use super::support::{
    Handled, IAE, NPE, arg, int, long, lost_state, ret_bool, ret_int, void, with,
};
use super::timezone::{DAY, HOUR, MINUTE, civil_from};
use super::{ClassDef, NativeHandle, NativeObject};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, Obj, ObjId};

/// A `Date`: milliseconds since 1970.
#[derive(Debug)]
pub struct Date(i64);

native_object!(Date, _s => "Ljava/util/Date;",
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>().is_some_and(|o| o.0 == self.0))
    }
    fn java_hash_code(&self) -> Option<i32> {
        Some(self.0 as i32 ^ (self.0 >> 32) as i32)
    }
);

impl Evaluator<'_, '_> {
    /// `date.getTime()`, virtually; `null` throws.
    fn date_millis(&mut self, date: &EvalValue) -> EvalResult<i64> {
        self.object_id(date)?;
        if self.native_of::<Date>(date).is_none() {
            return self.throw_java("Ljava/lang/ClassCastException;", None);
        }
        match self.java_call(date, "getTime", "()J", &[])? {
            Some(EvalValue::I64(ms)) => Ok(ms),
            _ => refuse(Reason::Unmodelled, "Date.getTime result"),
        }
    }
}

/// An `Instant` in whole milliseconds since 1970.
#[derive(Debug)]
pub struct Instant(pub(super) i64);

native_object!(Instant, _s => "Ljava/time/Instant;",
    // Other years have a sign.
    fn to_java_string(&self) -> Option<String> {
        let (year, month, day) = civil_from(self.0.div_euclid(DAY));
        let of_day = self.0.rem_euclid(DAY);
        let (h, m, s) = (of_day / HOUR, of_day / MINUTE % 60, of_day / 1000 % 60);
        let fraction = match of_day % 1000 {
            0 => String::new(),
            ms => format!(".{ms:03}"),
        };
        (0..=9999).contains(&year).then(|| {
            format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}{fraction}Z")
        })
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>().is_some_and(|o| o.0 == self.0))
    }
    fn java_hash_code(&self) -> Option<i32> {
        let (secs, nanos) = self.parts();
        Some((secs as i32 ^ (secs >> 32) as i32).wrapping_add(nanos.wrapping_mul(51)))
    }
);

impl Instant {
    /// The seconds, and the nanoseconds after them.
    fn parts(&self) -> (i64, i32) {
        (
            self.0.div_euclid(1000),
            self.0.rem_euclid(1000) as i32 * 1_000_000,
        )
    }
}

class! {
    INSTANT = "Ljava/time/Instant;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;", "Ljava/lang/Comparable;"];
    static "now" "()Ljava/time/Instant;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let now = ev.sandbox.as_mut().ok_or_else(lost_state)?.next_wall_ms();
        ev.alloc_native(make_native(Instant(now))).map(Some)
    };
    static "ofEpochMilli" "(J)Ljava/time/Instant;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        ev.alloc_native(make_native(Instant(long(args, 0)?))).map(Some)
    };
    fn "toEpochMilli" | "getEpochSecond" "()J" => |ev, _, h, name, _, _| {
        ev.charge(1)?;
        let millis = name == "toEpochMilli";
        with::<Instant, _>(h, |i| {
            Some(EvalValue::I64(if millis { i.0 } else { i.parts().0 }))
        })
    };
    fn "atOffset" "(Ljava/time/ZoneOffset;)Ljava/time/OffsetDateTime;"
        => |ev, _, h, _, _, args| {
            ev.charge(1)?;
            ev.object_id(&arg(args, 1))?;
            if ev.native_of::<Utc>(&arg(args, 1)).is_none() {
                return refuse(Reason::Unmodelled, "Instant.atOffset of this offset");
            }
            let ms = with::<Instant, _>(h, |i| i.0)?;
            ev.alloc_native(make_native(DateTime(ms, OFFSET_DATE_TIME.desc))).map(Some)
        };
    fn "getNano" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Instant, _>(h, |i| i.parts().1)?)
    };
    fn "toString" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        match with::<Instant, _>(h, |i| i.to_java_string())? {
            Some(text) => ev.alloc_str(&text).map(Some),
            None => refuse(Reason::Unmodelled, "Instant.toString of this year"),
        }
    };
}

/// `ZoneOffset.UTC`, the only offset there is.
#[derive(Debug)]
pub struct Utc;

native_object!(Utc, _s => "Ljava/time/ZoneOffset;",
    fn to_java_string(&self) -> Option<String> {
        Some("Z".to_owned())
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().is::<Self>())
    }
    fn java_hash_code(&self) -> Option<i32> {
        Some(0)
    }
);

/// `ZoneOffset.UTC`.
pub(super) fn utc_offset(ev: &mut Evaluator<'_, '_>) -> EvalResult<EvalValue> {
    ev.singleton("java.time:UTC", |ev| ev.alloc_native(make_native(Utc)))
}

/// An `OffsetDateTime` or `LocalDateTime` in UTC: its instant and its class.
#[derive(Debug)]
pub struct DateTime(i64, &'static str);

native_object!(DateTime, s => s.1);

/// `DateTimeFormatter.ISO_LOCAL_DATE`.
#[derive(Debug)]
pub struct IsoLocalDate;

native_object!(IsoLocalDate, _s => "Ljava/time/format/DateTimeFormatter;");

class! {
    ZONE_OFFSET = "Ljava/time/ZoneOffset;" extends "Ljava/time/ZoneId;"
        implements ["Ljava/lang/Comparable;"];
    sget "UTC" "Ljava/time/ZoneOffset;" => |ev, _, _, _| {
        ev.charge(1)?;
        utc_offset(ev)
    };
}

class! {
    OFFSET_DATE_TIME = "Ljava/time/OffsetDateTime;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;", "Ljava/lang/Comparable;"];
    fn "toLocalDateTime" "()Ljava/time/LocalDateTime;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let ms = with::<DateTime, _>(h, |d| d.0)?;
        ev.alloc_native(make_native(DateTime(ms, LOCAL_DATE_TIME.desc))).map(Some)
    };
    fn "equals" "(Ljava/lang/Object;)Z" => unmodelled_date_time;
    fn "hashCode" "()I" => unmodelled_date_time;
    fn "toString" "()Ljava/lang/String;" => unmodelled_date_time;
}

class! {
    LOCAL_DATE_TIME = "Ljava/time/LocalDateTime;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;", "Ljava/lang/Comparable;"];
    fn "format" "(Ljava/time/format/DateTimeFormatter;)Ljava/lang/String;"
        => |ev, _, h, _, _, args| {
            ev.charge(1)?;
            ev.object_id(&arg(args, 1))?;
            let ms = with::<DateTime, _>(h, |d| d.0)?;
            let (year, month, day) = civil_from(ms.div_euclid(DAY));
            // Other years have a sign.
            if ev.native_of::<IsoLocalDate>(&arg(args, 1)).is_none() || !(0..=9999).contains(&year)
            {
                return refuse(Reason::Unmodelled, "LocalDateTime.format of this format or year");
            }
            ev.alloc_str(&format!("{year:04}-{month:02}-{day:02}")).map(Some)
        };
    fn "equals" "(Ljava/lang/Object;)Z" => unmodelled_date_time;
    fn "hashCode" "()I" => unmodelled_date_time;
    fn "toString" "()Ljava/lang/String;" => unmodelled_date_time;
}

class! {
    DATE_TIME_FORMATTER = "Ljava/time/format/DateTimeFormatter;" extends "Ljava/lang/Object;"
        implements [];
    sget "ISO_LOCAL_DATE" "Ljava/time/format/DateTimeFormatter;"
        => |ev, _, _, _| {
            ev.charge(1)?;
            ev.singleton("java.time:ISO_LOCAL_DATE", |ev| {
                ev.alloc_native(make_native(IsoLocalDate))
            })
        };
}

fn unmodelled_date_time(
    _: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    refuse(Reason::Unmodelled, "member of a java.time date")
}

fn date_compare(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let this = with::<Date, _>(h, |d| d.0)?;
    let other = ev.date_millis(&arg(args, 1))?;
    match name {
        "before" => ret_bool(this < other),
        "after" => ret_bool(this > other),
        _ => ret_int(this.cmp(&other) as i32),
    }
}

class! {
    DATE = "Ljava/util/Date;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;", "Ljava/lang/Cloneable;", "Ljava/lang/Comparable;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        let now = ev.sandbox.as_mut().ok_or_else(lost_state)?.next_wall_ms();
        ev.init_native_obj(recv, make_native(Date(now)))
    };
    new "(J)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Date(long(args, 1)?)))
    };
    fn "getTime" "()J" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Date, _>(h, |d| Some(EvalValue::I64(d.0)))
    };
    fn "setTime" "(J)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let ms = long(args, 1)?;
        with::<Date, _>(h, |d| d.0 = ms)?;
        void()
    };
    fn "toInstant" "()Ljava/time/Instant;" => |ev, id, _, _, _, _| {
        ev.charge(1)?;
        let ms = ev.date_millis(&EvalValue::Ref(id))?;
        ev.alloc_native(make_native(Instant(ms))).map(Some)
    };
    fn "before" | "after" "(Ljava/util/Date;)Z" => date_compare;
    fn "compareTo" "(Ljava/util/Date;)I" => date_compare;
    fn "compareTo" "(Ljava/lang/Object;)I" => date_compare;
    // Has the short name of the default zone, which depends on the locale.
    fn "toString" "()Ljava/lang/String;" => |_, _, _, _, _, _| {
        refuse(Reason::Unmodelled, "Date.toString")
    };
}

/// A piece of a compiled pattern.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    /// A pattern letter and how often it is repeated.
    Field(char, usize),
    Literal(char),
}

/// A `SimpleDateFormat`.
#[derive(Debug)]
pub struct DateFormat {
    pattern: String,
    pieces: Vec<Piece>,
    /// `language_COUNTRY`.
    locale: String,
    zone: EvalValue,
    /// For parsing only, which is not modelled.
    lenient: bool,
}

native_object!(DateFormat, _s => "Ljava/text/SimpleDateFormat;");

/// `SimpleDateFormat.compile`, with the message of its `IllegalArgumentException`.
fn compile(pattern: &str) -> Result<Vec<Piece>, String> {
    let mut pieces = Vec::new();
    let mut quoted = false;
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.next_if_eq(&'\'').is_some() {
                pieces.push(Piece::Literal('\''));
            } else {
                quoted = !quoted;
            }
        } else if quoted || !c.is_ascii_alphabetic() {
            pieces.push(Piece::Literal(c));
        } else {
            // `b` and `B` came with a later Android; formatting refuses them.
            if !"GyMdkHmsSEDFwWahKzZYuXLcbB".contains(c) {
                return Err(format!("Illegal pattern character '{c}'"));
            }
            let mut count = 1;
            while chars.next_if_eq(&c).is_some() {
                count += 1;
            }
            if c == 'X' && count > 3 {
                return Err(format!("invalid ISO 8601 format: length={count}"));
            }
            pieces.push(Piece::Field(c, count));
        }
    }
    if quoted {
        return Err("Unterminated quote".to_owned());
    }
    Ok(pieces)
}

/// Languages that write numbers with ASCII digits.
const ASCII_DIGITS: [&str; 19] = [
    "", "cs", "de", "en", "es", "fr", "id", "it", "ja", "ko", "nl", "pl", "pt", "ru", "sv", "tr",
    "uk", "vi", "zh",
];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// From 1970-01-01, a Thursday.
const WEEKDAYS: [&str; 7] = [
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
];

/// `sign`, hours and minutes of a zone offset in minutes.
fn offset_text(minutes: i64, separator: &str) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    let m = minutes.abs();
    format!("{sign}{:02}{separator}{:02}", m / 60, m % 60)
}

/// The text of `ms` in a zone `offset` milliseconds ahead of UTC; `None` where it is not certain.
fn format_pieces(pieces: &[Piece], locale: &str, ms: i64, offset: i64) -> Option<String> {
    /// 1582-10-15, when `GregorianCalendar` leaves the Julian calendar.
    const CUTOVER: i64 = -12_219_292_800_000;
    let language = locale.split('_').next().unwrap_or_default();
    let local = ms.checked_add(offset).filter(|&t| t >= CUTOVER)?;
    if !ASCII_DIGITS.contains(&language) {
        return None;
    }
    // Other English locales abbreviate differently ("Sept", "a.m.").
    let names = matches!(locale, "en" | "en_US");
    let days = local.div_euclid(DAY);
    let (year, month, day) = civil_from(days);
    let time = local.rem_euclid(DAY);
    let hour = time / HOUR;
    let named = |name: &str, count: usize| match count {
        _ if !names => None,
        4 => Some(name.to_owned()),
        1..=3 => name.get(..3).map(str::to_owned),
        _ => None,
    };
    let twelve = |h: i64, midnight: i64| if h == 0 { midnight } else { h };
    let mut out = String::new();
    for piece in pieces {
        let (c, count) = match *piece {
            Piece::Literal(c) => {
                out.push(c);
                continue;
            }
            // `format!` panics on a very large width.
            Piece::Field(_, count) if count > 64 => return None,
            Piece::Field(c, count) => (c, count),
        };
        let number = match c {
            'y' if count == 2 => year % 100,
            'y' => year,
            'M' if count > 2 => {
                let name = MONTHS.get(usize::try_from(month - 1).ok()?)?;
                out.push_str(&named(name, count)?);
                continue;
            }
            'M' => month,
            'd' => day,
            'H' => hour,
            'k' => twelve(hour, 24),
            'K' => hour % 12,
            'h' => twelve(hour % 12, 12),
            'm' => time / MINUTE % 60,
            's' => time / 1000 % 60,
            // Android gives the first digits of the fraction, computed in floating point.
            'S' if count <= 9 => {
                let fraction = f64::from((time % 1000) as i32) / 1000.0;
                (fraction * f64::from(10i32.pow(count as u32))) as i64
            }
            'E' => {
                let name = WEEKDAYS.get(usize::try_from(days.rem_euclid(7)).ok()?)?;
                out.push_str(&named(name, count)?);
                continue;
            }
            'a' if names => {
                out.push_str(if hour < 12 { "AM" } else { "PM" });
                continue;
            }
            'Z' => {
                if count == 4 {
                    out.push_str("GMT");
                }
                let separator = if count >= 4 { ":" } else { "" };
                out.push_str(&offset_text(offset / MINUTE, separator));
                continue;
            }
            'X' => {
                let text = offset_text(offset / MINUTE, if count == 3 { ":" } else { "" });
                out.push_str(match count {
                    _ if offset == 0 => "Z",
                    1 => text.get(..3)?,
                    _ => &text,
                });
                continue;
            }
            _ => return None,
        };
        let _ = write!(out, "{number:0count$}");
    }
    Some(out)
}

fn format_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let pattern = ev.read_str_req(&arg(args, 1), "SimpleDateFormat(null)")?;
    let locale = if desc == "(Ljava/lang/String;)V" {
        ev.locale_now()?.unwrap_or(EvalValue::Null)
    } else {
        arg(args, 2)
    };
    if locale.is_null() {
        return ev.throw_java(NPE, None);
    }
    let locale = ev.object_id(&locale)?;
    let locale = match ev.heap.get(locale) {
        Some(Obj::Locale(tag)) => tag.to_string(),
        _ => return refuse(Reason::Unmodelled, "SimpleDateFormat locale"),
    };
    let pieces = match compile(&pattern) {
        Ok(pieces) => pieces,
        Err(msg) => return ev.throw_java(IAE, Some(&msg)),
    };
    let zone = ev.default_zone()?.unwrap_or(EvalValue::Null);
    ev.init_native_obj(
        recv,
        make_native(DateFormat {
            pattern,
            pieces,
            locale,
            zone,
            lenient: true,
        }),
    )
}

fn format_date(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let ms = ev.date_millis(&arg(args, 1))?;
    let zone = with::<DateFormat, _>(h, |f| f.zone.clone())?;
    let offset = ev.java_call_int(&zone, "getOffset", "(J)I", &[EvalValue::I64(ms)])?;
    let (length, text) = with::<DateFormat, _>(h, |f| {
        let text = format_pieces(&f.pieces, &f.locale, ms, i64::from(offset));
        (f.pattern.len(), text)
    })?;
    ev.charge(length as u64)?;
    match text {
        Some(text) => ev.alloc_str(&text).map(Some),
        None => refuse(
            Reason::Unmodelled,
            "SimpleDateFormat pattern, locale or year",
        ),
    }
}

/// `equals`, `hashCode` and `toString`, which depend on all of the format's symbols.
fn format_identity(
    _: &mut Evaluator<'_, '_>,
    _: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    refuse(
        Reason::Unmodelled,
        "DateFormat equals, hashCode or toString",
    )
}

class! {
    FORMAT = "Ljava/text/Format;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;", "Ljava/lang/Cloneable;"];
}

class! {
    DATE_FORMAT = "Ljava/text/DateFormat;" extends "Ljava/text/Format;" implements [];
    fn "format" "(Ljava/util/Date;)Ljava/lang/String;" => format_date;
    fn "setTimeZone" "(Ljava/util/TimeZone;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        with::<DateFormat, _>(h, |f| f.zone = arg(args, 1))?;
        void()
    };
    fn "setLenient" "(Z)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let on = int(args, 1)? != 0;
        with::<DateFormat, _>(h, |f| f.lenient = on)?;
        void()
    };
    fn "isLenient" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<DateFormat, _>(h, |f| f.lenient)?)
    };
    fn "equals" "(Ljava/lang/Object;)Z" => format_identity;
    fn "hashCode" "()I" => format_identity;
    fn "toString" "()Ljava/lang/String;" => format_identity;
}

class! {
    SIMPLE_DATE_FORMAT = "Ljava/text/SimpleDateFormat;" extends "Ljava/text/DateFormat;" implements [];
    new "(Ljava/lang/String;)V" => format_init;
    new "(Ljava/lang/String;Ljava/util/Locale;)V" => format_init;
    fn "toPattern" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let pattern = with::<DateFormat, _>(h, |f| f.pattern.clone())?;
        ev.alloc_str(&pattern).map(Some)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &DATE,
    &INSTANT,
    &ZONE_OFFSET,
    &OFFSET_DATE_TIME,
    &LOCAL_DATE_TIME,
    &DATE_TIME_FORMATTER,
    &FORMAT,
    &DATE_FORMAT,
    &SIMPLE_DATE_FORMAT,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_format_as_on_android() {
        let text = |pattern: &str, locale: &str, ms: i64, offset: i64| {
            format_pieces(&compile(pattern).unwrap(), locale, ms, offset)
        };
        // 2024-02-29T00:05:09.290Z, a Thursday.
        let ms = 1_709_165_109_290;
        for (pattern, offset, expected) in [
            (
                "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
                0,
                "2024-02-29T00:05:09.290+0000",
            ),
            ("yy M d K k h a ''X''", 0, "24 2 29 0 24 12 AM 'Z'"),
            (
                "EEE, d MMM yyyy EEEE MMMM",
                0,
                "Thu, 29 Feb 2024 Thursday February",
            ),
            (
                "dd HH X XX XXX ZZZZ",
                -5 * HOUR - 30 * MINUTE,
                "28 18 -05 -0530 -05:30 GMT-05:30",
            ),
            // 0.29 * 100 is just below 29.
            ("S SS SSSS", 0, "2 28 2900"),
        ] {
            assert_eq!(
                text(pattern, "en_US", ms, offset).as_deref(),
                Some(expected)
            );
        }
        assert_eq!(text("yyyy", "de_DE", -1, 0).as_deref(), Some("1969"));
        for (pattern, locale) in [("MMM", "en_GB"), ("yyyy", "ar_EG"), ("z", "en_US")] {
            assert_eq!(text(pattern, locale, ms, 0), None, "{pattern} {locale}");
        }
        assert_eq!(text("yyyy", "en_US", i64::MIN, -1), None);
        assert_eq!(text(&"y".repeat(70_000), "en_US", ms, 0), None);
        assert_eq!(
            compile("yyyy-n").unwrap_err(),
            "Illegal pattern character 'n'"
        );
        assert_eq!(compile("'T").unwrap_err(), "Unterminated quote");
    }
}
