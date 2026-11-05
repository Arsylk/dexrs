//! The ids of one method's IR, and the two per-file ids the IR names.
//!
//! [`BlockId`], [`InstId`], [`ValueId`], [`SwitchId`], [`ArrayDataId`] and [`LoopId`]
//! are dense `u32` indices into the vectors of one [`MethodIr`](crate::MethodIr) or of a
//! side table computed from it; they mean nothing outside that method. `Display` and
//! `Debug` print them as the canonical listing does: `B3`, `i7`, `v12`, `sw0`, `ad0`, `L1`.
//!
//! [`CallSiteId`] and [`MethodHandleId`] pair a DEX file with a per-file table index,
//! because call sites and method handles are not interned by the program model
//! (`docs/MODEL.md` §1).

use core::fmt;

use dexrs_model::{CallSiteIdx, DexId, MethodHandleIdx};

macro_rules! define_id {
    ($(#[$doc:meta])* $name:ident, $prefix:literal) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);

        impl $name {
            /// The id as an index into the vector it names an element of.
            #[must_use]
            pub const fn index(self) -> usize {
                self.0 as usize
            }

            /// The id for index `i`, or `None` if `i` does not fit `u32`.
            #[must_use]
            pub fn from_index(i: usize) -> Option<Self> {
                u32::try_from(i).ok().map(Self)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }
    };
}

define_id!(
    /// A basic block: an index into [`MethodIr::blocks`](crate::MethodIr::blocks).
    BlockId,
    "B"
);
define_id!(
    /// An IR instruction: an index into [`MethodIr::insts`](crate::MethodIr::insts).
    ///
    /// An IR instruction is an [`Inst`](crate::Inst); the decoder's `dexrs_insn::Insn` is
    /// one Dalvik instruction, a different thing.
    InstId,
    "i"
);
define_id!(
    /// An SSA value: an index into [`MethodIr::values`](crate::MethodIr::values).
    ValueId,
    "v"
);
define_id!(
    /// A switch table: an index into
    /// [`MethodIr::switch_tables`](crate::MethodIr::switch_tables).
    SwitchId,
    "sw"
);
define_id!(
    /// The contents of a `fill-array-data` payload: an index into
    /// [`MethodIr::array_data`](crate::MethodIr::array_data).
    ArrayDataId,
    "ad"
);
define_id!(
    /// A natural loop of a [`Loops`](crate::Loops) side table.
    LoopId,
    "L"
);

/// A call site of the program: entry `index` of the `call_site_ids` table of the DEX file
/// `dex`.
///
/// Call sites are not interned (`docs/MODEL.md` §1), so the file and its per-file index
/// together name one; the pair is unique across the program. `Display` prints
/// `call_site@3 in dex#0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallSiteId {
    /// The DEX file whose `call_site_ids` table holds the call site.
    pub dex: DexId,
    /// The index into that table.
    pub index: CallSiteIdx,
}

impl fmt::Display for CallSiteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "call_site@{} in {}", self.index, self.dex)
    }
}

/// A method handle of the program: entry `index` of the `method_handles` table of the DEX
/// file `dex`.
///
/// Method handles are not interned (`docs/MODEL.md` §1), so the file and its per-file
/// index together name one. `Display` prints `method_handle@2 in dex#0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MethodHandleId {
    /// The DEX file whose `method_handles` table holds the handle.
    pub dex: DexId,
    /// The index into that table.
    pub index: MethodHandleIdx,
}

impl fmt::Display for MethodHandleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "method_handle@{} in {}", self.index, self.dex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_print_with_their_listing_prefix() {
        assert_eq!(BlockId(3).to_string(), "B3");
        assert_eq!(format!("{:?}", InstId(7)), "i7");
        assert_eq!(ValueId(12).to_string(), "v12");
        assert_eq!(SwitchId(0).to_string(), "sw0");
        assert_eq!(ArrayDataId(1).to_string(), "ad1");
        assert_eq!(LoopId(2).to_string(), "L2");
        let cs = CallSiteId {
            dex: DexId(1),
            index: CallSiteIdx(3),
        };
        assert_eq!(cs.to_string(), "call_site@3 in dex#1");
        let mh = MethodHandleId {
            dex: DexId(0),
            index: MethodHandleIdx(2),
        };
        assert_eq!(mh.to_string(), "method_handle@2 in dex#0");
    }

    #[test]
    fn ids_round_trip_through_indices() {
        assert_eq!(ValueId::from_index(9), Some(ValueId(9)));
        assert_eq!(ValueId(9).index(), 9);
        assert_eq!(BlockId::from_index(usize::MAX), None);
    }
}
