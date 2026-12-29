//! `java.util.TimeZone`: the zones the device profiles and common code name, with the
//! daylight-saving rules in force since 2007. Another zone id refuses.

use super::builtins::make_native;
use super::support::{Handled, arg, long, ret_bool, ret_int, with};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{Reason, refuse};
use crate::value::{EvalValue, ObjId};

pub(super) const MINUTE: i64 = 60_000;
pub(super) const HOUR: i64 = 60 * MINUTE;
pub(super) const DAY: i64 = 24 * HOUR;

/// When clocks go one hour forward.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Daylight {
    No,
    /// Second Sunday of March to first Sunday of November, 02:00 local time.
    UnitedStates,
    /// Last Sunday of March to last Sunday of October, 01:00 UTC.
    Europe,
}

/// Zone id, standard offset in minutes, daylight-saving rule.
const ZONES: [(&str, i32, Daylight); 21] = [
    ("GMT", 0, Daylight::No),
    ("UTC", 0, Daylight::No),
    ("Etc/GMT", 0, Daylight::No),
    ("Etc/UTC", 0, Daylight::No),
    ("America/New_York", -300, Daylight::UnitedStates),
    ("America/Chicago", -360, Daylight::UnitedStates),
    ("America/Denver", -420, Daylight::UnitedStates),
    ("America/Los_Angeles", -480, Daylight::UnitedStates),
    ("Europe/London", 0, Daylight::Europe),
    ("Europe/Paris", 60, Daylight::Europe),
    ("Europe/Berlin", 60, Daylight::Europe),
    ("Europe/Madrid", 60, Daylight::Europe),
    ("Europe/Rome", 60, Daylight::Europe),
    ("Europe/Warsaw", 60, Daylight::Europe),
    ("Asia/Kolkata", 330, Daylight::No),
    ("Asia/Shanghai", 480, Daylight::No),
    ("Asia/Hong_Kong", 480, Daylight::No),
    ("Asia/Singapore", 480, Daylight::No),
    ("Asia/Tokyo", 540, Daylight::No),
    ("Asia/Seoul", 540, Daylight::No),
    ("Asia/Dubai", 240, Daylight::No),
];

#[derive(Debug)]
struct Zone {
    id: String,
    raw_minutes: i32,
    daylight: Daylight,
}

native_object!(Zone, _s => "Llibcore/util/ZoneInfo;",
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<Self>()?;
        Some(self.id == other.id && self.raw_minutes == other.raw_minutes)
    }
);

/// Days from 1970-01-01 to the given day (Gregorian; Howard Hinnant's `days_from_civil`).
fn days_to(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// Year, month and day of the day `days` after 1970-01-01, the inverse of [`days_to`].
pub(super) fn civil_from(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, (mp + 2) % 12 + 1);
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// The first Sunday on or after day `days` (1970-01-01 was a Thursday).
fn sunday_from(days: i64) -> i64 {
    days + (3 - days).rem_euclid(7)
}

impl Zone {
    /// Whether daylight-saving time holds at `at`; `None` for a time before the rules above.
    fn in_daylight(&self, at: i64) -> Option<bool> {
        if self.daylight == Daylight::No {
            return Some(false);
        }
        if at < days_to(2007, 1, 1) * DAY {
            return None;
        }
        let raw = i64::from(self.raw_minutes) * MINUTE;
        // No rule changes the clock near New Year, so an estimate of the year from above works.
        let mut year = 1970 + at.div_euclid(DAY) / 365;
        while days_to(year, 1, 1) * DAY > at {
            year -= 1;
        }
        let (from, to) = if self.daylight == Daylight::UnitedStates {
            (
                sunday_from(days_to(year, 3, 8)) * DAY + 2 * HOUR - raw,
                sunday_from(days_to(year, 11, 1)) * DAY + HOUR - raw,
            )
        } else {
            (
                sunday_from(days_to(year, 3, 25)) * DAY + HOUR,
                sunday_from(days_to(year, 10, 25)) * DAY + HOUR,
            )
        };
        Some((from..to).contains(&at))
    }

    /// The zone `TimeZone.getTimeZone(id)` answers, `None` for one without data here.
    fn named(id: &str) -> Option<Self> {
        let zone = |id: &str, raw_minutes, daylight| Self {
            id: id.to_owned(),
            raw_minutes,
            daylight,
        };
        if let Some((id, raw, daylight)) = ZONES.iter().find(|z| z.0 == id) {
            return Some(zone(id, *raw, *daylight));
        }
        // `GMT+h`, `GMT+hh`, `GMT+hmm`, `GMT+hhmm` and `GMT+hh:mm`.
        let custom = id.strip_prefix("GMT")?;
        let digits = custom.strip_prefix(['+', '-'])?;
        let (h, m) = match digits.split_once(':') {
            Some(parts) => parts,
            None if digits.len() <= 2 => (digits, "00"),
            None => digits.split_at_checked(digits.len() - 2)?,
        };
        let number = |s: &str, max: i32| {
            let ok = matches!(s.len(), 1 | 2) && s.bytes().all(|b| b.is_ascii_digit());
            s.parse::<i32>().ok().filter(|n| ok && *n <= max)
        };
        let minutes = number(h, 23)? * 60 + number(m, 59).filter(|_| m.len() == 2)?;
        if minutes == 0 {
            return Some(zone("GMT", 0, Daylight::No));
        }
        let sign = if custom.starts_with('-') { '-' } else { '+' };
        let id = format!("GMT{sign}{:02}:{:02}", minutes / 60, minutes % 60);
        let raw = if sign == '-' { -minutes } else { minutes };
        Some(zone(&id, raw, Daylight::No))
    }
}

/// The id of the zone `TimeZone.getTimeZone(id)` answers, `None` for one without data here.
pub(super) fn named_id(id: &str) -> Option<String> {
    Zone::named(id).map(|z| z.id)
}

fn new_zone(ev: &mut Evaluator<'_, '_>, id: &str) -> Handled {
    ev.charge(1)?;
    match Zone::named(id) {
        Some(z) => ev.alloc_native(make_native(z)).map(Some),
        None => refuse(Reason::Unmodelled, "TimeZone id"),
    }
}

impl Evaluator<'_, '_> {
    /// `TimeZone.getDefault()`.
    pub(super) fn default_zone(&mut self) -> Handled {
        let id = self.policy.sandbox.device.timezone();
        new_zone(self, id)
    }
}

fn zone_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let at = if name == "getOffset" {
        long(args, 1)?
    } else {
        0
    };
    let hour = 3_600_000;
    let (raw, uses_daylight, daylight_at) = with::<Zone, _>(h, |z| {
        let raw = z.raw_minutes * 60_000;
        (raw, z.daylight != Daylight::No, z.in_daylight(at))
    })?;
    match name {
        "getRawOffset" => ret_int(raw),
        "getDSTSavings" => ret_int(if uses_daylight { hour } else { 0 }),
        "getOffset" => match daylight_at {
            Some(daylight) => ret_int(raw + if daylight { hour } else { 0 }),
            None => refuse(Reason::Unmodelled, "TimeZone.getOffset before 2007"),
        },
        _ => ret_bool(uses_daylight),
    }
}

class! {
    TIME_ZONE = "Ljava/util/TimeZone;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;", "Ljava/lang/Cloneable;"];
    static "getDefault" "()Ljava/util/TimeZone;" => |ev, _, _, _, _| ev.default_zone();
    static "getTimeZone" "(Ljava/lang/String;)Ljava/util/TimeZone;" => |ev, _, _, _, args| {
        let id = ev.read_str_req(&arg(args, 0), "TimeZone.getTimeZone(null)")?;
        new_zone(ev, &id)
    };
    fn "getID" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let id = with::<Zone, _>(h, |z| z.id.clone())?;
        ev.alloc_str(&id).map(Some)
    };
    fn "getRawOffset" | "getDSTSavings" "()I" => zone_call;
    fn "getOffset" "(J)I" => zone_call;
    fn "useDaylightTime" | "observesDaylightTime" "()Z" => zone_call;
}

class! {
    /// The class of every zone Android hands out.
    ZONE_INFO = "Llibcore/util/ZoneInfo;" extends "Ljava/util/TimeZone;" implements [];
}

pub static ALL_CLASSES: &[&ClassDef] = &[&TIME_ZONE, &ZONE_INFO];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_saving_starts_and_ends_on_time() {
        let changes = |id: &str, starts: i64, ends: i64| {
            let z = Zone::named(id).unwrap();
            assert_eq!(z.in_daylight(starts - 1), Some(false), "{id}");
            assert_eq!(z.in_daylight(starts), Some(true), "{id}");
            assert_eq!(z.in_daylight(ends - 1), Some(true), "{id}");
            assert_eq!(z.in_daylight(ends), Some(false), "{id}");
        };
        // 2025-03-09T07:00Z, 2025-11-02T06:00Z; 2025-03-30T01:00Z, 2025-10-26T01:00Z.
        changes("America/New_York", 1_741_503_600_000, 1_762_063_200_000);
        changes("Europe/London", 1_743_296_400_000, 1_761_440_400_000);
        assert_eq!(Zone::named("GMT-0530").unwrap().id, "GMT-05:30");
        assert_eq!(Zone::named("GMT+8").unwrap().raw_minutes, 480);
        assert!(Zone::named("GMT+25").is_none());
    }
}
