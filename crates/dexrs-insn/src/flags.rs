//! Per-opcode semantic flags. The documentation of `Flags` states which opcodes carry
//! each flag.

use core::fmt;
use core::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Sub};

/// A set of opcode semantic flags.
///
/// The flags say what an instruction can do to control flow and to registers, as the
/// Dalvik bytecode reference defines it. [`Opcode::flags`](crate::Opcode::flags) gives
/// the set of every opcode; the assignment follows these rules:
///
/// - [`CAN_THROW`](Flags::CAN_THROW) is set on every instruction that can raise an
///   exception at run time: every invoke, every field and array access, `div`/`rem` on
///   `int` and `long` in all forms (3-operand, `/2addr`, `/lit16`, `/lit8`), `check-cast`,
///   `instance-of`, `array-length`, `monitor-enter`, `monitor-exit`, `throw`,
///   `const-string`, `const-string/jumbo`, `const-class`, `const-method-handle`,
///   `const-method-type`, `new-instance`, `new-array`, `filled-new-array`,
///   `filled-new-array/range` and `fill-array-data`. Floating-point `div`/`rem` never
///   throw.
/// - [`CAN_CONTINUE`](Flags::CAN_CONTINUE) is set on every instruction after which
///   execution can reach the next instruction in sequence. It is clear on `goto`,
///   `goto/16`, `goto/32`, `return-*`, `throw`, the unused opcodes and the payload
///   pseudo-instructions. Conditional branches and switches keep it: they fall through.
/// - [`BRANCH`](Flags::BRANCH) is set on `goto*` and `if-*`; [`SWITCH`](Flags::SWITCH) on
///   `packed-switch` and `sparse-switch`; [`RETURN`](Flags::RETURN) on `return-*`;
///   [`INVOKE`](Flags::INVOKE) on every `invoke-*`, including the polymorphic and custom
///   forms.
/// - [`SETS_RESULT`](Flags::SETS_RESULT) is set on every instruction whose result is
///   picked up by a following `move-result*`: every invoke and `filled-new-array*`.
///   An invoke of a `void` method sets it too; the flag describes the opcode, not the
///   callee.
/// - [`SETS_REGISTER`](Flags::SETS_REGISTER) is set on every instruction that writes its
///   first register operand: moves, `move-result*`, `move-exception`, constants, array and
///   field reads, comparisons, unary and binary arithmetic, `instance-of`, `array-length`,
///   `new-instance`, `new-array`, and `check-cast` (which keeps the value but refines its
///   static type, so lifters model it as a new definition of the register).
///   [`SETS_WIDE`](Flags::SETS_WIDE) additionally marks the writes of a `long` or `double`
///   register pair.
/// - [`CAN_INITIALIZE`](Flags::CAN_INITIALIZE) is set on the instructions that trigger
///   class initialisation: `new-instance`, `sget*`, `sput*`, `invoke-static` and
///   `invoke-static/range`.
/// - [`ODD`](Flags::ODD) marks what is not an operation at all: `nop`, the unused opcodes
///   and the payload pseudo-instructions.
///
/// `CAN_THROW`, `CAN_CONTINUE`, `BRANCH`, `SWITCH` and `RETURN` agree with the `kThrow`,
/// `kContinue`, `kBranch`, `kSwitch` and `kReturn` flags of ART's instruction list for
/// every opcode. ART's list leaves `kInvoke` off `invoke-custom` and
/// `invoke-custom/range`. This table sets `INVOKE` on both, because they call the target
/// method of a call site and a `move-result*` can follow them.
///
/// Combine with `|`, test with [`contains`](Flags::contains) or
/// [`intersects`](Flags::intersects). The empty set is the `Default`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Flags(u16);

impl Flags {
    /// The instruction can throw an exception.
    pub const CAN_THROW: Flags = Flags(1 << 0);
    /// Execution can continue with the next instruction in sequence.
    pub const CAN_CONTINUE: Flags = Flags(1 << 1);
    /// The instruction is an unconditional or conditional branch (`goto*`, `if-*`).
    pub const BRANCH: Flags = Flags(1 << 2);
    /// The instruction is a `packed-switch` or `sparse-switch`.
    pub const SWITCH: Flags = Flags(1 << 3);
    /// The instruction returns from the method.
    pub const RETURN: Flags = Flags(1 << 4);
    /// The instruction invokes a method (every `invoke-*` form).
    pub const INVOKE: Flags = Flags(1 << 5);
    /// A `move-result*` may follow to pick up the instruction's result.
    pub const SETS_RESULT: Flags = Flags(1 << 6);
    /// The instruction writes its first register operand.
    pub const SETS_REGISTER: Flags = Flags(1 << 7);
    /// The register written by the instruction is a wide (`long` or `double`) pair.
    pub const SETS_WIDE: Flags = Flags(1 << 8);
    /// The instruction can trigger class initialisation.
    pub const CAN_INITIALIZE: Flags = Flags(1 << 9);
    /// The instruction is not an operation: `nop`, an unused opcode or a payload.
    pub const ODD: Flags = Flags(1 << 10);

    /// Every flag with its name, in bit order.
    pub const ALL: [(Flags, &'static str); 11] = [
        (Flags::CAN_THROW, "CAN_THROW"),
        (Flags::CAN_CONTINUE, "CAN_CONTINUE"),
        (Flags::BRANCH, "BRANCH"),
        (Flags::SWITCH, "SWITCH"),
        (Flags::RETURN, "RETURN"),
        (Flags::INVOKE, "INVOKE"),
        (Flags::SETS_RESULT, "SETS_RESULT"),
        (Flags::SETS_REGISTER, "SETS_REGISTER"),
        (Flags::SETS_WIDE, "SETS_WIDE"),
        (Flags::CAN_INITIALIZE, "CAN_INITIALIZE"),
        (Flags::ODD, "ODD"),
    ];

    /// The empty set.
    pub const fn empty() -> Self {
        Flags(0)
    }

    /// The raw bits.
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Whether no flag is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether every flag of `other` is set in `self`.
    pub const fn contains(self, other: Flags) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether at least one flag of `other` is set in `self`.
    pub const fn intersects(self, other: Flags) -> bool {
        self.0 & other.0 != 0
    }

    /// The flags set in either operand (`|` in a `const` context).
    #[must_use]
    pub const fn union(self, other: Flags) -> Flags {
        Flags(self.0 | other.0)
    }

    /// The flags set in both operands (`&` in a `const` context).
    #[must_use]
    pub const fn intersection(self, other: Flags) -> Flags {
        Flags(self.0 & other.0)
    }

    /// The flags set in `self` but not in `other` (`-` in a `const` context).
    #[must_use]
    pub const fn difference(self, other: Flags) -> Flags {
        Flags(self.0 & !other.0)
    }

    /// The names of the flags that are set, in bit order.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Flags::ALL
            .iter()
            .filter(move |(flag, _)| self.contains(*flag))
            .map(|(_, name)| *name)
    }
}

impl BitOr for Flags {
    type Output = Flags;

    fn bitor(self, rhs: Flags) -> Flags {
        self.union(rhs)
    }
}

impl BitOrAssign for Flags {
    fn bitor_assign(&mut self, rhs: Flags) {
        *self = self.union(rhs);
    }
}

impl BitAnd for Flags {
    type Output = Flags;

    fn bitand(self, rhs: Flags) -> Flags {
        self.intersection(rhs)
    }
}

impl BitAndAssign for Flags {
    fn bitand_assign(&mut self, rhs: Flags) {
        *self = self.intersection(rhs);
    }
}

impl Sub for Flags {
    type Output = Flags;

    fn sub(self, rhs: Flags) -> Flags {
        self.difference(rhs)
    }
}

impl fmt::Display for Flags {
    /// The set flags joined by ` | `, or `(none)` for the empty set.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return f.write_str("(none)");
        }
        for (i, name) in self.names().enumerate() {
            if i > 0 {
                f.write_str(" | ")?;
            }
            f.write_str(name)?;
        }
        Ok(())
    }
}

impl fmt::Debug for Flags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Flags({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;
    use std::vec::Vec;

    #[test]
    fn every_flag_is_a_distinct_single_bit() {
        for (i, (flag, _)) in Flags::ALL.iter().enumerate() {
            assert_eq!(flag.bits().count_ones(), 1);
            for (other, _) in Flags::ALL.iter().skip(i + 1) {
                assert!(!flag.intersects(*other));
            }
        }
    }

    #[test]
    fn set_operations() {
        let f = Flags::CAN_THROW | Flags::CAN_CONTINUE;
        assert!(f.contains(Flags::CAN_THROW));
        assert!(f.contains(Flags::CAN_THROW | Flags::CAN_CONTINUE));
        assert!(!f.contains(Flags::BRANCH));
        assert!(!f.contains(Flags::CAN_THROW | Flags::BRANCH));
        assert!(f.intersects(Flags::CAN_THROW | Flags::BRANCH));
        assert!(!f.intersects(Flags::BRANCH));
        assert_eq!(f - Flags::CAN_THROW, Flags::CAN_CONTINUE);
        assert_eq!(f & Flags::CAN_THROW, Flags::CAN_THROW);
        assert!(Flags::empty().is_empty());
        assert_eq!(Flags::default(), Flags::empty());
        let mut g = Flags::empty();
        g |= Flags::RETURN;
        g &= Flags::RETURN | Flags::ODD;
        assert_eq!(g, Flags::RETURN);
    }

    #[test]
    fn names_and_display_follow_bit_order() {
        let f = Flags::SETS_WIDE | Flags::CAN_THROW | Flags::INVOKE;
        assert_eq!(
            f.names().collect::<Vec<_>>(),
            ["CAN_THROW", "INVOKE", "SETS_WIDE"]
        );
        assert_eq!(f.to_string(), "CAN_THROW | INVOKE | SETS_WIDE");
        assert_eq!(Flags::empty().to_string(), "(none)");
        assert_eq!(std::format!("{:?}", Flags::ODD), "Flags(ODD)");
    }
}
