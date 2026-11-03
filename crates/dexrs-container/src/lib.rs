//! Input artifacts: a DEX file, an APK, or a v041 container.
//!
//! Owns the bytes (a `Vec<u8>` or a memory map), enumerates the DEX entries
//! inside an APK in `classes.dex, classes2.dex, ...` order, and hashes the
//! artifact for cache keys. The memory-map call is the only `unsafe` block in
//! the workspace. See `docs/ARCHITECTURE.md` §4.3.

// `unsafe_code` is denied workspace-wide; this crate re-enables it for the
// single mmap function, which documents its safety argument inline.
#![allow(unsafe_code)]
