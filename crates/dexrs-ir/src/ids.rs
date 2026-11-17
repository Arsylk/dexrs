//! The ids of one method's IR, and the two per-file ids the IR names.
//!
//! [`BlockId`], [`InstId`], [`ValueId`], [`SwitchId`], [`ArrayDataId`], [`LoopId`],
//! [`LocalRangeId`], [`TextId`], [`ExternId`] and [`ExternFieldId`] are dense `u32` indices into the vectors
//! of one [`MethodIr`](crate::MethodIr) or of a side table computed from it; they mean
//! nothing outside that method. `Display` and `Debug` print them as the canonical listing
//! does: `B3`, `i7`, `v12`, `sw0`, `ad0`, `L1`, `l2`, `t0`, `x0`, `xf0`.
//!
//! [`CallSiteId`] and [`MethodHandleId`], which pair a DEX file with a per-file table
//! index because call sites and method handles are not interned, are the program model's
//! (`dexrs_model::ids`, `docs/MODEL.md` §1), re-exported here because the IR names them.

use core::fmt;

pub use dexrs_model::{CallSiteId, MethodHandleId};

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
define_id!(
    /// A local variable range of the debug info: an index into
    /// [`MethodMeta::locals`](crate::MethodMeta::locals), which
    /// [`LocalBinding`](crate::LocalBinding)s name.
    LocalRangeId,
    "l"
);
define_id!(
    /// A string the program's pool does not hold: an index into
    /// [`MethodIr::texts`](crate::MethodIr::texts), which only the deobfuscation stage
    /// fills (`docs/IR.md` §1, `docs/DEOBF.md` §2).
    TextId,
    "t"
);
define_id!(
    /// A framework method without a `MethodId`: an index into
    /// [`MethodIr::externs`](crate::MethodIr::externs), which only the deobfuscation stage
    /// fills (`docs/IR.md` §1, `docs/DEOBF.md` §2).
    ExternId,
    "x"
);
define_id!(
    /// A framework static field without a `FieldId`: an index into
    /// [`MethodIr::extern_fields`](crate::MethodIr::extern_fields), which only the
    /// deobfuscation stage fills (`docs/IR.md` §1, `docs/DEOBF.md` §2).
    ExternFieldId,
    "xf"
);

#[cfg(test)]
mod tests {
    use dexrs_model::{CallSiteIdx, DexId, MethodHandleIdx};

    use super::*;

    #[test]
    fn ids_print_with_their_listing_prefix() {
        assert_eq!(BlockId(3).to_string(), "B3");
        assert_eq!(format!("{:?}", InstId(7)), "i7");
        assert_eq!(ValueId(12).to_string(), "v12");
        assert_eq!(SwitchId(0).to_string(), "sw0");
        assert_eq!(ArrayDataId(1).to_string(), "ad1");
        assert_eq!(LoopId(2).to_string(), "L2");
        assert_eq!(LocalRangeId(4).to_string(), "l4");
        assert_eq!(TextId(5).to_string(), "t5");
        assert_eq!(ExternId(6).to_string(), "x6");
        assert_eq!(ExternFieldId(7).to_string(), "xf7");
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
