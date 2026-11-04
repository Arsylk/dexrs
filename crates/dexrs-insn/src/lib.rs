//! The Dalvik instruction set as data.
//!
//! Opcode table, instruction formats, an allocation-free decoder over little-endian code
//! units in `&[u8]`, switch and array payloads, and an iterator over a code item. This
//! crate does not depend on the file format crate: it works on code units and raw table
//! indices. See `docs/ARCHITECTURE.md` §4.2.
//!
//! The crate is `no_std` and uses only `core`, which is what guarantees that nothing in
//! it allocates: an [`Insn`] is a fixed-size `Copy` value and [`decode`] is a pure
//! function over a byte slice.
//!
//! # Example
//!
//! ```
//! use dexrs_insn::{decode, CodeUnit, Opcode, RefKind};
//!
//! // invoke-virtual {v0, v1}, method@0002  (code units 0x206e 0x0002 0x0010)
//! let code = [0x6e, 0x20, 0x02, 0x00, 0x10, 0x00];
//! let insn = decode(&code, CodeUnit(0)).unwrap();
//! assert_eq!(insn.opcode(), Opcode::InvokeVirtual);
//! assert_eq!(insn.regs(), &[0, 1]);
//! assert_eq!(insn.index(), Some((RefKind::Method, 2)));
//! assert_eq!(insn.units(), 3);
//! assert_eq!(insn.to_string(), "invoke-virtual {v0, v1}, method@0002");
//! ```

#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

mod bytes;
mod display;
mod error;
mod flags;
mod format;
mod insn;
mod iter;
mod opcode;
mod payload;

pub use bytes::LeI32s;
pub use error::{Error, Result};
pub use flags::Flags;
pub use format::Format;
pub use insn::{ArgRegs, CodeUnit, Insn, MAX_INLINE_REGS, decode};
pub use iter::{Insns, insns, real_insns};
pub use opcode::{
    FILL_ARRAY_DATA_IDENT, Opcode, PACKED_SWITCH_IDENT, RefKind, SPARSE_SWITCH_IDENT,
};
pub use payload::{Elements, FillArrayData, PackedSwitch, Payload, SparseSwitch};
