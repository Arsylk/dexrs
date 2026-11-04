//! Program-wide ids.
//!
//! Every id is a dense `u32` index into one of the model's tables; two
//! references to the same symbol from different DEX files have the same id.
//! They are distinct types from the per-file `*Idx` indices of `dexrs-format`
//! and never convert implicitly. There is no sentinel: absence is `Option`.

use std::fmt;

macro_rules! define_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);

        impl $name {
            /// The id as a table index.
            #[must_use]
            pub const fn index(self) -> usize {
                self.0 as usize
            }

            /// The id for table index `i`, or `None` if it does not fit `u32`.
            #[must_use]
            pub fn from_index(i: usize) -> Option<Self> {
                u32::try_from(i).ok().map(Self)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

define_id!(
    /// An interned string (decoded from MUTF-8).
    StringId
);
define_id!(
    /// An interned type descriptor.
    TypeId
);
define_id!(
    /// An interned method prototype (return type and parameter types).
    ProtoId
);
define_id!(
    /// An interned field reference: declaring type, field type and name.
    FieldId
);
define_id!(
    /// An interned method reference: declaring type, prototype and name.
    MethodId
);
define_id!(
    /// A class defined in one of the loaded DEX files.
    ClassId
);

/// One DEX entry of the program, in `classes.dex, classes2.dex, ...` order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DexId(pub u16);

impl DexId {
    /// The entry's position among the program's DEX entries.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Debug for DexId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DexId({})", self.0)
    }
}

impl fmt::Display for DexId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "dex#{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_through_indices() {
        assert_eq!(MethodId::from_index(7), Some(MethodId(7)));
        assert_eq!(MethodId(7).index(), 7);
        assert_eq!(TypeId::from_index(usize::MAX), None);
        assert_eq!(format!("{:?} {}", ClassId(3), ClassId(3)), "ClassId(3) 3");
        assert_eq!(format!("{:?} {}", DexId(2), DexId(2)), "DexId(2) dex#2");
    }
}
