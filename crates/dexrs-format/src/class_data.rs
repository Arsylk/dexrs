//! `class_data_item`: the fields and methods a class defines.
//!
//! The item holds four ULEB128 counts followed by four lists of encoded
//! fields and methods. Member indices are delta encoded within each list;
//! the iterators here resolve the deltas, so every item carries its absolute
//! `field_ids` or `method_ids` index.

use std::fmt;
use std::iter::Chain;

use crate::access::AccessFlags;
use crate::bytes::{Cursor, off, uleb128};
use crate::error::{Error, Result};
use crate::ids::{FieldIdx, MethodIdx, Offset};

/// An `encoded_field` with its index resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EncodedField {
    /// The field.
    pub field_idx: FieldIdx,
    /// Access flags.
    pub access: AccessFlags,
}

/// An `encoded_method` with its index resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EncodedMethod {
    /// The method.
    pub method_idx: MethodIdx,
    /// Access flags.
    pub access: AccessFlags,
    /// Offset of the `code_item`, or `None` for abstract and native methods.
    pub code_off: Option<Offset>,
}

/// A `class_data_item`.
///
/// Parsing decodes the whole item once to find where each list starts and
/// to validate every LEB128 value, so the list iterators cannot fail on
/// encoding; they can still fail when a delta overflows.
#[derive(Clone, Copy)]
pub struct ClassData<'a> {
    file: &'a [u8],
    at: Offset,
    sizes: [u32; 4],
    starts: [usize; 4],
    end: usize,
}

impl<'a> ClassData<'a> {
    /// Parses the item at `at` in `file`.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let mut c = Cursor::new(file, at.as_usize());
        let sizes = [c.uleb128()?, c.uleb128()?, c.uleb128()?, c.uleb128()?];
        let mut starts = [0usize; 4];
        for (start, (list, &count)) in starts.iter_mut().zip(sizes.iter().enumerate()) {
            *start = c.pos();
            let values_per_item = if list < 2 { 2 } else { 3 };
            for _ in 0..count {
                for _ in 0..values_per_item {
                    c.uleb128()?;
                }
            }
        }
        Ok(Self {
            file,
            at,
            sizes,
            starts,
            end: c.pos(),
        })
    }

    /// Where the item starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Size of the item in bytes.
    #[must_use]
    pub const fn byte_len(&self) -> usize {
        self.end - self.at.as_usize()
    }

    /// `static_fields_size`.
    #[must_use]
    pub const fn static_fields_size(&self) -> u32 {
        self.sizes[0]
    }

    /// `instance_fields_size`.
    #[must_use]
    pub const fn instance_fields_size(&self) -> u32 {
        self.sizes[1]
    }

    /// `direct_methods_size`.
    #[must_use]
    pub const fn direct_methods_size(&self) -> u32 {
        self.sizes[2]
    }

    /// `virtual_methods_size`.
    #[must_use]
    pub const fn virtual_methods_size(&self) -> u32 {
        self.sizes[3]
    }

    /// The static fields, in file order.
    #[must_use]
    pub fn static_fields(&self) -> EncodedFields<'a> {
        EncodedFields {
            file: self.file,
            pos: self.starts[0],
            remaining: self.sizes[0],
            prev: None,
        }
    }

    /// The instance fields, in file order.
    #[must_use]
    pub fn instance_fields(&self) -> EncodedFields<'a> {
        EncodedFields {
            file: self.file,
            pos: self.starts[1],
            remaining: self.sizes[1],
            prev: None,
        }
    }

    /// The direct (static, private and constructor) methods, in file order.
    #[must_use]
    pub fn direct_methods(&self) -> EncodedMethods<'a> {
        EncodedMethods {
            file: self.file,
            pos: self.starts[2],
            remaining: self.sizes[2],
            prev: None,
        }
    }

    /// The virtual methods, in file order.
    #[must_use]
    pub fn virtual_methods(&self) -> EncodedMethods<'a> {
        EncodedMethods {
            file: self.file,
            pos: self.starts[3],
            remaining: self.sizes[3],
            prev: None,
        }
    }

    /// Static then instance fields: the order `hiddenapi_class_data_item`
    /// and annotations directories use.
    pub fn fields(&self) -> Chain<EncodedFields<'a>, EncodedFields<'a>> {
        self.static_fields().chain(self.instance_fields())
    }

    /// Direct then virtual methods.
    pub fn methods(&self) -> Chain<EncodedMethods<'a>, EncodedMethods<'a>> {
        self.direct_methods().chain(self.virtual_methods())
    }
}

impl fmt::Debug for ClassData<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClassData")
            .field("at", &self.at)
            .field("static_fields", &self.sizes[0])
            .field("instance_fields", &self.sizes[1])
            .field("direct_methods", &self.sizes[2])
            .field("virtual_methods", &self.sizes[3])
            .field("byte_len", &self.byte_len())
            .finish()
    }
}

/// Decodes one ULEB128 at `pos`, advancing it.
#[inline]
fn next_uleb(file: &[u8], pos: &mut usize) -> Result<u32> {
    let (v, n) = uleb128(file, *pos)?;
    *pos += n;
    Ok(v)
}

/// Resolves a delta-encoded index.
#[inline]
fn resolve(prev: Option<u32>, diff: u32, at: usize) -> Result<u32> {
    match prev {
        None => Ok(diff),
        Some(p) => p.checked_add(diff).ok_or(Error::Malformed {
            at: off(at),
            what: "index delta overflows",
        }),
    }
}

/// Iterator over one list of encoded fields.
#[derive(Clone)]
pub struct EncodedFields<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
    prev: Option<u32>,
}

impl Iterator for EncodedFields<'_> {
    type Item = Result<EncodedField>;

    fn next(&mut self) -> Option<Result<EncodedField>> {
        if self.remaining == 0 {
            return None;
        }
        let at = self.pos;
        let item = (|| {
            let diff = next_uleb(self.file, &mut self.pos)?;
            let access = AccessFlags(next_uleb(self.file, &mut self.pos)?);
            let idx = resolve(self.prev, diff, at)?;
            self.prev = Some(idx);
            Ok(EncodedField {
                field_idx: FieldIdx(idx),
                access,
            })
        })();
        self.remaining = if item.is_ok() { self.remaining - 1 } else { 0 };
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.remaining as usize))
    }
}

impl std::iter::FusedIterator for EncodedFields<'_> {}

impl fmt::Debug for EncodedFields<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncodedFields")
            .field("at", &off(self.pos))
            .field("remaining", &self.remaining)
            .field("prev", &self.prev)
            .finish()
    }
}

/// Iterator over one list of encoded methods.
#[derive(Clone)]
pub struct EncodedMethods<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
    prev: Option<u32>,
}

impl Iterator for EncodedMethods<'_> {
    type Item = Result<EncodedMethod>;

    fn next(&mut self) -> Option<Result<EncodedMethod>> {
        if self.remaining == 0 {
            return None;
        }
        let at = self.pos;
        let item = (|| {
            let diff = next_uleb(self.file, &mut self.pos)?;
            let access = AccessFlags(next_uleb(self.file, &mut self.pos)?);
            let code_off = Offset(next_uleb(self.file, &mut self.pos)?).non_zero();
            let idx = resolve(self.prev, diff, at)?;
            self.prev = Some(idx);
            Ok(EncodedMethod {
                method_idx: MethodIdx(idx),
                access,
                code_off,
            })
        })();
        self.remaining = if item.is_ok() { self.remaining - 1 } else { 0 };
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.remaining as usize))
    }
}

impl std::iter::FusedIterator for EncodedMethods<'_> {}

impl fmt::Debug for EncodedMethods<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncodedMethods")
            .field("at", &off(self.pos))
            .field("remaining", &self.remaining)
            .field("prev", &self.prev)
            .finish()
    }
}

/// Builds a `class_data_item` for tests from `(diff, access)` fields and
/// `(diff, access, code_off)` methods.
#[cfg(test)]
pub(crate) fn class_data_bytes(
    static_fields: &[(u32, u32)],
    instance_fields: &[(u32, u32)],
    direct_methods: &[(u32, u32, u32)],
    virtual_methods: &[(u32, u32, u32)],
) -> Vec<u8> {
    use crate::bytes::encode_uleb128;
    let mut out = Vec::new();
    for n in [
        static_fields.len(),
        instance_fields.len(),
        direct_methods.len(),
        virtual_methods.len(),
    ] {
        encode_uleb128(n as u32, &mut out);
    }
    for &(diff, access) in static_fields.iter().chain(instance_fields) {
        encode_uleb128(diff, &mut out);
        encode_uleb128(access, &mut out);
    }
    for &(diff, access, code) in direct_methods.iter().chain(virtual_methods) {
        encode_uleb128(diff, &mut out);
        encode_uleb128(access, &mut out);
        encode_uleb128(code, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_deltas_per_list() {
        let mut file = vec![0xEE; 5];
        let item = class_data_bytes(
            &[(3, 0x9), (2, 0x1A)],
            &[(0, 0x2), (1, 0x2)],
            &[(0, 0x1_0001, 0x100), (4, 0x8, 0)],
            &[(7, 0x1, 0x200)],
        );
        file.extend(&item);
        file.extend([0xEE; 3]);
        let cd = ClassData::parse(&file, Offset(5)).unwrap();
        assert_eq!(cd.offset(), Offset(5));
        assert_eq!(cd.byte_len(), item.len());
        assert_eq!(cd.static_fields_size(), 2);
        assert_eq!(cd.instance_fields_size(), 2);
        assert_eq!(cd.direct_methods_size(), 2);
        assert_eq!(cd.virtual_methods_size(), 1);
        let s: Vec<EncodedField> = cd.static_fields().map(Result::unwrap).collect();
        assert_eq!(
            s,
            [
                EncodedField {
                    field_idx: FieldIdx(3),
                    access: AccessFlags(0x9)
                },
                EncodedField {
                    field_idx: FieldIdx(5),
                    access: AccessFlags(0x1A)
                },
            ]
        );
        let i: Vec<FieldIdx> = cd.instance_fields().map(|f| f.unwrap().field_idx).collect();
        assert_eq!(i, [FieldIdx(0), FieldIdx(1)], "deltas restart in each list");
        let d: Vec<EncodedMethod> = cd.direct_methods().map(Result::unwrap).collect();
        assert_eq!(
            d,
            [
                EncodedMethod {
                    method_idx: MethodIdx(0),
                    access: AccessFlags(0x1_0001),
                    code_off: Some(Offset(0x100)),
                },
                EncodedMethod {
                    method_idx: MethodIdx(4),
                    access: AccessFlags(0x8),
                    code_off: None
                },
            ]
        );
        let v: Vec<EncodedMethod> = cd.virtual_methods().map(Result::unwrap).collect();
        assert_eq!(v[0].method_idx, MethodIdx(7));
        assert_eq!(v[0].code_off, Some(Offset(0x200)));
        assert_eq!(cd.fields().count(), 4);
        assert_eq!(cd.methods().count(), 3);
        assert_eq!(cd.static_fields().size_hint(), (0, Some(2)));
    }

    #[test]
    fn empty_item_has_no_members() {
        let file = [0, 0, 0, 0];
        let cd = ClassData::parse(&file, Offset(0)).unwrap();
        assert_eq!(cd.byte_len(), 4);
        assert!(cd.static_fields().next().is_none());
        assert!(cd.instance_fields().next().is_none());
        assert!(cd.direct_methods().next().is_none());
        assert!(cd.virtual_methods().next().is_none());
    }

    #[test]
    fn truncation_and_bad_leb128_fail_at_parse() {
        let item = class_data_bytes(&[(1, 1)], &[], &[(2, 2, 2)], &[]);
        for cut in 0..item.len() {
            let err = ClassData::parse(&item[..cut], Offset(0)).unwrap_err();
            assert!(
                matches!(err, Error::Truncated { .. }),
                "cut at {cut}: {err}"
            );
        }
        // A five-byte delta whose last byte has its continuation bit set
        // ends after five bytes, as ART reads it.
        let long = [1, 0, 0, 0, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00, 0x01];
        let data = ClassData::parse(&long, Offset(0)).unwrap();
        assert_eq!(data.byte_len(), 10);
        assert_eq!(
            data.static_fields().collect::<Vec<_>>(),
            [Ok(EncodedField {
                field_idx: FieldIdx(0),
                access: AccessFlags(0)
            })]
        );
        // A hostile count runs into the end of the file instead of looping.
        let hostile = [0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0, 0, 0, 1, 1];
        assert!(matches!(
            ClassData::parse(&hostile, Offset(0)),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn delta_overflow_is_an_error_not_a_wrap() {
        let item = class_data_bytes(
            &[(u32::MAX, 0), (1, 0)],
            &[],
            &[],
            &[(u32::MAX, 0, 0), (1, 0, 0)],
        );
        let cd = ClassData::parse(&item, Offset(0)).unwrap();
        let mut it = cd.static_fields();
        assert_eq!(it.next().unwrap().unwrap().field_idx, FieldIdx(u32::MAX));
        let second_at = 4 + 5 + 1;
        assert_eq!(
            it.next(),
            Some(Err(Error::Malformed {
                at: Offset(second_at),
                what: "index delta overflows"
            }))
        );
        assert_eq!(it.next(), None, "the iterator fuses after an error");
        let mut it = cd.virtual_methods();
        assert!(it.next().unwrap().is_ok());
        assert!(matches!(it.next(), Some(Err(Error::Malformed { .. }))));
        assert_eq!(it.next(), None);
    }
}
