//! Shared by the differential tests of the decoder: opening fixtures through
//! `dexrs-container`, text helpers for byte-exact listings, and the dex-rs side
//! of the `tools/refdump` listing format.

// Every test binary compiles this module and each uses a different part of it.
#![allow(dead_code)]

pub mod dexdump;
pub mod refdump;

use std::path::Path;

use dexrs_container::Artifact;

/// Opens a fixture or application through `dexrs-container`, panicking with the path on
/// failure.
pub fn open_artifact(path: &Path) -> Artifact {
    Artifact::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The lines of `text` split at `\n`, without the empty piece after a final newline.
pub fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let body = text.strip_suffix(b"\n").unwrap_or(text);
    // An empty text has no lines; splitting it would yield one empty piece.
    body.split(|&b| b == b'\n')
        .skip(usize::from(text.is_empty()))
}

/// Bytes shown in a message: printable ASCII as it is, everything else escaped.
pub fn show(bytes: &[u8]) -> String {
    bytes.escape_ascii().to_string()
}

/// Appends `v` in decimal.
pub fn put_u64(out: &mut Vec<u8>, mut v: u64) {
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[i..]);
}

/// Appends `v` in decimal with a leading `-` when it is negative.
pub fn put_i64(out: &mut Vec<u8>, v: i64) {
    if v < 0 {
        out.push(b'-');
    }
    put_u64(out, v.unsigned_abs());
}

/// Appends `v` as lower-case hex, zero-padded to at least `width` digits.
pub fn put_hex(out: &mut Vec<u8>, v: u64, width: usize) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut digits = [0u8; 16];
    let mut i = digits.len();
    let mut rest = v;
    loop {
        i -= 1;
        digits[i] = HEX[(rest & 0xf) as usize];
        rest >>= 4;
        if rest == 0 {
            break;
        }
    }
    for _ in (digits.len() - i)..width {
        out.push(b'0');
    }
    out.extend_from_slice(&digits[i..]);
}
