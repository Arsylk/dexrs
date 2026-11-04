//! `map_list` and `map_item`: the table of contents of a DEX file.

use std::fmt;

use crate::bytes::{read_u32, slice};
use crate::error::{Error, Result};
use crate::ids::Offset;

/// Size of one `map_item` in bytes.
pub const MAP_ITEM_SIZE: usize = 12;

/// The `type` of a `map_item`: which kind of item a section holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MapItemType {
    /// `TYPE_HEADER_ITEM` (0x0000).
    HeaderItem,
    /// `TYPE_STRING_ID_ITEM` (0x0001).
    StringIdItem,
    /// `TYPE_TYPE_ID_ITEM` (0x0002).
    TypeIdItem,
    /// `TYPE_PROTO_ID_ITEM` (0x0003).
    ProtoIdItem,
    /// `TYPE_FIELD_ID_ITEM` (0x0004).
    FieldIdItem,
    /// `TYPE_METHOD_ID_ITEM` (0x0005).
    MethodIdItem,
    /// `TYPE_CLASS_DEF_ITEM` (0x0006).
    ClassDefItem,
    /// `TYPE_CALL_SITE_ID_ITEM` (0x0007).
    CallSiteIdItem,
    /// `TYPE_METHOD_HANDLE_ITEM` (0x0008).
    MethodHandleItem,
    /// `TYPE_MAP_LIST` (0x1000).
    MapList,
    /// `TYPE_TYPE_LIST` (0x1001).
    TypeList,
    /// `TYPE_ANNOTATION_SET_REF_LIST` (0x1002).
    AnnotationSetRefList,
    /// `TYPE_ANNOTATION_SET_ITEM` (0x1003).
    AnnotationSetItem,
    /// `TYPE_CLASS_DATA_ITEM` (0x2000).
    ClassDataItem,
    /// `TYPE_CODE_ITEM` (0x2001).
    CodeItem,
    /// `TYPE_STRING_DATA_ITEM` (0x2002).
    StringDataItem,
    /// `TYPE_DEBUG_INFO_ITEM` (0x2003).
    DebugInfoItem,
    /// `TYPE_ANNOTATION_ITEM` (0x2004).
    AnnotationItem,
    /// `TYPE_ENCODED_ARRAY_ITEM` (0x2005).
    EncodedArrayItem,
    /// `TYPE_ANNOTATIONS_DIRECTORY_ITEM` (0x2006).
    AnnotationsDirectoryItem,
    /// `TYPE_HIDDENAPI_CLASS_DATA_ITEM` (0xF000).
    HiddenapiClassDataItem,
    /// A type code the format does not define.
    Unknown(u16),
}

impl MapItemType {
    /// Every defined type, in the order of their codes.
    pub const ALL: [Self; 21] = [
        Self::HeaderItem,
        Self::StringIdItem,
        Self::TypeIdItem,
        Self::ProtoIdItem,
        Self::FieldIdItem,
        Self::MethodIdItem,
        Self::ClassDefItem,
        Self::CallSiteIdItem,
        Self::MethodHandleItem,
        Self::MapList,
        Self::TypeList,
        Self::AnnotationSetRefList,
        Self::AnnotationSetItem,
        Self::ClassDataItem,
        Self::CodeItem,
        Self::StringDataItem,
        Self::DebugInfoItem,
        Self::AnnotationItem,
        Self::EncodedArrayItem,
        Self::AnnotationsDirectoryItem,
        Self::HiddenapiClassDataItem,
    ];

    /// Decodes a `type` field.
    #[must_use]
    pub const fn from_code(code: u16) -> Self {
        match code {
            0x0000 => Self::HeaderItem,
            0x0001 => Self::StringIdItem,
            0x0002 => Self::TypeIdItem,
            0x0003 => Self::ProtoIdItem,
            0x0004 => Self::FieldIdItem,
            0x0005 => Self::MethodIdItem,
            0x0006 => Self::ClassDefItem,
            0x0007 => Self::CallSiteIdItem,
            0x0008 => Self::MethodHandleItem,
            0x1000 => Self::MapList,
            0x1001 => Self::TypeList,
            0x1002 => Self::AnnotationSetRefList,
            0x1003 => Self::AnnotationSetItem,
            0x2000 => Self::ClassDataItem,
            0x2001 => Self::CodeItem,
            0x2002 => Self::StringDataItem,
            0x2003 => Self::DebugInfoItem,
            0x2004 => Self::AnnotationItem,
            0x2005 => Self::EncodedArrayItem,
            0x2006 => Self::AnnotationsDirectoryItem,
            0xF000 => Self::HiddenapiClassDataItem,
            other => Self::Unknown(other),
        }
    }

    /// The `type` value.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::HeaderItem => 0x0000,
            Self::StringIdItem => 0x0001,
            Self::TypeIdItem => 0x0002,
            Self::ProtoIdItem => 0x0003,
            Self::FieldIdItem => 0x0004,
            Self::MethodIdItem => 0x0005,
            Self::ClassDefItem => 0x0006,
            Self::CallSiteIdItem => 0x0007,
            Self::MethodHandleItem => 0x0008,
            Self::MapList => 0x1000,
            Self::TypeList => 0x1001,
            Self::AnnotationSetRefList => 0x1002,
            Self::AnnotationSetItem => 0x1003,
            Self::ClassDataItem => 0x2000,
            Self::CodeItem => 0x2001,
            Self::StringDataItem => 0x2002,
            Self::DebugInfoItem => 0x2003,
            Self::AnnotationItem => 0x2004,
            Self::EncodedArrayItem => 0x2005,
            Self::AnnotationsDirectoryItem => 0x2006,
            Self::HiddenapiClassDataItem => 0xF000,
            Self::Unknown(v) => v,
        }
    }

    /// Whether the format defines this type.
    #[must_use]
    pub const fn is_known(self) -> bool {
        !matches!(self, Self::Unknown(_))
    }

    /// The name of the item structure in the specification, or `None` for
    /// an unknown type.
    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::HeaderItem => "header_item",
            Self::StringIdItem => "string_id_item",
            Self::TypeIdItem => "type_id_item",
            Self::ProtoIdItem => "proto_id_item",
            Self::FieldIdItem => "field_id_item",
            Self::MethodIdItem => "method_id_item",
            Self::ClassDefItem => "class_def_item",
            Self::CallSiteIdItem => "call_site_id_item",
            Self::MethodHandleItem => "method_handle_item",
            Self::MapList => "map_list",
            Self::TypeList => "type_list",
            Self::AnnotationSetRefList => "annotation_set_ref_list",
            Self::AnnotationSetItem => "annotation_set_item",
            Self::ClassDataItem => "class_data_item",
            Self::CodeItem => "code_item",
            Self::StringDataItem => "string_data_item",
            Self::DebugInfoItem => "debug_info_item",
            Self::AnnotationItem => "annotation_item",
            Self::EncodedArrayItem => "encoded_array_item",
            Self::AnnotationsDirectoryItem => "annotations_directory_item",
            Self::HiddenapiClassDataItem => "hiddenapi_class_data_item",
            Self::Unknown(_) => return None,
        })
    }

    /// The alignment the format requires of items of this type: 4 for the
    /// `uint`-based structures, 1 for the byte-aligned ones, 0 if unknown.
    #[must_use]
    pub const fn alignment(self) -> u32 {
        match self {
            Self::HeaderItem
            | Self::StringIdItem
            | Self::TypeIdItem
            | Self::ProtoIdItem
            | Self::FieldIdItem
            | Self::MethodIdItem
            | Self::ClassDefItem
            | Self::CallSiteIdItem
            | Self::MethodHandleItem
            | Self::MapList
            | Self::TypeList
            | Self::AnnotationSetRefList
            | Self::AnnotationSetItem
            | Self::CodeItem
            | Self::AnnotationsDirectoryItem
            | Self::HiddenapiClassDataItem => 4,
            Self::ClassDataItem
            | Self::StringDataItem
            | Self::DebugInfoItem
            | Self::AnnotationItem
            | Self::EncodedArrayItem => 1,
            Self::Unknown(_) => 0,
        }
    }
}

impl fmt::Display for MapItemType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(n) => f.write_str(n),
            None => write!(f, "unknown({:#06x})", self.code()),
        }
    }
}

/// One `map_item`: a section of `size` items of one type at `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MapItem {
    /// What the section holds.
    pub kind: MapItemType,
    /// Number of items in the section.
    pub size: u32,
    /// Where the section starts.
    pub offset: Offset,
}

impl MapItem {
    fn parse(record: &[u8; MAP_ITEM_SIZE]) -> Self {
        Self {
            kind: MapItemType::from_code(u16::from_le_bytes([record[0], record[1]])),
            size: u32::from_le_bytes([record[4], record[5], record[6], record[7]]),
            offset: Offset(u32::from_le_bytes([
                record[8], record[9], record[10], record[11],
            ])),
        }
    }
}

/// The `map_list`: every section of the file, normally in offset order.
#[derive(Clone, Copy)]
pub struct MapList<'a> {
    items: &'a [u8],
    at: Offset,
}

impl<'a> MapList<'a> {
    /// Parses the map list at `at` in `file`.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let size = read_u32(file, at.as_usize())?;
        let len = (size as usize)
            .checked_mul(MAP_ITEM_SIZE)
            .ok_or(Error::Malformed {
                at,
                what: "map_list size overflows",
            })?;
        let items = slice(file, at.as_usize() + 4, len)?;
        Ok(Self { items, at })
    }

    /// Where the list starts (the `size` field).
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Number of items.
    #[must_use]
    pub fn len(&self) -> u32 {
        u32::try_from(self.items.len() / MAP_ITEM_SIZE).unwrap_or(u32::MAX)
    }

    /// Whether there are no items.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Item `i`, or `None` past the end.
    #[must_use]
    pub fn get(&self, i: u32) -> Option<MapItem> {
        let start = (i as usize).checked_mul(MAP_ITEM_SIZE)?;
        self.items
            .get(start..)?
            .first_chunk::<MAP_ITEM_SIZE>()
            .map(MapItem::parse)
    }

    /// File offset of item `i`, or `None` past the end.
    #[must_use]
    pub fn item_offset(&self, i: u32) -> Option<Offset> {
        if i >= self.len() {
            return None;
        }
        let rel = u32::try_from((i as usize).checked_mul(MAP_ITEM_SIZE)?).ok()?;
        self.at.checked_add(4)?.checked_add(rel)
    }

    /// Iterates over the items in file order.
    #[must_use]
    pub fn iter(&self) -> MapItems<'a> {
        MapItems {
            chunks: self.items.chunks_exact(MAP_ITEM_SIZE),
        }
    }

    /// The first item of the given type.
    #[must_use]
    pub fn find(&self, kind: MapItemType) -> Option<MapItem> {
        self.iter().find(|m| m.kind == kind)
    }
}

impl fmt::Debug for MapList<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MapList@{} ", self.at)?;
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<'a> IntoIterator for &MapList<'a> {
    type Item = MapItem;
    type IntoIter = MapItems<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the items of a [`MapList`].
#[derive(Clone)]
pub struct MapItems<'a> {
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl Iterator for MapItems<'_> {
    type Item = MapItem;

    fn next(&mut self) -> Option<MapItem> {
        self.chunks
            .next()?
            .first_chunk::<MAP_ITEM_SIZE>()
            .map(MapItem::parse)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl ExactSizeIterator for MapItems<'_> {}

impl std::iter::FusedIterator for MapItems<'_> {}

impl fmt::Debug for MapItems<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone()).finish()
    }
}

/// Builds a map list from `(type code, size, offset)` triples, for tests.
#[cfg(test)]
pub(crate) fn map_bytes(items: &[(u16, u32, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((items.len() as u32).to_le_bytes());
    for &(t, size, offset) in items {
        out.extend(t.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(offset.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_codes_round_trip() {
        for t in MapItemType::ALL {
            assert_eq!(MapItemType::from_code(t.code()), t);
            assert!(t.is_known());
            assert!(t.name().is_some());
            assert!(t.alignment() == 1 || t.alignment() == 4);
            assert_eq!(t.to_string(), t.name().unwrap_or(""));
        }
        assert_eq!(MapItemType::HiddenapiClassDataItem.code(), 0xF000);
        let u = MapItemType::from_code(0x1234);
        assert_eq!(u, MapItemType::Unknown(0x1234));
        assert!(!u.is_known());
        assert_eq!(u.name(), None);
        assert_eq!(u.alignment(), 0);
        assert_eq!(u.to_string(), "unknown(0x1234)");
        assert_eq!(MapItemType::CodeItem.alignment(), 4);
        assert_eq!(MapItemType::StringDataItem.alignment(), 1);
    }

    #[test]
    fn parses_items_in_order() {
        let mut file = vec![0u8; 8];
        file.extend(map_bytes(&[
            (0x0000, 1, 0),
            (0x2001, 7, 0x100),
            (0x1000, 1, 8),
            (0x1234, 2, 3),
        ]));
        let map = MapList::parse(&file, Offset(8)).unwrap();
        assert_eq!(map.len(), 4);
        assert!(!map.is_empty());
        assert_eq!(map.offset(), Offset(8));
        assert!(
            format!("{map:?}").starts_with("MapList@0x8 [MapItem { kind: HeaderItem"),
            "{map:?}"
        );
        let items: Vec<MapItem> = map.iter().collect();
        assert_eq!(
            items[1],
            MapItem {
                kind: MapItemType::CodeItem,
                size: 7,
                offset: Offset(0x100)
            }
        );
        assert_eq!(items[3].kind, MapItemType::Unknown(0x1234));
        assert_eq!(map.get(2).map(|m| m.kind), Some(MapItemType::MapList));
        assert_eq!(map.get(4), None);
        assert_eq!(map.item_offset(0), Some(Offset(12)));
        assert_eq!(map.item_offset(3), Some(Offset(12 + 36)));
        assert_eq!(map.item_offset(4), None);
        assert_eq!(map.find(MapItemType::CodeItem).map(|m| m.size), Some(7));
        assert_eq!(map.find(MapItemType::DebugInfoItem), None);
        assert_eq!(map.iter().len(), 4);
        assert_eq!((&map).into_iter().count(), 4);
    }

    #[test]
    fn truncated_and_hostile_sizes_are_errors() {
        let file = map_bytes(&[(0, 1, 0), (0x1000, 1, 0)]);
        assert_eq!(
            MapList::parse(&file[..file.len() - 1], Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(4),
                need: 24
            })
        );
        assert_eq!(
            MapList::parse(&file[..3], Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(0),
                need: 4
            })
        );
        let huge = u32::MAX.to_le_bytes();
        assert_eq!(
            MapList::parse(&huge, Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(4),
                need: u32::MAX as usize * MAP_ITEM_SIZE
            })
        );
        let empty = 0u32.to_le_bytes();
        let map = MapList::parse(&empty, Offset(0)).unwrap();
        assert!(map.is_empty());
        assert_eq!(map.iter().next(), None);
    }
}
