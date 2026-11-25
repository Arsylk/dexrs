//! Shared test support.
//!
//! Enumerates the fixtures under `fixtures/dex`, locates and reads reference
//! output under `fixtures/ref` (plain, or gzip-compressed for the `external-*`
//! set, see [`find_ref`] and [`read_ref`]), and exposes the real applications
//! named by the `DEXRS_APKS` environment variable for the env-gated
//! integration tests. Every crate iterates the same fixture set through this
//! crate.
//!
//! For the oracles of `docs/DECOMPILE.md` §13 it also finds the JDK ([`jdk`]), builds
//! `tools/javacheck` once per test process ([`javacheck`], [`javacheck_or_skip`]), compiles
//! the Java fixture sets with the fixture build's command ([`compile_java_fixture`]), reads
//! and writes the JSON the tools speak ([`JsonValue`]) and hands out scratch directories
//! ([`ScratchDir`]). It finds the inputs of the platform-matched class set of
//! `docs/DECOMPILE.md` §3 ([`jdk_ct_sym`], [`android_jar`]) and, with the `classset` feature,
//! builds that set once per test process (`platform_class_set`, `platform_class_set_or_skip`).

#![forbid(unsafe_code)]
// Test support: a missing or unreadable fixture is a test failure, so panicking with a clear
// message is the intended behaviour here.
#![allow(clippy::panic)]
// The crate's own tests assert on inputs they built themselves; unwrap and indexing are the
// intended failure mode there.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

use std::path::{Path, PathBuf};

mod classset;
mod deobf;
mod javacheck;
mod jdkhelper;
mod ktcheck;
mod timing;
/// The JSON reader and writer, which lives in `dexrs-json` (strings as UTF-16 code units).
pub use dexrs_json as json;

pub use classset::{ANDROID_PLATFORM, PLATFORM_RELEASE, android_jar, class_sets_dir, jdk_ct_sym};
#[cfg(feature = "classset")]
pub use classset::{platform_class_set, platform_class_set_or_skip};

pub use deobf::{
    DEOBF_ENCODING_OPTIONS, DEOBF_MANIFEST_COLUMNS, DEOBF_MIN_SDK, DEOBF_SETS, DeobfCompiled,
    DeobfExecOptions, DeobfExecSet, DeobfLocale, DeobfManifestRow, DeobfPattern, DeobfProbeInput,
    DeobfProbeRecord, DeobfProbeReport, DeobfProbeResult, DeobfProbeStatus, DeobfProbeTotals,
    DeobfRowKind, DeobfRowMode, DeobfRowText, DeobfSet, DeobfSkipped, DeobfStubs, DeobfVariant,
    DeobfViolation, deobf_exec, deobf_exec_input, deobf_manifest, deobf_manifest_path,
    deobf_method_source, deobf_probe, deobf_probe_records, deobf_probe_skip, deobf_sets,
    deobf_strip_comments, parse_deobf_manifest,
};
pub use javacheck::{
    Javacheck, JavacheckMode, Jdk, MIN_JDK_FEATURE, ScratchDir, ServerStats, compile_java_fixture,
    copy_tree, fixture_set_flags, fixture_src_dir, java_fixture_harness_sources,
    java_fixture_javac_args, java_fixture_sets, java_fixture_sources, javacheck, javacheck_or_skip,
    jdk, jdk_feature,
};
pub use jdkhelper::{
    JdkHelperBuild, jdkhelper, jdkhelper_dir, jdkhelper_or_skip, jdkhelper_sources,
};
pub use json::{JsonError, JsonValue, MAX_JSON_DEPTH};
pub use ktcheck::{
    KotlinClasspathEntry, KotlinToolchain, Ktcheck, KtcheckMode, compile_kotlin_fixture,
    kotlin_fixture_classpath, kotlin_fixture_classpath_entries, kotlin_fixture_kotlinc_flags,
    kotlin_fixture_plugins, kotlin_fixture_sets, kotlin_fixture_sources, kotlin_toolchain, ktcheck,
    ktcheck_or_skip, resolve_kotlin_coord,
};
pub use timing::{CpuTimer, Measured, process_cpu_time, strict_wall_clock, thread_cpu_time};

/// Absolute path of the workspace root (the directory holding `Cargo.toml`).
pub fn workspace_root() -> PathBuf {
    // CARGO_MANIFEST_DIR is crates/dexrs-testkit at compile time of this crate.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Directory holding the built fixture DEX files.
pub fn fixtures_dir() -> PathBuf {
    workspace_root().join("fixtures").join("dex")
}

/// Directory holding reference output (`dexdump`, `baksmali`) for fixtures.
pub fn refs_dir() -> PathBuf {
    workspace_root().join("fixtures").join("ref")
}

/// One built fixture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixture {
    /// File stem, e.g. `java-arith` or `java-arith.release`.
    pub name: String,
    /// Path of the `.dex` or `.apk` file.
    pub path: PathBuf,
}

impl Fixture {
    /// Reads the fixture bytes.
    pub fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.path).unwrap_or_else(|e| panic!("read {}: {e}", self.path.display()))
    }

    /// Path of the plain-text `dexdump -d -f` reference `fixtures/ref/<name>.dexdump.txt`,
    /// if one is recorded. Only that plain-text file is looked for, so this finds neither
    /// the gzipped references of the `external-*` fixtures (`<name>.dexdump.txt.gz`) nor
    /// the per-entry references of an archive. A test that must cover every fixture looks
    /// references up with [`dexdump_ref_of`](Self::dexdump_ref_of), which finds both
    /// forms, and reads them with [`read_ref`].
    pub fn dexdump_ref(&self) -> Option<PathBuf> {
        let p = refs_dir().join(format!("{}.dexdump.txt", self.name));
        p.is_file().then_some(p)
    }

    /// Directory of the `baksmali` reference output, if recorded.
    pub fn baksmali_ref(&self) -> Option<PathBuf> {
        let p = refs_dir().join(format!("{}.baksmali", self.name));
        p.is_dir().then_some(p)
    }
}

/// Every fixture under `fixtures/dex`, sorted by name. Empty if the fixtures
/// have not been built; tests that need them should call
/// [`require_fixtures`] instead so the failure is explicit.
pub fn fixtures() -> Vec<Fixture> {
    let dir = fixtures_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Fixture> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("dex" | "apk")))
        .map(|path| Fixture {
            name: path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string(),
            path,
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Like [`fixtures`] but panics with a clear message when none are built.
pub fn require_fixtures() -> Vec<Fixture> {
    let f = fixtures();
    assert!(
        !f.is_empty(),
        "no fixtures under {}; run scripts/build-fixtures.sh",
        fixtures_dir().display()
    );
    f
}

/// Fixtures whose name ends with `.dex` only (no APKs).
pub fn dex_fixtures() -> Vec<Fixture> {
    fixtures()
        .into_iter()
        .filter(|f| f.path.extension().is_some_and(|e| e == "dex"))
        .collect()
}

/// Directory holding the external fixture set (the Go `dexfile` corpus:
/// DEX 035, 037, 038, 039, 041, a version 041 container, `release`, `tiny`
/// and `multidex.apk`), with its `dexdump` oracles under `oracle/` and
/// deliberately broken files under `malformed/`.
pub fn external_dir() -> PathBuf {
    workspace_root().join("fixtures").join("external")
}

fn dex_files_in(dir: &Path) -> Vec<Fixture> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Fixture> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "dex"))
        .map(|path| Fixture {
            name: path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string(),
            path,
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Every `.dex` file directly under `fixtures/external`, sorted by name.
/// These are well-formed files of every version; `multidex.apk` is not
/// included.
pub fn external_fixtures() -> Vec<Fixture> {
    dex_files_in(&external_dir())
}

/// Every `.dex` file under `fixtures/external/malformed`, sorted by name.
/// Opening or verifying each of them must fail without panicking.
pub fn malformed_fixtures() -> Vec<Fixture> {
    dex_files_in(&external_dir().join("malformed"))
}

impl Fixture {
    /// Path of the `dexdump -f` reference output (header fields and class
    /// listing), if recorded under `fixtures/ref` or the external oracles.
    pub fn dexdump_header_ref(&self) -> Option<PathBuf> {
        let name = format!("{}.dexdump-f.txt", self.name);
        [
            refs_dir().join(&name),
            external_dir().join("oracle").join(&name),
        ]
        .into_iter()
        .find(|p| p.is_file())
    }
}

/// A deterministic `xorshift64*` generator for property sweeps and
/// mutation plans. No external crates, no global state.
#[derive(Debug, Clone)]
pub struct XorShift64(u64);

impl XorShift64 {
    /// A generator seeded with `seed` (a zero seed is replaced by a fixed
    /// constant, since the all-zero state never changes).
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// The next 32 random bits.
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// A value in `0..n`, or 0 when `n` is 0.
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

/// One mutation of a byte string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mutation {
    /// Flip bit `bit` of byte `byte`.
    BitFlip {
        /// Index of the byte.
        byte: usize,
        /// Bit number, 0 to 7.
        bit: u8,
    },
    /// Keep only the first `len` bytes.
    Truncate {
        /// The new length.
        len: usize,
    },
}

impl Mutation {
    /// The mutated copy of `bytes`.
    pub fn apply(&self, bytes: &[u8]) -> Vec<u8> {
        match *self {
            Self::BitFlip { byte, bit } => {
                let mut out = bytes.to_vec();
                if let Some(b) = out.get_mut(byte) {
                    *b ^= 1 << bit;
                }
                out
            }
            Self::Truncate { len } => bytes.get(..len).unwrap_or(bytes).to_vec(),
        }
    }
}

impl std::fmt::Display for Mutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BitFlip { byte, bit } => write!(f, "flip bit {bit} of byte {byte:#x}"),
            Self::Truncate { len } => write!(f, "truncate to {len} bytes"),
        }
    }
}

/// A deterministic plan of `bit_flips` single-bit flips and `truncations`
/// truncations for an input of `len` bytes, seeded from `len`. An empty
/// input yields an empty plan.
pub fn mutation_plan(len: usize, bit_flips: usize, truncations: usize) -> Vec<Mutation> {
    if len == 0 {
        return Vec::new();
    }
    let mut rng = XorShift64::new(len as u64);
    let mut plan = Vec::with_capacity(bit_flips + truncations);
    for _ in 0..bit_flips {
        let byte = rng.below(len);
        let bit = (rng.next_u32() % 8) as u8;
        plan.push(Mutation::BitFlip { byte, bit });
    }
    for _ in 0..truncations {
        plan.push(Mutation::Truncate {
            len: rng.below(len),
        });
    }
    plan
}

/// The mutated copies of `bytes` described by [`mutation_plan`]. Each copy
/// is as large as the input, so prefer iterating the plan and applying one
/// mutation at a time for large inputs.
pub fn mutations(bytes: &[u8], bit_flips: usize, truncations: usize) -> Vec<Vec<u8>> {
    mutation_plan(bytes.len(), bit_flips, truncations)
        .iter()
        .map(|m| m.apply(bytes))
        .collect()
}

/// Real applications named by `DEXRS_APKS` (colon separated), for tests
/// marked `#[ignore]` and run by `scripts/check.sh --apk`.
pub fn real_apks() -> Vec<PathBuf> {
    std::env::var("DEXRS_APKS")
        .map(|v| {
            v.split(':')
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

/// A gzip reader (RFC 1952) over `miniz_oxide`'s raw inflater, for the
/// gzip-compressed references of the `external-*` fixtures.
pub mod gzip {
    use std::sync::OnceLock;

    /// The bound [`read_ref`](crate::read_ref) and [`gunzip`] put on the inflated size of
    /// a reference: far more than any reference needs, far less than a decompression bomb
    /// would take.
    pub const GUNZIP_LIMIT: usize = 1 << 30;

    /// Why a gzip file could not be inflated. Every offset is a byte position in the compressed
    /// input.
    #[derive(Debug, Clone, PartialEq, Eq)]
    #[non_exhaustive]
    pub enum Error {
        /// The input ends at `at`, inside the member that starts at `member`.
        Truncated {
            /// Where the member starts.
            member: usize,
            /// Where more bytes were needed.
            at: usize,
        },
        /// The member at `at` does not start with the gzip magic `1f 8b`.
        BadMagic {
            /// Where the member starts.
            at: usize,
            /// The two bytes found there.
            found: [u8; 2],
        },
        /// The member at `at` declares a compression method other than deflate (8).
        UnsupportedMethod {
            /// Where the method byte is.
            at: usize,
            /// The method found.
            method: u8,
        },
        /// The member at `at` sets one of the reserved flag bits 5 to 7, which RFC 1952
        /// requires a reader to reject.
        ReservedFlags {
            /// Where the flag byte is.
            at: usize,
            /// The flag byte.
            flags: u8,
        },
        /// The header CRC-16 (`FHCRC`) at `at` does not match the header before it.
        HeaderCrc {
            /// Where the stored CRC-16 is.
            at: usize,
            /// The stored value.
            stored: u16,
            /// The low 16 bits of the CRC-32 of the header.
            computed: u16,
        },
        /// The deflate stream that starts at `at` is not valid deflate data.
        BadDeflate {
            /// Where the deflate stream starts.
            at: usize,
        },
        /// The CRC-32 in the trailer at `at` differs from the CRC-32 of the inflated data.
        Crc {
            /// Where the stored CRC-32 is.
            at: usize,
            /// The stored value.
            stored: u32,
            /// The CRC-32 of the inflated member.
            computed: u32,
        },
        /// The ISIZE in the trailer at `at` differs from the inflated length modulo 2^32.
        Size {
            /// Where the stored ISIZE is.
            at: usize,
            /// The stored value.
            stored: u32,
            /// The inflated length of the member modulo 2^32.
            computed: u32,
        },
        /// The inflated data would exceed `limit` bytes.
        TooLarge {
            /// The bound that was reached.
            limit: usize,
        },
    }

    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match *self {
                Self::Truncated { member, at } => {
                    write!(f, "gzip member at {member:#x} is truncated at {at:#x}")
                }
                Self::BadMagic { at, found } => write!(
                    f,
                    "no gzip member at {at:#x}: found {:02x} {:02x} instead of 1f 8b",
                    found[0], found[1]
                ),
                Self::UnsupportedMethod { at, method } => {
                    write!(
                        f,
                        "compression method {method} at {at:#x} is not deflate (8)"
                    )
                }
                Self::ReservedFlags { at, flags } => {
                    write!(f, "gzip flags {flags:#04x} at {at:#x} set reserved bits")
                }
                Self::HeaderCrc {
                    at,
                    stored,
                    computed,
                } => write!(
                    f,
                    "gzip header CRC-16 at {at:#x} is {stored:#06x}, the header has {computed:#06x}"
                ),
                Self::BadDeflate { at } => {
                    write!(f, "invalid deflate data in the stream at {at:#x}")
                }
                Self::Crc {
                    at,
                    stored,
                    computed,
                } => write!(
                    f,
                    "gzip CRC-32 at {at:#x} is {stored:#010x}, the data has {computed:#010x}"
                ),
                Self::Size {
                    at,
                    stored,
                    computed,
                } => write!(
                    f,
                    "gzip ISIZE at {at:#x} is {stored}, the data has {computed} bytes (mod 2^32)"
                ),
                Self::TooLarge { limit } => write!(f, "inflated data exceeds {limit} bytes"),
            }
        }
    }

    impl std::error::Error for Error {}

    /// Result alias of this crate.
    pub type Result<T> = std::result::Result<T, Error>;

    /// gzip header flag: the payload is probably text (advisory, ignored).
    const FTEXT: u8 = 0x01;
    /// gzip header flag: a CRC-16 of the header precedes the deflate stream.
    const FHCRC: u8 = 0x02;
    /// gzip header flag: an extra field (`XLEN` and `XLEN` bytes) follows the fixed header.
    const FEXTRA: u8 = 0x04;
    /// gzip header flag: a zero-terminated original file name follows.
    const FNAME: u8 = 0x08;
    /// gzip header flag: a zero-terminated comment follows.
    const FCOMMENT: u8 = 0x10;
    /// The flag bits RFC 1952 reserves.
    const FRESERVED: u8 = !(FTEXT | FHCRC | FEXTRA | FNAME | FCOMMENT);

    /// Inflates a gzip file (RFC 1952): one member, or several concatenated, each checked
    /// against its trailer. The header flags `FEXTRA`, `FNAME`, `FCOMMENT` and `FHCRC` are
    /// honoured (the header CRC is verified), reserved flags are rejected, and the CRC-32 and
    /// ISIZE of every member must match its inflated data. The output is bounded by
    /// [`GUNZIP_LIMIT`].
    pub fn gunzip(data: &[u8]) -> Result<Vec<u8>> {
        gunzip_with_limit(data, GUNZIP_LIMIT)
    }

    /// Like [`gunzip`], with the inflated data bounded by `limit` bytes.
    pub fn gunzip_with_limit(data: &[u8], limit: usize) -> Result<Vec<u8>> {
        let (mut out, len) = inflate_members(data, limit)?;
        out.truncate(len);
        Ok(out)
    }

    /// Inflates every member of `data` into one buffer, and returns the buffer and the
    /// length of the inflated data at its start. The buffer only grows: the space one
    /// member leaves unfilled is where the next one writes, and it is trimmed only by the
    /// caller, so however many members there are, every byte of it is zero-filled once
    /// and the work stays linear in the input and the output.
    fn inflate_members(data: &[u8], limit: usize) -> Result<(Vec<u8>, usize)> {
        let mut out = Vec::new();
        let (mut at, mut len) = (0, 0);
        loop {
            (at, len) = gunzip_member(data, at, limit, &mut out, len)?;
            if at >= data.len() {
                return Ok((out, len));
            }
        }
    }

    /// Inflates the member that starts at `member` into `out` from position `start`, and
    /// returns where the next member would start and where its inflated data ends.
    fn gunzip_member(
        data: &[u8],
        member: usize,
        limit: usize,
        out: &mut Vec<u8>,
        start: usize,
    ) -> Result<(usize, usize)> {
        let truncated = Error::Truncated {
            member,
            at: data.len(),
        };
        let fixed = data
            .get(member..)
            .and_then(<[u8]>::first_chunk::<10>)
            .ok_or(truncated.clone())?;
        let [id1, id2, method, flags, ..] = *fixed;
        if [id1, id2] != [0x1f, 0x8b] {
            return Err(Error::BadMagic {
                at: member,
                found: [id1, id2],
            });
        }
        if method != 8 {
            return Err(Error::UnsupportedMethod {
                at: member + 2,
                method,
            });
        }
        if flags & FRESERVED != 0 {
            return Err(Error::ReservedFlags {
                at: member + 3,
                flags,
            });
        }
        let mut pos = member + fixed.len();
        if flags & FEXTRA != 0 {
            let xlen = data
                .get(pos..)
                .and_then(<[u8]>::first_chunk::<2>)
                .ok_or(truncated.clone())?;
            pos = pos
                .checked_add(2 + usize::from(u16::from_le_bytes(*xlen)))
                .filter(|&end| end <= data.len())
                .ok_or(truncated.clone())?;
        }
        for flag in [FNAME, FCOMMENT] {
            if flags & flag != 0 {
                let nul = data
                    .get(pos..)
                    .and_then(|rest| rest.iter().position(|&b| b == 0))
                    .ok_or(truncated.clone())?;
                pos += nul + 1;
            }
        }
        if flags & FHCRC != 0 {
            let stored = data
                .get(pos..)
                .and_then(<[u8]>::first_chunk::<2>)
                .map(|b| u16::from_le_bytes(*b))
                .ok_or(truncated.clone())?;
            let computed = crc32(data.get(member..pos).unwrap_or_default()) as u16;
            if stored != computed {
                return Err(Error::HeaderCrc {
                    at: pos,
                    stored,
                    computed,
                });
            }
            pos += 2;
        }
        let (consumed, produced) = inflate_into(data, pos, member, limit, out, start)?;
        pos += consumed;
        let end = start + produced;
        let trailer = data
            .get(pos..)
            .and_then(<[u8]>::first_chunk::<8>)
            .ok_or(truncated)?;
        let [c0, c1, c2, c3, s0, s1, s2, s3] = *trailer;
        let inflated = out.get(start..end).unwrap_or_default();
        let (stored, computed) = (u32::from_le_bytes([c0, c1, c2, c3]), crc32(inflated));
        if stored != computed {
            return Err(Error::Crc {
                at: pos,
                stored,
                computed,
            });
        }
        // ISIZE is the length modulo 2^32.
        let (stored, computed) = (u32::from_le_bytes([s0, s1, s2, s3]), inflated.len() as u32);
        if stored != computed {
            return Err(Error::Size {
                at: pos + 4,
                stored,
                computed,
            });
        }
        Ok((pos + trailer.len(), end))
    }

    /// Inflates the raw deflate stream at `at` (part of the member at `member`) into `out`
    /// from position `base`, keeping `out` within `limit` bytes, and returns how many input
    /// bytes the stream took and how many bytes it inflated to. `out` keeps whatever length
    /// it reached; the bytes past the inflated ones are free space for the next member.
    fn inflate_into(
        data: &[u8],
        at: usize,
        member: usize,
        limit: usize,
        out: &mut Vec<u8>,
        base: usize,
    ) -> Result<(usize, usize)> {
        use miniz_oxide::inflate::TINFLStatus;
        use miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        use miniz_oxide::inflate::core::{DecompressorOxide, decompress};

        let input = data.get(at..).unwrap_or_default();
        // Without free space, room for four times the rest of the input to begin with, and
        // twice the buffer whenever it is full, so the buffer is zero-filled a bounded
        // number of times over, whatever the number of members.
        if out.len() <= base {
            let want = input.len().saturating_mul(4).max(1 << 16);
            out.resize(base.saturating_add(want).min(limit).max(base), 0);
        }
        // The member's output starts a window of its own, so a back reference cannot reach
        // into the data of an earlier member.
        let mut inflater = Box::<DecompressorOxide>::default();
        let (mut used, mut written) = (0usize, 0usize);
        loop {
            let (status, consumed, produced) = decompress(
                &mut inflater,
                input.get(used..).unwrap_or_default(),
                out.get_mut(base..).unwrap_or_default(),
                written,
                TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
            );
            used += consumed;
            written += produced;
            match status {
                TINFLStatus::Done => return Ok((used, written)),
                TINFLStatus::HasMoreOutput if out.len() < limit => {
                    let grown = out.len().saturating_mul(2).max(1 << 16).min(limit);
                    out.resize(grown, 0);
                }
                TINFLStatus::HasMoreOutput => return Err(Error::TooLarge { limit }),
                TINFLStatus::FailedCannotMakeProgress | TINFLStatus::NeedsMoreInput => {
                    return Err(Error::Truncated {
                        member,
                        at: data.len(),
                    });
                }
                _ => return Err(Error::BadDeflate { at }),
            }
        }
    }

    /// The CRC-32 of ISO 3309 / ITU-T V.42 that gzip and ZIP use (reflected polynomial
    /// `0xEDB88320`).
    fn crc32(data: &[u8]) -> u32 {
        static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
        let table = TABLE.get_or_init(|| {
            std::array::from_fn(|i| {
                (0..8).fold(i as u32, |c, _| {
                    if c & 1 == 0 {
                        c >> 1
                    } else {
                        0xEDB8_8320 ^ (c >> 1)
                    }
                })
            })
        });
        !data.iter().fold(!0u32, |crc, &b| {
            let slot = table.get(usize::from(crc as u8 ^ b)).copied().unwrap_or(0);
            slot ^ (crc >> 8)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// One gzip member holding `payload`, with the optional header fields `flags` asks for.
        fn member(payload: &[u8], flags: u8, extra: &[u8], name: &[u8], comment: &[u8]) -> Vec<u8> {
            let mut m = vec![0x1f, 0x8b, 8, flags, 0, 0, 0, 0, 2, 3];
            if flags & FEXTRA != 0 {
                m.extend_from_slice(&u16::try_from(extra.len()).unwrap().to_le_bytes());
                m.extend_from_slice(extra);
            }
            if flags & FNAME != 0 {
                m.extend_from_slice(name);
                m.push(0);
            }
            if flags & FCOMMENT != 0 {
                m.extend_from_slice(comment);
                m.push(0);
            }
            if flags & FHCRC != 0 {
                let crc = crc32(&m) as u16;
                m.extend_from_slice(&crc.to_le_bytes());
            }
            m.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(payload, 9));
            m.extend_from_slice(&crc32(payload).to_le_bytes());
            m.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
            m
        }

        fn sample() -> Vec<u8> {
            (0..20_000u32)
                .flat_map(|i| (i % 251).to_le_bytes())
                .collect()
        }

        #[test]
        fn crc32_check_value() {
            assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
            assert_eq!(crc32(b""), 0);
        }

        #[test]
        fn gunzip_reads_a_plain_member() {
            let payload = sample();
            assert_eq!(
                gunzip(&member(&payload, 0, b"", b"", b"")).unwrap(),
                payload
            );
            assert_eq!(gunzip(&member(b"", 0, b"", b"", b"")).unwrap(), b"");
        }

        #[test]
        fn gunzip_honours_every_header_flag() {
            let payload = sample();
            let all = FTEXT | FHCRC | FEXTRA | FNAME | FCOMMENT;
            let gz = member(&payload, all, b"AB\x02\x00xy", b"name.txt", b"a comment");
            assert_eq!(gunzip(&gz).unwrap(), payload);
            for flags in [FEXTRA, FNAME, FCOMMENT, FHCRC, FNAME | FHCRC] {
                let gz = member(b"hello", flags, b"", b"n", b"c");
                assert_eq!(gunzip(&gz).unwrap(), b"hello", "flags {flags:#x}");
            }
        }

        #[test]
        fn gunzip_checks_the_header_crc() {
            let mut gz = member(b"hello", FNAME | FHCRC, b"", b"n", b"");
            // The CRC-16 follows the 10-byte header and the name "n\0".
            gz[12] ^= 0xff;
            assert!(matches!(gunzip(&gz), Err(Error::HeaderCrc { at: 12, .. })));
        }

        #[test]
        fn gunzip_checks_crc32_and_isize() {
            let gz = member(b"hello world", 0, b"", b"", b"");
            let n = gz.len();
            let mut bad_crc = gz.clone();
            bad_crc[n - 8] ^= 1;
            assert!(
                matches!(gunzip(&bad_crc), Err(Error::Crc { .. })),
                "{bad_crc:?}"
            );
            let mut bad_size = gz.clone();
            bad_size[n - 4] ^= 1;
            assert_eq!(
                gunzip(&bad_size),
                Err(Error::Size {
                    at: n - 4,
                    stored: 10,
                    computed: 11
                })
            );
        }

        #[test]
        fn gunzip_rejects_bad_headers() {
            let gz = member(b"x", 0, b"", b"", b"");
            let mut magic = gz.clone();
            magic[1] = 0x8c;
            assert_eq!(
                gunzip(&magic),
                Err(Error::BadMagic {
                    at: 0,
                    found: [0x1f, 0x8c]
                })
            );
            let mut method = gz.clone();
            method[2] = 7;
            assert_eq!(
                gunzip(&method),
                Err(Error::UnsupportedMethod { at: 2, method: 7 })
            );
            let mut reserved = gz.clone();
            reserved[3] = 0x20;
            assert_eq!(
                gunzip(&reserved),
                Err(Error::ReservedFlags { at: 3, flags: 0x20 })
            );
            let mut deflate = gz;
            deflate[10] = 0xff;
            assert_eq!(gunzip(&deflate), Err(Error::BadDeflate { at: 10 }));
        }

        #[test]
        fn every_truncation_is_an_error() {
            let all = FHCRC | FEXTRA | FNAME | FCOMMENT;
            let gz = member(&sample(), all, b"ext", b"name", b"comment");
            for len in 0..gz.len() {
                let err = gunzip(&gz[..len]).unwrap_err();
                assert!(
                    matches!(err, Error::Truncated { member: 0, .. }),
                    "length {len}: {err}"
                );
            }
        }

        #[test]
        fn gunzip_reads_concatenated_members_and_rejects_trailing_bytes() {
            let mut gz = member(b"first ", FNAME, b"", b"a", b"");
            gz.extend(member(b"second", 0, b"", b"", b""));
            assert_eq!(gunzip(&gz).unwrap(), b"first second");
            let mut junk = gz.clone();
            junk.extend_from_slice(b"\0\0");
            assert!(matches!(gunzip(&junk), Err(Error::Truncated { .. })));
            let mut junk = gz;
            junk.extend_from_slice(&[0u8; 12]);
            let at = junk.len() - 12;
            assert_eq!(gunzip(&junk), Err(Error::BadMagic { at, found: [0, 0] }));
        }

        #[test]
        fn many_members_inflate_in_linear_space_and_time() {
            // Each member writes where the earlier ones stopped, into space they left
            // unfilled, and the buffer only grows, so it is zero-filled once: its final size
            // bounds the work, and it stays linear in the input and the output however many
            // members there are. (Sizing each member's space from the rest of the input, and
            // trimming it after the member, made this quadratic in the member count.)
            let text = b"0123456789abcdef0123456789";
            for (n, flags) in [(1, 0), (2, FNAME), (4_000, 0), (4_000, FHCRC | FCOMMENT)] {
                let gz = member(text, flags, b"", b"name", b"comment").repeat(n);
                let (buffer, len) = inflate_members(&gz, GUNZIP_LIMIT).unwrap();
                assert_eq!(len, text.len() * n);
                assert_eq!(&buffer[..len], text.repeat(n));
                assert!(
                    buffer.len() <= 2 * len + 4 * gz.len() + (1 << 16),
                    "{n} members: {} bytes in, {len} out, a buffer of {}",
                    gz.len(),
                    buffer.len()
                );
                assert_eq!(gunzip(&gz).unwrap(), text.repeat(n));
            }
            // Members that outgrow the buffer partway through, the second starting in the
            // space the first left free.
            let big = sample();
            let mut gz = member(&big, 0, b"", b"", b"");
            gz.extend(member(&big, 0, b"", b"", b""));
            gz.extend(member(b"tail", 0, b"", b"", b""));
            let mut expected = big.repeat(2);
            expected.extend_from_slice(b"tail");
            assert_eq!(gunzip(&gz).unwrap(), expected);
            let limit = expected.len();
            assert_eq!(gunzip_with_limit(&gz, limit).unwrap(), expected);
            assert_eq!(
                gunzip_with_limit(&gz, limit - 1),
                Err(Error::TooLarge { limit: limit - 1 })
            );
        }

        #[test]
        fn gunzip_enforces_the_limit() {
            let payload = vec![7u8; 300_000];
            let gz = member(&payload, 0, b"", b"", b"");
            assert_eq!(
                gunzip_with_limit(&gz, 299_999),
                Err(Error::TooLarge { limit: 299_999 })
            );
            assert_eq!(gunzip_with_limit(&gz, 300_000).unwrap(), payload);
            assert_eq!(
                gunzip_with_limit(&member(b"", 0, b"", b"", b""), 0).unwrap(),
                b""
            );
        }

        #[test]
        fn error_messages_name_the_offset() {
            assert_eq!(
                Error::Truncated { member: 0, at: 16 }.to_string(),
                "gzip member at 0x0 is truncated at 0x10"
            );
            assert_eq!(
                Error::BadMagic {
                    at: 4,
                    found: [0x50, 0x4b]
                }
                .to_string(),
                "no gzip member at 0x4: found 50 4b instead of 1f 8b"
            );
        }
    }
}

pub use gzip::{GUNZIP_LIMIT, gunzip, gunzip_with_limit};

/// The reference `fixtures/ref/<stem><suffix>` when it is recorded as plain text, else
/// its gzip-compressed form `<stem><suffix>.gz` (the convention of the `external-*`
/// fixtures) when that is recorded, else `None`.
pub fn find_ref(stem: &str, suffix: &str) -> Option<PathBuf> {
    let plain = refs_dir().join(format!("{stem}{suffix}"));
    if plain.is_file() {
        return Some(plain);
    }
    let gz = refs_dir().join(format!("{stem}{suffix}.gz"));
    gz.is_file().then_some(gz)
}

/// The contents of a reference file: its bytes, inflated with [`gunzip`] when the name
/// ends in `.gz`. Panics with the path and the reason when the file cannot be read or
/// inflated.
pub fn read_ref(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    if path.extension().is_some_and(|e| e == "gz") {
        gunzip(&bytes).unwrap_or_else(|e| panic!("inflate {}: {e}", path.display()))
    } else {
        bytes
    }
}

impl Fixture {
    /// Whether the fixture is an archive (`.apk`) rather than a DEX file.
    pub fn is_archive(&self) -> bool {
        self.path.extension().is_some_and(|e| e == "apk")
    }

    /// The name the references of one DEX file of this fixture are recorded under: the
    /// fixture name for a DEX file (`entry` is then ignored), and `<name>.<path>` for the
    /// archive entry `entry`, where `<path>` is the entry's whole name without its `.dex`
    /// suffix and with every `/` replaced by `.`. So `classes2.dex` of
    /// `external-multidex.apk` is `external-multidex.classes2`, and the entries
    /// `base/dex/classes.dex` and `feature/dex/classes.dex` of an archive with no
    /// top-level DEX file have names of their own. `scripts/build-fixtures.sh` records the
    /// references under the same names.
    pub fn entry_ref_name(&self, entry: &str) -> String {
        if !self.is_archive() {
            return self.name.clone();
        }
        let stem = entry.strip_suffix(".dex").unwrap_or(entry);
        format!("{}.{}", self.name, stem.replace('/', "."))
    }

    /// The `dexdump -d -f` reference of the DEX file `entry` of this fixture (named as
    /// [`entry_ref_name`](Self::entry_ref_name) says), plain or gzipped.
    pub fn dexdump_ref_of(&self, entry: &str) -> Option<PathBuf> {
        find_ref(&self.entry_ref_name(entry), ".dexdump.txt")
    }

    /// The listing of the Go reference dumper `tools/refdump` for the whole fixture
    /// (`<name>.refdump.txt`, gzipped for the `external-*` set), if recorded.
    pub fn refdump_ref(&self) -> Option<PathBuf> {
        find_ref(&self.name, ".refdump.txt")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_found_plain_or_gzipped() {
        let plain = find_ref("java-arith", ".dexdump.txt").expect("java-arith dexdump reference");
        assert_eq!(plain.extension().unwrap(), "txt");
        assert_eq!(read_ref(&plain), std::fs::read(&plain).unwrap());
        let gz = find_ref("external-tiny", ".dexdump.txt").expect("external-tiny reference");
        assert_eq!(gz.extension().unwrap(), "gz");
        let text = read_ref(&gz);
        assert!(
            text.starts_with(b"Processing 'fixtures/dex/external-tiny.dex'...\n"),
            "{}",
            String::from_utf8_lossy(&text[..80.min(text.len())])
        );
        assert!(find_ref("no-such-fixture", ".dexdump.txt").is_none());
    }

    #[test]
    fn archive_entries_have_their_own_reference_names() {
        let apk = fixtures()
            .into_iter()
            .find(|f| f.name == "external-multidex")
            .expect("external-multidex fixture");
        assert!(apk.is_archive());
        assert_eq!(
            apk.entry_ref_name("classes2.dex"),
            "external-multidex.classes2"
        );
        assert_eq!(
            apk.entry_ref_name("classes.dex"),
            "external-multidex.classes"
        );
        // Entries in subdirectories, as dexrs-container takes them from an archive without
        // a top-level DEX file, keep their directories apart.
        assert_eq!(
            apk.entry_ref_name("base/dex/classes.dex"),
            "external-multidex.base.dex.classes"
        );
        assert_eq!(
            apk.entry_ref_name("feature/dex/classes2.dex"),
            "external-multidex.feature.dex.classes2"
        );
        assert!(apk.dexdump_ref_of("classes.dex").is_some());
        assert!(apk.dexdump_ref_of("classes2.dex").is_some());
        let dex = fixtures()
            .into_iter()
            .find(|f| f.name == "java-arith")
            .expect("java-arith fixture");
        assert!(!dex.is_archive());
        assert_eq!(dex.entry_ref_name("java-arith.dex"), "java-arith");
        assert_eq!(dex.dexdump_ref_of("ignored"), dex.dexdump_ref());
    }

    #[test]
    fn dexdump_ref_finds_plain_text_only() {
        // Every DEX fixture has a dexdump reference that dexdump_ref_of finds, plain or
        // gzipped; dexdump_ref finds it only when it is plain text, and then the same file.
        let mut gzipped = Vec::new();
        for f in fixtures() {
            if f.is_archive() {
                assert_eq!(f.dexdump_ref(), None, "{}", f.name);
                continue;
            }
            let any = f
                .dexdump_ref_of("")
                .unwrap_or_else(|| panic!("{}: no dexdump reference", f.name));
            if let Some(plain) = f.dexdump_ref() {
                assert_eq!(plain, any);
            } else {
                assert_eq!(any.extension().unwrap(), "gz", "{}", f.name);
                gzipped.push(f.name);
            }
        }
        assert!(
            gzipped.iter().any(|n| n == "external-v035") && gzipped.len() >= 8,
            "{gzipped:?}"
        );
    }

    #[test]
    fn workspace_root_has_manifest() {
        assert!(workspace_root().join("Cargo.toml").is_file());
    }

    #[test]
    fn xorshift_is_deterministic() {
        let mut a = XorShift64::new(42);
        let mut b = XorShift64::new(42);
        let xs: Vec<u64> = (0..8).map(|_| a.next_u64()).collect();
        let ys: Vec<u64> = (0..8).map(|_| b.next_u64()).collect();
        assert_eq!(xs, ys);
        assert!(xs.windows(2).any(|w| w[0] != w[1]));
        let mut z = XorShift64::new(0);
        assert_ne!(z.next_u64(), 0);
        assert_eq!(z.below(0), 0);
        for _ in 0..100 {
            assert!(z.below(5) < 5);
        }
    }

    #[test]
    fn mutation_plan_is_deterministic_and_in_range() {
        let plan = mutation_plan(100, 10, 5);
        assert_eq!(plan, mutation_plan(100, 10, 5));
        assert_eq!(plan.len(), 15);
        for m in &plan[..10] {
            match m {
                Mutation::BitFlip { byte, bit } => assert!(*byte < 100 && *bit < 8),
                Mutation::Truncate { .. } => panic!("bit flips come first"),
            }
        }
        for m in &plan[10..] {
            match m {
                Mutation::Truncate { len } => assert!(*len < 100),
                Mutation::BitFlip { .. } => panic!("truncations come last"),
            }
        }
        assert!(mutation_plan(0, 10, 10).is_empty());
        assert_ne!(mutation_plan(100, 10, 5), mutation_plan(101, 10, 5));

        let bytes: Vec<u8> = (0..100).collect();
        let flipped = Mutation::BitFlip { byte: 3, bit: 7 }.apply(&bytes);
        assert_eq!(flipped.len(), 100);
        assert_eq!(flipped[3], 3 ^ 0x80);
        assert_eq!(
            flipped.iter().zip(&bytes).filter(|(a, b)| a != b).count(),
            1
        );
        assert_eq!(Mutation::Truncate { len: 7 }.apply(&bytes), &bytes[..7]);
        assert_eq!(Mutation::Truncate { len: 700 }.apply(&bytes), bytes);
        assert_eq!(Mutation::BitFlip { byte: 700, bit: 0 }.apply(&bytes), bytes);
        assert_eq!(mutations(&bytes, 3, 2).len(), 5);
        assert_eq!(
            Mutation::BitFlip { byte: 16, bit: 2 }.to_string(),
            "flip bit 2 of byte 0x10"
        );
        assert_eq!(
            Mutation::Truncate { len: 9 }.to_string(),
            "truncate to 9 bytes"
        );
    }

    #[test]
    fn external_fixtures_are_found() {
        let ext = external_fixtures();
        assert!(ext.iter().any(|f| f.name == "v035"), "{ext:?}");
        assert!(ext.iter().any(|f| f.name == "container041"));
        assert!(ext.iter().all(|f| f.path.is_file()));
        assert!(!ext.iter().any(|f| f.name == "multidex"));
        let bad = malformed_fixtures();
        assert!(bad.iter().any(|f| f.name == "empty"), "{bad:?}");
        assert!(bad.iter().all(|f| f.path.is_file()));
        let tiny = ext.iter().find(|f| f.name == "tiny").expect("tiny fixture");
        assert!(tiny.dexdump_header_ref().is_some_and(|p| p.is_file()));
        assert_eq!(tiny.bytes().len(), 1072);
    }
}
