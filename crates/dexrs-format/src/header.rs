//! `header_item`, version detection and version 041 containers.
//!
//! A version 041 file is a *container*: one or more logical DEX files, each
//! with its own header, laid end to end. Every offset in a logical file is
//! relative to the start of the container, never to its header, and a
//! logical file may reference data that lies in a later logical file (that
//! is how they share strings). [`container_sections`] finds the logical
//! files; [`Dex::open_at`](crate::Dex::open_at) opens one of them over the
//! whole container.

use std::fmt;
use std::ops::Range;

use crate::bytes::{Cursor, array, off};
use crate::error::{Error, Result};
use crate::ids::{Offset, TableKind};

/// The first four bytes of every DEX file.
pub const MAGIC_PREFIX: [u8; 4] = *b"dex\n";
/// The little-endian `endian_tag`.
pub const ENDIAN_CONSTANT: u32 = 0x1234_5678;
/// The big-endian `endian_tag`; such files are not supported.
pub const REVERSE_ENDIAN_CONSTANT: u32 = 0x7856_3412;
/// `header_size` of versions 035 to 040.
pub const HEADER_SIZE: u32 = 0x70;
/// `header_size` of version 041, which adds `container_size` and
/// `header_offset`.
pub const HEADER_SIZE_V041: u32 = 0x78;

/// A DEX format version, as spelled in the magic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Version {
    /// `035`: the original format.
    V035,
    /// `037`: default and static interface methods.
    V037,
    /// `038`: method handles, call sites, `invoke-polymorphic` and
    /// `invoke-custom`.
    V038,
    /// `039`: `const-method-handle`, `const-method-type`, hiddenapi flags.
    V039,
    /// `040`: relaxed member-name rules.
    V040,
    /// `041`: containers of several logical files.
    V041,
}

impl Version {
    /// Every supported version, oldest first.
    pub const ALL: [Self; 6] = [
        Self::V035,
        Self::V037,
        Self::V038,
        Self::V039,
        Self::V040,
        Self::V041,
    ];

    /// The version named by three ASCII digits, if supported.
    #[must_use]
    pub const fn from_digits(d: [u8; 3]) -> Option<Self> {
        match &d {
            b"035" => Some(Self::V035),
            b"037" => Some(Self::V037),
            b"038" => Some(Self::V038),
            b"039" => Some(Self::V039),
            b"040" => Some(Self::V040),
            b"041" => Some(Self::V041),
            _ => None,
        }
    }

    /// The three digits of the magic.
    #[must_use]
    pub const fn digits(self) -> [u8; 3] {
        match self {
            Self::V035 => *b"035",
            Self::V037 => *b"037",
            Self::V038 => *b"038",
            Self::V039 => *b"039",
            Self::V040 => *b"040",
            Self::V041 => *b"041",
        }
    }

    /// The version as text, e.g. `"035"`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V035 => "035",
            Self::V037 => "037",
            Self::V038 => "038",
            Self::V039 => "039",
            Self::V040 => "040",
            Self::V041 => "041",
        }
    }

    /// The version as a number, e.g. `35`.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::V035 => 35,
            Self::V037 => 37,
            Self::V038 => 38,
            Self::V039 => 39,
            Self::V040 => 40,
            Self::V041 => 41,
        }
    }

    /// The `header_size` this version requires.
    #[must_use]
    pub const fn header_size(self) -> u32 {
        match self {
            Self::V041 => HEADER_SIZE_V041,
            _ => HEADER_SIZE,
        }
    }

    /// Whether files of this version are containers with `container_size`
    /// and `header_offset` fields.
    #[must_use]
    pub const fn is_container(self) -> bool {
        matches!(self, Self::V041)
    }

    /// Whether `method_handles` and `call_site_ids` may appear (038+).
    #[must_use]
    pub const fn supports_method_handles(self) -> bool {
        self.number() >= 38
    }

    /// Whether a `hiddenapi_class_data_item` may appear (039+).
    #[must_use]
    pub const fn supports_hiddenapi(self) -> bool {
        self.number() >= 39
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The `header_item`, with every field as a typed value.
///
/// `container_size` and `header_offset` exist in the file only for version
/// 041; for earlier versions they are synthesized as `file_size` and `0`, so
/// that callers can treat every file as a container of one logical file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// The eight magic bytes.
    pub magic: [u8; 8],
    /// The version named by the magic.
    pub version: Version,
    /// Adler-32 of everything after this field.
    pub checksum: u32,
    /// SHA-1 of everything after this field.
    pub signature: [u8; 20],
    /// Size of the logical file in bytes.
    pub file_size: u32,
    /// Size of this header: `0x70`, or `0x78` for version 041.
    pub header_size: u32,
    /// Endianness marker; always [`ENDIAN_CONSTANT`] once parsed.
    pub endian_tag: u32,
    /// Size of the link section, or 0.
    pub link_size: u32,
    /// Offset of the link section, or 0.
    pub link_off: Offset,
    /// Offset of the `map_list`.
    pub map_off: Offset,
    /// Number of `string_ids`.
    pub string_ids_size: u32,
    /// Offset of `string_ids`, or 0 when empty.
    pub string_ids_off: Offset,
    /// Number of `type_ids` (at most 65535).
    pub type_ids_size: u32,
    /// Offset of `type_ids`, or 0 when empty.
    pub type_ids_off: Offset,
    /// Number of `proto_ids` (at most 65535).
    pub proto_ids_size: u32,
    /// Offset of `proto_ids`, or 0 when empty.
    pub proto_ids_off: Offset,
    /// Number of `field_ids`.
    pub field_ids_size: u32,
    /// Offset of `field_ids`, or 0 when empty.
    pub field_ids_off: Offset,
    /// Number of `method_ids`.
    pub method_ids_size: u32,
    /// Offset of `method_ids`, or 0 when empty.
    pub method_ids_off: Offset,
    /// Number of `class_defs`.
    pub class_defs_size: u32,
    /// Offset of `class_defs`, or 0 when empty.
    pub class_defs_off: Offset,
    /// Size of the data section (unused, 0, in version 041).
    pub data_size: u32,
    /// Offset of the data section (unused, 0, in version 041).
    pub data_off: Offset,
    /// Size of the whole container (version 041), else `file_size`.
    pub container_size: u32,
    /// Offset of this header in the container (version 041), else 0.
    pub header_offset: Offset,
}

impl Header {
    /// Parses and validates the header at `at` in `bytes`.
    ///
    /// Checks the magic, the version, `header_size`, `endian_tag`, that
    /// `file_size` covers the header and fits the input, and for version 041
    /// that `header_offset` equals `at` and `container_size` fits the input
    /// and covers the logical file. A pre-041 header is only accepted at
    /// `at == 0`, because its offsets are relative to the header.
    pub fn parse(bytes: &[u8], at: usize) -> Result<Self> {
        let magic = *array::<8>(bytes, at)?;
        if magic[..4] != MAGIC_PREFIX
            || magic[7] != 0
            || !magic[4..7].iter().all(u8::is_ascii_digit)
        {
            return Err(Error::BadMagic { found: magic });
        }
        let digits = [magic[4], magic[5], magic[6]];
        let version =
            Version::from_digits(digits).ok_or(Error::UnsupportedVersion { found: digits })?;
        // Bounds-check the whole header once; the cursor reads cannot fail after this.
        crate::bytes::slice(bytes, at, version.header_size() as usize)?;

        let mut c = Cursor::new(bytes, at + 8);
        let checksum = c.u32()?;
        let signature = *c.array::<20>()?;
        let file_size = c.u32()?;
        let header_size = c.u32()?;
        let endian_tag = c.u32()?;
        if header_size != version.header_size() {
            return Err(Error::BadHeaderSize {
                found: header_size,
                expected: version.header_size(),
            });
        }
        if endian_tag != ENDIAN_CONSTANT {
            return Err(Error::BadEndianTag { found: endian_tag });
        }
        let available = bytes.len() - at;
        if file_size < header_size || file_size as usize > available {
            return Err(Error::BadFileSize {
                file_size,
                available,
            });
        }
        let link_size = c.u32()?;
        let link_off = Offset(c.u32()?);
        let map_off = Offset(c.u32()?);
        let string_ids_size = c.u32()?;
        let string_ids_off = Offset(c.u32()?);
        let type_ids_size = c.u32()?;
        let type_ids_off = Offset(c.u32()?);
        let proto_ids_size = c.u32()?;
        let proto_ids_off = Offset(c.u32()?);
        let field_ids_size = c.u32()?;
        let field_ids_off = Offset(c.u32()?);
        let method_ids_size = c.u32()?;
        let method_ids_off = Offset(c.u32()?);
        let class_defs_size = c.u32()?;
        let class_defs_off = Offset(c.u32()?);
        let data_size = c.u32()?;
        let data_off = Offset(c.u32()?);
        let (container_size, header_offset) = if version.is_container() {
            let container_size = c.u32()?;
            let header_offset = c.u32()?;
            if header_offset as usize != at {
                return Err(Error::HeaderOffsetMismatch {
                    at: off(at),
                    header_offset,
                });
            }
            let end = at.checked_add(file_size as usize);
            if container_size as usize > bytes.len()
                || end.is_none_or(|e| e > container_size as usize)
            {
                return Err(Error::BadContainerSize {
                    container_size,
                    available: bytes.len(),
                });
            }
            (container_size, Offset(header_offset))
        } else {
            if at != 0 {
                return Err(Error::HeaderOffsetMismatch {
                    at: off(at),
                    header_offset: 0,
                });
            }
            (file_size, Offset(0))
        };
        Ok(Self {
            magic,
            version,
            checksum,
            signature,
            file_size,
            header_size,
            endian_tag,
            link_size,
            link_off,
            map_off,
            string_ids_size,
            string_ids_off,
            type_ids_size,
            type_ids_off,
            proto_ids_size,
            proto_ids_off,
            field_ids_size,
            field_ids_off,
            method_ids_size,
            method_ids_off,
            class_defs_size,
            class_defs_off,
            data_size,
            data_off,
            container_size,
            header_offset,
        })
    }

    /// Offset and record count of one of the six tables the header
    /// describes; `None` for the tables that only the map list locates.
    #[must_use]
    pub const fn table(&self, kind: TableKind) -> Option<(Offset, u32)> {
        match kind {
            TableKind::StringIds => Some((self.string_ids_off, self.string_ids_size)),
            TableKind::TypeIds => Some((self.type_ids_off, self.type_ids_size)),
            TableKind::ProtoIds => Some((self.proto_ids_off, self.proto_ids_size)),
            TableKind::FieldIds => Some((self.field_ids_off, self.field_ids_size)),
            TableKind::MethodIds => Some((self.method_ids_off, self.method_ids_size)),
            TableKind::ClassDefs => Some((self.class_defs_off, self.class_defs_size)),
            _ => None,
        }
    }

    /// The byte range of the logical file this header describes, relative to
    /// the container (or the file, for versions before 041).
    #[must_use]
    pub const fn logical_range(&self) -> Range<usize> {
        let start = self.header_offset.as_usize();
        start..start.saturating_add(self.file_size as usize)
    }

    /// The bytes `checksum` covers: the logical file after the magic and the
    /// checksum field. For a version 041 container this ends at the logical
    /// file's end, not the container's.
    #[must_use]
    pub const fn checksummed_range(&self) -> Range<usize> {
        let range = self.logical_range();
        // A parsed header has file_size >= header_size > CHECKSUM_END, so the
        // range is never inverted.
        range.start.saturating_add(CHECKSUM_END)..range.end
    }
}

/// Offset of the first byte after `magic` and `checksum`, where the bytes
/// the checksum covers begin.
const CHECKSUM_END: usize = 12;

/// The Adler-32 checksum of `data`, as `header_item.checksum` stores it.
#[must_use]
pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    // The longest run of bytes after which neither sum can overflow a u32.
    const NMAX: usize = 5_552;
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(NMAX) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    (b << 16) | a
}

/// Splits a file into the byte ranges of its logical DEX files.
///
/// For versions before 041 this is one range, `0..file_size`. For a version
/// 041 container it walks the headers from offset 0 by `file_size` until
/// `container_size`, checking that every header is a version 041 header at
/// its claimed `header_offset` with the same `container_size`.
///
/// A range is only the extent of the logical file's own bytes; its tables
/// may point into later ranges, so open a logical file with
/// [`Dex::open_at`](crate::Dex::open_at) over the whole container rather
/// than over the slice.
pub fn container_sections(bytes: &[u8]) -> Result<Vec<Range<usize>>> {
    let first = Header::parse(bytes, 0)?;
    if !first.version.is_container() {
        return Ok(vec![first.logical_range()]);
    }
    let container = first.container_size as usize;
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < container {
        let h = if at == 0 {
            first
        } else {
            Header::parse(bytes, at)?
        };
        if !h.version.is_container() {
            return Err(Error::Malformed {
                at: off(at),
                what: "a pre-041 header inside a version 041 container",
            });
        }
        if h.container_size != first.container_size {
            return Err(Error::BadContainerSize {
                container_size: h.container_size,
                available: container,
            });
        }
        // Header::parse guarantees at + file_size <= container_size.
        let range = h.logical_range();
        at = range.end;
        out.push(range);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal header: `version`, `file_size`, and the given extra fields
    /// for version 041, zero everywhere else.
    pub(crate) fn header_bytes(
        version: [u8; 3],
        file_size: u32,
        container: Option<(u32, u32)>,
    ) -> Vec<u8> {
        let size = if version == *b"041" {
            HEADER_SIZE_V041
        } else {
            HEADER_SIZE
        };
        let mut h = vec![0u8; size as usize];
        h[..4].copy_from_slice(&MAGIC_PREFIX);
        h[4..7].copy_from_slice(&version);
        h[0x20..0x24].copy_from_slice(&file_size.to_le_bytes());
        h[0x24..0x28].copy_from_slice(&size.to_le_bytes());
        h[0x28..0x2C].copy_from_slice(&ENDIAN_CONSTANT.to_le_bytes());
        if let Some((container_size, header_offset)) = container {
            h[0x70..0x74].copy_from_slice(&container_size.to_le_bytes());
            h[0x74..0x78].copy_from_slice(&header_offset.to_le_bytes());
        }
        h
    }

    #[test]
    fn adler32_matches_reference_values() {
        assert_eq!(adler32(b""), 1);
        assert_eq!(adler32(b"a"), 0x0062_0062);
        assert_eq!(adler32(b"abc"), 0x024D_0127);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        // Long inputs cross the NMAX blocking; compare with the per-byte definition.
        let naive = |data: &[u8]| {
            let (mut a, mut b) = (1u64, 0u64);
            for &x in data {
                a = (a + u64::from(x)) % 65_521;
                b = (b + a) % 65_521;
            }
            ((b << 16) | a) as u32
        };
        let mut rng = dexrs_testkit::XorShift64::new(0xAD1E);
        for len in [5_551, 5_552, 5_553, 11_104, 20_000] {
            let data: Vec<u8> = (0..len).map(|_| rng.next_u32() as u8).collect();
            assert_eq!(adler32(&data), naive(&data), "len {len}");
            let ones = vec![0xFFu8; len];
            assert_eq!(adler32(&ones), naive(&ones), "0xFF x {len}");
        }
    }

    #[test]
    fn checksummed_range_skips_magic_and_checksum() {
        let h = Header::parse(&header_bytes(*b"035", 0x70, None), 0).unwrap();
        assert_eq!(h.checksummed_range(), 12..0x70);
        let total = 0x78 * 2;
        let mut c = header_bytes(*b"041", 0x78, Some((total, 0)));
        c.extend(header_bytes(*b"041", 0x78, Some((total, 0x78))));
        let second = Header::parse(&c, 0x78).unwrap();
        assert_eq!(second.checksummed_range(), 0x78 + 12..0xF0);
    }

    #[test]
    fn parses_a_header_of_every_version() {
        for v in Version::ALL {
            let size = v.header_size();
            let container = v.is_container().then_some((size, 0));
            let h = header_bytes(v.digits(), size, container);
            let hdr = Header::parse(&h, 0).unwrap_or_else(|e| panic!("{v}: {e}"));
            assert_eq!(hdr.version, v);
            assert_eq!(hdr.magic[4..7], v.digits());
            assert_eq!(hdr.header_size, size);
            assert_eq!(hdr.container_size, size);
            assert_eq!(hdr.header_offset, Offset(0));
            assert_eq!(hdr.logical_range(), 0..size as usize);
        }
    }

    #[test]
    fn truncation_at_every_header_length_is_an_error() {
        for v in Version::ALL {
            let size = v.header_size() as usize;
            let container = v.is_container().then_some((size as u32, 0));
            let h = header_bytes(v.digits(), size as u32, container);
            for len in 0..size {
                let need = if len < 8 { 8 } else { size };
                assert_eq!(
                    Header::parse(&h[..len], 0),
                    Err(Error::Truncated {
                        at: Offset(0),
                        need
                    }),
                    "{v}: {len} bytes"
                );
            }
            assert!(Header::parse(&h, 0).is_ok());
        }
    }

    #[test]
    fn versions_round_trip() {
        for v in Version::ALL {
            assert_eq!(Version::from_digits(v.digits()), Some(v));
            assert_eq!(v.as_str().as_bytes(), &v.digits());
            assert_eq!(v.to_string(), v.as_str());
            assert_eq!(
                v.header_size(),
                if v == Version::V041 { 0x78 } else { 0x70 }
            );
        }
        assert_eq!(Version::from_digits(*b"036"), None);
        assert_eq!(Version::from_digits(*b"042"), None);
        assert!(Version::V038.supports_method_handles());
        assert!(!Version::V037.supports_method_handles());
        assert!(Version::V039.supports_hiddenapi());
        assert!(!Version::V038.supports_hiddenapi());
        assert!(Version::V041.is_container());
        assert!(Version::V035 < Version::V041);
        assert_eq!(Version::V040.number(), 40);
    }

    #[test]
    fn parses_every_field() {
        let mut h = header_bytes(*b"039", 0x100, None);
        h[0x08..0x0C].copy_from_slice(&0xAABB_CCDDu32.to_le_bytes());
        h[0x0C] = 0x11;
        h[0x1F] = 0x22;
        h[0x2C..0x30].copy_from_slice(&1u32.to_le_bytes());
        h[0x30..0x34].copy_from_slice(&2u32.to_le_bytes());
        h[0x34..0x38].copy_from_slice(&3u32.to_le_bytes());
        for (i, v) in (4u32..18).enumerate() {
            let at = 0x38 + 4 * i;
            h[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        h.resize(0x100, 0);
        let hdr = Header::parse(&h, 0).unwrap();
        assert_eq!(hdr.version, Version::V039);
        assert_eq!(hdr.checksum, 0xAABB_CCDD);
        assert_eq!(hdr.signature[0], 0x11);
        assert_eq!(hdr.signature[19], 0x22);
        assert_eq!(hdr.file_size, 0x100);
        assert_eq!(hdr.header_size, 0x70);
        assert_eq!(hdr.endian_tag, ENDIAN_CONSTANT);
        assert_eq!(hdr.link_size, 1);
        assert_eq!(hdr.link_off, Offset(2));
        assert_eq!(hdr.map_off, Offset(3));
        assert_eq!(hdr.string_ids_size, 4);
        assert_eq!(hdr.string_ids_off, Offset(5));
        assert_eq!(hdr.type_ids_size, 6);
        assert_eq!(hdr.type_ids_off, Offset(7));
        assert_eq!(hdr.proto_ids_size, 8);
        assert_eq!(hdr.proto_ids_off, Offset(9));
        assert_eq!(hdr.field_ids_size, 10);
        assert_eq!(hdr.field_ids_off, Offset(11));
        assert_eq!(hdr.method_ids_size, 12);
        assert_eq!(hdr.method_ids_off, Offset(13));
        assert_eq!(hdr.class_defs_size, 14);
        assert_eq!(hdr.class_defs_off, Offset(15));
        assert_eq!(hdr.data_size, 16);
        assert_eq!(hdr.data_off, Offset(17));
        assert_eq!(hdr.container_size, 0x100);
        assert_eq!(hdr.header_offset, Offset(0));
        assert_eq!(hdr.table(TableKind::MethodIds), Some((Offset(13), 12)));
        assert_eq!(hdr.table(TableKind::CallSiteIds), None);
        assert_eq!(hdr.logical_range(), 0..0x100);
    }

    #[test]
    fn rejects_bad_magic_and_versions() {
        let mut h = header_bytes(*b"035", 0x70, None);
        h[0] = b'x';
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadMagic {
                found: *b"xex\n035\0"
            })
        );
        let mut h = header_bytes(*b"035", 0x70, None);
        h[7] = b'!';
        assert!(matches!(Header::parse(&h, 0), Err(Error::BadMagic { .. })));
        let mut h = header_bytes(*b"035", 0x70, None);
        h[5] = b'x';
        assert!(matches!(Header::parse(&h, 0), Err(Error::BadMagic { .. })));
        let h = header_bytes(*b"036", 0x70, None);
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::UnsupportedVersion { found: *b"036" })
        );
        let h = header_bytes(*b"042", 0x70, None);
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::UnsupportedVersion { found: *b"042" })
        );
        assert_eq!(
            Header::parse(&[], 0),
            Err(Error::Truncated {
                at: Offset(0),
                need: 8
            })
        );
    }

    #[test]
    fn rejects_bad_sizes_and_endianness() {
        let mut h = header_bytes(*b"035", 0x70, None);
        h[0x24] = 0x78;
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadHeaderSize {
                found: 0x78,
                expected: 0x70
            })
        );
        let mut h = header_bytes(*b"041", 0x78, Some((0x78, 0)));
        h[0x24] = 0x70;
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadHeaderSize {
                found: 0x70,
                expected: 0x78
            })
        );
        let mut h = header_bytes(*b"035", 0x70, None);
        h[0x28..0x2C].copy_from_slice(&REVERSE_ENDIAN_CONSTANT.to_le_bytes());
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadEndianTag {
                found: REVERSE_ENDIAN_CONSTANT
            })
        );
        let h = header_bytes(*b"035", 0x6F, None);
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadFileSize {
                file_size: 0x6F,
                available: 0x70
            })
        );
        let h = header_bytes(*b"035", 0x71, None);
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadFileSize {
                file_size: 0x71,
                available: 0x70
            })
        );
        let h = header_bytes(*b"035", 0x70, None);
        assert_eq!(
            Header::parse(&h[..0x6F], 0),
            Err(Error::Truncated {
                at: Offset(0),
                need: 0x70
            })
        );
        assert_eq!(
            Header::parse(&h[..0x30], 0),
            Err(Error::Truncated {
                at: Offset(0),
                need: 0x70
            })
        );
        let h = header_bytes(*b"041", 0x78, Some((0x78, 0)));
        assert_eq!(
            Header::parse(&h[..0x74], 0),
            Err(Error::Truncated {
                at: Offset(0),
                need: 0x78
            })
        );
    }

    #[test]
    fn trailing_bytes_after_file_size_are_allowed() {
        let mut h = header_bytes(*b"035", 0x70, None);
        h.extend([0xFF; 16]);
        let hdr = Header::parse(&h, 0).unwrap();
        assert_eq!(hdr.file_size, 0x70);
        assert_eq!(hdr.container_size, 0x70);
    }

    #[test]
    fn container_fields_are_checked() {
        let h = header_bytes(*b"041", 0x78, Some((0x78, 0)));
        let hdr = Header::parse(&h, 0).unwrap();
        assert_eq!(hdr.container_size, 0x78);
        assert_eq!(hdr.header_offset, Offset(0));
        let h = header_bytes(*b"041", 0x78, Some((0x78, 8)));
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::HeaderOffsetMismatch {
                at: Offset(0),
                header_offset: 8
            })
        );
        let h = header_bytes(*b"041", 0x78, Some((0x79, 0)));
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadContainerSize {
                container_size: 0x79,
                available: 0x78
            })
        );
        let h = header_bytes(*b"041", 0x78, Some((0x77, 0)));
        assert_eq!(
            Header::parse(&h, 0),
            Err(Error::BadContainerSize {
                container_size: 0x77,
                available: 0x78
            })
        );
        // A pre-041 header is only valid at offset zero.
        let mut file = vec![0u8; 16];
        file.extend(header_bytes(*b"035", 0x70, None));
        assert_eq!(
            Header::parse(&file, 16),
            Err(Error::HeaderOffsetMismatch {
                at: Offset(16),
                header_offset: 0
            })
        );
    }

    #[test]
    fn container_sections_walks_logical_files() {
        let plain = header_bytes(*b"039", 0x70, None);
        assert_eq!(container_sections(&plain).unwrap(), vec![0..0x70]);

        let total = 0x78 * 2 + 0x10;
        let mut c = header_bytes(*b"041", 0x78, Some((total, 0)));
        c.extend(header_bytes(*b"041", 0x78 + 0x10, Some((total, 0x78))));
        c.extend([0u8; 0x10]);
        assert_eq!(c.len(), total as usize);
        assert_eq!(
            container_sections(&c).unwrap(),
            vec![0..0x78, 0x78..0x88 + 0x78]
        );
        let second = Header::parse(&c, 0x78).unwrap();
        assert_eq!(second.header_offset, Offset(0x78));
        assert_eq!(second.logical_range(), 0x78..0x100);

        // The second header claims a different container size.
        let mut bad = c.clone();
        bad[0x78 + 0x70..0x78 + 0x74].copy_from_slice(&(total - 1).to_le_bytes());
        assert_eq!(
            container_sections(&bad),
            Err(Error::BadContainerSize {
                container_size: total - 1,
                available: total as usize
            })
        );
        // The second header claims the wrong offset.
        let mut bad = c.clone();
        bad[0x78 + 0x74..0x78 + 0x78].copy_from_slice(&0x70u32.to_le_bytes());
        assert_eq!(
            container_sections(&bad),
            Err(Error::HeaderOffsetMismatch {
                at: Offset(0x78),
                header_offset: 0x70
            })
        );
        // The second header is a pre-041 header.
        let mut bad = c.clone();
        bad[0x78 + 4..0x78 + 7].copy_from_slice(b"039");
        bad[0x78 + 0x24] = 0x70;
        assert_eq!(
            container_sections(&bad),
            Err(Error::HeaderOffsetMismatch {
                at: Offset(0x78),
                header_offset: 0
            })
        );
        // The container is cut short: the second header is missing.
        assert_eq!(
            container_sections(&c[..0x78]),
            Err(Error::BadContainerSize {
                container_size: total,
                available: 0x78
            })
        );
    }
}
