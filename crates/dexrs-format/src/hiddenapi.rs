//! `hiddenapi_class_data_item`: the restricted-API flags of boot class path
//! members (version 039 and later).
//!
//! The section, located through the map list as `TYPE_HIDDENAPI_CLASS_DATA_ITEM`
//! (`0xF000`), holds its total `size`, one offset per class definition (zero
//! for a class without flags), and the flag arrays: for each class, one
//! ULEB128 per member in class-data order (static fields, instance fields,
//! direct methods, virtual methods).
//!
//! A flag's low four bits say which API list the member belongs to; bits 4
//! and 5 mark the core-platform and test API domains. The names follow the
//! ART runtime (`sdk`, `unsupported`, `blocked`, `max-target-*`), which the
//! format specification calls whitelist, greylist, blacklist and
//! greylist-max-*.

use std::fmt;

use crate::Dex;
use crate::bytes::{off, read_u32, slice, uleb128};
use crate::class_data::ClassData;
use crate::error::{Error, Result};
use crate::ids::{ClassDefIdx, Offset, TableKind};
use crate::map::MapItemType;

/// Which API list a member belongs to: the low four bits of a flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HiddenApiValue {
    /// Part of the public SDK (`whitelist`, 0).
    Sdk,
    /// Usable by every application (`greylist`, 1).
    Unsupported,
    /// Not usable (`blacklist`, 2).
    Blocked,
    /// Usable by applications targeting Android 8.x or lower (3).
    MaxTargetO,
    /// Usable by applications targeting Android 9.x or lower (4).
    MaxTargetP,
    /// Usable by applications targeting Android 10.x or lower (5).
    MaxTargetQ,
    /// Usable by applications targeting Android 11.x or lower (6).
    MaxTargetR,
    /// Usable by applications targeting Android 12.x or lower (7).
    MaxTargetS,
    /// A value a later release may define (8 to 14); the runtime treats it
    /// as `Unsupported`.
    Future(u8),
    /// All four bits set (15): the runtime rejects the flag.
    Invalid,
}

impl HiddenApiValue {
    /// Decodes the low four bits of a flag.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        match bits & 0xF {
            0 => Self::Sdk,
            1 => Self::Unsupported,
            2 => Self::Blocked,
            3 => Self::MaxTargetO,
            4 => Self::MaxTargetP,
            5 => Self::MaxTargetQ,
            6 => Self::MaxTargetR,
            7 => Self::MaxTargetS,
            15 => Self::Invalid,
            other => Self::Future(other),
        }
    }

    /// The four-bit value.
    #[must_use]
    pub const fn bits(self) -> u8 {
        match self {
            Self::Sdk => 0,
            Self::Unsupported => 1,
            Self::Blocked => 2,
            Self::MaxTargetO => 3,
            Self::MaxTargetP => 4,
            Self::MaxTargetQ => 5,
            Self::MaxTargetR => 6,
            Self::MaxTargetS => 7,
            Self::Future(v) => v,
            Self::Invalid => 15,
        }
    }

    /// The ART name of the list, or `None` for a future or invalid value.
    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Sdk => "sdk",
            Self::Unsupported => "unsupported",
            Self::Blocked => "blocked",
            Self::MaxTargetO => "max-target-o",
            Self::MaxTargetP => "max-target-p",
            Self::MaxTargetQ => "max-target-q",
            Self::MaxTargetR => "max-target-r",
            Self::MaxTargetS => "max-target-s",
            Self::Future(_) | Self::Invalid => return None,
        })
    }

    /// The value as the runtime applies it: a future value counts as
    /// `Unsupported`.
    #[must_use]
    pub const fn effective(self) -> Self {
        match self {
            Self::Future(_) => Self::Unsupported,
            other => other,
        }
    }
}

impl fmt::Display for HiddenApiValue {
    /// The ART name of the list, `future(n)` for a value the runtime does
    /// not name and `invalid` for 15. This shows the raw value;
    /// [`HiddenApiFlag`] prints a flag the way the runtime does.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(n) => f.write_str(n),
            None => match self {
                Self::Invalid => f.write_str("invalid"),
                other => write!(f, "future({})", other.bits()),
            },
        }
    }
}

/// The hidden-API flags of one member.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct HiddenApiFlag(pub u32);

impl HiddenApiFlag {
    /// The bits holding the [`HiddenApiValue`].
    pub const VALUE_MASK: u32 = 0xF;
    /// The core-platform API domain bit.
    pub const CORE_PLATFORM_API: u32 = 1 << 4;
    /// The test API domain bit.
    pub const TEST_API: u32 = 1 << 5;
    /// Every bit the runtime defines.
    pub const DEFINED_MASK: u32 = Self::VALUE_MASK | Self::CORE_PLATFORM_API | Self::TEST_API;

    /// The raw flags.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Which list the member belongs to.
    #[must_use]
    pub const fn value(self) -> HiddenApiValue {
        HiddenApiValue::from_bits((self.0 & Self::VALUE_MASK) as u8)
    }

    /// Whether the member is part of the core-platform API.
    #[must_use]
    pub const fn is_core_platform_api(self) -> bool {
        self.0 & Self::CORE_PLATFORM_API != 0
    }

    /// Whether the member is part of the test API.
    #[must_use]
    pub const fn is_test_api(self) -> bool {
        self.0 & Self::TEST_API != 0
    }

    /// The bits the runtime does not define.
    #[must_use]
    pub const fn unknown_bits(self) -> u32 {
        self.0 & !Self::DEFINED_MASK
    }

    /// Whether the runtime accepts the flag: its value is not
    /// [`Invalid`](HiddenApiValue::Invalid).
    #[must_use]
    pub const fn is_valid(self) -> bool {
        !matches!(self.value(), HiddenApiValue::Invalid)
    }
}

impl fmt::Debug for HiddenApiFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HiddenApiFlag({:#x})", self.0)
    }
}

impl fmt::Display for HiddenApiFlag {
    /// The flag as ART's `ApiList::Dump` prints it: the name of the list
    /// the runtime applies (a future value counts as `unsupported`), then
    /// the names of the domain bits, comma separated. An invalid value
    /// prints only the domain names, or `invalid` when no domain bit is set.
    /// Bits the runtime does not define are not printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        if let Some(name) = self.value().effective().name() {
            f.write_str(name)?;
            first = false;
        }
        for (bit, name) in [
            (Self::CORE_PLATFORM_API, "core-platform-api"),
            (Self::TEST_API, "test-api"),
        ] {
            if self.0 & bit != 0 {
                if !first {
                    f.write_str(",")?;
                }
                f.write_str(name)?;
                first = false;
            }
        }
        if first {
            f.write_str("invalid")?;
        }
        Ok(())
    }
}

/// The `hiddenapi_class_data_item` of a file.
#[derive(Clone, Copy)]
pub struct HiddenApiData<'a> {
    /// The file up to the end of the section, so flag reads cannot run past it.
    file: &'a [u8],
    at: Offset,
    size: u32,
    offsets: &'a [u8],
}

impl<'a> HiddenApiData<'a> {
    /// Parses the section at `at` in `file` for a file with `class_defs`
    /// class definitions: its `size` must cover the header of one offset
    /// per class, and the section must lie inside the file.
    pub fn parse(file: &'a [u8], at: Offset, class_defs: u32) -> Result<Self> {
        let size = read_u32(file, at.as_usize())?;
        let header = (class_defs as usize)
            .checked_add(1)
            .and_then(|n| n.checked_mul(4))
            .ok_or(Error::Malformed {
                at,
                what: "hiddenapi header size overflows",
            })?;
        if (size as usize) < header {
            return Err(Error::Malformed {
                at,
                what: "hiddenapi section too short for its header",
            });
        }
        let section = slice(file, at.as_usize(), size as usize)?;
        let offsets = section.get(4..header).unwrap_or(&[]);
        let end = at.as_usize() + size as usize;
        Ok(Self {
            file: file.get(..end).unwrap_or(file),
            at,
            size,
            offsets,
        })
    }

    /// Where the section starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// `size`: the section's total size in bytes.
    #[must_use]
    pub const fn size(&self) -> u32 {
        self.size
    }

    /// Size of the header: the `size` word and one offset per class.
    #[must_use]
    pub fn header_size(&self) -> u32 {
        u32::try_from(4 + self.offsets.len()).unwrap_or(u32::MAX)
    }

    /// Number of class definitions the section covers.
    #[must_use]
    pub fn class_count(&self) -> u32 {
        u32::try_from(self.offsets.len() / 4).unwrap_or(u32::MAX)
    }

    /// The offset of class `idx`'s flags from the section start, or `None`
    /// when the class has none.
    pub fn class_offset(&self, idx: ClassDefIdx) -> Result<Option<u32>> {
        let start = idx.index().and_then(|i| i.checked_mul(4));
        let entry = start
            .and_then(|s| self.offsets.get(s..))
            .and_then(|s| s.first_chunk::<4>())
            .ok_or(Error::IndexOutOfRange {
                table: TableKind::ClassDefs,
                idx: idx.raw(),
                len: self.class_count(),
            })?;
        let rel = u32::from_le_bytes(*entry);
        Ok(if rel == 0 { None } else { Some(rel) })
    }

    /// The `count` flags starting `rel` bytes into the section, which must
    /// lie after the header and inside the section.
    pub fn flags_at(&self, rel: u32, count: u32) -> Result<HiddenApiFlags<'a>> {
        if rel < self.header_size() || rel > self.size {
            return Err(Error::Malformed {
                at: self.at,
                what: "hiddenapi class data offset outside the section",
            });
        }
        Ok(HiddenApiFlags {
            file: self.file,
            pos: self.at.as_usize() + rel as usize,
            remaining: count,
        })
    }

    /// The flags of class `idx`, one per member of `data` in class-data
    /// order, or `None` when the class has none.
    pub fn class_flags(
        &self,
        idx: ClassDefIdx,
        data: &ClassData<'_>,
    ) -> Result<Option<HiddenApiFlags<'a>>> {
        let Some(rel) = self.class_offset(idx)? else {
            return Ok(None);
        };
        self.flags_at(rel, member_count(data)?).map(Some)
    }
}

impl fmt::Debug for HiddenApiData<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HiddenApiData")
            .field("at", &self.at)
            .field("size", &self.size)
            .field("classes", &self.class_count())
            .finish()
    }
}

/// The number of members of a class, the number of flags its array holds.
pub(crate) fn member_count(data: &ClassData<'_>) -> Result<u32> {
    data.static_fields_size()
        .checked_add(data.instance_fields_size())
        .and_then(|n| n.checked_add(data.direct_methods_size()))
        .and_then(|n| n.checked_add(data.virtual_methods_size()))
        .ok_or(Error::Malformed {
            at: data.offset(),
            what: "class data member count overflows",
        })
}

/// Iterator over the flags of one class, one per member in class-data
/// order. It stops after the first error.
#[derive(Clone)]
pub struct HiddenApiFlags<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
}

impl HiddenApiFlags<'_> {
    /// Where the next flag is.
    #[must_use]
    pub fn offset(&self) -> Offset {
        off(self.pos)
    }

    /// Number of flags not yet read.
    #[must_use]
    pub const fn remaining(&self) -> u32 {
        self.remaining
    }
}

impl Iterator for HiddenApiFlags<'_> {
    type Item = Result<HiddenApiFlag>;

    fn next(&mut self) -> Option<Result<HiddenApiFlag>> {
        if self.remaining == 0 {
            return None;
        }
        match uleb128(self.file, self.pos) {
            Ok((v, n)) => {
                self.pos += n;
                self.remaining -= 1;
                Some(Ok(HiddenApiFlag(v)))
            }
            Err(e) => {
                self.remaining = 0;
                Some(Err(e))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.remaining as usize))
    }
}

impl std::iter::FusedIterator for HiddenApiFlags<'_> {}

impl fmt::Debug for HiddenApiFlags<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HiddenApiFlags")
            .field("at", &off(self.pos))
            .field("remaining", &self.remaining)
            .finish()
    }
}

impl<'a> Dex<'a> {
    /// The hidden-API section, or `None` when the map lists none.
    pub fn hiddenapi_data(&self) -> Result<Option<HiddenApiData<'a>>> {
        self.map_list()?
            .find(MapItemType::HiddenapiClassDataItem)
            .map(|item| HiddenApiData::parse(self.bytes(), item.offset, self.class_defs().len()))
            .transpose()
    }

    /// The hidden-API flags of class `idx`, one per member in class-data
    /// order (static fields, instance fields, direct methods, virtual
    /// methods), or `None` when the file has no hidden-API section or the
    /// class has no flags.
    pub fn hiddenapi_flags(&self, idx: ClassDefIdx) -> Result<Option<HiddenApiFlags<'a>>> {
        let Some(data) = self.hiddenapi_data()? else {
            return Ok(None);
        };
        let Some(rel) = data.class_offset(idx)? else {
            return Ok(None);
        };
        let def = self.class_def(idx)?;
        let class_data = self.class_data(&def)?.ok_or(Error::Malformed {
            at: data.offset(),
            what: "hiddenapi flags for a class without class data",
        })?;
        data.flags_at(rel, member_count(&class_data)?).map(Some)
    }
}

/// Encoders for building test input.
#[cfg(test)]
pub(crate) mod build {
    use crate::bytes::encode_uleb128;

    /// A section for `classes.len()` class definitions; `None` for a class
    /// without flags, `Some(flags)` for one whose array follows the header
    /// in class order. `size` is set to the real size plus `size_delta`.
    pub(crate) fn section(classes: &[Option<&[u32]>], size_delta: i64) -> Vec<u8> {
        let header = 4 + 4 * classes.len();
        let mut flags = Vec::new();
        let mut offsets = Vec::new();
        for class in classes {
            match class {
                None => offsets.push(0u32),
                Some(values) => {
                    offsets.push((header + flags.len()) as u32);
                    for &v in *values {
                        encode_uleb128(v, &mut flags);
                    }
                }
            }
        }
        let size = (header + flags.len()) as i64 + size_delta;
        let mut out = (size as u32).to_le_bytes().to_vec();
        for o in offsets {
            out.extend(o.to_le_bytes());
        }
        out.extend(flags);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::section;
    use super::*;
    use crate::testfile::{Section, build, minimal};

    #[test]
    fn values_and_domains_decode() {
        let names = [
            "sdk",
            "unsupported",
            "blocked",
            "max-target-o",
            "max-target-p",
            "max-target-q",
            "max-target-r",
            "max-target-s",
        ];
        for (bits, name) in names.iter().enumerate() {
            let v = HiddenApiValue::from_bits(bits as u8);
            assert_eq!(v.bits(), bits as u8);
            assert_eq!(v.name(), Some(*name));
            assert_eq!(v.to_string(), *name);
            assert_eq!(v.effective(), v);
            assert!(HiddenApiFlag(bits as u32).is_valid());
        }
        for bits in 8..15u8 {
            let v = HiddenApiValue::from_bits(bits);
            assert_eq!(v, HiddenApiValue::Future(bits));
            assert_eq!(v.name(), None);
            assert_eq!(v.effective(), HiddenApiValue::Unsupported);
            assert_eq!(v.to_string(), format!("future({bits})"));
            assert!(HiddenApiFlag(u32::from(bits)).is_valid());
            // The runtime applies, and prints, a future value as unsupported.
            assert_eq!(HiddenApiFlag(u32::from(bits)).to_string(), "unsupported");
        }
        assert_eq!(HiddenApiValue::from_bits(15), HiddenApiValue::Invalid);
        assert_eq!(HiddenApiValue::from_bits(0xFF), HiddenApiValue::Invalid);
        assert_eq!(HiddenApiValue::Invalid.to_string(), "invalid");
        assert!(!HiddenApiFlag(0xF).is_valid());
        assert!(!HiddenApiFlag(0x3F).is_valid());
        let f = HiddenApiFlag(0x31);
        assert_eq!(f.bits(), 0x31);
        assert_eq!(f.value(), HiddenApiValue::Unsupported);
        assert!(f.is_core_platform_api() && f.is_test_api());
        assert_eq!(f.unknown_bits(), 0);
        assert_eq!(f.to_string(), "unsupported,core-platform-api,test-api");
        assert_eq!(HiddenApiFlag(0x12).to_string(), "blocked,core-platform-api");
        assert_eq!(HiddenApiFlag(0x20).to_string(), "sdk,test-api");
        // As ApiList::Dump: an invalid value with a domain bit prints the
        // domains only, and `invalid` only when nothing is set.
        assert_eq!(HiddenApiFlag(0x0F).to_string(), "invalid");
        assert_eq!(HiddenApiFlag(0x1F).to_string(), "core-platform-api");
        assert_eq!(
            HiddenApiFlag(0x3F).to_string(),
            "core-platform-api,test-api"
        );
        assert_eq!(
            HiddenApiFlag(0x18).to_string(),
            "unsupported,core-platform-api"
        );
        assert_eq!(HiddenApiFlag(0x47).to_string(), "max-target-s");
        assert_eq!(HiddenApiFlag(0x40).unknown_bits(), 0x40);
        assert_eq!(format!("{:?}", HiddenApiFlag(0x12)), "HiddenApiFlag(0x12)");
        assert_eq!(HiddenApiFlag::default(), HiddenApiFlag(0));
    }

    #[test]
    fn section_header_and_class_arrays() {
        let bytes = section(&[Some(&[0, 1, 0x12]), None, Some(&[0x3F, 300])], 0);
        let mut file = vec![0xEE; 4];
        file.extend(&bytes);
        file.extend([0xEE; 3]);
        let data = HiddenApiData::parse(&file, Offset(4), 3).unwrap();
        assert_eq!(data.offset(), Offset(4));
        assert_eq!(data.size(), bytes.len() as u32);
        assert_eq!(data.header_size(), 16);
        assert_eq!(data.class_count(), 3);
        assert_eq!(data.class_offset(ClassDefIdx(0)), Ok(Some(16)));
        assert_eq!(data.class_offset(ClassDefIdx(1)), Ok(None));
        assert_eq!(data.class_offset(ClassDefIdx(2)), Ok(Some(19)));
        assert_eq!(
            data.class_offset(ClassDefIdx(3)),
            Err(Error::IndexOutOfRange {
                table: TableKind::ClassDefs,
                idx: 3,
                len: 3
            })
        );
        assert!(data.class_offset(ClassDefIdx::NONE).is_err());
        let flags: Vec<HiddenApiFlag> = data.flags_at(16, 3).unwrap().map(Result::unwrap).collect();
        assert_eq!(
            flags,
            [HiddenApiFlag(0), HiddenApiFlag(1), HiddenApiFlag(0x12)]
        );
        let mut it = data.flags_at(19, 2).unwrap();
        assert_eq!(it.offset(), Offset(4 + 19));
        assert_eq!(it.remaining(), 2);
        assert_eq!(it.next(), Some(Ok(HiddenApiFlag(0x3F))));
        assert_eq!(it.next(), Some(Ok(HiddenApiFlag(300))));
        assert_eq!(it.next(), None);
        assert!(format!("{it:?}").starts_with("HiddenApiFlags { at: "));
        // Reading past the section end fails even though the file goes on.
        let mut it = data.flags_at(19, 3).unwrap();
        it.next();
        it.next();
        assert!(matches!(it.next(), Some(Err(Error::Truncated { .. }))));
        assert_eq!(it.next(), None, "fused after an error");
        assert_eq!(
            format!("{data:?}"),
            format!(
                "HiddenApiData {{ at: Offset(0x4), size: {}, classes: 3 }}",
                bytes.len()
            )
        );
        // Offsets inside the header or past the size are rejected.
        for rel in [0, 4, 15, bytes.len() as u32 + 1] {
            assert_eq!(
                data.flags_at(rel, 1).map(|_| ()),
                Err(Error::Malformed {
                    at: Offset(4),
                    what: "hiddenapi class data offset outside the section"
                }),
                "rel {rel}"
            );
        }
        assert!(
            data.flags_at(bytes.len() as u32, 0)
                .unwrap()
                .next()
                .is_none()
        );
    }

    #[test]
    fn section_sizes_are_checked() {
        let bytes = section(&[Some(&[1])], 0);
        for cut in 0..bytes.len() {
            assert!(
                matches!(
                    HiddenApiData::parse(&bytes[..cut], Offset(0), 1),
                    Err(Error::Truncated { .. })
                ),
                "cut at {cut}"
            );
        }
        assert_eq!(
            HiddenApiData::parse(&section(&[Some(&[1])], -2), Offset(0), 1).map(|_| ()),
            Err(Error::Malformed {
                at: Offset(0),
                what: "hiddenapi section too short for its header"
            })
        );
        assert!(matches!(
            HiddenApiData::parse(&bytes, Offset(0), u32::MAX),
            Err(Error::Malformed {
                what: "hiddenapi section too short for its header",
                ..
            })
        ));
        let huge = u32::MAX.to_le_bytes();
        assert!(matches!(
            HiddenApiData::parse(&huge, Offset(0), 0),
            Err(Error::Truncated { .. })
        ));
        let no_classes = section(&[], 0);
        let empty = HiddenApiData::parse(&no_classes, Offset(0), 0).unwrap();
        assert_eq!(empty.class_count(), 0);
        assert_eq!(empty.header_size(), 4);
    }

    fn with_section(classes: &[Option<&[u32]>]) -> Vec<u8> {
        build(
            *b"039",
            vec![Section {
                kind: 0xF000,
                size: 1,
                align: 4,
                bytes: section(classes, 0),
            }],
        )
    }

    #[test]
    fn flags_are_looked_up_per_class_through_the_map() {
        // The minimal class has one field and one method.
        let file = with_section(&[Some(&[0x11, 2])]);
        let dex = Dex::open(&file).unwrap();
        let data = dex.hiddenapi_data().unwrap().unwrap();
        assert_eq!(data.class_count(), 1);
        let flags: Vec<HiddenApiFlag> = dex
            .hiddenapi_flags(ClassDefIdx(0))
            .unwrap()
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(flags, [HiddenApiFlag(0x11), HiddenApiFlag(2)]);
        let def = dex.class_def(ClassDefIdx(0)).unwrap();
        let class_data = dex.class_data(&def).unwrap().unwrap();
        assert_eq!(member_count(&class_data), Ok(2));
        assert_eq!(
            data.class_flags(ClassDefIdx(0), &class_data)
                .unwrap()
                .unwrap()
                .count(),
            2
        );
        assert!(dex.hiddenapi_flags(ClassDefIdx(1)).is_err());
        let stats = dex.verify().unwrap();
        assert_eq!(stats.hiddenapi_classes, 1);
        // A class without flags, and a file without the section.
        let file = with_section(&[None]);
        let dex = Dex::open(&file).unwrap();
        assert!(dex.hiddenapi_flags(ClassDefIdx(0)).unwrap().is_none());
        assert_eq!(dex.verify().unwrap().hiddenapi_classes, 0);
        let plain = minimal();
        let dex = Dex::open(&plain).unwrap();
        assert!(dex.hiddenapi_data().unwrap().is_none());
        assert!(dex.hiddenapi_flags(ClassDefIdx(0)).unwrap().is_none());
    }
}
