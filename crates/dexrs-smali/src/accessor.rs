//! Synthetic accessor detection, for baksmali's `# getter for:`,
//! `# invokes:` and similar comments.
//!
//! baksmali comments an invoke of a method whose name starts with
//! `access$` when that method is a synthetic method of a class in the same
//! file and its body is one of the accessor shapes javac and d8 generate: a
//! field read or write, a call, or an increment, decrement or compound
//! assignment of a field. The shapes are recognised by dexlib2's
//! `SyntheticAccessorFSM`, a Ragel state machine over opcode values; the
//! tables and actions below are that machine, transcribed.

use crate::code::{Ins, Op};

/// What an accessor does, with dexlib2's numbering.
pub(crate) mod kind {
    /// Calls a method.
    pub(crate) const METHOD: i32 = 0;
    /// Reads a field.
    pub(crate) const GETTER: i32 = 1;
    /// Writes a field.
    pub(crate) const SETTER: i32 = 2;
    /// `x++`.
    pub(crate) const POSTFIX_INCREMENT: i32 = 3;
    /// `++x`.
    pub(crate) const PREFIX_INCREMENT: i32 = 4;
    /// `x--`.
    pub(crate) const POSTFIX_DECREMENT: i32 = 5;
    /// `--x`.
    pub(crate) const PREFIX_DECREMENT: i32 = 6;
    /// `x += y`; the compound assignments follow in dexlib2's order.
    pub(crate) const ADD_ASSIGNMENT: i32 = 7;
    /// `x -= y`.
    pub(crate) const SUB_ASSIGNMENT: i32 = 8;
}

/// The comment text baksmali writes before the accessed member, by kind.
pub(crate) const fn comment(kind: i32) -> Option<&'static str> {
    Some(match kind {
        0 => "invokes: ",
        1 => "getter for: ",
        2 => "setter for: ",
        3 => "operator++ for: ",
        4 => "++operator for: ",
        5 => "operator-- for: ",
        6 => "--operator for: ",
        7 => "+= operator for: ",
        8 => "-= operator for: ",
        9 => "*= operator for: ",
        10 => "/= operator for: ",
        11 => "%= operator for: ",
        12 => "&= operator for: ",
        13 => "|= operator for: ",
        14 => "^= operator for: ",
        15 => "<<= operator for: ",
        16 => ">>= operator for: ",
        17 => ">>>= operator for: ",
        _ => return None,
    })
}

const ACTIONS: [u8; 69] = [
    0, 1, 0, 1, 1, 1, 2, 1, 13, 1, 14, 1, 15, 1, 16, 1, 17, 1, 18, 1, 19, 1, 20, 1, 21, 1, 25, 2,
    3, 7, 2, 4, 7, 2, 5, 7, 2, 6, 7, 2, 8, 12, 2, 9, 12, 2, 10, 12, 2, 11, 12, 2, 22, 23, 2, 22,
    24, 2, 22, 25, 2, 22, 26, 2, 22, 27, 2, 22, 28,
];

const KEY_OFFSETS: [u16; 18] = [
    0, 0, 12, 82, 98, 102, 104, 166, 172, 174, 180, 184, 190, 192, 196, 198, 201, 203,
];

const TRANS_KEYS: [u16; 204] = [
    82, 88, 89, 95, 96, 102, 103, 109, 110, 114, 116, 120, 145, 146, 147, 148, 149, 150, 151, 152,
    153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171,
    172, 173, 174, 175, 177, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 190, 191, 192, 193,
    194, 195, 196, 197, 198, 199, 201, 202, 203, 204, 206, 207, 208, 216, 15, 17, 18, 25, 129, 143,
    144, 176, 178, 205, 144, 145, 155, 156, 166, 167, 171, 172, 176, 177, 187, 188, 198, 199, 203,
    204, 89, 95, 103, 109, 15, 17, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157,
    158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 177,
    179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 190, 191, 192, 193, 194, 195, 196, 197, 198,
    199, 201, 202, 203, 204, 206, 207, 144, 176, 178, 205, 89, 95, 103, 109, 129, 143, 15, 17, 89,
    95, 103, 109, 129, 143, 89, 95, 103, 109, 89, 95, 103, 109, 129, 143, 15, 17, 89, 95, 103, 109,
    15, 17, 14, 10, 12, 15, 17, 0,
];

const SINGLE_LENGTHS: [u8; 18] = [0, 0, 60, 16, 0, 0, 58, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0];

const RANGE_LENGTHS: [u8; 18] = [0, 6, 5, 0, 2, 1, 2, 3, 1, 3, 2, 3, 1, 2, 1, 1, 1, 0];

const INDEX_OFFSETS: [u16; 18] = [
    0, 0, 7, 73, 90, 93, 95, 156, 160, 162, 166, 169, 173, 175, 178, 180, 183, 185,
];

const INDICIES: [u8; 187] = [
    0, 2, 0, 2, 3, 3, 1, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 9, 10, 11, 12, 13, 14, 15,
    16, 17, 20, 21, 9, 10, 11, 22, 23, 9, 10, 11, 8, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 10,
    11, 12, 13, 14, 15, 16, 17, 20, 21, 10, 11, 22, 23, 10, 11, 24, 24, 4, 5, 6, 7, 9, 1, 25, 26,
    27, 28, 29, 30, 31, 32, 25, 26, 27, 28, 29, 30, 31, 32, 1, 33, 33, 1, 34, 1, 8, 9, 10, 11, 12,
    13, 14, 15, 16, 17, 18, 19, 9, 10, 11, 12, 13, 14, 15, 16, 17, 20, 21, 9, 10, 11, 22, 23, 9,
    10, 11, 8, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 10, 11, 12, 13, 14, 15, 16, 17, 20, 21, 10,
    11, 22, 23, 10, 11, 7, 9, 1, 35, 35, 36, 1, 37, 1, 35, 35, 38, 1, 35, 35, 1, 39, 39, 40, 1, 41,
    1, 39, 39, 1, 42, 1, 44, 43, 1, 45, 1, 1, 0,
];

const TRANS_TARGS: [u8; 46] = [
    2, 0, 14, 15, 17, 3, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 11, 4, 4, 4, 4, 4,
    4, 4, 4, 5, 17, 8, 9, 17, 10, 12, 13, 17, 17, 16, 17, 17,
];

const TRANS_ACTIONS: [u8; 46] = [
    0, 0, 1, 0, 51, 3, 0, 27, 39, 7, 9, 11, 13, 15, 17, 19, 21, 23, 30, 42, 33, 45, 36, 48, 5, 27,
    39, 30, 42, 33, 45, 36, 48, 1, 63, 1, 0, 66, 0, 1, 0, 60, 54, 0, 25, 57,
];

const MATH_INT: i32 = 0;
const MATH_LONG: i32 = 1;
const MATH_FLOAT: i32 = 2;
const MATH_DOUBLE: i32 = 3;

/// The register `vA` dexlib2's `OneRegisterInstruction` reports.
fn register_a(ins: &Ins) -> i32 {
    match ins.op {
        Op::Insn(insn) => i32::from(insn.va()),
        Op::Odex(o) => i32::from(o.regs[0]),
        Op::Unknown(_) => 0,
    }
}

/// The literal dexlib2's `WideLiteralInstruction` reports.
fn wide_literal(ins: &Ins) -> i64 {
    match ins.op {
        Op::Insn(insn) => insn.literal(),
        _ => 0,
    }
}

/// dexlib2's `getIncrementType`.
fn increment_type(math_op: i32, math_type: i32, constant: i64, put: i32, ret: i32) -> i32 {
    let is_prefix = put == ret;
    let negative = match math_type {
        MATH_INT | MATH_LONG => match constant {
            1 => false,
            -1 => true,
            _ => return -1,
        },
        // Java's `==` on 1.0 and -1.0 holds for exactly those bit patterns.
        MATH_FLOAT => match constant as u32 {
            0x3f80_0000 => false,
            0xbf80_0000 => true,
            _ => return -1,
        },
        MATH_DOUBLE => match constant as u64 {
            0x3ff0_0000_0000_0000 => false,
            0xbff0_0000_0000_0000 => true,
            _ => return -1,
        },
        _ => false,
    };
    let is_add = (math_op == kind::ADD_ASSIGNMENT && !negative)
        || (math_op == kind::SUB_ASSIGNMENT && negative);
    match (is_prefix, is_add) {
        (true, true) => kind::PREFIX_INCREMENT,
        (true, false) => kind::PREFIX_DECREMENT,
        (false, true) => kind::POSTFIX_INCREMENT,
        (false, false) => kind::POSTFIX_DECREMENT,
    }
}

fn get<T: Copy + Default>(table: &[T], i: usize) -> T {
    table.get(i).copied().unwrap_or_default()
}

/// The transition index of state `cs` for `key`, as Ragel's table lookup
/// finds it: a binary search over the state's single keys, then over its
/// key ranges, else the state's default transition.
fn transition(cs: usize, key: u16) -> usize {
    let mut keys = usize::from(get(&KEY_OFFSETS, cs));
    let mut trans = usize::from(get(&INDEX_OFFSETS, cs));
    let singles = usize::from(get(&SINGLE_LENGTHS, cs));
    if singles > 0 {
        let (mut lo, mut hi) = (keys, keys + singles);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match key.cmp(&get(&TRANS_KEYS, mid)) {
                std::cmp::Ordering::Less => hi = mid,
                std::cmp::Ordering::Greater => lo = mid + 1,
                std::cmp::Ordering::Equal => return trans + (mid - keys),
            }
        }
        keys += singles;
        trans += singles;
    }
    let ranges = usize::from(get(&RANGE_LENGTHS, cs));
    if ranges > 0 {
        let (mut lo, mut hi) = (0, ranges);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let start = get(&TRANS_KEYS, keys + 2 * mid);
            let end = get(&TRANS_KEYS, keys + 2 * mid + 1);
            if key < start {
                hi = mid;
            } else if key > end {
                lo = mid + 1;
            } else {
                return trans + mid;
            }
        }
        trans += ranges;
    }
    trans
}

/// Runs the machine over an accessor's instructions and returns what kind
/// of accessor it is, or `-1` when it is none.
pub(crate) fn test(instructions: &[Ins]) -> i32 {
    let mut accessor = -1;
    let mut math_op = -1;
    let mut math_type = -1;
    let mut constant = 0i64;
    let mut put = -1;
    let mut ret = -1;
    let mut cs = 1usize;
    for ins in instructions {
        let t = usize::from(get(&INDICIES, transition(cs, ins.opcode_value())));
        cs = usize::from(get(&TRANS_TARGS, t));
        let first = usize::from(get(&TRANS_ACTIONS, t));
        if first != 0 {
            let count = usize::from(get(&ACTIONS, first));
            for k in 0..count {
                match get(&ACTIONS, first + 1 + k) {
                    0 => put = register_a(ins),
                    1 => constant = wide_literal(ins),
                    2 => {
                        math_type = MATH_INT;
                        math_op = kind::ADD_ASSIGNMENT;
                        constant = wide_literal(ins);
                    }
                    3 | 8 => math_type = MATH_INT,
                    4 | 9 => math_type = MATH_LONG,
                    5 | 10 => math_type = MATH_FLOAT,
                    6 | 11 => math_type = MATH_DOUBLE,
                    7 => math_op = kind::ADD_ASSIGNMENT,
                    12 => math_op = kind::SUB_ASSIGNMENT,
                    a @ 13..=21 => math_op = i32::from(a) - 4,
                    22 => ret = register_a(ins),
                    23 => return kind::GETTER,
                    24 => return kind::SETTER,
                    25 => return kind::METHOD,
                    26 | 27 => accessor = increment_type(math_op, math_type, constant, put, ret),
                    28 => return math_op,
                    _ => {}
                }
            }
        }
        if cs == 0 {
            break;
        }
    }
    accessor
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::sweep;

    fn kind_of(units: &[u16]) -> i32 {
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        let mut insns = Vec::new();
        sweep(&bytes, 35, dexrs_format::Offset(0), &mut insns).unwrap();
        test(&insns)
    }

    #[test]
    fn getters_setters_and_calls() {
        // sget v0, field@1; return v0
        assert_eq!(kind_of(&[0x0060, 0x0001, 0x000f]), kind::GETTER);
        // iget-object v0, v1, field@2; return-object v0
        assert_eq!(kind_of(&[0x1054, 0x0002, 0x0011]), kind::GETTER);
        // sput v1, field@1; return v1 (javac's setter returns the value)
        assert_eq!(kind_of(&[0x0167, 0x0001, 0x010f]), kind::SETTER);
        // A put followed by return-void is not one of the shapes.
        assert_eq!(kind_of(&[0x0167, 0x0001, 0x000e]), -1);
        // invoke-virtual {v1}, method@3; move-result v0; return v0
        assert_eq!(
            kind_of(&[0x106e, 0x0003, 0x0001, 0x000a, 0x000f]),
            kind::METHOD
        );
        // invoke-static {}, method@3; return-void
        assert_eq!(kind_of(&[0x0071, 0x0003, 0x0000, 0x000e]), kind::METHOD);
    }

    #[test]
    fn increments_and_compound_assignments() {
        // iget v0, v2, field@1; add-int/lit8 v1, v0, 0x1; iput v1, v2, field@1; return v0
        // is x++ (the old value is returned).
        assert_eq!(
            kind_of(&[0x2052, 0x0001, 0x01d8, 0x0100, 0x2159, 0x0001, 0x000f]),
            kind::POSTFIX_INCREMENT
        );
        // ... return v1 is ++x.
        assert_eq!(
            kind_of(&[0x2052, 0x0001, 0x01d8, 0x0100, 0x2159, 0x0001, 0x010f]),
            kind::PREFIX_INCREMENT
        );
        // sget v0, field@1; add-int/2addr v0, v1; sput v0, field@1; return v0 is +=.
        assert_eq!(
            kind_of(&[0x0060, 0x0001, 0x10b0, 0x0067, 0x0001, 0x000f]),
            kind::ADD_ASSIGNMENT
        );
    }

    #[test]
    fn other_bodies_are_not_accessors() {
        assert_eq!(kind_of(&[0x000e]), -1);
        // const/4 v0, 0x1; return v0
        assert_eq!(kind_of(&[0x1012, 0x000f]), -1);
        assert_eq!(kind_of(&[]), -1);
        assert!(comment(17).is_some() && comment(18).is_none() && comment(-1).is_none());
    }
}
