//! `access_flags` bit sets for classes, fields and methods.
//!
//! Three bits mean different things depending on what they are attached to:
//! `0x20` is `synchronized` on a method (and `super` on a JVM class, which
//! the DEX format does not use), `0x40` is `volatile` on a field and `bridge`
//! on a method, `0x80` is `transient` on a field and `varargs` on a method.
//! The display helpers print the smali keywords in smali's order.

use std::fmt;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

/// A set of `access_flags` bits.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AccessFlags(pub u32);

/// What a set of flags is attached to; selects the keyword for shared bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeclKind {
    /// A class definition.
    Class,
    /// A field.
    Field,
    /// A method.
    Method,
}

/// One flag: its bit, keyword and the declaration kinds it applies to,
/// in smali keyword order.
struct FlagInfo {
    bit: u32,
    keyword: &'static str,
    class: bool,
    field: bool,
    method: bool,
}

const FLAGS: [FlagInfo; 19] = [
    FlagInfo {
        bit: 0x1,
        keyword: "public",
        class: true,
        field: true,
        method: true,
    },
    FlagInfo {
        bit: 0x2,
        keyword: "private",
        class: true,
        field: true,
        method: true,
    },
    FlagInfo {
        bit: 0x4,
        keyword: "protected",
        class: true,
        field: true,
        method: true,
    },
    FlagInfo {
        bit: 0x8,
        keyword: "static",
        class: true,
        field: true,
        method: true,
    },
    FlagInfo {
        bit: 0x10,
        keyword: "final",
        class: true,
        field: true,
        method: true,
    },
    FlagInfo {
        bit: 0x20,
        keyword: "synchronized",
        class: false,
        field: false,
        method: true,
    },
    FlagInfo {
        bit: 0x40,
        keyword: "volatile",
        class: false,
        field: true,
        method: false,
    },
    FlagInfo {
        bit: 0x40,
        keyword: "bridge",
        class: false,
        field: false,
        method: true,
    },
    FlagInfo {
        bit: 0x80,
        keyword: "transient",
        class: false,
        field: true,
        method: false,
    },
    FlagInfo {
        bit: 0x80,
        keyword: "varargs",
        class: false,
        field: false,
        method: true,
    },
    FlagInfo {
        bit: 0x100,
        keyword: "native",
        class: false,
        field: false,
        method: true,
    },
    FlagInfo {
        bit: 0x200,
        keyword: "interface",
        class: true,
        field: false,
        method: false,
    },
    FlagInfo {
        bit: 0x400,
        keyword: "abstract",
        class: true,
        field: false,
        method: true,
    },
    FlagInfo {
        bit: 0x800,
        keyword: "strictfp",
        class: false,
        field: false,
        method: true,
    },
    FlagInfo {
        bit: 0x1000,
        keyword: "synthetic",
        class: true,
        field: true,
        method: true,
    },
    FlagInfo {
        bit: 0x2000,
        keyword: "annotation",
        class: true,
        field: false,
        method: false,
    },
    FlagInfo {
        bit: 0x4000,
        keyword: "enum",
        class: true,
        field: true,
        method: false,
    },
    FlagInfo {
        bit: 0x1_0000,
        keyword: "constructor",
        class: false,
        field: false,
        method: true,
    },
    FlagInfo {
        bit: 0x2_0000,
        keyword: "declared-synchronized",
        class: false,
        field: false,
        method: true,
    },
];

impl FlagInfo {
    const fn applies_to(&self, kind: DeclKind) -> bool {
        match kind {
            DeclKind::Class => self.class,
            DeclKind::Field => self.field,
            DeclKind::Method => self.method,
        }
    }
}

impl AccessFlags {
    /// No flags.
    pub const NONE: Self = Self(0);
    /// `ACC_PUBLIC`.
    pub const PUBLIC: Self = Self(0x1);
    /// `ACC_PRIVATE`.
    pub const PRIVATE: Self = Self(0x2);
    /// `ACC_PROTECTED`.
    pub const PROTECTED: Self = Self(0x4);
    /// `ACC_STATIC`.
    pub const STATIC: Self = Self(0x8);
    /// `ACC_FINAL`.
    pub const FINAL: Self = Self(0x10);
    /// `ACC_SYNCHRONIZED` (methods; only valid together with `ACC_NATIVE`).
    pub const SYNCHRONIZED: Self = Self(0x20);
    /// `ACC_SUPER`: the JVM meaning of bit `0x20` on a class. The DEX format
    /// does not define it for classes and smali does not print it.
    pub const SUPER: Self = Self(0x20);
    /// `ACC_VOLATILE` (fields).
    pub const VOLATILE: Self = Self(0x40);
    /// `ACC_BRIDGE` (methods).
    pub const BRIDGE: Self = Self(0x40);
    /// `ACC_TRANSIENT` (fields).
    pub const TRANSIENT: Self = Self(0x80);
    /// `ACC_VARARGS` (methods).
    pub const VARARGS: Self = Self(0x80);
    /// `ACC_NATIVE` (methods).
    pub const NATIVE: Self = Self(0x100);
    /// `ACC_INTERFACE` (classes).
    pub const INTERFACE: Self = Self(0x200);
    /// `ACC_ABSTRACT` (classes and methods).
    pub const ABSTRACT: Self = Self(0x400);
    /// `ACC_STRICT` (methods; `strictfp`).
    pub const STRICT: Self = Self(0x800);
    /// `ACC_SYNTHETIC`.
    pub const SYNTHETIC: Self = Self(0x1000);
    /// `ACC_ANNOTATION` (classes).
    pub const ANNOTATION: Self = Self(0x2000);
    /// `ACC_ENUM` (classes and fields).
    pub const ENUM: Self = Self(0x4000);
    /// `ACC_CONSTRUCTOR` (methods).
    pub const CONSTRUCTOR: Self = Self(0x1_0000);
    /// `ACC_DECLARED_SYNCHRONIZED` (methods).
    pub const DECLARED_SYNCHRONIZED: Self = Self(0x2_0000);

    /// Every bit the format defines for a class definition.
    pub const CLASS_MASK: Self =
        Self(0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x200 | 0x400 | 0x1000 | 0x2000 | 0x4000);
    /// Every bit the format defines for a field.
    pub const FIELD_MASK: Self = Self(0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x40 | 0x80 | 0x1000 | 0x4000);
    /// Every bit the format defines for a method.
    pub const METHOD_MASK: Self = Self(
        0x1 | 0x2
            | 0x4
            | 0x8
            | 0x10
            | 0x20
            | 0x40
            | 0x80
            | 0x100
            | 0x400
            | 0x800
            | 0x1000
            | 0x1_0000
            | 0x2_0000,
    );

    /// The raw bits.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether every bit of `other` is set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether any bit of `other` is set.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Whether no bit is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The union of both sets.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// This set with the bits of `other` cleared.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The bits that the format does not define for `kind`.
    #[must_use]
    pub const fn unknown_bits(self, kind: DeclKind) -> u32 {
        let mask = match kind {
            DeclKind::Class => Self::CLASS_MASK,
            DeclKind::Field => Self::FIELD_MASK,
            DeclKind::Method => Self::METHOD_MASK,
        };
        self.0 & !mask.0
    }

    /// `ACC_PUBLIC` is set.
    #[must_use]
    pub const fn is_public(self) -> bool {
        self.contains(Self::PUBLIC)
    }
    /// `ACC_PRIVATE` is set.
    #[must_use]
    pub const fn is_private(self) -> bool {
        self.contains(Self::PRIVATE)
    }
    /// `ACC_PROTECTED` is set.
    #[must_use]
    pub const fn is_protected(self) -> bool {
        self.contains(Self::PROTECTED)
    }
    /// `ACC_STATIC` is set.
    #[must_use]
    pub const fn is_static(self) -> bool {
        self.contains(Self::STATIC)
    }
    /// `ACC_FINAL` is set.
    #[must_use]
    pub const fn is_final(self) -> bool {
        self.contains(Self::FINAL)
    }
    /// `ACC_SYNCHRONIZED` is set (a method flag).
    #[must_use]
    pub const fn is_synchronized(self) -> bool {
        self.contains(Self::SYNCHRONIZED)
    }
    /// `ACC_VOLATILE` is set (a field flag).
    #[must_use]
    pub const fn is_volatile(self) -> bool {
        self.contains(Self::VOLATILE)
    }
    /// `ACC_BRIDGE` is set (a method flag).
    #[must_use]
    pub const fn is_bridge(self) -> bool {
        self.contains(Self::BRIDGE)
    }
    /// `ACC_TRANSIENT` is set (a field flag).
    #[must_use]
    pub const fn is_transient(self) -> bool {
        self.contains(Self::TRANSIENT)
    }
    /// `ACC_VARARGS` is set (a method flag).
    #[must_use]
    pub const fn is_varargs(self) -> bool {
        self.contains(Self::VARARGS)
    }
    /// `ACC_NATIVE` is set.
    #[must_use]
    pub const fn is_native(self) -> bool {
        self.contains(Self::NATIVE)
    }
    /// `ACC_INTERFACE` is set.
    #[must_use]
    pub const fn is_interface(self) -> bool {
        self.contains(Self::INTERFACE)
    }
    /// `ACC_ABSTRACT` is set.
    #[must_use]
    pub const fn is_abstract(self) -> bool {
        self.contains(Self::ABSTRACT)
    }
    /// `ACC_STRICT` is set.
    #[must_use]
    pub const fn is_strict(self) -> bool {
        self.contains(Self::STRICT)
    }
    /// `ACC_SYNTHETIC` is set.
    #[must_use]
    pub const fn is_synthetic(self) -> bool {
        self.contains(Self::SYNTHETIC)
    }
    /// `ACC_ANNOTATION` is set.
    #[must_use]
    pub const fn is_annotation(self) -> bool {
        self.contains(Self::ANNOTATION)
    }
    /// `ACC_ENUM` is set.
    #[must_use]
    pub const fn is_enum(self) -> bool {
        self.contains(Self::ENUM)
    }
    /// `ACC_CONSTRUCTOR` is set.
    #[must_use]
    pub const fn is_constructor(self) -> bool {
        self.contains(Self::CONSTRUCTOR)
    }
    /// `ACC_DECLARED_SYNCHRONIZED` is set.
    #[must_use]
    pub const fn is_declared_synchronized(self) -> bool {
        self.contains(Self::DECLARED_SYNCHRONIZED)
    }

    /// Displays the flags as smali keywords for a declaration of `kind`.
    #[must_use]
    pub const fn fmt_for(self, kind: DeclKind) -> FlagsDisplay {
        FlagsDisplay { flags: self, kind }
    }

    /// Displays the flags as smali class keywords, e.g. `public final enum`.
    #[must_use]
    pub const fn fmt_class(self) -> FlagsDisplay {
        self.fmt_for(DeclKind::Class)
    }

    /// Displays the flags as smali field keywords, e.g. `private volatile`.
    #[must_use]
    pub const fn fmt_field(self) -> FlagsDisplay {
        self.fmt_for(DeclKind::Field)
    }

    /// Displays the flags as smali method keywords, e.g. `public constructor`.
    #[must_use]
    pub const fn fmt_method(self) -> FlagsDisplay {
        self.fmt_for(DeclKind::Method)
    }
}

impl BitOr for AccessFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for AccessFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for AccessFlags {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for AccessFlags {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl fmt::Debug for AccessFlags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccessFlags({:#x})", self.0)
    }
}

impl fmt::Display for AccessFlags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

/// Smali keywords of a flag set, space separated, for one declaration kind.
///
/// Bits the format does not define for the kind are not printed, which is
/// what baksmali does.
#[derive(Clone, Copy, Debug)]
pub struct FlagsDisplay {
    flags: AccessFlags,
    kind: DeclKind,
}

impl FlagsDisplay {
    /// The keywords that will be printed, in order.
    pub fn keywords(self) -> impl Iterator<Item = &'static str> {
        FLAGS
            .iter()
            .filter(move |i| i.applies_to(self.kind) && self.flags.0 & i.bit != 0)
            .map(|i| i.keyword)
    }
}

impl fmt::Display for FlagsDisplay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for kw in self.keywords() {
            if !first {
                f.write_str(" ")?;
            }
            first = false;
            f.write_str(kw)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_order_matches_smali() {
        assert_eq!(
            AccessFlags(0x1_0001).fmt_method().to_string(),
            "public constructor"
        );
        assert_eq!(
            AccessFlags(0x3601).fmt_class().to_string(),
            "public interface abstract synthetic annotation"
        );
        assert_eq!(
            AccessFlags(0x4019).fmt_field().to_string(),
            "public static final enum"
        );
        assert_eq!(
            AccessFlags(0x1_0008).fmt_method().to_string(),
            "static constructor"
        );
        assert_eq!(AccessFlags(0).fmt_class().to_string(), "");
        let all = AccessFlags(0x3_FFFF);
        assert_eq!(
            all.fmt_method().to_string(),
            "public private protected static final synchronized bridge varargs native abstract \
             strictfp synthetic constructor declared-synchronized"
        );
        assert_eq!(
            all.fmt_field().to_string(),
            "public private protected static final volatile transient synthetic enum"
        );
        assert_eq!(
            all.fmt_class().to_string(),
            "public private protected static final interface abstract synthetic annotation enum"
        );
    }

    #[test]
    fn shared_bits_depend_on_the_declaration_kind() {
        let f = AccessFlags(0x20);
        assert_eq!(f.fmt_method().to_string(), "synchronized");
        assert_eq!(f.fmt_field().to_string(), "");
        assert_eq!(f.fmt_class().to_string(), "");
        let f = AccessFlags(0x40);
        assert_eq!(f.fmt_field().to_string(), "volatile");
        assert_eq!(f.fmt_method().to_string(), "bridge");
        assert_eq!(f.fmt_class().to_string(), "");
        let f = AccessFlags(0x80);
        assert_eq!(f.fmt_field().to_string(), "transient");
        assert_eq!(f.fmt_method().to_string(), "varargs");
        assert_eq!(f.fmt_class().to_string(), "");
        assert!(f.is_transient() && f.is_varargs());
        assert_eq!(AccessFlags(0x8000).fmt_method().to_string(), "");
        assert_eq!(
            AccessFlags(0x1_0000)
                .fmt_for(DeclKind::Method)
                .keywords()
                .count(),
            1
        );
    }

    #[test]
    fn set_operations_and_predicates() {
        let f = AccessFlags::PUBLIC | AccessFlags::STATIC;
        assert!(f.contains(AccessFlags::PUBLIC));
        assert!(!f.contains(AccessFlags::PUBLIC | AccessFlags::FINAL));
        assert!(f.intersects(AccessFlags::STATIC | AccessFlags::FINAL));
        assert!(!f.intersects(AccessFlags::FINAL));
        assert_eq!(f.without(AccessFlags::STATIC), AccessFlags::PUBLIC);
        assert_eq!(f.with(AccessFlags::FINAL).bits(), 0x19);
        assert_eq!((f & AccessFlags::STATIC).bits(), 0x8);
        let mut g = AccessFlags::NONE;
        g |= AccessFlags::NATIVE;
        g &= AccessFlags::NATIVE | AccessFlags::FINAL;
        assert!(g.is_native() && !g.is_final());
        assert!(AccessFlags::NONE.is_empty());
        assert_eq!(AccessFlags::SUPER, AccessFlags::SYNCHRONIZED);
        assert!(AccessFlags(0x2_0000).is_declared_synchronized());
        assert!(AccessFlags(0x800).is_strict());
        assert!(AccessFlags(0x2000).is_annotation());
        assert!(AccessFlags(0x200).is_interface());
        assert!(AccessFlags(0x400).is_abstract());
        assert!(AccessFlags(0x1000).is_synthetic());
        assert!(AccessFlags(0x4000).is_enum());
        assert!(AccessFlags(0x40).is_volatile() && AccessFlags(0x40).is_bridge());
        assert!(AccessFlags(0x2).is_private() && AccessFlags(0x4).is_protected());
        assert_eq!(AccessFlags(0x1_0001).to_string(), "0x10001");
        assert_eq!(format!("{:?}", AccessFlags(0x10)), "AccessFlags(0x10)");
    }

    #[test]
    fn unknown_bits_follow_the_masks() {
        assert_eq!(AccessFlags(0x20).unknown_bits(DeclKind::Class), 0x20);
        assert_eq!(AccessFlags(0x20).unknown_bits(DeclKind::Method), 0);
        assert_eq!(AccessFlags(0x8000).unknown_bits(DeclKind::Field), 0x8000);
        assert_eq!(
            AccessFlags(0x1_0000).unknown_bits(DeclKind::Field),
            0x1_0000
        );
        assert_eq!(AccessFlags(0x1_0000).unknown_bits(DeclKind::Method), 0);
        assert_eq!(AccessFlags::CLASS_MASK.unknown_bits(DeclKind::Class), 0);
        assert_eq!(AccessFlags::FIELD_MASK.unknown_bits(DeclKind::Field), 0);
        assert_eq!(AccessFlags::METHOD_MASK.unknown_bits(DeclKind::Method), 0);
    }
}
