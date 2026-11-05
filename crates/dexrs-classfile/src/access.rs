//! Access and property flags (JVMS Tables 4.1-B, 4.5-A, 4.6-A, 4.7.6-A,
//! 4.7.24-A).
//!
//! One bit set serves every location; bits that mean different things in
//! different places have one constant per meaning (`SUPER` and
//! `SYNCHRONIZED` are both `0x0020`).

use std::fmt;

/// The `access_flags` of a class, field, method, inner class entry or
/// method parameter.
///
/// Displayed as javap shows the raw value, `0x0021`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct JvmAccess(pub u16);

impl JvmAccess {
    /// `ACC_PUBLIC`: classes, fields, methods, inner classes.
    pub const PUBLIC: Self = Self(0x0001);
    /// `ACC_PRIVATE`: fields, methods, inner classes.
    pub const PRIVATE: Self = Self(0x0002);
    /// `ACC_PROTECTED`: fields, methods, inner classes.
    pub const PROTECTED: Self = Self(0x0004);
    /// `ACC_STATIC`: fields, methods, inner classes.
    pub const STATIC: Self = Self(0x0008);
    /// `ACC_FINAL`: classes, fields, methods, inner classes, parameters.
    pub const FINAL: Self = Self(0x0010);
    /// `ACC_SUPER`: classes.
    pub const SUPER: Self = Self(0x0020);
    /// `ACC_SYNCHRONIZED`: methods.
    pub const SYNCHRONIZED: Self = Self(0x0020);
    /// `ACC_VOLATILE`: fields.
    pub const VOLATILE: Self = Self(0x0040);
    /// `ACC_BRIDGE`: methods.
    pub const BRIDGE: Self = Self(0x0040);
    /// `ACC_TRANSIENT`: fields.
    pub const TRANSIENT: Self = Self(0x0080);
    /// `ACC_VARARGS`: methods.
    pub const VARARGS: Self = Self(0x0080);
    /// `ACC_NATIVE`: methods.
    pub const NATIVE: Self = Self(0x0100);
    /// `ACC_INTERFACE`: classes, inner classes.
    pub const INTERFACE: Self = Self(0x0200);
    /// `ACC_ABSTRACT`: classes, methods, inner classes.
    pub const ABSTRACT: Self = Self(0x0400);
    /// `ACC_STRICT`: methods (class files 46 to 60).
    pub const STRICT: Self = Self(0x0800);
    /// `ACC_SYNTHETIC`: everything.
    pub const SYNTHETIC: Self = Self(0x1000);
    /// `ACC_ANNOTATION`: classes, inner classes.
    pub const ANNOTATION: Self = Self(0x2000);
    /// `ACC_ENUM`: classes, fields, inner classes.
    pub const ENUM: Self = Self(0x4000);
    /// `ACC_MODULE`: classes (`module-info`).
    pub const MODULE: Self = Self(0x8000);
    /// `ACC_MANDATED`: method parameters.
    pub const MANDATED: Self = Self(0x8000);

    /// The raw bits.
    #[inline]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Whether every bit of `flags` is set.
    #[inline]
    pub const fn contains(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }

    /// Whether any bit of `flags` is set.
    #[inline]
    pub const fn intersects(self, flags: Self) -> bool {
        self.0 & flags.0 != 0
    }

    /// The union of both sets.
    #[must_use]
    #[inline]
    pub const fn union(self, flags: Self) -> Self {
        Self(self.0 | flags.0)
    }
}

impl std::ops::BitOr for JvmAccess {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl fmt::Display for JvmAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#06x}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_combine_and_test() {
        let a = JvmAccess::PUBLIC | JvmAccess::SUPER;
        assert_eq!(a.bits(), 0x0021);
        assert!(a.contains(JvmAccess::PUBLIC));
        assert!(a.contains(JvmAccess::SYNCHRONIZED));
        assert!(!a.contains(JvmAccess::PUBLIC | JvmAccess::FINAL));
        assert!(a.intersects(JvmAccess::PUBLIC | JvmAccess::FINAL));
        assert!(!a.intersects(JvmAccess::STATIC));
        assert_eq!(a.to_string(), "0x0021");
        assert_eq!(JvmAccess::MODULE, JvmAccess::MANDATED);
    }
}
