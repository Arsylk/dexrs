//! The program: its DEX entries, their translation tables and the class
//! definitions they hold.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dexrs_format::{
    AccessFlags, CallSiteIdx, ClassDefIdx, ClassDefItem, Dex, EncodedMethod, FieldIdx, MethodIdx,
    Offset, ProtoIdx, StringIdx, TableKind, TypeIdx,
};
use dexrs_insn::{CodeUnit, Opcode, RefKind};

use crate::classset::ClassSet;
use crate::error::{Error, Result};
use crate::framework::FwTable;
use crate::hierarchy::Hierarchy;
use crate::ids::{ClassId, DexId, FieldId, MethodId, ProtoId, StringId, TypeId};
use crate::symbols::{Symbols, bad_id};
use crate::xrefs::XrefIndex;

/// The descriptor of `java.lang.Object`, the root of every class hierarchy.
pub(crate) const OBJECT: &str = "Ljava/lang/Object;";
/// The descriptor of `java.lang.Throwable`, the type a catch-all handler
/// catches.
pub(crate) const THROWABLE: &str = "Ljava/lang/Throwable;";

/// What a DEX entry is to the program.
///
/// The role decides how [`Program::resolve_method`] and
/// [`Program::resolve_field`] classify a member found in the entry's
/// classes; nothing else depends on it. In particular it does not change
/// which definition of a class wins: the first entry in load order does, as
/// in ART, so a caller that wants the boot class path to win over the
/// application adds the framework's entries first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// The application or library under analysis.
    Primary,
    /// A library the primary code depends on, such as the classes of an AAR.
    Library,
    /// The platform, such as `framework.jar` converted to DEX.
    Framework,
}

/// What the program records about one of its DEX entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DexInfo {
    /// The label the entry was added under. For an entry of an archive it
    /// is the `Display` of `dexrs_container::DexEntry`, such as
    /// `classes2.dex` or `container041.dex#1`.
    pub name: Box<str>,
    /// The entry's role.
    pub role: Role,
    /// Whether ART would load the entry (`DexEntry::is_art_loadable`).
    /// [`Program::add_dex`] records `true`.
    pub art_loadable: bool,
    /// Number of `class_def_item`s in the entry, winning or not.
    pub class_defs: u32,
}

/// The program-wide ids of one DEX entry's table entries, indexed by the
/// entry's own table indices.
///
/// Built once when the entry is added. Translating a per-file index into an
/// id is one bounds-checked array access, with no hashing; an index past the
/// end of its table, the `NO_INDEX` sentinel included, gives `None`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct DexMap {
    strings: Box<[StringId]>,
    types: Box<[TypeId]>,
    protos: Box<[ProtoId]>,
    fields: Box<[FieldId]>,
    methods: Box<[MethodId]>,
}

impl fmt::Debug for DexMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DexMap")
            .field("strings", &self.strings.len())
            .field("types", &self.types.len())
            .field("protos", &self.protos.len())
            .field("fields", &self.fields.len())
            .field("methods", &self.methods.len())
            .finish()
    }
}

impl DexMap {
    /// The id of string `idx` of the entry.
    #[must_use]
    pub fn string(&self, idx: StringIdx) -> Option<StringId> {
        self.strings.get(idx.0 as usize).copied()
    }

    /// The id of type `idx` of the entry.
    #[must_use]
    pub fn ty(&self, idx: TypeIdx) -> Option<TypeId> {
        self.types.get(idx.0 as usize).copied()
    }

    /// The id of prototype `idx` of the entry.
    #[must_use]
    pub fn proto(&self, idx: ProtoIdx) -> Option<ProtoId> {
        self.protos.get(idx.0 as usize).copied()
    }

    /// The id of field reference `idx` of the entry.
    #[must_use]
    pub fn field(&self, idx: FieldIdx) -> Option<FieldId> {
        self.fields.get(idx.0 as usize).copied()
    }

    /// The id of method reference `idx` of the entry.
    #[must_use]
    pub fn method(&self, idx: MethodIdx) -> Option<MethodId> {
        self.methods.get(idx.0 as usize).copied()
    }

    /// The ids of the entry's `string_ids`, in table order.
    #[must_use]
    pub fn strings(&self) -> &[StringId] {
        &self.strings
    }

    /// The ids of the entry's `type_ids`, in table order.
    #[must_use]
    pub fn types(&self) -> &[TypeId] {
        &self.types
    }

    /// The ids of the entry's `proto_ids`, in table order.
    #[must_use]
    pub fn protos(&self) -> &[ProtoId] {
        &self.protos
    }

    /// The ids of the entry's `field_ids`, in table order.
    #[must_use]
    pub fn fields(&self) -> &[FieldId] {
        &self.fields
    }

    /// The ids of the entry's `method_ids`, in table order.
    #[must_use]
    pub fn methods(&self) -> &[MethodId] {
        &self.methods
    }

    /// Heap bytes held by the tables.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        4 * (self.strings.len()
            + self.types.len()
            + self.protos.len()
            + self.fields.len()
            + self.methods.len())
    }
}

/// A field a class defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FieldDef {
    /// The field.
    pub id: FieldId,
    /// Its access flags.
    pub access: AccessFlags,
    /// Whether it is listed among the static fields.
    pub is_static: bool,
    /// Its position in the class data's field lists, static fields first.
    /// Static field `i` is initialized by entry `i` of the class's static
    /// values, and the class's hidden-API flags follow this order.
    pub index_in_class_data: u32,
}

/// A method a class defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MethodDef {
    /// The method.
    pub id: MethodId,
    /// The method's index in the `method_ids` of the entry that holds the
    /// class definition ([`ClassDef::dex`]).
    pub idx: MethodIdx,
    /// Its access flags.
    pub access: AccessFlags,
    /// Whether it is listed among the direct methods: static and private
    /// methods and constructors.
    pub is_direct: bool,
    /// Its position in the class data's method lists, direct methods first.
    /// It is also its position in [`ClassDef::methods`], which holds every
    /// listing, a repeated one included.
    pub index_in_class_data: u32,
    /// The offset of its `code_item`, `None` for abstract and native methods.
    /// The model stores no code; read it with `program.dex(def.dex).code(off)`.
    pub code: Option<Offset>,
}

impl MethodDef {
    /// The `encoded_method` of the class data that this definition was read
    /// from, as `dexrs-format` gives it, for the format layer's per-method
    /// readers such as `Dex::local_variables`.
    #[must_use]
    pub const fn encoded(&self) -> EncodedMethod {
        EncodedMethod {
            method_idx: self.idx,
            access: self.access,
            code_off: self.code,
        }
    }
}

/// One class definition of one DEX entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassDef {
    /// The class. A definition that lost to an earlier one of the same type
    /// (see [`Program::shadowed`]) carries the winner's id, one that lost to
    /// the framework class it stands in for (see [`Program::finish`]) an id
    /// no class has.
    pub id: ClassId,
    /// The class's type.
    pub ty: TypeId,
    /// The entry that holds this definition.
    pub dex: DexId,
    /// Its index in that entry's `class_defs`.
    pub def_idx: ClassDefIdx,
    /// The class's access flags.
    pub access: AccessFlags,
    /// The superclass, `None` for a root class such as `java.lang.Object`.
    pub superclass: Option<TypeId>,
    /// The interfaces the class lists, in file order. Classes of one entry
    /// that share an `interfaces_off` share one list.
    pub interfaces: Arc<[TypeId]>,
    /// The `source_file` string, if any.
    pub source_file: Option<StringId>,
    /// The fields in `class_data_item` order: static, then instance fields.
    pub fields: Box<[FieldDef]>,
    /// The methods in `class_data_item` order: direct, then virtual methods.
    pub methods: Box<[MethodDef]>,
    /// The other entries that define the same class, in load order. The
    /// first entry in load order wins, as in ART, and this is the winner's
    /// list; a shadowed definition's list is empty.
    pub duplicates: Box<[DexId]>,
}

impl ClassDef {
    /// Whether the class is an interface.
    #[must_use]
    pub fn is_interface(&self) -> bool {
        self.access.is_interface()
    }

    /// Whether the class is abstract (interfaces are).
    #[must_use]
    pub fn is_abstract(&self) -> bool {
        self.access.is_abstract()
    }

    /// The position of `id` in [`methods`](Self::methods), the first when
    /// it is listed twice.
    #[must_use]
    pub fn method_index(&self, id: MethodId) -> Option<usize> {
        self.methods.iter().position(|m| m.id == id)
    }

    /// The position of `id` in [`fields`](Self::fields), the first when it
    /// is listed twice.
    #[must_use]
    pub fn field_index(&self, id: FieldId) -> Option<usize> {
        self.fields.iter().position(|f| f.id == id)
    }
}

/// Why a code item contributed nothing, or less than its whole length, to
/// the reverse-reference index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeError {
    /// The `code_item` could not be read.
    Format(dexrs_format::Error),
    /// An instruction could not be decoded; those before it are indexed.
    Insn(dexrs_insn::Error),
}

impl fmt::Display for CodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CodeError::Format(e) => write!(f, "{e}"),
            CodeError::Insn(e) => write!(f, "{e}"),
        }
    }
}

/// Something the model met and could not take at face value. Building a
/// program never fails on these; they are recorded and the model answers
/// around them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Anomaly {
    /// A class that an earlier definition (in load order) already defines.
    /// The earlier one wins, as in ART; this one is listed in the winner's
    /// [`ClassDef::duplicates`] and kept in [`Program::shadowed`].
    DuplicateClass {
        /// The class.
        class: ClassId,
        /// The entry of the shadowed definition.
        dex: DexId,
        /// Its index in that entry's `class_defs`.
        def_idx: ClassDefIdx,
    },
    /// A field listed twice in a row in one list of a `class_data_item`
    /// (through a zero index delta). ART loads the field once and ignores
    /// the repeated listing (`ClassLinker::LoadClassMembers` logs "Duplicate
    /// fields in class"). The model keeps every listing in
    /// [`ClassDef::fields`], so that positions keep matching the static
    /// values and the hidden-API flags; a consumer that wants ART's set of
    /// fields skips a [`FieldDef`] whose id repeats the one before it.
    RepeatedField {
        /// The entry.
        dex: DexId,
        /// The class definition.
        def_idx: ClassDefIdx,
        /// The field.
        field: FieldId,
        /// How many listings in a row repeat the first one: one anomaly
        /// stands for the whole run.
        repeats: u32,
    },
    /// A method listed twice in a row in one list of a `class_data_item`.
    /// ART loads both listings and so does the model: [`ClassDef::methods`]
    /// holds every listing. The reverse-reference index records the sites
    /// of a method's code once, however often the method is listed with it.
    RepeatedMethod {
        /// The entry.
        dex: DexId,
        /// The class definition.
        def_idx: ClassDefIdx,
        /// The method.
        method: MethodId,
        /// How many listings in a row repeat the first one: one anomaly
        /// stands for the whole run.
        repeats: u32,
    },
    /// The supertypes of a class lead back to it: a class naming itself as
    /// superclass or interface, or a longer cycle, which ART's verifier
    /// accepts across classes. Hierarchy walks stop where the cycle closes
    /// and treat the rest of the hierarchy as external.
    CyclicHierarchy {
        /// A class whose supertype edge closes the cycle.
        class: ClassId,
        /// The supertype that edge names.
        supertype: TypeId,
    },
    /// The reverse interface edges of a class were left out of
    /// [`Program::implementers`]: the classes of its entry list more
    /// interfaces, each class's distinct interfaces counted, than the entry
    /// has bytes, which only an interface list shared by very many classes
    /// reaches. The class's interfaces still count for subtyping and
    /// resolution; only the reverse edges, and so the overriders and
    /// dispatch targets found through them, miss it.
    ImplementersTruncated {
        /// The class.
        class: ClassId,
        /// The number of its interfaces left out.
        interfaces: u64,
    },
    /// A code item could not be read, or one of its instructions could not
    /// be decoded, while building the reverse-reference index. The
    /// instructions before the error are indexed. A code item that starts
    /// inside the instructions of the one before it in its entry is not
    /// decoded and is reported here with a `Malformed` format error.
    BadCode {
        /// The entry.
        dex: DexId,
        /// The first method in load order whose code this is.
        method: MethodId,
        /// The offset of the `code_item`.
        code: Offset,
        /// What went wrong.
        error: CodeError,
    },
    /// An instruction names an index past the end of its table, so it is
    /// not indexed. Only the first such instruction of a code item is
    /// recorded; [`XrefStats::bad_references`](crate::XrefStats) counts all.
    BadReference {
        /// The entry.
        dex: DexId,
        /// The first method in load order whose code this is.
        method: MethodId,
        /// The instruction's position.
        at: CodeUnit,
        /// What the index refers to.
        kind: RefKind,
        /// The index.
        index: u32,
    },
    /// A class definition left out of the reverse-reference index, because
    /// its sites would have taken the program past
    /// [`MAX_SITES`](crate::MAX_SITES) or its entry past one site per byte
    /// of the entry. The definitions after it are still indexed when they
    /// fit. Only input that shares code items between very many methods
    /// gets here; one anomaly is recorded per definition left out.
    XrefsTruncated {
        /// The position in [`Program::definitions`] of the definition left
        /// out.
        definition: usize,
        /// The number of sites the definition would have added.
        sites: u64,
    },
    /// The method handles of some call sites of an entry were not decoded
    /// for the reverse-reference index, so the `invoke-custom` instructions
    /// of those call sites are not filed under the methods and fields their
    /// handles name ([`Program::handle_refs_to_method`]). The index decodes
    /// each distinct `call_site_item` once and all of an entry's items
    /// together at most one value per byte of the entry; only items that
    /// start inside one another pass that. The call sites are still indexed
    /// themselves ([`Program::xrefs_to_call_site`]).
    CallSiteTargetsTruncated {
        /// The entry.
        dex: DexId,
        /// The first call site, in id order, left out.
        call_site: CallSiteIdx,
        /// The number of call sites left out, that one included.
        call_sites: u64,
    },
}

/// Where a member's winning definition is: a class and a position in its
/// member list, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    class: u32,
    index: u32,
}

impl Slot {
    pub(crate) const NONE: Self = Slot {
        class: u32::MAX,
        index: 0,
    };

    pub(crate) fn get(self) -> Option<(ClassId, usize)> {
        (self.class != u32::MAX).then_some((ClassId(self.class), self.index as usize))
    }
}

/// The class definitions of the program, shared by the program and the
/// iterators that walk its hierarchy.
#[derive(Clone, Debug, Default)]
pub(crate) struct Classes {
    /// Every class definition in load order, winning and shadowed.
    pub(crate) defs: Vec<ClassDef>,
    /// For each `ClassId`, the position of its winning definition in `defs`.
    pub(crate) winners: Vec<u32>,
    /// For each `TypeId`, its `ClassId` plus one, or zero when no entry
    /// defines the type.
    pub(crate) by_type: Vec<u32>,
    /// The `ClassId` and position in `defs` of every shadowed definition,
    /// sorted.
    pub(crate) shadows: Vec<(ClassId, u32)>,
    /// Heap bytes of the interface lists, each shared list counted once.
    pub(crate) interface_bytes: usize,
}

impl Classes {
    /// The class that type `ty` names, if an entry defines it.
    #[inline]
    pub(crate) fn id_of(&self, ty: TypeId) -> Option<ClassId> {
        match self.by_type.get(ty.index()) {
            Some(&n) if n != 0 => Some(ClassId(n - 1)),
            _ => None,
        }
    }

    /// The winning definition of class `id`.
    #[inline]
    pub(crate) fn get(&self, id: ClassId) -> Option<&ClassDef> {
        let &i = self.winners.get(id.index())?;
        self.defs.get(i as usize)
    }

    /// The winning definition of the class type `ty` names.
    #[inline]
    pub(crate) fn of_type(&self, ty: TypeId) -> Option<&ClassDef> {
        self.get(self.id_of(ty)?)
    }

    fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.defs.capacity() * size_of::<ClassDef>()
            + self
                .defs
                .iter()
                .map(|d| {
                    d.fields.len() * size_of::<FieldDef>()
                        + d.methods.len() * size_of::<MethodDef>()
                        + d.duplicates.len() * size_of::<DexId>()
                })
                .sum::<usize>()
            + self.interface_bytes
            + self.winners.capacity() * 4
            + self.by_type.capacity() * 4
            + self.shadows.capacity() * size_of::<(ClassId, u32)>()
    }
}

/// Monotonic counter assigning every [`Program`] a process-unique [`Program::instance_id`].
static NEXT_PROGRAM_ID: AtomicU64 = AtomicU64::new(1);

/// One program across one or more DEX files: interned symbols, class
/// definitions, the class hierarchy, reference resolution and the
/// reverse-reference index.
///
/// Build it with [`add_dex`](Self::add_dex) (or
/// [`add_dex_with`](Self::add_dex_with)) for every entry in load order,
/// then [`finish`](Self::finish), then, when cross references are wanted,
/// [`build_xrefs`](Self::build_xrefs). The program borrows every `Dex<'a>`,
/// and so the bytes behind them, for its whole life. Queries take `&self`
/// and never fail: before `finish` the hierarchy and resolution see no
/// classes, and before `build_xrefs` every reference list is empty.
///
/// Queries that take an id answer for ids of this program; an id from
/// another program gives an empty or `Unresolved` answer, except
/// [`dex`](Self::dex) and [`class_by_id`](Self::class_by_id), which panic
/// as slice indexing does (their `get_` forms return `None`).
pub struct Program<'a> {
    pub(crate) instance_id: u64,
    pub(crate) symbols: Symbols,
    pub(crate) files: Vec<Dex<'a>>,
    pub(crate) infos: Vec<DexInfo>,
    pub(crate) maps: Vec<DexMap>,
    pub(crate) classes: Classes,
    pub(crate) anomalies: Vec<Anomaly>,
    pub(crate) finished: bool,
    pub(crate) object: TypeId,
    pub(crate) throwable: TypeId,
    pub(crate) hierarchy: Hierarchy,
    pub(crate) method_slots: Box<[Slot]>,
    pub(crate) field_slots: Box<[Slot]>,
    pub(crate) xrefs: Option<XrefIndex>,
    /// The framework class set, if one was joined.
    pub(crate) framework: Option<&'a ClassSet>,
    /// The classes of the set that no entry defines, from `finish`.
    pub(crate) fw: FwTable,
}

impl fmt::Debug for Program<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Program")
            .field("dex_files", &self.files.len())
            .field("classes", &self.classes.winners.len())
            .field("definitions", &self.classes.defs.len())
            .field("symbols", &self.symbols)
            .field("anomalies", &self.anomalies.len())
            .field("finished", &self.finished)
            .field("xrefs", &self.xrefs.as_ref().map(XrefIndex::stats))
            .field("framework", &self.framework.map(ClassSet::label))
            .field("framework_classes", &self.fw.len())
            .field("framework_values", &self.fw.values)
            .finish_non_exhaustive()
    }
}

impl Default for Program<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// What reading one entry produced, committed only when all of it was read.
pub(crate) struct Loaded {
    pub(crate) map: DexMap,
    pub(crate) defs: Vec<ClassDef>,
    pub(crate) anomalies: Vec<Anomaly>,
    /// Heap bytes of the entry's interface lists, each counted once however
    /// many classes share it.
    pub(crate) interface_bytes: usize,
}

/// A failure while reading an entry: of the file, of the model, or of the
/// entry's budget.
enum Fail {
    Format(dexrs_format::Error),
    Model(Error),
    Oversized { what: &'static str, limit: u64 },
}

impl From<dexrs_format::Error> for Fail {
    fn from(e: dexrs_format::Error) -> Self {
        Fail::Format(e)
    }
}

impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        Fail::Model(e)
    }
}

/// What reading one entry may cost. Items that do not alias one another
/// cannot hold more string bytes, class members or type list entries than
/// the entry has bytes; items that overlap or are shared can, without
/// bound, so each count is held to the entry's size.
struct Budget {
    limit: u64,
    string_bytes: u64,
    members: u64,
    interface_entries: u64,
    parameter_entries: u64,
}

impl Budget {
    fn new(dex: &Dex<'_>) -> Self {
        Self {
            limit: dex.bytes().len() as u64,
            string_bytes: 0,
            members: 0,
            interface_entries: 0,
            parameter_entries: 0,
        }
    }

    /// Adds `n` to the count `field` selects, or fails when that passes the
    /// limit.
    fn spend(
        &mut self,
        n: u64,
        what: &'static str,
        field: fn(&mut Self) -> &mut u64,
    ) -> std::result::Result<(), Fail> {
        let limit = self.limit;
        let used = field(self);
        match used.checked_add(n) {
            Some(sum) if sum <= limit => {
                *used = sum;
                Ok(())
            }
            _ => Err(Fail::Oversized { what, limit }),
        }
    }
}

/// Entry `raw` of a translation table being built, or the format error a
/// table lookup reports for an index past its end.
fn entry<T: Copy>(
    table: &[T],
    raw: u32,
    kind: TableKind,
) -> std::result::Result<T, dexrs_format::Error> {
    table
        .get(raw as usize)
        .copied()
        .ok_or(dexrs_format::Error::IndexOutOfRange {
            table: kind,
            idx: raw,
            len: u32::try_from(table.len()).unwrap_or(u32::MAX),
        })
}

/// The interface lists of one entry, one shared list per `interfaces_off`.
struct InterfaceLists {
    by_offset: HashMap<u32, Arc<[TypeId]>>,
    empty: Arc<[TypeId]>,
    bytes: usize,
}

impl InterfaceLists {
    fn new() -> Self {
        Self {
            by_offset: HashMap::new(),
            empty: Arc::from(Vec::new()),
            bytes: 0,
        }
    }

    /// The interfaces of `item`, read once per offset.
    fn get(
        &mut self,
        dex: &Dex<'_>,
        map: &DexMap,
        item: &ClassDefItem,
        budget: &mut Budget,
    ) -> std::result::Result<Arc<[TypeId]>, Fail> {
        let Some(off) = item.interfaces_off else {
            return Ok(Arc::clone(&self.empty));
        };
        if let Some(list) = self.by_offset.get(&off.0) {
            return Ok(Arc::clone(list));
        }
        let types = dex.type_list(off)?;
        budget.spend(u64::from(types.len()), "interface list entries", |b| {
            &mut b.interface_entries
        })?;
        let list = types
            .iter()
            .map(|t| entry(&map.types, t.0, TableKind::TypeIds))
            .collect::<std::result::Result<Arc<[_]>, _>>()?;
        self.bytes += list.len() * std::mem::size_of::<TypeId>();
        self.by_offset.insert(off.0, Arc::clone(&list));
        Ok(list)
    }
}

/// Interns every table entry of `dex` and reads its class definitions.
fn load(symbols: &mut Symbols, dex: &Dex<'_>, id: DexId) -> std::result::Result<Loaded, Fail> {
    let mut budget = Budget::new(dex);
    let string_ids = dex.string_ids();
    let type_ids = dex.type_ids();
    let proto_ids = dex.proto_ids();
    let field_ids = dex.field_ids();
    let method_ids = dex.method_ids();
    // Every table was checked to lie inside the file, so these counts are
    // bounded by its size.
    symbols.reserve(
        string_ids.len() as usize,
        proto_ids.len() as usize,
        field_ids.len() as usize,
        method_ids.len() as usize,
    );

    let mut strings = Vec::with_capacity(string_ids.len() as usize);
    for item in &string_ids {
        let s = dex.string_data(item.data_off)?;
        budget.spend(s.as_bytes().len() as u64, "string bytes", |b| {
            &mut b.string_bytes
        })?;
        strings.push(symbols.intern_mutf8(s.as_bytes())?);
    }

    let mut types = Vec::with_capacity(type_ids.len() as usize);
    for item in &type_ids {
        let desc = entry(&strings, item.descriptor.0, TableKind::StringIds)?;
        types.push(symbols.intern_type_of(desc)?);
    }

    let mut protos = Vec::with_capacity(proto_ids.len() as usize);
    let mut params = Vec::new();
    for item in &proto_ids {
        let shorty = entry(&strings, item.shorty.0, TableKind::StringIds)?;
        let ret = entry(&types, item.return_type.0, TableKind::TypeIds)?;
        params.clear();
        if let Some(off) = item.parameters_off {
            let list = dex.type_list(off)?;
            budget.spend(u64::from(list.len()), "parameter list entries", |b| {
                &mut b.parameter_entries
            })?;
            for t in &list {
                params.push(entry(&types, t.0, TableKind::TypeIds)?);
            }
        }
        protos.push(symbols.intern_proto_with_shorty(shorty, ret, &params)?);
    }

    let mut fields = Vec::with_capacity(field_ids.len() as usize);
    for item in &field_ids {
        let class = entry(&types, item.class.0, TableKind::TypeIds)?;
        let ty = entry(&types, item.type_.0, TableKind::TypeIds)?;
        let name = entry(&strings, item.name.0, TableKind::StringIds)?;
        fields.push(symbols.intern_field(class, name, ty)?);
    }

    let mut methods = Vec::with_capacity(method_ids.len() as usize);
    for item in &method_ids {
        let class = entry(&types, item.class.0, TableKind::TypeIds)?;
        let proto = entry(&protos, item.proto.0, TableKind::ProtoIds)?;
        let name = entry(&strings, item.name.0, TableKind::StringIds)?;
        methods.push(symbols.intern_method(class, name, proto)?);
    }

    let map = DexMap {
        strings: strings.into_boxed_slice(),
        types: types.into_boxed_slice(),
        protos: protos.into_boxed_slice(),
        fields: fields.into_boxed_slice(),
        methods: methods.into_boxed_slice(),
    };

    let class_defs = dex.class_defs();
    let mut defs = Vec::with_capacity(class_defs.len() as usize);
    let mut anomalies = Vec::new();
    let mut lists = InterfaceLists::new();
    for (idx, item) in class_defs.entries() {
        let mut reader = ClassReader {
            dex,
            map: &map,
            dex_id: id,
            def_idx: idx,
            budget: &mut budget,
            anomalies: &mut anomalies,
        };
        let interfaces = lists.get(dex, &map, &item, reader.budget)?;
        defs.push(reader.read(&item, interfaces)?);
    }
    Ok(Loaded {
        map,
        defs,
        anomalies,
        interface_bytes: lists.bytes,
    })
}

/// Reads one class definition of an entry.
struct ClassReader<'r, 'a> {
    dex: &'r Dex<'a>,
    map: &'r DexMap,
    dex_id: DexId,
    def_idx: ClassDefIdx,
    budget: &'r mut Budget,
    anomalies: &'r mut Vec<Anomaly>,
}

impl ClassReader<'_, '_> {
    /// Records a run of `repeats` listings that repeat the one before them.
    fn repeated(&mut self, member: Option<Member>, repeats: u32) {
        let (dex, def_idx) = (self.dex_id, self.def_idx);
        match member {
            Some(_) if repeats == 0 => {}
            Some(Member::Field(field)) => self.anomalies.push(Anomaly::RepeatedField {
                dex,
                def_idx,
                field,
                repeats,
            }),
            Some(Member::Method(method)) => self.anomalies.push(Anomaly::RepeatedMethod {
                dex,
                def_idx,
                method,
                repeats,
            }),
            None => {}
        }
    }

    /// Reads the class definition `item`, whose interfaces are `interfaces`,
    /// and its class data.
    fn read(
        &mut self,
        item: &ClassDefItem,
        interfaces: Arc<[TypeId]>,
    ) -> std::result::Result<ClassDef, Fail> {
        let map = self.map;
        let ty = entry(&map.types, item.class.0, TableKind::TypeIds)?;
        let superclass = if item.superclass.is_none() {
            None
        } else {
            Some(entry(&map.types, item.superclass.0, TableKind::TypeIds)?)
        };
        let source_file = if item.source_file.is_none() {
            None
        } else {
            Some(entry(
                &map.strings,
                item.source_file.0,
                TableKind::StringIds,
            )?)
        };

        let mut fields = Vec::new();
        let mut methods = Vec::new();
        if let Some(data) = self.dex.class_data(item)? {
            let members = [
                data.static_fields_size(),
                data.instance_fields_size(),
                data.direct_methods_size(),
                data.virtual_methods_size(),
            ]
            .iter()
            .map(|&n| u64::from(n))
            .sum();
            self.budget
                .spend(members, "class members", |b| &mut b.members)?;
            fields
                .reserve(data.static_fields_size() as usize + data.instance_fields_size() as usize);
            methods.reserve(
                data.direct_methods_size() as usize + data.virtual_methods_size() as usize,
            );
            let mut index = 0u32;
            for (list, is_static) in [
                (data.static_fields(), true),
                (data.instance_fields(), false),
            ] {
                let (mut prev, mut repeats) = (None, 0u32);
                for f in list {
                    let f = f?;
                    let id = entry(&map.fields, f.field_idx.0, TableKind::FieldIds)?;
                    if prev == Some(f.field_idx) {
                        repeats = repeats.saturating_add(1);
                    } else {
                        self.repeated(prev.map(|_| Member::Field(last_field(&fields))), repeats);
                        repeats = 0;
                    }
                    prev = Some(f.field_idx);
                    fields.push(FieldDef {
                        id,
                        access: f.access,
                        is_static,
                        index_in_class_data: index,
                    });
                    index = index.saturating_add(1);
                }
                self.repeated(prev.map(|_| Member::Field(last_field(&fields))), repeats);
            }
            let mut index = 0u32;
            for (list, is_direct) in [
                (data.direct_methods(), true),
                (data.virtual_methods(), false),
            ] {
                let (mut prev, mut repeats) = (None, 0u32);
                for m in list {
                    let m = m?;
                    let id = entry(&map.methods, m.method_idx.0, TableKind::MethodIds)?;
                    if prev == Some(m.method_idx) {
                        repeats = repeats.saturating_add(1);
                    } else {
                        self.repeated(prev.map(|_| Member::Method(last_method(&methods))), repeats);
                        repeats = 0;
                    }
                    prev = Some(m.method_idx);
                    methods.push(MethodDef {
                        id,
                        idx: m.method_idx,
                        access: m.access,
                        is_direct,
                        index_in_class_data: index,
                        code: m.code_off,
                    });
                    index = index.saturating_add(1);
                }
                self.repeated(prev.map(|_| Member::Method(last_method(&methods))), repeats);
            }
        }

        Ok(ClassDef {
            // Assigned when the entry is committed.
            id: ClassId(0),
            ty,
            dex: self.dex_id,
            def_idx: self.def_idx,
            access: item.access,
            superclass,
            interfaces,
            source_file,
            fields: fields.into_boxed_slice(),
            methods: methods.into_boxed_slice(),
            duplicates: Box::default(),
        })
    }
}

/// A member whose listing repeats.
#[derive(Clone, Copy)]
enum Member {
    Field(FieldId),
    Method(MethodId),
}

/// The id of the last field read, which a repeated listing names.
fn last_field(fields: &[FieldDef]) -> FieldId {
    fields.last().map_or(FieldId(u32::MAX), |f| f.id)
}

/// The id of the last method read, which a repeated listing names.
fn last_method(methods: &[MethodDef]) -> MethodId {
    methods.last().map_or(MethodId(u32::MAX), |m| m.id)
}

impl<'a> Program<'a> {
    /// An empty program. It knows two types from the start:
    /// `java.lang.Object` ([`object_type`](Self::object_type)), the root of
    /// every hierarchy and the fallback of [`join`](Self::join), and
    /// `java.lang.Throwable` ([`throwable_type`](Self::throwable_type)), the
    /// type a catch-all handler catches.
    #[must_use]
    pub fn new() -> Self {
        let mut symbols = Symbols::new();
        #[allow(
            clippy::expect_used,
            reason = "an empty interner has room for two types"
        )]
        let (object, throwable) = (
            symbols
                .intern_type(OBJECT)
                .expect("an empty interner has room for two types"),
            symbols
                .intern_type(THROWABLE)
                .expect("an empty interner has room for two types"),
        );
        Self {
            instance_id: NEXT_PROGRAM_ID.fetch_add(1, Ordering::Relaxed),
            symbols,
            files: Vec::new(),
            infos: Vec::new(),
            maps: Vec::new(),
            classes: Classes::default(),
            anomalies: Vec::new(),
            finished: false,
            object,
            throwable,
            hierarchy: Hierarchy::default(),
            method_slots: Box::default(),
            field_slots: Box::default(),
            xrefs: None,
            framework: None,
            fw: FwTable::default(),
        }
    }

    /// Joins the framework class set `set` to the program, for
    /// [`finish`](Self::finish) to add to the hierarchy: every class of the
    /// set whose descriptor no DEX entry defines, whatever the entry's role,
    /// becomes a framework class with a [`TypeId`] and a place in every
    /// hierarchy walk (`docs/MODEL.md` §4). The set must outlive the
    /// program. Calling it again before `finish` replaces the set.
    ///
    /// Fails with [`Error::FrameworkAfterFinish`] after `finish`.
    pub fn set_framework(&mut self, set: &'a ClassSet) -> Result<()> {
        if self.finished {
            return Err(Error::FrameworkAfterFinish);
        }
        self.framework = Some(set);
        Ok(())
    }

    /// Adds a DEX entry with role `role` under the label `name` and returns
    /// its id. Equivalent to [`add_dex_with`](Self::add_dex_with) with
    /// `art_loadable` set.
    pub fn add_dex(&mut self, name: &str, dex: Dex<'a>, role: Role) -> Result<DexId> {
        self.add_dex_with(name, dex, role, true)
    }

    /// Adds a DEX entry and returns its id, recording whether ART would load
    /// it (`DexEntry::is_art_loadable` for an entry of an archive).
    ///
    /// Every string, type, prototype, field and method of the entry is
    /// interned and its class definitions are read. Entries must be added
    /// in load order (`classes.dex`, `classes2.dex`, ...): when two entries
    /// define the same class, the first wins and the later one is recorded
    /// as a duplicate.
    ///
    /// The entry need not have passed `Dex::verify`: the model reads what
    /// the format reader can read and bounds its work by the entry's size
    /// instead. String data, class members and the entries of interface and
    /// parameter lists, which cannot outnumber the entry's bytes unless
    /// items alias one another, are held to that number
    /// ([`Error::Oversized`]); [`finish`](Self::finish) holds an entry's
    /// reverse interface edges, and [`build_xrefs`](Self::build_xrefs) its
    /// decoded code and its sites, to it as well, recording what they left
    /// out as an [`Anomaly`]. So memory and time stay within a small
    /// multiple of the input whatever it holds, and a file that verify
    /// accepts and a compiler wrote never reaches one of these limits.
    ///
    /// Fails with [`Error::Format`] when a table entry, a type list or a
    /// class data item cannot be read and with [`Error::Oversized`] as just
    /// said, and then adds nothing: no class and no id of the entry remain,
    /// though symbols interned before the failure stay in the interner.
    /// Fails with [`Error::Finished`] after [`finish`](Self::finish).
    pub fn add_dex_with(
        &mut self,
        name: &str,
        dex: Dex<'a>,
        role: Role,
        art_loadable: bool,
    ) -> Result<DexId> {
        if self.finished {
            return Err(Error::Finished);
        }
        // An index built before this entry would not cover it.
        if let Some(index) = self.xrefs.take() {
            self.anomalies.truncate(index.anomaly_mark);
        }
        let id = u16::try_from(self.files.len())
            .map(DexId)
            .map_err(|_| Error::TooManyDexFiles)?;
        let loaded = load(&mut self.symbols, &dex, id).map_err(|fail| match fail {
            Fail::Format(source) => Error::Format {
                dex: id,
                name: name.into(),
                source,
            },
            Fail::Model(e) => e,
            Fail::Oversized { what, limit } => Error::Oversized {
                dex: id,
                name: name.into(),
                what,
                limit,
            },
        })?;
        self.commit(id, loaded)?;
        self.infos.push(DexInfo {
            name: name.into(),
            role,
            art_loadable,
            class_defs: dex.class_defs().len(),
        });
        self.files.push(dex);
        Ok(id)
    }

    /// Assigns class ids to the definitions of a fully read entry.
    pub(crate) fn commit(&mut self, id: DexId, loaded: Loaded) -> Result<()> {
        let Loaded {
            map,
            defs,
            anomalies,
            interface_bytes,
        } = loaded;
        let total = self
            .classes
            .defs
            .len()
            .checked_add(defs.len())
            .filter(|&n| n < u32::MAX as usize)
            .ok_or(Error::CapacityExceeded {
                what: "class definitions",
            })?;
        self.classes.defs.reserve(total - self.classes.defs.len());
        let n_types = self.symbols.type_count();
        if self.classes.by_type.len() < n_types {
            self.classes.by_type.resize(n_types, 0);
        }
        let mut shadowed = false;
        for mut def in defs {
            let position = self.classes.defs.len() as u32;
            let Some(slot) = self.classes.by_type.get_mut(def.ty.index()) else {
                continue;
            };
            if *slot == 0 {
                let class = ClassId(self.classes.winners.len() as u32);
                *slot = class.0 + 1;
                self.classes.winners.push(position);
                def.id = class;
            } else {
                let class = ClassId(*slot - 1);
                def.id = class;
                self.anomalies.push(Anomaly::DuplicateClass {
                    class,
                    dex: id,
                    def_idx: def.def_idx,
                });
                let winner = self
                    .classes
                    .winners
                    .get(class.index())
                    .and_then(|&w| self.classes.defs.get_mut(w as usize));
                if let Some(winner) = winner {
                    let mut list = std::mem::take(&mut winner.duplicates).into_vec();
                    list.push(id);
                    winner.duplicates = list.into_boxed_slice();
                }
                self.classes.shadows.push((class, position));
                shadowed = true;
            }
            self.classes.defs.push(def);
        }
        if shadowed {
            self.classes.shadows.sort_unstable();
        }
        self.anomalies.extend(anomalies);
        self.maps.push(map);
        self.classes.interface_bytes = self.classes.interface_bytes.saturating_add(interface_bytes);
        Ok(())
    }

    /// Completes the program: the framework classes of the set given to
    /// [`set_framework`](Self::set_framework), the class hierarchy with its
    /// reverse edges, cycle detection and the member lookup tables that
    /// resolution uses. No entry can be added afterwards. Calling it again
    /// does nothing.
    ///
    /// A class D8 wrote only as a stand-in for a class of the framework set
    /// loses to the set's class: on Android the boot class path wins too.
    /// D8 adds one for each class of a newer API level that the program
    /// extends or implements, so that older devices fail with a
    /// `NoClassDefFoundError`. No class id names it afterwards, and the ids
    /// of the classes after it move down.
    ///
    /// Fails only when a table of the model outgrows its 32-bit ids.
    pub fn finish(&mut self) -> Result<()> {
        if self.finished {
            return Ok(());
        }
        if let Some(set) = self.framework {
            self.drop_platform_stubs(set);
            self.fw = FwTable::join(&mut self.symbols, &self.classes, set)?;
            // Intern the element class descriptor of every array type (`[LFoo;` -> `LFoo;`)
            // so downstream consumers can always name the element of any interned array type
            // without shifting earlier TypeIds.
            let mut missing_elems: Vec<Box<str>> = Vec::new();
            for ty in self.symbols.type_ids() {
                let desc = self.symbols.type_desc(ty);
                if desc.starts_with('[') {
                    let elem = desc.trim_start_matches('[');
                    if elem.starts_with('L')
                        && elem.ends_with(';')
                        && self.symbols.lookup_type(elem).is_none()
                    {
                        missing_elems.push(elem.into());
                    }
                }
            }
            for elem in missing_elems {
                let _ = self.symbols.intern_type(&elem)?;
            }
        }
        let n_types = self.symbols.type_count();
        if self.classes.by_type.len() < n_types {
            self.classes.by_type.resize(n_types, 0);
        }
        let mut methods = vec![Slot::NONE; self.symbols.method_count()];
        let mut fields = vec![Slot::NONE; self.symbols.field_count()];
        for (class, &position) in self.classes.winners.iter().enumerate() {
            let Some(def) = self.classes.defs.get(position as usize) else {
                continue;
            };
            for (i, m) in def.methods.iter().enumerate() {
                // A member listed by another class's data is not this class's.
                let declared = self
                    .symbols
                    .get_method(m.id)
                    .is_some_and(|s| s.class == def.ty);
                match methods.get_mut(m.id.index()) {
                    Some(slot) if declared && *slot == Slot::NONE => {
                        *slot = Slot {
                            class: class as u32,
                            index: i as u32,
                        };
                    }
                    _ => {}
                }
            }
            for (i, f) in def.fields.iter().enumerate() {
                let declared = self
                    .symbols
                    .get_field(f.id)
                    .is_some_and(|s| s.class == def.ty);
                match fields.get_mut(f.id.index()) {
                    Some(slot) if declared && *slot == Slot::NONE => {
                        *slot = Slot {
                            class: class as u32,
                            index: i as u32,
                        };
                    }
                    _ => {}
                }
            }
        }
        self.method_slots = methods.into_boxed_slice();
        self.field_slots = fields.into_boxed_slice();
        // An entry's classes may list one reverse interface edge per byte of
        // the entry, which only lists shared by very many classes pass.
        let caps: Vec<u64> = self.files.iter().map(|d| d.bytes().len() as u64).collect();
        let (hierarchy, anomalies) =
            Hierarchy::build(&self.symbols, self.nodes(), self.object, &caps);
        self.hierarchy = hierarchy;
        self.anomalies.extend(anomalies);
        self.finished = true;
        Ok(())
    }

    /// Takes the class id from every platform stub ([`is_platform_stub`](Self::is_platform_stub))
    /// of a class of `set`, all of whose definitions are stubs, and closes the gaps.
    fn drop_platform_stubs(&mut self, set: &ClassSet) {
        let mut stubs = vec![false; self.classes.winners.len()];
        for (id, &at) in self.classes.winners.iter().enumerate() {
            let class = ClassId(id as u32);
            let stub = self.classes.defs.get(at as usize).is_some_and(|d| {
                self.is_platform_stub(d)
                    && self.shadowed(class).all(|s| self.is_platform_stub(s))
                    && set.find(self.symbols.type_desc(d.ty)).is_some()
            });
            if let Some(slot) = stubs.get_mut(id) {
                *slot = stub;
            }
        }
        if !stubs.contains(&true) {
            return;
        }
        // The new id of every class, `None` for a dropped one.
        let mut next = 0;
        let moved: Vec<Option<ClassId>> = stubs
            .iter()
            .map(|&stub| {
                (!stub).then(|| {
                    next += 1;
                    ClassId(next - 1)
                })
            })
            .collect();
        let new_id = |id: ClassId| moved.get(id.index()).copied().flatten();
        let Classes {
            defs,
            winners,
            by_type,
            shadows,
            ..
        } = &mut self.classes;
        for d in defs.iter_mut() {
            d.id = new_id(d.id).unwrap_or(ClassId(u32::MAX));
        }
        for tag in by_type.iter_mut().filter(|t| **t != 0) {
            *tag = new_id(ClassId(*tag - 1)).map_or(0, |c| c.0 + 1);
        }
        let mut keep = stubs.iter().map(|stub| !stub);
        winners.retain(|_| keep.next().unwrap_or(true));
        shadows.retain_mut(|(class, _)| match new_id(*class) {
            Some(c) => {
                *class = c;
                true
            }
            None => false,
        });
        self.anomalies.retain_mut(|a| match a {
            Anomaly::DuplicateClass { class, .. } => match new_id(*class) {
                Some(c) => {
                    *class = c;
                    true
                }
                None => false,
            },
            _ => true,
        });
        // An index built before `finish` counts classes that are gone.
        if self.xrefs.is_some() {
            self.build_xrefs();
        }
    }

    /// Whether `def` is a class D8 writes as a stand-in for a platform class of a newer API
    /// level: a synthetic subclass of `Object` without interfaces, whose one member is a
    /// `<clinit>` that throws a new `NoClassDefFoundError`.
    fn is_platform_stub(&self, def: &ClassDef) -> bool {
        const CODE: [Opcode; 3] = [Opcode::NewInstance, Opcode::InvokeDirect, Opcode::Throw];
        let ([m], [], []) = (&*def.methods, &*def.fields, &*def.interfaces) else {
            return false;
        };
        let clinit = self
            .symbols
            .get_method(m.id)
            .is_some_and(|s| self.symbols.string(s.name) == "<clinit>");
        if !def.access.is_synthetic() || def.superclass != Some(self.object) || !clinit {
            return false;
        }
        let (Some(dex), Some(map)) = (self.get_dex(def.dex), self.dex_map(def.dex)) else {
            return false;
        };
        let Some(Ok(code)) = m.code.map(|off| dex.code(off)) else {
            return false;
        };
        let mut insns = dexrs_insn::insns(code.insns);
        let thrown = CODE.iter().all(|&op| {
            let Some(Ok(insn)) = insns.next() else {
                return false;
            };
            let error = match insn.index() {
                Some((RefKind::Type, t)) => map.ty(TypeIdx(t)).is_some_and(|t| {
                    self.symbols.type_desc(t) == "Ljava/lang/NoClassDefFoundError;"
                }),
                _ => true,
            };
            insn.opcode() == op && error
        });
        thrown && insns.next().is_none()
    }

    /// Monotonic, process-unique identifier for this [`Program`] instance.
    #[must_use]
    pub const fn instance_id(&self) -> u64 {
        self.instance_id
    }

    /// Whether [`finish`](Self::finish) has run.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    // ---- entries ----

    /// The interner of every string, type, prototype, field and method.
    #[must_use]
    pub fn symbols(&self) -> &Symbols {
        &self.symbols
    }

    /// Number of DEX entries.
    #[must_use]
    pub fn dex_count(&self) -> usize {
        self.files.len()
    }

    /// DEX entry `id`.
    ///
    /// # Panics
    ///
    /// For an id this program did not hand out, as slice indexing does.
    #[must_use]
    pub fn dex(&self, id: DexId) -> &Dex<'a> {
        self.get_dex(id)
            .unwrap_or_else(|| bad_id("DexId", u32::from(id.0), self.files.len()))
    }

    /// [`dex`](Self::dex), or `None` for a foreign id.
    #[must_use]
    pub fn get_dex(&self, id: DexId) -> Option<&Dex<'a>> {
        self.files.get(id.index())
    }

    /// Every DEX entry with its id, in load order.
    pub fn dexes(&self) -> impl ExactSizeIterator<Item = (DexId, &Dex<'a>)> {
        self.files
            .iter()
            .enumerate()
            .map(|(i, d)| (DexId(i as u16), d))
    }

    /// What the program records about entry `id`.
    #[must_use]
    pub fn dex_info(&self, id: DexId) -> Option<&DexInfo> {
        self.infos.get(id.index())
    }

    /// The translation tables of entry `id`.
    #[must_use]
    pub fn dex_map(&self, id: DexId) -> Option<&DexMap> {
        self.maps.get(id.index())
    }

    /// The role of entry `id`; [`Role::Primary`] for a foreign id.
    #[must_use]
    pub fn role(&self, id: DexId) -> Role {
        self.infos.get(id.index()).map_or(Role::Primary, |i| i.role)
    }

    /// What the model recorded instead of failing, in the order it met it.
    #[must_use]
    pub fn anomalies(&self) -> &[Anomaly] {
        &self.anomalies
    }

    // ---- classes ----

    /// Number of defined classes (one per type, however many entries define
    /// it).
    #[must_use]
    pub fn class_count(&self) -> usize {
        self.classes.winners.len()
    }

    /// The winning definition of every class, in [`ClassId`] order, which is
    /// load order.
    pub fn classes(&self) -> impl ExactSizeIterator<Item = &ClassDef> {
        let defs = &self.classes.defs;
        self.classes
            .winners
            .iter()
            .map(move |&i| defs.get(i as usize))
            .map(|d| d.unwrap_or_else(|| unreachable_class()))
    }

    /// The winning definition of the class `ty` names, if an entry defines it.
    #[must_use]
    pub fn class(&self, ty: TypeId) -> Option<&ClassDef> {
        self.classes.of_type(ty)
    }

    /// The class `ty` names, if an entry defines it.
    #[must_use]
    pub fn class_id(&self, ty: TypeId) -> Option<ClassId> {
        self.classes.id_of(ty)
    }

    /// Whether some entry defines the class `ty` names.
    #[must_use]
    pub fn is_defined(&self, ty: TypeId) -> bool {
        self.classes.id_of(ty).is_some()
    }

    /// The winning definition of class `id`.
    ///
    /// # Panics
    ///
    /// For an id this program did not hand out, as slice indexing does.
    #[must_use]
    pub fn class_by_id(&self, id: ClassId) -> &ClassDef {
        self.get_class_by_id(id)
            .unwrap_or_else(|| bad_id("ClassId", id.0, self.class_count()))
    }

    /// [`class_by_id`](Self::class_by_id), or `None` for a foreign id.
    #[must_use]
    pub fn get_class_by_id(&self, id: ClassId) -> Option<&ClassDef> {
        self.classes.get(id)
    }

    /// Every class definition of every entry in load order: entries in the
    /// order they were added, each in `class_defs` order, winning and
    /// shadowed definitions alike.
    pub fn definitions(&self) -> impl ExactSizeIterator<Item = &ClassDef> {
        self.classes.defs.iter()
    }

    /// Whether `def` is the winning definition of its class.
    #[must_use]
    pub fn wins(&self, def: &ClassDef) -> bool {
        self.classes
            .get(def.id)
            .is_some_and(|w| w.dex == def.dex && w.def_idx == def.def_idx)
    }

    /// The definitions of class `id` that lost to its winning one, in load
    /// order (the entries of [`ClassDef::duplicates`]).
    pub fn shadowed(&self, id: ClassId) -> impl Iterator<Item = &ClassDef> {
        let shadows = &self.classes.shadows;
        let start = shadows.partition_point(|&(c, _)| c < id);
        let defs = &self.classes.defs;
        shadows
            .get(start..)
            .unwrap_or(&[])
            .iter()
            .take_while(move |&&(c, _)| c == id)
            .filter_map(move |&(_, i)| defs.get(i as usize))
    }

    /// The winning definition that declares method `m`, with the method's
    /// position in its [`ClassDef::methods`]. `None` when no entry defines
    /// the method's class or the class does not declare it, and before
    /// [`finish`](Self::finish).
    #[must_use]
    pub fn method_def(&self, m: MethodId) -> Option<(&ClassDef, usize)> {
        let (class, i) = self.method_slots.get(m.index())?.get()?;
        Some((self.classes.get(class)?, i))
    }

    /// Whether a static call from class `caller` to `m` has no observable effect and cannot
    /// throw: `m` is a static, non-synchronized method `m`'s class declares, the call may
    /// access it (so it neither fails to resolve nor raises `IllegalAccessError`), its body
    /// is a single `return-void` (no tries), and initialising its class runs no code, e.g.
    /// the markers of `kotlin.jvm.internal.InlineMarker`.
    #[must_use]
    pub fn static_method_is_empty(&self, caller: TypeId, m: MethodId) -> bool {
        self.static_callee(caller, m)
            .is_some_and(|(cdef, off)| self.code_is_return_void(cdef.dex, off))
    }

    /// Whether a static call from class `caller` to `m` cannot throw and touches no memory:
    /// `m` is a static, non-synchronized, accessible method of a class whose initialisation
    /// runs no code, and its body (at most 32 code units, no tries) holds no instruction that
    /// can throw (`Flags::CAN_THROW`, which every field, array, allocation, call and monitor
    /// instruction carries), no switch and only forward branches. Such a body only computes
    /// on its registers and returns.
    #[must_use]
    pub fn static_method_cannot_throw(&self, caller: TypeId, m: MethodId) -> bool {
        let Some((cdef, off)) = self.static_callee(caller, m) else {
            return false;
        };
        let Some(dex) = self.get_dex(cdef.dex) else {
            return false;
        };
        let Ok(code) = dex.code(off) else {
            return false;
        };
        if code.tries().len() != 0 || code.insns.is_empty() || code.insns.len() > 64 {
            return false;
        }
        let mut any = false;
        for item in dexrs_insn::insns(code.insns) {
            let Ok(insn) = item else {
                return false;
            };
            let flags = insn.opcode().flags();
            if flags.intersects(dexrs_insn::Flags::CAN_THROW | dexrs_insn::Flags::SWITCH) {
                return false;
            }
            if flags.contains(dexrs_insn::Flags::BRANCH)
                && insn.branch_target().is_none_or(|t| t.0 <= insn.at().0)
            {
                return false;
            }
            any = true;
        }
        any
    }

    /// The definition and code of `m` when a static call from class `caller` resolves to it
    /// without effect: `m`'s class declares it static, non-synchronized and with code; the
    /// caller may access the class and the method (the same class; or a public method of a
    /// public class; or a method that is not private, of a class that is public or not, in
    /// the caller's package); and neither that class nor its superclasses nor the program
    /// interfaces they implement have a `<clinit>` other than a bare `return-void` (a
    /// framework superclass other than `Object` fails).
    fn static_callee(&self, caller: TypeId, m: MethodId) -> Option<(&ClassDef, Offset)> {
        let (cdef, idx) = self.method_def(m)?;
        let mdef = cdef.methods.get(idx)?;
        if !mdef.access.is_static() || mdef.access.is_synchronized() {
            return None;
        }
        let off = mdef.code?;
        if cdef.ty != caller {
            let same_package =
                package(self.symbols.type_desc(cdef.ty)) == package(self.symbols.type_desc(caller));
            let class_ok = cdef.access.is_public() || same_package;
            let method_ok = mdef.access.is_public()
                || (same_package && !mdef.access.is_private() && !mdef.access.is_protected());
            if !class_ok || !method_ok {
                return None;
            }
        }
        self.class_has_no_clinit_effect(cdef).then_some((cdef, off))
    }

    fn class_has_no_clinit_effect(&self, cdef: &ClassDef) -> bool {
        let mut cur = Some(cdef);
        for _ in 0..32 {
            let Some(c) = cur else {
                return true;
            };
            if !self.clinit_is_empty(c) || !self.interfaces_have_no_clinit_effect(c) {
                return false;
            }
            match c.superclass {
                None => return true,
                Some(sup) if sup == self.object => return true,
                Some(sup) => match self.class(sup) {
                    Some(sc) => cur = Some(sc),
                    None => return false,
                },
            }
        }
        false
    }

    /// Whether class `c` has no `<clinit>` or one that is a bare `return-void`.
    fn clinit_is_empty(&self, c: &ClassDef) -> bool {
        c.methods.iter().all(|md| {
            self.symbols.get_string(self.symbols.method(md.id).name) != Some("<clinit>")
                || md
                    .code
                    .is_some_and(|off| self.code_is_return_void(c.dex, off))
        })
    }

    /// Whether every program interface `c` implements, directly or through its
    /// superinterfaces, has an empty `<clinit>` ([`clinit_is_empty`](Self::clinit_is_empty)):
    /// initialising a class initialises the superinterfaces that declare default methods.
    /// Framework interfaces count as initialised.
    fn interfaces_have_no_clinit_effect(&self, c: &ClassDef) -> bool {
        let mut stack: Vec<TypeId> = c.interfaces.iter().copied().collect();
        let mut seen: Vec<TypeId> = Vec::new();
        while let Some(t) = stack.pop() {
            if seen.contains(&t) {
                continue;
            }
            if seen.len() >= 64 {
                return false;
            }
            seen.push(t);
            if let Some(i) = self.class(t) {
                if !self.clinit_is_empty(i) {
                    return false;
                }
                stack.extend(i.interfaces.iter().copied());
            }
        }
        true
    }

    fn code_is_return_void(&self, dex_id: DexId, off: Offset) -> bool {
        let Some(dex) = self.get_dex(dex_id) else {
            return false;
        };
        let Ok(code) = dex.code(off) else {
            return false;
        };
        if code.tries().len() != 0 || code.insns.len() != 2 {
            return false;
        }
        let mut iter = dexrs_insn::insns(code.insns);
        matches!(
            (iter.next(), iter.next()),
            (
                Some(Ok(insn)),
                None
            ) if insn.opcode() == dexrs_insn::Opcode::ReturnVoid
        )
    }

    /// The winning definition that declares field `f`, with the field's
    /// position in its [`ClassDef::fields`]; see
    /// [`method_def`](Self::method_def).
    #[must_use]
    pub fn field_def(&self, f: FieldId) -> Option<(&ClassDef, usize)> {
        let (class, i) = self.field_slots.get(f.index())?.get()?;
        Some((self.classes.get(class)?, i))
    }

    /// The `java.lang.Object` type.
    #[must_use]
    pub fn object_type(&self) -> TypeId {
        self.object
    }

    /// The `java.lang.Throwable` type, interned by [`new`](Self::new)
    /// whether or not an entry names it, so that the exception of a
    /// catch-all handler always has a type.
    #[must_use]
    pub fn throwable_type(&self) -> TypeId {
        self.throwable
    }

    /// Approximate heap bytes held by the model: the interner, the class
    /// definitions, the translation tables, the hierarchy, the anomalies
    /// and the reverse-reference index. The DEX files themselves are
    /// borrowed and not counted.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.symbols.heap_bytes()
            + self.anomalies.capacity() * std::mem::size_of::<Anomaly>()
            + self.classes.heap_bytes()
            + self.maps.iter().map(DexMap::heap_bytes).sum::<usize>()
            + self.hierarchy.heap_bytes()
            + (self.method_slots.len() + self.field_slots.len()) * std::mem::size_of::<Slot>()
            + self.xrefs.as_ref().map_or(0, XrefIndex::heap_bytes)
            + self.fw.heap_bytes()
    }
}

/// The winners list points into the definitions; a miss is a bug of this
/// crate.
#[cold]
#[inline(never)]
#[allow(
    clippy::panic,
    reason = "a winner outside the definitions breaks an invariant of this crate"
)]
fn unreachable_class() -> &'static ClassDef {
    panic!("a class id points outside the class definitions")
}

/// The package part of class descriptor `desc` (`Lfoo/Bar;` -> `Lfoo`; the empty string for `LBar;`).
fn package(desc: &str) -> &str {
    desc.rfind('/').map_or("", |i| desc.get(..i).unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_program_knows_object_and_throwable() {
        let p = Program::new();
        let s = p.symbols();
        assert_eq!(p.object_type(), TypeId(0));
        assert_eq!(s.lookup_type(OBJECT), Some(p.object_type()));
        assert_eq!(s.lookup_type(THROWABLE), Some(p.throwable_type()));
        assert_ne!(p.object_type(), p.throwable_type());
        assert!(s.is_class(p.throwable_type()));
        assert_eq!((s.type_count(), s.string_count()), (2, 2));
        // Neither is defined: they are named, not loaded.
        assert!(!p.is_defined(p.throwable_type()));
    }

    #[test]
    fn program_instance_ids_are_monotonic_and_unique() {
        let p1 = Program::new();
        let p2 = Program::new();
        assert!(p1.instance_id() > 0);
        assert!(p2.instance_id() > p1.instance_id());
    }

    #[test]
    fn a_method_definition_gives_back_its_encoded_method() {
        let def = MethodDef {
            id: MethodId(7),
            idx: MethodIdx(3),
            access: AccessFlags(0x1),
            is_direct: false,
            index_in_class_data: 2,
            code: Some(Offset(0x400)),
        };
        assert_eq!(
            def.encoded(),
            EncodedMethod {
                method_idx: MethodIdx(3),
                access: AccessFlags(0x1),
                code_off: Some(Offset(0x400)),
            }
        );
    }
}
