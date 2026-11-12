//! A seeded `java.util.Random` (`docs/DEOBF.md` §3.2; the plugin's `RandomHandler`): the
//! linear congruential generator of the class's specification. An unseeded `Random` is
//! never evaluated; `nextGaussian` needs `StrictMath.log` and goes to the helper.

#![allow(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    reason = "IEEE 754 arithmetic as the JLS defines it: exact comparisons and the JLS conversions are the point"
)]

use super::{Host, JdkMember, arg, int, long, ok_bool, ok_int, ok_long};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj};

type R = EvalResult<Option<EvalValue>>;

const MULTIPLIER: i64 = 0x5_DEEC_E66D;
const ADDEND: i64 = 0xB;
const MASK: i64 = (1 << 48) - 1;

/// The scrambled state `setSeed(seed)` stores.
#[must_use]
pub fn scramble(seed: i64) -> i64 {
    (seed ^ MULTIPLIER) & MASK
}

/// One step of the generator: the new state and `next(bits)`.
#[must_use]
pub fn next(state: i64, bits: u32) -> (i64, i32) {
    let s = state.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND) & MASK;
    (s, ((s as u64) >> (48 - bits)) as i32)
}

/// The generator's state machine over one `Random`.
struct Gen<'h> {
    host: &'h mut dyn Host,
    id: crate::value::ObjId,
    state: i64,
    steps: u64,
}

impl Gen<'_> {
    fn next(&mut self, bits: u32) -> EvalResult<i32> {
        // A rejection loop may run long on adversarial bounds: charge every step.
        self.steps += 1;
        if self.steps % 64 == 0 {
            self.host.charge(64)?;
        }
        let (s, v) = next(self.state, bits);
        self.state = s;
        Ok(v)
    }

    fn next_int_bounded(&mut self, bound: i32) -> EvalResult<i32> {
        if bound <= 0 {
            return refuse(Reason::Throws, "bound must be positive");
        }
        let mut r = self.next(31)?;
        let m = bound - 1;
        if bound & m == 0 {
            return Ok(((i64::from(bound) * i64::from(r)) >> 31) as i32);
        }
        let mut u = r;
        loop {
            r = u % bound;
            if u.wrapping_sub(r).wrapping_add(m) >= 0 {
                return Ok(r);
            }
            u = self.next(31)?;
        }
    }

    fn next_int(&mut self) -> EvalResult<i32> {
        self.next(32)
    }

    fn finish(self) -> EvalResult<()> {
        let Gen {
            host, id, state, ..
        } = self;
        match host.heap_mut().get_mut(id) {
            Some(Obj::Random(s)) => {
                *s = state;
                Ok(())
            }
            _ => refuse(Reason::Unmodelled, "not a Random"),
        }
    }
}

/// The `Random` members whose home is Rust.
pub(crate) fn random_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let recv = arg(args, 0)?.clone();
    if m.name == "<init>" {
        if m.descriptor != "(J)V" {
            return refuse(Reason::Unmodelled, "unseeded Random");
        }
        let seed = long(args, 1)?;
        return super::strings::construct(host, args, Obj::Random(scramble(seed)));
    }
    let EvalValue::Ref(id) = recv else {
        return match recv {
            v if v.is_null() => refuse(Reason::Throws, "null Random"),
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque Random"),
            _ => refuse(Reason::Unmodelled, "not a Random"),
        };
    };
    let state = match host.heap().get(id) {
        Some(Obj::Random(s)) => *s,
        _ => return refuse(Reason::Unmodelled, "not a Random"),
    };
    if m.name == "setSeed" {
        let seed = long(args, 1)?;
        if let Some(Obj::Random(s)) = host.heap_mut().get_mut(id) {
            *s = scramble(seed);
        }
        return Ok(None);
    }
    if m.name == "nextBytes" {
        let ArrData::B(mut bytes) = super::array_data(host, args, 1)? else {
            return refuse(Reason::Unmodelled, "not a byte[]");
        };
        let mut g = Gen {
            host: &mut *host,
            id,
            state,
            steps: 0,
        };
        let mut i = 0;
        while i < bytes.len() {
            let mut rnd = g.next_int()?;
            let n = (bytes.len() - i).min(4);
            for _ in 0..n {
                if let Some(b) = bytes.get_mut(i) {
                    *b = rnd as i8;
                }
                i += 1;
                rnd >>= 8;
            }
        }
        g.finish()?;
        let target = host.heap_mut().array_mut(arg(args, 1)?)?;
        target.data = ArrData::B(bytes);
        return Ok(None);
    }
    let mut g = Gen {
        host: &mut *host,
        id,
        state,
        steps: 0,
    };
    let out = match (m.name, m.descriptor) {
        ("nextInt", "()I") => EvalValue::I32(g.next_int()?),
        ("nextInt", "(I)I") => EvalValue::I32(g.next_int_bounded(int(args, 1)?)?),
        ("nextInt", "(II)I") => {
            // RandomGenerator.nextInt(origin, bound) by RandomSupport.boundedNextInt.
            let (origin, bound) = (int(args, 1)?, int(args, 2)?);
            if origin >= bound {
                return refuse(Reason::Throws, "bound must be greater than origin");
            }
            let mut r = g.next_int()?;
            let n = bound.wrapping_sub(origin);
            let mm = n.wrapping_sub(1);
            if n & mm == 0 {
                r = (r & mm).wrapping_add(origin);
            } else if n > 0 {
                let mut u = ((r as u32) >> 1) as i32;
                loop {
                    r = u % n;
                    if u.wrapping_add(mm).wrapping_sub(r) >= 0 {
                        break;
                    }
                    u = ((g.next_int()? as u32) >> 1) as i32;
                }
                r = r.wrapping_add(origin);
            } else {
                while r < origin || r >= bound {
                    r = g.next_int()?;
                }
            }
            EvalValue::I32(r)
        }
        ("nextLong", "()J") => {
            let hi = i64::from(g.next(32)?);
            let lo = i64::from(g.next(32)?);
            EvalValue::I64((hi << 32).wrapping_add(lo))
        }
        ("nextBoolean", _) => EvalValue::I32(i32::from(g.next(1)? != 0)),
        ("nextFloat", _) => EvalValue::float(g.next(24)? as f32 / (1 << 24) as f32),
        ("nextDouble", "()D") => {
            let hi = i64::from(g.next(26)?);
            let lo = i64::from(g.next(27)?);
            EvalValue::double(((hi << 27) + lo) as f64 * (1.0 / (1u64 << 53) as f64))
        }
        _ => return refuse(Reason::Unmodelled, "Random member"),
    };
    g.finish()?;
    let _ = (ok_bool, ok_int, ok_long);
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_matches_the_jdk_sequence() {
        // new Random(42).nextInt() is -1170105035 on every conforming JVM.
        let s = scramble(42);
        let (s, v) = next(s, 32);
        assert_eq!(v, -1_170_105_035);
        let (_, v) = next(s, 32);
        assert_eq!(v, 234_785_527);
    }
}
