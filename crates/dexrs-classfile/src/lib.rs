//! JVM class-file declarations reader: constant pool, members, signatures, attributes
//!
//! The contract is `docs/DECOMPILE.md` §3. A leaf crate: zero copy, no dependencies.

#![forbid(unsafe_code)]
