//! Finding a class's `kotlin.Metadata` annotation in a DEX file and reading its
//! elements.

use dexrs_format::bytes::uleb128;
use dexrs_format::{ClassDefItem, Dex, EncodedAnnotation, EncodedValue, Offset, StringIdx, mutf8};

use crate::error::{Error, Result};
use crate::metadata::{KotlinClassMetadata, KotlinHeader, MAX_VERSION_LENGTH};

/// The type descriptor of the `kotlin.Metadata` annotation.
pub const METADATA_DESCRIPTOR: &str = "Lkotlin/Metadata;";

/// The most memory the strings of `d1` and `d2` of one annotation may take once they
/// are copied out of the DEX file: 8 MiB, counting each string as two bytes per byte
/// of its MUTF-8 data (at least as much as its UTF-16 units take) plus the vector that
/// holds it. An annotation may name the same long string any number of times, so the
/// copy is bounded by this rather than by the size of the file. The largest annotation
/// of the real applications this crate is tested on takes 63 KB.
pub const MAX_HEADER_SIZE: usize = 8 << 20;

/// The names of the elements [`KotlinHeader`] reads, in the order of its slots.
const ELEMENTS: [&[u8]; 7] = [b"k", b"mv", b"d1", b"d2", b"xs", b"pn", b"xi"];

/// The elements of the `kotlin.Metadata` annotation of `class_def`, or `None` when the
/// class has none.
pub fn read_header(dex: &Dex<'_>, class_def: &ClassDefItem) -> Result<Option<KotlinHeader>> {
    let Some(directory) = dex.annotations_directory(class_def)? else {
        return Ok(None);
    };
    let Some(set) = directory.class_annotations()? else {
        return Ok(None);
    };
    let Some(item) = set.find(dex, METADATA_DESCRIPTOR)? else {
        return Ok(None);
    };
    KotlinHeader::from_annotation(dex, &item.annotation).map(Some)
}

/// The decoded `kotlin.Metadata` of `class_def`, or `None` when the class has none.
pub fn read_metadata(
    dex: &Dex<'_>,
    class_def: &ClassDefItem,
) -> Result<Option<KotlinClassMetadata>> {
    read_header(dex, class_def)?
        .map(|header| header.decode())
        .transpose()
}

impl KotlinHeader {
    /// Reads the elements of a `kotlin.Metadata` annotation: `k`, `mv`, `d1`, `d2`,
    /// `xs`, `pn` and `xi`. Other elements, such as the old `bv`, are ignored; an
    /// element given twice keeps its last value. Each must have the type
    /// `kotlin.Metadata` declares, and its strings must be well-formed MUTF-8; `xs` and
    /// `pn` must also be valid Unicode. `mv` may hold at most [`MAX_VERSION_LENGTH`]
    /// numbers, and the strings of `d1` and `d2` together at most
    /// [`MAX_HEADER_SIZE`] bytes once copied.
    ///
    /// The annotation is walked once and only the elements it keeps are decoded, once
    /// each. Element names are compared with the seven names above by their first bytes
    /// in the file, so an element named by a long string costs no more than one named
    /// by a short one.
    pub fn from_annotation(dex: &Dex<'_>, annotation: &EncodedAnnotation<'_>) -> Result<Self> {
        let at = annotation.offset();
        let mut values: [Option<EncodedValue<'_>>; ELEMENTS.len()] = [None; ELEMENTS.len()];
        for element in annotation.elements() {
            let element = element?;
            if let Some(slot) = element_slot(dex, element.name)?.and_then(|i| values.get_mut(i)) {
                *slot = Some(element.value);
            }
        }
        let [k, mv, d1, d2, xs, pn, xi] = values;
        let mut left = MAX_HEADER_SIZE;
        Ok(Self {
            kind: k.map(|v| int(&v, "k", at)).transpose()?,
            metadata_version: mv.map(|v| ints(&v, "mv", at)).transpose()?,
            data1: d1
                .map(|v| strings(dex, &v, "d1", at, &mut left))
                .transpose()?
                .unwrap_or_default(),
            data2: d2
                .map(|v| strings(dex, &v, "d2", at, &mut left))
                .transpose()?
                .unwrap_or_default(),
            extra_string: xs.map(|v| text(dex, &v, "xs", at)).transpose()?,
            package_name: pn.map(|v| text(dex, &v, "pn", at)).transpose()?,
            extra_int: xi.map(|v| int(&v, "xi", at)).transpose()?,
        })
    }
}

/// Which of [`ELEMENTS`] the string `name` is, or `None` for another string. It reads
/// at most the first three bytes of the string's data: a string equals one of the
/// names exactly when its data starts with the name and a `NUL`, so no scan for the
/// end of a long string is needed.
fn element_slot(dex: &Dex<'_>, name: StringIdx) -> Result<Option<usize>> {
    let data_off = dex.string_ids().get(name)?.data_off.as_usize();
    let file = dex.bytes();
    let (_, n) = uleb128(file, data_off)?;
    let start = data_off.saturating_add(n);
    Ok(ELEMENTS.iter().position(|element| {
        file.get(start..start.saturating_add(element.len() + 1))
            .is_some_and(|data| data.starts_with(element) && data.last() == Some(&0))
    }))
}

fn int(value: &EncodedValue<'_>, name: &'static str, at: Offset) -> Result<i32> {
    match value {
        EncodedValue::Int(v) => Ok(*v),
        _ => Err(Error::BadElement {
            name,
            expected: "an int",
            at,
        }),
    }
}

/// The numbers of `mv`, at most [`MAX_VERSION_LENGTH`] of them: a longer version is
/// [`Error::BadVersion`] before any number is read.
fn ints(value: &EncodedValue<'_>, name: &'static str, at: Offset) -> Result<Vec<i32>> {
    let bad = Error::BadElement {
        name,
        expected: "an array of ints",
        at,
    };
    let EncodedValue::Array(array) = value else {
        return Err(bad);
    };
    let len = usize::try_from(array.len()).unwrap_or(usize::MAX);
    if len > MAX_VERSION_LENGTH {
        return Err(Error::BadVersion { len });
    }
    array
        .iter()
        .map(|v| match v? {
            EncodedValue::Int(i) => Ok(i),
            _ => Err(bad.clone()),
        })
        .collect()
}

/// The strings of `d1` or `d2`, each as its UTF-16 units, charged to `left`.
fn strings(
    dex: &Dex<'_>,
    value: &EncodedValue<'_>,
    name: &'static str,
    at: Offset,
    left: &mut usize,
) -> Result<Vec<Vec<u16>>> {
    let bad = Error::BadElement {
        name,
        expected: "an array of strings",
        at,
    };
    let EncodedValue::Array(array) = value else {
        return Err(bad);
    };
    let mut out = Vec::new();
    for (index, v) in array.iter().enumerate() {
        let EncodedValue::String(idx) = v? else {
            return Err(bad);
        };
        out.push(units(dex, idx, name, index, at, left)?);
    }
    Ok(out)
}

/// The UTF-16 code units of a string, which must be well-formed MUTF-8 (lone
/// surrogates allowed, as Java strings allow them). Its copy is charged to `left`
/// before it is made: the actual bytes of the string, not its declared length, which
/// nothing has checked.
fn units(
    dex: &Dex<'_>,
    idx: StringIdx,
    element: &'static str,
    index: usize,
    at: Offset,
    left: &mut usize,
) -> Result<Vec<u16>> {
    let s = dex.string(idx)?;
    let cost = s
        .as_bytes()
        .len()
        .saturating_mul(2)
        .saturating_add(size_of::<Vec<u16>>());
    *left = left.checked_sub(cost).ok_or(Error::HeaderTooLarge {
        limit: MAX_HEADER_SIZE,
        at,
    })?;
    if !mutf8::is_valid(s.as_bytes()) {
        return Err(Error::BadString {
            element,
            index,
            at: Some(s.data_offset()),
        });
    }
    Ok(s.utf16_units().collect())
}

fn text(dex: &Dex<'_>, value: &EncodedValue<'_>, name: &'static str, at: Offset) -> Result<String> {
    let EncodedValue::String(idx) = *value else {
        return Err(Error::BadElement {
            name,
            expected: "a string",
            at,
        });
    };
    let s = dex.string(idx)?;
    s.decode().map_err(|_| Error::BadString {
        element: name,
        index: 0,
        at: Some(s.data_offset()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_format::EncodedArray;

    #[test]
    fn int_elements_must_be_ints() {
        let at = Offset(0x40);
        assert_eq!(int(&EncodedValue::Int(48), "xi", at), Ok(48));
        assert_eq!(
            int(&EncodedValue::Short(1), "k", at),
            Err(Error::BadElement {
                name: "k",
                expected: "an int",
                at
            })
        );
        // encoded_array of two VALUE_INTs, 2 and 4.
        let bytes = [2, 0x04, 0x02, 0x04, 0x04];
        let array = EncodedArray::parse(&bytes, Offset(0)).unwrap();
        assert_eq!(ints(&EncodedValue::Array(array), "mv", at), Ok(vec![2, 4]));
        // A string among the ints, and a value that is not an array.
        let bytes = [2, 0x04, 0x02, 0x17, 0x00];
        let array = EncodedArray::parse(&bytes, Offset(0)).unwrap();
        let bad = Err(Error::BadElement {
            name: "mv",
            expected: "an array of ints",
            at,
        });
        assert_eq!(ints(&EncodedValue::Array(array), "mv", at), bad);
        assert_eq!(ints(&EncodedValue::Int(1), "mv", at), bad);
    }

    #[test]
    fn a_truncated_array_is_a_format_error() {
        // Two values declared, one present.
        let bytes = [2, 0x04, 0x02];
        let array = EncodedArray::parse(&bytes, Offset(0)).unwrap();
        assert!(matches!(
            ints(&EncodedValue::Array(array), "mv", Offset(0)),
            Err(Error::Format(_))
        ));
    }
}
