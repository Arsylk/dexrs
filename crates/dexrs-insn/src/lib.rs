//! The Dalvik instruction set as data.
//!
//! Opcode table, instruction formats, an allocation-free decoder over
//! little-endian code units in `&[u8]`, switch and array payloads, and an iterator over a
//! code item. This crate does not depend on the file format crate: it works
//! on code units and raw table indices. See `docs/ARCHITECTURE.md` §4.2.

#![forbid(unsafe_code)]
