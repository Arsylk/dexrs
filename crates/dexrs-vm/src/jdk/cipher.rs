//! Pure-Rust symmetric ciphers behind the sandbox's `javax.crypto.Cipher` and `Mac`: AES, DES,
//! `DESede` and RC4 with the ECB, CBC, CTR, CFB, OFB and GCM modes, and HMAC over
//! [`super::digest`]. The buffering follows the providers Android installs (Conscrypt over
//! `BoringSSL`'s EVP, and Bouncy Castle), so that every `update` returns what it returns there.

#![allow(
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    reason = "S-box and round-key indices are masked, block slices have the block's length"
)]

use super::digest::digest;
use crate::value::DigestAlg;

// ---------------------------------------------------------------------------
// AES (FIPS 197)
// ---------------------------------------------------------------------------

const fn xtime(x: u8) -> u8 {
    (x << 1) ^ (((x >> 7) & 1) * 0x1b)
}

const fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0;
    while b != 0 {
        if b & 1 != 0 {
            r ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    r
}

const fn aes_boxes() -> ([u8; 256], [u8; 256]) {
    let mut sbox = [0u8; 256];
    let mut inv = [0u8; 256];
    // `p` walks the multiplicative group by 3, `q` its inverses.
    let (mut p, mut q) = (1u8, 1u8);
    loop {
        p ^= xtime(p);
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        let s = x ^ 0x63;
        sbox[p as usize] = s;
        inv[s as usize] = p;
        if p == 1 {
            break;
        }
    }
    sbox[0] = 0x63;
    inv[0x63] = 0;
    (sbox, inv)
}

const BOXES: ([u8; 256], [u8; 256]) = aes_boxes();
static SBOX: [u8; 256] = BOXES.0;
static INV_SBOX: [u8; 256] = BOXES.1;

const fn round_table(encrypt: bool) -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = if encrypt {
            let s = BOXES.0[i];
            u32::from_be_bytes([gmul(s, 2), s, s, gmul(s, 3)])
        } else {
            let s = BOXES.1[i];
            u32::from_be_bytes([gmul(s, 14), gmul(s, 9), gmul(s, 13), gmul(s, 11)])
        };
        i += 1;
    }
    t
}

static TE: [u32; 256] = round_table(true);
static TD: [u32; 256] = round_table(false);

fn sub_word(w: u32) -> u32 {
    u32::from_be_bytes(w.to_be_bytes().map(|b| SBOX[usize::from(b)]))
}

#[derive(Clone, Debug)]
struct Aes {
    enc: Vec<[u32; 4]>,
    dec: Vec<[u32; 4]>,
}

impl Aes {
    fn new(key: &[u8]) -> Option<Self> {
        let nk = match key.len() {
            16 => 4,
            24 => 6,
            32 => 8,
            _ => return None,
        };
        let rounds = nk + 6;
        let mut w: Vec<u32> = key
            .chunks_exact(4)
            .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let mut rcon = 1u8;
        for i in nk..4 * (rounds + 1) {
            let mut t = w[i - 1];
            if i % nk == 0 {
                t = sub_word(t.rotate_left(8)) ^ (u32::from(rcon) << 24);
                rcon = xtime(rcon);
            } else if nk > 6 && i % nk == 4 {
                t = sub_word(t);
            }
            w.push(w[i - nk] ^ t);
        }
        let enc: Vec<[u32; 4]> = w
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        // The equivalent inverse cipher: reversed keys, the inner ones through InvMixColumns.
        let dec = enc
            .iter()
            .rev()
            .enumerate()
            .map(|(r, rk)| {
                if r == 0 || r == rounds {
                    return *rk;
                }
                rk.map(|word| {
                    let [a, b, c, d] = word.to_be_bytes().map(|b| SBOX[usize::from(b)]);
                    TD[usize::from(a)]
                        ^ TD[usize::from(b)].rotate_right(8)
                        ^ TD[usize::from(c)].rotate_right(16)
                        ^ TD[usize::from(d)].rotate_right(24)
                })
            })
            .collect();
        Some(Self { enc, dec })
    }

    fn run(keys: &[[u32; 4]], table: &[u32; 256], sbox: &[u8; 256], step: usize, block: &mut [u8]) {
        let mut s = [0u32; 4];
        for (i, slot) in s.iter_mut().enumerate() {
            let c = &block[4 * i..4 * i + 4];
            *slot = u32::from_be_bytes([c[0], c[1], c[2], c[3]]) ^ keys[0][i];
        }
        let last = keys.len() - 1;
        // `step` picks the column each shifted row comes from: +1 encrypting, +3 decrypting.
        let byte = |s: &[u32; 4], i: usize, row: usize| {
            usize::from(s[(i + row * step) % 4].to_be_bytes()[row])
        };
        for rk in &keys[1..last] {
            let mut t = [0u32; 4];
            for (i, slot) in t.iter_mut().enumerate() {
                *slot = table[byte(&s, i, 0)]
                    ^ table[byte(&s, i, 1)].rotate_right(8)
                    ^ table[byte(&s, i, 2)].rotate_right(16)
                    ^ table[byte(&s, i, 3)].rotate_right(24)
                    ^ rk[i];
            }
            s = t;
        }
        for i in 0..4 {
            let w = u32::from_be_bytes([
                sbox[byte(&s, i, 0)],
                sbox[byte(&s, i, 1)],
                sbox[byte(&s, i, 2)],
                sbox[byte(&s, i, 3)],
            ]) ^ keys[last][i];
            block[4 * i..4 * i + 4].copy_from_slice(&w.to_be_bytes());
        }
    }
}

// ---------------------------------------------------------------------------
// DES (FIPS 46-3)
// ---------------------------------------------------------------------------

const IP: [u8; 64] = [
    58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6,
    64, 56, 48, 40, 32, 24, 16, 8, 57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61,
    53, 45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
];
const FP: [u8; 64] = [
    40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30,
    37, 5, 45, 13, 53, 21, 61, 29, 36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27,
    34, 2, 42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
];
const P: [u8; 32] = [
    16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19,
    13, 30, 6, 22, 11, 4, 25,
];
const PC1: [u8; 56] = [
    57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60,
    52, 44, 36, 63, 55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29,
    21, 13, 5, 28, 20, 12, 4,
];
const PC2: [u8; 48] = [
    14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2, 41, 52,
    31, 37, 47, 55, 30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
];
const SHIFTS: [u8; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const S: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9,
        1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10, 1,
        13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

/// Picks the 1-based, most-significant-first bits `table` names out of the `width`-bit `v`.
const fn permute(v: u64, width: u32, table: &[u8]) -> u64 {
    let mut out = 0;
    let mut i = 0;
    while i < table.len() {
        out = (out << 1) | ((v >> (width - table[i] as u32)) & 1);
        i += 1;
    }
    out
}

/// The S-boxes with the permutation P applied to their outputs.
const fn sp_boxes() -> [[u32; 64]; 8] {
    let mut sp = [[0u32; 64]; 8];
    let mut b = 0;
    while b < 8 {
        let mut x = 0;
        while x < 64 {
            let row = ((x >> 4) & 2) | (x & 1);
            let col = (x >> 1) & 15;
            let v = S[b][row * 16 + col] as u64;
            sp[b][x] = permute(v << (28 - 4 * b), 32, &P) as u32;
            x += 1;
        }
        b += 1;
    }
    sp
}

static SP: [[u32; 64]; 8] = sp_boxes();

fn des_schedule(key: &[u8]) -> [u64; 16] {
    let k = key.iter().fold(0u64, |a, &b| (a << 8) | u64::from(b));
    let cd = permute(k, 64, &PC1);
    let rot = |v: u32, n: u8| ((v << n) | (v >> (28 - n))) & 0x0fff_ffff;
    let (mut c, mut d) = ((cd >> 28) as u32, (cd & 0x0fff_ffff) as u32);
    SHIFTS.map(|n| {
        c = rot(c, n);
        d = rot(d, n);
        permute((u64::from(c) << 28) | u64::from(d), 56, &PC2)
    })
}

fn des_block(keys: &[u64; 16], decrypt: bool, block: &mut [u8]) {
    let v = block.iter().fold(0u64, |a, &b| (a << 8) | u64::from(b));
    let v = permute(v, 64, &IP);
    let (mut l, mut r) = ((v >> 32) as u32, v as u32);
    for i in 0..16 {
        let k = keys[if decrypt { 15 - i } else { i }];
        // The expansion E: six bits around every nibble of `r`.
        let wide = (u64::from(r) << 33) | (u64::from(r) << 1) | (u64::from(r) >> 31);
        let mut f = 0;
        for (b, sp) in SP.iter().enumerate() {
            let e = (wide >> (28 - 4 * b)) as usize & 0x3f;
            f ^= sp[e ^ ((k >> (42 - 6 * b)) as usize & 0x3f)];
        }
        (l, r) = (r, l ^ f);
    }
    let out = permute((u64::from(r) << 32) | u64::from(l), 64, &FP);
    block.copy_from_slice(&out.to_be_bytes());
}

// ---------------------------------------------------------------------------
// Block ciphers and modes
// ---------------------------------------------------------------------------

/// A block cipher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockAlg {
    /// AES with a 16, 24 or 32 byte key.
    Aes,
    /// DES with an 8 byte key (parity bits ignored).
    Des,
    /// Two- or three-key triple DES (16 or 24 bytes).
    DesEde,
}

impl BlockAlg {
    /// The block length in bytes.
    #[must_use]
    pub const fn block(self) -> usize {
        match self {
            Self::Aes => 16,
            Self::Des | Self::DesEde => 8,
        }
    }
}

#[derive(Clone, Debug)]
enum Keys {
    Aes(Aes),
    Des(Box<[u64; 16]>),
    DesEde(Box<[[u64; 16]; 3]>),
}

impl Keys {
    fn new(alg: BlockAlg, key: &[u8]) -> Option<Self> {
        Some(match (alg, key.len()) {
            (BlockAlg::Aes, _) => Self::Aes(Aes::new(key)?),
            (BlockAlg::Des, 8) => Self::Des(Box::new(des_schedule(key))),
            (BlockAlg::DesEde, 16) => {
                let k1 = des_schedule(&key[..8]);
                Self::DesEde(Box::new([k1, des_schedule(&key[8..]), k1]))
            }
            (BlockAlg::DesEde, 24) => Self::DesEde(Box::new([
                des_schedule(&key[..8]),
                des_schedule(&key[8..16]),
                des_schedule(&key[16..]),
            ])),
            _ => return None,
        })
    }

    fn encrypt(&self, block: &mut [u8]) {
        match self {
            Self::Aes(a) => Aes::run(&a.enc, &TE, &SBOX, 1, block),
            Self::Des(k) => des_block(k, false, block),
            Self::DesEde(k) => {
                des_block(&k[0], false, block);
                des_block(&k[1], true, block);
                des_block(&k[2], false, block);
            }
        }
    }

    fn decrypt(&self, block: &mut [u8]) {
        match self {
            Self::Aes(a) => Aes::run(&a.dec, &TD, &INV_SBOX, 3, block),
            Self::Des(k) => des_block(k, true, block),
            Self::DesEde(k) => {
                des_block(&k[2], true, block);
                des_block(&k[1], false, block);
                des_block(&k[0], true, block);
            }
        }
    }
}

/// A mode of operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Electronic codebook.
    Ecb,
    /// Cipher block chaining.
    Cbc,
    /// Counter, big-endian over the whole block.
    Ctr,
    /// Cipher feedback over whole blocks.
    Cfb,
    /// Output feedback.
    Ofb,
    /// Galois/counter.
    Gcm,
}

impl Mode {
    /// Whether the output length equals the input length at every step.
    const fn is_stream(self) -> bool {
        matches!(self, Self::Ctr | Self::Cfb | Self::Ofb)
    }
}

/// Why a `doFinal` failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinalError {
    /// `BadPaddingException`.
    BadPadding,
    /// `IllegalBlockSizeException`: the data is no multiple of the block length and no padding
    /// was asked for.
    NotAligned,
    /// `IllegalBlockSizeException`: padded ciphertext of a wrong length.
    WrongFinalLength,
    /// `AEADBadTagException`.
    BadTag,
}

/// One initialised block cipher operation.
#[derive(Clone, Debug)]
pub struct BlockCipher {
    alg: BlockAlg,
    mode: Mode,
    encrypt: bool,
    padding: bool,
    keys: Keys,
    iv: Vec<u8>,
    tag_len: usize,
    chain: Vec<u8>,
    /// Bytes of `chain`'s keystream already used (the stream modes).
    used: usize,
    /// Input held back: a partial block, the last block of a padded decryption, or all of a
    /// GCM message.
    buf: Vec<u8>,
    aad: Vec<u8>,
    fed: bool,
}

impl BlockCipher {
    /// The operation, or `None` when the key length is not one of `alg`'s. `iv` has the block's
    /// length (any but 0 for GCM, none for ECB); `tag_len` is GCM's, in bytes.
    #[must_use]
    pub fn new(
        alg: BlockAlg,
        mode: Mode,
        padding: bool,
        encrypt: bool,
        key: &[u8],
        iv: &[u8],
        tag_len: usize,
    ) -> Option<Self> {
        let keys = Keys::new(alg, key)?;
        let mut c = Self {
            alg,
            mode,
            encrypt,
            padding: padding && matches!(mode, Mode::Ecb | Mode::Cbc),
            keys,
            iv: iv.to_vec(),
            tag_len,
            chain: Vec::new(),
            used: 0,
            buf: Vec::new(),
            aad: Vec::new(),
            fed: false,
        };
        c.reset();
        Some(c)
    }

    /// Back to the state after initialisation.
    pub fn reset(&mut self) {
        self.chain.clone_from(&self.iv);
        self.used = self.alg.block();
        self.buf.clear();
        self.aad.clear();
        self.fed = false;
    }

    /// The initialisation vector.
    #[must_use]
    pub fn iv(&self) -> &[u8] {
        &self.iv
    }

    /// Input held back so far.
    #[must_use]
    pub fn buffered(&self) -> usize {
        if self.mode.is_stream() {
            0
        } else {
            self.buf.len()
        }
    }

    /// `updateAAD`.
    pub fn update_aad(&mut self, data: &[u8]) {
        self.aad.extend_from_slice(data);
    }

    fn stream(&mut self, data: &[u8]) -> Vec<u8> {
        let bs = self.alg.block();
        let mut out = Vec::with_capacity(data.len());
        for &b in data {
            if self.used == bs {
                if self.mode == Mode::Ctr {
                    // `buf` holds the keystream block, `chain` the next counter.
                    self.buf.clone_from(&self.chain);
                    self.keys.encrypt(&mut self.buf);
                    increment(&mut self.chain);
                } else {
                    self.keys.encrypt(&mut self.chain);
                }
                self.used = 0;
            }
            let ks = if self.mode == Mode::Ctr {
                self.buf[self.used]
            } else {
                self.chain[self.used]
            };
            let o = b ^ ks;
            if self.mode == Mode::Cfb {
                self.chain[self.used] = if self.encrypt { o } else { b };
            }
            self.used += 1;
            out.push(o);
        }
        out
    }

    fn blocks(&mut self, data: &mut [u8]) {
        for block in data.chunks_exact_mut(self.alg.block()) {
            match (self.mode, self.encrypt) {
                (Mode::Cbc, true) => {
                    xor(block, &self.chain);
                    self.keys.encrypt(block);
                    self.chain.copy_from_slice(block);
                }
                (Mode::Cbc, false) => {
                    let next = block.to_vec();
                    self.keys.decrypt(block);
                    xor(block, &self.chain);
                    self.chain = next;
                }
                (_, true) => self.keys.encrypt(block),
                (_, false) => self.keys.decrypt(block),
            }
        }
    }

    /// The output `update(data)` gives now.
    pub fn update(&mut self, data: &[u8]) -> Vec<u8> {
        self.fed |= !data.is_empty();
        if self.mode.is_stream() {
            return self.stream(data);
        }
        self.buf.extend_from_slice(data);
        if self.mode == Mode::Gcm {
            return Vec::new();
        }
        let bs = self.alg.block();
        // A padded decryption keeps its last block for `finish`.
        let ready = if self.padding && !self.encrypt {
            self.buf.len().saturating_sub(1) / bs * bs
        } else {
            self.buf.len() / bs * bs
        };
        let mut out: Vec<u8> = self.buf.drain(..ready).collect();
        self.blocks(&mut out);
        out
    }

    /// The output of `doFinal(data)`; the operation then starts over with the same IV.
    ///
    /// # Errors
    ///
    /// What the held-back input violates.
    pub fn finish(&mut self, data: &[u8]) -> Result<Vec<u8>, FinalError> {
        let mut out = self.update(data);
        let tail = self.finish_tail();
        self.reset();
        out.extend(tail?);
        Ok(out)
    }

    fn finish_tail(&mut self) -> Result<Vec<u8>, FinalError> {
        if self.mode.is_stream() {
            return Ok(Vec::new());
        }
        if self.mode == Mode::Gcm {
            return self.gcm();
        }
        let bs = self.alg.block();
        let mut rest = std::mem::take(&mut self.buf);
        if !self.padding {
            return if rest.is_empty() {
                Ok(rest)
            } else {
                Err(FinalError::NotAligned)
            };
        }
        if self.encrypt {
            let n = bs - rest.len();
            rest.resize(bs, n as u8);
            self.blocks(&mut rest);
            return Ok(rest);
        }
        if !self.fed {
            return Ok(rest);
        }
        if rest.len() != bs {
            return Err(FinalError::WrongFinalLength);
        }
        self.blocks(&mut rest);
        let n = usize::from(rest[bs - 1]);
        if n == 0 || n > bs || rest[bs - n..].iter().any(|&b| usize::from(b) != n) {
            return Err(FinalError::BadPadding);
        }
        rest.truncate(bs - n);
        Ok(rest)
    }

    fn gcm(&mut self) -> Result<Vec<u8>, FinalError> {
        let mut data = std::mem::take(&mut self.buf);
        let mut h = [0u8; 16];
        self.keys.encrypt(&mut h);
        let h = u128::from_be_bytes(h);
        let mut j0 = [0u8; 16];
        if self.iv.len() == 12 {
            j0[..12].copy_from_slice(&self.iv);
            j0[15] = 1;
        } else {
            j0 = ghash(h, &[], &self.iv).to_be_bytes();
        }
        let tag = if self.encrypt {
            Vec::new()
        } else {
            if data.len() < self.tag_len {
                return Err(FinalError::BadTag);
            }
            data.split_off(data.len() - self.tag_len)
        };
        let auth = (!self.encrypt).then(|| ghash(h, &self.aad, &data));
        let mut ctr = j0;
        for chunk in data.chunks_mut(16) {
            let n = u32::from_be_bytes([ctr[12], ctr[13], ctr[14], ctr[15]]).wrapping_add(1);
            ctr[12..].copy_from_slice(&n.to_be_bytes());
            let mut ks = ctr;
            self.keys.encrypt(&mut ks);
            xor(chunk, &ks);
        }
        let auth = auth.unwrap_or_else(|| ghash(h, &self.aad, &data));
        self.keys.encrypt(&mut j0);
        let full = (auth ^ u128::from_be_bytes(j0)).to_be_bytes();
        if self.encrypt {
            data.extend_from_slice(&full[..self.tag_len]);
        } else if tag != full[..self.tag_len] {
            return Err(FinalError::BadTag);
        }
        Ok(data)
    }
}

fn xor(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d ^= s;
    }
}

fn increment(counter: &mut [u8]) {
    for b in counter.iter_mut().rev() {
        *b = b.wrapping_add(1);
        if *b != 0 {
            break;
        }
    }
}

/// GHASH of NIST SP 800-38D with the length block.
fn ghash(h: u128, aad: &[u8], data: &[u8]) -> u128 {
    let mul = |x: u128| {
        let (mut z, mut v) = (0u128, h);
        for i in (0..128).rev() {
            if (x >> i) & 1 != 0 {
                z ^= v;
            }
            v = (v >> 1) ^ ((v & 1) * (0xe1 << 120));
        }
        z
    };
    let mut y = 0;
    for part in [aad, data] {
        for chunk in part.chunks(16) {
            let mut b = [0u8; 16];
            b[..chunk.len()].copy_from_slice(chunk);
            y = mul(y ^ u128::from_be_bytes(b));
        }
    }
    let bits = |n: usize| (n as u128) * 8;
    mul(y ^ ((bits(aad.len()) << 64) | bits(data.len())))
}

// ---------------------------------------------------------------------------
// RC4 and HMAC
// ---------------------------------------------------------------------------

/// An RC4 keystream.
#[derive(Clone, Debug)]
pub struct Rc4 {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    /// The keystream of `key` (1 to 256 bytes).
    #[must_use]
    pub fn new(key: &[u8]) -> Option<Self> {
        if key.is_empty() || key.len() > 256 {
            return None;
        }
        let mut s = [0u8; 256];
        for (i, b) in s.iter_mut().enumerate() {
            *b = i as u8;
        }
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, usize::from(j));
        }
        Some(Self { s, i: 0, j: 0 })
    }

    /// `data` under the next bytes of the keystream.
    pub fn apply(&mut self, data: &[u8]) -> Vec<u8> {
        data.iter()
            .map(|&b| {
                self.i = self.i.wrapping_add(1);
                let x = self.s[usize::from(self.i)];
                self.j = self.j.wrapping_add(x);
                let y = self.s[usize::from(self.j)];
                self.s.swap(usize::from(self.i), usize::from(self.j));
                b ^ self.s[usize::from(x.wrapping_add(y))]
            })
            .collect()
    }
}

/// The input block length of `alg` in HMAC.
#[must_use]
pub const fn hmac_block(alg: DigestAlg) -> usize {
    match alg {
        DigestAlg::Md5 | DigestAlg::Sha1 | DigestAlg::Sha224 | DigestAlg::Sha256 => 64,
        DigestAlg::Sha384 | DigestAlg::Sha512 | DigestAlg::Sha512_224 | DigestAlg::Sha512_256 => {
            128
        }
    }
}

/// HMAC (RFC 2104) of `data`.
#[must_use]
pub fn hmac(alg: DigestAlg, key: &[u8], data: &[u8]) -> Vec<u8> {
    let bs = hmac_block(alg);
    let mut k = if key.len() > bs {
        digest(alg, key)
    } else {
        key.to_vec()
    };
    k.resize(bs, 0);
    let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(data);
    let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    outer.extend(digest(alg, &inner));
    digest(alg, &outer)
}

/// PBKDF2 (RFC 8018 §5.2) with HMAC-`alg`.
#[must_use]
pub fn pbkdf2(alg: DigestAlg, password: &[u8], salt: &[u8], rounds: u32, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut index = 1u32;
    while out.len() < len {
        let mut msg = salt.to_vec();
        msg.extend(index.to_be_bytes());
        let mut u = hmac(alg, password, &msg);
        let mut t = u.clone();
        for _ in 1..rounds {
            u = hmac(alg, password, &u);
            xor(&mut t, &u);
        }
        out.extend(t);
        index += 1;
    }
    out.truncate(len);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn block_ciphers_and_modes_match_the_official_vectors() {
        // FIPS 197 C.1-C.3, FIPS 81, and SP 800-38A F.2/F.5 (the first two blocks).
        let ecb = |alg, key: &str, pt: &str, ct: &str| {
            let run = |enc, data: &str| {
                BlockCipher::new(alg, Mode::Ecb, false, enc, &hex(key), &[], 0)
                    .unwrap()
                    .finish(&hex(data))
                    .unwrap()
            };
            assert_eq!(run(true, pt), hex(ct));
            assert_eq!(run(false, ct), hex(pt));
        };
        let key = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
        let pt = "00112233445566778899aabbccddeeff";
        ecb(
            BlockAlg::Aes,
            &key[..32],
            pt,
            "69c4e0d86a7b0430d8cdb78070b4c55a",
        );
        ecb(
            BlockAlg::Aes,
            &key[..48],
            pt,
            "dda97ca4864cdfe06eaf70a0ec0d7191",
        );
        ecb(BlockAlg::Aes, key, pt, "8ea2b7ca516745bfeafc49904b496089");
        ecb(
            BlockAlg::Des,
            "133457799bbcdff1",
            "0123456789abcdef",
            "85e813540f0ab405",
        );
        let k = hex("2b7e151628aed2a6abf7158809cf4f3c");
        let two = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        let iv = hex("000102030405060708090a0b0c0d0e0f");
        let ctr = hex("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff");
        for (mode, iv, ct) in [
            (
                Mode::Cbc,
                &iv,
                "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2",
            ),
            (
                Mode::Cfb,
                &iv,
                "3b3fd92eb72dad20333449f8e83cfb4ac8a64537a0b3a93fcde3cdad9f1ce58b",
            ),
            (
                Mode::Ofb,
                &iv,
                "3b3fd92eb72dad20333449f8e83cfb4a7789508d16918f03f53c52dac54ed825",
            ),
            (
                Mode::Ctr,
                &ctr,
                "874d6191b620e3261bef6864990db6ce9806f66b7970fdff8617187bb9fffdff",
            ),
        ] {
            for (enc, from, to) in [(true, &two, &hex(ct)), (false, &hex(ct), &two)] {
                let mut c = BlockCipher::new(BlockAlg::Aes, mode, false, enc, &k, iv, 0).unwrap();
                // Uneven chunks: the chaining state carries across calls.
                let mut out = c.update(&from[..5]);
                out.extend(c.finish(&from[5..]).unwrap());
                assert_eq!(&out, to, "{mode:?} {enc}");
            }
        }
    }

    #[test]
    fn gcm_authenticates_and_a_padded_decryption_keeps_its_last_block() {
        // Test case 4 of the GCM specification.
        let key = hex("feffe9928665731c6d6a8f9467308308");
        let iv = hex("cafebabefacedbaddecaf888");
        let aad = hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
        let pt = hex(
            "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
        );
        let ct = hex(
            "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e0915bc94fbc3221a5db94fae95ae7121a47",
        );
        let run = |enc, data: &[u8]| {
            let mut c =
                BlockCipher::new(BlockAlg::Aes, Mode::Gcm, false, enc, &key, &iv, 16).unwrap();
            c.update_aad(&aad);
            c.finish(data)
        };
        assert_eq!(run(true, &pt).unwrap(), ct);
        assert_eq!(run(false, &ct).unwrap(), pt);
        let mut forged = ct;
        forged[0] ^= 1;
        assert_eq!(run(false, &forged), Err(FinalError::BadTag));

        let cbc =
            |enc| BlockCipher::new(BlockAlg::Aes, Mode::Cbc, true, enc, &key, &[7; 16], 0).unwrap();
        let sealed = cbc(true).finish(&[17; 16]).unwrap();
        assert_eq!(sealed.len(), 32);
        let mut dec = cbc(false);
        assert_eq!(dec.update(&sealed[..16]).len(), 0);
        assert_eq!(dec.finish(&sealed[16..]).unwrap(), [17; 16]);
        assert_eq!(
            cbc(false).finish(&sealed[..16]),
            Err(FinalError::BadPadding)
        );
        assert_eq!(
            cbc(false).finish(&[0; 3]),
            Err(FinalError::WrongFinalLength)
        );
    }

    #[test]
    fn rc4_hmac_and_pbkdf2_match_their_rfcs() {
        assert_eq!(
            Rc4::new(b"Key").unwrap().apply(b"Plaintext"),
            hex("bbf316e8d940af0ad3")
        );
        assert_eq!(
            hmac(DigestAlg::Md5, b"Jefe", b"what do ya want for nothing?"),
            hex("750c783e6ab0b503eaa86e310a5db738")
        );
        assert_eq!(
            pbkdf2(DigestAlg::Sha1, b"password", b"salt", 2, 20),
            hex("ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957")
        );
    }
}
