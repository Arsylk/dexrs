//! Fast Level-1 symbol, package, string, declaration-reference, hierarchy, call-graph,
//! Android-component, and outline index (`docs/DAEMON.md` §3.5).
//!
//! Built in parallel immediately after `Program::finish()` + `Program::build_xrefs()` so
//! interactive queries (`workspace/symbol`, `list_packages`, `list_classes`, `search_symbols`,
//! `search_strings`, `get_xrefs`, `get_call_graph`, `get_type_hierarchy`, `get_class_outline`,
//! `get_apk_info`) serve instantly without waiting for Level-2 planning or unit decompilation.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use dexrs_ast::AliasTable;
use dexrs_container::DexEntry;
use dexrs_decompile::UserRenames;
use dexrs_format::{AccessFlags, EncodedAnnotation, EncodedValue};
use dexrs_ir::{ConstValue, FieldTarget, Fuel, Op};
use dexrs_model::{
    Anomaly, ClassDef, ClassId, CodeUnit, DexMap, FieldId, InvokeKind, MethodId, Program,
    ProgramValue, Site, StringId, Symbols, TypeId,
};
use rayon::prelude::*;

use crate::filter::{AllowedClassBitSet, CompiledFilter, PackageRegex};

/// Maximum annotation recursion depth while indexing declaration references.
const MAX_ANN_DEPTH: u32 = 32;

/// Maximum concatenated byte length of a `dalvik.annotation.Signature` string.
const MAX_SIG_TEXT: usize = 0xFFFF;

/// Maximum nesting depth while parsing a JVM generic signature.
const MAX_SIG_DEPTH: u32 = 64;

/// Descriptor of Kotlin's `@Metadata` annotation.
const KOTLIN_METADATA_DESC: &str = "Lkotlin/Metadata;";

/// Descriptor of Dalvik's generic `Signature` system annotation.
const DALVIK_SIGNATURE_DESC: &str = "Ldalvik/annotation/Signature;";

/// Descriptor of `android.app.Activity`.
const ANDROID_ACTIVITY: &str = "Landroid/app/Activity;";
/// Descriptor of `android.app.Service`.
const ANDROID_SERVICE: &str = "Landroid/app/Service;";
/// Descriptor of `android.content.BroadcastReceiver`.
const ANDROID_RECEIVER: &str = "Landroid/content/BroadcastReceiver;";
/// Descriptor of `android.content.ContentProvider`.
const ANDROID_PROVIDER: &str = "Landroid/content/ContentProvider;";
/// Descriptor of `android.app.Application`.
const ANDROID_APPLICATION: &str = "Landroid/app/Application;";

/// Summary of one DEX entry loaded into the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DexEntrySummary {
    /// Entry name (for example `classes.dex` or `classes2.dex`).
    pub name: Box<str>,
    /// Position in load order.
    pub index: usize,
    /// Section index inside a v041 container (`0` for plain DEX).
    pub section: usize,
    /// Total sections in the container (`1` for plain DEX).
    pub section_count: usize,
    /// Byte length of this logical DEX range.
    pub byte_len: usize,
    /// Whether ART loads this DEX entry at runtime.
    pub art_loadable: bool,
    /// Archive CRC-32 status, if loaded from an archive.
    pub crc_ok: Option<bool>,
    /// Central-directory index of an overlapping DEX entry, if any.
    pub overlaps: Option<usize>,
}

/// Summary of one archive entry inside an APK/AAB/JAR (such as `lib/arm64-v8a/libfoo.so`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    /// Archive path.
    pub name: Box<str>,
    /// Compressed byte size.
    pub compressed_size: u64,
    /// Uncompressed byte size.
    pub uncompressed_size: u64,
    /// Whether this entry is a directory marker.
    pub is_dir: bool,
}

/// Generic paginated response slice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagedResult<T> {
    /// Items in this page.
    pub items: Vec<T>,
    /// Total number of matching items across all pages.
    pub total: usize,
    /// Opaque pagination cursor for the next page, or `None` if this is the last page.
    pub next_cursor: Option<String>,
}

/// Filter selecting which symbol kinds [`Level1Index::search_symbols`] returns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SymbolKindFilter {
    /// Classes, methods, and fields.
    #[default]
    All,
    /// Only classes.
    Class,
    /// Only methods.
    Method,
    /// Only fields.
    Field,
}

/// Concrete kind of a matched symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SymbolKind {
    /// A defined class.
    Class,
    /// A defined method.
    Method,
    /// A defined field.
    Field,
}

/// Program identifier of a matched symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SymbolId {
    /// Class identifier.
    Class(ClassId),
    /// Method identifier.
    Method(MethodId),
    /// Field identifier.
    Field(FieldId),
}

/// One ranked result from [`Level1Index::search_symbols`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolMatch {
    /// Kind of symbol.
    pub kind: SymbolKind,
    /// Program identifier.
    pub id: SymbolId,
    /// Declaring class identifier.
    pub class_id: ClassId,
    /// Simple symbol name (unrenamed DEX name).
    pub name: Box<str>,
    /// Printed name (equals `name` unless renamed in `AliasTable`).
    pub printed_name: Box<str>,
    /// Full DEX descriptor (`Lcom/a/B;`, `Lcom/a/B;->m(I)V`, `Lcom/a/B;->f:I`).
    pub descriptor: Box<str>,
    /// Enclosing class dotted name or package.
    pub container: Box<str>,
    /// Match rank tier (`0` = exact, `1` = prefix, `2` = camelCase, `3` = simple substring,
    /// `4` = descriptor/qualified substring).
    pub rank: u8,
}

/// Aggregated package statistics returned by [`Level1Index::list_packages`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageSummary {
    /// Dotted package name (`""` for the default/root package).
    pub name: Box<str>,
    /// Number of defined classes in this package (or subtree when rolled up by `depth`).
    pub class_count: u32,
    /// Number of defined classes carrying `@kotlin.Metadata`.
    pub kotlin_count: u32,
    /// Total number of defined methods across those classes.
    pub method_count: u32,
}

/// Tree-picker package entry returned by [`Level1Index::list_packages_tree`], carrying both
/// total and visible class counts plus exclusion status under the active package filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageTreeEntry {
    /// Dotted package name (`""` for the default/root package).
    pub name: Box<str>,
    /// Total defined classes in this package (or subtree when rolled up by `depth`).
    pub class_count: u32,
    /// Visible (unexcluded) classes in this package/subtree under the active filter.
    pub visible_class_count: u32,
    /// Number of defined classes carrying `@kotlin.Metadata`.
    pub kotlin_count: u32,
    /// Total number of defined methods across those classes.
    pub method_count: u32,
    /// `true` when every class in this package/subtree is excluded by the active filter.
    pub excluded: bool,
    /// `true` when some (but not all) subpackages/classes are excluded by the active filter.
    pub partially_excluded: bool,
}

/// Filter parameters for [`Level1Index::list_classes`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassFilter {
    /// Restrict to classes in this exact package or its subpackages.
    pub package: Option<String>,
    /// Case-insensitive substring or camelCase match against class name/descriptor.
    pub query: Option<String>,
    /// Restrict to subclasses of this type (DEX descriptor or dotted name).
    pub superclass: Option<String>,
    /// Restrict to implementers/subtypes of this interface (DEX descriptor or dotted name).
    pub implements: Option<String>,
    /// Filter by presence of `@kotlin.Metadata`.
    pub has_kotlin: Option<bool>,
    /// Filter by whether the class declares any `ACC_NATIVE` method.
    pub is_native: Option<bool>,
}

/// Compact class summary returned by [`Level1Index::list_classes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassSummary {
    /// Class identifier.
    pub class_id: ClassId,
    /// Type identifier.
    pub type_id: TypeId,
    /// DEX type descriptor (`Lcom/example/Foo;`).
    pub descriptor: Box<str>,
    /// Dotted binary/printed name.
    pub printed_name: Box<str>,
    /// Dotted package name (`""` for default package).
    pub package: Box<str>,
    /// Access flags.
    pub access: AccessFlags,
    /// Number of defined methods.
    pub method_count: u32,
    /// Number of defined fields.
    pub field_count: u32,
    /// Whether the class carries `@kotlin.Metadata`.
    pub has_kotlin: bool,
    /// Whether the class declares at least one `ACC_NATIVE` method.
    pub has_native: bool,
}

/// Kind of non-bytecode declaration or signature reference to a type/member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeclRefKind {
    /// `class A extends Target`.
    Extends,
    /// `class A implements Target`.
    Implements,
    /// Field declaration type (`Target field;`).
    FieldType {
        /// Declaring field.
        field: FieldId,
    },
    /// Method parameter type.
    MethodParam {
        /// Declaring method.
        method: MethodId,
    },
    /// Method return type.
    MethodReturn {
        /// Declaring method.
        method: MethodId,
    },
    /// Annotation type or annotation element value on a class/field/method/parameter.
    Annotation {
        /// Optional method owning the annotation (if on a method or parameter).
        method: Option<MethodId>,
        /// Optional field owning the annotation (if on a field).
        field: Option<FieldId>,
    },
    /// Exception type caught by a `try`/`catch` handler in a method's `code_item`.
    CatchHandler {
        /// Method containing the `try`/`catch`.
        method: MethodId,
        /// Catch handler entry code unit.
        handler_addr: CodeUnit,
    },
}

/// One declaration or signature reverse reference entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeclRef {
    /// Class where the declaration or catch handler resides.
    pub from_class: ClassId,
    /// How the target is referenced.
    pub kind: DeclRefKind,
}

/// Target symbol queried by [`Level1Index::xrefs_to`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum XrefTarget {
    /// A type (class or array).
    Type(TypeId),
    /// A defined class.
    Class(ClassId),
    /// A field.
    Field(FieldId),
    /// A method.
    Method(MethodId),
    /// A string constant.
    String(StringId),
}

/// Source symbol queried by [`Level1Index::xrefs_from`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum XrefSource {
    /// Outgoing references from a class's declarations and methods.
    Class(ClassId),
    /// Outgoing references from a single method's signature, catch handlers, and bytecode.
    Method(MethodId),
}

/// Unified cross-reference entry merging bytecode sites (`Program::xrefs`) and declaration/
/// signature references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XrefEntry {
    /// Human-readable reference kind (`invoke-virtual`, `iget`, `iput`, `const-class`,
    /// `const-string`, `extends`, `implements`, `field_type`, `param_type`, `return_type`,
    /// `annotation`, `catch_handler`, `method_handle`, `override`, etc.).
    pub kind: Box<str>,
    /// Class making or holding the reference (when defined in the program).
    pub from_class: Option<ClassId>,
    /// Method making the reference, when inside a method body or signature.
    pub from_method: Option<MethodId>,
    /// Target descriptor (useful for `xrefs_from`).
    pub target_descriptor: Box<str>,
    /// Code-unit offset inside `from_method`, when applicable.
    pub at: Option<CodeUnit>,
}

/// Paginated cross-reference result reporting whether `Program::xrefs()` was truncated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XrefResult {
    /// Cross-reference entries in this page.
    pub items: Vec<XrefEntry>,
    /// Total matched entries across all pages.
    pub total: usize,
    /// Cursor for the next page, if any.
    pub next_cursor: Option<String>,
    /// `true` when `Anomaly::XrefsTruncated` occurred while building `Program::xrefs()`.
    pub truncated: bool,
}

/// Matching mode for [`Level1Index::search_strings`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StringMatchMode {
    /// Substring match.
    #[default]
    Contains,
    /// Prefix match.
    Prefix,
    /// Exact full-string match.
    Exact,
    /// Wildcard glob (`*` matches 0+ chars, `?` matches 1 char), linear-time DP with zero `ReDoS`.
    Glob,
    /// Bounded linear-time Thompson NFA regular expression (`<= 256 B`, `<= 512` states, zero `ReDoS`).
    Regex,
}

/// One bytecode `const-string` reference site for a matched string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringSite {
    /// Referencing method identifier.
    pub method: MethodId,
    /// Referencing method descriptor.
    pub method_descriptor: Box<str>,
    /// Instruction code-unit offset.
    pub at: CodeUnit,
}

/// One matched DEX pool string and its referencing bytecode sites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringMatch {
    /// String identifier in `Program::symbols()`.
    pub string_id: StringId,
    /// Decoded string value.
    pub value: String,
    /// Bytecode `const-string` sites referencing this string.
    pub sites: Vec<StringSite>,
}

/// Paginated result from [`Level1Index::search_strings`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringSearchResult {
    /// Matched strings in this page.
    pub items: Vec<StringMatch>,
    /// Total matched strings across all pages.
    pub total: usize,
    /// Cursor for the next page, if any.
    pub next_cursor: Option<String>,
    /// `true` when `Anomaly::XrefsTruncated` occurred so `sites` may be incomplete.
    pub truncated: bool,
}

/// Edge relationship in a type hierarchy walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HierarchyRelation {
    /// Direct superclass (`extends`).
    Extends,
    /// Direct superinterface (`implements`).
    Implements,
}

/// One node visited during [`Level1Index::supertypes`] or [`Level1Index::subtypes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HierarchyNode {
    /// Visited type identifier.
    pub ty: TypeId,
    /// Defined class identifier if the type is defined in the DEX program.
    pub class_id: Option<ClassId>,
    /// DEX descriptor.
    pub descriptor: Box<str>,
    /// Hop distance from the starting type (`>= 1`).
    pub depth: usize,
    /// Parent/origin type along the walk.
    pub via: TypeId,
    /// Relationship (`Extends` or `Implements`).
    pub relation: HierarchyRelation,
}

/// Direction for [`Level1Index::call_graph`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CallGraphDirection {
    /// Incoming callers only.
    Callers,
    /// Outgoing callees only.
    Callees,
    /// Both incoming callers and outgoing callees.
    #[default]
    Both,
}

/// One method vertex in a [`CallGraph`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallGraphNode {
    /// Method identifier.
    pub method: MethodId,
    /// Method descriptor (`Lcom/a/B;->m()V`).
    pub descriptor: Box<str>,
    /// Hop distance from the root method.
    pub depth: usize,
}

/// One directed call edge in a [`CallGraph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CallGraphEdge {
    /// Calling method.
    pub caller: MethodId,
    /// Called method.
    pub callee: MethodId,
    /// Instruction code-unit offset inside `caller`.
    pub at: CodeUnit,
    /// Invoke instruction kind.
    pub kind: InvokeKind,
}

/// Bounded cycle-safe N-hop call graph returned by [`Level1Index::call_graph`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallGraph {
    /// Starting method.
    pub root: MethodId,
    /// Visited method nodes (always includes `root` unless `max_nodes == 0`).
    pub nodes: Vec<CallGraphNode>,
    /// Directed edges connecting visited nodes.
    pub edges: Vec<CallGraphEdge>,
    /// Whether traversal stopped because `max_nodes` was reached.
    pub truncated: bool,
    /// Whether traversal stopped early due to the cancellation token.
    pub cancelled: bool,
}

/// Standard Android framework component category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AndroidComponentKind {
    /// Subclass of `android.app.Activity`.
    Activity,
    /// Subclass of `android.app.Service`.
    Service,
    /// Subclass of `android.content.BroadcastReceiver`.
    BroadcastReceiver,
    /// Subclass of `android.content.ContentProvider`.
    ContentProvider,
    /// Subclass of `android.app.Application`.
    Application,
}

impl AndroidComponentKind {
    /// Wire name of this component kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::Service => "service",
            Self::BroadcastReceiver => "broadcast_receiver",
            Self::ContentProvider => "content_provider",
            Self::Application => "application",
        }
    }
}

/// Discovered Android component class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AndroidComponent {
    /// Component class identifier.
    pub class_id: ClassId,
    /// DEX class descriptor.
    pub descriptor: Box<str>,
    /// Component category.
    pub kind: AndroidComponentKind,
}

/// Field entry inside a [`ClassOutline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldOutline {
    /// Field identifier.
    pub id: FieldId,
    /// Simple field name.
    pub name: Box<str>,
    /// Field type descriptor.
    pub ty_descriptor: Box<str>,
    /// Full DEX field descriptor.
    pub descriptor: Box<str>,
    /// Access flags.
    pub access: AccessFlags,
    /// Formatted static constant initializer, when present.
    pub constant_value: Option<Box<str>>,
}

/// Method entry inside a [`ClassOutline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodOutline {
    /// Method identifier.
    pub id: MethodId,
    /// Simple method name.
    pub name: Box<str>,
    /// Full DEX method descriptor (`Lcom/a/B;->m(I)V`).
    pub descriptor: Box<str>,
    /// Prototype descriptor (`(I)V`).
    pub proto_descriptor: Box<str>,
    /// Access flags.
    pub access: AccessFlags,
    /// Whether this method has bytecode.
    pub has_code: bool,
    /// Number of 16-bit code units in the method body (`0` if no code).
    pub insn_units: u32,
    /// Declared checked exception descriptors (`dalvik.annotation.Throws`).
    pub throws: Vec<Box<str>>,
    /// Declared parameter names (`dalvik.annotation.MethodParameters`), if present.
    pub param_names: Vec<Option<Box<str>>>,
}

/// Complete Level-1 structural outline of one defined class (`get_class_outline`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassOutline {
    /// Class identifier.
    pub class_id: ClassId,
    /// Type identifier.
    pub type_id: TypeId,
    /// DEX descriptor (`Lcom/example/Foo;`).
    pub descriptor: Box<str>,
    /// Dotted binary name (`com.example.Foo`).
    pub java_name: Box<str>,
    /// Access flags.
    pub access: AccessFlags,
    /// Superclass descriptor, if any.
    pub superclass: Option<Box<str>>,
    /// Implemented interface descriptors.
    pub interfaces: Vec<Box<str>>,
    /// Recorded source file name, if any.
    pub source_file: Option<Box<str>>,
    /// Whether the class carries `@kotlin.Metadata`.
    pub has_kotlin: bool,
    /// Class-level annotation type descriptors.
    pub annotations: Vec<Box<str>>,
    /// Defined fields in DEX order.
    pub fields: Vec<FieldOutline>,
    /// Defined methods in DEX order.
    pub methods: Vec<MethodOutline>,
}

/// Compact internal row for one defined class.
struct ClassIndexRow {
    class_id: ClassId,
    type_id: TypeId,
    descriptor: Box<str>,
    descriptor_lower: Box<str>,
    simple_name: Box<str>,
    simple_lower: Box<str>,
    package: Box<str>,
    access: AccessFlags,
    method_count: u32,
    field_count: u32,
    has_kotlin: bool,
    has_native: bool,
    /// Lowercased first ASCII byte of `simple_name` (`0` if empty or non-ASCII).
    simple_first_lower: u8,
    /// Whether `descriptor` is pure ASCII (guarantees `simple_lower` is a substring of
    /// `descriptor_lower` and enables zero-allocation ASCII matching).
    is_ascii: bool,
}

/// Compact internal row for one defined method.
struct MethodIndexRow {
    method_id: MethodId,
    class_id: ClassId,
    name: Box<str>,
    name_lower: Box<str>,
    descriptor: Box<str>,
    descriptor_lower: Box<str>,
    container: Box<str>,
    /// Lowercased first ASCII byte of `name` (`0` if empty or non-ASCII).
    name_first_lower: u8,
    /// Whether `descriptor` is pure ASCII.
    is_ascii: bool,
}

/// Compact internal row for one defined field.
struct FieldIndexRow {
    field_id: FieldId,
    class_id: ClassId,
    name: Box<str>,
    name_lower: Box<str>,
    descriptor: Box<str>,
    descriptor_lower: Box<str>,
    container: Box<str>,
    /// Lowercased first ASCII byte of `name` (`0` if empty or non-ASCII).
    name_first_lower: u8,
    /// Whether `descriptor` is pure ASCII.
    is_ascii: bool,
}

/// Lightweight match handle produced during symbol scanning before top-K selection and
/// materialization of the requested page (`SymbolMatch`).
#[derive(Clone, Copy)]
struct RawSymbolMatch {
    rank: u8,
    kind: SymbolKind,
    printed_len: u32,
    row_idx: u32,
}

/// Minimum row count before `search_symbols` splits scans across Rayon chunks.
const PAR_SYMBOL_SCAN_THRESHOLD: usize = 16_384;

/// Chunk size for parallel read-only symbol scanning.
const PAR_SYMBOL_SCAN_CHUNK: usize = 4_096;

/// Per-class parallel extraction scratch output.
struct PerClassExtract {
    class_row: ClassIndexRow,
    class_desc_mask: u64,
    methods: Vec<MethodIndexRow>,
    method_desc_masks: Vec<u64>,
    fields: Vec<FieldIndexRow>,
    field_desc_masks: Vec<u64>,
    native_methods: Vec<MethodId>,
    component: Option<AndroidComponent>,
    type_refs: Vec<(TypeId, DeclRef)>,
    field_refs: Vec<(FieldId, DeclRef)>,
    method_refs: Vec<(MethodId, DeclRef)>,
}

/// Memoized per-method outgoing call list.
type CalleeList = Arc<[(CodeUnit, MethodId, InvokeKind)]>;

/// Fast Level-1 index built in parallel over a finished [`Program`].
pub struct Level1Index {
    dex_entries: Vec<DexEntrySummary>,
    archive_entries: Vec<ArchiveEntry>,
    classes: Vec<ClassIndexRow>,
    class_desc_masks: Vec<u64>,
    methods: Vec<MethodIndexRow>,
    method_desc_masks: Vec<u64>,
    fields: Vec<FieldIndexRow>,
    field_desc_masks: Vec<u64>,
    packages: Vec<PackageSummary>,
    decl_refs_to_type: HashMap<TypeId, Vec<DeclRef>>,
    decl_refs_to_field: HashMap<FieldId, Vec<DeclRef>>,
    decl_refs_to_method: HashMap<MethodId, Vec<DeclRef>>,
    array_types_by_element: HashMap<TypeId, Vec<TypeId>>,
    inherited_methods_by_type: HashMap<TypeId, Vec<MethodId>>,
    inherited_fields_by_type: HashMap<TypeId, Vec<FieldId>>,
    android_components: Vec<AndroidComponent>,
    native_methods: Vec<MethodId>,
    callees_cache: RwLock<HashMap<MethodId, CalleeList>>,
}

impl std::fmt::Debug for Level1Index {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Level1Index")
            .field("dex_entries", &self.dex_entries.len())
            .field("archive_entries", &self.archive_entries.len())
            .field("classes", &self.classes.len())
            .field("methods", &self.methods.len())
            .field("fields", &self.fields.len())
            .field("packages", &self.packages.len())
            .field("android_components", &self.android_components.len())
            .field("native_methods", &self.native_methods.len())
            .finish_non_exhaustive()
    }
}

impl Level1Index {
    /// Builds the Level-1 index in parallel from a finished [`Program`] and its loaded
    /// [`DexEntry`] list (plus optional APK [`ArchiveEntry`] inventory).
    #[must_use]
    pub fn build(
        program: &Program<'_>,
        dex_entries: &[DexEntry<'_>],
        archive_entries: Vec<ArchiveEntry>,
    ) -> Self {
        let dex_summaries: Vec<DexEntrySummary> = dex_entries
            .iter()
            .map(|e| DexEntrySummary {
                name: e.name().into(),
                index: e.index(),
                section: e.section(),
                section_count: e.section_count(),
                byte_len: e.range().len(),
                art_loadable: e.is_art_loadable(),
                crc_ok: e.crc_ok(),
                overlaps: e.overlaps(),
            })
            .collect();

        let symbols = program.symbols();
        let kotlin_meta_ty = symbols.lookup_type(KOTLIN_METADATA_DESC);
        let sig_ann_ty = symbols.lookup_type(DALVIK_SIGNATURE_DESC);
        let component_bases = ComponentBases::lookup(symbols);

        let all_classes: Vec<&ClassDef> = program.classes().collect();
        let extracted: Vec<PerClassExtract> = all_classes
            .par_iter()
            .map(|def| extract_class(program, def, kotlin_meta_ty, sig_ann_ty, &component_bases))
            .collect();

        let mut classes = Vec::with_capacity(extracted.len());
        let mut class_desc_masks = Vec::with_capacity(extracted.len());
        let mut methods = Vec::new();
        let mut method_desc_masks = Vec::new();
        let mut fields = Vec::new();
        let mut field_desc_masks = Vec::new();
        let mut native_methods = Vec::new();
        let mut android_components = Vec::new();
        let mut pkg_map: BTreeMap<Box<str>, (u32, u32, u32)> = BTreeMap::new();
        let mut decl_refs_to_type: HashMap<TypeId, Vec<DeclRef>> = HashMap::new();
        let mut decl_refs_to_field: HashMap<FieldId, Vec<DeclRef>> = HashMap::new();
        let mut decl_refs_to_method: HashMap<MethodId, Vec<DeclRef>> = HashMap::new();

        for item in extracted {
            let entry = pkg_map
                .entry(item.class_row.package.clone())
                .or_insert((0, 0, 0));
            entry.0 = entry.0.saturating_add(1);
            if item.class_row.has_kotlin {
                entry.1 = entry.1.saturating_add(1);
            }
            entry.2 = entry.2.saturating_add(item.class_row.method_count);

            classes.push(item.class_row);
            class_desc_masks.push(item.class_desc_mask);
            methods.extend(item.methods);
            method_desc_masks.extend(item.method_desc_masks);
            fields.extend(item.fields);
            field_desc_masks.extend(item.field_desc_masks);
            native_methods.extend(item.native_methods);
            if let Some(comp) = item.component {
                android_components.push(comp);
            }
            for (ty, r) in item.type_refs {
                decl_refs_to_type.entry(ty).or_default().push(r);
            }
            for (fid, r) in item.field_refs {
                decl_refs_to_field.entry(fid).or_default().push(r);
            }
            for (mid, r) in item.method_refs {
                decl_refs_to_method.entry(mid).or_default().push(r);
            }
        }

        let packages: Vec<PackageSummary> = pkg_map
            .into_iter()
            .map(
                |(name, (class_count, kotlin_count, method_count))| PackageSummary {
                    name,
                    class_count,
                    kotlin_count,
                    method_count,
                },
            )
            .collect();

        for refs in decl_refs_to_type.values_mut() {
            refs.sort_unstable();
            refs.dedup();
        }
        for refs in decl_refs_to_field.values_mut() {
            refs.sort_unstable();
            refs.dedup();
        }
        for refs in decl_refs_to_method.values_mut() {
            refs.sort_unstable();
            refs.dedup();
        }

        // Pre-index array types by their element class type (`[LFoo;`, `[[LFoo;` -> `LFoo;`)
        // so class renames invalidate array-typed bytecode xrefs without scanning all types.
        let mut array_types_by_element: HashMap<TypeId, Vec<TypeId>> = HashMap::new();
        for arr_ty in symbols.type_ids() {
            if let Some(elem) = symbols.element_type(arr_ty) {
                if elem != arr_ty && symbols.is_class(elem) {
                    array_types_by_element.entry(elem).or_default().push(arr_ty);
                }
            }
        }

        // Pre-index inherited/non-declared MethodIds and FieldIds whose owner class is a defined
        // program class so renaming `Sub` invalidates `Sub.inheritedMethod()` / `Sub.INHERITED_F`.
        let mut inherited_methods_by_type: HashMap<TypeId, Vec<MethodId>> = HashMap::new();
        for mid in symbols.method_ids() {
            if let Some(sym) = symbols.get_method(mid) {
                if program.class_id(sym.class).is_some()
                    && program
                        .method_def(mid)
                        .is_none_or(|(cd, _)| cd.ty != sym.class)
                {
                    inherited_methods_by_type
                        .entry(sym.class)
                        .or_default()
                        .push(mid);
                }
            }
        }
        let mut inherited_fields_by_type: HashMap<TypeId, Vec<FieldId>> = HashMap::new();
        for fid in symbols.field_ids() {
            if let Some(sym) = symbols.get_field(fid) {
                if program.class_id(sym.class).is_some()
                    && program
                        .field_def(fid)
                        .is_none_or(|(cd, _)| cd.ty != sym.class)
                {
                    inherited_fields_by_type
                        .entry(sym.class)
                        .or_default()
                        .push(fid);
                }
            }
        }

        Self {
            dex_entries: dex_summaries,
            archive_entries,
            classes,
            class_desc_masks,
            methods,
            method_desc_masks,
            fields,
            field_desc_masks,
            packages,
            decl_refs_to_type,
            decl_refs_to_field,
            decl_refs_to_method,
            array_types_by_element,
            inherited_methods_by_type,
            inherited_fields_by_type,
            android_components,
            native_methods,
            callees_cache: RwLock::new(HashMap::new()),
        }
    }

    /// Loaded DEX entry summaries in load order.
    #[must_use]
    pub fn dex_entries(&self) -> &[DexEntrySummary] {
        &self.dex_entries
    }

    /// Optional APK/ZIP archive inventory entries.
    #[must_use]
    pub fn archive_entries(&self) -> &[ArchiveEntry] {
        &self.archive_entries
    }

    /// Discovered Android framework component classes.
    #[must_use]
    pub fn android_components(&self) -> &[AndroidComponent] {
        &self.android_components
    }

    /// All `ACC_NATIVE` JNI methods defined in the program.
    #[must_use]
    pub fn native_methods(&self) -> &[MethodId] {
        &self.native_methods
    }

    /// Builds a dense [`AllowedClassBitSet`] indexed by [`ClassId::index`] from `filter`.
    ///
    /// Regexes are evaluated at most once per distinct package name.
    #[must_use]
    pub fn build_allowed_bitset(&self, filter: &CompiledFilter) -> AllowedClassBitSet {
        let id_space = self
            .classes
            .iter()
            .map(|c| c.class_id.index())
            .max()
            .map_or(0, |m| m.saturating_add(1));
        AllowedClassBitSet::build_from_indexed(
            filter,
            id_space,
            self.classes
                .iter()
                .map(|c| (c.class_id.index(), c.package.as_ref())),
        )
    }

    /// Returns `true` if any defined class in the program has original simple name `name`.
    #[must_use]
    pub(crate) fn has_class_simple_name(&self, name: &str) -> bool {
        let first = first_ascii_lower(name);
        let len = name.len();
        self.classes.iter().any(|row| {
            row.simple_first_lower == first
                && row.simple_name.len() == len
                && row.simple_name.as_ref() == name
        })
    }

    /// Returns `true` if any defined class's dotted package equals `qualified` or is a
    /// subpackage of `qualified` (`qualified.*`).
    #[must_use]
    pub(crate) fn has_package_prefix(&self, qualified: &str) -> bool {
        self.packages
            .iter()
            .any(|pkg| package_matches(&pkg.name, qualified))
    }

    /// Direct declaration and signature references targeting `ty`.
    #[must_use]
    pub fn decl_refs_to_type(&self, ty: TypeId) -> &[DeclRef] {
        self.decl_refs_to_type.get(&ty).map_or(&[], Vec::as_slice)
    }

    /// Direct declaration and annotation references targeting `fid`.
    #[must_use]
    pub fn decl_refs_to_field(&self, fid: FieldId) -> &[DeclRef] {
        self.decl_refs_to_field.get(&fid).map_or(&[], Vec::as_slice)
    }

    /// Direct declaration and annotation references targeting `mid`.
    #[must_use]
    pub fn decl_refs_to_method(&self, mid: MethodId) -> &[DeclRef] {
        self.decl_refs_to_method
            .get(&mid)
            .map_or(&[], Vec::as_slice)
    }

    /// Interned array types (`[L...;`, `[[L...;`, ...) whose element class type is `elem`.
    #[must_use]
    pub fn array_types_of(&self, elem: TypeId) -> &[TypeId] {
        self.array_types_by_element
            .get(&elem)
            .map_or(&[], Vec::as_slice)
    }

    /// Inherited (non-declared) method references whose nominal receiver/owner class is `ty`.
    #[must_use]
    pub fn inherited_methods_on_type(&self, ty: TypeId) -> &[MethodId] {
        self.inherited_methods_by_type
            .get(&ty)
            .map_or(&[], Vec::as_slice)
    }

    /// Inherited (non-declared) field references whose nominal owner class is `ty`.
    #[must_use]
    pub fn inherited_fields_on_type(&self, ty: TypeId) -> &[FieldId] {
        self.inherited_fields_by_type
            .get(&ty)
            .map_or(&[], Vec::as_slice)
    }

    fn collect_type_xrefs_to(&self, program: &Program<'_>, ty: TypeId, items: &mut Vec<XrefEntry>) {
        let target_desc: Box<str> = program.symbols().type_desc(ty).into();
        for site in program
            .xrefs_to_type(ty)
            .iter()
            .filter(|s| is_winning_site(program, s))
        {
            items.push(site_to_xref(program, site, target_desc.clone()));
        }
        for dref in self.decl_refs_to_type(ty) {
            items.push(decl_ref_to_xref(dref, target_desc.clone()));
        }
    }

    /// Resolves either a DEX class descriptor (`Lcom/foo/Bar;`) or dotted class name
    /// (`com.foo.Bar`) to its [`TypeId`].
    #[must_use]
    pub fn resolve_type(&self, program: &Program<'_>, name: &str) -> Option<TypeId> {
        let symbols = program.symbols();
        if let Some(ty) = symbols.lookup_type(name) {
            return Some(ty);
        }
        let desc = dotted_to_descriptor(name);
        symbols.lookup_type(&desc)
    }

    /// Resolves either a DEX class descriptor (`Lcom/foo/Bar;`) or dotted class name
    /// (`com.foo.Bar`) to its defined [`ClassId`].
    #[must_use]
    pub fn resolve_class(&self, program: &Program<'_>, name: &str) -> Option<ClassId> {
        let ty = self.resolve_type(program, name)?;
        program.class_id(ty)
    }

    /// Searches defined classes, methods, and fields with prefix > camelCase > substring ranking.
    ///
    /// When `aliases` is supplied, matches against both original DEX names and renamed aliases.
    #[must_use]
    pub fn search_symbols(
        &self,
        query: &str,
        kind: SymbolKindFilter,
        aliases: Option<&AliasTable>,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<SymbolMatch> {
        self.search_symbols_with_renames(query, kind, aliases, None, limit, cursor)
    }

    /// Searches defined classes, methods, and fields, optionally overlaying Level-1
    /// [`UserRenames`] on top of (or in place of) `aliases` so analyst renames are immediately
    /// searchable before Level-2 planning completes.
    #[must_use]
    pub(crate) fn search_symbols_with_renames(
        &self,
        query: &str,
        kind: SymbolKindFilter,
        aliases: Option<&AliasTable>,
        user_renames: Option<&UserRenames>,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<SymbolMatch> {
        self.search_symbols_with_renames_filtered(
            query,
            kind,
            aliases,
            user_renames,
            None,
            limit,
            cursor,
        )
    }

    /// Like [`Self::search_symbols_with_renames`], restricting results to classes allowed by
    /// `allowed` when present and filtered.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn search_symbols_with_renames_filtered(
        &self,
        query: &str,
        kind: SymbolKindFilter,
        aliases: Option<&AliasTable>,
        user_renames: Option<&UserRenames>,
        allowed: Option<&AllowedClassBitSet>,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<SymbolMatch> {
        let allowed = allowed.filter(|b| !b.is_unfiltered());
        let sq = SearchQuery::new(query.trim());
        let active_aliases = aliases.filter(|a| !a.is_empty());
        let class_aliases = active_aliases.filter(|a| a.classes().next().is_some());
        let method_aliases = active_aliases.filter(|a| a.methods().next().is_some());
        let field_aliases = active_aliases.filter(|a| a.fields().next().is_some());
        let class_ur = user_renames.filter(|u| !u.classes.is_empty());
        let method_ur = user_renames.filter(|u| !u.methods.is_empty());
        let field_ur = user_renames.filter(|u| !u.fields.is_empty());

        let mut raw_matches: Vec<RawSymbolMatch> = Vec::new();

        if matches!(kind, SymbolKindFilter::All | SymbolKindFilter::Class) {
            self.scan_class_symbols(&sq, class_aliases, class_ur, allowed, &mut raw_matches);
        }
        if matches!(kind, SymbolKindFilter::All | SymbolKindFilter::Method) {
            self.scan_method_symbols(&sq, method_aliases, method_ur, allowed, &mut raw_matches);
        }
        if matches!(kind, SymbolKindFilter::All | SymbolKindFilter::Field) {
            self.scan_field_symbols(&sq, field_aliases, field_ur, allowed, &mut raw_matches);
        }

        let total = raw_matches.len();
        let offset = cursor
            .and_then(|c| c.parse::<usize>().ok())
            .unwrap_or(0)
            .min(total);
        let page_size = if limit == 0 { total } else { limit };
        let end = offset.saturating_add(page_size).min(total);

        if offset >= end {
            return PagedResult {
                items: Vec::new(),
                total,
                next_cursor: None,
            };
        }

        let cmp = |a: &RawSymbolMatch, b: &RawSymbolMatch| {
            a.rank
                .cmp(&b.rank)
                .then_with(|| a.printed_len.cmp(&b.printed_len))
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| {
                    self.row_descriptor(a.kind, a.row_idx)
                        .cmp(self.row_descriptor(b.kind, b.row_idx))
                })
                .then_with(|| a.row_idx.cmp(&b.row_idx))
        };

        if end < total {
            raw_matches.select_nth_unstable_by(end - 1, cmp);
            if let Some(prefix) = raw_matches.get_mut(..end) {
                prefix.sort_unstable_by(cmp);
            }
        } else {
            raw_matches.sort_unstable_by(cmp);
        }

        let page_slice = raw_matches.get(offset..end).unwrap_or(&[]);
        let mut items = Vec::with_capacity(page_slice.len());
        for m in page_slice {
            if let Some(sym) =
                self.materialize_symbol_match(*m, active_aliases, class_ur, method_ur, field_ur)
            {
                items.push(sym);
            }
        }

        let next_cursor = (end < total).then(|| end.to_string());
        PagedResult {
            items,
            total,
            next_cursor,
        }
    }

    #[inline]
    fn row_descriptor(&self, kind: SymbolKind, row_idx: u32) -> &str {
        let idx = row_idx as usize;
        match kind {
            SymbolKind::Class => self.classes.get(idx).map_or("", |r| r.descriptor.as_ref()),
            SymbolKind::Method => self.methods.get(idx).map_or("", |r| r.descriptor.as_ref()),
            SymbolKind::Field => self.fields.get(idx).map_or("", |r| r.descriptor.as_ref()),
        }
    }

    #[inline]
    fn class_printed<'a>(
        row: &'a ClassIndexRow,
        aliases: Option<&'a AliasTable>,
        class_ur: Option<&'a UserRenames>,
    ) -> &'a str {
        if let Some(ur) = class_ur {
            if let Some(name) = ur.classes.get(&row.class_id) {
                return name.as_ref();
            }
        }
        aliases
            .and_then(|a| a.class(row.type_id))
            .map_or(row.simple_name.as_ref(), |ca| ca.simple.as_ref())
    }

    #[inline]
    fn method_printed<'a>(
        row: &'a MethodIndexRow,
        aliases: Option<&'a AliasTable>,
        method_ur: Option<&'a UserRenames>,
    ) -> &'a str {
        if let Some(ur) = method_ur {
            if let Some(name) = ur.methods.get(&row.method_id) {
                return name.as_ref();
            }
        }
        aliases
            .and_then(|a| a.method(row.method_id))
            .map_or(row.name.as_ref(), |ma| ma.name.as_ref())
    }

    #[inline]
    fn field_printed<'a>(
        row: &'a FieldIndexRow,
        aliases: Option<&'a AliasTable>,
        field_ur: Option<&'a UserRenames>,
    ) -> &'a str {
        if let Some(ur) = field_ur {
            if let Some(name) = ur.fields.get(&row.field_id) {
                return name.as_ref();
            }
        }
        aliases
            .and_then(|a| a.field(row.field_id))
            .map_or(row.name.as_ref(), |fa| fa.name.as_ref())
    }

    fn materialize_symbol_match(
        &self,
        m: RawSymbolMatch,
        aliases: Option<&AliasTable>,
        class_ur: Option<&UserRenames>,
        method_ur: Option<&UserRenames>,
        field_ur: Option<&UserRenames>,
    ) -> Option<SymbolMatch> {
        let idx = m.row_idx as usize;
        match m.kind {
            SymbolKind::Class => {
                let row = self.classes.get(idx)?;
                let printed = Self::class_printed(row, aliases, class_ur);
                Some(SymbolMatch {
                    kind: SymbolKind::Class,
                    id: SymbolId::Class(row.class_id),
                    class_id: row.class_id,
                    name: row.simple_name.clone(),
                    printed_name: printed.into(),
                    descriptor: row.descriptor.clone(),
                    container: row.package.clone(),
                    rank: m.rank,
                })
            }
            SymbolKind::Method => {
                let row = self.methods.get(idx)?;
                let printed = Self::method_printed(row, aliases, method_ur);
                Some(SymbolMatch {
                    kind: SymbolKind::Method,
                    id: SymbolId::Method(row.method_id),
                    class_id: row.class_id,
                    name: row.name.clone(),
                    printed_name: printed.into(),
                    descriptor: row.descriptor.clone(),
                    container: row.container.clone(),
                    rank: m.rank,
                })
            }
            SymbolKind::Field => {
                let row = self.fields.get(idx)?;
                let printed = Self::field_printed(row, aliases, field_ur);
                Some(SymbolMatch {
                    kind: SymbolKind::Field,
                    id: SymbolId::Field(row.field_id),
                    class_id: row.class_id,
                    name: row.name.clone(),
                    printed_name: printed.into(),
                    descriptor: row.descriptor.clone(),
                    container: row.container.clone(),
                    rank: m.rank,
                })
            }
        }
    }

    fn scan_class_symbols(
        &self,
        sq: &SearchQuery<'_>,
        aliases: Option<&AliasTable>,
        class_ur: Option<&UserRenames>,
        allowed: Option<&AllowedClassBitSet>,
        out: &mut Vec<RawSymbolMatch>,
    ) {
        let q_mask = sq.query_mask;
        let scan_chunk =
            |base: usize, chunk: &[ClassIndexRow], masks: &[u64], buf: &mut Vec<RawSymbolMatch>| {
                if aliases.is_none() && class_ur.is_none() {
                    for (offset, &mask) in masks.iter().enumerate() {
                        if (mask & q_mask) != q_mask {
                            continue;
                        }
                        let Some(row) = chunk.get(offset) else {
                            continue;
                        };
                        if allowed.is_some_and(|b| !b.allows(row.class_id.index())) {
                            continue;
                        }
                        if let Some(rank) = match_unaliased_rank(
                            sq,
                            row.is_ascii,
                            row.simple_first_lower,
                            &row.simple_name,
                            &row.simple_lower,
                            &row.descriptor_lower,
                        ) {
                            buf.push(RawSymbolMatch {
                                rank,
                                kind: SymbolKind::Class,
                                printed_len: u32::try_from(row.simple_name.len())
                                    .unwrap_or(u32::MAX),
                                row_idx: u32::try_from(base + offset).unwrap_or(u32::MAX),
                            });
                        }
                    }
                } else {
                    for (offset, row) in chunk.iter().enumerate() {
                        if allowed.is_some_and(|b| !b.allows(row.class_id.index())) {
                            continue;
                        }
                        let printed = Self::class_printed(row, aliases, class_ur);
                        let rank = if printed == row.simple_name.as_ref() {
                            if masks
                                .get(offset)
                                .is_some_and(|&mask| (mask & q_mask) != q_mask)
                            {
                                continue;
                            }
                            match_unaliased_rank(
                                sq,
                                row.is_ascii,
                                row.simple_first_lower,
                                &row.simple_name,
                                &row.simple_lower,
                                &row.descriptor_lower,
                            )
                        } else {
                            match_aliased_rank(
                                sq,
                                &row.simple_name,
                                &row.simple_lower,
                                printed,
                                &row.descriptor_lower,
                            )
                        };
                        if let Some(rank) = rank {
                            buf.push(RawSymbolMatch {
                                rank,
                                kind: SymbolKind::Class,
                                printed_len: u32::try_from(printed.len()).unwrap_or(u32::MAX),
                                row_idx: u32::try_from(base + offset).unwrap_or(u32::MAX),
                            });
                        }
                    }
                }
            };

        if self.classes.len() >= PAR_SYMBOL_SCAN_THRESHOLD {
            let chunks: Vec<Vec<RawSymbolMatch>> = self
                .classes
                .par_chunks(PAR_SYMBOL_SCAN_CHUNK)
                .zip(self.class_desc_masks.par_chunks(PAR_SYMBOL_SCAN_CHUNK))
                .enumerate()
                .map(|(chunk_idx, (chunk, masks))| {
                    let mut local = Vec::new();
                    scan_chunk(chunk_idx * PAR_SYMBOL_SCAN_CHUNK, chunk, masks, &mut local);
                    local
                })
                .collect();
            for chunk in chunks {
                out.extend(chunk);
            }
        } else {
            scan_chunk(0, &self.classes, &self.class_desc_masks, out);
        }
    }

    fn scan_method_symbols(
        &self,
        sq: &SearchQuery<'_>,
        aliases: Option<&AliasTable>,
        method_ur: Option<&UserRenames>,
        allowed: Option<&AllowedClassBitSet>,
        out: &mut Vec<RawSymbolMatch>,
    ) {
        let q_mask = sq.query_mask;
        let scan_chunk = |base: usize,
                          chunk: &[MethodIndexRow],
                          masks: &[u64],
                          buf: &mut Vec<RawSymbolMatch>| {
            if aliases.is_none() && method_ur.is_none() {
                for (offset, &mask) in masks.iter().enumerate() {
                    if (mask & q_mask) != q_mask {
                        continue;
                    }
                    let Some(row) = chunk.get(offset) else {
                        continue;
                    };
                    if allowed.is_some_and(|b| !b.allows(row.class_id.index())) {
                        continue;
                    }
                    if let Some(rank) = match_unaliased_rank(
                        sq,
                        row.is_ascii,
                        row.name_first_lower,
                        &row.name,
                        &row.name_lower,
                        &row.descriptor_lower,
                    ) {
                        buf.push(RawSymbolMatch {
                            rank,
                            kind: SymbolKind::Method,
                            printed_len: u32::try_from(row.name.len()).unwrap_or(u32::MAX),
                            row_idx: u32::try_from(base + offset).unwrap_or(u32::MAX),
                        });
                    }
                }
            } else {
                for (offset, row) in chunk.iter().enumerate() {
                    if allowed.is_some_and(|b| !b.allows(row.class_id.index())) {
                        continue;
                    }
                    let printed = Self::method_printed(row, aliases, method_ur);
                    let rank = if printed == row.name.as_ref() {
                        if masks
                            .get(offset)
                            .is_some_and(|&mask| (mask & q_mask) != q_mask)
                        {
                            continue;
                        }
                        match_unaliased_rank(
                            sq,
                            row.is_ascii,
                            row.name_first_lower,
                            &row.name,
                            &row.name_lower,
                            &row.descriptor_lower,
                        )
                    } else {
                        match_aliased_rank(
                            sq,
                            &row.name,
                            &row.name_lower,
                            printed,
                            &row.descriptor_lower,
                        )
                    };
                    if let Some(rank) = rank {
                        buf.push(RawSymbolMatch {
                            rank,
                            kind: SymbolKind::Method,
                            printed_len: u32::try_from(printed.len()).unwrap_or(u32::MAX),
                            row_idx: u32::try_from(base + offset).unwrap_or(u32::MAX),
                        });
                    }
                }
            }
        };

        if self.methods.len() >= PAR_SYMBOL_SCAN_THRESHOLD {
            let chunks: Vec<Vec<RawSymbolMatch>> = self
                .methods
                .par_chunks(PAR_SYMBOL_SCAN_CHUNK)
                .zip(self.method_desc_masks.par_chunks(PAR_SYMBOL_SCAN_CHUNK))
                .enumerate()
                .map(|(chunk_idx, (chunk, masks))| {
                    let mut local = Vec::new();
                    scan_chunk(chunk_idx * PAR_SYMBOL_SCAN_CHUNK, chunk, masks, &mut local);
                    local
                })
                .collect();
            for chunk in chunks {
                out.extend(chunk);
            }
        } else {
            scan_chunk(0, &self.methods, &self.method_desc_masks, out);
        }
    }

    fn scan_field_symbols(
        &self,
        sq: &SearchQuery<'_>,
        aliases: Option<&AliasTable>,
        field_ur: Option<&UserRenames>,
        allowed: Option<&AllowedClassBitSet>,
        out: &mut Vec<RawSymbolMatch>,
    ) {
        let q_mask = sq.query_mask;
        let scan_chunk =
            |base: usize, chunk: &[FieldIndexRow], masks: &[u64], buf: &mut Vec<RawSymbolMatch>| {
                if aliases.is_none() && field_ur.is_none() {
                    for (offset, &mask) in masks.iter().enumerate() {
                        if (mask & q_mask) != q_mask {
                            continue;
                        }
                        let Some(row) = chunk.get(offset) else {
                            continue;
                        };
                        if allowed.is_some_and(|b| !b.allows(row.class_id.index())) {
                            continue;
                        }
                        if let Some(rank) = match_unaliased_rank(
                            sq,
                            row.is_ascii,
                            row.name_first_lower,
                            &row.name,
                            &row.name_lower,
                            &row.descriptor_lower,
                        ) {
                            buf.push(RawSymbolMatch {
                                rank,
                                kind: SymbolKind::Field,
                                printed_len: u32::try_from(row.name.len()).unwrap_or(u32::MAX),
                                row_idx: u32::try_from(base + offset).unwrap_or(u32::MAX),
                            });
                        }
                    }
                } else {
                    for (offset, row) in chunk.iter().enumerate() {
                        if allowed.is_some_and(|b| !b.allows(row.class_id.index())) {
                            continue;
                        }
                        let printed = Self::field_printed(row, aliases, field_ur);
                        let rank = if printed == row.name.as_ref() {
                            if masks
                                .get(offset)
                                .is_some_and(|&mask| (mask & q_mask) != q_mask)
                            {
                                continue;
                            }
                            match_unaliased_rank(
                                sq,
                                row.is_ascii,
                                row.name_first_lower,
                                &row.name,
                                &row.name_lower,
                                &row.descriptor_lower,
                            )
                        } else {
                            match_aliased_rank(
                                sq,
                                &row.name,
                                &row.name_lower,
                                printed,
                                &row.descriptor_lower,
                            )
                        };
                        if let Some(rank) = rank {
                            buf.push(RawSymbolMatch {
                                rank,
                                kind: SymbolKind::Field,
                                printed_len: u32::try_from(printed.len()).unwrap_or(u32::MAX),
                                row_idx: u32::try_from(base + offset).unwrap_or(u32::MAX),
                            });
                        }
                    }
                }
            };

        if self.fields.len() >= PAR_SYMBOL_SCAN_THRESHOLD {
            let chunks: Vec<Vec<RawSymbolMatch>> = self
                .fields
                .par_chunks(PAR_SYMBOL_SCAN_CHUNK)
                .zip(self.field_desc_masks.par_chunks(PAR_SYMBOL_SCAN_CHUNK))
                .enumerate()
                .map(|(chunk_idx, (chunk, masks))| {
                    let mut local = Vec::new();
                    scan_chunk(chunk_idx * PAR_SYMBOL_SCAN_CHUNK, chunk, masks, &mut local);
                    local
                })
                .collect();
            for chunk in chunks {
                out.extend(chunk);
            }
        } else {
            scan_chunk(0, &self.fields, &self.field_desc_masks, out);
        }
    }

    /// Lists defined classes matching `filter` with pagination.
    #[must_use]
    pub fn list_classes(
        &self,
        program: &Program<'_>,
        filter: &ClassFilter,
        aliases: Option<&AliasTable>,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<ClassSummary> {
        self.list_classes_filtered(program, filter, aliases, None, limit, cursor)
    }

    /// Lists defined classes matching `filter`, optionally restricted to classes allowed by
    /// `allowed`, with pagination.
    #[must_use]
    pub fn list_classes_filtered(
        &self,
        program: &Program<'_>,
        filter: &ClassFilter,
        aliases: Option<&AliasTable>,
        allowed: Option<&AllowedClassBitSet>,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<ClassSummary> {
        let allowed = allowed.filter(|b| !b.is_unfiltered());
        let super_ty = filter
            .superclass
            .as_deref()
            .and_then(|s| self.resolve_type(program, s));
        let iface_ty = filter
            .implements
            .as_deref()
            .and_then(|s| self.resolve_type(program, s));

        // If caller requested a superclass/implements filter that isn't even interned, nothing matches.
        if (filter.superclass.is_some() && super_ty.is_none())
            || (filter.implements.is_some() && iface_ty.is_none())
        {
            return PagedResult {
                items: Vec::new(),
                total: 0,
                next_cursor: None,
            };
        }

        let q = filter.query.as_deref().map_or("", str::trim);
        let q_lower = q.to_lowercase();

        let mut out = Vec::new();
        for row in &self.classes {
            if allowed.is_some_and(|b| !b.allows(row.class_id.index())) {
                continue;
            }
            if let Some(want_kt) = filter.has_kotlin {
                if row.has_kotlin != want_kt {
                    continue;
                }
            }
            if let Some(want_native) = filter.is_native {
                if row.has_native != want_native {
                    continue;
                }
            }
            if let Some(pkg) = filter.package.as_deref() {
                if !package_matches(&row.package, pkg) {
                    continue;
                }
            }
            if let Some(sup) = super_ty {
                if row.type_id == sup
                    || program.is_subtype(row.type_id, sup) != dexrs_model::Subtype::Yes
                {
                    continue;
                }
            }
            if let Some(iface) = iface_ty {
                if row.type_id == iface
                    || program.is_subtype(row.type_id, iface) != dexrs_model::Subtype::Yes
                {
                    continue;
                }
            }

            let printed = aliases.and_then(|a| a.class(row.type_id)).map_or_else(
                || {
                    if row.package.is_empty() {
                        row.simple_name.clone()
                    } else {
                        format!("{}.{}", row.package, row.simple_name).into_boxed_str()
                    }
                },
                |ca| {
                    if ca.package.is_empty() {
                        ca.simple.clone()
                    } else {
                        format!("{}.{}", ca.package, ca.simple).into_boxed_str()
                    }
                },
            );

            if !q.is_empty()
                && match_symbol_rank(
                    q,
                    &q_lower,
                    &row.simple_name,
                    &row.simple_lower,
                    &printed,
                    &row.descriptor_lower,
                )
                .is_none()
            {
                continue;
            }

            out.push(ClassSummary {
                class_id: row.class_id,
                type_id: row.type_id,
                descriptor: row.descriptor.clone(),
                printed_name: printed,
                package: row.package.clone(),
                access: row.access,
                method_count: row.method_count,
                field_count: row.field_count,
                has_kotlin: row.has_kotlin,
                has_native: row.has_native,
            });
        }

        paginate(out, limit, cursor)
    }

    /// Aggregates packages matching optional `prefix`, rolled up to optional `depth` segments
    /// below `prefix`, with pagination.
    #[must_use]
    pub fn list_packages(
        &self,
        prefix: Option<&str>,
        depth: Option<usize>,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<PackageSummary> {
        self.list_packages_filtered(prefix, depth, None, limit, cursor)
    }

    /// Aggregates packages matching optional `prefix`, optionally filtering by `filter`, rolled
    /// up to optional `depth` segments below `prefix`, with pagination.
    #[must_use]
    pub fn list_packages_filtered(
        &self,
        prefix: Option<&str>,
        depth: Option<usize>,
        filter: Option<&CompiledFilter>,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<PackageSummary> {
        let active_filter = filter.filter(|f| !f.is_unfiltered());
        let norm_prefix = prefix
            .map(|p| p.trim_matches('.'))
            .filter(|p| !p.is_empty());
        let mut rolled: BTreeMap<String, (u32, u32, u32)> = BTreeMap::new();

        for pkg in &self.packages {
            if let Some(pref) = norm_prefix {
                if !package_matches(&pkg.name, pref) {
                    continue;
                }
            }
            if active_filter.is_some_and(|f| !f.matches_package(&pkg.name)) {
                continue;
            }
            let bucket = match depth {
                Some(d) => truncate_package_depth(&pkg.name, norm_prefix, d),
                None => pkg.name.to_string(),
            };
            let acc = rolled.entry(bucket).or_insert((0, 0, 0));
            acc.0 = acc.0.saturating_add(pkg.class_count);
            acc.1 = acc.1.saturating_add(pkg.kotlin_count);
            acc.2 = acc.2.saturating_add(pkg.method_count);
        }

        let items: Vec<PackageSummary> = rolled
            .into_iter()
            .map(
                |(name, (class_count, kotlin_count, method_count))| PackageSummary {
                    name: name.into_boxed_str(),
                    class_count,
                    kotlin_count,
                    method_count,
                },
            )
            .collect();

        paginate(items, limit, cursor)
    }

    /// Aggregates packages with full tree-picker metadata (total classes, visible classes,
    /// `excluded` / `partially_excluded` flags under `filter`).
    #[must_use]
    pub fn list_packages_tree(
        &self,
        prefix: Option<&str>,
        depth: Option<usize>,
        filter: Option<&CompiledFilter>,
        include_excluded: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> PagedResult<PackageTreeEntry> {
        let active_filter = filter.filter(|f| !f.is_unfiltered());
        let norm_prefix = prefix
            .map(|p| p.trim_matches('.'))
            .filter(|p| !p.is_empty());
        // (total_classes, visible_classes, kotlin_count, method_count)
        let mut rolled: BTreeMap<String, (u32, u32, u32, u32)> = BTreeMap::new();

        for pkg in &self.packages {
            if let Some(pref) = norm_prefix {
                if !package_matches(&pkg.name, pref) {
                    continue;
                }
            }
            let allowed = active_filter.is_none_or(|f| f.matches_package(&pkg.name));
            if !allowed && !include_excluded {
                continue;
            }
            let bucket = match depth {
                Some(d) => truncate_package_depth(&pkg.name, norm_prefix, d),
                None => pkg.name.to_string(),
            };
            let acc = rolled.entry(bucket).or_insert((0, 0, 0, 0));
            acc.0 = acc.0.saturating_add(pkg.class_count);
            if allowed {
                acc.1 = acc.1.saturating_add(pkg.class_count);
            }
            acc.2 = acc.2.saturating_add(pkg.kotlin_count);
            acc.3 = acc.3.saturating_add(pkg.method_count);
        }

        let items: Vec<PackageTreeEntry> = rolled
            .into_iter()
            .map(
                |(name, (class_count, visible_class_count, kotlin_count, method_count))| {
                    let excluded = class_count > 0 && visible_class_count == 0;
                    let partially_excluded =
                        visible_class_count > 0 && visible_class_count < class_count;
                    PackageTreeEntry {
                        name: name.into_boxed_str(),
                        class_count,
                        visible_class_count,
                        kotlin_count,
                        method_count,
                        excluded,
                        partially_excluded,
                    }
                },
            )
            .collect();

        paginate(items, limit, cursor)
    }

    /// Returns incoming cross-references to `target`, merging bytecode sites from
    /// `Program::xrefs()` with declaration, signature, annotation, and `try`/`catch` references.
    #[must_use]
    pub fn xrefs_to(
        &self,
        program: &Program<'_>,
        target: XrefTarget,
        include_overrides: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> XrefResult {
        let symbols = program.symbols();
        let truncated = is_xrefs_truncated(program);
        let mut items = Vec::new();

        match target {
            XrefTarget::Type(ty) => {
                self.collect_type_xrefs_to(program, ty, &mut items);
            }
            XrefTarget::Class(cid) => {
                if let Some(def) = program.get_class_by_id(cid) {
                    self.collect_type_xrefs_to(program, def.ty, &mut items);
                }
            }
            XrefTarget::Field(fid) => {
                let target_desc: Box<str> = symbols.field_descriptor(fid).into();
                for site in program
                    .xrefs_to_field(fid)
                    .iter()
                    .filter(|s| is_winning_site(program, s))
                {
                    items.push(site_to_xref(program, site, target_desc.clone()));
                }
                for site in program
                    .handle_refs_to_field(fid)
                    .iter()
                    .filter(|s| is_winning_site(program, s))
                {
                    items.push(XrefEntry {
                        kind: "method_handle".into(),
                        from_class: method_owner_class(program, site.method),
                        from_method: Some(site.method),
                        target_descriptor: target_desc.clone(),
                        at: Some(site.at),
                    });
                }
                if let Some(drefs) = self.decl_refs_to_field.get(&fid) {
                    for dref in drefs {
                        items.push(decl_ref_to_xref(dref, target_desc.clone()));
                    }
                }
            }
            XrefTarget::Method(mid) => {
                let mut method_set = vec![mid];
                if include_overrides {
                    method_set.extend(self.override_closure(program, mid));
                    method_set.sort_unstable();
                    method_set.dedup();
                }
                for m in method_set {
                    let target_desc: Box<str> = symbols.method_descriptor(m).into();
                    for site in program
                        .xrefs_to_method(m)
                        .iter()
                        .filter(|s| is_winning_site(program, s))
                    {
                        items.push(site_to_xref(program, site, target_desc.clone()));
                    }
                    for site in program
                        .handle_refs_to_method(m)
                        .iter()
                        .filter(|s| is_winning_site(program, s))
                    {
                        items.push(XrefEntry {
                            kind: "method_handle".into(),
                            from_class: method_owner_class(program, site.method),
                            from_method: Some(site.method),
                            target_descriptor: target_desc.clone(),
                            at: Some(site.at),
                        });
                    }
                    if let Some(drefs) = self.decl_refs_to_method.get(&m) {
                        for dref in drefs {
                            items.push(decl_ref_to_xref(dref, target_desc.clone()));
                        }
                    }
                }
            }
            XrefTarget::String(sid) => {
                let target_desc: Box<str> = symbols.get_string(sid).unwrap_or("").into();
                for site in program
                    .xrefs_to_string(sid)
                    .iter()
                    .filter(|s| is_winning_site(program, s))
                {
                    items.push(site_to_xref(program, site, target_desc.clone()));
                }
            }
        }

        let paged = paginate(items, limit, cursor);
        XrefResult {
            items: paged.items,
            total: paged.total,
            next_cursor: paged.next_cursor,
            truncated,
        }
    }

    /// Returns outgoing cross-references from a class or method (declarations, catch handlers,
    /// and bytecode instructions).
    #[must_use]
    pub fn xrefs_from(
        &self,
        program: &Program<'_>,
        source: XrefSource,
        limit: usize,
        cursor: Option<&str>,
    ) -> XrefResult {
        let mut truncated = is_xrefs_truncated(program);
        let mut items = Vec::new();
        match source {
            XrefSource::Method(mid) => {
                collect_method_outgoing_xrefs(program, mid, &mut items, &mut truncated);
            }
            XrefSource::Class(cid) => {
                if let Some(def) = program.get_class_by_id(cid) {
                    let symbols = program.symbols();
                    if let Some(sup) = def.superclass {
                        items.push(XrefEntry {
                            kind: "extends".into(),
                            from_class: Some(cid),
                            from_method: None,
                            target_descriptor: symbols.type_desc(sup).into(),
                            at: None,
                        });
                    }
                    for &iface in def.interfaces.iter() {
                        items.push(XrefEntry {
                            kind: "implements".into(),
                            from_class: Some(cid),
                            from_method: None,
                            target_descriptor: symbols.type_desc(iface).into(),
                            at: None,
                        });
                    }
                    for f in &def.fields {
                        if let Some(sym) = symbols.get_field(f.id) {
                            items.push(XrefEntry {
                                kind: "field_type".into(),
                                from_class: Some(cid),
                                from_method: None,
                                target_descriptor: symbols.type_desc(sym.ty).into(),
                                at: None,
                            });
                        }
                    }
                    for m in &def.methods {
                        collect_method_outgoing_xrefs(program, m.id, &mut items, &mut truncated);
                    }
                }
            }
        }

        let paged = paginate(items, limit, cursor);
        XrefResult {
            items: paged.items,
            total: paged.total,
            next_cursor: paged.next_cursor,
            truncated,
        }
    }

    /// Searches interned DEX strings with `Contains`, `Prefix`, `Exact`, or linear-time `Glob`
    /// matching, attaching bytecode `const-string` reference sites.
    #[must_use]
    pub fn search_strings(
        &self,
        program: &Program<'_>,
        query: &str,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        limit: usize,
        cursor: Option<&str>,
    ) -> StringSearchResult {
        self.search_strings_filtered(
            program,
            query,
            match_mode,
            case_sensitive,
            None,
            limit,
            cursor,
        )
    }

    /// Like [`Self::search_strings`], restricting reference sites (and skipping strings with no
    /// remaining sites when filtered) to classes allowed by `allowed`.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn search_strings_filtered(
        &self,
        program: &Program<'_>,
        query: &str,
        match_mode: StringMatchMode,
        case_sensitive: bool,
        allowed: Option<&AllowedClassBitSet>,
        limit: usize,
        cursor: Option<&str>,
    ) -> StringSearchResult {
        let allowed = allowed.filter(|b| !b.is_unfiltered());
        let symbols = program.symbols();
        let truncated = is_xrefs_truncated(program);
        let q_lower = if case_sensitive {
            String::new()
        } else {
            query.to_lowercase()
        };
        let glob_pat_chars: Option<Vec<char>> = if match_mode == StringMatchMode::Glob {
            Some(if case_sensitive {
                query.chars().collect()
            } else {
                q_lower.chars().collect()
            })
        } else {
            None
        };
        let compiled_regex: Option<PackageRegex> = if match_mode == StringMatchMode::Regex {
            match PackageRegex::compile_with_case(query, !case_sensitive) {
                Ok(re) => Some(re),
                Err(_) => {
                    return StringSearchResult {
                        items: Vec::new(),
                        total: 0,
                        next_cursor: None,
                        truncated,
                    };
                }
            }
        } else {
            None
        };

        let mut matches = Vec::new();
        for sid in symbols.string_ids() {
            let Some(text) = symbols.get_string(sid) else {
                continue;
            };
            let matched = match match_mode {
                StringMatchMode::Contains => {
                    if case_sensitive {
                        text.contains(query)
                    } else {
                        text.to_lowercase().contains(&q_lower)
                    }
                }
                StringMatchMode::Prefix => {
                    if case_sensitive {
                        text.starts_with(query)
                    } else {
                        text.to_lowercase().starts_with(&q_lower)
                    }
                }
                StringMatchMode::Exact => {
                    if case_sensitive {
                        text == query
                    } else {
                        text.to_lowercase() == q_lower
                    }
                }
                StringMatchMode::Glob => {
                    if query.is_ascii() && text.is_ascii() {
                        glob_match_bytes(query.as_bytes(), text.as_bytes(), case_sensitive)
                    } else if let Some(pat_chars) = &glob_pat_chars {
                        let txt_chars: Vec<char> = if case_sensitive {
                            text.chars().collect()
                        } else {
                            text.to_lowercase().chars().collect()
                        };
                        glob_match_chars(pat_chars, &txt_chars)
                    } else {
                        false
                    }
                }
                StringMatchMode::Regex => {
                    compiled_regex.as_ref().is_some_and(|re| re.is_match(text))
                }
            };
            if !matched {
                continue;
            }
            let sites: Vec<StringSite> = program
                .xrefs_to_string(sid)
                .iter()
                .filter(|s| is_winning_site(program, s))
                .filter(|s| {
                    allowed.is_none_or(|b| {
                        program
                            .method_def(s.method)
                            .is_some_and(|(cd, _)| b.allows(cd.id.index()))
                    })
                })
                .map(|s| StringSite {
                    method: s.method,
                    method_descriptor: symbols.method_descriptor(s.method).into(),
                    at: s.at,
                })
                .collect();
            if allowed.is_some() && sites.is_empty() {
                continue;
            }
            matches.push(StringMatch {
                string_id: sid,
                value: text.to_owned(),
                sites,
            });
        }

        let paged = paginate(matches, limit, cursor);
        StringSearchResult {
            items: paged.items,
            total: paged.total,
            next_cursor: paged.next_cursor,
            truncated,
        }
    }

    /// Walks supertypes (`extends` and `implements`) of `ty` up to `max_depth` hops, cycle-safe.
    #[must_use]
    pub fn supertypes(
        &self,
        program: &Program<'_>,
        ty: TypeId,
        max_depth: usize,
    ) -> Vec<HierarchyNode> {
        let symbols = program.symbols();
        let mut out = Vec::new();
        let mut visited: HashSet<TypeId> = HashSet::new();
        visited.insert(ty);

        let mut queue: VecDeque<(TypeId, usize)> = VecDeque::new();
        queue.push_back((ty, 0));

        while let Some((cur, depth)) = queue.pop_front() {
            if depth >= max_depth {
                continue;
            }
            let mut next_edges: Vec<(TypeId, HierarchyRelation)> = Vec::new();
            if let Some(def) = program.class(cur) {
                if let Some(sup) = def.superclass {
                    next_edges.push((sup, HierarchyRelation::Extends));
                }
                for &iface in def.interfaces.iter() {
                    next_edges.push((iface, HierarchyRelation::Implements));
                }
            } else if let Some(decl) = program.class_decl(cur) {
                if let Some(sup) = decl.superclass {
                    next_edges.push((sup, HierarchyRelation::Extends));
                }
                for &iface in &decl.interfaces {
                    next_edges.push((iface, HierarchyRelation::Implements));
                }
            } else if let Some(sup) = program.superclass(cur) {
                next_edges.push((sup, HierarchyRelation::Extends));
            }

            for (parent, relation) in next_edges {
                if visited.insert(parent) {
                    out.push(HierarchyNode {
                        ty: parent,
                        class_id: program.class_id(parent),
                        descriptor: symbols.type_desc(parent).into(),
                        depth: depth + 1,
                        via: cur,
                        relation,
                    });
                    queue.push_back((parent, depth + 1));
                }
            }
        }
        out
    }

    /// Walks direct and transitive subtypes (subclasses and implementers) of `ty` up to
    /// `max_depth` hops, cycle-safe.
    #[must_use]
    pub fn subtypes(
        &self,
        program: &Program<'_>,
        ty: TypeId,
        max_depth: usize,
    ) -> Vec<HierarchyNode> {
        let symbols = program.symbols();
        let mut out = Vec::new();
        let mut visited: HashSet<TypeId> = HashSet::new();
        visited.insert(ty);

        let mut queue: VecDeque<(TypeId, usize)> = VecDeque::new();
        queue.push_back((ty, 0));

        while let Some((cur, depth)) = queue.pop_front() {
            if depth >= max_depth {
                continue;
            }
            for &sub_cid in program.subclasses(cur) {
                let Some(def) = program.get_class_by_id(sub_cid) else {
                    continue;
                };
                if visited.insert(def.ty) {
                    out.push(HierarchyNode {
                        ty: def.ty,
                        class_id: Some(sub_cid),
                        descriptor: symbols.type_desc(def.ty).into(),
                        depth: depth + 1,
                        via: cur,
                        relation: HierarchyRelation::Extends,
                    });
                    queue.push_back((def.ty, depth + 1));
                }
            }
            for &imp_cid in program.implementers(cur) {
                let Some(def) = program.get_class_by_id(imp_cid) else {
                    continue;
                };
                if visited.insert(def.ty) {
                    out.push(HierarchyNode {
                        ty: def.ty,
                        class_id: Some(imp_cid),
                        descriptor: symbols.type_desc(def.ty).into(),
                        depth: depth + 1,
                        via: cur,
                        relation: HierarchyRelation::Implements,
                    });
                    queue.push_back((def.ty, depth + 1));
                }
            }
        }
        out
    }

    /// Returns all defined classes that directly or transitively extend or implement `ty`.
    #[must_use]
    pub fn implementations(&self, program: &Program<'_>, ty: TypeId) -> Vec<ClassId> {
        let mut out: Vec<ClassId> = self
            .subtypes(program, ty, usize::MAX)
            .into_iter()
            .filter_map(|n| n.class_id)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Returns the override closure of `m`: `m` itself, every defined method it overrides,
    /// and every defined method that overrides it.
    #[must_use]
    pub fn override_closure(&self, program: &Program<'_>, m: MethodId) -> Vec<MethodId> {
        let mut visited: BTreeSet<MethodId> = BTreeSet::new();
        let mut queue: VecDeque<MethodId> = VecDeque::new();
        visited.insert(m);
        queue.push_back(m);

        while let Some(cur) = queue.pop_front() {
            for ov in program.overrides_of(cur) {
                if visited.insert(ov) {
                    queue.push_back(ov);
                }
            }
            for by in program.overridden_by(cur) {
                if let Some(mid) = by.method() {
                    if visited.insert(mid) {
                        queue.push_back(mid);
                    }
                }
            }
        }
        visited.into_iter().collect()
    }

    /// Returns the outgoing invoke sites of `m`, memoized per method in an internal `RwLock`.
    #[must_use]
    pub fn callees_of(
        &self,
        program: &Program<'_>,
        m: MethodId,
    ) -> Arc<[(CodeUnit, MethodId, InvokeKind)]> {
        if let Ok(guard) = self.callees_cache.read() {
            if let Some(cached) = guard.get(&m) {
                return Arc::clone(cached);
            }
        }
        let collected: Arc<[(CodeUnit, MethodId, InvokeKind)]> =
            program.callees(m).collect::<Vec<_>>().into();
        if let Ok(mut guard) = self.callees_cache.write() {
            guard.insert(m, Arc::clone(&collected));
        }
        collected
    }

    /// Builds a bounded, cycle-safe N-hop call graph starting at `method`, checking `cancel`
    /// cooperatively at every expansion step.
    #[must_use]
    pub fn call_graph(
        &self,
        program: &Program<'_>,
        method: MethodId,
        direction: CallGraphDirection,
        depth: usize,
        max_nodes: usize,
        cancel: &AtomicBool,
    ) -> CallGraph {
        let symbols = program.symbols();
        let mut graph = CallGraph {
            root: method,
            nodes: Vec::new(),
            edges: Vec::new(),
            truncated: false,
            cancelled: false,
        };
        if max_nodes == 0 {
            graph.truncated = true;
            return graph;
        }

        let mut visited: HashSet<MethodId> = HashSet::new();
        let mut edge_set: HashSet<CallGraphEdge> = HashSet::new();
        let mut queue: VecDeque<(MethodId, usize)> = VecDeque::new();

        visited.insert(method);
        graph.nodes.push(CallGraphNode {
            method,
            descriptor: symbols.method_descriptor(method).into(),
            depth: 0,
        });
        queue.push_back((method, 0));

        while let Some((cur, cur_depth)) = queue.pop_front() {
            if cancel.load(Ordering::Relaxed) {
                graph.cancelled = true;
                break;
            }
            if cur_depth >= depth {
                continue;
            }

            if matches!(
                direction,
                CallGraphDirection::Callees | CallGraphDirection::Both
            ) {
                let callees = self.callees_of(program, cur);
                for &(at, target, kind) in callees.iter() {
                    if cancel.load(Ordering::Relaxed) {
                        graph.cancelled = true;
                        break;
                    }
                    if visited.contains(&target) {
                        edge_set.insert(CallGraphEdge {
                            caller: cur,
                            callee: target,
                            at,
                            kind,
                        });
                        continue;
                    }
                    if visited.len() >= max_nodes {
                        graph.truncated = true;
                        continue;
                    }
                    visited.insert(target);
                    graph.nodes.push(CallGraphNode {
                        method: target,
                        descriptor: symbols.method_descriptor(target).into(),
                        depth: cur_depth + 1,
                    });
                    edge_set.insert(CallGraphEdge {
                        caller: cur,
                        callee: target,
                        at,
                        kind,
                    });
                    queue.push_back((target, cur_depth + 1));
                }
            }

            if graph.cancelled {
                break;
            }

            if matches!(
                direction,
                CallGraphDirection::Callers | CallGraphDirection::Both
            ) {
                for site in program
                    .xrefs_to_method(cur)
                    .iter()
                    .filter(|s| is_winning_site(program, s))
                {
                    if cancel.load(Ordering::Relaxed) {
                        graph.cancelled = true;
                        break;
                    }
                    let Some(kind) = site.invoke_kind() else {
                        continue;
                    };
                    let caller = site.method;
                    if visited.contains(&caller) {
                        edge_set.insert(CallGraphEdge {
                            caller,
                            callee: cur,
                            at: site.at,
                            kind,
                        });
                        continue;
                    }
                    if visited.len() >= max_nodes {
                        graph.truncated = true;
                        continue;
                    }
                    visited.insert(caller);
                    graph.nodes.push(CallGraphNode {
                        method: caller,
                        descriptor: symbols.method_descriptor(caller).into(),
                        depth: cur_depth + 1,
                    });
                    edge_set.insert(CallGraphEdge {
                        caller,
                        callee: cur,
                        at: site.at,
                        kind,
                    });
                    queue.push_back((caller, cur_depth + 1));
                }
            }
        }

        let mut edges: Vec<CallGraphEdge> = edge_set.into_iter().collect();
        edges.sort_by_key(|e| (e.caller, e.callee, e.at));
        graph.edges = edges;
        graph
    }

    /// Produces a complete Level-1 structural outline of `class_id` without decompiling it.
    #[must_use]
    pub fn class_outline(&self, program: &Program<'_>, class_id: ClassId) -> Option<ClassOutline> {
        let def = program.get_class_by_id(class_id)?;
        let symbols = program.symbols();
        let descriptor: Box<str> = symbols.type_desc(def.ty).into();
        let java_name: Box<str> = symbols.java_name(def.ty).into();
        let superclass = def.superclass.map(|t| symbols.type_desc(t).into());
        let interfaces: Vec<Box<str>> = def
            .interfaces
            .iter()
            .map(|&t| symbols.type_desc(t).into())
            .collect();
        let source_file = def
            .source_file
            .and_then(|s| symbols.get_string(s))
            .map(Into::into);

        let mut annotations = Vec::new();
        let mut has_kotlin = false;
        if let (Some(dex), Some(map)) = (program.get_dex(def.dex), program.dex_map(def.dex)) {
            if let Ok(item) = dex.class_def(def.def_idx) {
                if let Ok(Some(dir)) = dex.annotations_directory(&item) {
                    if let Ok(Some(set)) = dir.class_annotations() {
                        for ann in &set {
                            let Ok(ann) = ann else { break };
                            if let Some(ty) = map.ty(ann.annotation.type_idx) {
                                let d = symbols.type_desc(ty);
                                if d == KOTLIN_METADATA_DESC {
                                    has_kotlin = true;
                                }
                                annotations.push(d.into());
                            }
                        }
                    }
                }
            }
        }

        let mut fields = Vec::with_capacity(def.fields.len());
        for f in &def.fields {
            let Some(sym) = symbols.get_field(f.id) else {
                continue;
            };
            let constant_value = program
                .field_decl(f.id)
                .and_then(|d| d.constant)
                .map(|v| format_program_value(symbols, &v).into_boxed_str());
            fields.push(FieldOutline {
                id: f.id,
                name: symbols.get_string(sym.name).unwrap_or("").into(),
                ty_descriptor: symbols.type_desc(sym.ty).into(),
                descriptor: symbols.field_descriptor(f.id).into(),
                access: f.access,
                constant_value,
            });
        }

        let dex = program.get_dex(def.dex);
        let mut methods = Vec::with_capacity(def.methods.len());
        for m in &def.methods {
            let Some(sym) = symbols.get_method(m.id) else {
                continue;
            };
            let insn_units = m
                .code
                .and_then(|off| dex?.code(off).ok())
                .map_or(0, |c| c.insns_size());
            let mdecl = program.method_decl(m.id);
            let throws = mdecl
                .as_ref()
                .map(|d| {
                    d.throws
                        .iter()
                        .map(|&t| symbols.type_desc(t).into())
                        .collect()
                })
                .unwrap_or_default();
            let param_names = mdecl
                .and_then(|d| d.parameters)
                .map(|ps| ps.into_iter().map(|p| p.name).collect())
                .unwrap_or_default();
            methods.push(MethodOutline {
                id: m.id,
                name: symbols.get_string(sym.name).unwrap_or("").into(),
                descriptor: symbols.method_descriptor(m.id).into(),
                proto_descriptor: symbols.proto_descriptor(sym.proto).into(),
                access: m.access,
                has_code: m.code.is_some(),
                insn_units,
                throws,
                param_names,
            });
        }

        Some(ClassOutline {
            class_id,
            type_id: def.ty,
            descriptor,
            java_name,
            access: def.access,
            superclass,
            interfaces,
            source_file,
            has_kotlin,
            annotations,
            fields,
            methods,
        })
    }
}

/// Safe linear-time wildcard glob matcher supporting `*` (0+ chars) and `?` (any single char).
///
/// Uses the classic single-anchor iterative algorithm (zero recursion, zero regex crate, zero
/// catastrophic backtracking / `ReDoS`).
#[must_use]
pub fn glob_match(pattern: &str, text: &str, case_sensitive: bool) -> bool {
    if pattern.is_ascii() && text.is_ascii() {
        return glob_match_bytes(pattern.as_bytes(), text.as_bytes(), case_sensitive);
    }
    let pat: Vec<char> = if case_sensitive {
        pattern.chars().collect()
    } else {
        pattern.to_lowercase().chars().collect()
    };
    let txt: Vec<char> = if case_sensitive {
        text.chars().collect()
    } else {
        text.to_lowercase().chars().collect()
    };
    glob_match_chars(&pat, &txt)
}

fn glob_match_chars(pat: &[char], txt: &[char]) -> bool {
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < txt.len() {
        let p_ch = pat.get(pi).copied();
        let t_ch = txt.get(ti).copied();
        if p_ch == Some('?') || (p_ch.is_some() && p_ch == t_ch) {
            pi += 1;
            ti += 1;
        } else if p_ch == Some('*') {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            star_ti += 1;
            ti = star_ti;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pat.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi == pat.len()
}

fn glob_match_bytes(pat: &[u8], txt: &[u8], case_sensitive: bool) -> bool {
    let eq = |a: u8, b: u8| {
        if case_sensitive {
            a == b
        } else {
            a.eq_ignore_ascii_case(&b)
        }
    };
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < txt.len() {
        let p_b = pat.get(pi).copied();
        let t_b = txt.get(ti).copied();
        if p_b == Some(b'?') || matches!((p_b, t_b), (Some(a), Some(b)) if eq(a, b)) {
            pi += 1;
            ti += 1;
        } else if p_b == Some(b'*') {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            star_ti += 1;
            ti = star_ti;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pat.get(pi) == Some(&b'*') {
        pi += 1;
    }
    pi == pat.len()
}

// ---------------------------------------------------------------------------
// Internal parallel extraction & helper routines
// ---------------------------------------------------------------------------

struct ComponentBases {
    activity: Option<TypeId>,
    service: Option<TypeId>,
    receiver: Option<TypeId>,
    provider: Option<TypeId>,
    application: Option<TypeId>,
}

impl ComponentBases {
    fn lookup(symbols: &Symbols) -> Self {
        Self {
            activity: symbols.lookup_type(ANDROID_ACTIVITY),
            service: symbols.lookup_type(ANDROID_SERVICE),
            receiver: symbols.lookup_type(ANDROID_RECEIVER),
            provider: symbols.lookup_type(ANDROID_PROVIDER),
            application: symbols.lookup_type(ANDROID_APPLICATION),
        }
    }

    fn classify(&self, program: &Program<'_>, ty: TypeId) -> Option<AndroidComponentKind> {
        let checks = [
            (
                self.activity,
                ANDROID_ACTIVITY,
                AndroidComponentKind::Activity,
            ),
            (self.service, ANDROID_SERVICE, AndroidComponentKind::Service),
            (
                self.receiver,
                ANDROID_RECEIVER,
                AndroidComponentKind::BroadcastReceiver,
            ),
            (
                self.provider,
                ANDROID_PROVIDER,
                AndroidComponentKind::ContentProvider,
            ),
            (
                self.application,
                ANDROID_APPLICATION,
                AndroidComponentKind::Application,
            ),
        ];
        // Fast check using superclass chain (works even without a full framework ClassSet).
        // `superclass_chain(ty)` starts at the direct superclass of `ty`, not `ty` itself.
        let symbols = program.symbols();
        for sup in program.superclass_chain(ty) {
            for (known_ty, known_desc, kind) in checks {
                if known_ty == Some(sup) || symbols.type_desc(sup) == known_desc {
                    return Some(kind);
                }
            }
        }
        None
    }
}

fn extract_class(
    program: &Program<'_>,
    def: &ClassDef,
    kotlin_meta_ty: Option<TypeId>,
    sig_ann_ty: Option<TypeId>,
    component_bases: &ComponentBases,
) -> PerClassExtract {
    let symbols = program.symbols();
    let desc = symbols.type_desc(def.ty);
    let (pkg, simple) = split_descriptor(desc);
    let container_dotted: Box<str> = if pkg.is_empty() {
        simple.into()
    } else {
        format!("{pkg}.{simple}").into_boxed_str()
    };

    let mut type_refs: Vec<(TypeId, DeclRef)> = Vec::new();
    let mut field_refs: Vec<(FieldId, DeclRef)> = Vec::new();
    let mut method_refs: Vec<(MethodId, DeclRef)> = Vec::new();

    let push_class_type = |t: TypeId, kind: DeclRefKind, out: &mut Vec<(TypeId, DeclRef)>| {
        if let Some(elem) = element_class_type(symbols, t) {
            if elem != def.ty {
                out.push((
                    elem,
                    DeclRef {
                        from_class: def.id,
                        kind,
                    },
                ));
            }
        }
    };

    if let Some(sup) = def.superclass {
        push_class_type(sup, DeclRefKind::Extends, &mut type_refs);
    }
    for &iface in def.interfaces.iter() {
        push_class_type(iface, DeclRefKind::Implements, &mut type_refs);
    }

    let mut fields = Vec::with_capacity(def.fields.len());
    let mut field_desc_masks = Vec::with_capacity(def.fields.len());
    for f in &def.fields {
        let Some(sym) = symbols.get_field(f.id) else {
            continue;
        };
        push_class_type(
            sym.ty,
            DeclRefKind::FieldType { field: f.id },
            &mut type_refs,
        );
        let name = symbols.get_string(sym.name).unwrap_or("");
        let fdesc = symbols.field_descriptor(f.id);
        let is_ascii = fdesc.is_ascii();
        let name_first_lower = first_ascii_lower(name);
        let descriptor_lower = lowercase_boxed(&fdesc, is_ascii);
        field_desc_masks.push(ascii_lower_mask(&descriptor_lower, is_ascii));
        fields.push(FieldIndexRow {
            field_id: f.id,
            class_id: def.id,
            name: name.into(),
            name_lower: lowercase_boxed(name, is_ascii),
            descriptor_lower,
            descriptor: fdesc.into_boxed_str(),
            container: container_dotted.clone(),
            name_first_lower,
            is_ascii,
        });
    }

    let dex_and_map = program.get_dex(def.dex).zip(program.dex_map(def.dex));

    let mut methods = Vec::with_capacity(def.methods.len());
    let mut method_desc_masks = Vec::with_capacity(def.methods.len());
    let mut native_methods = Vec::new();
    for m in &def.methods {
        if m.access.is_native() {
            native_methods.push(m.id);
        }
        let Some(sym) = symbols.get_method(m.id) else {
            continue;
        };
        if let Some(proto) = symbols.get_proto(sym.proto) {
            push_class_type(
                proto.ret,
                DeclRefKind::MethodReturn { method: m.id },
                &mut type_refs,
            );
            for &p in &proto.params {
                push_class_type(p, DeclRefKind::MethodParam { method: m.id }, &mut type_refs);
            }
        }
        // Index try/catch handler exception types directly from the method's code_item.
        if let (Some(off), Some((dex, map))) = (m.code, dex_and_map) {
            if let Ok(code) = dex.code(off) {
                for handler in &code.catch_handlers() {
                    let Ok(handler) = handler else { break };
                    for (t_idx, addr) in handler.catches() {
                        if let Some(caught_ty) = map.ty(t_idx) {
                            push_class_type(
                                caught_ty,
                                DeclRefKind::CatchHandler {
                                    method: m.id,
                                    handler_addr: addr,
                                },
                                &mut type_refs,
                            );
                        }
                    }
                }
            }
        }

        let name = symbols.get_string(sym.name).unwrap_or("");
        let mdesc = symbols.method_descriptor(m.id);
        let is_ascii = mdesc.is_ascii();
        let name_first_lower = first_ascii_lower(name);
        let descriptor_lower = lowercase_boxed(&mdesc, is_ascii);
        method_desc_masks.push(ascii_lower_mask(&descriptor_lower, is_ascii));
        methods.push(MethodIndexRow {
            method_id: m.id,
            class_id: def.id,
            name: name.into(),
            name_lower: lowercase_boxed(name, is_ascii),
            descriptor_lower,
            descriptor: mdesc.into_boxed_str(),
            container: container_dotted.clone(),
            name_first_lower,
            is_ascii,
        });
    }

    // Index class/field/method/parameter annotations and detect @kotlin.Metadata.
    let mut has_kotlin = false;
    if let Some((dex, map)) = dex_and_map {
        if let Ok(item) = dex.class_def(def.def_idx) {
            if let Ok(Some(dir)) = dex.annotations_directory(&item) {
                if let Ok(Some(set)) = dir.class_annotations() {
                    for ann in &set {
                        let Ok(ann) = ann else { break };
                        if kotlin_meta_ty.is_some()
                            && map.ty(ann.annotation.type_idx) == kotlin_meta_ty
                        {
                            has_kotlin = true;
                        }
                        collect_annotation_refs(
                            symbols,
                            map,
                            sig_ann_ty,
                            def.id,
                            def.ty,
                            &ann.annotation,
                            None,
                            None,
                            0,
                            &mut type_refs,
                            &mut field_refs,
                            &mut method_refs,
                        );
                    }
                }
                for entry in dir.field_annotations() {
                    let Ok((fidx, set)) = entry else { break };
                    let fid = map.field(fidx);
                    for ann in &set {
                        let Ok(ann) = ann else { break };
                        collect_annotation_refs(
                            symbols,
                            map,
                            sig_ann_ty,
                            def.id,
                            def.ty,
                            &ann.annotation,
                            None,
                            fid,
                            0,
                            &mut type_refs,
                            &mut field_refs,
                            &mut method_refs,
                        );
                    }
                }
                for entry in dir.method_annotations() {
                    let Ok((midx, set)) = entry else { break };
                    let mid = map.method(midx);
                    for ann in &set {
                        let Ok(ann) = ann else { break };
                        collect_annotation_refs(
                            symbols,
                            map,
                            sig_ann_ty,
                            def.id,
                            def.ty,
                            &ann.annotation,
                            mid,
                            None,
                            0,
                            &mut type_refs,
                            &mut field_refs,
                            &mut method_refs,
                        );
                    }
                }
                for entry in dir.parameter_annotations() {
                    let Ok((midx, list)) = entry else { break };
                    let mid = map.method(midx);
                    for set in &list {
                        let Ok(Some(set)) = set else { continue };
                        for ann in &set {
                            let Ok(ann) = ann else { break };
                            collect_annotation_refs(
                                symbols,
                                map,
                                sig_ann_ty,
                                def.id,
                                def.ty,
                                &ann.annotation,
                                mid,
                                None,
                                0,
                                &mut type_refs,
                                &mut field_refs,
                                &mut method_refs,
                            );
                        }
                    }
                }
            }
        }
    }

    let component = component_bases
        .classify(program, def.ty)
        .map(|kind| AndroidComponent {
            class_id: def.id,
            descriptor: desc.into(),
            kind,
        });

    let desc_is_ascii = desc.is_ascii();
    let simple_first_lower = first_ascii_lower(simple);
    let descriptor_lower = lowercase_boxed(desc, desc_is_ascii);
    let class_desc_mask = ascii_lower_mask(&descriptor_lower, desc_is_ascii);
    let class_row = ClassIndexRow {
        class_id: def.id,
        type_id: def.ty,
        descriptor: desc.into(),
        descriptor_lower,
        simple_name: simple.into(),
        simple_lower: lowercase_boxed(simple, desc_is_ascii),
        package: pkg.into_boxed_str(),
        access: def.access,
        method_count: u32::try_from(def.methods.len()).unwrap_or(u32::MAX),
        field_count: u32::try_from(def.fields.len()).unwrap_or(u32::MAX),
        has_kotlin,
        has_native: !native_methods.is_empty(),
        simple_first_lower,
        is_ascii: desc_is_ascii,
    };

    PerClassExtract {
        class_row,
        class_desc_mask,
        methods,
        method_desc_masks,
        fields,
        field_desc_masks,
        native_methods,
        component,
        type_refs,
        field_refs,
        method_refs,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_annotation_refs(
    symbols: &Symbols,
    map: &DexMap,
    sig_ann_ty: Option<TypeId>,
    from_class: ClassId,
    self_ty: TypeId,
    ann: &EncodedAnnotation<'_>,
    method: Option<MethodId>,
    field: Option<FieldId>,
    depth: u32,
    type_refs: &mut Vec<(TypeId, DeclRef)>,
    field_refs: &mut Vec<(FieldId, DeclRef)>,
    method_refs: &mut Vec<(MethodId, DeclRef)>,
) {
    if depth > MAX_ANN_DEPTH {
        return;
    }
    let kind = DeclRefKind::Annotation { method, field };
    let ann_ty = map.ty(ann.type_idx);
    let is_signature_ann = sig_ann_ty.is_some() && ann_ty == sig_ann_ty;
    if let Some(ty) = ann_ty {
        if let Some(elem) = element_class_type(symbols, ty) {
            if elem != self_ty {
                type_refs.push((elem, DeclRef { from_class, kind }));
            }
        }
    }
    for elem in ann.elements() {
        let Ok(elem) = elem else { break };
        if is_signature_ann
            && map
                .string(elem.name)
                .and_then(|sid| symbols.get_string(sid))
                == Some("value")
        {
            if let EncodedValue::Array(parts) = elem.value {
                let mut sig = String::new();
                let mut valid = true;
                for part in &parts {
                    let Ok(EncodedValue::String(s_idx)) = part else {
                        valid = false;
                        break;
                    };
                    let Some(text) = map.string(s_idx).and_then(|sid| symbols.get_string(sid))
                    else {
                        valid = false;
                        break;
                    };
                    if sig.len().saturating_add(text.len()) > MAX_SIG_TEXT {
                        valid = false;
                        break;
                    }
                    sig.push_str(text);
                }
                if valid && !sig.is_empty() {
                    let mut sig_types = Vec::new();
                    extract_signature_class_types(symbols, &sig, &mut sig_types);
                    for sig_ty in sig_types {
                        if sig_ty != self_ty {
                            type_refs.push((sig_ty, DeclRef { from_class, kind }));
                        }
                    }
                }
            }
            continue;
        }
        collect_encoded_value_refs(
            symbols,
            map,
            sig_ann_ty,
            from_class,
            self_ty,
            elem.value,
            method,
            field,
            depth + 1,
            type_refs,
            field_refs,
            method_refs,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_encoded_value_refs(
    symbols: &Symbols,
    map: &DexMap,
    sig_ann_ty: Option<TypeId>,
    from_class: ClassId,
    self_ty: TypeId,
    val: EncodedValue<'_>,
    method: Option<MethodId>,
    field: Option<FieldId>,
    depth: u32,
    type_refs: &mut Vec<(TypeId, DeclRef)>,
    field_refs: &mut Vec<(FieldId, DeclRef)>,
    method_refs: &mut Vec<(MethodId, DeclRef)>,
) {
    if depth > MAX_ANN_DEPTH {
        return;
    }
    let kind = DeclRefKind::Annotation { method, field };
    match val {
        EncodedValue::Type(t_idx) => {
            if let Some(ty) = map.ty(t_idx) {
                if let Some(elem) = element_class_type(symbols, ty) {
                    if elem != self_ty {
                        type_refs.push((elem, DeclRef { from_class, kind }));
                    }
                }
            }
        }
        EncodedValue::Field(f_idx) | EncodedValue::Enum(f_idx) => {
            if let Some(fid) = map.field(f_idx) {
                field_refs.push((fid, DeclRef { from_class, kind }));
            }
        }
        EncodedValue::Method(m_idx) => {
            if let Some(mid) = map.method(m_idx) {
                method_refs.push((mid, DeclRef { from_class, kind }));
            }
        }
        EncodedValue::Array(arr) => {
            for item in &arr {
                let Ok(item) = item else { break };
                collect_encoded_value_refs(
                    symbols,
                    map,
                    sig_ann_ty,
                    from_class,
                    self_ty,
                    item,
                    method,
                    field,
                    depth + 1,
                    type_refs,
                    field_refs,
                    method_refs,
                );
            }
        }
        EncodedValue::Annotation(nested) => {
            collect_annotation_refs(
                symbols,
                map,
                sig_ann_ty,
                from_class,
                self_ty,
                &nested,
                method,
                field,
                depth + 1,
                type_refs,
                field_refs,
                method_refs,
            );
        }
        _ => {}
    }
}

/// Extracts all interned class [`TypeId`]s referenced inside a JVM generic signature
/// (`dalvik.annotation.Signature`, JVMS §4.7.9.1), including nested type arguments and
/// parameterized inner classes (`Lcom/a/Outer<TX;>.Inner<TY;>;`).
fn extract_signature_class_types(symbols: &Symbols, sig: &str, out: &mut Vec<TypeId>) {
    let mut parser = SigClassScanner {
        symbols,
        bytes: sig.as_bytes(),
        pos: 0,
        out,
    };
    parser.scan_top();
}

struct SigClassScanner<'a> {
    symbols: &'a Symbols,
    bytes: &'a [u8],
    pos: usize,
    out: &'a mut Vec<TypeId>,
}

impl SigClassScanner<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn scan_top(&mut self) {
        if self.peek() == Some(b'<') {
            self.scan_type_params(0);
        }
        if self.peek() == Some(b'(') {
            self.pos += 1;
            while let Some(b) = self.peek() {
                if b == b')' {
                    self.pos += 1;
                    break;
                }
                let before = self.pos;
                self.scan_java_type(0);
                if self.pos == before {
                    self.pos += 1;
                }
            }
            self.scan_java_type(0);
            while self.peek() == Some(b'^') {
                self.pos += 1;
                let before = self.pos;
                self.scan_field_type(0);
                if self.pos == before {
                    self.pos += 1;
                }
            }
        } else {
            while self.pos < self.bytes.len() {
                let before = self.pos;
                self.scan_field_type(0);
                if self.pos == before {
                    self.pos += 1;
                }
            }
        }
    }

    fn scan_type_params(&mut self, depth: u32) {
        if depth > MAX_SIG_DEPTH || self.peek() != Some(b'<') {
            return;
        }
        self.pos += 1;
        while let Some(b) = self.peek() {
            if b == b'>' {
                self.pos += 1;
                break;
            }
            // Type parameter identifier ends at ':'.
            while let Some(ch) = self.peek() {
                if ch == b':' || ch == b'>' {
                    break;
                }
                self.pos += 1;
            }
            if self.peek() != Some(b':') {
                if self.peek() != Some(b'>') {
                    self.pos += 1;
                }
                continue;
            }
            while self.peek() == Some(b':') {
                self.pos += 1;
                if matches!(self.peek(), None | Some(b':' | b'>')) {
                    continue;
                }
                let before = self.pos;
                self.scan_field_type(depth + 1);
                if self.pos == before {
                    self.pos += 1;
                }
            }
        }
    }

    fn scan_java_type(&mut self, depth: u32) {
        if depth > MAX_SIG_DEPTH {
            return;
        }
        match self.peek() {
            Some(b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b'V') => {
                self.pos += 1;
            }
            _ => self.scan_field_type(depth),
        }
    }

    fn scan_field_type(&mut self, depth: u32) {
        if depth > MAX_SIG_DEPTH {
            return;
        }
        match self.peek() {
            Some(b'[') => {
                while self.peek() == Some(b'[') {
                    self.pos += 1;
                }
                self.scan_java_type(depth + 1);
            }
            Some(b'T') => {
                self.pos += 1;
                while let Some(b) = self.peek() {
                    self.pos += 1;
                    if b == b';' {
                        break;
                    }
                }
            }
            Some(b'L') => self.scan_class_type(depth + 1),
            Some(_) => {
                self.pos += 1;
            }
            None => {}
        }
    }

    fn scan_class_type(&mut self, depth: u32) {
        if depth > MAX_SIG_DEPTH || self.peek() != Some(b'L') {
            return;
        }
        self.pos += 1;
        let start = self.pos;
        while let Some(b) = self.peek() {
            if matches!(b, b';' | b'<' | b'.') {
                break;
            }
            self.pos += 1;
        }
        let Ok(first_part) = std::str::from_utf8(self.bytes.get(start..self.pos).unwrap_or(&[]))
        else {
            return;
        };
        let mut internal = String::with_capacity(first_part.len() + 2);
        internal.push('L');
        internal.push_str(first_part);
        internal.push(';');
        if let Some(ty) = self.symbols.lookup_type(&internal) {
            self.out.push(ty);
        }
        internal.pop(); // remove trailing ';' in case inner `.Suffix` follows

        if self.peek() == Some(b'<') {
            self.scan_type_args(depth + 1);
        }
        while self.peek() == Some(b'.') {
            self.pos += 1;
            let seg_start = self.pos;
            while let Some(b) = self.peek() {
                if matches!(b, b';' | b'<' | b'.') {
                    break;
                }
                self.pos += 1;
            }
            if let Ok(seg) = std::str::from_utf8(self.bytes.get(seg_start..self.pos).unwrap_or(&[]))
            {
                if !seg.is_empty() {
                    internal.push('$');
                    internal.push_str(seg);
                    internal.push(';');
                    if let Some(ty) = self.symbols.lookup_type(&internal) {
                        self.out.push(ty);
                    }
                    internal.pop();
                }
            }
            if self.peek() == Some(b'<') {
                self.scan_type_args(depth + 1);
            }
        }
        if self.peek() == Some(b';') {
            self.pos += 1;
        }
    }

    fn scan_type_args(&mut self, depth: u32) {
        if depth > MAX_SIG_DEPTH || self.peek() != Some(b'<') {
            return;
        }
        self.pos += 1;
        while let Some(b) = self.peek() {
            if b == b'>' {
                self.pos += 1;
                break;
            }
            match b {
                b'*' => self.pos += 1,
                b'+' | b'-' => {
                    self.pos += 1;
                    let before = self.pos;
                    self.scan_field_type(depth + 1);
                    if self.pos == before {
                        self.pos += 1;
                    }
                }
                _ => {
                    let before = self.pos;
                    self.scan_field_type(depth + 1);
                    if self.pos == before {
                        self.pos += 1;
                    }
                }
            }
        }
    }
}

fn collect_method_outgoing_xrefs(
    program: &Program<'_>,
    mid: MethodId,
    out: &mut Vec<XrefEntry>,
    truncated: &mut bool,
) {
    let symbols = program.symbols();
    let Some((def, idx)) = program.method_def(mid) else {
        return;
    };
    let Some(mdef) = def.methods.get(idx) else {
        return;
    };
    let from_class = Some(def.id);

    if let Some(sym) = symbols.get_method(mid) {
        if let Some(proto) = symbols.get_proto(sym.proto) {
            if let Some(elem) = element_class_type(symbols, proto.ret) {
                out.push(XrefEntry {
                    kind: "return_type".into(),
                    from_class,
                    from_method: Some(mid),
                    target_descriptor: symbols.type_desc(elem).into(),
                    at: None,
                });
            }
            for &p in &proto.params {
                if let Some(elem) = element_class_type(symbols, p) {
                    out.push(XrefEntry {
                        kind: "param_type".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.type_desc(elem).into(),
                        at: None,
                    });
                }
            }
        }
    }

    let (Some(off), Some(dex), Some(map)) = (
        mdef.code,
        program.get_dex(def.dex),
        program.dex_map(def.dex),
    ) else {
        return;
    };
    let Ok(code) = dex.code(off) else {
        *truncated = true;
        return;
    };

    for handler in &code.catch_handlers() {
        let Ok(handler) = handler else { break };
        for (t_idx, addr) in handler.catches() {
            if let Some(ty) = map.ty(t_idx) {
                out.push(XrefEntry {
                    kind: "catch_handler".into(),
                    from_class,
                    from_method: Some(mid),
                    target_descriptor: symbols.type_desc(ty).into(),
                    at: Some(addr),
                });
            }
        }
    }

    let mut fuel = Fuel::new(250_000);
    if let Ok(ir) = dexrs_lift::lift_method(program, mid, &mut fuel) {
        for bid in ir.block_ids() {
            for (_, inst) in ir.insts_of(bid) {
                let at = Some(inst.at);
                match inst.op {
                    Op::Const { value, .. } => match value {
                        ConstValue::String(sid) => {
                            if let Some(s) = symbols.get_string(sid) {
                                out.push(XrefEntry {
                                    kind: "const-string".into(),
                                    from_class,
                                    from_method: Some(mid),
                                    target_descriptor: s.into(),
                                    at,
                                });
                            }
                        }
                        ConstValue::Class(ty) => {
                            out.push(XrefEntry {
                                kind: "const-class".into(),
                                from_class,
                                from_method: Some(mid),
                                target_descriptor: symbols.type_desc(ty).into(),
                                at,
                            });
                        }
                        ConstValue::MethodType(proto) => {
                            out.push(XrefEntry {
                                kind: "const-method-type".into(),
                                from_class,
                                from_method: Some(mid),
                                target_descriptor: symbols.proto_descriptor(proto).into(),
                                at,
                            });
                        }
                        _ => {}
                    },
                    Op::InstanceOf { ty, .. } => out.push(XrefEntry {
                        kind: "instance-of".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.type_desc(ty).into(),
                        at,
                    }),
                    Op::CheckCast { ty, .. } => out.push(XrefEntry {
                        kind: "check-cast".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.type_desc(ty).into(),
                        at,
                    }),
                    Op::NewInstance { ty, .. } => out.push(XrefEntry {
                        kind: "new-instance".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.type_desc(ty).into(),
                        at,
                    }),
                    Op::NewArray { ty, .. } => out.push(XrefEntry {
                        kind: "new-array".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.type_desc(ty).into(),
                        at,
                    }),
                    Op::FilledNewArray { ty, .. } => out.push(XrefEntry {
                        kind: "filled-new-array".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.type_desc(ty).into(),
                        at,
                    }),
                    Op::InstanceGet { field, .. } => out.push(XrefEntry {
                        kind: "iget".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.field_descriptor(field).into(),
                        at,
                    }),
                    Op::InstancePut { field, .. } => out.push(XrefEntry {
                        kind: "iput".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.field_descriptor(field).into(),
                        at,
                    }),
                    Op::StaticGet {
                        field: FieldTarget::Field(fid),
                        ..
                    } => out.push(XrefEntry {
                        kind: "sget".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.field_descriptor(fid).into(),
                        at,
                    }),
                    Op::StaticPut { field, .. } => out.push(XrefEntry {
                        kind: "sput".into(),
                        from_class,
                        from_method: Some(mid),
                        target_descriptor: symbols.field_descriptor(field).into(),
                        at,
                    }),
                    Op::Invoke { target, .. } => {
                        if let Some(callee) = target.method() {
                            out.push(XrefEntry {
                                kind: "invoke".into(),
                                from_class,
                                from_method: Some(mid),
                                target_descriptor: symbols.method_descriptor(callee).into(),
                                at,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
    } else {
        *truncated = true;
        for (at, callee, _) in program.callees(mid) {
            out.push(XrefEntry {
                kind: "invoke".into(),
                from_class,
                from_method: Some(mid),
                target_descriptor: symbols.method_descriptor(callee).into(),
                at: Some(at),
            });
        }
    }
}

fn element_class_type(symbols: &Symbols, ty: TypeId) -> Option<TypeId> {
    let elem = symbols.element_type(ty)?;
    symbols.is_class(elem).then_some(elem)
}

fn split_descriptor(desc: &str) -> (String, &str) {
    let Some(inner) = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')) else {
        return (String::new(), desc);
    };
    match inner.rfind('/') {
        Some(idx) => {
            let pkg = inner.get(..idx).unwrap_or("").replace('/', ".");
            let simple = inner.get(idx + 1..).unwrap_or("");
            (pkg, simple)
        }
        None => (String::new(), inner),
    }
}

fn dotted_to_descriptor(name: &str) -> String {
    if name.starts_with('L') && name.ends_with(';') {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 2);
    out.push('L');
    for ch in name.chars() {
        out.push(if ch == '.' { '/' } else { ch });
    }
    out.push(';');
    out
}

fn package_matches(pkg: &str, filter: &str) -> bool {
    let filter = filter.trim_matches('.');
    if filter.is_empty() {
        return true;
    }
    pkg == filter
        || (pkg.len() > filter.len()
            && pkg.starts_with(filter)
            && pkg.as_bytes().get(filter.len()) == Some(&b'.'))
}

fn truncate_package_depth(pkg: &str, prefix: Option<&str>, depth: usize) -> String {
    if pkg.is_empty() {
        return String::new();
    }
    let base_segments = prefix.map_or(0, |p| p.split('.').count());
    let keep = base_segments.saturating_add(depth);
    if keep == 0 {
        return String::new();
    }
    pkg.split('.').take(keep).collect::<Vec<_>>().join(".")
}

#[inline]
fn first_ascii_lower(s: &str) -> u8 {
    match s.as_bytes().first().copied() {
        Some(b) if b.is_ascii() => b.to_ascii_lowercase(),
        _ => 0,
    }
}

#[inline]
fn lowercase_boxed(s: &str, is_ascii: bool) -> Box<str> {
    if is_ascii {
        s.to_ascii_lowercase().into_boxed_str()
    } else {
        s.to_lowercase().into_boxed_str()
    }
}

#[inline]
const fn ascii_char_bit(b: u8) -> u64 {
    let idx: u32 = match b {
        b'a'..=b'z' => (b - b'a') as u32,
        b'0'..=b'9' => 26 + (b - b'0') as u32,
        b'_' => 36,
        b'$' => 37,
        b'/' => 38,
        b'.' => 39,
        b';' => 40,
        b'(' => 41,
        b')' => 42,
        b'<' => 43,
        b'>' => 44,
        b'-' => 45,
        b':' => 46,
        b'[' => 47,
        _ => return 0,
    };
    1u64 << idx
}

#[inline]
fn ascii_lower_mask(s_lower: &str, is_ascii: bool) -> u64 {
    if !is_ascii {
        return u64::MAX;
    }
    let mut mask = 0u64;
    for &b in s_lower.as_bytes() {
        mask |= ascii_char_bit(b);
    }
    mask
}

/// Precomputed query state shared read-only across all symbol scan workers.
struct SearchQuery<'a> {
    raw: &'a str,
    lower: String,
    raw_bytes: &'a [u8],
    first_lower: u8,
    query_mask: u64,
    is_ascii: bool,
    raw_chars: Vec<char>,
}

impl<'a> SearchQuery<'a> {
    fn new(raw: &'a str) -> Self {
        let is_ascii = raw.is_ascii();
        let lower = if is_ascii {
            raw.to_ascii_lowercase()
        } else {
            raw.to_lowercase()
        };
        let first_lower = first_ascii_lower(raw);
        let query_mask = if is_ascii {
            ascii_lower_mask(&lower, true)
        } else {
            0
        };
        let raw_chars = if is_ascii {
            Vec::new()
        } else {
            raw.chars().collect()
        };
        Self {
            raw,
            lower,
            raw_bytes: raw.as_bytes(),
            first_lower,
            query_mask,
            is_ascii,
            raw_chars,
        }
    }
}

/// Fast zero-allocation match rank when the symbol is not aliased (`printed == simple_orig`).
#[inline]
fn match_unaliased_rank(
    sq: &SearchQuery<'_>,
    row_is_ascii: bool,
    first_lower: u8,
    simple_orig: &str,
    simple_lower: &str,
    desc_lower: &str,
) -> Option<u8> {
    if sq.raw.is_empty() {
        return Some(0);
    }
    let q_lower = sq.lower.as_str();
    if sq.is_ascii && row_is_ascii {
        if first_lower == sq.first_lower {
            if simple_lower == q_lower {
                return Some(0);
            }
            if simple_lower.starts_with(q_lower) {
                return Some(1);
            }
            if camel_case_matches_ascii(sq.raw_bytes, simple_orig.as_bytes()) {
                return Some(2);
            }
        }
        // For ASCII symbols, `simple_lower` is a literal substring of `desc_lower`, so a
        // non-matching `desc_lower` rules out both rank 3 and rank 4 without touching
        // `simple_lower` at all.
        if !desc_lower.contains(q_lower) {
            return None;
        }
        return if simple_lower.contains(q_lower) {
            Some(3)
        } else {
            Some(4)
        };
    }

    if simple_lower == q_lower {
        return Some(0);
    }
    if simple_lower.starts_with(q_lower) {
        return Some(1);
    }
    if camel_case_matches_query(sq, simple_orig) {
        return Some(2);
    }
    if simple_lower.contains(q_lower) {
        return Some(3);
    }
    if desc_lower.contains(q_lower) {
        return Some(4);
    }
    None
}

/// Match rank when the symbol has a printed alias/rename differing from `simple_orig`.
fn match_aliased_rank(
    sq: &SearchQuery<'_>,
    simple_orig: &str,
    simple_lower: &str,
    printed: &str,
    desc_lower: &str,
) -> Option<u8> {
    if sq.raw.is_empty() {
        return Some(0);
    }
    let q_lower = sq.lower.as_str();
    let mut stack_buf = [0u8; 128];
    let owned_lower;
    let p_lower: &str = if printed.is_ascii() && printed.len() <= stack_buf.len() {
        let len = printed.len();
        if let Some(dst) = stack_buf.get_mut(..len) {
            for (d, &b) in dst.iter_mut().zip(printed.as_bytes()) {
                *d = b.to_ascii_lowercase();
            }
            std::str::from_utf8(dst).unwrap_or("")
        } else {
            owned_lower = printed.to_lowercase();
            owned_lower.as_str()
        }
    } else {
        owned_lower = printed.to_lowercase();
        owned_lower.as_str()
    };

    if p_lower == q_lower || simple_lower == q_lower {
        return Some(0);
    }
    if p_lower.starts_with(q_lower) || simple_lower.starts_with(q_lower) {
        return Some(1);
    }
    if camel_case_matches_query(sq, printed) || camel_case_matches_query(sq, simple_orig) {
        return Some(2);
    }
    if p_lower.contains(q_lower) || simple_lower.contains(q_lower) {
        return Some(3);
    }
    if desc_lower.contains(q_lower) {
        return Some(4);
    }
    None
}

/// Computes match rank: `0` exact, `1` prefix, `2` camelCase, `3` simple substring,
/// `4` descriptor/qualified substring. Returns `None` if no match.
fn match_symbol_rank(
    query: &str,
    query_lower: &str,
    simple_orig: &str,
    simple_lower: &str,
    printed: &str,
    desc_lower: &str,
) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    if printed == simple_orig {
        if simple_lower == query_lower {
            return Some(0);
        }
        if simple_lower.starts_with(query_lower) {
            return Some(1);
        }
        if camel_case_matches(query, simple_orig) {
            return Some(2);
        }
        if simple_lower.contains(query_lower) {
            return Some(3);
        }
        if desc_lower.contains(query_lower) {
            return Some(4);
        }
        return None;
    }

    let printed_lower = if printed.is_ascii() {
        printed.to_ascii_lowercase()
    } else {
        printed.to_lowercase()
    };
    let p_lower = printed_lower.as_str();

    if p_lower == query_lower || simple_lower == query_lower {
        return Some(0);
    }
    if p_lower.starts_with(query_lower) || simple_lower.starts_with(query_lower) {
        return Some(1);
    }
    if camel_case_matches(query, printed) || camel_case_matches(query, simple_orig) {
        return Some(2);
    }
    if p_lower.contains(query_lower) || simple_lower.contains(query_lower) {
        return Some(3);
    }
    if desc_lower.contains(query_lower) {
        return Some(4);
    }
    None
}

#[inline]
fn camel_case_matches_query(sq: &SearchQuery<'_>, candidate: &str) -> bool {
    if sq.is_ascii && candidate.is_ascii() {
        return camel_case_matches_ascii(sq.raw_bytes, candidate.as_bytes());
    }
    if sq.is_ascii {
        camel_case_matches(sq.raw, candidate)
    } else {
        camel_case_matches_chars(&sq.raw_chars, candidate)
    }
}

/// Zero-allocation ASCII camelCase matcher (`"MA"` or `"MainAct"` matches `"MainActivity"`,
/// `"oC"` matches `"onCreate"`).
#[inline]
fn camel_case_matches_ascii(q: &[u8], c: &[u8]) -> bool {
    if q.len() < 2 {
        return false;
    }
    let Some(&q0) = q.first() else {
        return false;
    };
    let Some(&c0) = c.first() else {
        return false;
    };
    if !q0.eq_ignore_ascii_case(&c0) {
        return false;
    }

    let mut qi = 1usize;
    let mut ci = 1usize;
    while qi < q.len() && ci < c.len() {
        let qc = q.get(qi).copied().unwrap_or(0);
        let cc = c.get(ci).copied().unwrap_or(0);
        let prev = c.get(ci.saturating_sub(1)).copied().unwrap_or(0);
        let is_boundary = cc.is_ascii_uppercase() || prev == b'_' || prev == b'$';

        if qc.is_ascii_uppercase() {
            if is_boundary && qc == cc {
                qi += 1;
            }
            ci += 1;
        } else if qc.eq_ignore_ascii_case(&cc) {
            qi += 1;
            ci += 1;
        } else {
            ci += 1;
            while ci < c.len() {
                let ch = c.get(ci).copied().unwrap_or(0);
                let p = c.get(ci.saturating_sub(1)).copied().unwrap_or(0);
                if ch.is_ascii_uppercase() || p == b'_' || p == b'$' {
                    break;
                }
                ci += 1;
            }
        }
    }
    qi == q.len()
}

/// Returns `true` if `query` matches camelCase word boundaries in `candidate` (for example,
/// `"MA"` or `"MainAct"` matches `"MainActivity"`, `"oC"` matches `"onCreate"`).
fn camel_case_matches(query: &str, candidate: &str) -> bool {
    if query.is_ascii() && candidate.is_ascii() {
        return camel_case_matches_ascii(query.as_bytes(), candidate.as_bytes());
    }
    let q_chars: Vec<char> = query.chars().collect();
    camel_case_matches_chars(&q_chars, candidate)
}

fn camel_case_matches_chars(q_chars: &[char], candidate: &str) -> bool {
    if q_chars.len() < 2 {
        return false;
    }
    let Some(&q0) = q_chars.first() else {
        return false;
    };
    let Some(c0) = candidate.chars().next() else {
        return false;
    };
    if !q0.eq_ignore_ascii_case(&c0) {
        return false;
    }
    let c_chars: Vec<char> = candidate.chars().collect();

    let mut qi = 1usize;
    let mut ci = 1usize;
    while qi < q_chars.len() && ci < c_chars.len() {
        let qc = q_chars.get(qi).copied().unwrap_or('\0');
        let cc = c_chars.get(ci).copied().unwrap_or('\0');
        let prev = c_chars.get(ci.saturating_sub(1)).copied().unwrap_or('\0');
        let is_boundary = cc.is_uppercase() || prev == '_' || prev == '$';

        if qc.is_uppercase() {
            // Uppercase query character must hit a word boundary.
            if is_boundary && qc == cc {
                qi += 1;
            }
            ci += 1;
        } else if qc.eq_ignore_ascii_case(&cc) {
            qi += 1;
            ci += 1;
        } else {
            // Skip forward to the next word boundary.
            ci += 1;
            while ci < c_chars.len() {
                let ch = c_chars.get(ci).copied().unwrap_or('\0');
                let p = c_chars.get(ci.saturating_sub(1)).copied().unwrap_or('\0');
                if ch.is_uppercase() || p == '_' || p == '$' {
                    break;
                }
                ci += 1;
            }
        }
    }
    qi == q_chars.len()
}

fn is_winning_site(program: &Program<'_>, site: &Site) -> bool {
    program
        .method_def(site.method)
        .is_some_and(|(def, _)| def.dex == site.dex)
}

fn is_xrefs_truncated(program: &Program<'_>) -> bool {
    program.xref_stats().is_some_and(|s| s.truncated)
        || program
            .anomalies()
            .iter()
            .any(|a| matches!(a, Anomaly::XrefsTruncated { .. }))
}

fn method_owner_class(program: &Program<'_>, mid: MethodId) -> Option<ClassId> {
    program.method_def(mid).map(|(def, _)| def.id)
}

fn site_to_xref(program: &Program<'_>, site: &Site, target_descriptor: Box<str>) -> XrefEntry {
    XrefEntry {
        kind: site.op.name().into(),
        from_class: method_owner_class(program, site.method),
        from_method: Some(site.method),
        target_descriptor,
        at: Some(site.at),
    }
}

fn decl_ref_to_xref(dref: &DeclRef, target_descriptor: Box<str>) -> XrefEntry {
    let (kind, from_method, at) = match dref.kind {
        DeclRefKind::Extends => ("extends", None, None),
        DeclRefKind::Implements => ("implements", None, None),
        DeclRefKind::FieldType { .. } => ("field_type", None, None),
        DeclRefKind::MethodParam { method } => ("param_type", Some(method), None),
        DeclRefKind::MethodReturn { method } => ("return_type", Some(method), None),
        DeclRefKind::Annotation { method, .. } => ("annotation", method, None),
        DeclRefKind::CatchHandler {
            method,
            handler_addr,
        } => ("catch_handler", Some(method), Some(handler_addr)),
    };
    XrefEntry {
        kind: kind.into(),
        from_class: Some(dref.from_class),
        from_method,
        target_descriptor,
        at,
    }
}

fn paginate<T>(mut all: Vec<T>, limit: usize, cursor: Option<&str>) -> PagedResult<T> {
    let total = all.len();
    let offset = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(0)
        .min(total);
    let page_size = if limit == 0 { total } else { limit };
    let end = offset.saturating_add(page_size).min(total);
    let items: Vec<T> = all.drain(offset..end).collect();
    let next_cursor = (end < total).then(|| end.to_string());
    PagedResult {
        items,
        total,
        next_cursor,
    }
}

fn format_program_value(symbols: &Symbols, v: &ProgramValue) -> String {
    match v {
        ProgramValue::Byte(x) => x.to_string(),
        ProgramValue::Short(x) => x.to_string(),
        ProgramValue::Char(x) => format!("'\\u{x:04x}'"),
        ProgramValue::Int(x) => x.to_string(),
        ProgramValue::Long(x) => format!("{x}L"),
        ProgramValue::Float(x) => format!("{x}f"),
        ProgramValue::Double(x) => x.to_string(),
        ProgramValue::Boolean(x) => x.to_string(),
        ProgramValue::Null => "null".to_owned(),
        ProgramValue::String(s) => format!("{:?}", symbols.get_string(*s).unwrap_or("")),
        ProgramValue::Type(t) => format!("{}.class", symbols.java_name(*t)),
        ProgramValue::Field(f) | ProgramValue::Enum(f) => symbols.field_descriptor(*f),
        ProgramValue::Method(m) => symbols.method_descriptor(*m),
        ProgramValue::MethodType(p) => symbols.proto_descriptor(*p),
        ProgramValue::MethodHandle(h) => format!("MethodHandle({h:?})"),
        ProgramValue::Array(items) => {
            let inner: Vec<String> = items
                .iter()
                .take(8)
                .map(|x| format_program_value(symbols, x))
                .collect();
            if items.len() > 8 {
                format!("[{}, ... ({} items)]", inner.join(", "), items.len())
            } else {
                format!("[{}]", inner.join(", "))
            }
        }
        ProgramValue::Annotation(ann) => format!("@{}", symbols.java_name(ann.ty)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_container::Artifact;
    use dexrs_model::Role;

    fn load_fixture_index(name: &str) -> (Vec<u8>, Artifact) {
        let path = dexrs_testkit::fixtures_dir().join(name);
        let bytes = std::fs::read(&path).unwrap();
        let artifact =
            Artifact::from_bytes(path, dexrs_container::Bytes::from_vec(bytes.clone())).unwrap();
        (bytes, artifact)
    }

    #[test]
    fn glob_matcher_supports_wildcards_case_and_resists_redos() {
        assert!(glob_match("hello*", "hello world", true));
        assert!(glob_match("*world", "hello world", true));
        assert!(glob_match("h?llo*d", "hello world", true));
        assert!(!glob_match("h?llo*x", "hello world", true));
        assert!(glob_match("HELLO*", "hello world", false));
        assert!(!glob_match("HELLO*", "hello world", true));
        assert!(glob_match("caf?*", "café latte", false));
        assert!(glob_match("***", "", true));
        assert!(!glob_match("?", "", true));

        // Pathological backtracking pattern finishes in linear/polynomial time (< 5 ms).
        let pat = "*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*b";
        let txt = "a".repeat(200);
        let start = std::time::Instant::now();
        assert!(!glob_match(pat, &txt, true));
        assert!(start.elapsed().as_millis() < 200);
    }

    #[test]
    fn camel_case_and_symbol_ranking_prefers_prefix_over_camelcase_over_substring() {
        let r_exact = match_symbol_rank(
            "MainActivity",
            "mainactivity",
            "MainActivity",
            "mainactivity",
            "MainActivity",
            "lcom/mainactivity;",
        )
        .unwrap();
        let r_prefix = match_symbol_rank(
            "Main",
            "main",
            "MainActivity",
            "mainactivity",
            "MainActivity",
            "lcom/mainactivity;",
        )
        .unwrap();
        let r_camel = match_symbol_rank(
            "MAct",
            "mact",
            "MainActivity",
            "mainactivity",
            "MainActivity",
            "lcom/mainactivity;",
        )
        .unwrap();
        let r_sub = match_symbol_rank(
            "Activity",
            "activity",
            "MainActivity",
            "mainactivity",
            "MainActivity",
            "lcom/mainactivity;",
        )
        .unwrap();
        let r_desc = match_symbol_rank(
            "com/",
            "com/",
            "MainActivity",
            "mainactivity",
            "MainActivity",
            "lcom/mainactivity;",
        )
        .unwrap();
        assert_eq!(r_exact, 0);
        assert_eq!(r_prefix, 1);
        assert_eq!(r_camel, 2);
        assert_eq!(r_sub, 3);
        assert_eq!(r_desc, 4);
    }

    #[test]
    fn indexes_real_dex_fixtures_for_symbols_packages_decl_refs_strings_hierarchy_and_call_graph() {
        let (_raw, artifact) = load_fixture_index("java-interfaces.dex");
        let entries = artifact.dex_entries().unwrap();
        let mut program = Program::new();
        for entry in &entries {
            program
                .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
                .unwrap();
        }
        program.finish().unwrap();
        program.build_xrefs();

        let index = Level1Index::build(&program, &entries, Vec::new());
        assert!(!index.dex_entries().is_empty());

        // Packages & classes.
        let pkgs = index.list_packages(None, None, 100, None);
        assert!(!pkgs.items.is_empty());
        let classes = index.list_classes(&program, &ClassFilter::default(), None, 100, None);
        assert!(!classes.items.is_empty());

        // Symbol search with pagination.
        let first_class = &classes.items[0];
        let search = index.search_symbols("", SymbolKindFilter::Class, None, 2, None);
        assert!(!search.items.is_empty());
        if search.total > 2 {
            assert!(search.next_cursor.is_some());
        }

        // Class outline.
        let outline = index.class_outline(&program, first_class.class_id).unwrap();
        assert_eq!(outline.class_id, first_class.class_id);
        assert!(!outline.methods.is_empty());

        // Declaration refs + hierarchy on an interface.
        if let Some(iface_cls) = classes.items.iter().find(|c| c.access.is_interface()) {
            let xrefs = index.xrefs_to(
                &program,
                XrefTarget::Type(iface_cls.type_id),
                false,
                100,
                None,
            );
            assert!(!xrefs.truncated);
            let subs = index.subtypes(&program, iface_cls.type_id, 4);
            let impls = index.implementations(&program, iface_cls.type_id);
            assert_eq!(subs.is_empty(), impls.is_empty());
        }

        // Call graph + cancellation check.
        let some_method = outline.methods[0].id;
        let cancel = AtomicBool::new(false);
        let cg = index.call_graph(
            &program,
            some_method,
            CallGraphDirection::Both,
            2,
            50,
            &cancel,
        );
        assert!(!cg.cancelled);
        assert!(!cg.nodes.is_empty());

        cancel.store(true, Ordering::Relaxed);
        let cg_cancelled = index.call_graph(
            &program,
            some_method,
            CallGraphDirection::Both,
            2,
            50,
            &cancel,
        );
        assert!(cg_cancelled.cancelled);
    }

    #[test]
    fn indexes_try_catch_handlers_and_strings_on_real_fixtures() {
        let (_raw, artifact) = load_fixture_index("java-trycatch.dex");
        let entries = artifact.dex_entries().unwrap();
        let mut program = Program::new();
        for entry in &entries {
            program
                .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
                .unwrap();
        }
        program.finish().unwrap();
        program.build_xrefs();

        let index = Level1Index::build(&program, &entries, Vec::new());

        // At least one exception type must have a CatchHandler declaration ref.
        let has_catch_ref = index.decl_refs_to_type.values().any(|refs| {
            refs.iter()
                .any(|r| matches!(r.kind, DeclRefKind::CatchHandler { .. }))
        });
        assert!(
            has_catch_ref,
            "expected catch_handler decl refs in java-trycatch.dex"
        );

        // String search with glob mode on java-strings.dex.
        let (_raw_s, art_s) = load_fixture_index("java-strings.dex");
        let entries_s = art_s.dex_entries().unwrap();
        let mut prog_s = Program::new();
        for entry in &entries_s {
            prog_s
                .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
                .unwrap();
        }
        prog_s.finish().unwrap();
        prog_s.build_xrefs();
        let idx_s = Level1Index::build(&prog_s, &entries_s, Vec::new());
        let all_strs = idx_s.search_strings(&prog_s, "*", StringMatchMode::Glob, false, 50, None);
        assert!(!all_strs.items.is_empty());
        assert!(!all_strs.truncated);
    }

    #[test]
    fn detects_kotlin_classes_on_kotlin_fixture() {
        let (_raw, artifact) = load_fixture_index("kotlin-classes.dex");
        let entries = artifact.dex_entries().unwrap();
        let mut program = Program::new();
        for entry in &entries {
            program
                .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
                .unwrap();
        }
        program.finish().unwrap();
        program.build_xrefs();

        let index = Level1Index::build(&program, &entries, Vec::new());
        let kt_classes = index.list_classes(
            &program,
            &ClassFilter {
                has_kotlin: Some(true),
                ..ClassFilter::default()
            },
            None,
            100,
            None,
        );
        assert!(!kt_classes.items.is_empty(), "expected Kotlin classes");
    }

    #[test]
    fn signature_scanner_extracts_nested_and_inner_class_types() {
        let mut syms = Symbols::new();
        let list_ty = syms.intern_type("Ljava/util/List;").unwrap();
        let outer_ty = syms.intern_type("Lcom/foo/Outer;").unwrap();
        let inner_ty = syms.intern_type("Lcom/foo/Outer$Inner;").unwrap();
        let bar_ty = syms.intern_type("Lcom/foo/Bar;").unwrap();
        let bound_ty = syms.intern_type("Lcom/foo/Bound;").unwrap();
        let ex_ty = syms.intern_type("Lcom/foo/MyEx;").unwrap();
        let ignored_tvar = syms.intern_type("LTVAR;").unwrap();

        let sig = "<TL:Lcom/foo/Bound;>(Ljava/util/List<+Lcom/foo/Outer<TTL;>.Inner<[Lcom/foo/Bar;>;>;)V^Lcom/foo/MyEx;";
        let mut found = Vec::new();
        extract_signature_class_types(&syms, sig, &mut found);
        assert!(found.contains(&bound_ty));
        assert!(found.contains(&list_ty));
        assert!(found.contains(&outer_ty));
        assert!(found.contains(&inner_ty));
        assert!(found.contains(&bar_ty));
        assert!(found.contains(&ex_ty));
        assert!(!found.contains(&ignored_tvar));
    }

    fn write_uleb128(out: &mut Vec<u8>, mut val: u32) {
        loop {
            let mut byte = (val & 0x7f) as u8;
            val >>= 7;
            if val != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if val == 0 {
                break;
            }
        }
    }

    fn align4(out: &mut Vec<u8>) {
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }

    fn adler32(data: &[u8]) -> u32 {
        let mut a: u32 = 1;
        let mut b: u32 = 0;
        for &byte in data {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        (b << 16) | a
    }

    /// Builds a minimal valid DEX v035 binary defining `classes: &[(class_desc, super_desc)]`
    /// plus an optional static `run()V` method on the first class executing `const-string v0, literal; return-void`.
    fn build_minimal_dex(
        classes: &[(&str, &str)],
        first_class_const_string: Option<&str>,
    ) -> Vec<u8> {
        let mut strings: BTreeSet<&str> = BTreeSet::new();
        let mut types: BTreeSet<&str> = BTreeSet::new();
        for &(c, s) in classes {
            strings.insert(c);
            strings.insert(s);
            types.insert(c);
            types.insert(s);
        }
        if let Some(lit) = first_class_const_string {
            strings.insert(lit);
            strings.insert("V");
            strings.insert("run");
            types.insert("V");
        }
        let strings: Vec<&str> = strings.into_iter().collect();
        let types: Vec<&str> = types.into_iter().collect();
        let str_idx = |s: &str| strings.iter().position(|&x| x == s).unwrap() as u32;
        let type_idx = |t: &str| types.iter().position(|&x| x == t).unwrap() as u32;

        let has_method = first_class_const_string.is_some();
        let mut buf = vec![0u8; 0x70];

        // Tables in header-order: string_ids, type_ids, proto_ids, method_ids, class_defs.
        let string_ids_off = buf.len() as u32;
        buf.resize(buf.len() + strings.len() * 4, 0);

        let type_ids_off = buf.len() as u32;
        for &t in &types {
            buf.extend_from_slice(&str_idx(t).to_le_bytes());
        }

        let (proto_ids_size, proto_ids_off) = if has_method {
            let off = buf.len() as u32;
            buf.extend_from_slice(&str_idx("V").to_le_bytes()); // shorty_idx
            buf.extend_from_slice(&type_idx("V").to_le_bytes()); // return_type_idx
            buf.extend_from_slice(&0u32.to_le_bytes()); // parameters_off
            (1u32, off)
        } else {
            (0u32, 0u32)
        };

        let (method_ids_size, method_ids_off) = if has_method {
            let off = buf.len() as u32;
            let cls_ty = type_idx(classes[0].0) as u16;
            buf.extend_from_slice(&cls_ty.to_le_bytes()); // class_idx
            buf.extend_from_slice(&0u16.to_le_bytes()); // proto_idx
            buf.extend_from_slice(&str_idx("run").to_le_bytes()); // name_idx
            (1u32, off)
        } else {
            (0u32, 0u32)
        };

        let class_defs_off = buf.len() as u32;
        buf.resize(buf.len() + classes.len() * 32, 0);

        // Data section starts here.
        align4(&mut buf);
        let data_off = buf.len() as u32;

        // string_data_items
        let string_data_off = buf.len() as u32;
        let mut str_offs = Vec::with_capacity(strings.len());
        for &s in &strings {
            str_offs.push(buf.len() as u32);
            write_uleb128(&mut buf, s.chars().count() as u32);
            buf.extend_from_slice(s.as_bytes());
            buf.push(0);
        }
        for (i, off) in str_offs.iter().enumerate() {
            let pos = string_ids_off as usize + i * 4;
            buf[pos..pos + 4].copy_from_slice(&off.to_le_bytes());
        }

        // Optional code_item + class_data_item for first class.
        let mut code_item_off = 0u32;
        let mut class_data_off = 0u32;
        if let Some(lit) = first_class_const_string {
            align4(&mut buf);
            code_item_off = buf.len() as u32;
            buf.extend_from_slice(&1u16.to_le_bytes()); // registers_size
            buf.extend_from_slice(&0u16.to_le_bytes()); // ins_size
            buf.extend_from_slice(&0u16.to_le_bytes()); // outs_size
            buf.extend_from_slice(&0u16.to_le_bytes()); // tries_size
            buf.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
            buf.extend_from_slice(&3u32.to_le_bytes()); // insns_size (3 code units)
            buf.extend_from_slice(&0x001au16.to_le_bytes()); // const-string v0, string@BBBB
            buf.extend_from_slice(&(str_idx(lit) as u16).to_le_bytes());
            buf.extend_from_slice(&0x000eu16.to_le_bytes()); // return-void

            class_data_off = buf.len() as u32;
            write_uleb128(&mut buf, 0); // static_fields
            write_uleb128(&mut buf, 0); // instance_fields
            write_uleb128(&mut buf, 1); // direct_methods
            write_uleb128(&mut buf, 0); // virtual_methods
            write_uleb128(&mut buf, 0); // method_idx_diff = 0
            write_uleb128(&mut buf, 0x9); // ACC_PUBLIC | ACC_STATIC
            write_uleb128(&mut buf, code_item_off);
        }

        // Fill class_defs.
        for (i, &(c, s)) in classes.iter().enumerate() {
            let pos = class_defs_off as usize + i * 32;
            let cdata = if i == 0 { class_data_off } else { 0 };
            let fields = [
                type_idx(c),
                0x1u32, // ACC_PUBLIC
                type_idx(s),
                0u32,        // interfaces_off
                0xffff_ffff, // source_file_idx = NO_INDEX
                0u32,        // annotations_off
                cdata,       // class_data_off
                0u32,        // static_values_off
            ];
            for (j, word) in fields.iter().enumerate() {
                buf[pos + j * 4..pos + (j + 1) * 4].copy_from_slice(&word.to_le_bytes());
            }
        }

        // Map list.
        align4(&mut buf);
        let map_off = buf.len() as u32;
        let mut map_items: Vec<(u16, u32, u32)> = vec![
            (0x0000, 1, 0),
            (0x0001, strings.len() as u32, string_ids_off),
            (0x0002, types.len() as u32, type_ids_off),
        ];
        if has_method {
            map_items.push((0x0003, proto_ids_size, proto_ids_off));
            map_items.push((0x0005, method_ids_size, method_ids_off));
        }
        map_items.push((0x0006, classes.len() as u32, class_defs_off));
        map_items.push((0x2002, strings.len() as u32, string_data_off));
        if has_method {
            map_items.push((0x2001, 1, code_item_off));
            map_items.push((0x2000, 1, class_data_off));
        }
        map_items.push((0x1000, 1, map_off));

        buf.extend_from_slice(&(map_items.len() as u32).to_le_bytes());
        for (ty, size, off) in map_items {
            buf.extend_from_slice(&ty.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&off.to_le_bytes());
        }

        let file_size = buf.len() as u32;
        let data_size = file_size - data_off;

        // Populate header.
        buf[0..8].copy_from_slice(b"dex\n035\0");
        buf[32..36].copy_from_slice(&file_size.to_le_bytes());
        buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
        buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        buf[52..56].copy_from_slice(&map_off.to_le_bytes());
        buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        buf[60..64].copy_from_slice(&string_ids_off.to_le_bytes());
        buf[64..68].copy_from_slice(&(types.len() as u32).to_le_bytes());
        buf[68..72].copy_from_slice(&type_ids_off.to_le_bytes());
        buf[72..76].copy_from_slice(&proto_ids_size.to_le_bytes());
        buf[76..80].copy_from_slice(&proto_ids_off.to_le_bytes());
        buf[88..92].copy_from_slice(&method_ids_size.to_le_bytes());
        buf[92..96].copy_from_slice(&method_ids_off.to_le_bytes());
        buf[96..100].copy_from_slice(&(classes.len() as u32).to_le_bytes());
        buf[100..104].copy_from_slice(&class_defs_off.to_le_bytes());
        buf[104..108].copy_from_slice(&data_size.to_le_bytes());
        buf[108..112].copy_from_slice(&data_off.to_le_bytes());

        let checksum = adler32(&buf[12..]);
        buf[8..12].copy_from_slice(&checksum.to_le_bytes());
        buf
    }

    #[test]
    fn component_bases_detects_direct_and_transitive_activity_subclasses() {
        let dex_bytes = build_minimal_dex(
            &[
                ("Lcom/test/DirectActivity;", "Landroid/app/Activity;"),
                ("Lcom/test/SubActivity;", "Lcom/test/DirectActivity;"),
                ("Lcom/test/PlainHelper;", "Ljava/lang/Object;"),
            ],
            None,
        );
        let dex = dexrs_format::Dex::open(&dex_bytes).unwrap();
        let mut program = Program::new();
        program.add_dex("classes.dex", dex, Role::Primary).unwrap();
        program.finish().unwrap();
        program.build_xrefs();

        let index = Level1Index::build(&program, &[], Vec::new());
        let comps = index.android_components();
        assert!(
            comps.iter().any(|c| {
                c.descriptor.as_ref() == "Lcom/test/DirectActivity;"
                    && c.kind == AndroidComponentKind::Activity
            }),
            "direct Activity subclass must be detected, got: {comps:?}"
        );
        assert!(
            comps.iter().any(|c| {
                c.descriptor.as_ref() == "Lcom/test/SubActivity;"
                    && c.kind == AndroidComponentKind::Activity
            }),
            "transitive Activity subclass must be detected, got: {comps:?}"
        );
        assert!(
            !comps
                .iter()
                .any(|c| c.descriptor.as_ref() == "Lcom/test/PlainHelper;"),
            "non-component class must not be classified"
        );
    }

    #[test]
    fn shadowed_dex_sites_are_filtered_out_of_xrefs_and_string_search() {
        let winner_bytes = build_minimal_dex(
            &[("Lcom/test/Dup;", "Ljava/lang/Object;")],
            Some("winner_secret_str"),
        );
        let shadow_bytes = build_minimal_dex(
            &[("Lcom/test/Dup;", "Ljava/lang/Object;")],
            Some("shadow_secret_str"),
        );

        let dex_win = dexrs_format::Dex::open(&winner_bytes).unwrap();
        let dex_shd = dexrs_format::Dex::open(&shadow_bytes).unwrap();
        let mut program = Program::new();
        program
            .add_dex("classes.dex", dex_win, Role::Primary)
            .unwrap();
        program
            .add_dex("classes2.dex", dex_shd, Role::Primary)
            .unwrap();
        program.finish().unwrap();
        program.build_xrefs();

        let index = Level1Index::build(&program, &[], Vec::new());

        // Winning string has 1 site in search_strings and xrefs_to.
        let win_search = index.search_strings(
            &program,
            "winner_secret_str",
            StringMatchMode::Exact,
            true,
            10,
            None,
        );
        assert_eq!(win_search.items.len(), 1);
        assert_eq!(win_search.items[0].sites.len(), 1);
        let win_sid = win_search.items[0].string_id;
        let win_xrefs = index.xrefs_to(&program, XrefTarget::String(win_sid), false, 10, None);
        assert_eq!(win_xrefs.items.len(), 1);

        // Shadowed string exists in the string pool, but its shadowed DEX site must be filtered out.
        let shd_search = index.search_strings(
            &program,
            "shadow_secret_str",
            StringMatchMode::Exact,
            true,
            10,
            None,
        );
        assert_eq!(shd_search.items.len(), 1);
        assert!(
            shd_search.items[0].sites.is_empty(),
            "shadowed DEX sites must be excluded from search_strings"
        );
        let shd_sid = shd_search.items[0].string_id;
        let shd_xrefs = index.xrefs_to(&program, XrefTarget::String(shd_sid), false, 10, None);
        assert!(
            shd_xrefs.items.is_empty(),
            "shadowed DEX sites must be excluded from xrefs_to"
        );
    }

    #[test]
    fn search_symbols_with_user_renames_matches_level1_renames_and_preserves_pagination() {
        let (_raw, artifact) = load_fixture_index("java-interfaces.dex");
        let entries = artifact.dex_entries().unwrap();
        let mut program = Program::new();
        for entry in &entries {
            program
                .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
                .unwrap();
        }
        program.finish().unwrap();
        program.build_xrefs();

        let index = Level1Index::build(&program, &entries, Vec::new());

        let cls = program.classes().next().unwrap();
        let mid = program
            .classes()
            .flat_map(|c| c.methods.iter().map(|m| m.id))
            .next()
            .unwrap();

        let mut ur = UserRenames::new();
        ur.classes.insert(cls.id, "Level1RenamedClass".into());
        ur.methods.insert(mid, "level1RenamedMethod".into());

        // Exact match on Level-1 class rename when AliasTable is None.
        let cls_hits = index.search_symbols_with_renames(
            "Level1RenamedClass",
            SymbolKindFilter::Class,
            None,
            Some(&ur),
            10,
            None,
        );
        assert_eq!(cls_hits.total, 1);
        assert_eq!(cls_hits.items[0].id, SymbolId::Class(cls.id));
        assert_eq!(
            cls_hits.items[0].printed_name.as_ref(),
            "Level1RenamedClass"
        );
        assert_eq!(cls_hits.items[0].rank, 0);

        // CamelCase match on Level-1 method rename.
        let m_hits = index.search_symbols_with_renames(
            "lRM",
            SymbolKindFilter::Method,
            None,
            Some(&ur),
            10,
            None,
        );
        assert!(
            m_hits.items.iter().any(|h| h.id == SymbolId::Method(mid)
                && h.printed_name.as_ref() == "level1RenamedMethod"
                && h.rank == 2),
            "expected camelCase hit for Level-1 renamed method, got: {:?}",
            m_hits.items
        );

        // Verify top-K pagination matches full sort across multiple pages.
        let full =
            index.search_symbols_with_renames("a", SymbolKindFilter::All, None, None, 0, None);
        let page1 =
            index.search_symbols_with_renames("a", SymbolKindFilter::All, None, None, 3, None);
        assert_eq!(page1.total, full.total);
        assert_eq!(page1.items.as_slice(), &full.items[..page1.items.len()]);
        if let Some(cur) = page1.next_cursor.as_deref() {
            let page2 = index.search_symbols_with_renames(
                "a",
                SymbolKindFilter::All,
                None,
                None,
                3,
                Some(cur),
            );
            assert_eq!(page2.total, full.total);
            assert_eq!(
                page2.items.as_slice(),
                &full.items[page1.items.len()..page1.items.len() + page2.items.len()]
            );
        }
    }
}
