//! A resumable DEFLATE/zlib decoder with the observable behaviour of zlib's `inflate()`, which
//! `java.util.zip.Inflater` exposes: input is consumed only as far as the output produced needs
//! it (`getRemaining`, `needsInput`, `getTotalIn`), the stream end is reported by the call that
//! reaches it (`finished`), and corrupt data fails with zlib's own message
//! (`DataFormatException.getMessage()`).
//!
//! `miniz_oxide` inflates whole buffers elsewhere in the crate. It reads ahead of the output it
//! returns, so a program that polls `needsInput()` or `getRemaining()` between calls would see
//! other values than on a device.

#![allow(
    clippy::indexing_slicing,
    reason = "table indices are masked or bounded by the array lengths they index"
)]

use super::zip::adler32_update;

const WINDOW: usize = 32 * 1024;
const MAX_BITS: usize = 15;
/// The order code-length code lengths are stored in (RFC 1951 §3.2.7).
const ORDER: [u8; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// A canonical Huffman decoding table indexed by the next `bits` input bits.
#[derive(Clone, Debug, Default)]
struct Huffman {
    /// `(symbol, code length)`; length 0 marks a code no symbol has.
    table: Vec<(u16, u8)>,
}

impl Huffman {
    /// Builds the table of `lens`, or `None` for the sets zlib's `inflate_table` rejects: an
    /// over-subscribed one, and an incomplete one other than a single 1-bit code (which
    /// `allow_single` permits).
    fn new(lens: &[u8], allow_single: bool) -> Option<Self> {
        let mut count = [0u16; MAX_BITS + 1];
        for &l in lens {
            count[usize::from(l)] += 1;
        }
        count[0] = 0;
        let max = (1..=MAX_BITS).rev().find(|&l| count[l] != 0).unwrap_or(0);
        if max == 0 {
            // zlib accepts an empty set. A literal or distance code read from it is invalid; a
            // code length read from it is a one-bit 0.
            let entry = (0, u8::from(!allow_single));
            return Some(Self {
                table: vec![entry; 2],
            });
        }
        let mut left: i32 = 1;
        for &n in &count[1..] {
            left = (left << 1) - i32::from(n);
            if left < 0 {
                return None;
            }
        }
        if left > 0 && !(allow_single && max == 1) {
            return None;
        }
        let mut next = [0u16; MAX_BITS + 1];
        for l in 1..MAX_BITS {
            next[l + 1] = (next[l] + count[l]) << 1;
        }
        let mut table = vec![(0u16, 0u8); 1 << max];
        for (sym, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let code = next[usize::from(l)];
            next[usize::from(l)] += 1;
            let mut i = usize::from(code.reverse_bits() >> (16 - u32::from(l)));
            while i < table.len() {
                table[i] = (sym as u16, l);
                i += 1 << l;
            }
        }
        Some(Self { table })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Head,
    DictId,
    Dict,
    Type,
    Stored,
    Copy,
    Table,
    LenLens,
    CodeLens,
    Len,
    LenExtra(u8),
    Dist,
    DistExtra(u8),
    Match,
    Lit(u8),
    Check,
    Done,
    Bad(&'static str),
}

/// How a call of [`Inflate::inflate`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// More input or output space is needed (`Z_OK`, or `Z_BUF_ERROR` without progress).
    More,
    /// The stream is complete (`Z_STREAM_END`).
    End,
    /// A preset dictionary is needed (`Z_NEED_DICT`).
    NeedDict,
}

/// What one call of [`Inflate::inflate`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Input bytes consumed.
    pub consumed: usize,
    /// Output bytes written.
    pub produced: usize,
    /// How the call ended.
    pub status: Status,
}

/// The state of one `z_stream` opened with `inflateInit2`.
#[derive(Clone, Debug)]
pub struct Inflate {
    nowrap: bool,
    mode: Mode,
    last: bool,
    hold: u64,
    bits: u32,
    /// Stored bytes left, or the length of the current match.
    length: usize,
    dist: usize,
    nlen: usize,
    ndist: usize,
    ncode: usize,
    have: usize,
    lens: [u8; 320],
    codes: Huffman,
    len_table: Huffman,
    dist_table: Huffman,
    window: Vec<u8>,
    /// The next window slot written.
    wpos: usize,
    /// Bytes written to the window, up to its size.
    whave: usize,
    /// The running Adler-32 of the output (or the dictionary id while one is needed).
    pub adler: u32,
}

impl Inflate {
    /// A fresh decoder: raw DEFLATE when `nowrap`, RFC 1950 zlib otherwise.
    #[must_use]
    pub fn new(nowrap: bool) -> Self {
        Self {
            nowrap,
            mode: if nowrap { Mode::Type } else { Mode::Head },
            last: false,
            hold: 0,
            bits: 0,
            length: 0,
            dist: 0,
            nlen: 0,
            ndist: 0,
            ncode: 0,
            have: 0,
            lens: [0; 320],
            codes: Huffman::default(),
            len_table: Huffman::default(),
            dist_table: Huffman::default(),
            window: vec![0; WINDOW],
            wpos: 0,
            whave: 0,
            adler: 1,
        }
    }

    /// `inflateSetDictionary`: whether `dict` was accepted (its Adler-32 is the one the stream
    /// asked for, or the stream is raw).
    pub fn set_dictionary(&mut self, dict: &[u8]) -> bool {
        if self.mode == Mode::Dict {
            if adler32_update(1, dict) != self.adler {
                return false;
            }
            self.mode = Mode::Type;
            self.adler = 1;
        } else if !self.nowrap {
            return false;
        }
        for &b in dict.get(dict.len().saturating_sub(WINDOW)..).unwrap_or(&[]) {
            self.push(b);
        }
        true
    }

    fn push(&mut self, b: u8) {
        self.window[self.wpos] = b;
        self.wpos = (self.wpos + 1) % WINDOW;
        self.whave = (self.whave + 1).min(WINDOW);
    }

    /// Decodes from `input` into `out` until one is exhausted or the stream ends.
    ///
    /// # Errors
    ///
    /// zlib's `msg` for corrupt data; the decoder then fails every later call the same way.
    pub fn inflate(&mut self, input: &[u8], out: &mut [u8]) -> Result<Progress, &'static str> {
        let mut pos = 0usize;
        let mut wrote = 0usize;
        let mut summed = 0usize;

        // Takes `n` bits, or leaves the state as it is when the input runs out (`NEEDBITS`).
        macro_rules! need {
            ($n:expr) => {{
                let n: u32 = $n;
                while self.bits < n {
                    let Some(&b) = input.get(pos) else {
                        break;
                    };
                    pos += 1;
                    self.hold |= u64::from(b) << self.bits;
                    self.bits += 8;
                }
                if self.bits < n {
                    break;
                }
                (self.hold & ((1u64 << n) - 1)) as usize
            }};
        }
        macro_rules! drop_bits {
            ($n:expr) => {{
                let n: u32 = $n;
                self.hold >>= n;
                self.bits -= n;
            }};
        }
        // Peeks the next symbol and its code length without consuming it.
        macro_rules! symbol {
            ($table:expr) => {{
                let mut hit = None;
                loop {
                    let table = &$table.table;
                    let (sym, len) = table[(self.hold as usize) & (table.len() - 1)];
                    if len != 0 && u32::from(len) <= self.bits {
                        hit = Some(Some((sym, len)));
                        break;
                    }
                    // Every bit an index of the table holds is known: no symbol has this code.
                    if self.bits >= table.len().trailing_zeros() && len == 0 {
                        hit = Some(None);
                        break;
                    }
                    let Some(&b) = input.get(pos) else {
                        break;
                    };
                    pos += 1;
                    self.hold |= u64::from(b) << self.bits;
                    self.bits += 8;
                }
                match hit {
                    Some(h) => h,
                    None => break,
                }
            }};
        }

        loop {
            match self.mode {
                Mode::Head => {
                    let h = need!(16);
                    if (((h & 0xff) << 8) + (h >> 8)) % 31 != 0 {
                        self.mode = Mode::Bad("incorrect header check");
                    } else if h & 0xf != 8 {
                        self.mode = Mode::Bad("unknown compression method");
                    } else if ((h >> 4) & 0xf) + 8 > 15 {
                        self.mode = Mode::Bad("invalid window size");
                    } else {
                        self.adler = 1;
                        self.mode = if h & 0x2000 == 0 {
                            Mode::Type
                        } else {
                            Mode::DictId
                        };
                        drop_bits!(16);
                    }
                }
                Mode::DictId => {
                    let id = need!(32);
                    self.adler = (id as u32).swap_bytes();
                    drop_bits!(32);
                    self.mode = Mode::Dict;
                }
                Mode::Dict => {
                    return Ok(Progress {
                        consumed: pos,
                        produced: wrote,
                        status: Status::NeedDict,
                    });
                }
                Mode::Type => {
                    if self.last {
                        drop_bits!(self.bits & 7);
                        self.mode = Mode::Check;
                        continue;
                    }
                    let h = need!(3);
                    self.last = h & 1 != 0;
                    drop_bits!(3);
                    self.mode = match h >> 1 {
                        0 => Mode::Stored,
                        1 => {
                            self.fixed_tables();
                            Mode::Len
                        }
                        2 => Mode::Table,
                        _ => Mode::Bad("invalid block type"),
                    };
                }
                Mode::Stored => {
                    drop_bits!(self.bits & 7);
                    let h = need!(32);
                    if h & 0xffff == (h >> 16) ^ 0xffff {
                        self.length = h & 0xffff;
                        drop_bits!(32);
                        self.mode = Mode::Copy;
                    } else {
                        self.mode = Mode::Bad("invalid stored block lengths");
                    }
                }
                Mode::Copy => {
                    if self.length == 0 {
                        self.mode = Mode::Type;
                        continue;
                    }
                    let n = self.length.min(input.len() - pos).min(out.len() - wrote);
                    if n == 0 {
                        break;
                    }
                    for i in 0..n {
                        let b = input[pos + i];
                        out[wrote + i] = b;
                        self.push(b);
                    }
                    pos += n;
                    wrote += n;
                    self.length -= n;
                }
                Mode::Table => {
                    let h = need!(14);
                    self.nlen = (h & 0x1f) + 257;
                    self.ndist = ((h >> 5) & 0x1f) + 1;
                    self.ncode = ((h >> 10) & 0xf) + 4;
                    drop_bits!(14);
                    self.have = 0;
                    self.lens = [0; 320];
                    self.mode = if self.nlen > 286 || self.ndist > 30 {
                        Mode::Bad("too many length or distance symbols")
                    } else {
                        Mode::LenLens
                    };
                }
                Mode::LenLens => {
                    if self.have < self.ncode {
                        let l = need!(3);
                        self.lens[usize::from(ORDER[self.have])] = l as u8;
                        drop_bits!(3);
                        self.have += 1;
                        continue;
                    }
                    match Huffman::new(&self.lens[..19], false) {
                        Some(t) => {
                            self.codes = t;
                            self.have = 0;
                            self.lens = [0; 320];
                            self.mode = Mode::CodeLens;
                        }
                        None => self.mode = Mode::Bad("invalid code lengths set"),
                    }
                }
                Mode::CodeLens => {
                    if self.have < self.nlen + self.ndist {
                        let Some((sym, len)) = symbol!(self.codes) else {
                            self.mode = Mode::Bad("invalid code lengths set");
                            continue;
                        };
                        let len = u32::from(len);
                        if sym < 16 {
                            drop_bits!(len);
                            self.lens[self.have] = sym as u8;
                            self.have += 1;
                            continue;
                        }
                        let (extra, base) = match sym {
                            16 => (2, 3),
                            17 => (3, 3),
                            _ => (7, 11),
                        };
                        let h = need!(len + extra);
                        let repeat = (h >> len) + base;
                        drop_bits!(len + extra);
                        if (sym == 16 && self.have == 0)
                            || self.have + repeat > self.nlen + self.ndist
                        {
                            self.mode = Mode::Bad("invalid bit length repeat");
                            continue;
                        }
                        let value = if sym == 16 {
                            self.lens[self.have - 1]
                        } else {
                            0
                        };
                        self.lens[self.have..self.have + repeat].fill(value);
                        self.have += repeat;
                        continue;
                    }
                    if self.lens[256] == 0 {
                        self.mode = Mode::Bad("invalid code -- missing end-of-block");
                        continue;
                    }
                    let Some(lt) = Huffman::new(&self.lens[..self.nlen], true) else {
                        self.mode = Mode::Bad("invalid literal/lengths set");
                        continue;
                    };
                    let Some(dt) =
                        Huffman::new(&self.lens[self.nlen..self.nlen + self.ndist], true)
                    else {
                        self.mode = Mode::Bad("invalid distances set");
                        continue;
                    };
                    self.len_table = lt;
                    self.dist_table = dt;
                    self.mode = Mode::Len;
                }
                Mode::Len => {
                    let Some((sym, len)) = symbol!(self.len_table) else {
                        self.mode = Mode::Bad("invalid literal/length code");
                        continue;
                    };
                    drop_bits!(u32::from(len));
                    self.mode = match sym {
                        0..=255 => Mode::Lit(sym as u8),
                        256 => Mode::Type,
                        257..=285 => {
                            let i = usize::from(sym - 257);
                            self.length = usize::from(LEN_BASE[i]);
                            Mode::LenExtra(LEN_EXTRA[i])
                        }
                        _ => Mode::Bad("invalid literal/length code"),
                    };
                }
                Mode::LenExtra(n) => {
                    self.length += need!(u32::from(n));
                    drop_bits!(u32::from(n));
                    self.mode = Mode::Dist;
                }
                Mode::Dist => {
                    let Some((sym, len)) = symbol!(self.dist_table) else {
                        self.mode = Mode::Bad("invalid distance code");
                        continue;
                    };
                    drop_bits!(u32::from(len));
                    let i = usize::from(sym);
                    self.mode = if i < DIST_BASE.len() {
                        self.dist = usize::from(DIST_BASE[i]);
                        Mode::DistExtra(DIST_EXTRA[i])
                    } else {
                        Mode::Bad("invalid distance code")
                    };
                }
                Mode::DistExtra(n) => {
                    self.dist += need!(u32::from(n));
                    drop_bits!(u32::from(n));
                    self.mode = Mode::Match;
                }
                Mode::Match => {
                    if wrote == out.len() {
                        break;
                    }
                    if self.dist > self.whave {
                        self.mode = Mode::Bad("invalid distance too far back");
                        continue;
                    }
                    let n = self.length.min(out.len() - wrote);
                    for slot in &mut out[wrote..wrote + n] {
                        let b = self.window[(self.wpos + WINDOW - self.dist) % WINDOW];
                        *slot = b;
                        self.push(b);
                    }
                    wrote += n;
                    self.length -= n;
                    if self.length == 0 {
                        self.mode = Mode::Len;
                    }
                }
                Mode::Lit(b) => {
                    let Some(slot) = out.get_mut(wrote) else {
                        break;
                    };
                    *slot = b;
                    wrote += 1;
                    self.push(b);
                    self.mode = Mode::Len;
                }
                Mode::Check => {
                    if !self.nowrap {
                        let sum = need!(32);
                        self.adler = adler32_update(self.adler, &out[summed..wrote]);
                        summed = wrote;
                        if (sum as u32).swap_bytes() != self.adler {
                            self.mode = Mode::Bad("incorrect data check");
                            continue;
                        }
                        drop_bits!(32);
                    }
                    self.mode = Mode::Done;
                }
                Mode::Done => {
                    return Ok(Progress {
                        consumed: pos,
                        produced: wrote,
                        status: Status::End,
                    });
                }
                Mode::Bad(msg) => return Err(msg),
            }
        }
        if !self.nowrap {
            self.adler = adler32_update(self.adler, &out[summed..wrote]);
        }
        Ok(Progress {
            consumed: pos,
            produced: wrote,
            status: Status::More,
        })
    }

    fn fixed_tables(&mut self) {
        let mut lens = [8u8; 288];
        lens[144..256].fill(9);
        lens[256..280].fill(7);
        // Both fixed sets are complete, so the tables always build.
        self.len_table = Huffman::new(&lens, false).unwrap_or_default();
        self.dist_table = Huffman::new(&[5u8; 32], false).unwrap_or_default();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn sample() -> (Vec<u8>, Vec<u8>) {
        let mut plain = vec![b'a'; 40];
        plain.extend(0..64u8);
        let z = miniz_oxide::deflate::compress_to_vec_zlib(&plain, 9);
        (plain, z)
    }

    #[test]
    fn resumes_byte_by_byte_and_ends_with_the_call_that_reads_the_trailer() {
        let (plain, z) = sample();
        let mut inf = Inflate::new(false);
        let mut got: Vec<u8> = Vec::new();
        let mut trailing = z.clone();
        trailing.extend([1, 2, 3]);
        let mut pos = 0;
        loop {
            let mut b = [0u8; 1];
            let p = inf.inflate(&trailing[pos..], &mut b).unwrap();
            pos += p.consumed;
            got.extend(&b[..p.produced]);
            if p.status == Status::End {
                break;
            }
            assert_eq!(p.produced, 1);
        }
        assert_eq!(got, plain);
        assert_eq!(pos, z.len(), "trailing bytes stay unread (getRemaining)");
    }

    #[test]
    fn corrupt_streams_fail_with_the_messages_of_zlib() {
        let (_, z) = sample();
        let fail = |data: &[u8], nowrap| {
            let mut inf = Inflate::new(nowrap);
            inf.inflate(data, &mut [0; 512]).unwrap_err()
        };
        assert_eq!(fail(&[0x78, 0x9d, 0, 0], false), "incorrect header check");
        assert_eq!(fail(&[0x07], true), "invalid block type");
        assert_eq!(
            fail(&[0x01, 0, 0, 0, 0], true),
            "invalid stored block lengths"
        );
        let mut bad = z.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(fail(&bad, false), "incorrect data check");
    }
}
