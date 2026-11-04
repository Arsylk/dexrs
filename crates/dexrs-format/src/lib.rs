//! Zero-copy reader for the DEX file format.
//!
//! [`Dex`] borrows a byte slice and exposes every table and item of the
//! format lazily and with bounds checks. Opening validates the header, the
//! table ranges and the map list; everything else is validated when it is
//! read. [`Dex::verify`] walks every section and item the map lists, then
//! every reference between them, applying the rules of ART's verifier, in
//! time linear in the size of the file. See `docs/ARCHITECTURE.md` §4.1
//! for the module layout this crate follows.
//!
//! # Versions and containers
//!
//! Versions 035 to 041 are supported. A version 041 file is a container of
//! one or more logical DEX files whose offsets are all relative to the start
//! of the container; [`Dex::open`] opens the logical file whose header is at
//! offset zero, [`container_sections`] lists the logical files and
//! [`Dex::open_at`] opens any one of them over the whole container.
//!
//! # Example
//!
//! ```no_run
//! # fn main() -> dexrs_format::Result<()> {
//! let bytes = std::fs::read("classes.dex").map_err(|_| dexrs_format::Error::InputTooLarge { len: 0 })?;
//! let dex = dexrs_format::Dex::open(&bytes)?;
//! for (idx, def) in dex.class_defs().entries() {
//!     let name = dex.type_descriptor(def.class)?;
//!     println!("{idx:?}: {} {}", def.access.fmt_class(), name.java());
//!     if let Some(data) = dex.class_data(&def)? {
//!         for method in data.methods() {
//!             let method = method?;
//!             let id = dex.method(method.method_idx)?;
//!             println!("  {}", dex.string(id.name)?);
//!         }
//!     }
//! }
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod access;
pub mod annotations;
pub mod bytes;
pub mod callsite;
pub mod class_data;
pub mod code;
pub mod debug;
pub mod encoded;
pub mod error;
pub mod header;
pub mod hiddenapi;
pub mod ids;
pub mod map;
pub mod mutf8;
pub mod strings;
pub mod types;
mod verify;

pub use access::{AccessFlags, DeclKind, FlagsDisplay};
pub use annotations::{
    Annotation, AnnotationSet, AnnotationSetRefList, AnnotationSetRefs, Annotations,
    AnnotationsDirectory, FieldAnnotations, MethodAnnotations, ParameterAnnotations, Visibility,
};
pub use callsite::CallSite;
pub use class_data::{ClassData, EncodedField, EncodedFields, EncodedMethod, EncodedMethods};
pub use code::{CatchHandler, CatchHandlerList, CatchHandlers, Catches, Code, Tries, Try};
pub use debug::{
    DebugEvent, DebugEventKind, DebugEvents, DebugFrame, DebugInfo, LocalName, LocalVar,
    LocalVarTable, ParameterNames, Positions,
};
pub use encoded::{
    AnnotationElement, AnnotationElements, EncodedAnnotation, EncodedArray, EncodedValue,
    EncodedValues,
};
pub use error::{Error, Mutf8Kind, Result};
pub use header::{Header, Version, container_sections};
pub use hiddenapi::{HiddenApiData, HiddenApiFlag, HiddenApiFlags, HiddenApiValue};
pub use ids::{
    CallSiteIdItem, CallSiteIdx, ClassDefIdx, ClassDefItem, CodeUnit, Entries, FieldIdItem,
    FieldIdx, MethodHandleIdx, MethodHandleItem, MethodHandleKind, MethodHandleTarget,
    MethodIdItem, MethodIdx, NO_INDEX, Offset, ProtoIdItem, ProtoIdx, StringIdItem, StringIdx,
    Table, TableIndex, TableIter, TableKind, TypeIdItem, TypeIdx,
};
pub use map::{MapItem, MapItemType, MapItems, MapList};
pub use strings::DexStr;
pub use types::{
    JavaName, Prim, TypeDescriptor, TypeKind, TypeList, TypeListIter, is_strict_member_name,
    is_strict_type_descriptor, is_valid_member_name,
};
pub use verify::VerifyStats;

/// A method prototype with its parts resolved.
#[derive(Clone, Copy, Debug)]
pub struct Proto<'a> {
    /// The shorty descriptor, e.g. `VIL`.
    pub shorty: DexStr<'a>,
    /// The return type.
    pub return_type: TypeIdx,
    /// The parameter types, empty when the prototype has none.
    pub params: TypeList<'a>,
}

/// The validated byte range of one table.
#[derive(Clone, Copy)]
struct RawTable<'a> {
    bytes: &'a [u8],
    at: Offset,
}

impl<'a> RawTable<'a> {
    const EMPTY: Self = Self {
        bytes: &[],
        at: Offset(0),
    };

    fn new(
        file: &'a [u8],
        at: Offset,
        count: u32,
        record_size: usize,
        kind: TableKind,
    ) -> Result<Self> {
        if count == 0 {
            return Ok(Self { bytes: &[], at });
        }
        (count as usize)
            .checked_mul(record_size)
            .and_then(|len| at.as_usize().checked_add(len))
            .and_then(|end| file.get(at.as_usize()..end))
            .map(|bytes| Self { bytes, at })
            .ok_or(Error::TableOutOfRange {
                table: kind,
                at,
                count,
            })
    }

    fn table<I: TableIndex>(self) -> Table<'a, I> {
        Table::new(self.bytes, self.at)
    }
}

/// One logical DEX file, borrowed from its bytes.
///
/// Every accessor returns a value that borrows the same `'a`; none of them
/// allocates. Lookups by index are bounds checked and return
/// [`Error::IndexOutOfRange`] for an index past the table or for the
/// `NONE` sentinel.
#[derive(Clone)]
pub struct Dex<'a> {
    bytes: &'a [u8],
    header: Header,
    map: MapList<'a>,
    string_ids: RawTable<'a>,
    type_ids: RawTable<'a>,
    proto_ids: RawTable<'a>,
    field_ids: RawTable<'a>,
    method_ids: RawTable<'a>,
    class_defs: RawTable<'a>,
    call_site_ids: RawTable<'a>,
    method_handles: RawTable<'a>,
}

impl std::fmt::Debug for Dex<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dex")
            .field("version", &self.header.version)
            .field("header_offset", &self.header.header_offset)
            .field("len", &self.bytes.len())
            .field("string_ids", &self.string_ids().len())
            .field("type_ids", &self.type_ids().len())
            .field("proto_ids", &self.proto_ids().len())
            .field("field_ids", &self.field_ids().len())
            .field("method_ids", &self.method_ids().len())
            .field("class_defs", &self.class_defs().len())
            .field("call_site_ids", &self.call_site_ids().len())
            .field("method_handles", &self.method_handles().len())
            .finish()
    }
}

impl<'a> Dex<'a> {
    /// Opens the DEX file whose header is at the start of `bytes`.
    ///
    /// Validates the magic, the version, `header_size`, `endian_tag`,
    /// `file_size` (and `container_size` for version 041), that every table
    /// lies inside the input, and that the map list is readable. Trailing
    /// bytes after `file_size` are ignored; for a version 041 container the
    /// whole container stays reachable because logical files share data.
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        Self::open_at(bytes, 0)
    }

    /// Opens the logical DEX file whose header is at `header_offset` in a
    /// version 041 container. `bytes` must be the whole container, because
    /// offsets are relative to it. For versions before 041, `header_offset`
    /// must be zero.
    pub fn open_at(bytes: &'a [u8], header_offset: usize) -> Result<Self> {
        if bytes.len() > u32::MAX as usize {
            return Err(Error::InputTooLarge { len: bytes.len() });
        }
        let header = Header::parse(bytes, header_offset)?;
        // Header::parse guarantees container_size <= bytes.len().
        let limit = header.container_size as usize;
        let bytes = bytes.get(..limit).unwrap_or(bytes);
        let string_ids = RawTable::new(
            bytes,
            header.string_ids_off,
            header.string_ids_size,
            StringIdx::RECORD_SIZE,
            TableKind::StringIds,
        )?;
        let type_ids = RawTable::new(
            bytes,
            header.type_ids_off,
            header.type_ids_size,
            TypeIdx::RECORD_SIZE,
            TableKind::TypeIds,
        )?;
        let proto_ids = RawTable::new(
            bytes,
            header.proto_ids_off,
            header.proto_ids_size,
            ProtoIdx::RECORD_SIZE,
            TableKind::ProtoIds,
        )?;
        let field_ids = RawTable::new(
            bytes,
            header.field_ids_off,
            header.field_ids_size,
            FieldIdx::RECORD_SIZE,
            TableKind::FieldIds,
        )?;
        let method_ids = RawTable::new(
            bytes,
            header.method_ids_off,
            header.method_ids_size,
            MethodIdx::RECORD_SIZE,
            TableKind::MethodIds,
        )?;
        let class_defs = RawTable::new(
            bytes,
            header.class_defs_off,
            header.class_defs_size,
            ClassDefIdx::RECORD_SIZE,
            TableKind::ClassDefs,
        )?;
        if header.map_off.is_zero() {
            return Err(Error::Malformed {
                at: header.header_offset,
                what: "map_off is zero",
            });
        }
        let map = MapList::parse(bytes, header.map_off)?;
        let mut call_site_ids = RawTable::EMPTY;
        let mut method_handles = RawTable::EMPTY;
        for item in &map {
            match item.kind {
                MapItemType::CallSiteIdItem if call_site_ids.bytes.is_empty() => {
                    call_site_ids = RawTable::new(
                        bytes,
                        item.offset,
                        item.size,
                        CallSiteIdx::RECORD_SIZE,
                        TableKind::CallSiteIds,
                    )?;
                }
                MapItemType::MethodHandleItem if method_handles.bytes.is_empty() => {
                    method_handles = RawTable::new(
                        bytes,
                        item.offset,
                        item.size,
                        MethodHandleIdx::RECORD_SIZE,
                        TableKind::MethodHandles,
                    )?;
                }
                _ => {}
            }
        }
        Ok(Self {
            bytes,
            header,
            map,
            string_ids,
            type_ids,
            proto_ids,
            field_ids,
            method_ids,
            class_defs,
            call_site_ids,
            method_handles,
        })
    }

    /// The bytes every offset is relative to: the file up to `file_size`,
    /// or the whole container for version 041.
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The header.
    #[must_use]
    pub const fn header(&self) -> &Header {
        &self.header
    }

    /// The format version.
    #[must_use]
    pub const fn version(&self) -> Version {
        self.header.version
    }

    /// Where this logical file's header is in [`bytes`](Self::bytes).
    #[must_use]
    pub const fn header_offset(&self) -> usize {
        self.header.header_offset.as_usize()
    }

    /// The Adler-32 checksum of the bytes the header's
    /// [`checksum`](Header::checksum) covers. Nothing in this crate requires
    /// the two to agree; a mismatch means the file was modified or damaged
    /// after it was written.
    #[must_use]
    pub fn compute_checksum(&self) -> u32 {
        let covered = self.bytes.get(self.header.checksummed_range());
        header::adler32(covered.unwrap_or(&[]))
    }

    /// Whether the stored checksum matches [`compute_checksum`](Self::compute_checksum).
    #[must_use]
    pub fn checksum_matches(&self) -> bool {
        self.compute_checksum() == self.header.checksum
    }

    /// The map list.
    pub fn map_list(&self) -> Result<MapList<'a>> {
        Ok(self.map)
    }

    /// The `string_ids` table.
    #[must_use]
    pub fn string_ids(&self) -> Table<'a, StringIdx> {
        self.string_ids.table()
    }

    /// The `type_ids` table.
    #[must_use]
    pub fn type_ids(&self) -> Table<'a, TypeIdx> {
        self.type_ids.table()
    }

    /// The `proto_ids` table.
    #[must_use]
    pub fn proto_ids(&self) -> Table<'a, ProtoIdx> {
        self.proto_ids.table()
    }

    /// The `field_ids` table.
    #[must_use]
    pub fn field_ids(&self) -> Table<'a, FieldIdx> {
        self.field_ids.table()
    }

    /// The `method_ids` table.
    #[must_use]
    pub fn method_ids(&self) -> Table<'a, MethodIdx> {
        self.method_ids.table()
    }

    /// The `class_defs` table.
    #[must_use]
    pub fn class_defs(&self) -> Table<'a, ClassDefIdx> {
        self.class_defs.table()
    }

    /// The `call_site_ids` table (located through the map list; empty
    /// before version 038).
    #[must_use]
    pub fn call_site_ids(&self) -> Table<'a, CallSiteIdx> {
        self.call_site_ids.table()
    }

    /// The `method_handles` table (located through the map list; empty
    /// before version 038).
    #[must_use]
    pub fn method_handles(&self) -> Table<'a, MethodHandleIdx> {
        self.method_handles.table()
    }

    /// The string with index `idx`.
    pub fn string(&self, idx: StringIdx) -> Result<DexStr<'a>> {
        let id = self.string_ids().get(idx)?;
        DexStr::parse(self.bytes, id.data_off)
    }

    /// The `string_data_item` at `at`.
    pub fn string_data(&self, at: Offset) -> Result<DexStr<'a>> {
        DexStr::parse(self.bytes, at)
    }

    /// The descriptor string of type `idx`.
    pub fn type_desc(&self, idx: TypeIdx) -> Result<DexStr<'a>> {
        let id = self.type_ids().get(idx)?;
        self.string(id.descriptor)
    }

    /// The validated descriptor of type `idx`.
    pub fn type_descriptor(&self, idx: TypeIdx) -> Result<TypeDescriptor<'a>> {
        TypeDescriptor::from_dex_str(self.type_desc(idx)?)
    }

    /// Prototype `idx` with its shorty and parameter list resolved.
    pub fn proto(&self, idx: ProtoIdx) -> Result<Proto<'a>> {
        let id = self.proto_ids().get(idx)?;
        let params = match id.parameters_off {
            Some(off) => self.type_list(off)?,
            None => TypeList::empty(),
        };
        Ok(Proto {
            shorty: self.string(id.shorty)?,
            return_type: id.return_type,
            params,
        })
    }

    /// Field reference `idx`.
    pub fn field(&self, idx: FieldIdx) -> Result<FieldIdItem> {
        self.field_ids().get(idx)
    }

    /// Method reference `idx`.
    pub fn method(&self, idx: MethodIdx) -> Result<MethodIdItem> {
        self.method_ids().get(idx)
    }

    /// Class definition `idx`.
    pub fn class_def(&self, idx: ClassDefIdx) -> Result<ClassDefItem> {
        self.class_defs().get(idx)
    }

    /// Call site `idx` (the location of its encoded array).
    pub fn call_site_id(&self, idx: CallSiteIdx) -> Result<CallSiteIdItem> {
        self.call_site_ids().get(idx)
    }

    /// Method handle `idx`.
    pub fn method_handle(&self, idx: MethodHandleIdx) -> Result<MethodHandleItem> {
        self.method_handles().get(idx)
    }

    /// The `type_list` at `at`.
    pub fn type_list(&self, at: Offset) -> Result<TypeList<'a>> {
        TypeList::parse(self.bytes, at)
    }

    /// The interfaces of a class; empty when it implements none.
    pub fn interfaces(&self, def: &ClassDefItem) -> Result<TypeList<'a>> {
        match def.interfaces_off {
            Some(off) => self.type_list(off),
            None => Ok(TypeList::empty()),
        }
    }

    /// The class data of a class, or `None` when it declares no members.
    pub fn class_data(&self, def: &ClassDefItem) -> Result<Option<ClassData<'a>>> {
        def.class_data_off
            .map(|off| self.class_data_at(off))
            .transpose()
    }

    /// The `class_data_item` at `at`.
    pub fn class_data_at(&self, at: Offset) -> Result<ClassData<'a>> {
        ClassData::parse(self.bytes, at)
    }

    /// The `code_item` at `at`.
    pub fn code(&self, at: Offset) -> Result<Code<'a>> {
        Code::parse(self.bytes, at)
    }
}

#[cfg(test)]
pub(crate) mod testfile {
    //! A tiny hand-built DEX file for the unit tests of this crate.

    use crate::bytes::encode_uleb128;
    use crate::header::{ENDIAN_CONSTANT, HEADER_SIZE, MAGIC_PREFIX};

    /// An extra data section for [`build`], registered in the map list.
    pub(crate) struct Section {
        /// The map item type code.
        pub kind: u16,
        /// The item count the map item declares.
        pub size: u32,
        /// The alignment of the section start.
        pub align: usize,
        /// The section bytes.
        pub bytes: Vec<u8>,
    }

    /// Writes a little-endian `u32` at `at`.
    pub(crate) fn patch32(file: &mut [u8], at: usize, v: u32) {
        file[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// Appends `bytes` at the next 4-aligned offset and grows `file_size`
    /// and `data_size` to cover them, returning where they start. The map
    /// does not list the bytes, so [`Dex::verify`](crate::Dex::verify)
    /// rejects a reference to them; the readers do not care.
    pub(crate) fn append_unlisted(file: &mut Vec<u8>, bytes: &[u8]) -> usize {
        while file.len() % 4 != 0 {
            file.push(0);
        }
        let at = file.len();
        file.extend_from_slice(bytes);
        let len = file.len() as u32;
        let data_off = u32::from_le_bytes(file[0x6C..0x70].try_into().unwrap());
        patch32(file, 0x20, len);
        patch32(file, 0x68, len - data_off);
        at
    }

    /// The map list of a file built here, without its own entry, as
    /// `(type, size, offset)`.
    fn map_entries(file: &[u8]) -> Vec<(u16, u32, u32)> {
        let map = u32::from_le_bytes(file[0x34..0x38].try_into().unwrap()) as usize;
        let n = u32::from_le_bytes(file[map..map + 4].try_into().unwrap()) as usize;
        (0..n)
            .map(|i| {
                let e = map + 4 + 12 * i;
                (
                    u16::from_le_bytes(file[e..e + 2].try_into().unwrap()),
                    u32::from_le_bytes(file[e + 4..e + 8].try_into().unwrap()),
                    u32::from_le_bytes(file[e + 8..e + 12].try_into().unwrap()),
                )
            })
            .filter(|e| e.0 != 0x1000)
            .collect()
    }

    /// Zeroes the map list, which must be the last thing in `file`, so that
    /// it becomes padding, and drops it from the end.
    fn take_map(file: &mut Vec<u8>) {
        let map = u32::from_le_bytes(file[0x34..0x38].try_into().unwrap()) as usize;
        file[map..].fill(0);
        file.truncate(map);
    }

    /// Writes `entries` and the map list's own entry as the map at the
    /// end of `file`, points the header at it and grows `file_size` and
    /// `data_size` to the end.
    fn put_map(file: &mut Vec<u8>, mut entries: Vec<(u16, u32, u32)>) {
        while file.len() % 4 != 0 {
            file.push(0);
        }
        let map = file.len();
        entries.push((0x1000, 1, map as u32));
        entries.sort_by_key(|e| e.2);
        file.extend((entries.len() as u32).to_le_bytes());
        for (t, size, at) in entries {
            file.extend(t.to_le_bytes());
            file.extend(0u16.to_le_bytes());
            file.extend(size.to_le_bytes());
            file.extend(at.to_le_bytes());
        }
        let len = file.len() as u32;
        let data_off = u32::from_le_bytes(file[0x6C..0x70].try_into().unwrap());
        patch32(file, 0x34, map as u32);
        patch32(file, 0x20, len);
        patch32(file, 0x68, len - data_off);
    }

    /// Whether items of map type `kind` are byte aligned.
    const fn byte_aligned(kind: u16) -> bool {
        matches!(kind, 0x2000 | 0x2002 | 0x2003 | 0x2004 | 0x2005)
    }

    /// Adds `items` as a new map section of type `kind` after everything
    /// else, moving the map list behind them, and returns where each item
    /// starts. Items of a four-byte aligned type are padded to four bytes.
    /// The file must not have a section of that type yet.
    pub(crate) fn append_items(file: &mut Vec<u8>, kind: u16, items: &[&[u8]]) -> Vec<usize> {
        let entries = map_entries(file);
        assert!(
            entries.iter().all(|e| e.0 != kind),
            "the file already has a section of type {kind:#06x}; use replace"
        );
        let mut entries = entries;
        take_map(file);
        while file.len() % 4 != 0 {
            file.push(0);
        }
        let mut starts = Vec::new();
        for item in items {
            while !byte_aligned(kind) && file.len() % 4 != 0 {
                file.push(0);
            }
            starts.push(file.len());
            file.extend_from_slice(item);
        }
        if let Some(&first) = starts.first() {
            entries.push((kind, items.len() as u32, first as u32));
        }
        put_map(file, entries);
        starts
    }

    /// Adds `bytes` as the one item of a new map section of type `kind`;
    /// see [`append_items`].
    pub(crate) fn append(file: &mut Vec<u8>, kind: u16, bytes: &[u8]) -> usize {
        append_items(file, kind, &[bytes])[0]
    }

    /// Replaces the one item of the file's section of type `kind` by
    /// `bytes`, placed after everything else: the old item's bytes become
    /// zero padding and the section moves. The caller patches the
    /// references to the old item.
    pub(crate) fn replace(file: &mut Vec<u8>, kind: u16, bytes: &[u8]) -> usize {
        let mut entries = map_entries(file);
        let map = u32::from_le_bytes(file[0x34..0x38].try_into().unwrap());
        let i = entries
            .iter()
            .position(|e| e.0 == kind)
            .unwrap_or_else(|| panic!("no section of type {kind:#06x}"));
        assert_eq!(entries[i].1, 1, "only a one-item section can be replaced");
        let start = entries[i].2;
        let end = entries
            .iter()
            .map(|e| e.2)
            .filter(|&at| at > start)
            .min()
            .unwrap_or(map);
        file[start as usize..end as usize].fill(0);
        entries.remove(i);
        take_map(file);
        while file.len() % 4 != 0 {
            file.push(0);
        }
        let at = file.len();
        file.extend_from_slice(bytes);
        entries.push((kind, 1, at as u32));
        put_map(file, entries);
        at
    }

    /// Offset of the one code item of a file built here.
    pub(crate) fn code_off(file: &[u8]) -> usize {
        let dex = crate::Dex::open(file).unwrap();
        let def = dex.class_def(crate::ClassDefIdx(0)).unwrap();
        let data = dex.class_data(&def).unwrap().unwrap();
        let method = data.direct_methods().next().unwrap().unwrap();
        method.code_off.unwrap().as_usize()
    }

    /// Assembles a minimal valid version 035 file:
    /// six strings, four types, one proto, one field, one method, one class
    /// with class data and one code item.
    pub(crate) fn minimal() -> Vec<u8> {
        build(*b"035", Vec::new())
    }

    /// Assembles the minimal file of the given version with `extra` data
    /// sections placed between the string data and the map list, in order,
    /// each registered in the map. Returns the file; the section offsets
    /// can be read back from the map.
    pub(crate) fn build(version: [u8; 3], extra: Vec<Section>) -> Vec<u8> {
        let strings: [&[u8]; 6] = [b"<init>", b"I", b"LA;", b"Ljava/lang/Object;", b"V", b"x"];
        let mut file = vec![0u8; HEADER_SIZE as usize];
        file[..4].copy_from_slice(&MAGIC_PREFIX);
        file[4..7].copy_from_slice(&version);
        file[0x24..0x28].copy_from_slice(&HEADER_SIZE.to_le_bytes());
        file[0x28..0x2C].copy_from_slice(&ENDIAN_CONSTANT.to_le_bytes());

        // string_ids at 0x70 (patched later), then type_ids, proto_ids, ...
        let string_ids_off = file.len();
        file.resize(file.len() + 4 * strings.len(), 0);
        let type_ids_off = file.len();
        // Sorted by descriptor string index: type 0 = I (string 1), type 1 = LA; (string 2),
        // type 2 = Ljava/lang/Object; (string 3), type 3 = V (string 4).
        for s in [1u32, 2, 3, 4] {
            file.extend(s.to_le_bytes());
        }
        let proto_ids_off = file.len();
        // proto 0: shorty "V" (string 4), return V (type 3), no params
        file.extend(4u32.to_le_bytes());
        file.extend(3u32.to_le_bytes());
        file.extend(0u32.to_le_bytes());
        let field_ids_off = file.len();
        // field 0: class LA; (type 1), type I (type 0), name "x" (string 5)
        file.extend(1u16.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(5u32.to_le_bytes());
        let method_ids_off = file.len();
        // method 0: class LA; (type 1), proto 0, name "<init>" (string 0)
        file.extend(1u16.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(0u32.to_le_bytes());
        let class_defs_off = file.len();
        file.resize(file.len() + 32, 0);
        let data_off = file.len();

        // code item (4-aligned already)
        let code_off = file.len();
        file.extend(1u16.to_le_bytes()); // registers
        file.extend(1u16.to_le_bytes()); // ins
        file.extend(0u16.to_le_bytes()); // outs
        file.extend(0u16.to_le_bytes()); // tries
        file.extend(0u32.to_le_bytes()); // debug info
        file.extend(1u32.to_le_bytes()); // insns_size
        file.extend(0x000Eu16.to_le_bytes()); // return-void
        while file.len() % 4 != 0 {
            file.push(0);
        }
        // class data: one instance field (field 0, public), one direct method (method 0, public constructor, code)
        let class_data_off = file.len();
        for v in [0u32, 1, 1, 0] {
            encode_uleb128(v, &mut file);
        }
        encode_uleb128(0, &mut file); // field 0
        encode_uleb128(0x1, &mut file);
        encode_uleb128(0, &mut file); // method 0
        encode_uleb128(0x1_0001, &mut file);
        encode_uleb128(code_off as u32, &mut file);
        // string data
        let mut string_offs = Vec::new();
        for s in strings {
            string_offs.push(file.len() as u32);
            encode_uleb128(s.len() as u32, &mut file);
            file.extend_from_slice(s);
            file.push(0);
        }
        // extra sections, each aligned as asked
        let mut extra_items = Vec::new();
        for section in extra {
            let align = section.align.max(1);
            while file.len() % align != 0 {
                file.push(0);
            }
            extra_items.push((section.kind, section.size, file.len()));
            file.extend_from_slice(&section.bytes);
        }
        while file.len() % 4 != 0 {
            file.push(0);
        }
        // map list
        let map_off = file.len();
        let mut items: Vec<(u16, u32, usize)> = vec![
            (0x0000, 1, 0),
            (0x0001, strings.len() as u32, string_ids_off),
            (0x0002, 4, type_ids_off),
            (0x0003, 1, proto_ids_off),
            (0x0004, 1, field_ids_off),
            (0x0005, 1, method_ids_off),
            (0x0006, 1, class_defs_off),
            (0x2001, 1, code_off),
            (0x2000, 1, class_data_off),
            (0x2002, strings.len() as u32, string_offs[0] as usize),
        ];
        items.extend(extra_items);
        items.push((0x1000, 1, map_off));
        file.extend((items.len() as u32).to_le_bytes());
        for (t, size, off) in items {
            file.extend(t.to_le_bytes());
            file.extend(0u16.to_le_bytes());
            file.extend(size.to_le_bytes());
            file.extend((off as u32).to_le_bytes());
        }
        let file_size = file.len() as u32;

        // Patch tables and header.
        for (i, off) in string_offs.iter().enumerate() {
            let at = string_ids_off + 4 * i;
            file[at..at + 4].copy_from_slice(&off.to_le_bytes());
        }
        let cd = class_defs_off;
        file[cd..cd + 4].copy_from_slice(&1u32.to_le_bytes()); // class LA;
        file[cd + 4..cd + 8].copy_from_slice(&0x1u32.to_le_bytes()); // public
        file[cd + 8..cd + 12].copy_from_slice(&2u32.to_le_bytes()); // super Object
        file[cd + 16..cd + 20].copy_from_slice(&u32::MAX.to_le_bytes()); // no source file
        file[cd + 24..cd + 28].copy_from_slice(&(class_data_off as u32).to_le_bytes());
        let hdr: [(usize, u32); 15] = [
            (0x20, file_size),
            (0x34, map_off as u32),
            (0x38, strings.len() as u32),
            (0x3C, string_ids_off as u32),
            (0x40, 4),
            (0x44, type_ids_off as u32),
            (0x48, 1),
            (0x4C, proto_ids_off as u32),
            (0x50, 1),
            (0x54, field_ids_off as u32),
            (0x58, 1),
            (0x5C, method_ids_off as u32),
            (0x60, 1),
            (0x64, class_defs_off as u32),
            (0x68, file_size - data_off as u32),
        ];
        for (at, v) in hdr {
            file[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        file[0x6C..0x70].copy_from_slice(&(data_off as u32).to_le_bytes());
        let checksum = crate::header::adler32(&file[12..]);
        file[8..12].copy_from_slice(&checksum.to_le_bytes());
        file
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_minimal_file_and_reads_everything() {
        let file = testfile::minimal();
        let dex = Dex::open(&file).unwrap();
        assert_eq!(dex.version(), Version::V035);
        assert_eq!(dex.header_offset(), 0);
        assert_eq!(dex.bytes().len(), file.len());
        assert_eq!(dex.string_ids().len(), 6);
        assert_eq!(dex.type_ids().len(), 4);
        assert_eq!(dex.proto_ids().len(), 1);
        assert_eq!(dex.field_ids().len(), 1);
        assert_eq!(dex.method_ids().len(), 1);
        assert_eq!(dex.class_defs().len(), 1);
        assert!(dex.call_site_ids().is_empty());
        assert!(dex.method_handles().is_empty());
        assert_eq!(dex.map_list().unwrap().len(), 11);

        assert_eq!(dex.string(StringIdx(0)).unwrap(), "<init>");
        assert_eq!(dex.type_desc(TypeIdx(1)).unwrap(), "LA;");
        let t = dex.type_descriptor(TypeIdx(2)).unwrap();
        assert_eq!(t.java_name(), "java.lang.Object");
        let p = dex.proto(ProtoIdx(0)).unwrap();
        assert_eq!(p.shorty, "V");
        assert_eq!(p.return_type, TypeIdx(3));
        assert!(p.params.is_empty());
        let f = dex.field(FieldIdx(0)).unwrap();
        assert_eq!(
            (f.class, f.type_, f.name),
            (TypeIdx(1), TypeIdx(0), StringIdx(5))
        );
        let m = dex.method(MethodIdx(0)).unwrap();
        assert_eq!(
            (m.class, m.proto, m.name),
            (TypeIdx(1), ProtoIdx(0), StringIdx(0))
        );
        let def = dex.class_def(ClassDefIdx(0)).unwrap();
        assert_eq!(def.class, TypeIdx(1));
        assert_eq!(def.superclass, TypeIdx(2));
        assert!(def.source_file.is_none());
        assert!(dex.interfaces(&def).unwrap().is_empty());
        let data = dex.class_data(&def).unwrap().unwrap();
        assert_eq!(data.instance_fields_size(), 1);
        // Debug output describes values; it never dumps the file.
        assert_eq!(
            format!("{dex:?}"),
            format!(
                "Dex {{ version: V035, header_offset: Offset(0x0), len: {}, string_ids: 6, \
                 type_ids: 4, proto_ids: 1, field_ids: 1, method_ids: 1, class_defs: 1, \
                 call_site_ids: 0, method_handles: 0 }}",
                file.len()
            )
        );
        assert_eq!(
            format!("{data:?}"),
            format!(
                "ClassData {{ at: {:?}, static_fields: 0, instance_fields: 1, direct_methods: 1, \
                 virtual_methods: 0, byte_len: 12 }}",
                def.class_data_off.unwrap()
            )
        );
        assert!(format!("{:?}", data.direct_methods()).starts_with("EncodedMethods { at: "));
        assert!(format!("{:?}", data.instance_fields()).ends_with("remaining: 1, prev: None }"));
        let method = data.direct_methods().next().unwrap().unwrap();
        assert!(method.access.is_constructor());
        let code = dex.code(method.code_off.unwrap()).unwrap();
        assert_eq!(code.registers_size, 1);
        assert_eq!(code.insns, [0x0E, 0x00]);
        let stats = dex.verify().unwrap();
        assert_eq!(stats.strings, 6);
        assert_eq!(stats.code_items, 1);
        assert_eq!(stats.encoded_fields, 1);
        assert_eq!(stats.encoded_methods, 1);
    }

    #[test]
    fn index_errors_name_the_table() {
        let file = testfile::minimal();
        let dex = Dex::open(&file).unwrap();
        assert_eq!(
            dex.string(StringIdx(6)),
            Err(Error::IndexOutOfRange {
                table: TableKind::StringIds,
                idx: 6,
                len: 6
            })
        );
        assert_eq!(
            dex.type_desc(TypeIdx::NONE),
            Err(Error::IndexOutOfRange {
                table: TableKind::TypeIds,
                idx: NO_INDEX,
                len: 4
            })
        );
        assert!(matches!(
            dex.proto(ProtoIdx(1)),
            Err(Error::IndexOutOfRange {
                table: TableKind::ProtoIds,
                ..
            })
        ));
        assert!(matches!(
            dex.field(FieldIdx(9)),
            Err(Error::IndexOutOfRange {
                table: TableKind::FieldIds,
                ..
            })
        ));
        assert!(matches!(
            dex.method(MethodIdx(9)),
            Err(Error::IndexOutOfRange {
                table: TableKind::MethodIds,
                ..
            })
        ));
        assert!(matches!(
            dex.class_def(ClassDefIdx(1)),
            Err(Error::IndexOutOfRange {
                table: TableKind::ClassDefs,
                ..
            })
        ));
        assert!(matches!(
            dex.call_site_id(CallSiteIdx(0)),
            Err(Error::IndexOutOfRange {
                table: TableKind::CallSiteIds,
                ..
            })
        ));
        assert!(matches!(
            dex.method_handle(MethodHandleIdx(0)),
            Err(Error::IndexOutOfRange {
                table: TableKind::MethodHandles,
                ..
            })
        ));
    }

    #[test]
    fn open_rejects_tables_outside_the_file() {
        let mut file = testfile::minimal();
        let len = file.len() as u32;
        file[0x3C..0x40].copy_from_slice(&(len - 4).to_le_bytes());
        assert_eq!(
            Dex::open(&file).map(|_| ()),
            Err(Error::TableOutOfRange {
                table: TableKind::StringIds,
                at: Offset(len - 4),
                count: 6
            })
        );
        let mut file = testfile::minimal();
        file[0x60..0x64].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            Dex::open(&file),
            Err(Error::TableOutOfRange {
                table: TableKind::ClassDefs,
                ..
            })
        ));
        let mut file = testfile::minimal();
        file[0x34..0x38].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            Dex::open(&file).map(|_| ()),
            Err(Error::Malformed {
                at: Offset(0),
                what: "map_off is zero"
            })
        );
        let mut file = testfile::minimal();
        file[0x34..0x38].copy_from_slice(&(len - 2).to_le_bytes());
        assert!(matches!(Dex::open(&file), Err(Error::Truncated { .. })));
        let mut file = testfile::minimal();
        file[0x20..0x24].copy_from_slice(&(len + 1).to_le_bytes());
        assert_eq!(
            Dex::open(&file).map(|_| ()),
            Err(Error::BadFileSize {
                file_size: len + 1,
                available: len as usize
            })
        );
    }

    #[test]
    fn checksum_detects_a_changed_byte() {
        let mut file = testfile::minimal();
        let dex = Dex::open(&file).unwrap();
        assert!(dex.checksum_matches());
        assert_eq!(dex.compute_checksum(), dex.header().checksum);
        let last = file.len() - 1;
        file[last] ^= 1;
        assert!(!Dex::open(&file).unwrap().checksum_matches());
        // A wrong stored checksum is reported but is not a reading requirement.
        let mut file = testfile::minimal();
        file[8] ^= 1;
        let dex = Dex::open(&file).unwrap();
        assert!(!dex.checksum_matches());
        assert!(dex.verify().is_ok());
        // Trailing bytes after file_size are not covered.
        let mut file = testfile::minimal();
        file.extend([0xAB; 8]);
        assert!(Dex::open(&file).unwrap().checksum_matches());
    }

    #[test]
    fn trailing_bytes_are_cut_off() {
        let mut file = testfile::minimal();
        let len = file.len();
        file.extend([0xFF; 32]);
        let dex = Dex::open(&file).unwrap();
        assert_eq!(dex.bytes().len(), len);
        assert!(dex.verify().is_ok());
    }

    #[test]
    fn dex_is_send_and_sync() {
        fn check<T: Send + Sync>() {}
        check::<Dex<'static>>();
        check::<DexStr<'static>>();
        check::<Table<'static, StringIdx>>();
        check::<ClassData<'static>>();
        check::<Code<'static>>();
    }
}
