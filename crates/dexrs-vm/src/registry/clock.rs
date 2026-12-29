//! `java.time.Clock` over the sandbox's clock, and the `ZoneId`s it is given: `ZoneOffset.UTC`
//! and regions [`super::timezone`] has data for. Their rules are not modelled.

use super::builtins::make_native;
use super::support::{Handled, arg, lost_state, with};
use super::text::{Instant, Utc, utc_offset};
use super::timezone::named_id;
use super::{ClassDef, NativeHandle, NativeObject};
use crate::eval::Evaluator;
use crate::jdk::strings::java_hash;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::EvalValue;

fn string_hash(s: &str) -> i32 {
    java_hash(&s.encode_utf16().collect::<Vec<u16>>())
}

/// A zone with a name, such as `Europe/Warsaw`.
#[derive(Debug, PartialEq)]
pub struct Region(String);

native_object!(Region, _s => "Ljava/time/ZoneRegion;",
    fn to_java_string(&self) -> Option<String> {
        Some(self.0.clone())
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>() == Some(self))
    }
    fn java_hash_code(&self) -> Option<i32> {
        Some(string_hash(&self.0))
    }
);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    System,
    /// Milliseconds since 1970.
    Fixed(i64),
    /// The system clock, rounded down to a multiple of this many milliseconds.
    Tick(i64),
}

/// A `Clock` of the framework.
#[derive(Debug)]
pub struct Clock {
    kind: Kind,
    zone: EvalValue,
    /// `zone.getId()`, `Z` for `ZoneOffset.UTC` only.
    zone_id: String,
}

native_object!(Clock, s => match s.kind {
        Kind::System => "Ljava/time/Clock$SystemClock;",
        Kind::Fixed(_) => "Ljava/time/Clock$FixedClock;",
        Kind::Tick(_) => "Ljava/time/Clock$TickClock;",
    },
    fn to_java_string(&self) -> Option<String> {
        let zone = &self.zone_id;
        Some(match self.kind {
            Kind::System => format!("SystemClock[{zone}]"),
            Kind::Fixed(ms) => format!("FixedClock[{},{zone}]", Instant(ms).to_java_string()?),
            Kind::Tick(step) => {
                let step = match step {
                    1 => "PT0.001S",
                    1000 => "PT1S",
                    _ => "PT1M",
                };
                format!("TickClock[SystemClock[{zone}],{step}]")
            }
        })
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>().is_some_and(|o| {
            self.kind == o.kind && self.zone_id == o.zone_id
        }))
    }
    fn java_hash_code(&self) -> Option<i32> {
        let zone = if self.zone_id == "Z" { 0 } else { string_hash(&self.zone_id) };
        Some(match self.kind {
            Kind::System => zone.wrapping_add(1),
            Kind::Fixed(ms) => Instant(ms).java_hash_code()? ^ zone,
            Kind::Tick(step) => {
                let nanos = step * 1_000_000;
                zone.wrapping_add(1) ^ (nanos ^ (nanos >> 32)) as i32
            }
        })
    }
);

/// The id of a `ZoneId`; `null` throws.
fn zone_id(ev: &mut Evaluator<'_, '_>, zone: &EvalValue) -> EvalResult<String> {
    ev.object_id(zone)?;
    if ev.native_of::<Utc>(zone).is_some() {
        return Ok("Z".to_owned());
    }
    match ev.native_of::<Region>(zone) {
        Some(h) => with::<Region, _>(&h, |r| r.0.clone()),
        None => refuse(Reason::Unmodelled, "ZoneId of another class"),
    }
}

/// `ZoneId.systemDefault()`: the zone of the device.
fn default_region(ev: &mut Evaluator<'_, '_>) -> EvalResult<EvalValue> {
    let id = ev.policy.sandbox.device.timezone();
    match named_id(id) {
        Some(id) => ev.alloc_native(make_native(Region(id))),
        None => refuse(Reason::Unmodelled, "ZoneId of the device"),
    }
}

fn new_clock(ev: &mut Evaluator<'_, '_>, kind: Kind, zone: EvalValue) -> Handled {
    let zone_id = zone_id(ev, &zone)?;
    let clock = Clock {
        kind,
        zone,
        zone_id,
    };
    ev.alloc_native(make_native(clock)).map(Some)
}

fn tick(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let step = match name {
        "tickMillis" => 1,
        "tickSeconds" => 1000,
        _ => 60_000,
    };
    new_clock(ev, Kind::Tick(step), arg(args, 0))
}

/// `clock.millis()`.
fn read(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<i64> {
    ev.charge(1)?;
    let step = match with::<Clock, _>(h, |c| c.kind)? {
        Kind::Fixed(ms) => return Ok(ms),
        Kind::System => 1,
        Kind::Tick(step) => step,
    };
    let now = ev.sandbox.as_mut().ok_or_else(lost_state)?.next_wall_ms();
    Ok(now - now.rem_euclid(step))
}

class! {
    CLOCK = "Ljava/time/Clock;" extends "Ljava/lang/Object;" implements [];
    static "systemUTC" "()Ljava/time/Clock;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let zone = utc_offset(ev)?;
        new_clock(ev, Kind::System, zone)
    };
    static "systemDefaultZone" "()Ljava/time/Clock;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let zone = default_region(ev)?;
        new_clock(ev, Kind::System, zone)
    };
    static "system" "(Ljava/time/ZoneId;)Ljava/time/Clock;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        new_clock(ev, Kind::System, arg(args, 0))
    };
    static "fixed" "(Ljava/time/Instant;Ljava/time/ZoneId;)Ljava/time/Clock;"
        => |ev, _, _, _, args| {
            ev.charge(1)?;
            ev.object_id(&arg(args, 0))?;
            let Some(h) = ev.native_of::<Instant>(&arg(args, 0)) else {
                return refuse(Reason::Unmodelled, "Clock.fixed of this instant");
            };
            let ms = with::<Instant, _>(&h, |i| i.0)?;
            new_clock(ev, Kind::Fixed(ms), arg(args, 1))
        };
    static "tickMillis" | "tickSeconds" | "tickMinutes" "(Ljava/time/ZoneId;)Ljava/time/Clock;"
        => tick;
    fn "millis" "()J" => |ev, _, h, _, _, _| Ok(Some(EvalValue::I64(read(ev, h)?)));
    fn "instant" "()Ljava/time/Instant;" => |ev, _, h, _, _, _| {
        let now = read(ev, h)?;
        ev.alloc_native(make_native(Instant(now))).map(Some)
    };
    fn "getZone" "()Ljava/time/ZoneId;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Clock, _>(h, |c| Some(c.zone.clone()))
    };
    fn "withZone" "(Ljava/time/ZoneId;)Ljava/time/Clock;" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let zone = zone_id(ev, &arg(args, 1))?;
        let (kind, same) = with::<Clock, _>(h, |c| (c.kind, c.zone_id == zone))?;
        if same {
            return Ok(Some(EvalValue::Ref(id)));
        }
        new_clock(ev, kind, arg(args, 1))
    };
    fn "toString" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        match with::<Clock, _>(h, |c| c.to_java_string())? {
            Some(text) => ev.alloc_str(&text).map(Some),
            None => refuse(Reason::Unmodelled, "Clock.toString of this year"),
        }
    };
}

class! {
    SYSTEM_CLOCK = "Ljava/time/Clock$SystemClock;" extends "Ljava/time/Clock;"
        implements ["Ljava/io/Serializable;"];
}

class! {
    FIXED_CLOCK = "Ljava/time/Clock$FixedClock;" extends "Ljava/time/Clock;"
        implements ["Ljava/io/Serializable;"];
}

class! {
    TICK_CLOCK = "Ljava/time/Clock$TickClock;" extends "Ljava/time/Clock;"
        implements ["Ljava/io/Serializable;"];
}

class! {
    ZONE_ID = "Ljava/time/ZoneId;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;"];
    static "systemDefault" "()Ljava/time/ZoneId;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        default_region(ev).map(Some)
    };
    static "of" "(Ljava/lang/String;)Ljava/time/ZoneId;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let id = ev.read_str_req(&arg(args, 0), "ZoneId.of(null)")?;
        if &*id == "Z" {
            return utc_offset(ev).map(Some);
        }
        // `TimeZone` reads offsets such as `GMT+800` by other rules.
        match named_id(&id).filter(|known| *known == *id && !id.contains(['+', '-'])) {
            Some(id) => ev.alloc_native(make_native(Region(id))).map(Some),
            None => refuse(Reason::Unmodelled, "ZoneId.of this id"),
        }
    };
    fn "getId" "()Ljava/lang/String;" => |ev, id, _, _, _, _| {
        ev.charge(1)?;
        let id = zone_id(ev, &EvalValue::Ref(id))?;
        ev.alloc_str(&id).map(Some)
    };
}

class! {
    /// The class of every zone with a name.
    ZONE_REGION = "Ljava/time/ZoneRegion;" extends "Ljava/time/ZoneId;" implements [];
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &CLOCK,
    &SYSTEM_CLOCK,
    &FIXED_CLOCK,
    &TICK_CLOCK,
    &ZONE_ID,
    &ZONE_REGION,
];
