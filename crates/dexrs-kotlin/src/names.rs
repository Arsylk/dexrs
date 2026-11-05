//! The string table of JVM metadata: how the protobuf messages' string indices become
//! names, through the records of [`PbStringTableTypes`] and the strings of `d2`.
//!
//! This is `JvmNameResolverBase` of the Kotlin compiler. Index `i` names the `i`-th
//! string of the table, where each record stands for [`range`](PbStringTableRecord::range)
//! consecutive strings. The record decides the string: its own `string` if it has one,
//! else the predefined string it names, else `d2[i]`. Then, in this order, a substring
//! is taken if `substring_index` holds a valid range, a character is replaced if
//! `replace_char` names two, and the record's operation is applied. All of this works
//! on UTF-16 code units, as the compiler's Java strings do, and the result must be
//! valid Unicode.
//!
//! Records are not expanded: the resolver keeps the running total of their ranges and
//! finds a record by binary search, so a record claiming two billion strings costs
//! nothing.

use std::borrow::Cow;

use crate::error::{Error, Result};
use crate::schema::{PbStringOperation, PbStringTableRecord, PbStringTableTypes};

/// The predefined strings that a record can name by index: `kotlin/Any` is 0 and
/// `kotlin/String` is 14 (`JvmNameResolverBase.PREDEFINED_STRINGS`).
pub const PREDEFINED_STRINGS: [&str; 44] = [
    "kotlin/Any",
    "kotlin/Nothing",
    "kotlin/Unit",
    "kotlin/Throwable",
    "kotlin/Number",
    "kotlin/Byte",
    "kotlin/Double",
    "kotlin/Float",
    "kotlin/Int",
    "kotlin/Long",
    "kotlin/Short",
    "kotlin/Boolean",
    "kotlin/Char",
    "kotlin/CharSequence",
    "kotlin/String",
    "kotlin/Comparable",
    "kotlin/Enum",
    "kotlin/Array",
    "kotlin/ByteArray",
    "kotlin/DoubleArray",
    "kotlin/FloatArray",
    "kotlin/IntArray",
    "kotlin/LongArray",
    "kotlin/ShortArray",
    "kotlin/BooleanArray",
    "kotlin/CharArray",
    "kotlin/Cloneable",
    "kotlin/Annotation",
    "kotlin/collections/Iterable",
    "kotlin/collections/MutableIterable",
    "kotlin/collections/Collection",
    "kotlin/collections/MutableCollection",
    "kotlin/collections/List",
    "kotlin/collections/MutableList",
    "kotlin/collections/Set",
    "kotlin/collections/MutableSet",
    "kotlin/collections/Map",
    "kotlin/collections/MutableMap",
    "kotlin/collections/Map.Entry",
    "kotlin/collections/MutableMap.MutableEntry",
    "kotlin/collections/Iterator",
    "kotlin/collections/MutableIterator",
    "kotlin/collections/ListIterator",
    "kotlin/collections/MutableListIterator",
];

const DOLLAR: u16 = b'$' as u16;
const DOT: u16 = b'.' as u16;

/// Resolves the string indices of one metadata.
#[derive(Clone, Debug)]
pub struct JvmNameResolver<'a> {
    strings: &'a [Vec<u16>],
    records: &'a [PbStringTableRecord],
    /// `ends[r]` is the number of strings records `0..=r` stand for.
    ends: Vec<u64>,
    /// The indices of local class names, sorted.
    local_names: Vec<i32>,
}

impl<'a> JvmNameResolver<'a> {
    /// A resolver over the string table `types` and the strings of `d2`, each given as
    /// its UTF-16 code units.
    #[must_use]
    pub fn new(types: &'a PbStringTableTypes, strings: &'a [Vec<u16>]) -> Self {
        let mut total = 0u64;
        let ends = types
            .record
            .iter()
            .map(|r| {
                // A range of zero or less stands for no string, as Kotlin's
                // `repeat(range)` adds none.
                total += u64::try_from(r.range()).unwrap_or(0);
                total
            })
            .collect();
        let mut local_names = types.local_name.clone();
        local_names.sort_unstable();
        local_names.dedup();
        Self {
            strings,
            records: &types.record,
            ends,
            local_names,
        }
    }

    /// The number of indices that name a string.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.ends.last().copied().unwrap_or(0)
    }

    /// Whether no index names a string.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The string with index `index`.
    pub fn string(&self, index: i32) -> Result<String> {
        String::from_utf16(&self.resolve(index)?).map_err(|_| Error::BadName { index })
    }

    /// The qualified class name with index `index`: the string itself
    /// (`getQualifiedClassName`).
    pub fn qualified_class_name(&self, index: i32) -> Result<String> {
        self.string(index)
    }

    /// The class name with index `index`, prefixed with `.` when the string table lists
    /// it as the name of a local class or anonymous object.
    pub fn class_name(&self, index: i32) -> Result<String> {
        let name = self.string(index)?;
        Ok(if self.is_local_class_name(index) {
            format!(".{name}")
        } else {
            name
        })
    }

    /// Whether the string table lists `index` as the name of a local class or
    /// anonymous object.
    #[must_use]
    pub fn is_local_class_name(&self, index: i32) -> bool {
        self.local_names.binary_search(&index).is_ok()
    }

    /// The UTF-16 code units of the string with index `index`.
    pub fn units(&self, index: i32) -> Result<Vec<u16>> {
        self.resolve(index).map(Cow::into_owned)
    }

    /// The UTF-16 code units of the string with index `index`, borrowed from `d2` when
    /// the record leaves them unchanged, so that resolving a name copies it at most
    /// once.
    fn resolve(&self, index: i32) -> Result<Cow<'a, [u16]>> {
        let total = self.len();
        let out_of_range = || Error::StringIndex {
            index,
            len: usize::try_from(total).unwrap_or(usize::MAX),
        };
        let i = u64::try_from(index)
            .ok()
            .filter(|&i| i < total)
            .ok_or_else(out_of_range)?;
        let record = self
            .records
            .get(self.ends.partition_point(|&end| end <= i))
            .ok_or_else(out_of_range)?;
        let predefined = record
            .predefined_index
            .and_then(|p| usize::try_from(p).ok())
            .and_then(|p| PREDEFINED_STRINGS.get(p));
        let mut s: Cow<'a, [u16]> = if let Some(own) = &record.string {
            Cow::Owned(own.encode_utf16().collect())
        } else if let Some(p) = predefined {
            Cow::Owned(p.encode_utf16().collect())
        } else {
            Cow::Borrowed(
                usize::try_from(i)
                    .ok()
                    .and_then(|i| self.strings.get(i))
                    .ok_or(Error::StringIndex {
                        index,
                        len: self.strings.len(),
                    })?,
            )
        };
        if let [begin, end, ..] = record.substring_index[..] {
            if let (Ok(b), Ok(e)) = (usize::try_from(begin), usize::try_from(end)) {
                if b <= e && e <= s.len() {
                    s = slice(s, b, e);
                }
            }
        }
        if let [from, to, ..] = record.replace_char[..] {
            // Kotlin's Int.toChar() keeps the low sixteen bits.
            let (from, to) = (from as u16, to as u16);
            if from != to && s.contains(&from) {
                for u in s.to_mut() {
                    if *u == from {
                        *u = to;
                    }
                }
            }
        }
        match record.operation() {
            PbStringOperation::None => {}
            PbStringOperation::InternalToClassId => replace_dollars(&mut s),
            PbStringOperation::DescToClassId => {
                if s.len() >= 2 {
                    let end = s.len() - 1;
                    s = slice(s, 1, end);
                }
                replace_dollars(&mut s);
            }
        }
        Ok(s)
    }
}

/// `s[begin..end]`, which must be in range.
fn slice(s: Cow<'_, [u16]>, begin: usize, end: usize) -> Cow<'_, [u16]> {
    match s {
        Cow::Borrowed(b) => Cow::Borrowed(b.get(begin..end).unwrap_or(&[])),
        Cow::Owned(mut v) => {
            v.truncate(end);
            v.drain(..begin.min(v.len()));
            Cow::Owned(v)
        }
    }
}

fn replace_dollars(s: &mut Cow<'_, [u16]>) {
    if s.contains(&DOLLAR) {
        for u in s.to_mut() {
            if *u == DOLLAR {
                *u = DOT;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn record() -> PbStringTableRecord {
        PbStringTableRecord::default()
    }

    #[test]
    fn predefined_strings_are_kotlins_list() {
        assert_eq!(PREDEFINED_STRINGS[0], "kotlin/Any");
        assert_eq!(PREDEFINED_STRINGS[14], "kotlin/String");
        assert_eq!(PREDEFINED_STRINGS[17], "kotlin/Array");
        assert_eq!(PREDEFINED_STRINGS[38], "kotlin/collections/Map.Entry");
        assert_eq!(
            PREDEFINED_STRINGS[43],
            "kotlin/collections/MutableListIterator"
        );
    }

    #[test]
    fn records_stand_for_ranges_of_strings() {
        let types = PbStringTableTypes {
            record: vec![
                PbStringTableRecord {
                    range: Some(2),
                    string: Some("own".into()),
                    ..record()
                },
                record(),
                PbStringTableRecord {
                    predefined_index: Some(14),
                    ..record()
                },
                // A predefined index past the list falls back to d2.
                PbStringTableRecord {
                    predefined_index: Some(44),
                    ..record()
                },
                // Ranges of zero or less stand for nothing.
                PbStringTableRecord {
                    range: Some(0),
                    string: Some("never".into()),
                    ..record()
                },
                PbStringTableRecord {
                    range: Some(-3),
                    string: Some("never".into()),
                    ..record()
                },
                PbStringTableRecord {
                    string: Some("last".into()),
                    ..record()
                },
            ],
            local_name: vec![],
        };
        let d2: Vec<Vec<u16>> = ["a", "b", "c", "d", "e", "f"].map(utf16).to_vec();
        let r = JvmNameResolver::new(&types, &d2);
        assert_eq!(r.len(), 6);
        let all: Vec<String> = (0..6).map(|i| r.string(i).unwrap()).collect();
        assert_eq!(all, ["own", "own", "c", "kotlin/String", "e", "last"]);
        assert_eq!(r.string(6), Err(Error::StringIndex { index: 6, len: 6 }));
        assert_eq!(r.string(-1), Err(Error::StringIndex { index: -1, len: 6 }));
    }

    #[test]
    fn a_string_from_d2_needs_d2_to_have_it() {
        let types = PbStringTableTypes {
            record: vec![PbStringTableRecord {
                range: Some(3),
                ..record()
            }],
            local_name: vec![],
        };
        let d2 = vec![utf16("x")];
        let r = JvmNameResolver::new(&types, &d2);
        assert_eq!(r.string(0).unwrap(), "x");
        assert_eq!(r.string(2), Err(Error::StringIndex { index: 2, len: 1 }));
        // No records: nothing resolves, whatever d2 holds.
        let empty = PbStringTableTypes::default();
        let r = JvmNameResolver::new(&empty, &d2);
        assert!(r.is_empty());
        assert_eq!(r.string(0), Err(Error::StringIndex { index: 0, len: 0 }));
    }

    #[test]
    fn huge_ranges_are_not_expanded() {
        let types = PbStringTableTypes {
            record: vec![
                PbStringTableRecord {
                    range: Some(i32::MAX),
                    predefined_index: Some(2),
                    ..record()
                },
                PbStringTableRecord {
                    range: Some(i32::MAX),
                    string: Some("second".into()),
                    ..record()
                },
            ],
            local_name: vec![],
        };
        let r = JvmNameResolver::new(&types, &[]);
        assert_eq!(r.len(), 2 * u64::from(i32::MAX.unsigned_abs()));
        assert_eq!(r.string(0).unwrap(), "kotlin/Unit");
        assert_eq!(r.string(i32::MAX - 1).unwrap(), "kotlin/Unit");
        // The largest int32 index is the first string of the second record; the rest
        // of that record is out of reach, as it is in Kotlin.
        assert_eq!(r.string(i32::MAX).unwrap(), "second");
    }

    #[test]
    fn substring_replace_and_operations_apply_in_order() {
        let rec = |substring: &[i32], replace: &[i32], op: PbStringOperation| PbStringTableRecord {
            substring_index: substring.to_vec(),
            replace_char: replace.to_vec(),
            operation: Some(op),
            ..record()
        };
        let types = PbStringTableTypes {
            record: vec![
                // Substring, then the replacement: "Lfoo/Bar$Baz;" -> "foo/Bar$Baz" -> ...
                rec(
                    &[1, 12],
                    &[i32::from(b'/'), i32::from(b'.')],
                    PbStringOperation::None,
                ),
                rec(&[], &[], PbStringOperation::InternalToClassId),
                rec(&[], &[], PbStringOperation::DescToClassId),
                // An invalid range leaves the string alone; one index is not a range.
                rec(&[3, 2], &[], PbStringOperation::None),
                rec(&[0, 99], &[], PbStringOperation::None),
                rec(&[1], &[65], PbStringOperation::None),
                // DESC_TO_CLASS_ID keeps a string shorter than two units.
                rec(&[], &[], PbStringOperation::DescToClassId),
                // The replaced character is the low sixteen bits of the int.
                rec(&[], &[0x1_0061, 0x62], PbStringOperation::None),
            ],
            local_name: vec![],
        };
        let d2: Vec<Vec<u16>> = [
            "Lfoo/Bar$Baz;",
            "java/util/Map$Entry",
            "Ljava/util/Map$Entry;",
            "abcd",
            "abcd",
            "abcd",
            "$",
            "banana",
        ]
        .map(utf16)
        .to_vec();
        let r = JvmNameResolver::new(&types, &d2);
        let all: Vec<String> = (0..8).map(|i| r.string(i).unwrap()).collect();
        assert_eq!(
            all,
            [
                "foo.Bar$Baz",
                "java/util/Map.Entry",
                "java/util/Map.Entry",
                "abcd",
                "abcd",
                "abcd",
                ".",
                "bbnbnb"
            ]
        );
    }

    #[test]
    fn local_class_names_get_a_dot() {
        let types = PbStringTableTypes {
            record: vec![PbStringTableRecord {
                range: Some(2),
                ..record()
            }],
            local_name: vec![1, 1],
        };
        let d2 = vec![utf16("a/B"), utf16("a/C")];
        let r = JvmNameResolver::new(&types, &d2);
        assert_eq!(r.class_name(0).unwrap(), "a/B");
        assert_eq!(r.class_name(1).unwrap(), ".a/C");
        assert_eq!(r.qualified_class_name(1).unwrap(), "a/C");
        assert!(r.is_local_class_name(1) && !r.is_local_class_name(0));
    }

    #[test]
    fn names_must_be_valid_unicode() {
        // A substring that splits a surrogate pair, and a lone surrogate from d2.
        let types = PbStringTableTypes {
            record: vec![
                PbStringTableRecord {
                    substring_index: vec![0, 1],
                    ..record()
                },
                record(),
            ],
            local_name: vec![],
        };
        let d2 = vec![utf16("\u{1F600}x"), vec![0xD800]];
        let r = JvmNameResolver::new(&types, &d2);
        assert_eq!(r.string(0), Err(Error::BadName { index: 0 }));
        assert_eq!(r.units(0).unwrap(), [0xD83D]);
        assert_eq!(r.string(1), Err(Error::BadName { index: 1 }));
    }
}
