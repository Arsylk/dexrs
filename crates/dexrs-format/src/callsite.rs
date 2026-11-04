//! `call_site_item`: the arguments of an `invoke-custom` bootstrap.
//!
//! A call site is an `encoded_array_item` whose first three values are the
//! bootstrap method handle, the method name and the method type, followed by
//! the extra constant arguments the bootstrap method takes. [`CallSite`]
//! checks the three required values and leaves the rest to its lazy
//! [`extra_args`](CallSite::extra_args) iterator.

use std::fmt;

use crate::Dex;
use crate::encoded::{EncodedArray, EncodedValue, EncodedValues};
use crate::error::{Error, Result};
use crate::ids::{CallSiteIdx, MethodHandleIdx, Offset, ProtoIdx, StringIdx};

/// A decoded `call_site_item`.
#[derive(Clone)]
pub struct CallSite<'a> {
    /// The bootstrap linker method.
    pub method_handle: MethodHandleIdx,
    /// The name of the method to link.
    pub method_name: StringIdx,
    /// The type of the method to link.
    pub proto: ProtoIdx,
    at: Offset,
    len: u32,
    extra: EncodedValues<'a>,
}

impl<'a> CallSite<'a> {
    /// Parses the call site at `at` in `file`, decoding and checking the
    /// three required arguments.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let array = EncodedArray::parse(file, at)?;
        let mut values = array.iter();
        let mut next = |what: &'static str| -> Result<EncodedValue<'a>> {
            values.next().ok_or(Error::Malformed { at, what })?
        };
        let EncodedValue::MethodHandle(method_handle) = next("call site has no method handle")?
        else {
            return Err(Error::Malformed {
                at,
                what: "call site argument 0 is not a method handle",
            });
        };
        let EncodedValue::String(method_name) = next("call site has no method name")? else {
            return Err(Error::Malformed {
                at,
                what: "call site argument 1 is not a string",
            });
        };
        let EncodedValue::MethodType(proto) = next("call site has no method type")? else {
            return Err(Error::Malformed {
                at,
                what: "call site argument 2 is not a method type",
            });
        };
        Ok(Self {
            method_handle,
            method_name,
            proto,
            at,
            len: array.len(),
            extra: values,
        })
    }

    /// Where the item starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Number of arguments, the three required ones included.
    #[must_use]
    pub const fn arg_count(&self) -> u32 {
        self.len
    }

    /// Number of extra arguments after the required three.
    #[must_use]
    pub const fn extra_count(&self) -> u32 {
        self.len - 3
    }

    /// The extra arguments, decoded when reached.
    #[must_use]
    pub fn extra_args(&self) -> EncodedValues<'a> {
        self.extra.clone()
    }
}

impl fmt::Debug for CallSite<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallSite")
            .field("at", &self.at)
            .field("method_handle", &self.method_handle)
            .field("method_name", &self.method_name)
            .field("proto", &self.proto)
            .field("extra_args", &self.extra_count())
            .finish()
    }
}

impl<'a> Dex<'a> {
    /// Call site `idx`, decoded.
    pub fn call_site(&self, idx: CallSiteIdx) -> Result<CallSite<'a>> {
        let id = self.call_site_id(idx)?;
        self.call_site_at(id.call_site_off)
    }

    /// The `call_site_item` at `at`.
    pub fn call_site_at(&self, at: Offset) -> Result<CallSite<'a>> {
        CallSite::parse(self.bytes(), at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoded::build::{array, header, index, sized};
    use crate::encoded::{
        VALUE_DOUBLE, VALUE_INT, VALUE_METHOD_HANDLE, VALUE_METHOD_TYPE, VALUE_NULL, VALUE_STRING,
        VALUE_TYPE,
    };
    use crate::ids::TypeIdx;
    use crate::testfile::{Section, build};

    fn site(extra: &[Vec<u8>]) -> Vec<u8> {
        let mut values = vec![
            index(VALUE_METHOD_HANDLE, 0),
            index(VALUE_STRING, 0),
            index(VALUE_METHOD_TYPE, 0),
        ];
        values.extend_from_slice(extra);
        array(&values)
    }

    #[test]
    fn parses_the_required_and_extra_arguments() {
        let mut file = vec![0xEE; 2];
        file.extend(site(&[
            sized(VALUE_INT, &[7]),
            sized(VALUE_DOUBLE, &[0x40]),
            index(VALUE_TYPE, 3),
            vec![header(VALUE_NULL, 0)],
        ]));
        let cs = CallSite::parse(&file, Offset(2)).unwrap();
        assert_eq!(cs.offset(), Offset(2));
        assert_eq!(cs.method_handle, MethodHandleIdx(0));
        assert_eq!(cs.method_name, StringIdx(0));
        assert_eq!(cs.proto, ProtoIdx(0));
        assert_eq!(cs.arg_count(), 7);
        assert_eq!(cs.extra_count(), 4);
        let extra: Vec<EncodedValue<'_>> = cs.extra_args().map(Result::unwrap).collect();
        assert_eq!(
            extra,
            [
                EncodedValue::Int(7),
                EncodedValue::Double(2.0),
                EncodedValue::Type(TypeIdx(3)),
                EncodedValue::Null,
            ]
        );
        assert_eq!(
            cs.extra_args().count(),
            4,
            "the iterator restarts each time"
        );
        assert_eq!(
            format!("{cs:?}"),
            "CallSite { at: Offset(0x2), method_handle: MethodHandleIdx(0), \
             method_name: StringIdx(0), proto: ProtoIdx(0), extra_args: 4 }"
        );
        let bare = site(&[]);
        let cs = CallSite::parse(&bare, Offset(0)).unwrap();
        assert_eq!(cs.extra_count(), 0);
        assert_eq!(cs.extra_args().next(), None);
    }

    #[test]
    fn missing_or_mistyped_required_arguments_are_errors() {
        let check = |values: &[Vec<u8>], what: &'static str| {
            let bytes = array(values);
            assert_eq!(
                CallSite::parse(&bytes, Offset(0)).map(|_| ()),
                Err(Error::Malformed {
                    at: Offset(0),
                    what
                })
            );
        };
        check(&[], "call site has no method handle");
        check(
            &[index(VALUE_METHOD_HANDLE, 0)],
            "call site has no method name",
        );
        check(
            &[index(VALUE_METHOD_HANDLE, 0), index(VALUE_STRING, 0)],
            "call site has no method type",
        );
        check(
            &[index(VALUE_STRING, 0)],
            "call site argument 0 is not a method handle",
        );
        check(
            &[index(VALUE_METHOD_HANDLE, 0), index(VALUE_METHOD_TYPE, 0)],
            "call site argument 1 is not a string",
        );
        check(
            &[
                index(VALUE_METHOD_HANDLE, 0),
                index(VALUE_STRING, 0),
                index(VALUE_STRING, 0),
            ],
            "call site argument 2 is not a method type",
        );
    }

    #[test]
    fn truncation_is_an_error_at_parse_or_on_iteration() {
        let bytes = site(&[sized(VALUE_INT, &[1, 2])]);
        let required_end = 1 + 2 * 3;
        for cut in 0..required_end {
            assert!(
                matches!(
                    CallSite::parse(&bytes[..cut], Offset(0)),
                    Err(Error::Truncated { .. })
                ),
                "cut at {cut}"
            );
        }
        for cut in required_end..bytes.len() {
            let cs = CallSite::parse(&bytes[..cut], Offset(0)).unwrap();
            assert!(
                matches!(cs.extra_args().next(), Some(Err(Error::Truncated { .. }))),
                "cut at {cut}"
            );
        }
        assert!(CallSite::parse(&bytes, Offset(0)).is_ok());
    }

    #[test]
    fn call_sites_are_found_through_the_table() {
        // A version 038 file with one method handle (invoke-static method 0),
        // one call site whose array sits in an encoded array section.
        let site_bytes = site(&[sized(VALUE_INT, &[3])]);
        let mut handles = Vec::new();
        handles.extend(4u16.to_le_bytes());
        handles.extend(0u16.to_le_bytes());
        handles.extend(0u16.to_le_bytes());
        handles.extend(0u16.to_le_bytes());
        // The array's offset is patched once the layout is known.
        let file = build(
            *b"038",
            vec![
                Section {
                    kind: 0x0007,
                    size: 1,
                    align: 4,
                    bytes: 0u32.to_le_bytes().to_vec(),
                },
                Section {
                    kind: 0x0008,
                    size: 1,
                    align: 4,
                    bytes: handles,
                },
                Section {
                    kind: 0x2005,
                    size: 1,
                    align: 1,
                    bytes: site_bytes.clone(),
                },
            ],
        );
        let mut file = file;
        let (ids_off, array_off) = {
            let dex = Dex::open(&file).unwrap();
            let map = dex.map_list().unwrap();
            (
                map.find(crate::MapItemType::CallSiteIdItem).unwrap().offset,
                map.find(crate::MapItemType::EncodedArrayItem)
                    .unwrap()
                    .offset,
            )
        };
        crate::testfile::patch32(&mut file, ids_off.as_usize(), array_off.0);
        let dex = Dex::open(&file).unwrap();
        assert_eq!(dex.call_site_ids().len(), 1);
        let cs = dex.call_site(CallSiteIdx(0)).unwrap();
        assert_eq!(cs.offset(), array_off);
        assert_eq!(cs.extra_args().next(), Some(Ok(EncodedValue::Int(3))));
        assert_eq!(dex.call_site_at(array_off).unwrap().arg_count(), 4);
        assert!(matches!(
            dex.call_site(CallSiteIdx(1)),
            Err(Error::IndexOutOfRange { .. })
        ));
        let stats = dex.verify().unwrap();
        assert_eq!(
            (stats.call_site_ids, stats.call_sites, stats.method_handles),
            (1, 1, 1)
        );
    }
}
