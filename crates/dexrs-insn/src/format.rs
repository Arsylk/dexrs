//! Instruction formats.

use core::fmt;

/// The layout of an instruction's code units.
///
/// A format identifier such as `35c` gives the size in code units, the number of
/// registers, and a letter for the kind of extra data. The letters in a
/// [`layout`](Format::layout) follow the Dalvik instruction-formats reference: `op` is
/// the opcode byte, `Ø` bits must be zero, and each other letter is one 4-bit field; a
/// letter repeated `n` times is a field of `4n` bits. A layout lists the code units
/// from first to last, and the fields of each unit from the high bits to the low bits.
///
/// The formats marked *suggested* in the reference (`20bc`, `22cs`, `35ms`, `35mi`,
/// `3rms`, `3rmi`) are not used by any opcode of a DEX file; they exist so that the
/// enum covers the whole reference. [`Format::Payload`] is the variable-size layout of
/// the three payload pseudo-instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// `ØØ|op`: no operands.
    F10x,
    /// `B|A|op`: two 4-bit registers.
    F12x,
    /// `B|A|op`: a 4-bit register and a 4-bit signed literal.
    F11n,
    /// `AA|op`: one 8-bit register.
    F11x,
    /// `AA|op`: an 8-bit signed branch offset.
    F10t,
    /// `ØØ|op AAAA`: a 16-bit signed branch offset.
    F20t,
    /// `AA|op BBBB`: an 8-bit verification error kind and a 16-bit index (suggested only).
    F20bc,
    /// `AA|op BBBB`: an 8-bit register and a 16-bit register.
    F22x,
    /// `AA|op BBBB`: an 8-bit register and a 16-bit signed branch offset.
    F21t,
    /// `AA|op BBBB`: an 8-bit register and a 16-bit signed literal.
    F21s,
    /// `AA|op BBBB`: an 8-bit register and the high 16 bits of a 32- or 64-bit literal.
    F21h,
    /// `AA|op BBBB`: an 8-bit register and a 16-bit constant pool index.
    F21c,
    /// `AA|op CC|BB`: three 8-bit registers.
    F23x,
    /// `AA|op CC|BB`: two 8-bit registers and an 8-bit signed literal.
    F22b,
    /// `B|A|op CCCC`: two 4-bit registers and a 16-bit signed branch offset.
    F22t,
    /// `B|A|op CCCC`: two 4-bit registers and a 16-bit signed literal.
    F22s,
    /// `B|A|op CCCC`: two 4-bit registers and a 16-bit constant pool index.
    F22c,
    /// `B|A|op CCCC`: two 4-bit registers and a 16-bit field offset (suggested only).
    F22cs,
    /// `ØØ|op AAAAlo AAAAhi`: a 32-bit signed branch offset.
    F30t,
    /// `ØØ|op AAAA BBBB`: two 16-bit registers.
    F32x,
    /// `AA|op BBBBlo BBBBhi`: an 8-bit register and a 32-bit literal.
    F31i,
    /// `AA|op BBBBlo BBBBhi`: an 8-bit register and a 32-bit signed payload offset.
    F31t,
    /// `AA|op BBBBlo BBBBhi`: an 8-bit register and a 32-bit string index.
    F31c,
    /// `A|G|op BBBB F|E|D|C`: up to five 4-bit registers and a 16-bit constant pool index.
    F35c,
    /// `A|G|op BBBB F|E|D|C`: like `35c` with a vtable offset (suggested only).
    F35ms,
    /// `A|G|op BBBB F|E|D|C`: like `35c` with an inline index (suggested only).
    F35mi,
    /// `AA|op BBBB CCCC`: a register range and a 16-bit constant pool index.
    F3rc,
    /// `AA|op BBBB CCCC`: like `3rc` with a vtable offset (suggested only).
    F3rms,
    /// `AA|op BBBB CCCC`: like `3rc` with an inline index (suggested only).
    F3rmi,
    /// `A|G|op BBBB F|E|D|C HHHH`: up to five 4-bit registers, a method index and a
    /// prototype index.
    F45cc,
    /// `AA|op BBBB CCCC HHHH`: a register range, a method index and a prototype index.
    F4rcc,
    /// `AA|op BBBBlo BBBB BBBB BBBBhi`: an 8-bit register and a 64-bit literal.
    F51l,
    /// A `packed-switch`, `sparse-switch` or `fill-array-data` payload, whose size comes
    /// from its header.
    Payload,
}

impl Format {
    /// The size of an instruction of this format in 16-bit code units, or `None` for
    /// [`Format::Payload`], whose size is in the payload header.
    pub const fn units(self) -> Option<u8> {
        Some(match self {
            Format::F10x | Format::F12x | Format::F11n | Format::F11x | Format::F10t => 1,
            Format::F20t
            | Format::F20bc
            | Format::F22x
            | Format::F21t
            | Format::F21s
            | Format::F21h
            | Format::F21c
            | Format::F23x
            | Format::F22b
            | Format::F22t
            | Format::F22s
            | Format::F22c
            | Format::F22cs => 2,
            Format::F30t
            | Format::F32x
            | Format::F31i
            | Format::F31t
            | Format::F31c
            | Format::F35c
            | Format::F35ms
            | Format::F35mi
            | Format::F3rc
            | Format::F3rms
            | Format::F3rmi => 3,
            Format::F45cc | Format::F4rcc => 4,
            Format::F51l => 5,
            Format::Payload => return None,
        })
    }

    /// The format identifier of the reference, such as `35c`; `payload` for the payloads.
    pub const fn id(self) -> &'static str {
        match self {
            Format::F10x => "10x",
            Format::F12x => "12x",
            Format::F11n => "11n",
            Format::F11x => "11x",
            Format::F10t => "10t",
            Format::F20t => "20t",
            Format::F20bc => "20bc",
            Format::F22x => "22x",
            Format::F21t => "21t",
            Format::F21s => "21s",
            Format::F21h => "21h",
            Format::F21c => "21c",
            Format::F23x => "23x",
            Format::F22b => "22b",
            Format::F22t => "22t",
            Format::F22s => "22s",
            Format::F22c => "22c",
            Format::F22cs => "22cs",
            Format::F30t => "30t",
            Format::F32x => "32x",
            Format::F31i => "31i",
            Format::F31t => "31t",
            Format::F31c => "31c",
            Format::F35c => "35c",
            Format::F35ms => "35ms",
            Format::F35mi => "35mi",
            Format::F3rc => "3rc",
            Format::F3rms => "3rms",
            Format::F3rmi => "3rmi",
            Format::F45cc => "45cc",
            Format::F4rcc => "4rcc",
            Format::F51l => "51l",
            Format::Payload => "payload",
        }
    }

    /// The layout of the code units as the reference writes it, such as
    /// `A|G|op BBBB F|E|D|C`.
    pub const fn layout(self) -> &'static str {
        match self {
            Format::F10x => "ØØ|op",
            Format::F12x | Format::F11n => "B|A|op",
            Format::F11x | Format::F10t => "AA|op",
            Format::F20t => "ØØ|op AAAA",
            Format::F20bc
            | Format::F22x
            | Format::F21t
            | Format::F21s
            | Format::F21h
            | Format::F21c => "AA|op BBBB",
            Format::F23x | Format::F22b => "AA|op CC|BB",
            Format::F22t | Format::F22s | Format::F22c | Format::F22cs => "B|A|op CCCC",
            Format::F30t => "ØØ|op AAAAlo AAAAhi",
            Format::F32x => "ØØ|op AAAA BBBB",
            Format::F31i | Format::F31t | Format::F31c => "AA|op BBBBlo BBBBhi",
            Format::F35c | Format::F35ms | Format::F35mi => "A|G|op BBBB F|E|D|C",
            Format::F3rc | Format::F3rms | Format::F3rmi => "AA|op BBBB CCCC",
            Format::F45cc => "A|G|op BBBB F|E|D|C HHHH",
            Format::F4rcc => "AA|op BBBB CCCC HHHH",
            Format::F51l => "AA|op BBBBlo BBBB BBBB BBBBhi",
            Format::Payload => "ident size ...",
        }
    }

    /// Whether the format lists up to five registers inline (`35c`, `35ms`, `35mi`,
    /// `45cc`).
    pub const fn is_register_list(self) -> bool {
        matches!(
            self,
            Format::F35c | Format::F35ms | Format::F35mi | Format::F45cc
        )
    }

    /// Whether the format names a contiguous register range (`3rc`, `3rms`, `3rmi`,
    /// `4rcc`).
    pub const fn is_register_range(self) -> bool {
        matches!(
            self,
            Format::F3rc | Format::F3rms | Format::F3rmi | Format::F4rcc
        )
    }

    /// Whether the format carries a branch or payload offset (`10t`, `20t`, `30t`, `21t`,
    /// `22t`, `31t`).
    pub const fn has_target(self) -> bool {
        matches!(
            self,
            Format::F10t | Format::F20t | Format::F30t | Format::F21t | Format::F22t | Format::F31t
        )
    }

    /// Whether the format is one of the *suggested only* layouts for optimised code,
    /// which no opcode of a DEX file uses.
    pub const fn is_suggested_only(self) -> bool {
        matches!(
            self,
            Format::F20bc
                | Format::F22cs
                | Format::F35ms
                | Format::F35mi
                | Format::F3rms
                | Format::F3rmi
        )
    }

    /// Every format, in the order of the reference.
    pub const ALL: [Format; 33] = [
        Format::F10x,
        Format::F12x,
        Format::F11n,
        Format::F11x,
        Format::F10t,
        Format::F20t,
        Format::F20bc,
        Format::F22x,
        Format::F21t,
        Format::F21s,
        Format::F21h,
        Format::F21c,
        Format::F23x,
        Format::F22b,
        Format::F22t,
        Format::F22s,
        Format::F22c,
        Format::F22cs,
        Format::F30t,
        Format::F32x,
        Format::F31i,
        Format::F31t,
        Format::F31c,
        Format::F35c,
        Format::F35ms,
        Format::F35mi,
        Format::F3rc,
        Format::F3rms,
        Format::F3rmi,
        Format::F45cc,
        Format::F4rcc,
        Format::F51l,
        Format::Payload,
    ];
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    #[test]
    fn units_match_the_leading_digit_of_the_id() {
        for format in Format::ALL {
            let expected = format.id().chars().next().and_then(|c| c.to_digit(10));
            assert_eq!(
                format.units().map(u32::from),
                expected,
                "{format:?} should have {expected:?} units"
            );
        }
    }

    #[test]
    fn layout_word_count_matches_units() {
        for format in Format::ALL {
            if let Some(n) = format.units() {
                let words = format.layout().split(' ').count();
                assert_eq!(words, usize::from(n), "{format:?}: {}", format.layout());
            }
        }
    }

    #[test]
    fn ids_are_unique_and_displayed() {
        for (i, a) in Format::ALL.iter().enumerate() {
            assert_eq!(a.to_string(), a.id());
            for b in Format::ALL.iter().skip(i + 1) {
                assert_ne!(a.id(), b.id());
            }
        }
    }

    #[test]
    fn classification_predicates() {
        assert!(Format::F35c.is_register_list());
        assert!(Format::F45cc.is_register_list());
        assert!(!Format::F3rc.is_register_list());
        assert!(Format::F3rc.is_register_range());
        assert!(Format::F4rcc.is_register_range());
        assert!(!Format::F35c.is_register_range());
        assert!(Format::F31t.has_target());
        assert!(!Format::F31i.has_target());
        assert!(Format::F22cs.is_suggested_only());
        assert!(!Format::F22c.is_suggested_only());
        assert_eq!(Format::Payload.units(), None);
    }
}
