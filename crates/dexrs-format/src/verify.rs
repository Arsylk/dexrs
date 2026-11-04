//! [`Dex::verify`]: the conformance check of a whole logical file.
//!
//! The rules are those of ART's `DexFileVerifier`, as shipped with the
//! build tools (37.0.0) that the fixtures were checked against, and the walk
//! has the same two passes:
//!
//! 1. **Sections.** Every section of the map list is visited in offset
//!    order, and every item of it once. Sections may not overlap. Before
//!    version 041 the bytes between sections and the alignment padding
//!    between items must be zero, and every data section must lie inside
//!    `data_off..data_off + data_size`; in a version 041 container the gaps
//!    are skipped, because the sections of its logical files interleave,
//!    and the data is everything from the header to the end of the
//!    container. Each item is checked on its own (structure and alignment,
//!    indices in range, sorting rules, MUTF-8, code items with their tries
//!    and handlers, the debug state machine, every encoded value), and the
//!    start and type of every data item are recorded.
//! 2. **References.** Every offset the tables and items hold must name a
//!    recorded item of the type the format gives it. Then the rules that
//!    relate items apply: tables sorted and free of duplicates, member
//!    names and descriptors well formed (with ART's character table, see
//!    [`is_strict_member_name`]), class definitions ordered after their
//!    superclass and interfaces, class data, annotations directories and
//!    static values consistent with the class that owns them, access flags
//!    legal for what they are attached to, call sites well formed, and the
//!    hidden-API flag arrays following each other in class order. Where
//!    ART only warns for files older than version 037, so does this walk:
//!    those rules apply from 037 on.
//!
//! Every item is decoded once however many references share it, and a
//! reference costs a lookup, so the walk is linear in the size of the file.
//! The first violation is returned as an error that locates it.
//!
//! What ART accepts is accepted here, and consumers must cope with it: a
//! class data list may repeat a member (a zero index delta); a class
//! hierarchy may be cyclic across classes (only a class that is its own
//! direct superclass is rejected, and only from version 037); a
//! `debug_info_off` only has to lie in the data section, so it may name
//! bytes that are not a listed `debug_info_item` (counted in
//! [`VerifyStats::unlisted_debug_info_offs`]); `call_site_ids` may be out of
//! offset order (counted in [`VerifyStats::call_site_ids_out_of_order`]);
//! and encoded values may nest more deeply than [`MAX_NESTING`], which the
//! readers refuse to decode (counted in
//! [`VerifyStats::deeply_nested_items`]). As in ART, debug registers are
//! checked against the 16-bit limit, not against the frame;
//! [`DebugInfo::local_variables`] reports a register outside the frame
//! when the table is built.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::access::AccessFlags;
use crate::annotations::{AnnotationSet, AnnotationSetRefList, AnnotationsDirectory};
use crate::bytes::{off, read_u8, read_u16, read_u32, uleb128};
use crate::callsite::CallSite;
use crate::class_data::ClassData;
use crate::code::{CODE_HEADER_SIZE, Code};
use crate::debug::{DebugEventKind, DebugInfo};
use crate::encoded::{
    EncodedAnnotation, EncodedArray, EncodedValue, Frame, MAX_NESTING, VERIFY_NESTING, Visit,
    WalkStart, walk,
};
use crate::error::{Error, Result};
use crate::header::Version;
use crate::hiddenapi::{HiddenApiData, member_count};
use crate::ids::{
    ClassDefIdx, ClassDefItem, FieldIdx, MethodHandleKind, MethodIdx, NO_INDEX, Offset, ProtoIdx,
    StringIdx, TableIndex, TableKind, TypeIdx,
};
use crate::map::MapItemType;
use crate::strings::DexStr;
use crate::types::{TypeDescriptor, TypeList, is_strict_member_name, is_strict_type_descriptor};
use crate::{Dex, Table};

/// Counts of what [`Dex::verify`] walked.
///
/// The counts of the tables and of what class data reaches (class data,
/// encoded members, code items and their instructions) are per reference,
/// so a code item that two methods share counts twice. The counts of the
/// other items are per item listed in the map, each walked once however
/// many references share it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct VerifyStats {
    /// Entries of the map list.
    pub map_items: u32,
    /// `string_ids` (each string decoded and checked).
    pub strings: u32,
    /// `type_ids` (each descriptor validated).
    pub types: u32,
    /// `proto_ids`.
    pub protos: u32,
    /// `field_ids`.
    pub fields: u32,
    /// `method_ids`.
    pub methods: u32,
    /// `class_defs`.
    pub class_defs: u32,
    /// `call_site_ids`.
    pub call_site_ids: u32,
    /// `method_handles`.
    pub method_handles: u32,
    /// `type_list` items of the map.
    pub type_lists: u32,
    /// Classes with a `class_data_item`.
    pub class_data_items: u32,
    /// Encoded fields across the class data of all classes.
    pub encoded_fields: u32,
    /// Encoded methods across the class data of all classes.
    pub encoded_methods: u32,
    /// Encoded methods with a code item (a shared code item counts once per
    /// method).
    pub code_items: u32,
    /// Total `insns_size` of the code items of those methods, in 16-bit
    /// units.
    pub insn_units: u64,
    /// `try_item`s across the `code_item`s of the map.
    pub tries: u32,
    /// Catch handlers across the `code_item`s of the map.
    pub catch_handlers: u32,
    /// `debug_info_item`s of the map.
    pub debug_info_items: u32,
    /// Emitting opcodes across the `debug_info_item`s of the map.
    pub debug_events: u64,
    /// Code items whose `debug_info_off` lies in the data section, as ART
    /// requires, but names no `debug_info_item` of the map. ART accepts
    /// them; a reader decodes whatever bytes are there.
    pub unlisted_debug_info_offs: u32,
    /// `annotations_directory_item`s of the map.
    pub annotations_directories: u32,
    /// `annotation_set_item`s of the map.
    pub annotation_sets: u32,
    /// `annotation_set_ref_list`s of the map.
    pub annotation_set_ref_lists: u32,
    /// `annotation_item`s of the map.
    pub annotations: u32,
    /// `encoded_array_item`s of the map: static values and call sites.
    pub encoded_arrays: u32,
    /// Encoded values decoded in the `encoded_array_item`s and
    /// `annotation_item`s of the map, nested values included.
    pub encoded_values: u64,
    /// Items of the map holding a value nested more deeply than
    /// [`MAX_NESTING`]. ART accepts them; the readers of this crate report
    /// [`Error::Malformed`] for that value.
    pub deeply_nested_items: u32,
    /// `call_site_ids` entries whose call site was checked.
    pub call_sites: u32,
    /// `call_site_ids` entries whose offset is below the previous entry's.
    /// The format says the table is sorted by offset, but d8 breaks the rule
    /// when two call sites share one deduplicated array and ART does not
    /// check it, so the walk counts instead of rejecting.
    pub call_site_ids_out_of_order: u32,
    /// Classes with hidden-API flags.
    pub hiddenapi_classes: u32,
}

fn malformed(at: Offset, what: &'static str) -> Error {
    Error::Malformed { at, what }
}

/// The shorty character of a type given its descriptor's first byte.
const fn shorty_of(tag: u8) -> u8 {
    if tag == b'L' || tag == b'[' {
        b'L'
    } else {
        tag
    }
}

fn record_at<I: TableIndex>(table: &Table<'_, I>, idx: I) -> Offset {
    table.record_offset(idx).unwrap_or_else(|| table.offset())
}

/// Whether ART counts items of this type toward the data section, as its
/// `IsDataSectionType` does.
const fn is_data_section(kind: MapItemType) -> bool {
    !matches!(
        kind,
        MapItemType::HeaderItem
            | MapItemType::StringIdItem
            | MapItemType::TypeIdItem
            | MapItemType::ProtoIdItem
            | MapItemType::FieldIdItem
            | MapItemType::MethodIdItem
            | MapItemType::ClassDefItem
    )
}

/// The start and type of every data item the section walk found, in
/// offset order (sections are in offset order and so are their items).
#[derive(Default)]
struct ItemIndex {
    items: Vec<(u32, MapItemType)>,
}

impl ItemIndex {
    /// The type of the item that starts at `at`, if one does.
    fn kind_at(&self, at: Offset) -> Option<MapItemType> {
        let i = self.items.binary_search_by_key(&at.0, |&(o, _)| o).ok()?;
        self.items.get(i).map(|&(_, kind)| kind)
    }

    /// Requires an item of type `expected` to start at `at`.
    fn expect(&self, at: Offset, expected: MapItemType) -> Result<()> {
        match self.kind_at(at) {
            Some(kind) if kind == expected => Ok(()),
            found => Err(Error::ItemMismatch {
                at,
                expected,
                found,
            }),
        }
    }
}

/// What a string is as a member name: the result of the checks, computed
/// once per string however many members share the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NameClass {
    /// Not checked yet.
    Unknown,
    /// Not a member name.
    Invalid,
    /// A simple name.
    Plain,
    /// `<init>`.
    Init,
    /// `<clinit>`.
    Clinit,
    /// Another name in angle brackets, which no defined method may have.
    OtherAngle,
}

/// Buffers and caches reused across the walk, so that it allocates a
/// bounded number of times however large the file is.
#[derive(Default)]
struct Scratch {
    /// The class definition index defining each type, or `NO_INDEX`.
    defined_at: Vec<u32>,
    /// The first byte of each type's descriptor.
    type_tags: Vec<u8>,
    /// What each string is as a member name.
    names: Vec<NameClass>,
    /// One list of indices, sorted to find duplicates.
    sorted: Vec<u32>,
    /// The handler offsets of one code item, in list (ascending) order.
    handlers: Vec<u32>,
    /// The frames of the encoded value walk.
    frames: Vec<Frame>,
    /// Per depth, the last element name of the annotation being walked.
    element_names: Vec<u32>,
    /// Interface lists already checked, with the latest class definition
    /// index among their interfaces (`NO_INDEX` when none is defined here).
    interface_lists: HashMap<u32, u32>,
    /// `(shorty, parameters_off)` pairs already checked against each other.
    shorty_checks: HashSet<(u32, u32)>,
    /// `(parameters_off, parameters_off)` pairs of adjacent prototypes
    /// already found in order.
    proto_orders: HashSet<(u32, u32)>,
}

/// The state of one [`Dex::verify`] run.
struct Verifier<'d, 'a> {
    dex: &'d Dex<'a>,
    stats: VerifyStats,
    scratch: Scratch,
    index: ItemIndex,
    /// The data section: where data items may lie.
    data: Range<usize>,
}

/// Checks the indices an encoded value carries, the order of annotation
/// element names, and counts values, for the encoded value walk.
struct ValueCheck<'s, 'd, 'a> {
    dex: &'d Dex<'a>,
    /// Per depth, the last element name of the annotation being walked.
    names: &'s mut Vec<u32>,
    values: u64,
    /// The depth of the most deeply nested array or annotation.
    deepest: u32,
}

impl ValueCheck<'_, '_, '_> {
    /// Starts the element list of an annotation whose elements are `depth`
    /// deep.
    fn open(&mut self, depth: u32) {
        let depth = depth as usize;
        if self.names.len() <= depth {
            self.names.resize(depth + 1, NO_INDEX);
        }
        if let Some(slot) = self.names.get_mut(depth) {
            *slot = NO_INDEX;
        }
    }
}

impl Visit for ValueCheck<'_, '_, '_> {
    fn scalar(&mut self, value: &EncodedValue<'_>, _depth: u32, _at: usize) -> Result<()> {
        self.values += 1;
        let dex = self.dex;
        match *value {
            EncodedValue::MethodType(p) => dex.proto_ids().get(p).map(drop),
            EncodedValue::MethodHandle(h) => dex.method_handles().get(h).map(drop),
            EncodedValue::String(s) => dex.string_ids().get(s).map(drop),
            EncodedValue::Type(t) => dex.type_ids().get(t).map(drop),
            EncodedValue::Field(f) | EncodedValue::Enum(f) => dex.field_ids().get(f).map(drop),
            EncodedValue::Method(m) => dex.method_ids().get(m).map(drop),
            _ => Ok(()),
        }
    }

    fn array(&mut self, _len: u32, depth: u32, _at: usize) -> Result<()> {
        self.values += 1;
        self.deepest = self.deepest.max(depth);
        Ok(())
    }

    fn annotation(&mut self, type_idx: TypeIdx, _len: u32, depth: u32, _at: usize) -> Result<()> {
        self.values += 1;
        self.deepest = self.deepest.max(depth);
        self.dex.type_ids().get(type_idx)?;
        self.open(depth + 1);
        Ok(())
    }

    fn element(&mut self, name: StringIdx, depth: u32, at: usize) -> Result<()> {
        self.dex.string_ids().get(name)?;
        if let Some(last) = self.names.get_mut(depth as usize) {
            if *last != NO_INDEX && *last >= name.raw() {
                return Err(malformed(off(at), "annotation elements not sorted by name"));
            }
            *last = name.raw();
        }
        Ok(())
    }
}

/// What a method's name makes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CtorName {
    /// An ordinary method.
    None,
    /// `<init>`, an instance constructor.
    Init,
    /// `<clinit>`, a static initializer.
    Clinit,
}

/// The access bits ART defines for fields: the low 16.
const FIELD_DEFINED: u32 = 0xFFFF;
/// The access bits ART defines for methods: the low 16 plus
/// `ACC_CONSTRUCTOR` and `ACC_DECLARED_SYNCHRONIZED`.
const METHOD_DEFINED: u32 =
    0xFFFF | AccessFlags::CONSTRUCTOR.bits() | AccessFlags::DECLARED_SYNCHRONIZED.bits();
/// The access bits ART defines for classes: the low 16.
const CLASS_DEFINED: u32 = 0xFFFF;

/// The method flags ART's rules look at once placement is checked.
const METHOD_RULE_FLAGS: AccessFlags = AccessFlags(
    AccessFlags::PUBLIC.bits()
        | AccessFlags::PRIVATE.bits()
        | AccessFlags::PROTECTED.bits()
        | AccessFlags::STATIC.bits()
        | AccessFlags::FINAL.bits()
        | AccessFlags::SYNTHETIC.bits()
        | AccessFlags::SYNCHRONIZED.bits()
        | AccessFlags::BRIDGE.bits()
        | AccessFlags::VARARGS.bits()
        | AccessFlags::NATIVE.bits()
        | AccessFlags::ABSTRACT.bits()
        | AccessFlags::STRICT.bits(),
);

/// The flags an instance constructor with code may carry, among
/// [`METHOD_RULE_FLAGS`].
const INIT_ALLOWED: AccessFlags = AccessFlags(
    AccessFlags::PUBLIC.bits()
        | AccessFlags::PRIVATE.bits()
        | AccessFlags::PROTECTED.bits()
        | AccessFlags::STRICT.bits()
        | AccessFlags::VARARGS.bits()
        | AccessFlags::SYNTHETIC.bits(),
);

/// The flags an abstract method may not carry.
const ABSTRACT_EXCLUDES: AccessFlags = AccessFlags(
    AccessFlags::PRIVATE.bits()
        | AccessFlags::STATIC.bits()
        | AccessFlags::FINAL.bits()
        | AccessFlags::NATIVE.bits()
        | AccessFlags::STRICT.bits()
        | AccessFlags::SYNCHRONIZED.bits(),
);

/// The flags every interface field carries from version 037.
const PUBLIC_STATIC_FINAL: AccessFlags = AccessFlags(
    AccessFlags::PUBLIC.bits() | AccessFlags::STATIC.bits() | AccessFlags::FINAL.bits(),
);

/// Whether at most one of `public`, `protected` and `private` is set.
const fn at_most_one_visibility(flags: AccessFlags) -> bool {
    (flags.bits() & 0x7).count_ones() <= 1
}

/// The first rule of ART's field access-flag checks that `flags` breaks,
/// for a field of a class with `class` flags. `strict` is set from version
/// 037, where ART turns its interface warnings into errors.
fn field_flags_violation(
    flags: AccessFlags,
    class: AccessFlags,
    strict: bool,
) -> Option<&'static str> {
    if flags.bits() & !FIELD_DEFINED != 0 {
        return Some("field access flags beyond 16 bits");
    }
    if !at_most_one_visibility(flags) {
        return Some("field has more than one of public, protected and private");
    }
    if class.is_interface() {
        if strict {
            if !flags.contains(PUBLIC_STATIC_FINAL) {
                return Some("interface field is not public static final");
            }
            let extra = (flags & AccessFlags::FIELD_MASK)
                .without(PUBLIC_STATIC_FINAL.with(AccessFlags::SYNTHETIC));
            if !extra.is_empty() {
                return Some("interface field has a flag other than public static final synthetic");
            }
        }
        return None;
    }
    if flags.contains(AccessFlags::VOLATILE.with(AccessFlags::FINAL)) {
        return Some("field is both volatile and final");
    }
    None
}

/// The first rule of ART's method access-flag checks that `flags` breaks,
/// for a method named as `ctor` says, of a class with `class` flags, found
/// in the direct list when `in_direct_list`. `strict` is set from version
/// 037, where ART turns several warnings into errors.
fn method_flags_violation(
    flags: AccessFlags,
    class: AccessFlags,
    ctor: CtorName,
    has_code: bool,
    in_direct_list: bool,
    strict: bool,
) -> Option<&'static str> {
    if flags.bits() & !METHOD_DEFINED != 0 {
        return Some("method access flags beyond the defined bits");
    }
    if !at_most_one_visibility(flags) {
        return Some("method has more than one of public, protected and private");
    }
    let by_name = ctor != CtorName::None;
    if flags.is_constructor() && !by_name {
        return Some("ACC_CONSTRUCTOR on a method not named <init> or <clinit>");
    }
    if by_name && strict && flags.is_static() != (ctor == CtorName::Clinit) {
        return Some("constructor ACC_STATIC does not match its name");
    }
    let direct = flags.intersects(AccessFlags::STATIC.with(AccessFlags::PRIVATE)) || by_name;
    if direct != in_direct_list {
        return Some("method in the wrong class_data list for its flags");
    }
    let f = flags & METHOD_RULE_FLAGS;
    let interface = class.is_interface();
    let reachable = AccessFlags::PUBLIC
        .with(AccessFlags::STATIC)
        .with(AccessFlags::PRIVATE);
    if interface && strict && !f.intersects(reachable) {
        return Some("interface method is neither public, private nor static");
    }
    if !has_code {
        if !f.intersects(AccessFlags::NATIVE.with(AccessFlags::ABSTRACT)) {
            return Some("concrete method has no code");
        }
        if by_name && strict {
            return Some("constructor has no code");
        }
        if f.is_abstract() && f.intersects(ABSTRACT_EXCLUDES) {
            return Some(
                "abstract method is also private, static, final, native, strictfp or synchronized",
            );
        }
        if interface && strict && !f.contains(AccessFlags::PUBLIC.with(AccessFlags::ABSTRACT)) {
            return Some("interface method without code is not public abstract");
        }
        return None;
    }
    if f.intersects(AccessFlags::NATIVE.with(AccessFlags::ABSTRACT)) {
        return Some("abstract or native method has code");
    }
    if ctor == CtorName::Init && !f.without(INIT_ALLOWED).is_empty() {
        return Some(
            "instance constructor has a flag other than visibility, strictfp, varargs and synthetic",
        );
    }
    None
}

impl Dex<'_> {
    /// Checks the whole logical file against the rules of ART's DEX file
    /// verifier and returns what it counted, or the first violation as an
    /// error that locates it.
    ///
    /// Every section of the map list is walked in offset order and every
    /// item of it decoded once: sections may not overlap, data sections lie
    /// inside the data section, padding is zero (before version 041), and
    /// each item is checked on its own (structure, indices in range,
    /// sorting rules, MUTF-8, code with its tries and handlers, the debug
    /// state machine, every encoded value). Then every offset the tables
    /// and items hold must name a listed item of the type the format gives
    /// it, and the rules that relate items apply: tables sorted and unique,
    /// member names and descriptors made of ART's name characters (see
    /// [`is_strict_member_name`]), classes
    /// defined after their superclass and interfaces, class data,
    /// annotations directories and static values consistent with the class
    /// that owns them, access flags legal, call sites well formed, and the
    /// hidden-API flags in class order. Rules ART only warns about before
    /// version 037 apply from 037. Shared items are not walked again, so
    /// the cost is linear in the size of the file.
    ///
    /// What ART accepts is accepted here: a class data list may repeat a
    /// member; a class hierarchy may be cyclic across classes; a
    /// `debug_info_off` only has to lie in the data section
    /// ([`VerifyStats::unlisted_debug_info_offs`]); `call_site_ids` may be
    /// out of offset order ([`VerifyStats::call_site_ids_out_of_order`]);
    /// and encoded values may nest more deeply than
    /// [`MAX_NESTING`], which the readers
    /// refuse to decode ([`VerifyStats::deeply_nested_items`]).
    pub fn verify(&self) -> Result<VerifyStats> {
        let mut v = Verifier {
            dex: self,
            stats: VerifyStats::default(),
            scratch: Scratch::default(),
            index: ItemIndex::default(),
            data: 0..0,
        };
        v.run()?;
        Ok(v.stats)
    }
}

impl Verifier<'_, '_> {
    fn run(&mut self) -> Result<()> {
        self.verify_header()?;
        self.verify_map()?;
        self.walk_sections()?;
        self.verify_strings()?;
        self.verify_types()?;
        self.verify_protos()?;
        self.verify_fields()?;
        self.verify_methods()?;
        self.verify_class_defs()?;
        self.verify_method_handles()?;
        self.verify_call_sites()?;
        self.verify_item_references()?;
        self.verify_hiddenapi()
    }

    /// Length of the reachable bytes.
    fn limit(&self) -> usize {
        self.dex.bytes().len()
    }

    /// Whether ART's version 037 rules apply (they are warnings before).
    fn strict(&self) -> bool {
        self.dex.version() >= Version::V037
    }

    /// Whether this is a version 041 container file.
    fn container(&self) -> bool {
        self.dex.version().is_container()
    }

    /// First byte of a type's descriptor: `L` for a class, `[` for an
    /// array, the primitive character otherwise. Read from the cache that
    /// [`verify_types`](Self::verify_types) fills, which runs first.
    fn type_tag(&self, idx: TypeIdx) -> Result<u8> {
        self.dex.type_ids().get(idx)?;
        Ok(self
            .scratch
            .type_tags
            .get(idx.raw() as usize)
            .copied()
            .unwrap_or(0))
    }

    /// What string `idx` is as a member name, checked once per string.
    fn name_class(&mut self, idx: StringIdx) -> Result<NameClass> {
        let slot = idx.raw() as usize;
        if let Some(&known) = self.scratch.names.get(slot)
            && known != NameClass::Unknown
        {
            return Ok(known);
        }
        let bytes = self.dex.string(idx)?.as_bytes();
        let class = if is_strict_member_name(bytes) {
            match bytes {
                b"<init>" => NameClass::Init,
                b"<clinit>" => NameClass::Clinit,
                [b'<', ..] => NameClass::OtherAngle,
                _ => NameClass::Plain,
            }
        } else {
            NameClass::Invalid
        };
        if let Some(entry) = self.scratch.names.get_mut(slot) {
            *entry = class;
        }
        Ok(class)
    }

    /// Checks that `size` bytes at `at` lie inside the file, at or after
    /// this logical file's header (a logical file of a container may only
    /// refer to later data), and that the offset is zero exactly when the
    /// size is.
    fn section(&self, at: Offset, size: u32, what: &'static str) -> Result<()> {
        if size == 0 {
            return if at.is_zero() {
                Ok(())
            } else {
                Err(malformed(at, what))
            };
        }
        if at.is_zero() || at < self.dex.header().header_offset {
            return Err(malformed(at, what));
        }
        match at.as_usize().checked_add(size as usize) {
            Some(end) if end <= self.limit() => Ok(()),
            _ => Err(malformed(at, what)),
        }
    }

    /// Checks that an item this logical file refers to does not lie before
    /// its header: a logical file of a container may only refer to later
    /// data. Always true before version 041, where the header is at zero.
    fn after_header(&self, at: Offset, what: &'static str) -> Result<()> {
        if at < self.dex.header().header_offset {
            Err(malformed(at, what))
        } else {
            Ok(())
        }
    }

    fn verify_header(&mut self) -> Result<()> {
        let h = self.dex.header();
        let here = h.header_offset;
        if !h.map_off.is_aligned(4) {
            return Err(Error::Misaligned {
                at: h.map_off,
                align: 4,
            });
        }
        self.after_header(h.map_off, "map lies before its header")?;
        self.section(h.link_off, h.link_size, "link section outside the file")?;
        if self.container() {
            // The data of a logical file in a container is everything from
            // its header to the end of the container, as ART takes it.
            self.data = here.as_usize()..self.limit();
        } else {
            self.section(h.data_off, h.data_size, "data section outside the file")?;
            let start = h.data_off.as_usize();
            self.data = start..start + h.data_size as usize;
        }
        if h.type_ids_size > 0xFFFF {
            return Err(malformed(here, "more than 65535 type_ids"));
        }
        if h.proto_ids_size > 0xFFFF {
            return Err(malformed(here, "more than 65535 proto_ids"));
        }
        for kind in [
            TableKind::StringIds,
            TableKind::TypeIds,
            TableKind::ProtoIds,
            TableKind::FieldIds,
            TableKind::MethodIds,
            TableKind::ClassDefs,
        ] {
            let Some((at, count)) = h.table(kind) else {
                continue;
            };
            if count == 0 {
                if !at.is_zero() {
                    return Err(malformed(at, "table offset is not zero for an empty table"));
                }
            } else {
                if !at.is_aligned(4) {
                    return Err(Error::Misaligned { at, align: 4 });
                }
                self.after_header(at, "table lies before its header")?;
            }
        }
        Ok(())
    }

    fn verify_map(&mut self) -> Result<()> {
        let h = *self.dex.header();
        let map = self.dex.map_list()?;
        let mut seen = 0u32;
        let mut last_offset: Option<Offset> = None;
        // As ART's CheckMap: the data items cannot outnumber the bytes of
        // the data section, so a hostile count is caught before the walk.
        let mut data_items_left = self.data.len();
        for (i, item) in map.iter().enumerate() {
            let at = map
                .item_offset(u32::try_from(i).unwrap_or(u32::MAX))
                .unwrap_or(map.offset());
            if !item.kind.is_known() {
                return Err(malformed(at, "unknown map item type"));
            }
            if item.offset.as_usize() >= self.limit() {
                return Err(malformed(at, "map item offset outside the file"));
            }
            if item.offset < h.header_offset {
                return Err(malformed(at, "map item lies before its header"));
            }
            if !item.offset.is_aligned(item.kind.alignment()) {
                return Err(Error::Misaligned {
                    at: item.offset,
                    align: item.kind.alignment(),
                });
            }
            let bit = MapItemType::ALL
                .iter()
                .position(|&k| k == item.kind)
                .unwrap_or(31);
            if seen & (1 << bit) != 0 {
                return Err(malformed(at, "duplicate map item type"));
            }
            seen |= 1 << bit;
            if last_offset.is_some_and(|last| last >= item.offset) {
                return Err(malformed(at, "map items not in offset order"));
            }
            last_offset = Some(item.offset);
            let expect = match item.kind {
                MapItemType::HeaderItem => Some((h.header_offset, 1)),
                MapItemType::MapList => Some((h.map_off, 1)),
                MapItemType::StringIdItem => h.table(TableKind::StringIds),
                MapItemType::TypeIdItem => h.table(TableKind::TypeIds),
                MapItemType::ProtoIdItem => h.table(TableKind::ProtoIds),
                MapItemType::FieldIdItem => h.table(TableKind::FieldIds),
                MapItemType::MethodIdItem => h.table(TableKind::MethodIds),
                MapItemType::ClassDefItem => h.table(TableKind::ClassDefs),
                _ => None,
            };
            if expect.is_some_and(|(off, count)| off != item.offset || count != item.size) {
                return Err(malformed(at, "map item disagrees with the header"));
            }
            if is_data_section(item.kind) {
                data_items_left = data_items_left
                    .checked_sub(item.size as usize)
                    .ok_or_else(|| malformed(at, "more data items than data section bytes"))?;
            }
        }
        let required: [(MapItemType, bool); 8] = [
            (MapItemType::HeaderItem, true),
            (MapItemType::MapList, true),
            (MapItemType::StringIdItem, h.string_ids_size != 0),
            (MapItemType::TypeIdItem, h.type_ids_size != 0),
            (MapItemType::ProtoIdItem, h.proto_ids_size != 0),
            (MapItemType::FieldIdItem, h.field_ids_size != 0),
            (MapItemType::MethodIdItem, h.method_ids_size != 0),
            (MapItemType::ClassDefItem, h.class_defs_size != 0),
        ];
        for (kind, needed) in required {
            let bit = MapItemType::ALL
                .iter()
                .position(|&k| k == kind)
                .unwrap_or(31);
            if needed && seen & (1 << bit) == 0 {
                return Err(malformed(
                    map.offset(),
                    "map list is missing a required section",
                ));
            }
        }
        self.stats.map_items = map.len();
        Ok(())
    }

    /// Requires the bytes `from..to` to be zero before version 041, as
    /// ART's `CheckPadding` does; version 041 skips them, because the
    /// sections of the logical files of a container interleave.
    fn padding(&self, from: usize, to: usize) -> Result<()> {
        if self.container() || from >= to {
            return Ok(());
        }
        let bytes = self.dex.bytes().get(from..to).ok_or(Error::Truncated {
            at: off(from),
            need: to - from,
        })?;
        match bytes.iter().position(|&b| b != 0) {
            Some(i) => Err(malformed(off(from + i), "non-zero padding between items")),
            None => Ok(()),
        }
    }

    /// The section pass: every section of the map in offset order, every
    /// item of each once, recording the start and type of each data item.
    fn walk_sections(&mut self) -> Result<()> {
        let h = *self.dex.header();
        let map = self.dex.map_list()?;
        let mut cursor = h.header_offset.as_usize();
        for item in &map {
            let start = item.offset.as_usize();
            if cursor > start {
                return Err(malformed(
                    item.offset,
                    "map sections overlap or are out of order",
                ));
            }
            self.padding(cursor, start)?;
            let records = |size: usize| {
                (item.size as usize)
                    .checked_mul(size)
                    .and_then(|len| start.checked_add(len))
                    .ok_or_else(|| malformed(item.offset, "section size overflows"))
            };
            cursor = match item.kind {
                MapItemType::HeaderItem => start + h.header_size as usize,
                MapItemType::StringIdItem => records(StringIdx::RECORD_SIZE)?,
                MapItemType::TypeIdItem => records(TypeIdx::RECORD_SIZE)?,
                MapItemType::ProtoIdItem => records(ProtoIdx::RECORD_SIZE)?,
                MapItemType::FieldIdItem => records(FieldIdx::RECORD_SIZE)?,
                MapItemType::MethodIdItem => records(MethodIdx::RECORD_SIZE)?,
                MapItemType::ClassDefItem => records(ClassDefIdx::RECORD_SIZE)?,
                MapItemType::CallSiteIdItem => records(crate::ids::CallSiteIdx::RECORD_SIZE)?,
                MapItemType::MethodHandleItem => records(crate::ids::MethodHandleIdx::RECORD_SIZE)?,
                MapItemType::MapList => start + 4 + map.len() as usize * crate::map::MAP_ITEM_SIZE,
                kind => {
                    let (data_start, data_end) = (self.data.start, self.data.end);
                    let in_data = |at: usize| data_start <= at && at <= data_end;
                    if !in_data(start) {
                        return Err(malformed(
                            item.offset,
                            "data section outside data_off..data_size",
                        ));
                    }
                    let end = self.walk_data_section(kind, start, item.size)?;
                    if !in_data(end) {
                        return Err(malformed(
                            item.offset,
                            "data section extends past data_off + data_size",
                        ));
                    }
                    end
                }
            };
            if cursor > self.limit() {
                return Err(Error::Truncated {
                    at: item.offset,
                    need: cursor - start,
                });
            }
        }
        Ok(())
    }

    /// Walks the `count` items of a data section of type `kind` starting at
    /// `start`, checking each, and returns where the section ends.
    fn walk_data_section(&mut self, kind: MapItemType, start: usize, count: u32) -> Result<usize> {
        let align = kind.alignment() as usize;
        let mut pos = start;
        for _ in 0..count {
            let aligned = pos
                .checked_next_multiple_of(align.max(1))
                .ok_or(Error::Truncated {
                    at: off(pos),
                    need: align,
                })?;
            self.padding(pos, aligned)?;
            pos = aligned;
            let at = off(pos);
            let end = match kind {
                MapItemType::TypeList => self.check_type_list(at)?,
                MapItemType::AnnotationSetRefList => {
                    self.stats.annotation_set_ref_lists += 1;
                    let list = AnnotationSetRefList::parse(self.dex.bytes(), at)?;
                    pos + 4 + 4 * list.len() as usize
                }
                MapItemType::AnnotationSetItem => {
                    self.stats.annotation_sets += 1;
                    let set = AnnotationSet::parse(self.dex.bytes(), at)?;
                    pos + 4 + 4 * set.len() as usize
                }
                MapItemType::ClassDataItem => self.check_class_data(at)?,
                MapItemType::CodeItem => self.check_code(at)?,
                MapItemType::StringDataItem => {
                    let s = DexStr::parse(self.dex.bytes(), at)?;
                    s.validate()?;
                    s.data_offset().as_usize() + s.len() + 1
                }
                MapItemType::DebugInfoItem => self.check_debug_info(at)?,
                MapItemType::AnnotationItem => self.check_annotation_item(at)?,
                MapItemType::EncodedArrayItem => self.check_encoded_array(at)?,
                MapItemType::AnnotationsDirectoryItem => self.check_directory(at)?,
                MapItemType::HiddenapiClassDataItem => {
                    let data =
                        HiddenApiData::parse(self.dex.bytes(), at, self.dex.class_defs().len())?;
                    pos + data.size() as usize
                }
                _ => return Err(malformed(at, "unknown map item type")),
            };
            self.index.items.push((at.0, kind));
            pos = end;
        }
        Ok(pos)
    }

    /// A `type_list`: every entry names a type. Returns where it ends.
    fn check_type_list(&mut self, at: Offset) -> Result<usize> {
        let list = TypeList::parse(self.dex.bytes(), at)?;
        for t in &list {
            if !self.dex.type_ids().contains(t) {
                return Err(Error::IndexOutOfRange {
                    table: TableKind::TypeIds,
                    idx: t.raw(),
                    len: self.dex.type_ids().len(),
                });
            }
        }
        self.stats.type_lists += 1;
        Ok(at.as_usize() + 4 + 2 * list.len() as usize)
    }

    /// A `class_data_item` on its own, as ART's `CheckIntraClassDataItem`:
    /// every member index in range, each field in the list its
    /// `ACC_STATIC` puts it in, and no field both static and instance or
    /// method both direct and virtual. The iterators resolve index deltas
    /// with checked addition, so indices never decrease within a list; a
    /// repeated index (a zero delta) is accepted, as ART accepts it.
    /// Returns where the item ends.
    fn check_class_data(&mut self, at: Offset) -> Result<usize> {
        let data = ClassData::parse(self.dex.bytes(), at)?;
        let fields = self.dex.field_ids();
        let methods = self.dex.method_ids();
        let s = &mut self.scratch;
        s.sorted.clear();
        for (list, expect_static) in [
            (data.static_fields(), true),
            (data.instance_fields(), false),
        ] {
            for field in list {
                let field = field?;
                fields.get(field.field_idx)?;
                if field.access.is_static() != expect_static {
                    return Err(malformed(
                        at,
                        "field in the wrong class_data list for its ACC_STATIC",
                    ));
                }
                let raw = field.field_idx.raw();
                if expect_static {
                    s.sorted.push(raw);
                } else if s.sorted.binary_search(&raw).is_ok() {
                    return Err(malformed(
                        at,
                        "instance field has the index of a static field",
                    ));
                }
            }
        }
        s.sorted.clear();
        for (list, direct) in [
            (data.direct_methods(), true),
            (data.virtual_methods(), false),
        ] {
            for method in list {
                let method = method?;
                methods.get(method.method_idx)?;
                let raw = method.method_idx.raw();
                if direct {
                    s.sorted.push(raw);
                } else if s.sorted.binary_search(&raw).is_ok() {
                    return Err(malformed(
                        at,
                        "virtual method has the index of a direct method",
                    ));
                }
            }
        }
        Ok(at.as_usize() + data.byte_len())
    }

    /// A `code_item` on its own: registers, padding, tries and handlers.
    /// Returns where it ends: after the instructions, or after the last
    /// handler when there are tries.
    fn check_code(&mut self, at: Offset) -> Result<usize> {
        let code = Code::parse(self.dex.bytes(), at)?;
        if code.ins_size > code.registers_size {
            return Err(malformed(at, "ins_size exceeds registers_size"));
        }
        // Up to five outgoing words fit the short invoke forms, which may
        // repeat a register; longer argument lists are register ranges.
        if code.outs_size > 5 && code.outs_size > code.registers_size {
            return Err(malformed(at, "outs_size exceeds registers_size"));
        }
        let insns_end = at.as_usize() + CODE_HEADER_SIZE + code.insns.len();
        if code.tries_size() == 0 {
            return Ok(insns_end);
        }
        let insns_size = code.insns_size();
        if insns_size % 2 == 1 {
            // Code::parse read past the padding, so it is inside the file.
            if read_u16(self.dex.bytes(), insns_end)? != 0 {
                return Err(malformed(
                    off(insns_end),
                    "non-zero padding before the tries",
                ));
            }
        }
        let list = code.catch_handlers();
        if list.is_empty() || list.len() > 0xFFFF {
            return Err(malformed(
                list.offset(),
                "catch handler list size not in 1..=65535",
            ));
        }
        let handler_offs = &mut self.scratch.handlers;
        handler_offs.clear();
        let mut end = list.offset().as_usize();
        for handler in &list {
            let handler = handler?;
            for (t, addr) in handler.catches() {
                if !self.dex.type_ids().contains(t) {
                    return Err(Error::IndexOutOfRange {
                        table: TableKind::TypeIds,
                        idx: t.raw(),
                        len: self.dex.type_ids().len(),
                    });
                }
                if addr.0 >= insns_size {
                    return Err(malformed(
                        handler.offset(),
                        "catch address outside the code",
                    ));
                }
            }
            if handler.catch_all().is_some_and(|a| a.0 >= insns_size) {
                return Err(malformed(
                    handler.offset(),
                    "catch-all address outside the code",
                ));
            }
            // Handlers follow each other, so their offsets are ascending.
            handler_offs.push(handler.offset().0 - list.offset().0);
            end = handler.offset().as_usize() + handler.byte_len();
            self.stats.catch_handlers += 1;
        }
        let mut last_end = 0u32;
        for t in code.tries() {
            if t.start.0 < last_end {
                return Err(malformed(
                    code.tries_offset(),
                    "try ranges out of order or overlapping",
                ));
            }
            if t.start.0 >= insns_size {
                return Err(malformed(code.tries_offset(), "try start outside the code"));
            }
            let Some(try_end) = t.end() else {
                return Err(malformed(code.tries_offset(), "try range overflows"));
            };
            if try_end.0 > insns_size {
                return Err(malformed(code.tries_offset(), "try end outside the code"));
            }
            if handler_offs
                .binary_search(&u32::from(t.handler_off))
                .is_err()
            {
                return Err(malformed(
                    code.tries_offset(),
                    "try handler_off does not name a handler",
                ));
            }
            last_end = try_end.0;
            self.stats.tries += 1;
        }
        Ok(end)
    }

    /// Checks a string index that may be `NONE`.
    fn optional_string(&self, idx: StringIdx) -> Result<()> {
        if idx.is_some() {
            self.dex.string_ids().get(idx)?;
        }
        Ok(())
    }

    /// Checks a type index that may be `NONE`.
    fn optional_type(&self, idx: TypeIdx) -> Result<()> {
        if idx.is_some() {
            self.dex.type_ids().get(idx)?;
        }
        Ok(())
    }

    /// A `debug_info_item`: the parameter names, then every opcode, with
    /// the string and type indices each names. Registers are checked
    /// against the 16-bit limit as ART's verifier does; the frame is not
    /// known here. Returns where the item ends, after `DBG_END_SEQUENCE`.
    fn check_debug_info(&mut self, at: Offset) -> Result<usize> {
        // Parsing bounds the parameter count before reading the names.
        let info = DebugInfo::parse(self.dex.bytes(), at)?;
        for name in info.parameter_names() {
            self.optional_string(name)?;
        }
        let mut events = info.events();
        for event in &mut events {
            match event?.kind {
                DebugEventKind::StartLocal {
                    name,
                    type_,
                    signature,
                    ..
                } => {
                    self.optional_string(name)?;
                    self.optional_type(type_)?;
                    self.optional_string(signature)?;
                }
                DebugEventKind::SetFile(name) => self.optional_string(name)?,
                _ => {}
            }
            self.stats.debug_events += 1;
        }
        self.stats.debug_info_items += 1;
        Ok(events.offset().as_usize())
    }

    /// Walks the values `start` names with the checking visitor, counting
    /// them and the item when it nests a value deeper than the readers go.
    fn check_values(&mut self, start: WalkStart, top_annotation: bool) -> Result<usize> {
        let mut check = ValueCheck {
            dex: self.dex,
            names: &mut self.scratch.element_names,
            values: 0,
            deepest: 0,
        };
        if top_annotation {
            check.open(start.nesting);
        }
        let end = walk(
            self.dex.bytes(),
            start,
            &mut self.scratch.frames,
            &mut check,
        )?;
        self.stats.encoded_values += check.values;
        if check.deepest >= MAX_NESTING {
            self.stats.deeply_nested_items += 1;
        }
        Ok(end)
    }

    /// An `encoded_array_item` (static values or a call site): every value
    /// decoded with its indices checked. Returns where it ends.
    fn check_encoded_array(&mut self, at: Offset) -> Result<usize> {
        let (count, n) = uleb128(self.dex.bytes(), at.as_usize())?;
        let start = WalkStart {
            pos: at.as_usize() + n,
            count,
            elements: false,
            nesting: 1,
            limit: VERIFY_NESTING,
        };
        let end = self.check_values(start, false)?;
        self.stats.encoded_arrays += 1;
        Ok(end)
    }

    /// An `annotation_item`: its visibility, its type, and its elements,
    /// sorted by name without duplicates, every value decoded with its
    /// indices checked. Returns where it ends.
    fn check_annotation_item(&mut self, at: Offset) -> Result<usize> {
        let item = crate::annotations::Annotation::parse(self.dex.bytes(), at)?;
        let annotation: EncodedAnnotation<'_> = item.annotation;
        self.dex.type_ids().get(annotation.type_idx)?;
        let start = WalkStart {
            pos: annotation.elements_offset(),
            count: annotation.len(),
            elements: true,
            nesting: 1,
            limit: VERIFY_NESTING,
        };
        let end = self.check_values(start, true)?;
        self.stats.annotations += 1;
        Ok(end)
    }

    /// An `annotations_directory_item` on its own, as ART's
    /// `CheckIntraAnnotationsDirectoryItem`: its entries name existing
    /// members and are sorted by index without duplicates. Returns where it
    /// ends.
    fn check_directory(&mut self, at: Offset) -> Result<usize> {
        let dir = AnnotationsDirectory::parse(self.dex.bytes(), at)?;
        let mut prev: Option<u32> = None;
        for (idx, _) in dir.raw_field_entries() {
            self.dex.field_ids().get(FieldIdx(idx))?;
            if prev.is_some_and(|p| p >= idx) {
                return Err(malformed(at, "field annotations not sorted by field_idx"));
            }
            prev = Some(idx);
        }
        let mut prev: Option<u32> = None;
        for (idx, _) in dir.raw_method_entries() {
            self.dex.method_ids().get(MethodIdx(idx))?;
            if prev.is_some_and(|p| p >= idx) {
                return Err(malformed(at, "method annotations not sorted by method_idx"));
            }
            prev = Some(idx);
        }
        let mut prev: Option<u32> = None;
        for (idx, _) in dir.raw_parameter_entries() {
            self.dex.method_ids().get(MethodIdx(idx))?;
            if prev.is_some_and(|p| p >= idx) {
                return Err(malformed(
                    at,
                    "parameter annotations not sorted by method_idx",
                ));
            }
            prev = Some(idx);
        }
        self.stats.annotations_directories += 1;
        Ok(dir.end())
    }

    fn verify_strings(&mut self) -> Result<()> {
        let table = self.dex.string_ids();
        let mut prev: Option<DexStr<'_>> = None;
        for (idx, id) in table.entries() {
            self.after_header(id.data_off, "string data lies before its header")?;
            self.index
                .expect(id.data_off, MapItemType::StringDataItem)?;
            // The section walk validated the string data.
            let s = DexStr::parse(self.dex.bytes(), id.data_off)?;
            if prev.is_some_and(|p| p.cmp_utf16(&s) != std::cmp::Ordering::Less) {
                return Err(malformed(
                    record_at(&table, idx),
                    "string_ids not sorted or not unique",
                ));
            }
            prev = Some(s);
            self.stats.strings += 1;
        }
        self.scratch.names.clear();
        self.scratch
            .names
            .resize(table.len() as usize, NameClass::Unknown);
        Ok(())
    }

    fn verify_types(&mut self) -> Result<()> {
        let table = self.dex.type_ids();
        let mut prev: Option<StringIdx> = None;
        self.scratch.type_tags.clear();
        for (idx, id) in table.entries() {
            let desc = self.dex.type_desc(idx)?;
            if !is_strict_type_descriptor(desc.as_bytes()) {
                return Err(Error::BadTypeDescriptor {
                    at: desc.data_offset(),
                });
            }
            // The strict rules imply the lenient ones the readers apply.
            TypeDescriptor::from_dex_str(desc)?;
            self.scratch
                .type_tags
                .push(desc.as_bytes().first().copied().unwrap_or(0));
            if prev.is_some_and(|p| p >= id.descriptor) {
                return Err(malformed(
                    record_at(&table, idx),
                    "type_ids not sorted or not unique",
                ));
            }
            prev = Some(id.descriptor);
            self.stats.types += 1;
        }
        Ok(())
    }

    /// The first byte of string `idx`, read without scanning the string.
    fn first_byte(&self, idx: StringIdx) -> Result<Option<u8>> {
        let id = self.dex.string_ids().get(idx)?;
        let (_, n) = uleb128(self.dex.bytes(), id.data_off.as_usize())?;
        let b = read_u8(self.dex.bytes(), id.data_off.as_usize() + n)?;
        Ok((b != 0).then_some(b))
    }

    fn verify_protos(&mut self) -> Result<()> {
        let table = self.dex.proto_ids();
        let mut prev: Option<(TypeIdx, TypeList<'_>)> = None;
        for (idx, id) in table.entries() {
            let at = record_at(&table, idx);
            let ret = self.type_tag(id.return_type)?;
            let params = match id.parameters_off {
                Some(off) => {
                    self.after_header(off, "parameter list lies before its header")?;
                    self.index.expect(off, MapItemType::TypeList)?;
                    self.dex.type_list(off)?
                }
                None => TypeList::empty(),
            };
            // A shorty and a parameter list shared by many prototypes are
            // compared once; the return type differs between them, and its
            // character is read without scanning the shorty.
            let key = (id.shorty.raw(), params.offset().0);
            if self.scratch.shorty_checks.contains(&key) {
                if self.first_byte(id.shorty)? != Some(shorty_of(ret)) {
                    return Err(malformed(at, "shorty does not match the return type"));
                }
            } else {
                let shorty = self.dex.string(id.shorty)?;
                let shorty_bytes = shorty.as_bytes();
                if shorty_bytes.len() != 1 + params.len() as usize {
                    return Err(malformed(
                        at,
                        "shorty length does not match the parameter count",
                    ));
                }
                if shorty_bytes.first() != Some(&shorty_of(ret)) {
                    return Err(malformed(at, "shorty does not match the return type"));
                }
                for (p, &sc) in params.iter().zip(shorty_bytes.iter().skip(1)) {
                    let tag = self.type_tag(p)?;
                    if tag == b'V' {
                        return Err(malformed(at, "void parameter type"));
                    }
                    if shorty_of(tag) != sc {
                        return Err(malformed(at, "shorty does not match a parameter type"));
                    }
                }
                self.scratch.shorty_checks.insert(key);
            }
            if let Some((prev_ret, prev_params)) = prev {
                let pair = (prev_params.offset().0, params.offset().0);
                let order = match prev_ret.cmp(&id.return_type) {
                    // The same list with the same return type is a duplicate.
                    std::cmp::Ordering::Equal if pair.0 == pair.1 => std::cmp::Ordering::Equal,
                    std::cmp::Ordering::Equal if self.scratch.proto_orders.contains(&pair) => {
                        std::cmp::Ordering::Less
                    }
                    std::cmp::Ordering::Equal => {
                        let order = prev_params.iter().cmp(params.iter());
                        if order == std::cmp::Ordering::Less {
                            self.scratch.proto_orders.insert(pair);
                        }
                        order
                    }
                    other => other,
                };
                if order != std::cmp::Ordering::Less {
                    return Err(malformed(at, "proto_ids not sorted or not unique"));
                }
            }
            prev = Some((id.return_type, params));
            self.stats.protos += 1;
        }
        Ok(())
    }

    fn verify_fields(&mut self) -> Result<()> {
        let table = self.dex.field_ids();
        let mut prev: Option<(u32, u32, u32)> = None;
        for (idx, id) in table.entries() {
            let at = record_at(&table, idx);
            if self.type_tag(id.class)? != b'L' {
                return Err(malformed(at, "field class is not a class type"));
            }
            if self.type_tag(id.type_)? == b'V' {
                return Err(malformed(at, "field type is void"));
            }
            if self.name_class(id.name)? == NameClass::Invalid {
                return Err(malformed(at, "field name is not a valid member name"));
            }
            let key = (id.class.raw(), id.name.raw(), id.type_.raw());
            if prev.is_some_and(|p| p >= key) {
                return Err(malformed(at, "field_ids not sorted or not unique"));
            }
            prev = Some(key);
            self.stats.fields += 1;
        }
        Ok(())
    }

    fn verify_methods(&mut self) -> Result<()> {
        let table = self.dex.method_ids();
        let mut prev: Option<(u32, u32, u32)> = None;
        for (idx, id) in table.entries() {
            let at = record_at(&table, idx);
            if !matches!(self.type_tag(id.class)?, b'L' | b'[') {
                return Err(malformed(at, "method class is not a reference type"));
            }
            self.dex.proto_ids().get(id.proto)?;
            if self.name_class(id.name)? == NameClass::Invalid {
                return Err(malformed(at, "method name is not a valid member name"));
            }
            let key = (id.class.raw(), id.name.raw(), id.proto.raw());
            if prev.is_some_and(|p| p >= key) {
                return Err(malformed(at, "method_ids not sorted or not unique"));
            }
            prev = Some(key);
            self.stats.methods += 1;
        }
        Ok(())
    }

    fn verify_class_defs(&mut self) -> Result<()> {
        let table = self.dex.class_defs();
        // First pass: every class is a class type defined once. The second
        // pass needs to know where every class of the file is defined.
        self.scratch.defined_at.clear();
        self.scratch
            .defined_at
            .resize(self.dex.type_ids().len() as usize, NO_INDEX);
        for (idx, def) in table.entries() {
            let at = record_at(&table, idx);
            if self.type_tag(def.class)? != b'L' {
                return Err(malformed(at, "class_def class is not a class type"));
            }
            // type_tag succeeded, so the class indexes defined_at.
            if let Some(slot) = self.scratch.defined_at.get_mut(def.class.raw() as usize) {
                if *slot != NO_INDEX {
                    return Err(malformed(at, "a class is defined twice"));
                }
                *slot = idx.raw();
            }
        }
        for (idx, def) in table.entries() {
            self.verify_class_def(idx, &def, record_at(&table, idx))?;
            self.stats.class_defs += 1;
        }
        Ok(())
    }

    /// Whether type `t` is defined in this file after class definition `idx`.
    fn defined_after(&self, t: TypeIdx, idx: ClassDefIdx) -> bool {
        self.scratch
            .defined_at
            .get(t.raw() as usize)
            .is_some_and(|&d| d != NO_INDEX && d > idx.raw())
    }

    fn verify_class_def(&mut self, idx: ClassDefIdx, def: &ClassDefItem, at: Offset) -> Result<()> {
        let strict = self.strict();
        if def.access.bits() & !CLASS_DEFINED != 0 {
            return Err(malformed(at, "class access flags beyond 16 bits"));
        }
        if def.superclass.is_some() {
            if self.type_tag(def.superclass)? != b'L' {
                return Err(malformed(at, "superclass is not a class type"));
            }
            if strict {
                if def.superclass == def.class {
                    return Err(malformed(at, "class is its own superclass"));
                }
                if self.defined_after(def.superclass, idx) {
                    return Err(malformed(at, "superclass defined after the class"));
                }
            }
        }
        // The section walk validated every string, so the index is enough.
        self.optional_string(def.source_file)?;
        if let Some(off) = def.interfaces_off {
            self.verify_interfaces(idx, def, off)?;
        }
        if let Some(off) = def.annotations_off {
            self.after_header(off, "annotations directory lies before its header")?;
            self.index
                .expect(off, MapItemType::AnnotationsDirectoryItem)?;
            let dir = AnnotationsDirectory::parse(self.dex.bytes(), off)?;
            // The section walk checked that every entry names a member of
            // the first entry's class; that class must be this one.
            if let Some(definer) = self.directory_definer(&dir)?
                && definer != def.class
            {
                return Err(malformed(
                    off,
                    "annotations directory names members of another class",
                ));
            }
        }
        if let Some(off) = def.static_values_off {
            self.after_header(off, "static values lie before their header")?;
            self.index.expect(off, MapItemType::EncodedArrayItem)?;
        }
        if let Some(off) = def.class_data_off {
            self.after_header(off, "class data lies before its header")?;
            self.index.expect(off, MapItemType::ClassDataItem)?;
            let data = ClassData::parse(self.dex.bytes(), off)?;
            self.stats.class_data_items += 1;
            self.verify_class_data(&data, def)?;
            // As in ART, the static values are checked against the fields
            // only when the class data declares a member.
            if member_count(&data)? != 0
                && let Some(values) = def.static_values_off
            {
                self.verify_static_values(&data, values)?;
            }
        }
        Ok(())
    }

    /// The interfaces of class definition `idx`: class types without
    /// duplicates, from version 037 neither the class itself nor a class
    /// defined after it. A list shared by many classes is checked once; per
    /// class, the latest definition among its interfaces is compared.
    fn verify_interfaces(
        &mut self,
        idx: ClassDefIdx,
        def: &ClassDefItem,
        off: Offset,
    ) -> Result<()> {
        self.after_header(off, "interface list lies before its header")?;
        self.index.expect(off, MapItemType::TypeList)?;
        let list = self.dex.type_list(off)?;
        let cached = self.scratch.interface_lists.get(&off.0).copied();
        let latest = if let Some(latest) = cached {
            latest
        } else {
            let mut latest = NO_INDEX;
            for t in &list {
                if self.type_tag(t)? != b'L' {
                    return Err(malformed(off, "interface is not a class type"));
                }
                let d = self
                    .scratch
                    .defined_at
                    .get(t.raw() as usize)
                    .copied()
                    .unwrap_or(NO_INDEX);
                if d != NO_INDEX && (latest == NO_INDEX || d > latest) {
                    latest = d;
                }
            }
            let sorted = &mut self.scratch.sorted;
            sorted.clear();
            sorted.extend(list.iter().map(TypeIdx::raw));
            sorted.sort_unstable();
            if sorted.windows(2).any(|w| w.first() == w.last()) {
                return Err(malformed(off, "duplicate interface"));
            }
            self.scratch.interface_lists.insert(off.0, latest);
            latest
        };
        if self.strict() && latest != NO_INDEX && latest >= idx.raw() {
            // Some interface is this class or a class defined after it;
            // find which, for the message.
            for t in &list {
                if t == def.class {
                    return Err(malformed(off, "class implements itself"));
                }
                if self.defined_after(t, idx) {
                    return Err(malformed(off, "interface defined after the class"));
                }
            }
        }
        Ok(())
    }

    /// The class whose members an annotations directory names: the class
    /// of its first entry, or `None` when it names no member.
    fn directory_definer(&self, dir: &AnnotationsDirectory<'_>) -> Result<Option<TypeIdx>> {
        if let Some((idx, _)) = dir.raw_field_entries().next() {
            return Ok(Some(self.dex.field(FieldIdx(idx))?.class));
        }
        let method = dir
            .raw_method_entries()
            .next()
            .or_else(|| dir.raw_parameter_entries().next());
        match method {
            Some((idx, _)) => Ok(Some(self.dex.method(MethodIdx(idx))?.class)),
            None => Ok(None),
        }
    }

    /// Constructors return `void`; static initializers also take nothing.
    /// Reads the prototype's record only, so a long parameter list is not
    /// walked once per constructor.
    fn verify_ctor_signature(&self, proto: ProtoIdx, ctor: CtorName, at: Offset) -> Result<()> {
        let p = self.dex.proto_ids().get(proto)?;
        if self.type_tag(p.return_type)? != b'V' {
            return Err(malformed(at, "constructor does not return void"));
        }
        if ctor == CtorName::Clinit {
            let params = match p.parameters_off {
                Some(off) => read_u32(self.dex.bytes(), off.as_usize())?,
                None => 0,
            };
            if params != 0 {
                return Err(malformed(at, "<clinit> takes parameters"));
            }
        }
        Ok(())
    }

    /// The class data of `def` against the class: every member belongs to
    /// it, has access flags legal for its list and the class, and every
    /// method's code is a code item.
    fn verify_class_data(&mut self, data: &ClassData<'_>, def: &ClassDefItem) -> Result<()> {
        let at = data.offset();
        let strict = self.strict();
        for list in [data.static_fields(), data.instance_fields()] {
            for field in list {
                let field = field?;
                let id = self.dex.field(field.field_idx)?;
                if id.class != def.class {
                    return Err(malformed(at, "class_data field belongs to another class"));
                }
                if let Some(what) = field_flags_violation(field.access, def.access, strict) {
                    return Err(malformed(at, what));
                }
                self.stats.encoded_fields += 1;
            }
        }
        for (list, in_direct_list) in [
            (data.direct_methods(), true),
            (data.virtual_methods(), false),
        ] {
            for method in list {
                let method = method?;
                let id = self.dex.method(method.method_idx)?;
                if id.class != def.class {
                    return Err(malformed(at, "class_data method belongs to another class"));
                }
                let ctor = match self.name_class(id.name)? {
                    NameClass::Init => CtorName::Init,
                    NameClass::Clinit => CtorName::Clinit,
                    NameClass::OtherAngle => {
                        return Err(malformed(
                            at,
                            "method name in angle brackets is neither <init> nor <clinit>",
                        ));
                    }
                    _ => CtorName::None,
                };
                if let Some(what) = method_flags_violation(
                    method.access,
                    def.access,
                    ctor,
                    method.code_off.is_some(),
                    in_direct_list,
                    strict,
                ) {
                    return Err(malformed(at, what));
                }
                if ctor != CtorName::None {
                    self.verify_ctor_signature(id.proto, ctor, at)?;
                }
                if let Some(off) = method.code_off {
                    self.after_header(off, "code item lies before its header")?;
                    self.index.expect(off, MapItemType::CodeItem)?;
                    // The section walk checked the item; this method only
                    // adds its size to the counts.
                    let insns_size = read_u32(self.dex.bytes(), off.as_usize() + 12)?;
                    self.stats.code_items += 1;
                    self.stats.insn_units += u64::from(insns_size);
                }
                self.stats.encoded_methods += 1;
            }
        }
        Ok(())
    }

    /// The initial values of a class's static fields against the fields, as
    /// ART's `CheckStaticFieldTypes` checks them: value `i` initializes
    /// static field `i`, so its kind must match the field's type exactly
    /// for a primitive and be `null`, a string or a type for a reference;
    /// any other kind is wrong for every field, and there may not be more
    /// values than static fields.
    fn verify_static_values(&mut self, data: &ClassData<'_>, at: Offset) -> Result<()> {
        let array = EncodedArray::parse(self.dex.bytes(), at)?;
        let mut values = array.iter();
        let mut checked = 0u32;
        for field in data.static_fields() {
            if checked == array.len() {
                break;
            }
            let field = field?;
            let Some(value) = values.next() else {
                break;
            };
            let value = value?;
            let tag = self.type_tag(self.dex.field(field.field_idx)?.type_)?;
            let expected = match value {
                EncodedValue::Boolean(_) => b'Z',
                EncodedValue::Byte(_) => b'B',
                EncodedValue::Short(_) => b'S',
                EncodedValue::Char(_) => b'C',
                EncodedValue::Int(_) => b'I',
                EncodedValue::Long(_) => b'J',
                EncodedValue::Float(_) => b'F',
                EncodedValue::Double(_) => b'D',
                EncodedValue::Null | EncodedValue::String(_) | EncodedValue::Type(_) => b'L',
                _ => {
                    return Err(malformed(
                        at,
                        "static value of a kind no static field can hold",
                    ));
                }
            };
            if shorty_of(tag) != expected {
                return Err(malformed(
                    at,
                    "static value does not match its field's type",
                ));
            }
            checked += 1;
        }
        if checked < array.len() {
            return Err(malformed(at, "more static values than static fields"));
        }
        Ok(())
    }

    fn verify_method_handles(&mut self) -> Result<()> {
        let table = self.dex.method_handles();
        for (idx, mh) in table.entries() {
            let at = record_at(&table, idx);
            match mh.kind {
                MethodHandleKind::Unknown(_) => {
                    return Err(malformed(at, "unknown method handle type"));
                }
                k if k.is_field() => {
                    self.dex.field(FieldIdx::from_u16(mh.field_or_method))?;
                }
                _ => {
                    self.dex.method(MethodIdx::from_u16(mh.field_or_method))?;
                }
            }
            self.stats.method_handles += 1;
        }
        Ok(())
    }

    /// The call sites: every site is an encoded array item whose first
    /// values are a method handle, a name and a method type; the section
    /// walk checked every value. Ids out of offset order are counted, not
    /// rejected (see [`VerifyStats::call_site_ids_out_of_order`]).
    fn verify_call_sites(&mut self) -> Result<()> {
        let table = self.dex.call_site_ids();
        let mut prev: Option<Offset> = None;
        for (_, id) in table.entries() {
            if prev.is_some_and(|p| p > id.call_site_off) {
                self.stats.call_site_ids_out_of_order += 1;
            }
            prev = Some(id.call_site_off);
            self.after_header(id.call_site_off, "call site lies before its header")?;
            self.index
                .expect(id.call_site_off, MapItemType::EncodedArrayItem)?;
            let site = CallSite::parse(self.dex.bytes(), id.call_site_off)?;
            self.dex.method_handles().get(site.method_handle)?;
            self.dex.string_ids().get(site.method_name)?;
            self.dex.proto_ids().get(site.proto)?;
            self.stats.call_site_ids += 1;
            self.stats.call_sites += 1;
        }
        Ok(())
    }

    /// The references inside data items, once per item: annotation sets
    /// name annotation items in type order, set lists name sets,
    /// directories name sets and set lists and members of one class, and a
    /// code item's `debug_info_off` lies in the data section.
    fn verify_item_references(&mut self) -> Result<()> {
        let mut i = 0;
        while let Some(&(at, kind)) = self.index.items.get(i) {
            let at = Offset(at);
            match kind {
                MapItemType::AnnotationSetItem => self.annotation_set_refs(at)?,
                MapItemType::AnnotationSetRefList => self.ref_list_refs(at)?,
                MapItemType::AnnotationsDirectoryItem => self.directory_refs(at)?,
                MapItemType::CodeItem => self.code_refs(at)?,
                _ => {}
            }
            i += 1;
        }
        Ok(())
    }

    fn annotation_set_refs(&self, at: Offset) -> Result<()> {
        let set = AnnotationSet::parse(self.dex.bytes(), at)?;
        let mut prev: Option<u32> = None;
        for i in 0..set.len() {
            let Some(item) = set.entry(i) else { break };
            self.after_header(item, "annotation lies before its header")?;
            self.index.expect(item, MapItemType::AnnotationItem)?;
            // The type index follows the visibility byte.
            let (type_idx, _) = uleb128(self.dex.bytes(), item.as_usize() + 1)?;
            if prev.is_some_and(|p| p >= type_idx) {
                return Err(malformed(at, "annotation set not sorted by type_idx"));
            }
            prev = Some(type_idx);
        }
        Ok(())
    }

    fn ref_list_refs(&self, at: Offset) -> Result<()> {
        let list = AnnotationSetRefList::parse(self.dex.bytes(), at)?;
        for i in 0..list.len() {
            if let Some(Some(set)) = list.entry(i) {
                self.after_header(set, "annotation set lies before its header")?;
                self.index.expect(set, MapItemType::AnnotationSetItem)?;
            }
        }
        Ok(())
    }

    fn directory_refs(&self, at: Offset) -> Result<()> {
        let dir = AnnotationsDirectory::parse(self.dex.bytes(), at)?;
        if let Some(set) = dir.class_annotations_off() {
            self.after_header(set, "annotation set lies before its header")?;
            self.index.expect(set, MapItemType::AnnotationSetItem)?;
        }
        let definer = self.directory_definer(&dir)?;
        let foreign = || malformed(at, "annotations directory names members of several classes");
        for (idx, set) in dir.raw_field_entries() {
            if Some(self.dex.field(FieldIdx(idx))?.class) != definer {
                return Err(foreign());
            }
            self.after_header(set, "annotation set lies before its header")?;
            self.index.expect(set, MapItemType::AnnotationSetItem)?;
        }
        for (idx, set) in dir.raw_method_entries() {
            if Some(self.dex.method(MethodIdx(idx))?.class) != definer {
                return Err(foreign());
            }
            self.after_header(set, "annotation set lies before its header")?;
            self.index.expect(set, MapItemType::AnnotationSetItem)?;
        }
        for (idx, list) in dir.raw_parameter_entries() {
            if Some(self.dex.method(MethodIdx(idx))?.class) != definer {
                return Err(foreign());
            }
            self.after_header(list, "parameter annotations lie before their header")?;
            self.index.expect(list, MapItemType::AnnotationSetRefList)?;
        }
        Ok(())
    }

    /// A code item's `debug_info_off`: zero, or inside the data section, as
    /// ART's verifier requires. An offset that names no listed
    /// `debug_info_item` is counted, as ART accepts it.
    fn code_refs(&mut self, at: Offset) -> Result<()> {
        let debug_info_off = read_u32(self.dex.bytes(), at.as_usize() + 8)?;
        if debug_info_off == 0 {
            return Ok(());
        }
        let debug = Offset(debug_info_off);
        if !self.data.contains(&debug.as_usize()) {
            return Err(malformed(at, "debug_info_off outside the data section"));
        }
        if self.index.kind_at(debug) != Some(MapItemType::DebugInfoItem) {
            self.stats.unlisted_debug_info_offs += 1;
        }
        Ok(())
    }

    /// Walks the hidden-API section, if the map lists one: the flag arrays
    /// of the classes with flags follow the header in class order and fill
    /// the section exactly, every class with flags has class data, and
    /// every flag has a valid value.
    fn verify_hiddenapi(&mut self) -> Result<()> {
        let dex = self.dex;
        let Some(item) = dex.map_list()?.find(MapItemType::HiddenapiClassDataItem) else {
            return Ok(());
        };
        let data = HiddenApiData::parse(dex.bytes(), item.offset, dex.class_defs().len())?;
        let at = data.offset();
        let mut next = data.header_size();
        for (idx, def) in dex.class_defs().entries() {
            let Some(rel) = data.class_offset(idx)? else {
                continue;
            };
            let Some(class_data) = dex.class_data(&def)? else {
                return Err(malformed(
                    at,
                    "hiddenapi flags for a class without class data",
                ));
            };
            if rel != next {
                return Err(malformed(
                    at,
                    "hiddenapi class data offset is not where the previous flags end",
                ));
            }
            let mut flags = data.flags_at(rel, member_count(&class_data)?)?;
            for flag in &mut flags {
                if !flag?.is_valid() {
                    return Err(malformed(at, "hiddenapi flag has the invalid value"));
                }
            }
            next = flags.offset().0 - at.0;
            self.stats.hiddenapi_classes += 1;
        }
        if next != data.size() {
            return Err(malformed(
                at,
                "hiddenapi section size does not match its flags",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::{CodeBuilder, handler_bytes};
    use crate::testfile::minimal;

    fn patch(file: &mut [u8], at: usize, v: u32) {
        file[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn patch16(file: &mut [u8], at: usize, v: u16) {
        file[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn verify_bytes(file: &[u8]) -> Result<VerifyStats> {
        Dex::open(file)?.verify()
    }

    fn rule(file: &[u8]) -> &'static str {
        match verify_bytes(file) {
            Err(Error::Malformed { what, .. }) => what,
            other => panic!("expected a Malformed error, got {other:?}"),
        }
    }

    /// Offset of the minimal file's class data.
    fn class_data_off(file: &[u8]) -> usize {
        let dex = Dex::open(file).unwrap();
        let def = dex.class_def(ClassDefIdx(0)).unwrap();
        def.class_data_off.unwrap().as_usize()
    }

    // The minimal file's class data is laid out as: four sizes (+0..+4), the
    // field's delta (+4) and access (+5), the method's delta (+6), access
    // (+7..+10, `81 80 04` for public constructor) and code_off (+10..+12).
    const FIELD_ACCESS: usize = 5;
    const METHOD_ACCESS: usize = 7;
    const CODE_OFF: usize = 10;

    use crate::testfile::{append, replace};

    /// The minimal file with its one method's code replaced by `code`.
    fn with_code(code: &CodeBuilder) -> Vec<u8> {
        let mut file = minimal();
        let cd = class_data_off(&file);
        let at = replace(&mut file, 0x2001, &code.bytes());
        assert!(
            (0x80..0x4000).contains(&at),
            "code_off must stay two ULEB bytes"
        );
        file[cd + CODE_OFF] = (at as u8 & 0x7F) | 0x80;
        file[cd + CODE_OFF + 1] = (at >> 7) as u8;
        file
    }

    /// A valid body: three units, one try over the first two, one handler
    /// catching `LA;` (type 1) at unit 2 with a catch-all at unit 1.
    fn guarded() -> CodeBuilder {
        let mut handlers = vec![1u8];
        handlers.extend(handler_bytes(&[(1, 2)], Some(1)));
        CodeBuilder {
            registers: 1,
            ins: 1,
            outs: 0,
            debug_info_off: 0,
            insns: vec![0x0000, 0x0000, 0x000E],
            tries: vec![(0, 2, 1)],
            handlers,
        }
    }

    fn set_version(file: &mut [u8], digits: [u8; 3]) {
        file[4..7].copy_from_slice(&digits);
    }

    /// A change to a test code item.
    type Edit = fn(&mut CodeBuilder);

    #[test]
    fn minimal_file_verifies_with_expected_counts() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let stats = dex.verify().unwrap();
        assert_eq!(stats.map_items, 11);
        assert_eq!(stats.strings, 6);
        assert_eq!(stats.types, 4);
        assert_eq!(stats.protos, 1);
        assert_eq!(stats.fields, 1);
        assert_eq!(stats.methods, 1);
        assert_eq!(stats.class_defs, 1);
        assert_eq!(stats.class_data_items, 1);
        assert_eq!(stats.encoded_fields, 1);
        assert_eq!(stats.encoded_methods, 1);
        assert_eq!(stats.code_items, 1);
        assert_eq!(stats.insn_units, 1);
        assert_eq!(stats.tries, 0);
        assert_eq!(stats.type_lists, 0);
        assert_eq!(stats.debug_info_items, 0);
    }

    #[test]
    fn unsorted_strings_are_rejected() {
        let mut file = minimal();
        let dex = Dex::open(&file).unwrap();
        let a = dex.string_ids().get(StringIdx(0)).unwrap().data_off.0;
        let b = dex.string_ids().get(StringIdx(1)).unwrap().data_off.0;
        let off = dex.string_ids().offset().as_usize();
        patch(&mut file, off, b);
        patch(&mut file, off + 4, a);
        let dex = Dex::open(&file).unwrap();
        assert_eq!(
            dex.verify(),
            Err(Error::Malformed {
                at: Offset(off as u32 + 4),
                what: "string_ids not sorted or not unique"
            })
        );
    }

    #[test]
    fn map_inconsistencies_are_rejected() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let map_off = dex.header().map_off.as_usize();
        // The string_ids map entry disagrees with the header.
        let mut f = file.clone();
        patch(&mut f, map_off + 4 + 12 + 4, 5);
        assert_eq!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                at: Offset((map_off + 4 + 12) as u32),
                what: "map item disagrees with the header"
            })
        );
        // An unknown type.
        let mut f = file.clone();
        f[map_off + 4 + 12] = 0x34;
        f[map_off + 4 + 13] = 0x12;
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "unknown map item type",
                ..
            })
        ));
        // Duplicate type.
        let mut f = file.clone();
        f[map_off + 4 + 12] = 0x00;
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "duplicate map item type",
                ..
            })
        ));
        // Out of order: swap offsets of the first two sections.
        let mut f = file.clone();
        patch(&mut f, map_off + 4 + 8, 0x70);
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "map item disagrees with the header",
                ..
            })
        ));
        // An item at the end of the file.
        let mut f = file.clone();
        let last_item = map_off + 4 + 12 * 10;
        patch(&mut f, last_item + 8, file.len() as u32);
        assert_eq!(rule(&f), "map item offset outside the file");
    }

    #[test]
    fn class_data_rules_are_enforced() {
        let file = minimal();
        let cd_off = class_data_off(&file);
        // Instance field marked static.
        let mut f = file.clone();
        f[cd_off + FIELD_ACCESS] = 0x9;
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "field in the wrong class_data list for its ACC_STATIC",
                ..
            })
        ));
        // Field index out of range.
        let mut f = file.clone();
        f[cd_off + 4] = 7;
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::IndexOutOfRange {
                table: TableKind::FieldIds,
                idx: 7,
                len: 1
            })
        ));
        // Constructor turned native but still has code.
        let mut f = file.clone();
        f[cd_off + METHOD_ACCESS] = 0x81; // 0x1_0001 is encoded as 81 80 04; make it 0x1_0101
        f[cd_off + METHOD_ACCESS + 1] = 0x82;
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "abstract or native method has code",
                ..
            })
        ));
    }

    #[test]
    fn member_flags_are_checked_in_class_data() {
        let file = minimal();
        let cd = class_data_off(&file);
        let mut f = file.clone();
        f[cd + FIELD_ACCESS] = 0x50; // final volatile
        assert_eq!(rule(&f), "field is both volatile and final");
        let mut f = file.clone();
        f[cd + FIELD_ACCESS] = 0x03; // public private
        assert_eq!(
            rule(&f),
            "field has more than one of public, protected and private"
        );
        let mut f = file.clone();
        f[cd + METHOD_ACCESS] = 0x83; // public private constructor
        assert_eq!(
            rule(&f),
            "method has more than one of public, protected and private"
        );
        let mut f = file.clone();
        f[cd + METHOD_ACCESS + 2] = 0x14; // 0x5_0001: an undefined bit above 16
        assert_eq!(rule(&f), "method access flags beyond the defined bits");
        // The constructor listed as a virtual method.
        let mut f = file.clone();
        f[cd + 2] = 0;
        f[cd + 3] = 1;
        assert_eq!(
            rule(&f),
            "method in the wrong class_data list for its flags"
        );
    }

    #[test]
    fn constructors_are_checked_by_name_flags_and_signature() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let cd = class_data_off(&file);
        let methods = dex.method_ids().offset().as_usize();
        let protos = dex.proto_ids().offset().as_usize();
        // ACC_CONSTRUCTOR on a method named "x" (string 5).
        let mut f = file.clone();
        patch(&mut f, methods + 4, 5);
        assert_eq!(
            rule(&f),
            "ACC_CONSTRUCTOR on a method not named <init> or <clinit>"
        );
        // A defined method named "<inix>".
        let mut f = file.clone();
        let name = f.windows(6).position(|w| w == b"<init>").unwrap();
        f[name + 4] = b'x';
        assert_eq!(
            rule(&f),
            "method name in angle brackets is neither <init> nor <clinit>"
        );
        // A static <init>: version 037 rejects the name mismatch; every
        // version rejects ACC_STATIC on an instance constructor with code.
        let mut f = file.clone();
        f[cd + METHOD_ACCESS] = 0x89; // 0x1_0009: public static constructor
        assert_eq!(
            rule(&f),
            "instance constructor has a flag other than visibility, strictfp, varargs and synthetic"
        );
        set_version(&mut f, *b"037");
        assert_eq!(rule(&f), "constructor ACC_STATIC does not match its name");
        // <init> returning int: shorty "I" (string 1), return type I (type 0).
        let mut f = file.clone();
        patch(&mut f, protos, 1);
        patch(&mut f, protos + 4, 0);
        assert_eq!(rule(&f), "constructor does not return void");
    }

    #[test]
    fn ids_reject_void_fields_and_bad_member_names() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let fields = dex.field_ids().offset().as_usize();
        let methods = dex.method_ids().offset().as_usize();
        let mut f = file.clone();
        patch16(&mut f, fields + 2, 3); // type V
        assert_eq!(rule(&f), "field type is void");
        let mut f = file.clone();
        patch(&mut f, fields + 4, 2); // name "LA;"
        assert_eq!(rule(&f), "field name is not a valid member name");
        let mut f = file.clone();
        patch(&mut f, methods + 4, 3); // name "Ljava/lang/Object;"
        assert_eq!(rule(&f), "method name is not a valid member name");
    }

    #[test]
    fn class_def_flags_and_interfaces_are_checked() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let cd = dex.class_defs().offset().as_usize();
        let mut f = file.clone();
        patch(&mut f, cd + 4, 0x1_0001);
        assert_eq!(rule(&f), "class access flags beyond 16 bits");
        // Interfaces: Object twice, then the class itself.
        let list = |types: &[u16]| {
            let mut out = (types.len() as u32).to_le_bytes().to_vec();
            for t in types {
                out.extend(t.to_le_bytes());
            }
            out
        };
        let mut f = file.clone();
        let at = append(&mut f, 0x1001, &list(&[2, 2]));
        patch(&mut f, cd + 12, at as u32);
        assert_eq!(rule(&f), "duplicate interface");
        let mut f = file.clone();
        let at = append(&mut f, 0x1001, &list(&[2]));
        patch(&mut f, cd + 12, at as u32);
        let stats = verify_bytes(&f).unwrap();
        assert_eq!(stats.type_lists, 1);
        let mut f = file.clone();
        let at = append(&mut f, 0x1001, &list(&[1]));
        patch(&mut f, cd + 12, at as u32);
        assert!(
            verify_bytes(&f).is_ok(),
            "035 does not check self-implementation"
        );
        set_version(&mut f, *b"037");
        assert_eq!(rule(&f), "class implements itself");
        let mut f = file.clone();
        let at = append(&mut f, 0x1001, &list(&[0]));
        patch(&mut f, cd + 12, at as u32);
        assert_eq!(rule(&f), "interface is not a class type");
    }

    #[test]
    fn superclass_and_descriptor_rules() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let cd = dex.class_defs().offset().as_usize();
        let mut f = file.clone();
        patch(&mut f, cd + 8, 1); // superclass == class (LA; is type 1)
        assert!(
            verify_bytes(&f).is_ok(),
            "before 037, ART does not check self-inheritance"
        );
        set_version(&mut f, *b"037");
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "class is its own superclass",
                ..
            })
        ));
        let mut f = file.clone();
        patch(&mut f, cd + 8, 0); // superclass I (type 0)
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "superclass is not a class type",
                ..
            })
        ));
        let mut f = file.clone();
        patch(&mut f, cd, 0); // class I (type 0)
        assert!(matches!(
            Dex::open(&f).unwrap().verify(),
            Err(Error::Malformed {
                what: "class_def class is not a class type",
                ..
            })
        ));
    }

    #[test]
    fn tries_and_handlers_are_checked() {
        let stats = verify_bytes(&with_code(&guarded())).unwrap();
        assert_eq!((stats.tries, stats.catch_handlers), (1, 1));
        assert_eq!(stats.insn_units, 3);

        let mut f = with_code(&guarded());
        let code = crate::testfile::code_off(&f);
        patch16(&mut f, code + 16 + 6, 0xFFFF);
        assert_eq!(rule(&f), "non-zero padding before the tries");

        let cases: [(&str, Edit); 9] = [
            ("try start outside the code", |c| c.tries = vec![(3, 1, 1)]),
            ("try end outside the code", |c| c.tries = vec![(2, 2, 1)]),
            ("try ranges out of order or overlapping", |c| {
                c.tries = vec![(0, 2, 1), (1, 1, 1)];
            }),
            ("try handler_off does not name a handler", |c| {
                c.tries = vec![(0, 1, 2)];
            }),
            ("catch-all address outside the code", |c| {
                c.handlers = vec![1];
                c.handlers.extend(handler_bytes(&[], Some(3)));
            }),
            ("catch address outside the code", |c| {
                c.handlers = vec![1];
                c.handlers.extend(handler_bytes(&[(1, 3)], None));
            }),
            ("catch handler list size not in 1..=65535", |c| {
                c.handlers = vec![0];
            }),
            ("ins_size exceeds registers_size", |c| c.ins = 2),
            ("outs_size exceeds registers_size", |c| c.outs = 6),
        ];
        for (what, change) in cases {
            let mut c = guarded();
            change(&mut c);
            assert_eq!(rule(&with_code(&c)), what);
        }
        // Up to five outs need no registers: short invokes repeat registers.
        let mut c = guarded();
        c.outs = 5;
        assert!(verify_bytes(&with_code(&c)).is_ok());
        let mut c = guarded();
        c.handlers = vec![1];
        c.handlers.extend(handler_bytes(&[(9, 0)], None));
        assert_eq!(
            verify_bytes(&with_code(&c)),
            Err(Error::IndexOutOfRange {
                table: TableKind::TypeIds,
                idx: 9,
                len: 4
            })
        );
        // A code_off that is not the start of a code item.
        let mut f = with_code(&guarded());
        let cd = class_data_off(&f);
        let code = crate::testfile::code_off(&f);
        f[cd + CODE_OFF] += 1;
        assert_eq!(
            verify_bytes(&f),
            Err(Error::ItemMismatch {
                at: Offset(code as u32 + 1),
                expected: MapItemType::CodeItem,
                found: None
            })
        );
    }

    #[test]
    fn field_flag_rules_follow_art() {
        let none = AccessFlags::NONE;
        let interface = AccessFlags::INTERFACE.with(AccessFlags::ABSTRACT);
        let ok = |f: u32, class: AccessFlags, strict| {
            field_flags_violation(AccessFlags(f), class, strict)
        };
        assert_eq!(ok(0x1, none, true), None);
        assert_eq!(ok(0x4019, none, true), None); // public static final enum
        assert_eq!(ok(0x40, none, true), None); // volatile
        assert_eq!(
            ok(0x1_0000, none, false),
            Some("field access flags beyond 16 bits")
        );
        assert_eq!(
            ok(0x8000, none, true),
            None,
            "undefined low bits are ignored"
        );
        assert_eq!(
            ok(0x6, none, true),
            Some("field has more than one of public, protected and private")
        );
        assert_eq!(
            ok(0x50, none, false),
            Some("field is both volatile and final")
        );
        assert_eq!(ok(0x19, interface, true), None);
        assert_eq!(ok(0x1019, interface, true), None);
        assert_eq!(
            ok(0x9, interface, true),
            Some("interface field is not public static final")
        );
        assert_eq!(
            ok(0x99, interface, true),
            Some("interface field has a flag other than public static final synthetic")
        );
        assert_eq!(ok(0x9, interface, false), None, "035 only warns");
        assert_eq!(
            ok(0x59, interface, true),
            Some("interface field has a flag other than public static final synthetic"),
        );
        assert_eq!(
            ok(0x59, interface, false),
            None,
            "volatile final is not checked on interfaces"
        );
    }

    #[test]
    fn method_flag_rules_follow_art() {
        use CtorName::{Clinit, Init};
        let none = AccessFlags::NONE;
        let interface = AccessFlags::INTERFACE.with(AccessFlags::ABSTRACT);
        let abstract_class = AccessFlags::ABSTRACT;
        let check = |f: u32, class, ctor, code, direct, strict| {
            method_flags_violation(AccessFlags(f), class, ctor, code, direct, strict)
        };
        let n = CtorName::None;
        // Valid shapes.
        assert_eq!(check(0x1, none, n, true, false, true), None); // public virtual
        assert_eq!(check(0x2, none, n, true, true, true), None); // private direct
        assert_eq!(check(0x9, none, n, true, true, true), None); // public static direct
        assert_eq!(check(0x1_0001, none, Init, true, true, true), None);
        assert_eq!(check(0x1_0008, none, Clinit, true, true, true), None);
        assert_eq!(check(0x101, none, n, false, false, true), None); // native
        assert_eq!(check(0x401, abstract_class, n, false, false, true), None);
        assert_eq!(
            check(0x401, none, n, false, false, true),
            None,
            "ART only warns"
        );
        assert_eq!(check(0x2_0001, none, n, true, false, true), None); // declared-synchronized
        assert_eq!(check(0x401, interface, n, false, false, true), None);
        assert_eq!(check(0x1, interface, n, true, false, true), None); // default method
        assert_eq!(check(0x2, interface, n, true, true, true), None); // private
        assert_eq!(check(0x9, interface, n, true, true, true), None); // static
        assert_eq!(check(0x1_0008, interface, Clinit, true, true, true), None);
        assert_eq!(check(0x1_1001, none, Init, true, true, true), None); // synthetic
        assert_eq!(check(0x1_0081, none, Init, true, true, true), None); // varargs
        // Rules for every version.
        assert_eq!(
            check(0x4_0001, none, n, true, false, false),
            Some("method access flags beyond the defined bits")
        );
        assert_eq!(
            check(0x5, none, n, true, false, false),
            Some("method has more than one of public, protected and private")
        );
        assert_eq!(
            check(0x1_0001, none, n, true, true, false),
            Some("ACC_CONSTRUCTOR on a method not named <init> or <clinit>")
        );
        assert_eq!(
            check(0x1, none, Init, true, false, false),
            Some("method in the wrong class_data list for its flags")
        );
        assert_eq!(
            check(0x8, none, n, true, false, false),
            Some("method in the wrong class_data list for its flags")
        );
        assert_eq!(
            check(0x1, none, n, true, true, false),
            Some("method in the wrong class_data list for its flags")
        );
        assert_eq!(
            check(0x1, none, n, false, false, false),
            Some("concrete method has no code")
        );
        assert_eq!(
            check(0x411, abstract_class, n, false, false, false),
            Some(
                "abstract method is also private, static, final, native, strictfp or synchronized"
            )
        );
        assert_eq!(
            check(0x421, abstract_class, n, false, false, false),
            Some(
                "abstract method is also private, static, final, native, strictfp or synchronized"
            )
        );
        assert_eq!(
            check(0x401, abstract_class, n, true, false, false),
            Some("abstract or native method has code")
        );
        assert_eq!(
            check(0x1_0011, none, Init, true, true, false),
            Some(
                "instance constructor has a flag other than visibility, strictfp, varargs and synthetic"
            )
        );
        assert_eq!(
            check(0x1_0021, none, Init, true, true, false),
            Some(
                "instance constructor has a flag other than visibility, strictfp, varargs and synthetic"
            )
        );
        assert_eq!(check(0x3_0001, none, Init, true, true, false), None);
        // Rules from version 037; before, ART only warns.
        assert_eq!(
            check(0x1_0000, none, Clinit, true, true, true),
            Some("constructor ACC_STATIC does not match its name")
        );
        assert_eq!(check(0x1_0000, none, Clinit, true, true, false), None);
        assert_eq!(
            check(0x1_0101, none, Init, false, true, true),
            Some("constructor has no code")
        );
        assert_eq!(check(0x1_0101, none, Init, false, true, false), None);
        assert_eq!(
            check(0x0, interface, n, true, false, true),
            Some("interface method is neither public, private nor static")
        );
        assert_eq!(check(0x0, interface, n, true, false, false), None);
        assert_eq!(
            check(0x101, interface, n, false, false, true),
            Some("interface method without code is not public abstract")
        );
        assert_eq!(check(0x101, interface, n, false, false, false), None);
    }

    #[test]
    fn version_037_class_order_is_enforced_on_real_files() {
        let mut checked = 0;
        for f in dexrs_testkit::external_fixtures() {
            let bytes = f.bytes();
            let Ok(dex) = Dex::open(&bytes) else {
                continue;
            };
            let defs: Vec<ClassDefItem> = dex.class_defs().iter().collect();
            // A class and its superclass, both defined here, superclass first.
            let pair = defs.iter().enumerate().find_map(|(j, sub)| {
                defs[..j]
                    .iter()
                    .position(|sup| sup.class == sub.superclass)
                    .map(|i| (i, j))
            });
            let Some((i, j)) = pair else {
                continue;
            };
            let table = dex.class_defs().offset().as_usize();
            let mut swapped = bytes.clone();
            let (a, b) = (table + 32 * i, table + 32 * j);
            let (first, second) = (bytes[a..a + 32].to_vec(), bytes[b..b + 32].to_vec());
            swapped[a..a + 32].copy_from_slice(&second);
            swapped[b..b + 32].copy_from_slice(&first);
            let result = Dex::open(&swapped).unwrap().verify();
            if dex.version() >= Version::V037 {
                assert_eq!(
                    result,
                    Err(Error::Malformed {
                        at: Offset(a as u32),
                        what: "superclass defined after the class"
                    }),
                    "{}",
                    f.name
                );
            } else {
                assert!(result.is_ok(), "{}: {result:?}", f.name);
            }
            checked += 1;
        }
        assert!(checked >= 2, "only {checked} fixtures had a class pair");
    }

    #[test]
    fn repeated_class_data_members_are_accepted_like_art() {
        // A second entry for field 0 with a zero delta, and the same for
        // method 0, in a hand-assembled class data item appended to the file.
        let original = minimal();
        let (class_def, code) = {
            let dex = Dex::open(&original).unwrap();
            let def = dex.class_def(ClassDefIdx(0)).unwrap();
            let data = dex.class_data(&def).unwrap().unwrap();
            let method = data.direct_methods().next().unwrap().unwrap();
            (
                dex.class_defs().offset().as_usize(),
                method.code_off.unwrap().0,
            )
        };
        let with_class_data = |item: Vec<u8>| {
            let mut file = original.clone();
            let at = replace(&mut file, 0x2000, &item);
            patch(&mut file, class_def + 24, at as u32);
            file
        };
        let file = with_class_data(crate::class_data::class_data_bytes(
            &[],
            &[(0, 0x1), (0, 0x1)],
            &[(0, 0x1_0001, code), (0, 0x1_0001, code)],
            &[],
        ));
        let stats = verify_bytes(&file).unwrap();
        assert_eq!((stats.encoded_fields, stats.encoded_methods), (2, 2));
        // The same method as both direct and virtual is rejected.
        let file = with_class_data(crate::class_data::class_data_bytes(
            &[],
            &[],
            &[(0, 0x1_0001, code)],
            &[(0, 0x1, code)],
        ));
        assert_eq!(
            rule(&file),
            "virtual method has the index of a direct method"
        );
    }

    /// The minimal file with its class data replaced by `statics` and
    /// `instance` entries of field 0 and, when `ctor`, the constructor with
    /// its code as the one direct method.
    fn with_class_data(statics: &[(u32, u32)], instance: &[(u32, u32)], ctor: bool) -> Vec<u8> {
        let mut file = minimal();
        let code = crate::testfile::code_off(&file) as u32;
        let def = Dex::open(&file).unwrap().class_defs().offset().as_usize();
        let methods: &[(u32, u32, u32)] = if ctor { &[(0, 0x1_0001, code)] } else { &[] };
        let item = crate::class_data::class_data_bytes(statics, instance, methods, &[]);
        let at = replace(&mut file, 0x2000, &item);
        patch(&mut file, def + 24, at as u32);
        file
    }

    /// `file` with an encoded array of `values` as its class's static values.
    fn with_static_values(mut file: Vec<u8>, values: &[Vec<u8>]) -> Vec<u8> {
        let def = Dex::open(&file).unwrap().class_defs().offset().as_usize();
        let at = append(&mut file, 0x2005, &crate::encoded::build::array(values));
        patch(&mut file, def + 28, at as u32);
        file
    }

    /// A value: `depth` arrays inside each other around a null, the
    /// innermost array `depth` deep when the value is an element.
    fn nested(depth: usize) -> Vec<u8> {
        let mut v = [crate::encoded::VALUE_ARRAY, 1].repeat(depth);
        v.push(crate::encoded::VALUE_NULL);
        v
    }

    /// Where the map entry of `kind` is.
    fn map_entry(file: &[u8], kind: MapItemType) -> usize {
        let dex = Dex::open(file).unwrap();
        let map = dex.map_list().unwrap();
        let i = map.iter().position(|item| item.kind == kind).unwrap();
        map.item_offset(i as u32).unwrap().as_usize()
    }

    #[test]
    fn offsets_must_name_listed_items_of_their_type() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let def = dex.class_defs().offset().as_usize();
        let proto = dex.proto_ids().offset().as_usize();
        // 0x2C is the zero link_size word of the header: to a reader an empty
        // list or array, but no item of the map.
        for (at, expected) in [
            (def + 28, MapItemType::EncodedArrayItem),
            (def + 12, MapItemType::TypeList),
            (def + 20, MapItemType::AnnotationsDirectoryItem),
            (proto + 8, MapItemType::TypeList),
        ] {
            let mut f = file.clone();
            patch(&mut f, at, 0x2C);
            assert_eq!(
                verify_bytes(&f),
                Err(Error::ItemMismatch {
                    at: Offset(0x2C),
                    expected,
                    found: None
                }),
                "{expected}"
            );
        }
        // A listed item of another type.
        let class_data = class_data_off(&file) as u32;
        let mut f = file.clone();
        patch(&mut f, def + 12, class_data);
        assert_eq!(
            verify_bytes(&f),
            Err(Error::ItemMismatch {
                at: Offset(class_data),
                expected: MapItemType::TypeList,
                found: Some(MapItemType::ClassDataItem)
            })
        );
        // A string id pointing into the middle of its data item.
        let x = dex.string_ids().get(StringIdx(5)).unwrap().data_off.0;
        let mut f = file.clone();
        patch(&mut f, dex.string_ids().offset().as_usize() + 20, x + 1);
        assert_eq!(
            verify_bytes(&f),
            Err(Error::ItemMismatch {
                at: Offset(x + 1),
                expected: MapItemType::StringDataItem,
                found: None
            })
        );
        // A method's code_off naming the class data.
        let mut f = file.clone();
        let cd = class_data_off(&f);
        f[cd + CODE_OFF] = (class_data as u8 & 0x7F) | 0x80;
        f[cd + CODE_OFF + 1] = (class_data >> 7) as u8;
        assert_eq!(
            verify_bytes(&f),
            Err(Error::ItemMismatch {
                at: Offset(class_data),
                expected: MapItemType::CodeItem,
                found: Some(MapItemType::ClassDataItem)
            })
        );
    }

    #[test]
    fn sections_are_contiguous_zero_padded_and_inside_the_data() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        // The code item ends after its one instruction; two zero bytes
        // align the class data that follows.
        let code = crate::testfile::code_off(&file);
        let pad = code + 16 + 2;
        assert_eq!(file[pad..pad + 2], [0, 0]);
        assert_eq!(class_data_off(&file), pad + 2);
        let mut f = file.clone();
        f[pad + 1] = 0xAB;
        assert_eq!(
            verify_bytes(&f),
            Err(Error::Malformed {
                at: Offset(pad as u32 + 1),
                what: "non-zero padding between items"
            })
        );
        // A section count below the items present leaves the last string
        // data item unlisted, so its bytes are non-zero padding.
        let mut f = file.clone();
        patch(&mut f, map_entry(&file, MapItemType::StringDataItem) + 4, 5);
        let last = dex.string_ids().get(StringIdx(5)).unwrap().data_off.0;
        assert_eq!(
            verify_bytes(&f),
            Err(Error::Malformed {
                at: Offset(last),
                what: "non-zero padding between items"
            })
        );
        // A count above them walks into the next section.
        let mut f = file.clone();
        patch(&mut f, map_entry(&file, MapItemType::CodeItem) + 4, 2);
        assert!(verify_bytes(&f).is_err());
        // Sections that overlap: the class data listed inside the code item.
        let mut f = file.clone();
        patch(
            &mut f,
            map_entry(&file, MapItemType::ClassDataItem) + 8,
            code as u32 + 4,
        );
        assert_eq!(rule(&f), "map sections overlap or are out of order");
        // A data section past data_off + data_size.
        let mut f = file.clone();
        let data_off = dex.header().data_off.0;
        patch(&mut f, 0x68, pad as u32 + 2 - data_off);
        assert_eq!(rule(&f), "data section extends past data_off + data_size");
        // More data items than the data section has bytes.
        let mut f = file.clone();
        patch(
            &mut f,
            map_entry(&file, MapItemType::StringDataItem) + 4,
            u32::MAX,
        );
        assert_eq!(rule(&f), "more data items than data section bytes");
    }

    #[test]
    fn debug_info_off_must_lie_in_the_data_section_like_art() {
        let file = minimal();
        let code = crate::testfile::code_off(&file);
        let data_off = Dex::open(&file).unwrap().header().data_off.0;
        // ART range-checks the offset only: a byte inside the data section
        // passes even when it starts no debug_info_item, and is counted.
        let mut f = file.clone();
        patch(&mut f, code + 8, data_off);
        let stats = verify_bytes(&f).unwrap();
        assert_eq!(stats.unlisted_debug_info_offs, 1);
        for outside in [data_off - 1, f.len() as u32, 0x2C] {
            let mut f = file.clone();
            patch(&mut f, code + 8, outside);
            assert_eq!(
                verify_bytes(&f),
                Err(Error::Malformed {
                    at: Offset(code as u32),
                    what: "debug_info_off outside the data section"
                }),
                "{outside:#x}"
            );
        }
    }

    #[test]
    fn static_values_must_match_the_static_fields() {
        use crate::encoded::build::{array_value, header, index, sized};
        use crate::encoded::{VALUE_FLOAT, VALUE_INT, VALUE_NULL, VALUE_STRING, VALUE_TYPE};
        // Field 0 (x, an int) as the one static field.
        let statics = with_class_data(&[(0, 0x9)], &[], true);
        let int7 = sized(VALUE_INT, &[7]);
        let null = vec![header(VALUE_NULL, 0)];
        assert!(verify_bytes(&statics).is_ok());
        assert!(
            verify_bytes(&with_static_values(
                statics.clone(),
                std::slice::from_ref(&int7)
            ))
            .is_ok()
        );
        assert!(verify_bytes(&with_static_values(statics.clone(), &[])).is_ok());
        for (values, what) in [
            (
                vec![sized(VALUE_FLOAT, &[0x40])],
                "static value does not match its field's type",
            ),
            (
                vec![null.clone()],
                "static value does not match its field's type",
            ),
            (
                vec![index(VALUE_STRING, 0)],
                "static value does not match its field's type",
            ),
            (
                vec![int7.clone(), int7.clone()],
                "more static values than static fields",
            ),
            (
                vec![array_value(&[])],
                "static value of a kind no static field can hold",
            ),
        ] {
            assert_eq!(rule(&with_static_values(statics.clone(), &values)), what);
        }
        // A reference field (x retyped to LA;) takes null, a string or a type.
        let mut reference = statics.clone();
        let fields = Dex::open(&reference)
            .unwrap()
            .field_ids()
            .offset()
            .as_usize();
        patch16(&mut reference, fields + 2, 1);
        for value in [null.clone(), index(VALUE_STRING, 5), index(VALUE_TYPE, 1)] {
            assert!(
                verify_bytes(&with_static_values(
                    reference.clone(),
                    std::slice::from_ref(&value)
                ))
                .is_ok(),
                "{value:02x?}"
            );
        }
        assert_eq!(
            rule(&with_static_values(reference, std::slice::from_ref(&int7))),
            "static value does not match its field's type"
        );
        // Like ART, the values are not paired with fields when the class
        // data declares no member at all.
        let empty = with_class_data(&[], &[], false);
        assert!(verify_bytes(&with_static_values(empty, &[int7.clone(), int7])).is_ok());
    }

    #[test]
    fn a_field_cannot_be_both_static_and_instance() {
        assert_eq!(
            rule(&with_class_data(&[(0, 0x9)], &[(0, 0x1)], true)),
            "instance field has the index of a static field"
        );
        let stats = verify_bytes(&with_class_data(&[], &[(0, 0x1), (0, 0x1)], true)).unwrap();
        assert_eq!(
            stats.encoded_fields, 2,
            "a repeated instance field is accepted like ART"
        );
    }

    #[test]
    fn verify_applies_art_name_characters() {
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        // "x" -> "~": still the last string, but not a SimpleNameChar.
        let x = dex
            .string_ids()
            .get(StringIdx(5))
            .unwrap()
            .data_off
            .as_usize();
        let mut f = file.clone();
        f[x + 1] = b'~';
        assert!(crate::is_valid_member_name(b"~"), "the readers accept it");
        assert_eq!(rule(&f), "field name is not a valid member name");
        // "LA;" -> "L!;": still between "I" and "Ljava/lang/Object;".
        let la = dex
            .string_ids()
            .get(StringIdx(2))
            .unwrap()
            .data_off
            .as_usize();
        let mut f = file.clone();
        f[la + 2] = b'!';
        assert_eq!(
            verify_bytes(&f),
            Err(Error::BadTypeDescriptor {
                at: Offset(la as u32 + 1)
            })
        );
        // A space is a SimpleNameChar in every version, as ART has it.
        f[la + 2] = b' ';
        assert!(verify_bytes(&f).is_ok());
    }

    #[test]
    fn shared_items_are_walked_once() {
        // Point every code item of a fixture with hundreds of methods at
        // one debug_info_item: the walk still decodes each listed debug
        // item once, so the work does not grow with the references.
        let f = dexrs_testkit::external_fixtures()
            .into_iter()
            .find(|f| f.name == "release")
            .expect("release fixture");
        let bytes = f.bytes();
        let dex = Dex::open(&bytes).unwrap();
        let before = dex.verify().unwrap();
        let debug = dex
            .map_list()
            .unwrap()
            .find(MapItemType::DebugInfoItem)
            .unwrap()
            .offset;
        let mut shared = bytes.clone();
        let mut references = 0;
        for (_, def) in dex.class_defs().entries() {
            let Some(data) = dex.class_data(&def).unwrap() else {
                continue;
            };
            for method in data.methods() {
                if let Some(code) = method.unwrap().code_off {
                    patch(&mut shared, code.as_usize() + 8, debug.0);
                    references += 1;
                }
            }
        }
        assert!(references > 700, "{references}");
        let after = Dex::open(&shared).unwrap().verify().unwrap();
        assert_eq!(after.debug_info_items, before.debug_info_items);
        assert_eq!(after.debug_events, before.debug_events);
        assert_eq!(after.unlisted_debug_info_offs, 0);
        assert_eq!(after.code_items, before.code_items);
    }

    #[test]
    fn deep_values_need_no_stack_and_are_accepted_like_art() {
        // Static values of a class without members (which ART does not
        // pair with fields), holding one value nested `depth` deep. verify
        // walks it with a heap stack, so a quarter megabyte of thread stack
        // is plenty at any depth; the recursive walk this replaced needed
        // 1.5 MiB in a debug build for MAX_NESTING levels.
        let empty = with_class_data(&[], &[], false);
        let run = |depth: usize| {
            let file = with_static_values(empty.clone(), &[nested(depth)]);
            std::thread::Builder::new()
                .stack_size(256 << 10)
                .spawn(move || {
                    let dex = Dex::open(&file).unwrap();
                    let stats = dex.verify();
                    let def = dex.class_def(ClassDefIdx(0)).unwrap();
                    let values = dex.static_values(&def).unwrap().unwrap();
                    let read = values.iter().next().unwrap().map(|_| ());
                    (stats, read)
                })
                .unwrap()
                .join()
                .unwrap()
        };
        let deepest_readable = MAX_NESTING as usize - 1;
        let (stats, read) = run(deepest_readable);
        assert_eq!(stats.unwrap().deeply_nested_items, 0);
        assert_eq!(read, Ok(()));
        // One level more: ART accepts it, so verify does and counts it; the
        // readers refuse the value.
        for depth in [MAX_NESTING as usize, 10_000] {
            let (stats, read) = run(depth);
            assert_eq!(stats.unwrap().deeply_nested_items, 1, "{depth}");
            assert!(
                matches!(
                    read,
                    Err(Error::Malformed {
                        what: "encoded_value nested too deeply",
                        ..
                    })
                ),
                "{depth}"
            );
        }
        // Past the depth verify follows, the file is rejected.
        let (stats, _) = run(VERIFY_NESTING as usize);
        assert!(matches!(
            stats,
            Err(Error::Malformed {
                what: "encoded_value nested too deeply",
                ..
            })
        ));
    }

    #[test]
    fn annotations_directories_belong_to_their_class() {
        let f = dexrs_testkit::dex_fixtures()
            .into_iter()
            .find(|f| f.name == "java-annotations")
            .expect("java-annotations fixture");
        let bytes = f.bytes();
        let dex = Dex::open(&bytes).unwrap();
        assert!(dex.verify().is_ok());
        // Directories that name methods: (class_def record, directory, last method entry).
        let mut with_methods = Vec::new();
        for (idx, def) in dex.class_defs().entries() {
            let Some(dir) = dex.annotations_directory(&def).unwrap() else {
                continue;
            };
            if dir.methods_size() > 0 && dir.fields_size() == 0 {
                let last = dir.offset().as_usize() + 16 + 8 * (dir.methods_size() as usize - 1);
                with_methods.push((record_at(&dex.class_defs(), idx), dir, last));
            }
        }
        assert!(with_methods.len() >= 2, "{}", with_methods.len());
        // The last method entry renamed to a later method of another class:
        // still sorted, but the directory now names two classes.
        let (_, dir, last) = with_methods[0];
        let current = MethodIdx(read_u32(&bytes, last).unwrap());
        let owner = dex.method(current).unwrap().class;
        let foreign = (current.raw() + 1..dex.method_ids().len())
            .find(|&m| dex.method(MethodIdx(m)).unwrap().class != owner)
            .expect("a later method of another class");
        let mut f = bytes.clone();
        patch(&mut f, last, foreign);
        assert_eq!(
            verify_bytes(&f),
            Err(Error::Malformed {
                at: dir.offset(),
                what: "annotations directory names members of several classes"
            })
        );
        // Two classes swapping their directories: each names the other.
        let (a, dir_a, _) = with_methods[0];
        let (b, dir_b, _) = with_methods[1];
        let mut f = bytes.clone();
        patch(&mut f, a.as_usize() + 20, dir_b.offset().0);
        patch(&mut f, b.as_usize() + 20, dir_a.offset().0);
        assert!(matches!(
            verify_bytes(&f),
            Err(Error::Malformed {
                what: "annotations directory names members of another class",
                ..
            })
        ));
    }

    #[test]
    fn container_tables_must_follow_their_header() {
        // A two-file container whose second header's string_ids point into
        // the first file.
        let f = dexrs_testkit::external_fixtures()
            .into_iter()
            .find(|f| f.name == "container041")
            .expect("container041 fixture");
        let mut bytes = f.bytes();
        let sections = crate::container_sections(&bytes).unwrap();
        let second = sections[1].start;
        let first_types = Dex::open(&bytes).unwrap().type_ids().offset().0;
        // Point the second file's type_ids at the first file's.
        patch(&mut bytes, second + 0x44, first_types);
        let dex = Dex::open_at(&bytes, second).unwrap();
        assert_eq!(
            dex.verify(),
            Err(Error::Malformed {
                at: Offset(first_types),
                what: "table lies before its header"
            })
        );
    }
}
