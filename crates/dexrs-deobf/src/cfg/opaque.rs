//! Opaque predicate and constant-branch folding over [`MethodIr`].
//!
//! Computes sound two's-complement bit/range facts ([`KnownBits32`], [`KnownBits64`]) and
//! algebraic identities over SSA values, folds constant or tautological `If` and `Switch`
//! terminators into unconditional [`Terminator::Goto`]s, prunes unreachable blocks and dead
//! strictly-pure feeder instructions, trims phi predecessors, and verifies every candidate IR
//! with [`dexrs_ir::verify`] (failing closed if verification ever fails).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use dexrs_ir::{
    BinOp, BlockId, CmpOp, Cond, ConstValue, Def, EdgeKind, FieldTarget, Fuel, InstId,
    InvokeTarget, IrBuilder, MethodIr, NumKind, Op, Operands, SwitchId, SwitchTable, Terminator,
    TextId, TypeHint, UnOp, ValueId,
};
use dexrs_model::{InvokeKind, MethodId, Prim, Program, Resolution, StringId, Symbols, TypeId};
use dexrs_plugin::{FoldKind, FoldRecord, FoldRoot, WireValue};
use dexrs_vm::{EvalFacts, EvalValue, StaticIntRange, arith};

use super::{
    EdgeKey, exception_hints_for_reachable, map_term, prune_dead_pure, remap_op, set_list,
    verify_candidate,
};

/// Maximum rounds of opaque-branch folding per method pass.
const MAX_ROUNDS: usize = 8;

/// Maximum rounds of optimistic dataflow fixpoint per pass.
const MAX_FIXPOINT_ROUNDS: usize = 12;

/// Inserts `val` into the sorted, deduplicated prefix `buf[..*len]`.
/// Returns `false` if inserting a new distinct value would exceed capacity 8.
fn small_insert(buf: &mut [i32; 8], len: &mut usize, val: i32) -> bool {
    let mut pos = 0usize;
    while pos < *len {
        let cur = buf.get(pos).copied().unwrap_or(0);
        if cur == val {
            return true;
        }
        if cur > val {
            break;
        }
        pos += 1;
    }
    if *len >= buf.len() {
        return false;
    }
    let mut j = *len;
    while j > pos {
        let prev = buf.get(j - 1).copied().unwrap_or(0);
        if let Some(slot) = buf.get_mut(j) {
            *slot = prev;
        }
        j -= 1;
    }
    if let Some(slot) = buf.get_mut(pos) {
        *slot = val;
    }
    *len += 1;
    true
}

/// Bit-level, signed-interval, and exact small-set knowledge of a 32-bit two's-complement value.
///
/// Invariants:
/// - `(zeros & ones) == 0`
/// - `i32::MIN as i64 <= min_signed <= max_signed <= i32::MAX as i64`
/// - `nonzero` implies the value is provably `!= 0` for all executions.
/// - When `small_len > 0` (`1..=8`), `small_values[..small_len]` is sorted, strictly ascending,
///   and holds every possible runtime value; unused trailing entries are `0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KnownBits32 {
    /// Bit `i` is 1 iff bit `i` of the value is provably `0` for all executions.
    zeros: u32,
    /// Bit `i` is 1 iff bit `i` of the value is provably `1` for all executions.
    ones: u32,
    /// Lower signed 32-bit bound (stored in `i64` for overflow-free arithmetic).
    min_signed: i64,
    /// Upper signed 32-bit bound (stored in `i64` for overflow-free arithmetic).
    max_signed: i64,
    /// Proven `!= 0` for all executions.
    nonzero: bool,
    /// Sorted, deduplicated exact value set when `small_len > 0`; zeroed when `small_len == 0`.
    small_values: [i32; 8],
    /// Number of valid entries in `small_values` (`1..=8`), or `0` when not tracked as a small set.
    small_len: u8,
}

impl Default for KnownBits32 {
    fn default() -> Self {
        Self::unknown()
    }
}

impl KnownBits32 {
    const I32_MIN: i64 = i32::MIN as i64;
    const I32_MAX: i64 = i32::MAX as i64;

    pub(crate) const fn unknown() -> Self {
        Self {
            zeros: 0,
            ones: 0,
            min_signed: Self::I32_MIN,
            max_signed: Self::I32_MAX,
            nonzero: false,
            small_values: [0; 8],
            small_len: 0,
        }
    }

    pub(crate) const fn exact(v: i32) -> Self {
        let u = v as u32;
        Self {
            zeros: !u,
            ones: u,
            min_signed: v as i64,
            max_signed: v as i64,
            nonzero: v != 0,
            small_values: [v, 0, 0, 0, 0, 0, 0, 0],
            small_len: 1,
        }
    }

    /// Builds a `KnownBits32` from a sorted, deduplicated non-empty slice `buf[..len]` (`1..=8`).
    fn from_small_sorted(buf: [i32; 8], len: usize) -> Self {
        if len == 0 || len > buf.len() {
            return Self::unknown();
        }
        let first = buf.first().copied().unwrap_or(0);
        if len == 1 {
            return Self::exact(first);
        }
        let mut canonical = [0i32; 8];
        let mut zeros = u32::MAX;
        let mut ones = u32::MAX;
        let mut min = first;
        let mut max = first;
        let mut nonzero = true;
        for idx in 0..len {
            let v = buf.get(idx).copied().unwrap_or(0);
            if let Some(slot) = canonical.get_mut(idx) {
                *slot = v;
            }
            if v < min {
                min = v;
            }
            if v > max {
                max = v;
            }
            zeros &= !(v as u32);
            ones &= v as u32;
            if v == 0 {
                nonzero = false;
            }
        }
        Self {
            zeros,
            ones,
            min_signed: min as i64,
            max_signed: max as i64,
            nonzero,
            small_values: canonical,
            small_len: len as u8,
        }
    }

    pub(crate) fn from_range(r: StaticIntRange) -> Self {
        let n = usize::from(r.small_len);
        if n > 0 && n <= r.small_values.len() {
            let mut buf = [0i32; 8];
            let mut len = 0usize;
            let mut ok = true;
            for idx in 0..n {
                let v = r.small_values.get(idx).copied().unwrap_or(0);
                if !small_insert(&mut buf, &mut len, v) {
                    ok = false;
                    break;
                }
            }
            if ok && len > 0 {
                return Self::from_small_sorted(buf, len);
            }
        }
        Self::with_bounds(
            r.known_zeros,
            r.known_ones,
            r.min as i64,
            r.max as i64,
            r.min > 0 || r.max < 0,
        )
    }

    pub(crate) const fn to_range(self, class: TypeId) -> Option<StaticIntRange> {
        if self.small_len == 0
            && self.zeros == 0
            && self.ones == 0
            && self.min_signed <= Self::I32_MIN
            && self.max_signed >= Self::I32_MAX
        {
            return None;
        }
        Some(StaticIntRange {
            class,
            min: self.min_signed(),
            max: self.max_signed(),
            known_zeros: self.zeros,
            known_ones: self.ones,
            small_values: self.small_values,
            small_len: self.small_len,
        })
    }

    const fn from_bits(zeros: u32, ones: u32) -> Self {
        Self::with_bounds(zeros, ones, Self::I32_MIN, Self::I32_MAX, ones != 0)
    }

    /// Constructs a canonicalized `KnownBits32`, synchronizing known bits, signed interval
    /// bounds, and `nonzero`.
    const fn with_bounds(
        mut zeros: u32,
        mut ones: u32,
        min_signed: i64,
        max_signed: i64,
        mut nonzero: bool,
    ) -> Self {
        let overlap = zeros & ones;
        zeros &= !overlap;
        ones &= !overlap;

        let bit_min = ((ones | ((!zeros) & 0x8000_0000)) as i32) as i64;
        let bit_max = (((!zeros & 0x7FFF_FFFF) | (ones & 0x8000_0000)) as i32) as i64;

        let mut min = if min_signed > bit_min {
            min_signed
        } else {
            bit_min
        };
        let mut max = if max_signed < bit_max {
            max_signed
        } else {
            bit_max
        };
        if min < Self::I32_MIN {
            min = Self::I32_MIN;
        }
        if max > Self::I32_MAX {
            max = Self::I32_MAX;
        }
        if min > max {
            min = bit_min;
            max = bit_max;
        }

        nonzero = nonzero || ones != 0 || min > 0 || max < 0;
        if nonzero {
            if min == 0 && max > 0 {
                min = 1;
            }
            if max == 0 && min < 0 {
                max = -1;
            }
        }

        if min == max {
            return Self::exact(min as i32);
        }

        if min >= 0 {
            zeros |= 0x8000_0000;
            let max_u = (max as i32) as u32;
            let lz = max_u.leading_zeros();
            if lz >= 32 {
                zeros = u32::MAX;
            } else if lz > 0 {
                zeros |= !0u32 << (32 - lz);
            }
        } else if max < 0 {
            ones |= 0x8000_0000;
            let min_u = (min as i32) as u32;
            let lo = min_u.leading_ones();
            if lo >= 32 {
                ones = u32::MAX;
            } else if lo > 0 {
                ones |= !0u32 << (32 - lo);
            }
        }

        let overlap2 = zeros & ones;
        zeros &= !overlap2;
        ones &= !overlap2;

        Self {
            zeros,
            ones,
            min_signed: min,
            max_signed: max,
            nonzero,
            small_values: [0; 8],
            small_len: 0,
        }
    }

    const fn is_unknown(self) -> bool {
        self.small_len == 0
            && self.zeros == 0
            && self.ones == 0
            && self.min_signed <= Self::I32_MIN
            && self.max_signed >= Self::I32_MAX
            && !self.nonzero
    }

    const fn as_const(self) -> Option<i32> {
        if self.small_len == 1 {
            let [first, ..] = self.small_values;
            Some(first)
        } else if (self.zeros | self.ones) == u32::MAX {
            Some(self.ones as i32)
        } else if self.min_signed == self.max_signed {
            Some(self.min_signed as i32)
        } else {
            None
        }
    }

    fn meet(self, other: Self) -> Self {
        let na = usize::from(self.small_len);
        let nb = usize::from(other.small_len);
        if na > 0 && nb > 0 {
            let mut buf = [0i32; 8];
            let mut len = 0usize;
            let mut ok = true;
            for idx in 0..na {
                let v = self.small_values.get(idx).copied().unwrap_or(0);
                if !small_insert(&mut buf, &mut len, v) {
                    ok = false;
                    break;
                }
            }
            if ok {
                for idx in 0..nb {
                    let v = other.small_values.get(idx).copied().unwrap_or(0);
                    if !small_insert(&mut buf, &mut len, v) {
                        ok = false;
                        break;
                    }
                }
            }
            if ok && len > 0 {
                return Self::from_small_sorted(buf, len);
            }
        }
        let zeros = self.zeros & other.zeros;
        let ones = self.ones & other.ones;
        let min_signed = if self.min_signed < other.min_signed {
            self.min_signed
        } else {
            other.min_signed
        };
        let max_signed = if self.max_signed > other.max_signed {
            self.max_signed
        } else {
            other.max_signed
        };
        let nonzero =
            (self.nonzero && other.nonzero) || ones != 0 || min_signed > 0 || max_signed < 0;
        Self::with_bounds(zeros, ones, min_signed, max_signed, nonzero)
    }

    const fn bit0_zero(self) -> bool {
        (self.zeros & 1) != 0
    }

    const fn bit0_one(self) -> bool {
        (self.ones & 1) != 0
    }

    const fn min_signed(self) -> i32 {
        self.min_signed as i32
    }

    const fn max_signed(self) -> i32 {
        self.max_signed as i32
    }

    const fn known_disjoint(self, other: Self) -> bool {
        (self.zeros & other.ones) != 0 || (self.ones & other.zeros) != 0
    }

    const fn and(self, other: Self) -> Self {
        let zeros = self.zeros | other.zeros;
        let ones = self.ones & other.ones;
        let (min_signed, max_signed) = if self.min_signed >= 0 && other.min_signed >= 0 {
            let max = if self.max_signed < other.max_signed {
                self.max_signed
            } else {
                other.max_signed
            };
            (0, max)
        } else if self.min_signed >= 0 {
            (0, self.max_signed)
        } else if other.min_signed >= 0 {
            (0, other.max_signed)
        } else if self.max_signed < 0 && other.max_signed < 0 {
            let max = if self.max_signed < other.max_signed {
                self.max_signed
            } else {
                other.max_signed
            };
            (Self::I32_MIN, max)
        } else {
            (Self::I32_MIN, Self::I32_MAX)
        };
        Self::with_bounds(zeros, ones, min_signed, max_signed, ones != 0)
    }

    const fn or(self, other: Self) -> Self {
        let zeros = self.zeros & other.zeros;
        let ones = self.ones | other.ones;
        let nonzero = self.nonzero || other.nonzero || ones != 0;
        let (min_signed, max_signed) = if self.min_signed >= 0 && other.min_signed >= 0 {
            let min = if self.min_signed > other.min_signed {
                self.min_signed
            } else {
                other.min_signed
            };
            let sum = self.max_signed + other.max_signed;
            let max = if sum < Self::I32_MAX {
                sum
            } else {
                Self::I32_MAX
            };
            (min, max)
        } else if self.max_signed < 0 && other.max_signed < 0 {
            let min = if self.min_signed > other.min_signed {
                self.min_signed
            } else {
                other.min_signed
            };
            (min, -1)
        } else if self.max_signed < 0 {
            (self.min_signed, -1)
        } else if other.max_signed < 0 {
            (other.min_signed, -1)
        } else {
            (Self::I32_MIN, Self::I32_MAX)
        };
        Self::with_bounds(zeros, ones, min_signed, max_signed, nonzero)
    }

    const fn xor(self, other: Self) -> Self {
        Self::from_bits(
            (self.zeros & other.zeros) | (self.ones & other.ones),
            (self.zeros & other.ones) | (self.ones & other.zeros),
        )
    }

    const fn not(self) -> Self {
        Self::with_bounds(
            self.ones,
            self.zeros,
            -1 - self.max_signed,
            -1 - self.min_signed,
            false,
        )
    }

    const fn shl(self, amt: i32) -> Self {
        let s = (amt & 31) as u32;
        if s == 0 {
            return self;
        }
        let low_zeros = (1u32 << s) - 1;
        Self::from_bits((self.zeros << s) | low_zeros, self.ones << s)
    }

    const fn ushr(self, amt: i32) -> Self {
        let s = (amt & 31) as u32;
        if s == 0 {
            return self;
        }
        let high_zeros = !((1u32 << (32 - s)) - 1);
        let zeros = (self.zeros >> s) | high_zeros;
        let ones = self.ones >> s;
        if self.min_signed >= 0 {
            Self::with_bounds(
                zeros,
                ones,
                self.min_signed >> s,
                self.max_signed >> s,
                false,
            )
        } else {
            Self::from_bits(zeros, ones)
        }
    }

    const fn shr(self, amt: i32) -> Self {
        let s = (amt & 31) as u32;
        if s == 0 {
            return self;
        }
        let high_mask = !((1u32 << (32 - s)) - 1);
        let sign_z = if (self.zeros & 0x8000_0000) != 0 {
            high_mask
        } else {
            0
        };
        let sign_o = if (self.ones & 0x8000_0000) != 0 {
            high_mask
        } else {
            0
        };
        let min_signed = ((self.min_signed as i32) >> s) as i64;
        let max_signed = ((self.max_signed as i32) >> s) as i64;
        Self::with_bounds(
            (self.zeros >> s) | sign_z,
            (self.ones >> s) | sign_o,
            min_signed,
            max_signed,
            false,
        )
    }

    const fn trailing_known_zeros(self) -> u32 {
        (!self.zeros).trailing_zeros()
    }

    const fn low_zeros_mask(k: u32) -> u32 {
        if k >= 32 { u32::MAX } else { (1u32 << k) - 1 }
    }

    const fn add_sub_low_bits(self, other: Self) -> (u32, u32) {
        let tz = {
            let a = self.trailing_known_zeros();
            let b = other.trailing_known_zeros();
            if a < b { a } else { b }
        };
        let mut zeros = Self::low_zeros_mask(tz);
        let mut ones = 0u32;
        if tz == 0 {
            let b0_z = (self.zeros & other.zeros & 1) | (self.ones & other.ones & 1);
            let b0_o = (self.zeros & other.ones & 1) | (self.ones & other.zeros & 1);
            zeros |= b0_z;
            ones |= b0_o;
        }
        (zeros, ones)
    }

    const fn add_bits(self, other: Self) -> Self {
        let (zeros, ones) = self.add_sub_low_bits(other);
        let lo = self.min_signed + other.min_signed;
        let hi = self.max_signed + other.max_signed;
        if lo >= Self::I32_MIN && hi <= Self::I32_MAX {
            Self::with_bounds(zeros, ones, lo, hi, ones != 0 || lo > 0 || hi < 0)
        } else {
            Self::from_bits(zeros, ones)
        }
    }

    const fn sub_bits(self, other: Self) -> Self {
        let (zeros, ones) = self.add_sub_low_bits(other);
        let lo = self.min_signed - other.max_signed;
        let hi = self.max_signed - other.min_signed;
        if lo >= Self::I32_MIN && hi <= Self::I32_MAX {
            Self::with_bounds(zeros, ones, lo, hi, ones != 0 || lo > 0 || hi < 0)
        } else {
            Self::from_bits(zeros, ones)
        }
    }

    const fn mul_bits(self, other: Self) -> Self {
        let tz = self
            .trailing_known_zeros()
            .saturating_add(other.trailing_known_zeros());
        let zeros = Self::low_zeros_mask(tz);
        let ones = if tz == 0 {
            self.ones & other.ones & 1
        } else {
            0
        };
        let p0 = self.min_signed * other.min_signed;
        let p1 = self.min_signed * other.max_signed;
        let p2 = self.max_signed * other.min_signed;
        let p3 = self.max_signed * other.max_signed;
        let mut lo = if p0 < p1 { p0 } else { p1 };
        if p2 < lo {
            lo = p2;
        }
        if p3 < lo {
            lo = p3;
        }
        let mut hi = if p0 > p1 { p0 } else { p1 };
        if p2 > hi {
            hi = p2;
        }
        if p3 > hi {
            hi = p3;
        }
        if lo >= Self::I32_MIN && hi <= Self::I32_MAX {
            Self::with_bounds(zeros, ones, lo, hi, ones != 0 || lo > 0 || hi < 0)
        } else {
            Self::from_bits(zeros, ones)
        }
    }

    const fn neg_bits(self) -> Self {
        let tz = self.trailing_known_zeros();
        let zeros = Self::low_zeros_mask(tz);
        let ones = if tz == 0 { self.ones & 1 } else { 0 };
        if self.min_signed > Self::I32_MIN {
            Self::with_bounds(
                zeros,
                ones,
                -self.max_signed,
                -self.min_signed,
                self.nonzero,
            )
        } else {
            Self::with_bounds(zeros, ones, Self::I32_MIN, Self::I32_MAX, self.nonzero)
        }
    }

    /// Sound 32-bit truncating signed integer division by constant `d`.
    const fn div_const(self, d: i32) -> Self {
        if d == 0 {
            return Self::unknown();
        }
        if d == 1 {
            return self;
        }
        if d == -1 {
            // `i32::MIN / -1` wraps to `i32::MIN` in Java/Dalvik!
            if self.min_signed <= Self::I32_MIN {
                return Self::unknown();
            }
            return Self::with_bounds(0, 0, -self.max_signed, -self.min_signed, self.nonzero);
        }
        let d64 = d as i64;
        let (q_min, q_max) = if d > 0 {
            (self.min_signed / d64, self.max_signed / d64)
        } else {
            (self.max_signed / d64, self.min_signed / d64)
        };
        Self::with_bounds(0, 0, q_min, q_max, false)
    }

    /// Sound 32-bit signed integer remainder by constant `d`.
    const fn rem_const(self, d: i32) -> Self {
        if d == 0 {
            return Self::unknown();
        }
        if d == 1 || d == -1 {
            return Self::exact(0);
        }
        if (d == 2 || d == -2) && self.bit0_zero() {
            return Self::exact(0);
        }
        let abs_d = (d as i64).abs();
        if self.min_signed >= 0 && self.max_signed < abs_d {
            return self;
        }
        if self.max_signed <= 0 && self.min_signed > -abs_d {
            return self;
        }
        let bound = abs_d - 1;
        let (r_min, r_max) = if self.min_signed >= 0 {
            let max = if self.max_signed < bound {
                self.max_signed
            } else {
                bound
            };
            (0, max)
        } else if self.max_signed <= 0 {
            let min = if self.min_signed > -bound {
                self.min_signed
            } else {
                -bound
            };
            (min, 0)
        } else {
            let min = if self.min_signed > -bound {
                self.min_signed
            } else {
                -bound
            };
            let max = if self.max_signed < bound {
                self.max_signed
            } else {
                bound
            };
            (min, max)
        };
        let mut zeros = 0u32;
        let mut ones = 0u32;
        if (d & 1) == 0 {
            if self.bit0_zero() {
                zeros |= 1;
            } else if self.bit0_one() {
                ones |= 1;
            }
        }
        Self::with_bounds(zeros, ones, r_min, r_max, false)
    }

    /// Sound 32-bit truncating signed integer division by a non-zero range `other`.
    const fn div_range(self, other: Self) -> Self {
        if let Some(d) = other.as_const() {
            return self.div_const(d);
        }
        if !(other.min_signed > 0 || other.max_signed < 0) {
            return Self::unknown();
        }
        // `i32::MIN / -1` wraps to `i32::MIN` in Java/Dalvik.
        if other.min_signed <= -1 && other.max_signed >= -1 && self.min_signed <= Self::I32_MIN {
            return Self::unknown();
        }
        let q0 = self.min_signed / other.min_signed;
        let q1 = self.min_signed / other.max_signed;
        let q2 = self.max_signed / other.min_signed;
        let q3 = self.max_signed / other.max_signed;
        let mut lo = if q0 < q1 { q0 } else { q1 };
        if q2 < lo {
            lo = q2;
        }
        if q3 < lo {
            lo = q3;
        }
        let mut hi = if q0 > q1 { q0 } else { q1 };
        if q2 > hi {
            hi = q2;
        }
        if q3 > hi {
            hi = q3;
        }
        Self::with_bounds(0, 0, lo, hi, false)
    }

    /// Sound 32-bit signed integer remainder by a non-zero range `other`.
    const fn rem_range(self, other: Self) -> Self {
        if let Some(d) = other.as_const() {
            return self.rem_const(d);
        }
        if !(other.min_signed > 0 || other.max_signed < 0) {
            return Self::unknown();
        }
        let (min_abs_d, max_abs_d) = if other.min_signed > 0 {
            (other.min_signed, other.max_signed)
        } else {
            (-other.max_signed, -other.min_signed)
        };
        if self.min_signed >= 0 && self.max_signed < min_abs_d {
            return self;
        }
        if self.max_signed <= 0 && self.min_signed > -min_abs_d {
            return self;
        }
        let bound = max_abs_d - 1;
        let (r_min, r_max) = if self.min_signed >= 0 {
            let max = if self.max_signed < bound {
                self.max_signed
            } else {
                bound
            };
            (0, max)
        } else if self.max_signed <= 0 {
            let min = if self.min_signed > -bound {
                self.min_signed
            } else {
                -bound
            };
            (min, 0)
        } else {
            let min = if self.min_signed > -bound {
                self.min_signed
            } else {
                -bound
            };
            let max = if self.max_signed < bound {
                self.max_signed
            } else {
                bound
            };
            (min, max)
        };
        Self::with_bounds(0, 0, r_min, r_max, false)
    }

    /// Evaluates one 32-bit integral binary operation over exact `i32` operands, returning
    /// `None` on division/remainder by zero.
    const fn eval_binary_i32(op: BinOp, a: i32, b: i32) -> Option<i32> {
        Some(match op {
            BinOp::Add => a.wrapping_add(b),
            BinOp::Sub => a.wrapping_sub(b),
            BinOp::Mul => a.wrapping_mul(b),
            BinOp::Div => {
                if b == 0 {
                    return None;
                }
                a.wrapping_div(b)
            }
            BinOp::Rem => {
                if b == 0 {
                    return None;
                }
                a.wrapping_rem(b)
            }
            BinOp::And => a & b,
            BinOp::Or => a | b,
            BinOp::Xor => a ^ b,
            BinOp::Shl => a.wrapping_shl((b & 31) as u32),
            BinOp::Shr => a.wrapping_shr((b & 31) as u32),
            BinOp::Ushr => ((a as u32).wrapping_shr((b & 31) as u32)) as i32,
        })
    }

    /// Evaluates a 32-bit integral unary operation over `KnownBits32`.
    pub(crate) fn eval_unary(self, op: UnOp) -> Self {
        let n = usize::from(self.small_len);
        if n > 0 && n <= self.small_values.len() {
            let mut buf = [0i32; 8];
            let mut len = 0usize;
            for idx in 0..n {
                let v = self.small_values.get(idx).copied().unwrap_or(0);
                let out = match op {
                    UnOp::NegInt => v.wrapping_neg(),
                    UnOp::NotInt => !v,
                    UnOp::IntToByte => v as i8 as i32,
                    UnOp::IntToChar => v as u16 as i32,
                    UnOp::IntToShort => v as i16 as i32,
                    _ => return Self::unknown(),
                };
                if !small_insert(&mut buf, &mut len, out) {
                    return Self::unknown();
                }
            }
            return Self::from_small_sorted(buf, len);
        }
        match op {
            UnOp::NotInt => self.not(),
            UnOp::NegInt => self.neg_bits(),
            UnOp::IntToChar => {
                Self::from_bits((self.zeros & 0xFFFF) | 0xFFFF_0000, self.ones & 0xFFFF)
            }
            UnOp::IntToByte => {
                let hi_z = if (self.zeros & 0x80) != 0 {
                    0xFFFF_FF00
                } else {
                    0
                };
                let hi_o = if (self.ones & 0x80) != 0 {
                    0xFFFF_FF00
                } else {
                    0
                };
                Self::from_bits((self.zeros & 0xFF) | hi_z, (self.ones & 0xFF) | hi_o)
            }
            UnOp::IntToShort => {
                let hi_z = if (self.zeros & 0x8000) != 0 {
                    0xFFFF_0000
                } else {
                    0
                };
                let hi_o = if (self.ones & 0x8000) != 0 {
                    0xFFFF_0000
                } else {
                    0
                };
                Self::from_bits((self.zeros & 0xFFFF) | hi_z, (self.ones & 0xFFFF) | hi_o)
            }
            _ => Self::unknown(),
        }
    }

    /// Evaluates a 32-bit integral binary operation over `KnownBits32`.
    pub(crate) fn eval_binary(self, op: BinOp, other: Self) -> Self {
        let na = usize::from(self.small_len);
        let nb = usize::from(other.small_len);
        if na > 0 && nb > 0 && na <= self.small_values.len() && nb <= other.small_values.len() {
            // Exact image evaluation over all `(a, b)` pairs (`<= 8 * 8 = 64` pairs).
            // Keeps the exact small set whenever the deduplicated image fits in `<= 8` values
            // (always true when `na * nb <= 8`), and otherwise computes exact tight bounds/bits!
            let mut buf = [0i32; 8];
            let mut len = 0usize;
            let mut overflow = false;
            let mut min = i32::MAX;
            let mut max = i32::MIN;
            let mut zeros = u32::MAX;
            let mut ones = u32::MAX;
            let mut nonzero = true;
            for ia in 0..na {
                let a = self.small_values.get(ia).copied().unwrap_or(0);
                for ib in 0..nb {
                    let b = other.small_values.get(ib).copied().unwrap_or(0);
                    let Some(v) = Self::eval_binary_i32(op, a, b) else {
                        return Self::unknown();
                    };
                    if v < min {
                        min = v;
                    }
                    if v > max {
                        max = v;
                    }
                    zeros &= !(v as u32);
                    ones &= v as u32;
                    if v == 0 {
                        nonzero = false;
                    }
                    if !overflow && !small_insert(&mut buf, &mut len, v) {
                        overflow = true;
                    }
                }
            }
            if !overflow && len > 0 {
                return Self::from_small_sorted(buf, len);
            }
            return Self::with_bounds(zeros, ones, min as i64, max as i64, nonzero);
        }
        match op {
            BinOp::And => self.and(other),
            BinOp::Or => self.or(other),
            BinOp::Xor => self.xor(other),
            BinOp::Shl => match other.as_const() {
                Some(amt) => self.shl(amt),
                None => Self::unknown(),
            },
            BinOp::Shr => match other.as_const() {
                Some(amt) => self.shr(amt),
                None => Self::unknown(),
            },
            BinOp::Ushr => match other.as_const() {
                Some(amt) => self.ushr(amt),
                None => Self::unknown(),
            },
            BinOp::Add => self.add_bits(other),
            BinOp::Sub => self.sub_bits(other),
            BinOp::Mul => {
                if matches!(self.as_const(), Some(0)) || matches!(other.as_const(), Some(0)) {
                    Self::exact(0)
                } else {
                    self.mul_bits(other)
                }
            }
            BinOp::Rem => self.rem_range(other),
            BinOp::Div => self.div_range(other),
        }
    }
}

/// Bit-level knowledge of a 64-bit two's-complement value.
///
/// Invariant: `(zeros & ones) == 0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct KnownBits64 {
    zeros: u64,
    ones: u64,
}

impl KnownBits64 {
    const fn unknown() -> Self {
        Self { zeros: 0, ones: 0 }
    }

    const fn exact(v: i64) -> Self {
        let u = v as u64;
        Self { zeros: !u, ones: u }
    }

    const fn as_const(self) -> Option<i64> {
        if (self.zeros | self.ones) == u64::MAX {
            Some(self.ones as i64)
        } else {
            None
        }
    }

    const fn meet(self, other: Self) -> Self {
        Self {
            zeros: self.zeros & other.zeros,
            ones: self.ones & other.ones,
        }
    }

    const fn bit0_zero(self) -> bool {
        (self.zeros & 1) != 0
    }

    const fn bit0_one(self) -> bool {
        (self.ones & 1) != 0
    }

    const fn min_signed(self) -> i64 {
        (self.ones | ((!self.zeros) & 0x8000_0000_0000_0000)) as i64
    }

    const fn max_signed(self) -> i64 {
        ((!self.zeros & 0x7FFF_FFFF_FFFF_FFFF) | (self.ones & 0x8000_0000_0000_0000)) as i64
    }

    const fn known_disjoint(self, other: Self) -> bool {
        (self.zeros & other.ones) != 0 || (self.ones & other.zeros) != 0
    }

    const fn and(self, other: Self) -> Self {
        Self {
            zeros: self.zeros | other.zeros,
            ones: self.ones & other.ones,
        }
    }

    const fn or(self, other: Self) -> Self {
        Self {
            zeros: self.zeros & other.zeros,
            ones: self.ones | other.ones,
        }
    }

    const fn xor(self, other: Self) -> Self {
        Self {
            zeros: (self.zeros & other.zeros) | (self.ones & other.ones),
            ones: (self.zeros & other.ones) | (self.ones & other.zeros),
        }
    }

    const fn not(self) -> Self {
        Self {
            zeros: self.ones,
            ones: self.zeros,
        }
    }

    const fn shl(self, amt: i32) -> Self {
        let s = (amt & 63) as u32;
        if s == 0 {
            return self;
        }
        let low_zeros = (1u64 << s) - 1;
        Self {
            zeros: (self.zeros << s) | low_zeros,
            ones: self.ones << s,
        }
    }

    const fn ushr(self, amt: i32) -> Self {
        let s = (amt & 63) as u32;
        if s == 0 {
            return self;
        }
        let high_zeros = !((1u64 << (64 - s)) - 1);
        Self {
            zeros: (self.zeros >> s) | high_zeros,
            ones: self.ones >> s,
        }
    }

    const fn shr(self, amt: i32) -> Self {
        let s = (amt & 63) as u32;
        if s == 0 {
            return self;
        }
        let high_mask = !((1u64 << (64 - s)) - 1);
        let sign_z = if (self.zeros & 0x8000_0000_0000_0000) != 0 {
            high_mask
        } else {
            0
        };
        let sign_o = if (self.ones & 0x8000_0000_0000_0000) != 0 {
            high_mask
        } else {
            0
        };
        Self {
            zeros: (self.zeros >> s) | sign_z,
            ones: (self.ones >> s) | sign_o,
        }
    }

    const fn trailing_known_zeros(self) -> u32 {
        (!self.zeros).trailing_zeros()
    }

    const fn low_zeros_mask(k: u32) -> u64 {
        if k >= 64 { u64::MAX } else { (1u64 << k) - 1 }
    }

    const fn add_sub_bits(self, other: Self) -> Self {
        let tz = {
            let a = self.trailing_known_zeros();
            let b = other.trailing_known_zeros();
            if a < b { a } else { b }
        };
        let mut zeros = Self::low_zeros_mask(tz);
        let mut ones = 0u64;
        if tz == 0 {
            let b0_z = (self.zeros & other.zeros & 1) | (self.ones & other.ones & 1);
            let b0_o = (self.zeros & other.ones & 1) | (self.ones & other.zeros & 1);
            zeros |= b0_z;
            ones |= b0_o;
        }
        Self { zeros, ones }
    }

    const fn mul_bits(self, other: Self) -> Self {
        let tz = self
            .trailing_known_zeros()
            .saturating_add(other.trailing_known_zeros());
        let zeros = Self::low_zeros_mask(tz);
        let ones = if tz == 0 {
            self.ones & other.ones & 1
        } else {
            0
        };
        Self { zeros, ones }
    }

    const fn neg_bits(self) -> Self {
        let tz = self.trailing_known_zeros();
        let zeros = Self::low_zeros_mask(tz);
        let ones = if tz == 0 { self.ones & 1 } else { 0 };
        Self { zeros, ones }
    }
}

/// A constant `java.lang.String` literal: either a DEX pool string (`const-string`) or a
/// synthetic IR text (`ConstValue::Text`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StrConst {
    /// A DEX pool string (`ConstValue::String`).
    Pool(StringId),
    /// A synthetic IR text (`ConstValue::Text`).
    Text(TextId),
}

impl StrConst {
    const fn eq_const(self, other: Self) -> bool {
        match (self, other) {
            (Self::Pool(a), Self::Pool(b)) => a.0 == b.0,
            (Self::Text(a), Self::Text(b)) => a.0 == b.0,
            _ => false,
        }
    }
}

/// Abstract value fact for an SSA `ValueId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fact {
    /// Not yet evaluated (lattice top for optimistic fixpoint).
    Top,
    /// A 32-bit value with known bits, signed interval bounds, and optional proven-nonzero flag.
    Bits32(KnownBits32),
    /// A 64-bit value with known bits.
    Bits64(KnownBits64),
    /// A constant non-null `java.lang.String` reference.
    StrConst(StrConst),
    /// A provably non-null reference (string/class literal, new-instance, new-array).
    NonNullRef,
    /// Completely unknown (lattice bottom).
    Bottom,
}

impl Fact {
    const fn i32_const(v: i32) -> Self {
        Self::Bits32(KnownBits32::exact(v))
    }

    const fn i32_bits(bits: KnownBits32) -> Self {
        if bits.is_unknown() {
            Self::Bottom
        } else {
            Self::Bits32(bits)
        }
    }

    const fn i64_const(v: i64) -> Self {
        Self::Bits64(KnownBits64::exact(v))
    }

    const fn as_i32(self) -> Option<i32> {
        match self {
            Self::Bits32(bits) => bits.as_const(),
            _ => None,
        }
    }

    const fn as_i64(self) -> Option<i64> {
        match self {
            Self::Bits64(bits) => bits.as_const(),
            _ => None,
        }
    }

    const fn bits32(self) -> KnownBits32 {
        match self {
            Self::Bits32(bits) => bits,
            _ => KnownBits32::unknown(),
        }
    }

    const fn bits64(self) -> KnownBits64 {
        match self {
            Self::Bits64(bits) => bits,
            _ => KnownBits64::unknown(),
        }
    }

    const fn as_str_const(self) -> Option<StrConst> {
        match self {
            Self::StrConst(sc) => Some(sc),
            _ => None,
        }
    }

    const fn is_known_odd(self) -> bool {
        match self {
            Self::Bits32(bits) => bits.bit0_one(),
            Self::Bits64(bits) => bits.bit0_one(),
            _ => false,
        }
    }

    const fn is_known_even(self) -> bool {
        match self {
            Self::Bits32(bits) => bits.bit0_zero(),
            Self::Bits64(bits) => bits.bit0_zero(),
            _ => false,
        }
    }

    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Top, x) | (x, Self::Top) => x,
            (Self::Bits32(a), Self::Bits32(b)) => {
                let bits = a.meet(b);
                if bits.is_unknown() {
                    Self::Bottom
                } else {
                    Self::Bits32(bits)
                }
            }
            (Self::Bits64(a), Self::Bits64(b)) => {
                let bits = a.meet(b);
                if bits.zeros == 0 && bits.ones == 0 {
                    Self::Bottom
                } else {
                    Self::Bits64(bits)
                }
            }
            (Self::StrConst(a), Self::StrConst(b)) => {
                if a.eq_const(b) {
                    Self::StrConst(a)
                } else {
                    Self::NonNullRef
                }
            }
            (Self::StrConst(_) | Self::NonNullRef, Self::NonNullRef)
            | (Self::NonNullRef, Self::StrConst(_)) => Self::NonNullRef,
            _ => Self::Bottom,
        }
    }
}

/// Decision for a folded terminator.
#[derive(Clone, Debug)]
struct FoldedBranch {
    /// Target block always taken.
    target: BlockId,
    /// Original edge kind in `ir` leading to `target`.
    orig_edge: EdgeKind,
    /// Value to record in `FoldRecord`.
    decided: WireValue,
}

/// Output of running opaque predicate folding.
pub(crate) struct OpaqueRun {
    /// New IR if at least one branch was folded and verified.
    pub ir: Option<MethodIr>,
    /// Number of opaque/constant branches folded.
    pub branches_folded: u32,
    /// Number of unreachable blocks pruned.
    pub blocks_pruned: u32,
    /// Fold records for folded branches.
    pub folds: Vec<FoldRecord>,
    /// Whether fuel ran out.
    pub fuel_exhausted: bool,
}

/// Computes exact `i32` constants for SSA values of `ir`, shared with `scan::merge`.
pub(crate) fn compute_i32_constants(
    ir: &MethodIr,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    site: MethodId,
    fuel: &mut Fuel,
) -> Result<Vec<Option<i32>>, ()> {
    let symbols = program.map(Program::symbols);
    let facts = analyze_facts(ir, symbols, eval_facts, program, site, fuel)?;
    Ok(facts.into_iter().map(Fact::as_i32).collect())
}

/// Constant `i32` and `StrConst` facts per SSA `ValueId`, shared with `unflatten`.
pub(crate) struct UnflattenFacts {
    pub i32s: Vec<Option<i32>>,
    pub strs: Vec<Option<StrConst>>,
}

/// Computes exact `i32` and `StrConst` constants for SSA values of `ir`, shared with `unflatten`.
pub(crate) fn compute_facts_for_unflatten(
    ir: &MethodIr,
    symbols: Option<&Symbols>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    site: MethodId,
    fuel: &mut Fuel,
) -> Result<UnflattenFacts, ()> {
    let eff_symbols = symbols.or_else(|| program.map(Program::symbols));
    let facts = analyze_facts(ir, eff_symbols, eval_facts, program, site, fuel)?;
    let mut i32s = Vec::with_capacity(facts.len());
    let mut strs = Vec::with_capacity(facts.len());
    for f in facts {
        i32s.push(f.as_i32());
        strs.push(f.as_str_const());
    }
    Ok(UnflattenFacts { i32s, strs })
}

/// Folds opaque predicates and constant branches on `ir` to a bounded fixpoint.
#[allow(
    clippy::too_many_arguments,
    reason = "optional whole-program facts/program context plus verifier symbols"
)]
pub(crate) fn fold_opaque(
    ir: &MethodIr,
    symbols: Option<&Symbols>,
    throwable: Option<TypeId>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    site: MethodId,
    fuel: &mut Fuel,
) -> OpaqueRun {
    let mut current: Option<MethodIr> = None;
    let mut total_branches: u32 = 0;
    let mut total_pruned: u32 = 0;
    let mut all_folds: Vec<FoldRecord> = Vec::new();
    let mut fuel_exhausted = false;
    let eff_symbols = symbols.or_else(|| program.map(Program::symbols));

    for _round in 0..MAX_ROUNDS {
        let src = current.as_ref().unwrap_or(ir);
        let Ok((facts, order)) =
            analyze_facts_with_order(src, eff_symbols, eval_facts, program, site, fuel)
        else {
            fuel_exhausted = true;
            break;
        };
        let Ok(taken) = find_folded_branches(src, &order, &facts, fuel) else {
            fuel_exhausted = true;
            break;
        };
        if taken.is_empty() {
            break;
        }
        let old_blocks = src.blocks.len();
        let (rebuilt, reachable) = match rebuild_after_opaque(src, &taken, throwable, fuel) {
            Ok(Some(res)) => res,
            Ok(None) | Err(false) => break,
            Err(true) => {
                fuel_exhausted = true;
                break;
            }
        };
        if !verify_candidate(&rebuilt, symbols) {
            // Fail closed: keep last verified IR.
            break;
        }
        // Record folds only for blocks reachable in `src` (and surviving into `rebuilt`),
        // in deterministic `BlockId` order.
        let mut round_folded: u32 = 0;
        for (&b, fb) in &taken {
            if !reachable.get(b.index()).copied().unwrap_or(false) {
                continue;
            }
            if let Some(blk) = src.block(b) {
                all_folds.push(FoldRecord {
                    at: blk.term_at.unwrap_or(blk.start),
                    kind: FoldKind::Branch,
                    value: Some(fb.decided.clone()),
                    root: FoldRoot::Other,
                    assumption: None,
                });
                round_folded = round_folded.saturating_add(1);
            }
        }
        total_branches = total_branches.saturating_add(round_folded);
        let pruned = old_blocks.saturating_sub(rebuilt.blocks.len()) as u32;
        total_pruned = total_pruned.saturating_add(pruned);
        current = Some(rebuilt);
    }

    OpaqueRun {
        ir: current,
        branches_folded: total_branches,
        blocks_pruned: total_pruned,
        folds: all_folds,
        fuel_exhausted,
    }
}

/// Computes reverse postorder of reachable blocks from `ir.entry`.
fn rpo_blocks(ir: &MethodIr, fuel: &mut Fuel) -> Result<Vec<BlockId>, ()> {
    let n = ir.blocks.len();
    fuel.consume(n as u64 + 1).map_err(|_| ())?;
    let mut seen = vec![false; n];
    let mut post = Vec::with_capacity(n);
    if let Some(slot) = seen.get_mut(ir.entry.index()) {
        *slot = true;
    } else {
        return Ok(Vec::new());
    }
    let mut stack: Vec<(BlockId, usize)> = vec![(ir.entry, 0)];
    while let Some(&mut (b, ref mut next)) = stack.last_mut() {
        let succ = ir.block(b).and_then(|blk| blk.succs.get(*next)).copied();
        if let Some(s) = succ {
            *next += 1;
            fuel.consume(1).map_err(|_| ())?;
            if let Some(flag) = seen.get_mut(s.block.index()) {
                if !*flag {
                    *flag = true;
                    stack.push((s.block, 0));
                }
            }
        } else {
            post.push(b);
            stack.pop();
        }
    }
    post.reverse();
    Ok(post)
}

/// Computes sound abstract facts for every `ValueId` in `ir`.
fn analyze_facts(
    ir: &MethodIr,
    symbols: Option<&Symbols>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    site: MethodId,
    fuel: &mut Fuel,
) -> Result<Vec<Fact>, ()> {
    let (facts, _) = analyze_facts_with_order(ir, symbols, eval_facts, program, site, fuel)?;
    Ok(facts)
}

/// Computes sound abstract facts for every `ValueId` in `ir`, returning both the facts and
/// the reachable RPO block order in `ir`.
///
/// Runs an optimistic fixpoint over RPO up to [`MAX_FIXPOINT_ROUNDS`]; if it does not
/// converge within the cap, falls back to a single pessimistic RPO pass (where unvisited
/// backedges are `Bottom`), guaranteeing 100% soundness even under tight iteration caps.
fn analyze_facts_with_order(
    ir: &MethodIr,
    symbols: Option<&Symbols>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    site: MethodId,
    fuel: &mut Fuel,
) -> Result<(Vec<Fact>, Vec<BlockId>), ()> {
    let order = rpo_blocks(ir, fuel)?;
    let n_vals = ir.values.len();
    let mut facts = vec![Fact::Top; n_vals];
    for &p in &ir.params {
        if let Some(slot) = facts.get_mut(p.index()) {
            *slot = Fact::Bottom;
        }
    }

    let mut converged = false;
    for _round in 0..MAX_FIXPOINT_ROUNDS {
        let mut changed = false;
        for &b in &order {
            fuel.consume(1).map_err(|_| ())?;
            let Some(blk) = ir.block(b) else {
                continue;
            };
            for &i in &blk.insts {
                fuel.consume(1).map_err(|_| ())?;
                let Some(inst) = ir.inst(i) else {
                    continue;
                };
                let Some(dst) = inst.op.dst() else {
                    continue;
                };
                let new_fact = eval_op(
                    ir, &inst.op, dst, &facts, symbols, eval_facts, program, site, false,
                );
                if let Some(slot) = facts.get_mut(dst.index()) {
                    if *slot != new_fact {
                        *slot = new_fact;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            converged = true;
            break;
        }
    }

    if converged {
        // Any remaining `Top` belongs to an unreachable or self-only phi; clamp to `Bottom`.
        for f in &mut facts {
            if *f == Fact::Top {
                *f = Fact::Bottom;
            }
        }
        return Ok((facts, order));
    }

    // Pessimistic fallback: 100% sound in one pass over RPO.
    let mut pess = vec![Fact::Bottom; n_vals];
    for &b in &order {
        fuel.consume(1).map_err(|_| ())?;
        let Some(blk) = ir.block(b) else {
            continue;
        };
        for &i in &blk.insts {
            fuel.consume(1).map_err(|_| ())?;
            let Some(inst) = ir.inst(i) else {
                continue;
            };
            let Some(dst) = inst.op.dst() else {
                continue;
            };
            let new_fact = eval_op(
                ir, &inst.op, dst, &pess, symbols, eval_facts, program, site, true,
            );
            if let Some(slot) = pess.get_mut(dst.index()) {
                *slot = new_fact;
            }
        }
    }
    Ok((pess, order))
}

/// Computes `java.lang.String.hashCode()` for a constant string `sc`, or `None` if its code
/// units cannot be decoded.
pub(crate) fn str_const_hash(
    ir: &MethodIr,
    sc: StrConst,
    symbols: Option<&Symbols>,
) -> Option<i32> {
    match sc {
        StrConst::Text(tid) => Some(dexrs_vm::jdk::java_hash(ir.text(tid)?)),
        StrConst::Pool(sid) => {
            let raw = symbols?.get_string_mutf8(sid)?;
            let units = crate::scan::mutf8_units(raw)?;
            Some(dexrs_vm::jdk::java_hash(&units))
        }
    }
}

/// Returns `true` if `mid` names `Ljava/lang/String;->hashCode()I` or
/// `Ljava/lang/Object;->hashCode()I`.
pub(crate) fn is_string_or_object_hashcode(symbols: Option<&Symbols>, mid: MethodId) -> bool {
    let Some(s) = symbols else {
        return false;
    };
    let Some(ms) = s.get_method(mid) else {
        return false;
    };
    if !matches!(
        s.type_desc(ms.class),
        "Ljava/lang/String;" | "Ljava/lang/Object;"
    ) || s.get_string(ms.name) != Some("hashCode")
    {
        return false;
    }
    let Some(proto) = s.get_proto(ms.proto) else {
        return false;
    };
    proto.params.is_empty() && s.type_desc(proto.ret) == "I"
}

/// Evaluates the abstract fact of one instruction `op` defining `dst`.
#[allow(
    clippy::too_many_arguments,
    reason = "instruction evaluation with optional whole-program facts"
)]
fn eval_op(
    ir: &MethodIr,
    op: &Op,
    dst: ValueId,
    facts: &[Fact],
    symbols: Option<&Symbols>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    site: MethodId,
    pessimistic: bool,
) -> Fact {
    let get = |v: ValueId| facts.get(v.index()).copied().unwrap_or(Fact::Bottom);
    match *op {
        Op::Const { value, .. } => match value {
            ConstValue::I32(k) => Fact::i32_const(k),
            ConstValue::I64(k) => Fact::i64_const(k),
            ConstValue::String(sid) => Fact::StrConst(StrConst::Pool(sid)),
            ConstValue::Text(tid) => Fact::StrConst(StrConst::Text(tid)),
            ConstValue::Class(_) | ConstValue::MethodHandle(_) | ConstValue::MethodType(_) => {
                Fact::NonNullRef
            }
        },
        Op::CheckCast { obj, .. } => match get(obj) {
            Fact::StrConst(sc) => Fact::StrConst(sc),
            Fact::NonNullRef => Fact::NonNullRef,
            _ => Fact::Bottom,
        },
        Op::StaticGet {
            field: FieldTarget::Field(fid),
            ..
        } => {
            let Some(ef) = eval_facts else {
                return Fact::Bottom;
            };
            let resolved_fid = if let Some(p) = program {
                p.resolve_field_def(fid)
                    .and_then(|(cid, idx)| p.get_class_by_id(cid)?.fields.get(idx))
                    .map_or(fid, |fd| fd.id)
            } else {
                fid
            };
            if let Some(val) = ef.static_value(resolved_fid, site) {
                return match val {
                    WireValue::Int(k) => Fact::i32_const(*k),
                    WireValue::Boolean(b) => Fact::i32_const(i32::from(*b)),
                    WireValue::Byte(b) => Fact::i32_const(i32::from(*b)),
                    WireValue::Char(c) => Fact::i32_const(i32::from(*c)),
                    WireValue::Short(s) => Fact::i32_const(i32::from(*s)),
                    WireValue::Long(l) => Fact::i64_const(*l),
                    WireValue::String(_) | WireValue::Class(_) | WireValue::Array(_) => {
                        Fact::NonNullRef
                    }
                    _ => Fact::Bottom,
                };
            }
            if let Some(r) = ef.static_int_range(resolved_fid, site) {
                return Fact::i32_bits(KnownBits32::from_range(r));
            }
            if let Some(dexrs_vm::StaticKind::Parity(odd)) = ef.static_kind(resolved_fid) {
                let is_long = symbols.is_some_and(|s| {
                    s.get_field(resolved_fid)
                        .is_some_and(|fs| s.type_desc(fs.ty) == "J")
                });
                return if is_long {
                    if odd {
                        Fact::Bits64(KnownBits64 { zeros: 0, ones: 1 })
                    } else {
                        Fact::Bits64(KnownBits64 { zeros: 1, ones: 0 })
                    }
                } else if odd {
                    Fact::i32_bits(KnownBits32::from_bits(0, 1))
                } else {
                    Fact::i32_bits(KnownBits32::from_bits(1, 0))
                };
            }
            Fact::Bottom
        }
        Op::Invoke {
            dst: Some(_),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(mid),
            args,
        } => {
            let Some(ef) = eval_facts else {
                return Fact::Bottom;
            };
            let op_args = ir.operands_of(args);
            let resolved_mid = if let Some(p) = program {
                match p.resolve_method(mid, InvokeKind::Static) {
                    Resolution::Defined { class, def }
                    | Resolution::DefinedInSuper {
                        found: class, def, ..
                    } => p
                        .get_class_by_id(class)
                        .and_then(|cd| cd.methods.get(def))
                        .map_or(mid, |md| md.id),
                    _ => mid,
                }
            } else {
                mid
            };
            if op_args.is_empty() {
                if let Some(r) = ef.int_helper_range(resolved_mid, site) {
                    return Fact::i32_bits(KnownBits32::from_range(r));
                }
            } else if let &[arg0] = op_args {
                if ef.is_hashcode_proxy(resolved_mid) {
                    if let Some(sc) = get(arg0).as_str_const() {
                        if let Some(h) = str_const_hash(ir, sc, symbols) {
                            return Fact::i32_const(h);
                        }
                    }
                }
            }
            Fact::Bottom
        }
        Op::Invoke {
            dst: Some(_),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(mid),
            args,
        } => {
            if let &[arg0] = ir.operands_of(args) {
                if let Some(sc) = get(arg0).as_str_const() {
                    if is_string_or_object_hashcode(symbols, mid) {
                        if let Some(h) = str_const_hash(ir, sc, symbols) {
                            return Fact::i32_const(h);
                        }
                    }
                }
            }
            Fact::Bottom
        }
        Op::NewInstance { .. } | Op::NewArray { .. } | Op::FilledNewArray { .. } => {
            Fact::NonNullRef
        }
        Op::ArrayLength { .. } => {
            // If execution reaches past `array-length`, the length is always `>= 0`.
            Fact::i32_bits(KnownBits32::from_bits(0x8000_0000, 0))
        }
        Op::InstanceOf { .. } => {
            // Always 0 or 1.
            Fact::i32_bits(KnownBits32::from_bits(!1u32, 0))
        }
        Op::Phi { args, .. } => {
            let list = ir.operands_of(args);
            if list.is_empty() {
                return Fact::Bottom;
            }
            let mut acc = Fact::Top;
            let mut saw_non_self = false;
            for &a in list {
                if a == dst {
                    continue;
                }
                saw_non_self = true;
                let fa = get(a);
                if pessimistic && fa == Fact::Bottom {
                    return Fact::Bottom;
                }
                acc = acc.meet(fa);
                if acc == Fact::Bottom {
                    return Fact::Bottom;
                }
            }
            if saw_non_self { acc } else { Fact::Bottom }
        }
        Op::Unary { op, src, .. } => eval_unary(op, get(src)),
        Op::Binary {
            op, kind, lhs, rhs, ..
        } => eval_binary(ir, op, kind, lhs, rhs, facts),
        Op::Compare { op, lhs, rhs, .. } => eval_compare(op, lhs, rhs, facts),
        _ => Fact::Bottom,
    }
}

/// Evaluates `Op::Unary` over abstract facts, delegating exact constants to `dexrs_vm::arith`.
fn eval_unary(op: UnOp, src: Fact) -> Fact {
    // Exact constant evaluation via `dexrs_vm::arith`.
    let exact_ev = match op.operand() {
        Prim::Int | Prim::Float => src.as_i32().map(EvalValue::I32),
        Prim::Long | Prim::Double => src.as_i64().map(EvalValue::I64),
        _ => None,
    };
    if let Some(ev) = exact_ev {
        if let Ok(res) = arith::unary(op, &ev) {
            return match res {
                EvalValue::I32(v) => Fact::i32_const(v),
                EvalValue::I64(v) => Fact::i64_const(v),
                _ => Fact::Bottom,
            };
        }
    }
    // Bit-level / small-set transfer for non-constant integral unaries.
    match op {
        UnOp::NotInt | UnOp::NegInt | UnOp::IntToChar | UnOp::IntToByte | UnOp::IntToShort => {
            Fact::i32_bits(src.bits32().eval_unary(op))
        }
        UnOp::NotLong => Fact::Bits64(src.bits64().not()),
        UnOp::NegLong => Fact::Bits64(src.bits64().neg_bits()),
        UnOp::IntToLong => {
            let b = src.bits32();
            let hi_z = if (b.zeros & 0x8000_0000) != 0 {
                0xFFFF_FFFF_0000_0000u64
            } else {
                0
            };
            let hi_o = if (b.ones & 0x8000_0000) != 0 {
                0xFFFF_FFFF_0000_0000u64
            } else {
                0
            };
            Fact::Bits64(KnownBits64 {
                zeros: u64::from(b.zeros) | hi_z,
                ones: u64::from(b.ones) | hi_o,
            })
        }
        UnOp::LongToInt => {
            let b = src.bits64();
            Fact::i32_bits(KnownBits32::from_bits(b.zeros as u32, b.ones as u32))
        }
        _ => Fact::Bottom,
    }
}

/// Evaluates `Op::Binary` over abstract facts and sound algebraic identities.
fn eval_binary(
    ir: &MethodIr,
    op: BinOp,
    kind: NumKind,
    lhs: ValueId,
    rhs: ValueId,
    facts: &[Fact],
) -> Fact {
    let lf = facts.get(lhs.index()).copied().unwrap_or(Fact::Bottom);
    let rf = facts.get(rhs.index()).copied().unwrap_or(Fact::Bottom);

    // 1. Exact constant folding via `dexrs_vm::arith`.
    let exact_pair = match kind {
        NumKind::Int | NumKind::Float => lf
            .as_i32()
            .zip(rf.as_i32())
            .map(|(a, b)| (EvalValue::I32(a), EvalValue::I32(b))),
        NumKind::Long if op.is_shift() => lf
            .as_i64()
            .zip(rf.as_i32())
            .map(|(a, b)| (EvalValue::I64(a), EvalValue::I32(b))),
        NumKind::Long | NumKind::Double => lf
            .as_i64()
            .zip(rf.as_i64())
            .map(|(a, b)| (EvalValue::I64(a), EvalValue::I64(b))),
    };
    if let Some((a, b)) = exact_pair {
        if let Ok(res) = arith::binary(op, kind, &a, &b) {
            return match res {
                EvalValue::I32(v) => Fact::i32_const(v),
                EvalValue::I64(v) => Fact::i64_const(v),
                _ => Fact::Bottom,
            };
        }
        return Fact::Bottom;
    }

    // Floating-point ops with non-constant operands never fold (NaN / Inf / rounding).
    if !matches!(kind, NumKind::Int | NumKind::Long) {
        return Fact::Bottom;
    }

    // 2. Self-identities and complement identities (100% sound in 32/64-bit two's complement).
    if lhs == rhs {
        match op {
            BinOp::Xor | BinOp::Sub => {
                return match kind {
                    NumKind::Int => Fact::i32_const(0),
                    NumKind::Long => Fact::i64_const(0),
                    _ => Fact::Bottom,
                };
            }
            BinOp::And | BinOp::Or => return lf,
            BinOp::Add => {
                // `x + x` is always even (bit 0 = 0), and exact on small sets (`x << 1`).
                return match kind {
                    NumKind::Int => {
                        let a = lf.bits32();
                        if a.small_len > 0 {
                            Fact::i32_bits(a.eval_binary(BinOp::Shl, KnownBits32::exact(1)))
                        } else {
                            let sh = a.shl(1);
                            Fact::i32_bits(KnownBits32::from_bits(sh.zeros | 1, sh.ones))
                        }
                    }
                    NumKind::Long => Fact::Bits64(KnownBits64 {
                        zeros: lf.bits64().shl(1).zeros | 1,
                        ones: lf.bits64().shl(1).ones,
                    }),
                    _ => Fact::Bottom,
                };
            }
            _ => {}
        }
    }

    if is_bitwise_complement(ir, facts, lhs, rhs) || is_bitwise_complement(ir, facts, rhs, lhs) {
        match op {
            BinOp::And => {
                return match kind {
                    NumKind::Int => Fact::i32_const(0),
                    NumKind::Long => Fact::i64_const(0),
                    _ => Fact::Bottom,
                };
            }
            BinOp::Or | BinOp::Xor => {
                return match kind {
                    NumKind::Int => Fact::i32_const(-1),
                    NumKind::Long => Fact::i64_const(-1),
                    _ => Fact::Bottom,
                };
            }
            _ => {}
        }
    }

    // 3. Bit-level transfer + parity identities.
    match kind {
        NumKind::Int => {
            let a = lf.bits32();
            let b = rf.bits32();
            let mut bits = a.eval_binary(op, b);
            // Consecutive-product / parity identities:
            // - `x * (x ± 1)` has opposite parity -> bit 0 is provably 0.
            // - `(x * x) ± x` has same parity -> bit 0 is provably 0.
            // Skip when `bits.small_len > 0`, which already carries exact bits and values.
            if bits.small_len == 0 {
                if op == BinOp::Mul && have_opposite_parity(ir, facts, lhs, rhs) {
                    bits = KnownBits32::with_bounds(
                        bits.zeros | 1,
                        bits.ones & !1,
                        bits.min_signed,
                        bits.max_signed,
                        bits.nonzero,
                    );
                } else if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Xor) {
                    if have_same_parity(ir, facts, lhs, rhs) {
                        bits = KnownBits32::with_bounds(
                            bits.zeros | 1,
                            bits.ones & !1,
                            bits.min_signed,
                            bits.max_signed,
                            bits.nonzero,
                        );
                    } else if have_opposite_parity(ir, facts, lhs, rhs) {
                        bits = KnownBits32::with_bounds(
                            bits.zeros & !1,
                            bits.ones | 1,
                            bits.min_signed,
                            bits.max_signed,
                            bits.nonzero,
                        );
                    } else if op == BinOp::Add {
                        if let Some((x, y)) = mba_add_operands(ir, kind, lhs, rhs) {
                            if have_same_parity(ir, facts, x, y) {
                                bits = KnownBits32::with_bounds(
                                    bits.zeros | 1,
                                    bits.ones & !1,
                                    bits.min_signed,
                                    bits.max_signed,
                                    bits.nonzero,
                                );
                            } else if have_opposite_parity(ir, facts, x, y) {
                                bits = KnownBits32::with_bounds(
                                    bits.zeros & !1,
                                    bits.ones | 1,
                                    bits.min_signed,
                                    bits.max_signed,
                                    bits.nonzero,
                                );
                            }
                        }
                    }
                }
            }
            Fact::i32_bits(bits)
        }
        NumKind::Long => {
            let a = lf.bits64();
            let b = rf.bits64();
            let mut bits = match op {
                BinOp::And => a.and(b),
                BinOp::Or => a.or(b),
                BinOp::Xor => a.xor(b),
                BinOp::Shl => rf.as_i32().map_or(KnownBits64::unknown(), |amt| a.shl(amt)),
                BinOp::Shr => rf.as_i32().map_or(KnownBits64::unknown(), |amt| a.shr(amt)),
                BinOp::Ushr => rf
                    .as_i32()
                    .map_or(KnownBits64::unknown(), |amt| a.ushr(amt)),
                BinOp::Add | BinOp::Sub => a.add_sub_bits(b),
                BinOp::Mul => {
                    if lf.as_i64() == Some(0) || rf.as_i64() == Some(0) {
                        return Fact::i64_const(0);
                    }
                    a.mul_bits(b)
                }
                BinOp::Rem => {
                    if let Some(d) = rf.as_i64() {
                        if d == 1 || d == -1 {
                            return Fact::i64_const(0);
                        }
                        if (d == 2 || d == -2) && a.bit0_zero() {
                            return Fact::i64_const(0);
                        }
                        if d != 0 && (d & 1) == 0 {
                            if a.bit0_zero() {
                                return Fact::Bits64(KnownBits64 { zeros: 1, ones: 0 });
                            }
                            if a.bit0_one() {
                                return Fact::Bits64(KnownBits64 { zeros: 0, ones: 1 });
                            }
                        }
                    }
                    KnownBits64::unknown()
                }
                BinOp::Div => KnownBits64::unknown(),
            };
            if op == BinOp::Mul && have_opposite_parity(ir, facts, lhs, rhs) {
                bits.zeros |= 1;
                bits.ones &= !1;
            } else if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Xor) {
                if have_same_parity(ir, facts, lhs, rhs) {
                    bits.zeros |= 1;
                    bits.ones &= !1;
                } else if have_opposite_parity(ir, facts, lhs, rhs) {
                    bits.ones |= 1;
                    bits.zeros &= !1;
                } else if op == BinOp::Add {
                    if let Some((x, y)) = mba_add_operands(ir, kind, lhs, rhs) {
                        if have_same_parity(ir, facts, x, y) {
                            bits.zeros |= 1;
                            bits.ones &= !1;
                        } else if have_opposite_parity(ir, facts, x, y) {
                            bits.ones |= 1;
                            bits.zeros &= !1;
                        }
                    }
                }
            }
            if bits.zeros == 0 && bits.ones == 0 {
                Fact::Bottom
            } else {
                Fact::Bits64(bits)
            }
        }
        NumKind::Float | NumKind::Double => Fact::Bottom,
    }
}

/// Evaluates `Op::Compare`: exact constants via `arith::compare`, plus sound `CmpLong` proofs.
/// Never folds non-constant float/double comparisons (NaN!).
fn eval_compare(op: CmpOp, lhs: ValueId, rhs: ValueId, facts: &[Fact]) -> Fact {
    let lf = facts.get(lhs.index()).copied().unwrap_or(Fact::Bottom);
    let rf = facts.get(rhs.index()).copied().unwrap_or(Fact::Bottom);
    match op {
        CmpOp::CmpLong => {
            if lhs == rhs {
                return Fact::i32_const(0);
            }
            let a = lf.bits64();
            let b = rf.bits64();
            if let (Some(av), Some(bv)) = (a.as_const(), b.as_const()) {
                if let Ok(c) = arith::compare(op, &EvalValue::I64(av), &EvalValue::I64(bv)) {
                    return Fact::i32_const(c);
                }
            }
            if a.max_signed() < b.min_signed() {
                return Fact::i32_const(-1);
            }
            if a.min_signed() > b.max_signed() {
                return Fact::i32_const(1);
            }
            if a.known_disjoint(b) {
                // Result is provably -1 or 1 (never 0).
                return Fact::i32_bits(KnownBits32::with_bounds(0, 0, -1, 1, true));
            }
            Fact::Bottom
        }
        CmpOp::CmplFloat | CmpOp::CmpgFloat => {
            if let (Some(av), Some(bv)) = (lf.as_i32(), rf.as_i32()) {
                if let Ok(c) = arith::compare(op, &EvalValue::I32(av), &EvalValue::I32(bv)) {
                    return Fact::i32_const(c);
                }
            }
            Fact::Bottom
        }
        CmpOp::CmplDouble | CmpOp::CmpgDouble => {
            if let (Some(av), Some(bv)) = (lf.as_i64(), rf.as_i64()) {
                if let Ok(c) = arith::compare(op, &EvalValue::I64(av), &EvalValue::I64(bv)) {
                    return Fact::i32_const(c);
                }
            }
            Fact::Bottom
        }
    }
}

/// Returns the defining [`Op`] of `v` if `v` is defined by a non-param instruction.
fn def_op(ir: &MethodIr, v: ValueId) -> Option<Op> {
    let Def::Inst(i) = ir.value(v)?.def else {
        return None;
    };
    Some(ir.inst(i)?.op)
}

/// Unwraps single-level parity-preserving integer conversions and negations, plus `x * x`
/// (`bit0(x * x) == bit0(x)` in 2's complement).
fn parity_root(ir: &MethodIr, mut v: ValueId) -> ValueId {
    for _ in 0..4 {
        match def_op(ir, v) {
            Some(Op::Unary {
                op:
                    UnOp::NegInt
                    | UnOp::NegLong
                    | UnOp::IntToLong
                    | UnOp::LongToInt
                    | UnOp::IntToByte
                    | UnOp::IntToChar
                    | UnOp::IntToShort,
                src,
                ..
            }) => v = src,
            Some(Op::Binary {
                op: BinOp::Mul,
                kind: NumKind::Int | NumKind::Long,
                lhs,
                rhs,
                ..
            }) if lhs == rhs => v = lhs,
            _ => break,
        }
    }
    v
}

/// Whether `b` is provably bitwise NOT of `a` (`~a` or `a ^ -1`).
fn is_bitwise_complement(ir: &MethodIr, facts: &[Fact], a: ValueId, b: ValueId) -> bool {
    match def_op(ir, b) {
        Some(Op::Unary {
            op: UnOp::NotInt | UnOp::NotLong,
            src,
            ..
        }) => src == a,
        Some(Op::Binary {
            op: BinOp::Xor,
            kind: NumKind::Int,
            lhs,
            rhs,
            ..
        }) => {
            (lhs == a && facts.get(rhs.index()).and_then(|f| f.as_i32()) == Some(-1))
                || (rhs == a && facts.get(lhs.index()).and_then(|f| f.as_i32()) == Some(-1))
        }
        Some(Op::Binary {
            op: BinOp::Xor,
            kind: NumKind::Long,
            lhs,
            rhs,
            ..
        }) => {
            (lhs == a && facts.get(rhs.index()).and_then(|f| f.as_i64()) == Some(-1))
                || (rhs == a && facts.get(lhs.index()).and_then(|f| f.as_i64()) == Some(-1))
        }
        _ => false,
    }
}

/// Recognizes the two's-complement MBA addition identity `(x & y) + (x | y) == x + y`
/// (in either operand order) and returns `(x, y)`.
fn mba_add_operands(
    ir: &MethodIr,
    kind: NumKind,
    lhs: ValueId,
    rhs: ValueId,
) -> Option<(ValueId, ValueId)> {
    let (
        Some(Op::Binary {
            op: op_l,
            kind: kl,
            lhs: lx,
            rhs: ly,
            ..
        }),
        Some(Op::Binary {
            op: op_r,
            kind: kr,
            lhs: rx,
            rhs: ry,
            ..
        }),
    ) = (def_op(ir, lhs), def_op(ir, rhs))
    else {
        return None;
    };
    if kl != kind || kr != kind {
        return None;
    }
    if !matches!(
        (op_l, op_r),
        (BinOp::And, BinOp::Or) | (BinOp::Or, BinOp::And)
    ) {
        return None;
    }
    if (lx == rx && ly == ry) || (lx == ry && ly == rx) {
        Some((lx, ly))
    } else {
        None
    }
}

/// Whether `a` and `b` provably have the same parity bit (`bit0(a) == bit0(b)`).
fn have_same_parity(ir: &MethodIr, facts: &[Fact], a: ValueId, b: ValueId) -> bool {
    let ra = parity_root(ir, a);
    let rb = parity_root(ir, b);
    if ra == rb {
        return true;
    }
    same_parity_one_way(ir, facts, ra, rb) || same_parity_one_way(ir, facts, rb, ra)
}

fn same_parity_one_way(ir: &MethodIr, facts: &[Fact], a: ValueId, b: ValueId) -> bool {
    let Some(Op::Binary {
        op: BinOp::Add | BinOp::Sub | BinOp::Xor,
        kind: NumKind::Int | NumKind::Long,
        lhs,
        rhs,
        ..
    }) = def_op(ir, b)
    else {
        return false;
    };
    let even = |v: ValueId| facts.get(v.index()).is_some_and(|f| f.is_known_even());
    (parity_root(ir, lhs) == a && even(rhs)) || (parity_root(ir, rhs) == a && even(lhs))
}

/// Whether `a` and `b` provably have opposite parity bits (`bit0(a) == !bit0(b)`).
fn have_opposite_parity(ir: &MethodIr, facts: &[Fact], a: ValueId, b: ValueId) -> bool {
    let ra = parity_root(ir, a);
    let rb = parity_root(ir, b);
    opposite_parity_one_way(ir, facts, ra, rb) || opposite_parity_one_way(ir, facts, rb, ra)
}

fn opposite_parity_one_way(ir: &MethodIr, facts: &[Fact], a: ValueId, b: ValueId) -> bool {
    match def_op(ir, b) {
        Some(Op::Unary {
            op: UnOp::NotInt | UnOp::NotLong,
            src,
            ..
        }) => parity_root(ir, src) == a,
        Some(Op::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Xor,
            kind: NumKind::Int | NumKind::Long,
            lhs,
            rhs,
            ..
        }) => {
            let odd = |v: ValueId| facts.get(v.index()).is_some_and(|f| f.is_known_odd());
            (parity_root(ir, lhs) == a && odd(rhs)) || (parity_root(ir, rhs) == a && odd(lhs))
        }
        _ => false,
    }
}

/// Evaluates `cond(a, b)` for two known `i32` constants.
const fn eval_cond_i32(cond: Cond, a: i32, b: i32) -> bool {
    match cond {
        Cond::Eq => a == b,
        Cond::Ne => a != b,
        Cond::Lt => a < b,
        Cond::Ge => a >= b,
        Cond::Gt => a > b,
        Cond::Le => a <= b,
    }
}

/// Evaluates `Terminator::If` over facts and reflexive identities; `None` if undetermined.
fn prove_if_cond(
    ir: &MethodIr,
    cond: Cond,
    lhs: ValueId,
    rhs: Option<ValueId>,
    facts: &[Fact],
) -> Option<bool> {
    let lf = facts.get(lhs.index()).copied().unwrap_or(Fact::Bottom);

    // Reflexive comparison: `x op x`.
    // Guard against float/double hints (Dalvik never uses `if-*` on floats, but stay safe).
    if rhs == Some(lhs) {
        let is_float = ir
            .value(lhs)
            .is_some_and(|v| matches!(v.hint, TypeHint::Prim(Prim::Float | Prim::Double)));
        if !is_float {
            return Some(match cond {
                Cond::Eq | Cond::Le | Cond::Ge => true,
                Cond::Ne | Cond::Lt | Cond::Gt => false,
            });
        }
        return None;
    }

    // Compare against zero / null (`if-*z`).
    if rhs.is_none() {
        match lf {
            Fact::NonNullRef | Fact::StrConst(_) => {
                return match cond {
                    Cond::Eq => Some(false),
                    Cond::Ne => Some(true),
                    _ => None,
                };
            }
            Fact::Bits32(bits) => {
                if let Some(v) = bits.as_const() {
                    return Some(eval_cond_i32(cond, v, 0));
                }
                if bits.nonzero {
                    match cond {
                        Cond::Eq => return Some(false),
                        Cond::Ne => return Some(true),
                        _ => {}
                    }
                }
                return prove_bits32_cond(cond, bits, KnownBits32::exact(0));
            }
            _ => return None,
        }
    }

    // Two-operand comparison `lhs cond rhs`.
    let r = rhs?;
    let rf = facts.get(r.index()).copied().unwrap_or(Fact::Bottom);
    match (lf, rf) {
        (Fact::NonNullRef | Fact::StrConst(_), Fact::Bits32(bits))
        | (Fact::Bits32(bits), Fact::NonNullRef | Fact::StrConst(_))
            if bits.as_const() == Some(0) =>
        {
            match cond {
                Cond::Eq => Some(false),
                Cond::Ne => Some(true),
                _ => None,
            }
        }
        (Fact::Bits32(a), Fact::Bits32(b)) => prove_bits32_cond(cond, a, b),
        _ => None,
    }
}

/// Evaluates `cond(a, b)` over two 32-bit `KnownBits32` abstractions.
fn prove_bits32_cond(cond: Cond, a: KnownBits32, b: KnownBits32) -> Option<bool> {
    if let (Some(av), Some(bv)) = (a.as_const(), b.as_const()) {
        return Some(eval_cond_i32(cond, av, bv));
    }
    let na = usize::from(a.small_len);
    let nb = usize::from(b.small_len);
    if na > 0 && nb > 0 && na <= a.small_values.len() && nb <= b.small_values.len() {
        let mut decided: Option<bool> = None;
        for ia in 0..na {
            let av = a.small_values.get(ia).copied().unwrap_or(0);
            for ib in 0..nb {
                let bv = b.small_values.get(ib).copied().unwrap_or(0);
                let holds = eval_cond_i32(cond, av, bv);
                match decided {
                    None => decided = Some(holds),
                    Some(prev) if prev == holds => {}
                    Some(_) => return None,
                }
            }
        }
        return decided;
    }
    if a.known_disjoint(b) {
        match cond {
            Cond::Eq => return Some(false),
            Cond::Ne => return Some(true),
            _ => {}
        }
    }
    let (a_min, a_max) = (a.min_signed(), a.max_signed());
    let (b_min, b_max) = (b.min_signed(), b.max_signed());
    match cond {
        Cond::Eq => {
            if a_max < b_min || a_min > b_max {
                Some(false)
            } else {
                None
            }
        }
        Cond::Ne => {
            if a_max < b_min || a_min > b_max {
                Some(true)
            } else {
                None
            }
        }
        Cond::Lt => {
            if a_max < b_min {
                Some(true)
            } else if a_min >= b_max {
                Some(false)
            } else {
                None
            }
        }
        Cond::Le => {
            if a_max <= b_min {
                Some(true)
            } else if a_min > b_max {
                Some(false)
            } else {
                None
            }
        }
        Cond::Gt => {
            if a_min > b_max {
                Some(true)
            } else if a_max <= b_min {
                Some(false)
            } else {
                None
            }
        }
        Cond::Ge => {
            if a_min >= b_max {
                Some(true)
            } else if a_max < b_min {
                Some(false)
            } else {
                None
            }
        }
    }
}

/// Inspects every reachable block terminator in `ir` and collects provably constant branches.
fn find_folded_branches(
    ir: &MethodIr,
    order: &[BlockId],
    facts: &[Fact],
    fuel: &mut Fuel,
) -> Result<BTreeMap<BlockId, FoldedBranch>, ()> {
    let mut out = BTreeMap::new();
    for &b in order {
        fuel.consume(1).map_err(|_| ())?;
        let Some(blk) = ir.block(b) else {
            continue;
        };
        match blk.term {
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            } => {
                if let Some(holds) = prove_if_cond(ir, cond, lhs, rhs, facts) {
                    let (target, orig_edge) = if holds {
                        (then_, EdgeKind::IfTrue)
                    } else {
                        (else_, EdgeKind::IfFalse)
                    };
                    out.insert(
                        b,
                        FoldedBranch {
                            target,
                            orig_edge,
                            decided: WireValue::Boolean(holds),
                        },
                    );
                }
            }
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                if let Some(k) = facts.get(key.index()).and_then(|f| f.as_i32()) {
                    let Some(t) = ir.switch_table(table) else {
                        continue;
                    };
                    fuel.consume(t.cases.len() as u64 + 1).map_err(|_| ())?;
                    let (target, orig_edge) = match t.cases.iter().find(|c| c.key == k) {
                        Some(c) => (c.target, EdgeKind::Switch(k)),
                        None => (default, EdgeKind::SwitchDefault),
                    };
                    out.insert(
                        b,
                        FoldedBranch {
                            target,
                            orig_edge,
                            decided: WireValue::Int(k),
                        },
                    );
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Rebuilds `ir` with folded terminators in `taken`, pruning unreachable blocks, trimming dead
/// phi arms, collapsing trivial phis, and cleaning dead strictly-pure feeder instructions.
///
/// Returns the rebuilt IR together with the post-fold `reachable` bitmap indexed by `ir`'s
/// `BlockId`s. Returns `Err(true)` on fuel exhaustion, `Err(false)` on internal rebuild failure.
fn rebuild_after_opaque(
    ir: &MethodIr,
    taken: &BTreeMap<BlockId, FoldedBranch>,
    throwable: Option<TypeId>,
    fuel: &mut Fuel,
) -> Result<Option<(MethodIr, Vec<bool>)>, bool> {
    let n_blocks = ir.blocks.len();
    fuel.consume((n_blocks + ir.insts.len() + ir.values.len()) as u64)
        .map_err(|_| true)?;

    // 1. Reachability from `ir.entry` over rewritten terminators + catches.
    let mut reachable = vec![false; n_blocks];
    let mut stack = vec![ir.entry];
    if let Some(slot) = reachable.get_mut(ir.entry.index()) {
        *slot = true;
    } else {
        return Err(false);
    }
    while let Some(b) = stack.pop() {
        let Some(blk) = ir.block(b) else {
            continue;
        };
        if let Some(fb) = taken.get(&b) {
            if let Some(slot) = reachable.get_mut(fb.target.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(fb.target);
                }
            }
        } else {
            for s in &blk.succs {
                if s.edge.is_catch() {
                    continue;
                }
                if let Some(slot) = reachable.get_mut(s.block.index()) {
                    if !*slot {
                        *slot = true;
                        stack.push(s.block);
                    }
                }
            }
        }
        for c in &blk.catches {
            if let Some(slot) = reachable.get_mut(c.handler.index()) {
                if !*slot {
                    *slot = true;
                    stack.push(c.handler);
                }
            }
        }
    }

    // Ensure at least one reachable block was actually folded.
    let any_reachable_fold = taken
        .keys()
        .any(|b| reachable.get(b.index()).copied().unwrap_or(false));
    if !any_reachable_fold {
        return Ok(None);
    }

    // 2. Build the rewritten IR.
    let mut b = IrBuilder::new(ir.method, ir.meta.clone());
    for d in &ir.array_data {
        b.add_array_data(d.clone());
    }
    for t in &ir.texts {
        b.add_text(t.clone());
    }
    for e in &ir.externs {
        b.add_extern(e.clone());
    }
    for ef in &ir.extern_fields {
        b.add_extern_field(ef.clone());
    }

    let mut bmap: Vec<Option<BlockId>> = vec![None; n_blocks];
    let mut old_of: BTreeMap<BlockId, BlockId> = BTreeMap::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        if reachable.get(bi).copied().unwrap_or(false) {
            let nb = b.new_block(blk.start);
            if let Some(slot) = bmap.get_mut(bi) {
                *slot = Some(nb);
            }
            old_of.insert(nb, BlockId(bi as u32));
        }
    }
    let entry = bmap.get(ir.entry.index()).copied().flatten().ok_or(false)?;
    b.set_entry(entry);

    let exception_hints = exception_hints_for_reachable(ir, &reachable, throwable);

    let mut vmap: Vec<Option<ValueId>> = vec![None; ir.values.len()];
    for &p in &ir.params {
        let hint = ir.value(p).map_or(TypeHint::Ref, |v| v.hint);
        if let Some(slot) = vmap.get_mut(p.index()) {
            *slot = Some(b.new_param(hint));
        }
    }
    for (vi, value) in ir.values.iter().enumerate() {
        let def = match value.def {
            Def::Param(_) => continue,
            Def::Inst(i) | Def::Phi(i) | Def::Exception(i) => i,
        };
        let in_reach = ir
            .inst(def)
            .is_some_and(|x| reachable.get(x.block.index()).copied().unwrap_or(false));
        if !in_reach {
            continue;
        }
        let hint = exception_hints.get(&def).copied().unwrap_or(value.hint);
        if let Some(slot) = vmap.get_mut(vi) {
            *slot = Some(b.new_value(hint));
        }
    }

    let block_of = |ob: BlockId| bmap.get(ob.index()).copied().flatten();
    let val_of = |ov: ValueId| vmap.get(ov.index()).copied().flatten();

    // Switch tables of surviving non-folded switches.
    let mut tables: BTreeMap<SwitchId, SwitchId> = BTreeMap::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let ob = BlockId(bi as u32);
        if !reachable.get(bi).copied().unwrap_or(false) || taken.contains_key(&ob) {
            continue;
        }
        if let Terminator::Switch { table, .. } = blk.term {
            if tables.contains_key(&table) {
                continue;
            }
            let t = ir.switch_table(table).ok_or(false)?;
            let mut cases = t.cases.clone();
            for c in &mut cases {
                c.target = block_of(c.target).ok_or(false)?;
            }
            let nid = b.add_switch_table(SwitchTable { cases });
            tables.insert(table, nid);
        }
    }

    // Instructions & terminators.
    let mut phis: Vec<(BlockId, InstId, InstId)> = Vec::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let Some(nb) = bmap.get(bi).copied().flatten() else {
            continue;
        };
        let ob = BlockId(bi as u32);
        for &i in &blk.insts {
            let inst = ir.inst(i).ok_or(false)?;
            let mut op = inst.op;
            let list: Vec<ValueId> = op
                .list()
                .map(|ops| ir.operands_of(ops).to_vec())
                .unwrap_or_default();
            remap_op(&mut op, |u, _| val_of(u)).ok_or(false)?;
            if let Op::Phi { dst, .. } = op {
                let id = b.push_inst(
                    nb,
                    Op::Phi {
                        dst,
                        args: Operands::EMPTY,
                    },
                    inst.at,
                );
                phis.push((nb, id, i));
            } else {
                if op.list().is_some() {
                    let mapped: Vec<ValueId> = list
                        .iter()
                        .map(|&u| val_of(u))
                        .collect::<Option<_>>()
                        .ok_or(false)?;
                    let ops = b.operands(&mapped);
                    set_list(&mut op, ops);
                }
                b.push_inst(nb, op, inst.at);
            }
        }
        let term = if let Some(fb) = taken.get(&ob) {
            Terminator::Goto(block_of(fb.target).ok_or(false)?)
        } else {
            let mut t = blk.term;
            map_term(&mut t, val_of, &block_of, &tables).ok_or(false)?;
            t
        };
        b.set_term(nb, term, blk.term_at);
        for c in &blk.catches {
            if let Some(h) = block_of(c.handler) {
                b.add_catch(nb, c.ty, h);
            }
        }
    }

    // Fill phi args from remaining edges.
    // Precompute `old_preds` index mapping once per block with phis (`O(P log P)` instead of
    // `O(phis * P^2)`), charging `fuel` per phi and per predecessor.
    let mut block_pred_indices: BTreeMap<BlockId, Vec<usize>> = BTreeMap::new();
    for &(nb, id, old_phi) in &phis {
        fuel.consume(1).map_err(|_| true)?;
        let Some(Op::Phi { args, .. }) = ir.inst(old_phi).map(|x| x.op) else {
            continue;
        };
        let old_args = ir.operands_of(args);
        let indices = match block_pred_indices.entry(nb) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let ob = *old_of.get(&nb).ok_or(false)?;
                let old_preds = &ir.block(ob).ok_or(false)?.preds;
                fuel.consume(old_preds.len() as u64 + 1).map_err(|_| true)?;
                let mut old_pred_map: BTreeMap<EdgeKey, usize> = BTreeMap::new();
                for (j, q) in old_preds.iter().enumerate() {
                    old_pred_map
                        .entry(EdgeKey::new(q.block, q.edge))
                        .or_insert(j);
                }
                let new_preds = b.preds(nb);
                let mut indices = Vec::with_capacity(new_preds.len());
                for p in new_preds {
                    fuel.consume(1).map_err(|_| true)?;
                    let op = *old_of.get(&p.block).ok_or(false)?;
                    let edge = match taken.get(&op) {
                        Some(fb) if !p.edge.is_catch() => fb.orig_edge,
                        _ => p.edge,
                    };
                    let &j = old_pred_map.get(&EdgeKey::new(op, edge)).ok_or(false)?;
                    indices.push(j);
                }
                e.insert(indices)
            }
        };
        let mut mapped = Vec::with_capacity(indices.len());
        for &j in indices.iter() {
            fuel.consume(1).map_err(|_| true)?;
            let a = *old_args.get(j).ok_or(false)?;
            mapped.push(val_of(a).ok_or(false)?);
        }
        b.set_phi_args(id, &mapped);
    }

    // Collapse trivial phis.
    let phi_ids: Vec<InstId> = phis.iter().map(|&(_, id, _)| id).collect();
    super::collapse_trivial_phis(&mut b, &phi_ids, fuel).map_err(|()| true)?;

    for lb in &ir.local_bindings {
        if let Some(nv) = val_of(lb.value) {
            b.bind_local(lb.local, nv, lb.at);
        }
    }
    b.set_locals_ended(ir.locals_ended);
    let built = b.finish().map_err(|_| false)?;

    // Clean up dead strictly-pure non-throwing instructions left behind by the folded predicate.
    match prune_dead_pure(&built, fuel) {
        Ok(Some(cleaned)) => Ok(Some((cleaned, reachable))),
        Ok(None) => Ok(Some((built, reachable))),
        Err(()) => Err(true),
    }
}
