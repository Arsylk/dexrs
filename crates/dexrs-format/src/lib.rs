//! Zero-copy reader for the DEX file format.
//!
//! `Dex<'a>` borrows a byte slice and exposes every table and item of the
//! format lazily and with bounds checks. See `docs/ARCHITECTURE.md` §4.1 for
//! the module layout this crate follows.

#![forbid(unsafe_code)]
