//! SSA values, their definitions and the type hints the lifter records.

use dexrs_model::{Prim, TypeId};

use crate::ids::InstId;

/// One SSA value: defined exactly once, by an instruction, a phi, a parameter or the
/// caught exception of a handler block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Value {
    /// Where the value is defined.
    pub def: Def,
    /// What the bytecode itself proves about the value's type.
    pub hint: TypeHint,
}

/// The definition of a [`Value`].
///
/// `Inst`, `Phi` and `Exception` name the defining instruction, whose op is respectively
/// an ordinary op, an [`Op::Phi`](crate::Op::Phi) or an
/// [`Op::Exception`](crate::Op::Exception). `Param(k)` is entry `k` of
/// [`MethodIr::params`](crate::MethodIr::params).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Def {
    /// The result of an instruction other than a phi or an exception.
    Inst(InstId),
    /// The result of a phi.
    Phi(InstId),
    /// Incoming parameter `k`, in declaration order with `this` first.
    Param(u16),
    /// The caught exception of a handler block.
    Exception(InstId),
}

impl Def {
    /// The defining instruction, `None` for a parameter.
    #[must_use]
    pub const fn inst(self) -> Option<InstId> {
        match self {
            Self::Inst(i) | Self::Phi(i) | Self::Exception(i) => Some(i),
            Self::Param(_) => None,
        }
    }
}

/// What the bytecode itself proves about a value's type, and nothing more.
///
/// The lifter records it; `dexrs-types` starts from it and never overwrites it.
/// [`width`](Self::width) gives the register width a hint implies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeHint {
    /// Nothing known. It must not survive lifting: `verify` rejects it.
    Unknown,
    /// One of `int`, `float`, `boolean`, `byte`, `char` and `short`; also `null` when the
    /// value is used as a reference.
    Int32,
    /// A `long` or a `double`.
    Wide,
    /// Some reference type.
    Ref,
    /// A type the bytecode declares for the value: a prototype's parameter or return
    /// type, a field's type, the class of `new-instance`, the array type of `new-array`
    /// and `filled-new-array`, the target of `check-cast`, the caught type of a handler,
    /// and `java.lang.String`, `java.lang.Class`, `java.lang.invoke.MethodHandle` or
    /// `java.lang.invoke.MethodType` for the constants of those classes. It may name a
    /// primitive type (a prototype declares `I` or `J`), so its width is known only
    /// through the symbol table.
    Exact(TypeId),
    /// An exact primitive proven by the instruction: `array-length` gives `I`,
    /// `instance-of` gives `Z`, a conversion its result type, a compare `I`.
    Prim(Prim),
    /// A `const 0` proven to flow into a reference use.
    Null,
}

impl TypeHint {
    /// The register width the hint implies, `None` when the hint alone does not tell:
    /// for [`Unknown`](Self::Unknown), for `Prim(Void)`, and for
    /// [`Exact`](Self::Exact), whose width depends on the descriptor of its type.
    #[must_use]
    pub const fn width(self) -> Option<RegWidth> {
        match self {
            Self::Int32 | Self::Ref | Self::Null => Some(RegWidth::Single),
            Self::Wide => Some(RegWidth::Pair),
            Self::Prim(p) => RegWidth::of_prim(p),
            Self::Exact(_) | Self::Unknown => None,
        }
    }
}

/// How many Dalvik registers a value occupies: one, or a pair for `long` and `double`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RegWidth {
    /// One register: `int`, `float`, `boolean`, `byte`, `char`, `short` and references.
    Single,
    /// A register pair: `long` and `double`.
    Pair,
}

impl RegWidth {
    /// The width of a value of primitive type `p`, `None` for `void`.
    #[must_use]
    pub const fn of_prim(p: Prim) -> Option<Self> {
        match p {
            Prim::Void => None,
            Prim::Long | Prim::Double => Some(Self::Pair),
            Prim::Boolean | Prim::Byte | Prim::Short | Prim::Char | Prim::Int | Prim::Float => {
                Some(Self::Single)
            }
        }
    }

    /// The width of a value whose type has descriptor `desc`: a pair for `J` and `D`, one
    /// register for any other primitive, class or array descriptor, `None` for `V` and
    /// for text that is no descriptor at all (empty, or an unknown first character).
    #[must_use]
    pub fn of_descriptor(desc: &str) -> Option<Self> {
        match desc.as_bytes().first() {
            Some(b'J' | b'D') => Some(Self::Pair),
            Some(b'Z' | b'B' | b'S' | b'C' | b'I' | b'F' | b'L' | b'[') => Some(Self::Single),
            _ => None,
        }
    }

    /// The number of registers: 1 or 2.
    #[must_use]
    pub const fn registers(self) -> u16 {
        match self {
            Self::Single => 1,
            Self::Pair => 2,
        }
    }

    /// `single` or `pair`, as verifier messages print it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Pair => "pair",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_imply_widths_except_where_the_symbol_table_decides() {
        assert_eq!(TypeHint::Int32.width(), Some(RegWidth::Single));
        assert_eq!(TypeHint::Ref.width(), Some(RegWidth::Single));
        assert_eq!(TypeHint::Null.width(), Some(RegWidth::Single));
        assert_eq!(TypeHint::Wide.width(), Some(RegWidth::Pair));
        assert_eq!(TypeHint::Prim(Prim::Long).width(), Some(RegWidth::Pair));
        assert_eq!(TypeHint::Prim(Prim::Double).width(), Some(RegWidth::Pair));
        assert_eq!(TypeHint::Prim(Prim::Char).width(), Some(RegWidth::Single));
        assert_eq!(TypeHint::Prim(Prim::Void).width(), None);
        assert_eq!(TypeHint::Exact(TypeId(0)).width(), None);
        assert_eq!(TypeHint::Unknown.width(), None);
    }

    #[test]
    fn descriptors_give_widths() {
        assert_eq!(RegWidth::of_descriptor("J"), Some(RegWidth::Pair));
        assert_eq!(RegWidth::of_descriptor("D"), Some(RegWidth::Pair));
        assert_eq!(RegWidth::of_descriptor("I"), Some(RegWidth::Single));
        assert_eq!(
            RegWidth::of_descriptor("Ljava/lang/Object;"),
            Some(RegWidth::Single)
        );
        assert_eq!(RegWidth::of_descriptor("[J"), Some(RegWidth::Single));
        assert_eq!(RegWidth::of_descriptor("V"), None);
        assert_eq!(RegWidth::of_descriptor(""), None);
        assert_eq!(RegWidth::of_descriptor("x"), None);
        assert_eq!(RegWidth::Pair.registers(), 2);
        assert_eq!(Def::Param(0).inst(), None);
        assert_eq!(Def::Phi(InstId(4)).inst(), Some(InstId(4)));
    }
}
