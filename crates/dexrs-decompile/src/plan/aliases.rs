//! The alias table (`docs/DECOMPILE.md` §2, "Aliases"): the printed name of every class,
//! field and method.
//!
//! Classes are keyed by `TypeId`: every nested class of the program (member, local,
//! anonymous, and the synthetic classes rule (2) of the units moves into a unit, which
//! print as members of its top-level class) and every member class of the framework class
//! set has an entry; a top-level class has one when it is renamed or moves to another
//! package. Fields are renamed at their declaration and under every field id that resolves
//! to it; methods by override group, the connected components of the override relation
//! and of the link between an interface method a class must implement and the method it
//! inherits for it. A group that holds a framework or unknown method is never renamed. A
//! new name derives from its key: `C` and the class id, `f` and the field id, `m` and the
//! smallest method id of the group, so every unit agrees.
//!
//! With a name provider (`docs/PLUGINS.md` §4.3) the table asks it for a base name wherever
//! it would print a derived name, after deciding every derived name: classes in `TypeId`
//! order once the class rules have run, fields by declaration in class order once every
//! class alias is decided, and verified accessors in method id order once the method
//! groups are renamed. A proposal passes the rules of the original name it stands in for,
//! the short-name rule included, checked against every name already decided and every
//! original name of its scope (for a field or an accessor, the declaring class's hierarchy:
//! the class, its supertypes, its subtypes and their supertypes); a collision tries the
//! base followed by the key's number, then keeps the derived name. Anonymous classes, which
//! print no name, are not asked about. Each kind of proposal is bounded: the class checks
//! are lookups in an index of the nesting forest, and the hierarchy walks and name lookups
//! of the field and accessor proposals are charged to a work budget past which the
//! remaining proposals keep their derived names.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use dexrs_ast::{
    AliasTable, ClassAlias, ClassNesting, RESTRICTED_IDENTIFIERS, is_java_identifier,
    is_reserved_word,
};
use dexrs_idioms::{DeclRefs, RefKey, StagePlan, referring_classes};
use dexrs_ir::Fuel;
use dexrs_model::{
    ClassDef, ClassId, Enclosing, FieldDef, FieldId, InvokeKind, MethodId, Overridden, Program,
    ProtoId, Resolution, StringId, Symbols, TypeId,
};
use dexrs_plugin::{NameProvider, NameView};

use rayon::prelude::*;

use super::bridges::Bridges;
use super::units::{Membership, Units};
use crate::enum_order::{self, IrSource, Lifter};
use crate::names::binary_name;
use crate::renames::{UserRenames, is_valid_user_identifier};
use crate::stage::StageIrs;

/// The package the unnamed package is printed as when classes of named packages refer to
/// its classes (Java cannot import from the unnamed package).
pub(crate) const DEFAULT_PACKAGE: &str = "defpackage";

/// What the alias table is computed with.
pub(crate) struct AliasOptions<'a> {
    /// What reading one enum's `<clinit>` for its constants' names may lift and analyse,
    /// and what reading one method's IR for an accessor may lift.
    pub lift_budget: u64,
    /// Whether names shorter than 3 or longer than 64 UTF-16 code units are renamed too
    /// (`DecompileOptions::rename_short`, `docs/PLUGINS.md` §6.2).
    pub rename_short: bool,
    /// The run's name provider (`Hooks::names`, `docs/PLUGINS.md` §4.3).
    pub names: Option<&'a dyn NameProvider>,
    /// The Kotlin program plan under `--target kotlin` (`None` under `--target java`):
    /// enables Kotlin unprintable-name renaming (`docs/KOTLIN.md` §5.1) and excludes
    /// `KmProperty` accessors from smart-naming's accessor rule (§7).
    pub kotlin: Option<&'a dexrs_kotlin::KotlinProgram>,
    /// Optional user-specified symbol renames (`docs/DAEMON.md` §3.6).
    pub user_renames: Option<&'a UserRenames>,
}

/// The alias table as a provider reads it (`NameView`, `docs/PLUGINS.md` §4.3): the printed
/// simple name of a class.
pub(crate) struct TableNames<'a> {
    table: &'a AliasTable,
    symbols: &'a Symbols,
}

impl<'a> TableNames<'a> {
    /// The view of `table` over `symbols`.
    pub(crate) const fn new(table: &'a AliasTable, symbols: &'a Symbols) -> Self {
        Self { table, symbols }
    }
}

impl NameView for TableNames<'_> {
    /// The class's simple name as the printer prints it; empty for an id the symbols do
    /// not hold.
    fn class_simple_name(&self, ty: TypeId) -> &str {
        match self.table.class_name(self.symbols, ty).simple {
            Cow::Borrowed(s) => s,
            Cow::Owned(_) => "",
        }
    }
}

/// Builds the alias table, reading the IRs the stage cleaned from `irs`.
pub(crate) fn compute(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    bridges: &Bridges,
    opts: &AliasOptions<'_>,
    irs: &StageIrs<'_>,
) -> AliasTable {
    let mut t = AliasTable::default();
    let short = opts
        .rename_short
        .then(|| ShortRule::new(program, units, irs));
    let short = short.as_ref();
    let kotlin = opts.kotlin.is_some();
    let renamed_classes = classes(program, units, decl_refs, short, kotlin, &mut t);
    framework_classes(program, kotlin, &mut t);
    if let Some(p) = opts.names {
        propose_classes(program, units, p, short, kotlin, &renamed_classes, &mut t);
    }
    if let Some(ur) = opts.user_renames.filter(|u| !u.classes.is_empty()) {
        apply_user_classes(program, units, kotlin, &ur.classes, &mut t);
    }
    let constants = enum_constant_names(program, opts.lift_budget, irs);
    let kept = fields(program, units, decl_refs, &constants, short, kotlin, &mut t);
    // The enum constants named like a root package obscure it in their units; the classes
    // under it are renamed instead where that makes them printable.
    let unit_top = |c: ClassId| units.top.get(c.index()).copied().unwrap_or(c);
    let mut variables: BTreeMap<ClassId, BTreeSet<String>> = BTreeMap::new();
    for (_, class, root) in &kept.constants {
        variables
            .entry(unit_top(*class))
            .or_default()
            .insert(root.clone());
    }
    let stage_refs = irs.run().map(StagePlan::added_refs);
    let obscured = super::obscured::rename(
        program,
        units,
        decl_refs,
        stage_refs,
        &variables,
        super::obscured::Proposals {
            provider: opts.names,
            short,
            kotlin,
        },
        &mut t,
    );
    let mut renamed = kept.renamed;
    let s = program.symbols();
    for (f, class, root) in kept.constants {
        if obscured.unresolved.contains(&(unit_top(class), root)) {
            let original = s
                .get_field(f)
                .and_then(|x| s.get_string(x.name))
                .unwrap_or("");
            t.rename_field(f, &format!("f{}", f.0), original);
            renamed.insert(f);
        }
    }
    // The hierarchy the field, accessor, and user-rename checks share.
    let mut hierarchy = Hierarchy::default();
    if let Some(p) = opts.names {
        let fields = FieldProposals {
            units,
            decl_refs,
            provider: p,
            short,
            kotlin,
        };
        propose_fields(program, &fields, &kept.derived, &mut hierarchy, &mut t);
    }
    if let Some(ur) = opts.user_renames.filter(|u| !u.fields.is_empty()) {
        apply_user_fields(
            program,
            units,
            decl_refs,
            kotlin,
            &ur.fields,
            &mut hierarchy,
            &mut renamed,
            &mut t,
        );
    }
    resolve_renamed_fields(program, &renamed, &mut t);
    let mut accessors = opts
        .names
        .filter(|p| p.infers_accessors())
        .map(|p| Accessors {
            provider: p,
            irs,
            lift_budget: opts.lift_budget,
            short,
            kotlin: opts.kotlin,
        });
    let user_methods = opts.user_renames.map(|u| &u.methods);
    methods(
        program,
        bridges,
        short,
        kotlin,
        accessors.as_mut(),
        user_methods,
        &mut hierarchy,
        &mut t,
    );
    t
}

/// The rename of short and long names (`DecompileOptions::rename_short`, `docs/DECOMPILE.md`
/// §2, `docs/PLUGINS.md` §6.2): a class, field or method whose name is shorter than 3 or
/// longer than 64 UTF-16 code units is renamed to its derived name, except an override
/// group holding a framework method, a constructor or static initialiser, an enum constant,
/// a native method and the class declaring one (JNI binds by name), a field of a class that
/// is `java.io.Serializable`, and a class whose dotted binary name, or a member whose name,
/// equals a loaded string: one a `const-string` instruction loads, or a `Text` constant the
/// IR stage folded (a reflective lookup would no longer find it). A class that encloses such
/// a class, or one declaring a native method, at any depth keeps its name too: a nested
/// class's binary name starts with its enclosing class's (`p.Ab$Ld`), so renaming `Ab`
/// would change the name a `Class.forName` looks up and the JNI symbols the native methods
/// bind to. It also leaves alone a record's components: an instance field of a record class
/// and a method of it without parameters named like one. A component's name is its
/// field's, its accessor's and its canonical constructor parameter's (JLS §8.10.3), which
/// two derived names would part, and `Class.getRecordComponents` returns it at run time.
pub(crate) struct ShortRule<'a> {
    /// The strings some `const-string` loads, by their (lossy) text.
    loaded: BTreeSet<&'a str>,
    /// The IR stage's run, for the `Text` constants it folded.
    run: Option<&'a crate::stage::StageRun>,
    /// The classes that keep their names: those declaring a native method or whose dotted
    /// binary name is loaded, and every class they are nested in by the units' nesting,
    /// which the printed binary names follow.
    protected: BTreeSet<ClassId>,
    /// The names of the instance fields of every record class, by class: its components'
    /// names, which an accessor shares.
    components: BTreeMap<ClassId, BTreeSet<&'a str>>,
    /// `java.io.Serializable`, when the program names it.
    serializable: Option<TypeId>,
    /// Whether each class is serializable, for every class asked about and every class
    /// passed on the way up its superclass chain.
    serializable_classes: RefCell<BTreeMap<TypeId, bool>>,
    /// Whether each interface list names `java.io.Serializable` or an interface whose own
    /// list does, at any depth, for every list explored.
    serializable_lists: RefCell<BTreeMap<ListKey, bool>>,
    /// The UTF-16 form of the last text [`loaded`](Self::loaded) looked up among the stage's
    /// texts, reused so that a lookup does not allocate.
    units: RefCell<Vec<u16>>,
}

/// An interface list, as [`ShortRule::reaches_serializable`] remembers it: a defined class's
/// list by its identity (the classes of one entry that share an `interfaces_off` share one
/// list, which is then explored once), a framework class's list by the class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ListKey {
    /// The address of a defined class's list, which the program holds for the rule's
    /// lifetime; only identity is read from it.
    Defined(usize),
    /// The list of the framework class of this type, or the empty list of a type that
    /// neither an entry nor the framework defines.
    Framework(TypeId),
}

impl ListKey {
    /// The key of the list class `ty` declares.
    fn of(program: &Program<'_>, ty: TypeId) -> Self {
        match program.class(ty) {
            Some(def) => Self::Defined(Arc::as_ptr(&def.interfaces).cast::<TypeId>().addr()),
            None => Self::Framework(ty),
        }
    }
}

/// The interfaces class `ty` declares: a defined class's own list, else the framework
/// class's (what `Program::class_decl` gives), else none.
fn interface_list(program: &Program<'_>, ty: TypeId) -> Arc<[TypeId]> {
    match program.class(ty) {
        Some(def) => Arc::clone(&def.interfaces),
        None => program
            .class_decl(ty)
            .map_or_else(|| Arc::from([]), |d| Arc::from(d.interfaces)),
    }
}

/// One interface list of the region [`ShortRule::reaches_serializable`] explores.
struct ListNode {
    /// The list's key.
    key: ListKey,
    /// The interfaces it names.
    list: Arc<[TypeId]>,
    /// Whether it reaches `java.io.Serializable`, as far as known.
    reaches: bool,
    /// The lists of the region that name an interface declaring this list.
    named_by: Vec<usize>,
}

impl<'a> ShortRule<'a> {
    /// The rule over `program` with its `units`, with the stage's folded strings from `irs`.
    pub(crate) fn new(program: &'a Program<'_>, units: &Units, irs: &StageIrs<'a>) -> Self {
        let s = program.symbols();
        let loaded = s
            .string_ids()
            .filter(|&id| !program.xrefs_to_string(id).is_empty())
            .filter_map(|id| s.get_string(id))
            .collect();
        let components = program
            .classes()
            .filter(|c| is_record(program, c))
            .map(|c| {
                let names = c
                    .fields
                    .iter()
                    .filter(|f| !f.access.is_static())
                    .filter_map(|f| s.get_field(f.id).and_then(|x| s.get_string(x.name)))
                    .collect();
                (c.id, names)
            })
            .collect();
        let mut rule = Self {
            loaded,
            run: irs.run(),
            protected: BTreeSet::new(),
            components,
            serializable: s.lookup_type("Ljava/io/Serializable;"),
            serializable_classes: RefCell::new(BTreeMap::new()),
            serializable_lists: RefCell::new(BTreeMap::new()),
            units: RefCell::new(Vec::new()),
        };
        let seeds: Vec<ClassId> = program
            .classes()
            .filter(|c| {
                c.methods.iter().any(|m| m.access.is_native())
                    || rule.loaded(&binary_name(s, c.ty).replace('/', "."))
            })
            .map(|c| c.id)
            .collect();
        for c in seeds {
            // Up the nesting to the unit's top-level class, stopping at a class already
            // protected (its own chain is): every step protects one more class, so all the
            // walks together visit each class once.
            let mut at = c;
            for _ in 0..=units.membership.len() {
                if !rule.protected.insert(at) {
                    break;
                }
                match units.membership.get(at.index()) {
                    Some(
                        Membership::Enclosed(p) | Membership::EnumBody(p) | Membership::Joined(p),
                    ) => at = *p,
                    _ => break,
                }
            }
        }
        rule
    }

    /// Whether `name` is shorter than 3 or longer than 64 UTF-16 code units.
    pub(crate) fn is_short(name: &str) -> bool {
        let n = name.encode_utf16().count();
        !(3..=64).contains(&n)
    }

    /// Whether `text` is a loaded string.
    fn loaded(&self, text: &str) -> bool {
        if self.loaded.contains(text) {
            return true;
        }
        let Some(run) = self.run.filter(|r| r.has_texts()) else {
            return false;
        };
        let mut units = self.units.borrow_mut();
        units.clear();
        units.extend(text.encode_utf16());
        run.loads_text(&units)
    }

    /// Whether the rule renames class `def`, printed under `name`.
    pub(crate) fn class(&self, def: &ClassDef, name: &str) -> bool {
        Self::is_short(name) && !self.protected.contains(&def.id)
    }

    /// Whether the rule would rename a method of a group it may rename, were the method
    /// named `name`: the name is short or long and no loaded string.
    fn renames_method(&self, name: &str) -> bool {
        Self::is_short(name) && !self.loaded(name)
    }

    /// Whether the rule renames field `decl`, named `name`, of class `c`.
    fn field(&self, program: &Program<'_>, c: &ClassDef, decl: &FieldDef, name: &str) -> bool {
        if !Self::is_short(name) || self.loaded(name) {
            return false;
        }
        let constant = c.access.is_enum() && decl.access.is_static() && decl.access.is_enum();
        let component = is_record(program, c) && !decl.access.is_static();
        !constant && !component && !self.is_serializable(program, c.ty)
    }

    /// Whether class `ty` is `java.io.Serializable`: a class among it and its superclasses
    /// ([`Program::superclass_chain`]) lists `java.io.Serializable` or an interface extending
    /// it at any depth ([`superinterfaces`] contains it).
    ///
    /// The walk up the chain stops at the first class whose answer is known, and every class
    /// it passed gets the answer: a class is serializable when its own list reaches
    /// `java.io.Serializable` or its superclass is serializable, and the walk stops at the
    /// first class whose list does. So every class is examined once over the rule, however
    /// deep the hierarchy, and every interface list once
    /// ([`reaches_serializable`](Self::reaches_serializable)).
    fn is_serializable(&self, program: &Program<'_>, ty: TypeId) -> bool {
        let Some(ser) = self.serializable else {
            return false;
        };
        let mut passed = Vec::new();
        let mut answer = false;
        for c in std::iter::once(ty).chain(program.superclass_chain(ty)) {
            let known = self.serializable_classes.borrow().get(&c).copied();
            if let Some(known) = known {
                answer = known;
                break;
            }
            passed.push(c);
            if self.reaches_serializable(program, ser, c) {
                answer = true;
                break;
            }
        }
        let mut known = self.serializable_classes.borrow_mut();
        for c in passed {
            known.insert(c, answer);
        }
        answer
    }

    /// Whether the interface list class `ty` declares names `ser` or an interface whose own
    /// list reaches it, at any depth.
    ///
    /// A list not yet known is explored with every list not yet known that it reaches, and
    /// that region is decided as a whole: a list reaches `ser` when it names `ser` or an
    /// interface whose list is known to reach it, or names an interface whose list in the
    /// region reaches it. Every list of the region is then known, so each list is explored
    /// once over the rule: a cyclic interface graph ends, and a list many interfaces share
    /// costs its length once.
    fn reaches_serializable(&self, program: &Program<'_>, ser: TypeId, ty: TypeId) -> bool {
        let start = ListKey::of(program, ty);
        if let Some(&known) = self.serializable_lists.borrow().get(&start) {
            return known;
        }
        let mut index: BTreeMap<ListKey, usize> = BTreeMap::from([(start, 0)]);
        let mut region = vec![ListNode {
            key: start,
            list: interface_list(program, ty),
            reaches: false,
            named_by: Vec::new(),
        }];
        {
            let known = self.serializable_lists.borrow();
            // Every list joins the region once, so the walk ends after the region's size.
            let mut at = 0;
            while let Some(list) = region.get(at).map(|n| Arc::clone(&n.list)) {
                for &i in list.iter() {
                    let key = ListKey::of(program, i);
                    let reaches = match known.get(&key) {
                        _ if i == ser => true,
                        Some(&k) => k,
                        None => {
                            let next = *index.entry(key).or_insert_with(|| {
                                region.push(ListNode {
                                    key,
                                    list: interface_list(program, i),
                                    reaches: false,
                                    named_by: Vec::new(),
                                });
                                region.len() - 1
                            });
                            if let Some(n) = region.get_mut(next) {
                                n.named_by.push(at);
                            }
                            false
                        }
                    };
                    if reaches {
                        if let Some(n) = region.get_mut(at) {
                            n.reaches = true;
                        }
                    }
                }
                at += 1;
            }
        }
        // From the lists known to reach `ser`, back along the lists naming them.
        let mut work: Vec<usize> = (0..region.len())
            .filter(|&n| region.get(n).is_some_and(|n| n.reaches))
            .collect();
        while let Some(n) = work.pop() {
            let named_by = region
                .get_mut(n)
                .map(|n| std::mem::take(&mut n.named_by))
                .unwrap_or_default();
            for p in named_by {
                if let Some(node) = region.get_mut(p) {
                    if !node.reaches {
                        node.reaches = true;
                        work.push(p);
                    }
                }
            }
        }
        let answer = region.first().is_some_and(|n| n.reaches);
        let mut known = self.serializable_lists.borrow_mut();
        for n in region {
            known.insert(n.key, n.reaches);
        }
        answer
    }

    /// Whether the rule may rename the override group `group`: none of its methods is
    /// native, named like a loaded string or a record component's accessor.
    fn group(&self, program: &Program<'_>, group: &[MethodId]) -> bool {
        group.iter().all(|&m| {
            let name = method_name(program, m);
            let Some((class, def)) = program
                .method_def(m)
                .and_then(|(c, i)| Some((c, c.methods.get(i)?)))
            else {
                return !self.loaded(name);
            };
            !self.loaded(name)
                && !def.access.is_native()
                && !self.is_accessor(program, class, m, name)
        })
    }

    /// Whether method `m`, named `name`, of class `c` is a record component's accessor: `c`
    /// is a record class, the method takes no parameter and an instance field of `c` has its
    /// name.
    fn is_accessor(&self, program: &Program<'_>, c: &ClassDef, m: MethodId, name: &str) -> bool {
        let Some(names) = self.components.get(&c.id) else {
            return false;
        };
        let s = program.symbols();
        let no_params = s
            .get_method(m)
            .and_then(|x| s.get_proto(x.proto))
            .is_some_and(|p| p.params.is_empty());
        no_params && names.contains(name)
    }
}

/// Whether `c` is a record class: its superclass is `java.lang.Record` or d8's
/// `com.android.tools.r8.RecordTag`.
fn is_record(program: &Program<'_>, c: &ClassDef) -> bool {
    let s = program.symbols();
    c.superclass.is_some_and(|sup| {
        matches!(
            s.type_desc(sup),
            "Ljava/lang/Record;" | "Lcom/android/tools/r8/RecordTag;"
        )
    })
}

/// What [`fields`] leaves for the obscured-package rule.
struct KeptFields {
    /// The fields renamed at their declarations.
    renamed: BTreeSet<FieldId>,
    /// The enum constants printed under the name of a root package used in their scope,
    /// with their classes and that root: they keep the name, which `name()` returns.
    constants: Vec<(FieldId, ClassId, String)>,
    /// The fields given their derived name (`f<id>`), none of them an enum constant: those
    /// a name provider is asked about.
    derived: Vec<FieldId>,
}

/// Whether `name` can be an enum constant's alias: a valid name that is no restricted
/// identifier and none of the names a field is always renamed from.
fn is_constant_name(name: &str) -> bool {
    is_valid_name(name)
        && !RESTRICTED_IDENTIFIERS.contains(&name)
        && name != "$assertionsDisabled"
        && !name.starts_with("val$")
}

/// The name each enum constant is created with (`docs/DECOMPILE.md` §2, "Aliases"): for
/// every `ACC_ENUM` class of the program, the string literal its `<clinit>` passes on to
/// `java.lang.Enum(String, int)` for each of its static `ACC_ENUM` fields it assigns a
/// fresh instance ([`enum_order::constant_names`]). R8 renames the fields but keeps the
/// strings, which `name()`, `toString()` and `valueOf` return. Each enum is read on its own
/// lift budget (its `<clinit>` and the constructors of the chain each lifted once), in
/// parallel over the enums and merged in `ClassId` order; an enum whose `<clinit>` does not
/// lift names nothing.
fn enum_constant_names(
    program: &Program<'_>,
    lift_budget: u64,
    irs: &StageIrs<'_>,
) -> BTreeMap<FieldId, String> {
    let s = program.symbols();
    let enums: Vec<&ClassDef> = program.classes().filter(|c| c.access.is_enum()).collect();
    let per_enum: Vec<Vec<(FieldId, String)>> = enums
        .par_iter()
        .map(|def| {
            let constants: BTreeSet<FieldId> = def
                .fields
                .iter()
                .filter(|f| f.access.is_static() && f.access.is_enum())
                .map(|f| f.id)
                .collect();
            if constants.is_empty() {
                return Vec::new();
            }
            let Some(clinit) = def.methods.iter().find(|m| {
                m.code.is_some()
                    && s.get_method(m.id).and_then(|x| s.get_string(x.name)) == Some("<clinit>")
            }) else {
                return Vec::new();
            };
            let lifter = Lifter::new(program, lift_budget, irs);
            let Some(ir) = lifter.ir(clinit.id) else {
                return Vec::new();
            };
            enum_order::constant_names(program, &lifter, &ir, &constants)
                .into_iter()
                .collect()
        })
        .collect();
    per_enum.into_iter().flatten().collect()
}

/// Whether `name` can be printed as a declared name: a Java identifier that is no reserved
/// word.
pub(crate) fn is_valid_name(name: &str) -> bool {
    is_java_identifier(name) && !is_reserved_word(name)
}

/// Whether `name` can be printed as the name of a class: a valid name that is none of the
/// restricted identifiers Java 17 forbids as a type identifier (`var`, `yield`, `record`,
/// `sealed`, `permits`; JLS §3.9, §8.1).
pub(crate) fn is_valid_type_name(name: &str) -> bool {
    is_valid_name(name) && !RESTRICTED_IDENTIFIERS.contains(&name)
}

/// Whether `name` is valid for the run's target: [`is_valid_name`], and under `--target
/// kotlin` also writable in Kotlin (`docs/KOTLIN.md` §5.1: not all underscores or
/// unprintable).
fn is_valid_name_for(name: &str, kotlin: bool) -> bool {
    is_valid_name(name) && (!kotlin || crate::kotlin_plan::is_kotlin_writable(name))
}

/// Like [`is_valid_type_name`] with the Kotlin writability check when `kotlin` is true.
pub(crate) fn is_valid_type_name_for(name: &str, kotlin: bool) -> bool {
    is_valid_type_name(name) && (!kotlin || crate::kotlin_plan::is_kotlin_writable(name))
}

/// The dotted package of binary name `binary` (`com/x/Y` gives `com.x`), with every segment
/// that is no valid name made one: a reserved word gets a leading `_`, and every other
/// character that cannot stand in an identifier becomes `_`. The flag says whether a
/// segment changed.
#[cfg(test)]
pub(crate) fn java_package(binary: &str) -> (String, bool) {
    java_package_for(binary, false)
}

/// Target-aware [`java_package`]: under `--target kotlin` (`kotlin == true`), segments that
/// are not Kotlin-writable (`docs/KOTLIN.md` §5.1, notably all-underscore names like `_` or
/// `__`, or punctuation sanitised to `___`) are prefixed with `p` so every segment is a legal
/// Kotlin package identifier.
pub(crate) fn java_package_for(binary: &str, kotlin: bool) -> (String, bool) {
    let Some((pkg, _)) = binary.rsplit_once('/') else {
        return (String::new(), false);
    };
    let mut changed = false;
    let segs: Vec<String> = pkg
        .split('/')
        .map(|seg| {
            if is_valid_name_for(seg, kotlin) {
                return seg.to_owned();
            }
            changed = true;
            if is_reserved_word(seg) {
                let candidate = format!("_{seg}");
                if !kotlin || crate::kotlin_plan::is_kotlin_writable(&candidate) {
                    return candidate;
                }
                return format!("p{candidate}");
            }
            let mut s: String = seg
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '$' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
                s.insert(0, '_');
            }
            if kotlin && s.chars().all(|c| c == '_') {
                s.insert(0, 'p');
            }
            s
        })
        .collect();
    (segs.join("."), changed)
}

/// The part of a binary name after its last `/`.
pub(crate) fn last_segment(binary: &str) -> &str {
    binary.rsplit_once('/').map_or(binary, |(_, s)| s)
}

/// The new name of class `c`: `C` and its id, with `_` and a number appended while the
/// name is in `taken` (a class of the program may already be called that).
pub(crate) fn class_rename(c: ClassId, taken: &BTreeSet<String>) -> String {
    let base = format!("C{}", c.0);
    if !taken.contains(&base) {
        return base;
    }
    // `taken` holds finitely many names, so one of the first `taken.len() + 1` is free.
    (1..=taken.len().saturating_add(1))
        .map(|k| format!("{base}_{k}"))
        .find(|n| !taken.contains(n))
        .unwrap_or(base)
}

/// Class aliases of the program's classes.
///
/// Top-level classes keep the last segment of their binary name in their package made
/// printable, unless that is no valid type name, names a package, or gives a qualified
/// name another top-level class already prints under (made-printable packages can meet:
/// `a-b/X` and `a_b/X`, or the unnamed package moved to `defpackage`); classes whose package
/// did not change claim their names first. Nested classes are named in a depth-first walk
/// of the nesting forest, each after its enclosing classes and its earlier siblings, with
/// the enclosing classes' names counted along the walk: no class pays for its depth.
/// Returns the classes given their derived name (`C<id>`) that print it, in the order they
/// got it: an anonymous class, which never prints its name, is not among them.
fn classes(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    short: Option<&ShortRule<'_>>,
    kotlin: bool,
    table: &mut AliasTable,
) -> Vec<ClassId> {
    let mut derived: Vec<ClassId> = Vec::new();
    let symbols = program.symbols();
    let count = units.membership.len();
    // Packages of the top-level classes; the unnamed package moves to `defpackage` when a
    // class of a named package refers to one of its classes.
    let mut unnamed_tops = Vec::new();
    let named_package: Vec<bool> = program
        .classes()
        .map(|def| binary_name(symbols, def.ty).contains('/'))
        .collect();
    for (def, &named) in program.classes().zip(&named_package) {
        if units.top.get(def.id.index()) == Some(&def.id) && !named {
            unnamed_tops.push(def.id);
        }
    }
    // Every package prefix of a top-level class: a class whose qualified name is one of
    // them would clash with the package (JLS §7.1) and is renamed.
    let mut prefixes: BTreeSet<String> = BTreeSet::new();
    for c in program.classes() {
        if units.top.get(c.id.index()) != Some(&c.id) {
            continue;
        }
        let (pkg, _) = java_package_for(binary_name(symbols, c.ty), kotlin);
        let mut acc = String::new();
        for seg in pkg.split('.').filter(|s| !s.is_empty()) {
            if !acc.is_empty() {
                acc.push('.');
            }
            acc.push_str(seg);
            prefixes.insert(acc.clone());
        }
    }
    let to_default = unnamed_tops.iter().any(|&c| {
        let ty = program.class_by_id(c).ty;
        referring_classes(program, decl_refs, RefKey::Class(ty))
            .iter()
            .any(|r| named_package.get(r.index()).copied().unwrap_or(false))
    });
    // Printed simple names and packages, per class index.
    let mut simple: Vec<Option<String>> = vec![None; count];
    let mut package: Vec<String> = vec![String::new(); count];
    // Top-level classes: those whose package and name print unchanged first, so that a
    // class whose name had to be made printable is the one renamed on a collision.
    let mut tops: Vec<(bool, usize)> = Vec::new();
    for def in program.classes() {
        let i = def.id.index();
        if units.membership.get(i).copied().unwrap_or(Membership::Top) != Membership::Top {
            continue;
        }
        let binary = binary_name(symbols, def.ty);
        let (_, pkg_changed) = java_package_for(binary, kotlin);
        let changed = pkg_changed || !binary.contains('/') && to_default;
        tops.push((changed, i));
    }
    tops.sort_unstable();
    // The simple names each package's classes have, which `C<id>` avoids.
    let mut simple_taken: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for &(_, i) in &tops {
        let Some(def) = u32::try_from(i)
            .ok()
            .and_then(|i| program.get_class_by_id(ClassId(i)))
        else {
            continue;
        };
        let binary = binary_name(symbols, def.ty).to_owned();
        let (mut pkg, _) = java_package_for(&binary, kotlin);
        if pkg.is_empty() && to_default {
            DEFAULT_PACKAGE.clone_into(&mut pkg);
        }
        let last = last_segment(&binary);
        let qualify = |name: &str| {
            if pkg.is_empty() {
                name.to_owned()
            } else {
                format!("{pkg}.{name}")
            }
        };
        if is_valid_type_name_for(last, kotlin) && !prefixes.contains(&qualify(last)) {
            simple_taken.entry(pkg).or_default().insert(last.to_owned());
        }
    }
    // Top-level classes are claimed in `tops` order; a class that loses its name to an
    // earlier one is renamed.
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    for &(_, i) in &tops {
        let Some(id) = u32::try_from(i).ok().map(ClassId) else {
            continue;
        };
        let Some(def) = program.get_class_by_id(id) else {
            continue;
        };
        let binary = binary_name(symbols, def.ty).to_owned();
        let last = last_segment(&binary).to_owned();
        let (mut pkg, pkg_changed) = java_package_for(&binary, kotlin);
        if pkg.is_empty() && to_default {
            DEFAULT_PACKAGE.clone_into(&mut pkg);
        }
        let qualify = |name: &str| {
            if pkg.is_empty() {
                name.to_owned()
            } else {
                format!("{pkg}.{name}")
            }
        };
        let qualified = qualify(&last);
        let rename = !is_valid_type_name_for(&last, kotlin)
            || prefixes.contains(&qualified)
            || short.is_some_and(|r| r.class(def, &last))
            || !claimed.insert(qualified.clone());
        let name = if rename {
            let taken = simple_taken.entry(pkg.clone()).or_default();
            let n = class_rename(id, taken);
            taken.insert(n.clone());
            claimed.insert(qualify(&n));
            derived.push(id);
            n
        } else {
            last.clone()
        };
        if rename || pkg_changed || (to_default && !binary.contains('/')) {
            let mut alias = ClassAlias::top_level(&pkg, &name);
            if rename || pkg_changed {
                alias = alias.renamed(&binary.replace('/', "."));
            }
            table.set_class(def.ty, alias);
        }
        if let Some(slot) = package.get_mut(i) {
            *slot = pkg;
        }
        if let Some(slot) = simple.get_mut(i) {
            *slot = Some(name);
        }
    }
    let named = named_outside(program, units, decl_refs);
    // Nested classes, depth first from each top-level class, children in id order.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, m) in units.membership.iter().enumerate() {
        if let Membership::Enclosed(p) | Membership::EnumBody(p) | Membership::Joined(p) = m {
            if let Some(list) = children.get_mut(p.index()) {
                list.push(i);
            }
        }
    }
    // The names of the classes on the walk's path, counted.
    let mut on_path: BTreeMap<String, usize> = BTreeMap::new();
    let mut visited = vec![false; count];
    let mut taken: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for &(_, root) in &tops {
        // Each frame: a class and the index of its next child; entering pushes its name.
        let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
        if let Some(v) = visited.get_mut(root) {
            *v = true;
        }
        if let Some(Some(nm)) = simple.get(root) {
            *on_path.entry(nm.clone()).or_default() += 1;
        }
        while let Some(&mut (at, ref mut next)) = stack.last_mut() {
            let child = children.get(at).and_then(|c| c.get(*next)).copied();
            *next += 1;
            let Some(child) = child else {
                if let Some(Some(nm)) = simple.get(at) {
                    if let Some(n) = on_path.get_mut(nm) {
                        *n -= 1;
                        if *n == 0 {
                            on_path.remove(nm);
                        }
                    }
                }
                stack.pop();
                continue;
            };
            if visited.get(child).copied().unwrap_or(true) {
                continue;
            }
            if let Some(v) = visited.get_mut(child) {
                *v = true;
            }
            if nested_alias(
                program,
                units,
                short,
                kotlin,
                &named,
                child,
                at,
                &on_path,
                &mut taken,
                &mut simple,
                &mut package,
                table,
            ) {
                if let Some(c) = u32::try_from(child).ok().map(ClassId) {
                    derived.push(c);
                }
            }
            if let Some(Some(nm)) = simple.get(child) {
                *on_path.entry(nm.clone()).or_default() += 1;
            }
            stack.push((child, 0));
        }
    }
    derived
}

/// The local and anonymous classes (by their declarations, rule (1) of the units placing
/// them) whose type or members a class outside their enclosing class names: a class of
/// another unit (R8's type strengthening retypes fields, parameters and returns to an
/// anonymous class, and its inlining moves code naming it), or a class of the unit not
/// nested in the enclosing one; their own nested classes count as inside. A class that
/// reads a field typed as one or calls a method returning one names it too, since its
/// printed code declares the value it gets. Java can name such a class only as a member
/// of its enclosing class (`docs/DECOMPILE.md` §9, §10 step 3), so its alias nests it as
/// one and finish places it so. A reference is any of [`referring_classes`] (instructions,
/// method handles and declarations). Computed in parallel over the candidates; each walk
/// up the nesting is bounded.
fn named_outside(program: &Program<'_>, units: &Units, decl_refs: &DeclRefs) -> BTreeSet<ClassId> {
    let candidates: Vec<(ClassId, ClassId)> = units
        .membership
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let Membership::Enclosed(outer) = *m else {
                return None;
            };
            let id = ClassId(u32::try_from(i).ok()?);
            let d = program.class_decl(program.get_class_by_id(id)?.ty)?;
            (d.simple_name.is_none() || matches!(d.enclosing, Enclosing::Method(_)))
                .then_some((id, outer))
        })
        .collect();
    // Whether class `r` is `outer` or nested in it, by the units' nesting.
    let within = |mut r: ClassId, outer: ClassId| {
        for _ in 0..MAX_NESTING_WALK {
            if r == outer {
                return true;
            }
            match units.membership.get(r.index()) {
                Some(Membership::Enclosed(p) | Membership::EnumBody(p) | Membership::Joined(p)) => {
                    r = *p;
                }
                _ => return false,
            }
        }
        false
    };
    // The fields typed as a candidate and the methods returning one (arrays of it
    // included): a class reading such a field or calling such a method holds a value of
    // the type, which its printed code names (a local's declaration, a cast).
    let s = program.symbols();
    let index: BTreeMap<TypeId, usize> = candidates
        .iter()
        .enumerate()
        .map(|(k, &(id, _))| (program.class_by_id(id).ty, k))
        .collect();
    let candidate_of = |t: TypeId| s.element_type(t).and_then(|e| index.get(&e).copied());
    let mut carriers: Vec<Vec<RefKey>> = vec![Vec::new(); candidates.len()];
    for c in program.classes() {
        for f in &c.fields {
            if let Some(k) = s.get_field(f.id).and_then(|x| candidate_of(x.ty)) {
                if let Some(list) = carriers.get_mut(k) {
                    list.push(RefKey::Field(f.id));
                }
            }
        }
        for m in &c.methods {
            let ret = s
                .get_method(m.id)
                .and_then(|x| s.get_proto(x.proto))
                .map(|p| p.ret);
            if let Some(k) = ret.and_then(candidate_of) {
                if let Some(list) = carriers.get_mut(k) {
                    list.push(RefKey::Method(m.id));
                }
            }
        }
    }
    candidates
        .par_iter()
        .zip(carriers.par_iter())
        .filter(|&(&(id, outer), carried)| {
            let ty = program.class_by_id(id).ty;
            std::iter::once(RefKey::Class(ty))
                .chain(carried.iter().copied())
                .any(|key| {
                    referring_classes(program, decl_refs, key)
                        .into_iter()
                        .any(|r| r != id && !within(r, outer))
                })
        })
        .map(|(&(id, _), _)| id)
        .collect()
}

/// How many enclosing classes a walk up the nesting visits at most.
const MAX_NESTING_WALK: usize = 256;

/// The alias of nested class `i`, enclosed in class `outer`, with the names of its
/// enclosing classes counted in `on_path` and the member names each outer class's members
/// took in `taken`. Returns whether it gave the class its derived name (`C<id>`) and the
/// class prints it: an anonymous class's name is never printed, so a name provider is
/// not asked about it (`docs/PLUGINS.md` §4.3).
#[allow(
    clippy::too_many_arguments,
    reason = "the walk's state, shared by every nested class"
)]
fn nested_alias(
    program: &Program<'_>,
    units: &Units,
    short: Option<&ShortRule<'_>>,
    kotlin: bool,
    named: &BTreeSet<ClassId>,
    i: usize,
    outer: usize,
    on_path: &BTreeMap<String, usize>,
    taken: &mut BTreeMap<usize, BTreeSet<String>>,
    simple: &mut [Option<String>],
    package: &mut [String],
    table: &mut AliasTable,
) -> bool {
    let symbols = program.symbols();
    let (Some(id), Some(outer_id)) = (
        u32::try_from(i).ok().map(ClassId),
        u32::try_from(outer).ok().map(ClassId),
    ) else {
        return false;
    };
    let Some(def) = program.get_class_by_id(id) else {
        return false;
    };
    let binary = binary_name(symbols, def.ty).to_owned();
    let last = last_segment(&binary).to_owned();
    let membership = units.membership.get(i).copied().unwrap_or(Membership::Top);
    let decl = program.class_decl(def.ty);
    let outside = named.contains(&id);
    let (nesting, own) = match (&membership, &decl) {
        (Membership::Joined(_) | Membership::EnumBody(_), _) | (_, None) => {
            (ClassNesting::Member, Some(last.clone()))
        }
        (_, Some(d)) => {
            let named = d.simple_name.as_deref().map(str::to_owned);
            let nesting = match (&d.enclosing, &named) {
                // A local or anonymous class named outside its enclosing class can only be
                // named as a member there (finish places it so).
                (_, None) | (Enclosing::Method(_), Some(_)) if outside => ClassNesting::Member,
                (_, None) => ClassNesting::Anonymous,
                (Enclosing::Method(_), Some(_)) => ClassNesting::Local,
                _ => ClassNesting::Member,
            };
            // A class without an `InnerClass` annotation keeps its binary name's last
            // segment.
            let named = if d.nested { named } else { Some(last.clone()) };
            (nesting, named)
        }
    };
    let pkg = package.get(outer).cloned().unwrap_or_default();
    let siblings = taken.entry(outer).or_default();
    let (name, derived) = match &own {
        Some(nm)
            if is_valid_type_name_for(nm, kotlin)
                && !on_path.contains_key(nm)
                && (nesting != ClassNesting::Member || !siblings.contains(nm))
                && !short.is_some_and(|r| r.class(def, nm)) =>
        {
            (nm.clone(), false)
        }
        _ => (class_rename(id, siblings), true),
    };
    if nesting == ClassNesting::Member {
        siblings.insert(name.clone());
    }
    let outer_ty = program.class_by_id(outer_id).ty;
    let mut alias = ClassAlias::member(&pkg, outer_ty, &name);
    alias.nesting = nesting;
    if own.as_deref() != Some(name.as_str()) {
        alias = alias.renamed(&binary.replace('/', "."));
    }
    table.set_class(def.ty, alias);
    if let Some(slot) = package.get_mut(i) {
        *slot = pkg;
    }
    if let Some(slot) = simple.get_mut(i) {
        *slot = Some(name);
    }
    derived && nesting != ClassNesting::Anonymous
}

/// Member class aliases of the framework class set's classes.
fn framework_classes(program: &Program<'_>, kotlin: bool, t: &mut AliasTable) {
    let Some(set) = program.framework() else {
        return;
    };
    let s = program.symbols();
    for c in set.classes() {
        let Some(ty) = s.lookup_type(c.descriptor()) else {
            continue;
        };
        if program.is_defined(ty) {
            continue;
        }
        let Some(decl) = program.class_decl(ty) else {
            continue;
        };
        let (Enclosing::Class(outer), Some(name)) = (&decl.enclosing, &decl.simple_name) else {
            continue;
        };
        if !decl.nested {
            continue;
        }
        let (pkg, _) = java_package_for(binary_name(s, ty), kotlin);
        t.set_class(ty, ClassAlias::member(&pkg, *outer, name));
    }
}

/// The first segments of every package of a defined or framework class: a field named
/// like one obscures the qualified names that start with it (JLS §6.4.2).
fn root_packages(program: &Program<'_>) -> BTreeSet<String> {
    let s = program.symbols();
    let mut out: BTreeSet<String> = ["java", "javax", "android", "dalvik", "kotlin"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    for c in program.classes() {
        if let Some((root, _)) = binary_name(s, c.ty).split_once('/') {
            out.insert(root.to_owned());
        }
    }
    if let Some(set) = program.framework() {
        for c in set.classes() {
            let d = c.descriptor();
            let d = d.strip_prefix('L').unwrap_or(d);
            if let Some((root, _)) = d.split_once('/') {
                out.insert(root.to_owned());
            }
        }
    }
    out
}

/// Field renames at their declarations: an enum constant whose `<clinit>` creates it with
/// another name (`constants`) takes that name; then two fields of one class with one name
/// (a constant's claimed name counts first), names that are no valid identifiers,
/// `$assertionsDisabled` and `val$<name>`, and a field named like a root package that a
/// qualified name in the field's scope starts with ([`root_scopes`]) get `f` and their id.
/// An enum constant (a static `ACC_ENUM` field of an `ACC_ENUM` class) named like a root
/// package keeps its name, which `name()`, `toString()` and `valueOf` return: it is listed
/// for the obscured-package rule, which renames the classes under the root instead, or
/// reports that it cannot. [`resolve_renamed_fields`] then renames the ids resolving to the
/// renamed declarations.
fn fields(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    constants: &BTreeMap<FieldId, String>,
    short: Option<&ShortRule<'_>>,
    kotlin: bool,
    t: &mut AliasTable,
) -> KeptFields {
    let s = program.symbols();
    let roots = root_packages(program);
    // Fields named like a root package, by root: renamed only where the root is used.
    let mut by_root: Vec<(FieldId, TypeId, String)> = Vec::new();
    let mut kept: Vec<(FieldId, ClassId, String)> = Vec::new();
    let mut renamed: BTreeSet<FieldId> = BTreeSet::new();
    let mut derived: Vec<FieldId> = Vec::new();
    for c in program.classes() {
        let mut ids: BTreeSet<FieldId> = BTreeSet::new();
        // Each declaration once, the first of a repeated id.
        let fields: Vec<&FieldDef> = c.fields.iter().filter(|d| ids.insert(d.id)).collect();
        // The names the class's fields print under, claimed in turn: enum constants with
        // their creation name first, so that a field R8 gave that name yields it.
        let mut taken: BTreeSet<&str> = BTreeSet::new();
        let mut claimed: BTreeMap<FieldId, &str> = BTreeMap::new();
        for d in &fields {
            if let Some(n) = constants.get(&d.id).map(String::as_str) {
                if is_constant_name(n) && taken.insert(n) {
                    claimed.insert(d.id, n);
                }
            }
        }
        for &decl in &fields {
            let f = decl.id;
            let Some(sym) = s.get_field(f) else {
                continue;
            };
            let name = s.get_string(sym.name).unwrap_or("");
            let printed = if let Some(&n) = claimed.get(&f) {
                if n != name {
                    t.rename_field(f, n, name);
                    renamed.insert(f);
                }
                n
            } else {
                let duplicate = !taken.insert(name);
                if duplicate
                    || !is_valid_name_for(name, kotlin)
                    || name == "$assertionsDisabled"
                    || name.starts_with("val$")
                    || short.is_some_and(|r| r.field(program, c, decl, name))
                {
                    t.rename_field(f, &format!("f{}", f.0), name);
                    renamed.insert(f);
                    if !is_enum_constant(c, f) {
                        derived.push(f);
                    }
                    continue;
                }
                name
            };
            if roots.contains(printed) {
                if is_enum_constant(c, f) {
                    kept.push((f, c.id, printed.to_owned()));
                } else {
                    by_root.push((f, c.ty, printed.to_owned()));
                }
            }
        }
    }
    if !by_root.is_empty() {
        let used: BTreeSet<String> = by_root.iter().map(|(_, _, r)| r.clone()).collect();
        let scopes = root_scopes(program, units, decl_refs, &used);
        for (f, class, root) in by_root {
            if scopes
                .get(&root)
                .is_some_and(|marked| marked.contains(&class))
            {
                let original = s
                    .get_field(f)
                    .and_then(|x| s.get_string(x.name))
                    .unwrap_or("");
                t.rename_field(f, &format!("f{}", f.0), original);
                renamed.insert(f);
                derived.push(f);
            }
        }
    }
    KeptFields {
        renamed,
        constants: kept,
        derived,
    }
}

/// Whether field `f` is an enum constant of class `c`: a static `ACC_ENUM` field of an
/// `ACC_ENUM` class.
fn is_enum_constant(c: &ClassDef, f: FieldId) -> bool {
    c.access.is_enum()
        && c.fields
            .iter()
            .any(|d| d.id == f && d.access.is_static() && d.access.is_enum())
}

/// Renames every field id that resolves to a declaration of `renamed` (one naming it
/// through a subclass, say) after it.
fn resolve_renamed_fields(program: &Program<'_>, renamed: &BTreeSet<FieldId>, t: &mut AliasTable) {
    if renamed.is_empty() {
        return;
    }
    let s = program.symbols();
    for f in s.field_ids() {
        if renamed.contains(&f) || program.field_def(f).is_some() {
            continue;
        }
        let decl = match program.resolve_field(f) {
            Resolution::Defined { class, def }
            | Resolution::DefinedInSuper {
                found: class, def, ..
            } => program
                .get_class_by_id(class)
                .and_then(|c| c.fields.get(def))
                .map(|d| d.id),
            _ => None,
        };
        let Some(decl_id) = decl.filter(|d| renamed.contains(d)) else {
            continue;
        };
        let Some(new) = t.field(decl_id).map(|a| a.name.clone()) else {
            continue;
        };
        let original = s
            .get_field(f)
            .and_then(|x| s.get_string(x.name))
            .unwrap_or("")
            .to_owned();
        t.rename_field(f, &new, &original);
        if t.is_user_renamed_field(decl_id) {
            t.mark_user_field(f);
        }
    }
}

/// The root package (first segment) of class type `ty`'s binary name, when it has a
/// package.
fn root_of<'p>(program: &'p Program<'_>, ty: TypeId) -> Option<&'p str> {
    let d = program.symbols().type_desc(ty);
    let d = d.strip_prefix('L')?;
    d.split_once('/').map(|(root, _)| root)
}

/// For each root package of `roots`, the classes in whose scope a qualified name starting
/// with it may print (JLS §6.4.2: a variable obscures a package in an expression name such
/// as the qualifier `a.b.C.m()`): every class whose code or declarations refer to a class
/// of a package under the root (an instruction naming the class or one of its members, a
/// method handle, a declaration), every class it is nested in, and every supertype of
/// those, whose fields are in scope there. The walks stop at what is already marked, so
/// each root costs one pass over the program's references and classes.
fn root_scopes(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    roots: &BTreeSet<String>,
) -> BTreeMap<String, BTreeSet<TypeId>> {
    let s = program.symbols();
    // The classes, methods and fields under each root.
    let mut types: BTreeMap<&str, Vec<TypeId>> = BTreeMap::new();
    for ty in s.type_ids() {
        if let Some(r) = root_of(program, ty).filter(|r| roots.contains(*r)) {
            types.entry(r).or_default().push(ty);
        }
    }
    let mut methods: BTreeMap<&str, Vec<MethodId>> = BTreeMap::new();
    for m in s.method_ids() {
        if let Some(r) = s
            .get_method(m)
            .and_then(|x| root_of(program, x.class))
            .filter(|r| roots.contains(*r))
        {
            methods.entry(r).or_default().push(m);
        }
    }
    let mut fields: BTreeMap<&str, Vec<FieldId>> = BTreeMap::new();
    for f in s.field_ids() {
        if let Some(r) = s
            .get_field(f)
            .and_then(|x| root_of(program, x.class))
            .filter(|r| roots.contains(*r))
        {
            fields.entry(r).or_default().push(f);
        }
    }
    let site_class = |site: &dexrs_model::Site| -> Option<ClassId> {
        program.class_id(s.get_method(site.method)?.class)
    };
    // Each root on its own: in parallel, merged in root order.
    let roots: Vec<&String> = roots.iter().collect();
    roots
        .par_iter()
        .map(|&root| {
            let mut referring: BTreeSet<ClassId> = BTreeSet::new();
            for &ty in types.get(root.as_str()).into_iter().flatten() {
                referring.extend(program.xrefs_to_type(ty).iter().filter_map(site_class));
                referring.extend(decl_refs.of(RefKey::Class(ty)).iter().copied());
            }
            for &m in methods.get(root.as_str()).into_iter().flatten() {
                referring.extend(program.xrefs_to_method(m).iter().filter_map(site_class));
                referring.extend(
                    program
                        .handle_refs_to_method(m)
                        .iter()
                        .filter_map(site_class),
                );
            }
            for &f in fields.get(root.as_str()).into_iter().flatten() {
                referring.extend(program.xrefs_to_field(f).iter().filter_map(site_class));
                referring.extend(
                    program
                        .handle_refs_to_field(f)
                        .iter()
                        .filter_map(site_class),
                );
            }
            (root.clone(), scope_of(program, units, referring))
        })
        .collect()
}

/// The types in whose scope the classes `referring` lie: each class, every class it is
/// nested in, and every supertype of those, each walk stopping at what is marked already.
fn scope_of(
    program: &Program<'_>,
    units: &Units,
    referring: BTreeSet<ClassId>,
) -> BTreeSet<TypeId> {
    let mut lexical_done: BTreeSet<ClassId> = BTreeSet::new();
    let mut marked: BTreeSet<TypeId> = BTreeSet::new();
    for x in referring {
        // The class and every class it is nested in.
        let mut at = Some(x);
        while let Some(c) = at {
            if !lexical_done.insert(c) {
                break;
            }
            let Some(def) = program.get_class_by_id(c) else {
                break;
            };
            // Its supertypes, up to what is marked already.
            let mut stack = vec![def.ty];
            while let Some(t) = stack.pop() {
                if !marked.insert(t) {
                    continue;
                }
                if let Some(d) = program.class_decl(t) {
                    stack.extend(
                        d.superclass
                            .into_iter()
                            .chain(d.interfaces.iter().copied())
                            .filter(|u| !marked.contains(u)),
                    );
                }
            }
            at = match units.membership.get(c.index()) {
                Some(Membership::Enclosed(p) | Membership::EnumBody(p) | Membership::Joined(p)) => {
                    Some(*p)
                }
                _ => None,
            };
        }
    }
    marked
}

/// The name of method `m`.
fn method_name<'s>(program: &'s Program<'_>, m: MethodId) -> &'s str {
    let s = program.symbols();
    s.get_method(m)
        .and_then(|x| s.get_string(x.name))
        .unwrap_or("")
}

/// Method renames by override group, at the declarations and under every id resolving to
/// a renamed declaration. With `accessors`, a verified accessor among the renamed methods
/// is named after its field ([`name_accessors`]) before the ids resolving to it are.
#[allow(
    clippy::too_many_arguments,
    reason = "method alias planning with optional smart accessors, user renames, and shared hierarchy"
)]
fn methods(
    program: &Program<'_>,
    bridges: &Bridges,
    short: Option<&ShortRule<'_>>,
    kotlin: bool,
    accessors: Option<&mut Accessors<'_, '_, '_, '_>>,
    user_methods: Option<&BTreeMap<MethodId, Box<str>>>,
    hierarchy: &mut Hierarchy,
    t: &mut AliasTable,
) {
    let s = program.symbols();
    let has_user = user_methods.is_some_and(|m| !m.is_empty());
    let mut seeds: BTreeSet<MethodId> = BTreeSet::new();
    // The methods the short-name rule would rename, by group once the groups are known.
    let mut short_seeds: BTreeSet<MethodId> = BTreeSet::new();
    let mut duplicates: Vec<Vec<MethodId>> = Vec::new();
    for c in program.classes() {
        let mut by_params: BTreeMap<(StringId, Box<[TypeId]>), Vec<MethodId>> = BTreeMap::new();
        let mut ids: BTreeSet<MethodId> = BTreeSet::new();
        for m in &c.methods {
            if !ids.insert(m.id) {
                continue;
            }
            let Some(sym) = s.get_method(m.id) else {
                continue;
            };
            let name = s.get_string(sym.name).unwrap_or("");
            if name == "<init>" || name == "<clinit>" {
                continue;
            }
            if !is_valid_name_for(name, kotlin)
                || name == "$deserializeLambda$"
                || name.starts_with("lambda$")
            {
                seeds.insert(m.id);
            } else if short.is_some() && ShortRule::is_short(name) {
                short_seeds.insert(m.id);
            }
            if bridges.target(m.id).is_some() {
                // A regenerated bridge and its target are one source method.
                continue;
            }
            if let Some(p) = s.get_proto(sym.proto) {
                by_params
                    .entry((sym.name, p.params.clone()))
                    .or_default()
                    .push(m.id);
            }
        }
        duplicates.extend(by_params.into_values().filter(|same| same.len() > 1));
    }
    if seeds.is_empty() && duplicates.is_empty() && short_seeds.is_empty() && !has_user {
        return;
    }
    let groups = OverrideGroups::compute(program, bridges);
    if let Some(rule) = short {
        // A group is renamed for its short name only when no method of it is native or named
        // like a loaded string; each group is decided once, under its smallest method id,
        // however many of its methods are short.
        let mut decided: BTreeMap<MethodId, bool> = BTreeMap::new();
        for m in short_seeds {
            let Some(g) = groups.renamable_group(m) else {
                continue;
            };
            let Some(&rep) = g.first() else {
                continue;
            };
            if *decided.entry(rep).or_insert_with(|| rule.group(program, g)) {
                seeds.insert(m);
            }
        }
    }
    // Of methods sharing one parameter list, one keeps its name: the first whose group may
    // not be renamed (it overrides a framework method), else the first; the others are
    // renamed.
    for same in duplicates {
        let keep = same
            .iter()
            .position(|&m| groups.renamable_group(m).is_none())
            .unwrap_or(0);
        seeds.extend(
            same.iter()
                .enumerate()
                .filter(|&(i, _)| i != keep)
                .map(|(_, &m)| m),
        );
    }
    let mut renamed: BTreeSet<MethodId> = BTreeSet::new();
    for seed in seeds {
        if renamed.contains(&seed) {
            continue;
        }
        let Some(group) = groups.renamable_group(seed) else {
            continue;
        };
        let Some(&rep) = group.first() else {
            continue;
        };
        let new = format!("m{}", rep.0);
        for &m in group {
            t.rename_method(m, &new, method_name(program, m));
            renamed.insert(m);
        }
    }
    if !renamed.is_empty() {
        if let Some(a) = accessors {
            name_accessors(program, &groups, &renamed, a, hierarchy, t);
        }
    }
    if let Some(um) = user_methods.filter(|m| !m.is_empty()) {
        apply_user_methods(
            program,
            bridges,
            &groups,
            kotlin,
            um,
            hierarchy,
            &mut renamed,
            t,
        );
    }
    if renamed.is_empty() {
        return;
    }
    let kinds = [
        InvokeKind::Virtual,
        InvokeKind::Interface,
        InvokeKind::Direct,
        InvokeKind::Static,
    ];
    for m in s.method_ids() {
        if renamed.contains(&m) || program.method_def(m).is_some() {
            continue;
        }
        let decl = kinds.iter().find_map(|&k| {
            program
                .resolve_method_def(m, k)
                .and_then(|(c, i)| program.get_class_by_id(c)?.methods.get(i).map(|d| d.id))
        });
        if let Some(d) = decl {
            if let Some(alias) = t.method(d).map(|a| a.name.clone()) {
                t.rename_method(m, &alias, method_name(program, m));
                if t.is_user_renamed_method(d) {
                    t.mark_user_method(m);
                }
            }
        }
    }
}

/// The original simple name of class `i`, as [`nested_alias`] reads it: a member, local or
/// anonymous class its `InnerClass` name (`None` for an anonymous one), any other class the
/// last segment of its binary name.
fn own_name(program: &Program<'_>, units: &Units, i: usize) -> Option<String> {
    let id = ClassId(u32::try_from(i).ok()?);
    let def = program.get_class_by_id(id)?;
    let last = last_segment(binary_name(program.symbols(), def.ty)).to_owned();
    let membership = units.membership.get(i).copied().unwrap_or(Membership::Top);
    match (membership, program.class_decl(def.ty)) {
        (Membership::Top | Membership::Joined(_) | Membership::EnumBody(_), _) | (_, None) => {
            Some(last)
        }
        (_, Some(d)) if d.nested => d.simple_name.as_deref().map(str::to_owned),
        (_, Some(_)) => Some(last),
    }
}

/// The class a class is nested in by the units' nesting, by index.
fn nesting_parent(units: &Units, i: usize) -> Option<usize> {
    match units.membership.get(i)? {
        Membership::Enclosed(p) | Membership::EnumBody(p) | Membership::Joined(p) => {
            Some(p.index())
        }
        Membership::Top => None,
    }
}

/// Class names from the name provider (`docs/PLUGINS.md` §4.3) for the classes `derived`
/// that the class rules gave their derived name and print it, asked in `TypeId` order once
/// every class rule has run. A proposal stands in for the original name, so one the class
/// rules would rename is ignored and the derived name stays: one that is no valid type name
/// (a keyword or a restricted identifier included), one the short-name rule renames
/// (`short`), a nested class's named like an enclosing class, and a top-level class's whose
/// qualified name is a package. A proposal colliding with the printed or original name of
/// another class of its scope (a top-level class's package, a nested class's siblings under
/// the same enclosing class) or of a class nested in it at any depth is resolved by the
/// table's scheme: the base, then the base and the class's number, else the derived name.
///
/// **Cost.** The nesting forest is numbered once by a depth-first walk, each class with the
/// interval of entry numbers its subtree covers ([`NestingIntervals`]). The classes enclosing
/// a class are then the intervals holding its number, and those nested in it the numbers its
/// interval holds, so each check is a lookup by name ([`NameBearers`]) rather than a walk of
/// the enclosing classes or of the subtree: the classes and their names are indexed once, and
/// every proposal costs a few logarithmic lookups whatever the depth.
fn propose_classes(
    program: &Program<'_>,
    units: &Units,
    provider: &dyn NameProvider,
    short: Option<&ShortRule<'_>>,
    kotlin: bool,
    derived: &[ClassId],
    t: &mut AliasTable,
) {
    if derived.is_empty() {
        return;
    }
    let s = program.symbols();
    let mut order: Vec<(TypeId, ClassId)> = derived
        .iter()
        .filter_map(|&c| Some((program.get_class_by_id(c)?.ty, c)))
        .collect();
    order.sort_unstable();
    order.dedup();
    let asked: Vec<Option<Box<str>>> = order
        .par_iter()
        .map(|&(ty, _)| provider.class_base(program, ty))
        .collect();
    if asked.iter().all(Option::is_none) {
        return;
    }
    let count = units.membership.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    for i in 0..count {
        if let Some(p) = nesting_parent(units, i) {
            if let Some(list) = children.get_mut(p) {
                list.push(i);
            }
        }
    }
    let intervals = NestingIntervals::number(units, &children);
    let ty_of = |i: usize| -> Option<TypeId> {
        Some(program.get_class_by_id(ClassId(u32::try_from(i).ok()?))?.ty)
    };
    let printed = |t: &AliasTable, i: usize| -> Option<String> {
        ty_of(i).map(|ty| t.class_name(s, ty).simple.into_owned())
    };
    // The names of each scope: a printed package's top-level classes, keyed by the package,
    // and the classes nested in each class, keyed by its index.
    let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut prefixes: BTreeSet<String> = BTreeSet::new();
    for c in program.classes() {
        let i = c.id.index();
        if nesting_parent(units, i).is_some() {
            continue;
        }
        let name = t.class_name(s, c.ty);
        let set = packages.entry(name.package.to_string()).or_default();
        set.insert(name.simple.to_string());
        set.extend(own_name(program, units, i));
        let (pkg, _) = java_package_for(binary_name(s, c.ty), kotlin);
        let mut acc = String::new();
        for seg in pkg.split('.').filter(|x| !x.is_empty()) {
            if !acc.is_empty() {
                acc.push('.');
            }
            acc.push_str(seg);
            prefixes.insert(acc.clone());
        }
    }
    let mut nested: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for (p, list) in children.iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        let set = nested.entry(p).or_default();
        for &i in list {
            set.extend(printed(t, i));
            set.extend(own_name(program, units, i));
        }
    }
    // Every numbered class under its printed name (what an enclosing class is checked by)
    // and under its printed and original names (what a nested class is checked by).
    let mut bearers = NameBearers::default();
    for i in 0..count {
        let Some(span) = intervals.of(i) else {
            continue;
        };
        if let Some(name) = printed(t, i) {
            bearers.add_printed(&name, span);
        }
        if let Some(name) = own_name(program, units, i) {
            bearers.add_original(&name, span);
        }
    }
    for (&(ty, c), base) in order.iter().zip(asked) {
        let Some(base) = base else {
            continue;
        };
        let Some(alias) = t.class(ty).cloned() else {
            continue;
        };
        let i = c.index();
        // A class outside the numbered forest (none is: the units' nesting is a forest)
        // keeps its derived name.
        let (Some(span), Some(def)) = (intervals.of(i), program.get_class_by_id(c)) else {
            continue;
        };
        let parent = nesting_parent(units, i);
        let package = alias.package.to_string();
        // What the class rules rename: an invalid name, a short one under the short-name
        // rule, a nested class named like an enclosing class, a top-level class whose
        // qualified name is a package.
        let legal = |name: &str| {
            is_valid_type_name_for(name, kotlin)
                && !short.is_some_and(|r| r.class(def, name))
                && !bearers.encloses(name, span)
                && (parent.is_some()
                    || !prefixes.contains(&if package.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{package}.{name}")
                    }))
        };
        if !legal(&base) {
            continue;
        }
        let scope = match parent {
            Some(p) => nested.get(&p),
            None => packages.get(&package),
        };
        let free = |name: &str| {
            legal(name)
                && !scope.is_some_and(|x| x.contains(name))
                && !bearers.nested_in(name, span)
        };
        let numbered = format!("{base}{}", c.0);
        let Some(name) = [base.to_string(), numbered].into_iter().find(|n| free(n)) else {
            continue;
        };
        let slot = match parent {
            Some(p) => nested.entry(p).or_default(),
            None => packages.entry(package).or_default(),
        };
        slot.insert(name.clone());
        bearers.add_printed(&name, span);
        bearers.add_original(&name, span);
        let mut alias = alias;
        alias.simple = name.into();
        t.set_class(ty, alias);
    }
}

/// The classes of the units' nesting forest numbered by a depth-first walk from its roots:
/// each class's entry number and the last entry number of its subtree, so that the classes
/// nested in a class at any depth are those whose numbers its interval holds.
struct NestingIntervals {
    /// Per class index: its entry number and the last of its subtree, `None` for a class
    /// the walk from the roots does not reach.
    spans: Vec<Option<(usize, usize)>>,
}

impl NestingIntervals {
    /// Numbers the forest whose roots are the classes without an enclosing class and whose
    /// edges are `children`. Each class is entered once (a visited flag stops a cycle, which
    /// the units do not have), so the walk is linear in the classes.
    fn number(units: &Units, children: &[Vec<usize>]) -> Self {
        let count = children.len();
        let mut spans: Vec<Option<(usize, usize)>> = vec![None; count];
        let mut next = 0usize;
        for root in 0..count {
            if nesting_parent(units, root).is_some() {
                continue;
            }
            let Some(slot) = spans.get_mut(root) else {
                continue;
            };
            if slot.is_some() {
                continue;
            }
            *slot = Some((next, next));
            next += 1;
            // Each frame: a class and the index of its next child.
            let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
            while let Some(&mut (at, ref mut k)) = stack.last_mut() {
                let child = children.get(at).and_then(|c| c.get(*k)).copied();
                *k += 1;
                let Some(child) = child else {
                    // Leaving `at`: its subtree ends with the last number given.
                    if let Some(Some((_, last))) = spans.get_mut(at) {
                        *last = next.saturating_sub(1);
                    }
                    stack.pop();
                    continue;
                };
                if let Some(slot) = spans.get_mut(child) {
                    if slot.is_none() {
                        *slot = Some((next, next));
                        next += 1;
                        stack.push((child, 0));
                    }
                }
            }
        }
        Self { spans }
    }

    /// The interval of class index `i`.
    fn of(&self, i: usize) -> Option<(usize, usize)> {
        self.spans.get(i).copied().flatten()
    }
}

/// The numbered classes by name ([`NestingIntervals`]): under every name a class prints, the
/// outermost of their intervals, and under every name a class prints or had, their entry
/// numbers. Names are only added (a class's derived name stays listed after a proposal
/// replaces it), which can only refuse more.
#[derive(Default)]
struct NameBearers {
    /// Per printed name: the intervals of the classes printed under it that no other such
    /// class encloses, by entry number. Intervals of a forest are nested or disjoint, so
    /// these are disjoint, and a class is enclosed by a class of the name exactly when it is
    /// by one of them.
    printed: BTreeMap<String, BTreeMap<usize, usize>>,
    /// Per printed or original name: the entry numbers of the classes bearing it.
    any: BTreeMap<String, BTreeSet<usize>>,
}

impl NameBearers {
    /// Records that the class of interval `span` prints as `name`.
    fn add_printed(&mut self, name: &str, (first, last): (usize, usize)) {
        let outer = self.printed.entry(name.to_owned()).or_default();
        // An interval starting at or before `first` that reaches it encloses this one.
        if outer
            .range(..=first)
            .next_back()
            .is_some_and(|(_, &end)| end >= first)
        {
            return;
        }
        let inside: Vec<usize> = outer.range(first..=last).map(|(&k, _)| k).collect();
        for k in inside {
            outer.remove(&k);
        }
        outer.insert(first, last);
    }

    /// Records that the class of interval `span` prints or had `name`.
    fn add_original(&mut self, name: &str, (first, _): (usize, usize)) {
        self.any.entry(name.to_owned()).or_default().insert(first);
    }

    /// Whether a class enclosing the class of interval `span` (at any depth, not the class
    /// itself) prints as `name`.
    fn encloses(&self, name: &str, (first, _): (usize, usize)) -> bool {
        self.printed.get(name).is_some_and(|outer| {
            outer
                .range(..=first)
                .next_back()
                .is_some_and(|(&start, &end)| start < first && end >= first)
        })
    }

    /// Whether a class nested in the class of interval `span` (at any depth) prints or had
    /// `name`.
    fn nested_in(&self, name: &str, (first, last): (usize, usize)) -> bool {
        first < last
            && self
                .any
                .get(name)
                .is_some_and(|set| set.range(first.saturating_add(1)..=last).next().is_some())
    }
}

/// What the field proposals read besides the program: the units and declaration references
/// (for the root-package rule's scopes), the provider, and the short-name rule.
struct FieldProposals<'a> {
    units: &'a Units,
    decl_refs: &'a DeclRefs,
    provider: &'a dyn NameProvider,
    short: Option<&'a ShortRule<'a>>,
    kotlin: bool,
}

/// Field names from the name provider (`docs/PLUGINS.md` §4.3) for the fields `derived`
/// that the field rules gave their derived name (none an enum constant), asked once every
/// class alias is decided, with the table as the provider's view, and decided by
/// declaration in class order. A proposal stands in for the original name, so one the field
/// rules would rename is ignored and the derived name stays: one that is no valid name or is
/// a restricted identifier, `$assertionsDisabled` or `val$..`, one the short-name rule
/// renames, or a root package that a qualified name in the field's scope starts with
/// ([`root_scopes`]).
///
/// A field name's scope is the declaring class's hierarchy, the related types of
/// [`related_types`] (the class, its supertypes, its subtypes and their supertypes,
/// framework classes included): a field printed like a field of a supertype hides it from
/// the class and its subtypes (JLS §8.3), one printed like a subtype's field is hidden there,
/// and one printed like a field a subtype inherits from another supertype makes the simple
/// name ambiguous there (JLS §8.3.3). A static field read by its simple name or through a
/// subclass's name, and a protected framework field, have no cast to restore them. So a
/// proposal colliding with the printed or original name of a field of any related type is
/// resolved by the table's scheme: the base, then the base and the field's number, else the
/// derived name; a class one of whose related types is unknown keeps its fields' derived
/// names. The derived names (`f<id>`) are unique in the program and never collide.
///
/// **Cost.** Each related type's field names are indexed once ([`FieldIndex`]), and each
/// class's related types are walked once ([`Hierarchy`]); every type walked, every field
/// indexed and every type a candidate is looked up in is charged to the stage's work budget
/// ([`PROPOSAL_WORK`]), past which the remaining fields keep their derived names.
fn propose_fields(
    program: &Program<'_>,
    fp: &FieldProposals<'_>,
    derived: &[FieldId],
    hierarchy: &mut Hierarchy,
    t: &mut AliasTable,
) {
    if derived.is_empty() {
        return;
    }
    let s = program.symbols();
    let asked: BTreeMap<FieldId, Box<str>> = {
        let view = TableNames::new(t, s);
        let found: Vec<(FieldId, Option<Box<str>>)> = derived
            .par_iter()
            .map(|&f| (f, fp.provider.field_base(program, &view, f)))
            .collect();
        found
            .into_iter()
            .filter_map(|(f, p)| Some((f, p?)))
            .collect()
    };
    if asked.is_empty() {
        return;
    }
    let candidates = |f: FieldId, base: &str| [base.to_owned(), format!("{base}{}", f.0)];
    let roots = root_packages(program);
    let wanted: BTreeSet<String> = asked
        .iter()
        .flat_map(|(&f, b)| candidates(f, b))
        .filter(|n| roots.contains(n))
        .collect();
    let scopes = if wanted.is_empty() {
        BTreeMap::new()
    } else {
        root_scopes(program, fp.units, fp.decl_refs, &wanted)
    };
    hierarchy.start();
    let mut index = FieldIndex::default();
    for c in program.classes() {
        let mut ids: BTreeSet<FieldId> = BTreeSet::new();
        let fields: Vec<&FieldDef> = c.fields.iter().filter(|d| ids.insert(d.id)).collect();
        if !fields.iter().any(|d| asked.contains_key(&d.id)) {
            continue;
        }
        let Some(related) = hierarchy.related(program, c.ty) else {
            continue;
        };
        for &decl in &fields {
            let f = decl.id;
            let Some(base) = asked.get(&f) else {
                continue;
            };
            let legal = |n: &str| {
                is_constant_name(n)
                    && (!fp.kotlin || crate::kotlin_plan::is_kotlin_writable(n))
                    && !fp.short.is_some_and(|r| r.field(program, c, decl, n))
                    && !(roots.contains(n)
                        && scopes.get(n).is_some_and(|marked| marked.contains(&c.ty)))
            };
            if !legal(base) {
                continue;
            }
            let mut chosen = None;
            for n in candidates(f, base) {
                if !legal(&n) {
                    continue;
                }
                let taken = related
                    .iter()
                    .any(|&ty| index.holds(program, t, hierarchy, ty, &n));
                if !taken {
                    chosen = Some(n);
                    break;
                }
            }
            let Some(name) = chosen else {
                continue;
            };
            let original = s
                .get_field(f)
                .and_then(|x| s.get_string(x.name))
                .unwrap_or("");
            t.rename_field(f, &name, original);
            index.add(c.ty, &name);
        }
    }
}

/// How much work one kind of member proposal (fields, accessors) may do on the hierarchy:
/// one unit for each type a related-types walk visits, for each field or method a type's
/// name index takes in, and for each type a candidate name is looked up in. Past it the
/// remaining proposals of the kind are refused and keep their derived names, as a class
/// whose related types are unknown does. The largest application measured (112,887 classes,
/// with `--rename-short`) used 148,892 units for its fields and 39,742 for its accessors.
const PROPOSAL_WORK: u64 = 4_000_000;

/// The related types ([`related_types`]) of each class the member proposals asked about,
/// walked once and shared by the field and accessor proposals, and what is left of the
/// current kind's work budget ([`PROPOSAL_WORK`]).
#[derive(Default)]
struct Hierarchy {
    /// The related types of each class asked about, `None` when one is unknown or there
    /// are more than [`MAX_RELATED_TYPES`].
    related: BTreeMap<TypeId, Option<Arc<[TypeId]>>>,
    /// The work the current kind of proposal may still do.
    left: u64,
}

impl Hierarchy {
    /// Starts a kind of proposal with the whole budget.
    fn start(&mut self) {
        self.left = PROPOSAL_WORK;
    }

    /// Takes `n` units of work; false, and nothing left, when the budget cannot pay them.
    fn charge(&mut self, n: usize) -> bool {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        if n > self.left {
            self.left = 0;
            return false;
        }
        self.left -= n;
        true
    }

    /// The related types of class `ty`, walked on the first question (a walk the budget
    /// stopped is not remembered); `None` when they are unknown, too many, or the budget is
    /// spent.
    fn related(&mut self, program: &Program<'_>, ty: TypeId) -> Option<Arc<[TypeId]>> {
        if let Some(known) = self.related.get(&ty) {
            return known.clone();
        }
        if self.left == 0 {
            return None;
        }
        match related_types(program, ty, &mut self.left) {
            Walk::Done(set) => {
                let set: Arc<[TypeId]> = set.into_iter().collect();
                self.related.insert(ty, Some(Arc::clone(&set)));
                Some(set)
            }
            Walk::Refused => {
                self.related.insert(ty, None);
                None
            }
            Walk::Spent => None,
        }
    }
}

/// The field names of each type the field proposals looked a name up in: a program class's
/// fields under their printed and their original names, a framework class's by name;
/// `None` for a type neither defines.
#[derive(Default)]
struct FieldIndex {
    names: BTreeMap<TypeId, Option<BTreeSet<Box<str>>>>,
}

impl FieldIndex {
    /// Whether a field of type `ty` is printed or named `name`, or the answer is unknown
    /// (`ty` is neither defined nor in the class set, or the budget is spent). The type's
    /// names are indexed on the first question, charging its field count.
    fn holds(
        &mut self,
        program: &Program<'_>,
        t: &AliasTable,
        hierarchy: &mut Hierarchy,
        ty: TypeId,
        name: &str,
    ) -> bool {
        let names = match self.names.entry(ty) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let names = Self::of(program, t, ty);
                if !hierarchy.charge(names.as_ref().map_or(1, |n| n.len().max(1))) {
                    return true;
                }
                e.insert(names)
            }
        };
        if !hierarchy.charge(1) {
            return true;
        }
        names.as_ref().is_none_or(|n| n.contains(name))
    }

    /// The field names of type `ty`.
    fn of(program: &Program<'_>, t: &AliasTable, ty: TypeId) -> Option<BTreeSet<Box<str>>> {
        let s = program.symbols();
        if let Some(def) = program.class(ty) {
            let mut out = BTreeSet::new();
            for d in &def.fields {
                out.insert(t.field_name(s, d.id).into());
                if let Some(n) = s.get_field(d.id).and_then(|x| s.get_string(x.name)) {
                    out.insert(n.into());
                }
            }
            return Some(out);
        }
        let class = program.framework()?.find(s.type_desc(ty))?;
        Some(class.fields().map(|f| f.name().into()).collect())
    }

    /// Records that a field of type `ty` now prints as `name`.
    fn add(&mut self, ty: TypeId, name: &str) {
        if let Some(Some(names)) = self.names.get_mut(&ty) {
            names.insert(name.into());
        }
    }
}

/// What naming accessors needs (`docs/PLUGINS.md` §6.4): the provider, the IRs with the
/// plan's lift budget, and the short-name rule.
pub(crate) struct Accessors<'p, 'i, 's, 'k> {
    provider: &'p dyn NameProvider,
    irs: &'i StageIrs<'i>,
    lift_budget: u64,
    short: Option<&'s ShortRule<'s>>,
    kotlin: Option<&'k dexrs_kotlin::KotlinProgram>,
}

/// How many types the walk for one class's related types (its supertypes, its subtypes and
/// theirs) visits at most; past it the class's accessors keep their derived names.
const MAX_RELATED_TYPES: usize = 50_000;

/// Names verified trivial accessors `get<Field>`/`set<Field>` (`docs/PLUGINS.md` §6.4): a
/// method of `renamed` whose override group is itself alone, not a constructor, with code
/// and the prototype of an accessor, whose `ir_of` the provider recognises as one. Each is
/// decided in method id order: the name is `get` or `set` and the field's printed name with
/// its first character capitalised (ASCII), refused when the short-name rule would rename it
/// or when it equals the printed name of a method with a matching arity in a related type
/// of its class ([`MethodIndex`]); a refused accessor keeps its derived name. The IRs are
/// read in parallel, each on its own lift budget.
///
/// **Cost.** Each related type's `get`/`set` methods are indexed by printed name once, and
/// each class's related types are walked once ([`Hierarchy`]), so a candidate costs one
/// lookup per related type; the walks, the indexing and the lookups are charged to the
/// stage's work budget ([`PROPOSAL_WORK`]), past which the remaining accessors keep their
/// derived names.
fn name_accessors(
    program: &Program<'_>,
    groups: &OverrideGroups,
    renamed: &BTreeSet<MethodId>,
    a: &mut Accessors<'_, '_, '_, '_>,
    hierarchy: &mut Hierarchy,
    t: &mut AliasTable,
) {
    let s = program.symbols();
    let candidates: Vec<MethodId> = renamed
        .iter()
        .copied()
        .filter(|&m| {
            // Under `--target kotlin` (`docs/KOTLIN.md` §7), do not ask smart-naming's
            // accessor rule about methods that a `KmProperty` names, so their JVM names
            // remain foldable into the property.
            if a.kotlin
                .is_some_and(|kp| crate::kotlin_plan::is_property_member(kp, m))
            {
                return false;
            }
            let alone = groups.renamable_group(m).is_some_and(|g| g == [m]);
            let def = program
                .method_def(m)
                .and_then(|(c, i)| c.methods.get(i))
                .is_some_and(|d| d.code.is_some() && !d.access.is_constructor());
            let shape = s
                .get_method(m)
                .and_then(|x| s.get_proto(x.proto))
                .is_some_and(|p| {
                    let void = s.get_type_string(p.ret).and_then(|x| s.get_string(x)) == Some("V");
                    (p.params.is_empty() && !void) || (p.params.len() == 1 && void)
                });
            alone && def && shape
        })
        .collect();
    if candidates.is_empty() {
        return;
    }
    let found: Vec<Option<dexrs_plugin::Accessor>> = candidates
        .par_iter()
        .map(|&m| {
            let ir = a.irs.ir(program, m, &mut Fuel::new(a.lift_budget))?;
            a.provider.accessor(program, m, &ir)
        })
        .collect();
    hierarchy.start();
    let mut index = MethodIndex::accessors_only();
    for (&m, acc) in candidates.iter().zip(found) {
        let Some(acc) = acc else {
            continue;
        };
        let Some((class, i)) = program.method_def(m) else {
            continue;
        };
        let field = t.field_name(s, acc.field);
        let mut chars = field.chars();
        let Some(first) = chars.next() else {
            continue;
        };
        let prefix = if acc.setter { "set" } else { "get" };
        let name = format!("{prefix}{}{}", first.to_ascii_uppercase(), chars.as_str());
        if !is_constant_name(&name) || a.short.is_some_and(|r| r.renames_method(&name)) {
            continue;
        }
        let Some(related) = hierarchy.related(program, class.ty) else {
            continue;
        };
        let count = arity(program, m);
        let taken = related
            .iter()
            .any(|&ty| index.clashes(program, t, hierarchy, ty, m, &name, count));
        if !taken {
            t.rename_method(m, &name, method_name(program, m));
            let varargs = class.methods.get(i).is_some_and(|d| d.access.is_varargs());
            index.add(class.ty, &name, (m, count, varargs));
        }
    }
}

/// How the walk of [`related_types`] ended.
enum Walk {
    /// The related types.
    Done(BTreeSet<TypeId>),
    /// One of them is neither defined nor in the framework class set, or there are more
    /// than [`MAX_RELATED_TYPES`].
    Refused,
    /// The work budget ran out first.
    Spent,
}

/// The types a renamed member of class `ty` can meet in name lookup (`docs/PLUGINS.md`
/// §4.3): the class, its supertypes, its subtypes and every supertype of those, framework
/// ones included. Refused when one of them is neither defined nor in the framework class
/// set (its members are unknown), or past [`MAX_RELATED_TYPES`]. Every type the walks visit
/// takes one unit of `work`.
fn related_types(program: &Program<'_>, ty: TypeId, work: &mut u64) -> Walk {
    let mut take = || {
        if *work == 0 {
            return false;
        }
        *work -= 1;
        true
    };
    let mut out: BTreeSet<TypeId> = BTreeSet::new();
    // The type and its subtypes, then every supertype of each.
    let mut subtypes: Vec<TypeId> = vec![ty];
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([ty]);
    let mut at = 0;
    while let Some(&t) = subtypes.get(at) {
        at += 1;
        if seen.len() > MAX_RELATED_TYPES {
            return Walk::Refused;
        }
        for &c in program.subclasses(t).iter().chain(program.implementers(t)) {
            if !take() {
                return Walk::Spent;
            }
            let Some(d) = program.get_class_by_id(c) else {
                continue;
            };
            if seen.insert(d.ty) {
                subtypes.push(d.ty);
            }
        }
    }
    let mut stack: Vec<TypeId> = subtypes;
    while let Some(t) = stack.pop() {
        if !take() {
            return Walk::Spent;
        }
        if !out.insert(t) {
            continue;
        }
        if out.len() > MAX_RELATED_TYPES {
            return Walk::Refused;
        }
        let Some(decl) = program.class_decl(t) else {
            return Walk::Refused;
        };
        stack.extend(
            decl.superclass
                .into_iter()
                .chain(decl.interfaces.iter().copied())
                .filter(|x| !out.contains(x)),
        );
    }
    Walk::Done(out)
}

/// The parameter count of method `m`.
fn arity(program: &Program<'_>, m: MethodId) -> usize {
    let s = program.symbols();
    s.get_method(m)
        .and_then(|x| s.get_proto(x.proto))
        .map_or(0, |p| p.params.len())
}

/// One method as [`MethodIndex`] lists it: its id, parameter count and whether it takes
/// variable arity.
type IndexedMethod = (MethodId, usize, bool);

/// The methods of each program class looked up by printed name (restricted to `get`/`set`
/// names for accessor naming, or all non-initialiser methods for user method renames).
struct MethodIndex {
    by_type: BTreeMap<TypeId, BTreeMap<Box<str>, Vec<IndexedMethod>>>,
    accessors_only: bool,
}

impl MethodIndex {
    fn accessors_only() -> Self {
        Self {
            by_type: BTreeMap::new(),
            accessors_only: true,
        }
    }

    fn all() -> Self {
        Self {
            by_type: BTreeMap::new(),
            accessors_only: false,
        }
    }

    fn index_type(
        &mut self,
        program: &Program<'_>,
        t: &AliasTable,
        hierarchy: &mut Hierarchy,
        ty: TypeId,
        def: &ClassDef,
    ) -> Option<&BTreeMap<Box<str>, Vec<IndexedMethod>>> {
        let accessors_only = self.accessors_only;
        match self.by_type.entry(ty) {
            Entry::Occupied(e) => Some(e.into_mut()),
            Entry::Vacant(e) => {
                if !hierarchy.charge(def.methods.len().max(1)) {
                    return None;
                }
                let s = program.symbols();
                let mut names: BTreeMap<Box<str>, Vec<IndexedMethod>> = BTreeMap::new();
                for d in &def.methods {
                    let printed = t.method_name(s, d.id);
                    if printed == "<init>" || printed == "<clinit>" {
                        continue;
                    }
                    if !accessors_only || printed.starts_with("get") || printed.starts_with("set") {
                        names.entry(printed.into()).or_default().push((
                            d.id,
                            arity(program, d.id),
                            d.access.is_varargs(),
                        ));
                    }
                }
                Some(e.insert(names))
            }
        }
    }

    /// Whether a method of type `ty` other than `m` prints as `name` with `count`
    /// parameters, or as a variable-arity method with no more fixed parameters than that
    /// (`docs/PLUGINS.md` §4.3), or the budget is spent. A program class's methods are read
    /// under their printed names, indexed on the first question at the cost of its method
    /// count; a framework class's by name.
    #[allow(
        clippy::too_many_arguments,
        reason = "the lookup's state, the table and the candidate"
    )]
    fn clashes(
        &mut self,
        program: &Program<'_>,
        t: &AliasTable,
        hierarchy: &mut Hierarchy,
        ty: TypeId,
        m: MethodId,
        name: &str,
        count: usize,
    ) -> bool {
        let clash = |params: usize, varargs: bool| {
            params == count || (varargs && params.saturating_sub(1) <= count)
        };
        let Some(def) = program.class(ty) else {
            if !hierarchy.charge(1) {
                return true;
            }
            return program.framework_methods(ty, name).iter().any(|fm| {
                let params =
                    dexrs_ir::split_method_descriptor(&fm.descriptor).map_or(0, |(p, _)| p.len());
                clash(params, fm.decl.access.is_varargs())
            });
        };
        let Some(names) = self.index_type(program, t, hierarchy, ty, def) else {
            return true;
        };
        if !hierarchy.charge(1) {
            return true;
        }
        names.get(name).is_some_and(|list| {
            list.iter()
                .any(|&(id, params, varargs)| id != m && clash(params, varargs))
        })
    }

    /// Whether a method of type `ty` outside `group_set` (and not a regenerated bridge
    /// targeting `group_set`) prints as `name` with a clashing arity or varargs count.
    #[allow(
        clippy::too_many_arguments,
        reason = "hierarchy clash lookup across override group and bridge exclusions"
    )]
    fn clashes_group(
        &mut self,
        program: &Program<'_>,
        t: &AliasTable,
        hierarchy: &mut Hierarchy,
        bridges: &Bridges,
        ty: TypeId,
        group_set: &BTreeSet<MethodId>,
        name: &str,
        count: usize,
        is_varargs: bool,
    ) -> bool {
        let clash = |params: usize, varargs: bool| {
            params == count
                || (varargs && params.saturating_sub(1) <= count)
                || (is_varargs && count.saturating_sub(1) <= params)
        };
        let Some(def) = program.class(ty) else {
            if !hierarchy.charge(1) {
                return true;
            }
            return program.framework_methods(ty, name).iter().any(|fm| {
                let params =
                    dexrs_ir::split_method_descriptor(&fm.descriptor).map_or(0, |(p, _)| p.len());
                clash(params, fm.decl.access.is_varargs())
            });
        };
        let Some(names) = self.index_type(program, t, hierarchy, ty, def) else {
            return true;
        };
        if !hierarchy.charge(1) {
            return true;
        }
        names.get(name).is_some_and(|list| {
            list.iter().any(|&(id, params, varargs)| {
                !group_set.contains(&id)
                    && !bridges
                        .target(id)
                        .is_some_and(|tgt| group_set.contains(&tgt))
                    && clash(params, varargs)
            })
        })
    }

    /// Records that method `entry.0` of program class `ty` now prints as `name`.
    fn add(&mut self, ty: TypeId, name: &str, entry: IndexedMethod) {
        if let Some(names) = self.by_type.get_mut(&ty) {
            names.entry(name.into()).or_default().push(entry);
        }
    }

    /// Updates the index when method `entry.0` of program class `ty` changes from
    /// `old_name` to `new_name`.
    fn rename(&mut self, ty: TypeId, old_name: &str, new_name: &str, entry: IndexedMethod) {
        if let Some(names) = self.by_type.get_mut(&ty) {
            if let Some(list) = names.get_mut(old_name) {
                list.retain(|&(id, _, _)| id != entry.0);
                if list.is_empty() {
                    names.remove(old_name);
                }
            }
            names.entry(new_name.into()).or_default().push(entry);
        }
    }
}

/// The override groups of `docs/DECOMPILE.md` §2: the connected components, built with
/// union-find, of the `overridden_by` relation over every declared method, plus a link,
/// for every class C, between each interface method C must implement and the method of
/// the same name and descriptor C inherits from its superclass chain, plus a link between
/// each bridge javac regenerates and its target (the pair is one source method, §2, so it
/// is renamed or kept as one: the target must keep overriding what the hidden bridge
/// overrode). A component that holds a framework method (with or without a `MethodId`) is
/// tainted and never renamed.
pub(crate) struct OverrideGroups {
    /// Union-find parent per `MethodId` index; a root is its own parent.
    parent: Vec<u32>,
    /// Per root: whether its component holds a framework method.
    tainted: Vec<bool>,
    /// The declared methods of each root's component, in id order.
    members: BTreeMap<u32, Vec<MethodId>>,
}

/// What one declared method or one class contributes to the groups.
#[derive(Default)]
struct Links {
    pairs: Vec<(MethodId, MethodId)>,
    tainted: Vec<MethodId>,
}

impl OverrideGroups {
    /// Computes every group of `program` with the regenerated `bridges`: the links in
    /// parallel over methods and classes, the unions in id order.
    pub(crate) fn compute(program: &Program<'_>, bridges: &Bridges) -> Self {
        let s = program.symbols();
        let n = s.method_count();
        let declared: Vec<MethodId> = {
            let mut v: Vec<MethodId> = program
                .classes()
                .flat_map(|c| c.methods.iter().map(|m| m.id))
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let by_method: Vec<Links> = declared
            .par_iter()
            .map(|&m| {
                let mut l = Links::default();
                for o in program.overridden_by(m) {
                    match o {
                        Overridden::Method(id) if program.method_def(id).is_some() => {
                            l.pairs.push((m, id));
                        }
                        // A framework method with an id, or one the program has no id for.
                        Overridden::Method(_) | Overridden::Framework { .. } => l.tainted.push(m),
                    }
                }
                l
            })
            .collect();
        let classes: Vec<&ClassDef> = program.classes().collect();
        let by_class: Vec<Links> = classes
            .par_iter()
            .map(|c| inherited_links(program, c))
            .collect();
        let mut g = Self {
            parent: (0..u32::try_from(n).unwrap_or(u32::MAX)).collect(),
            tainted: vec![false; n],
            members: BTreeMap::new(),
        };
        for l in by_method.iter().chain(&by_class) {
            for &(a, b) in &l.pairs {
                g.union(a, b);
            }
        }
        for (bridge, target) in bridges.pairs() {
            g.union(bridge, target);
        }
        for l in by_method.iter().chain(&by_class) {
            for &m in &l.tainted {
                if let Some(r) = g.find(m) {
                    if let Some(t) = g.tainted.get_mut(r as usize) {
                        *t = true;
                    }
                }
            }
        }
        for &m in &declared {
            if let Some(r) = g.find(m) {
                g.members.entry(r).or_default().push(m);
            }
        }
        g
    }

    /// The root of `m`'s component (with path halving).
    fn find(&mut self, m: MethodId) -> Option<u32> {
        let mut x = m.0;
        // Every step moves toward the root, so the walk is at most as long as the forest.
        for _ in 0..self.parent.len() {
            let p = *self.parent.get(x as usize)?;
            if p == x {
                return Some(x);
            }
            let gp = *self.parent.get(p as usize)?;
            if let Some(slot) = self.parent.get_mut(x as usize) {
                *slot = gp;
            }
            x = gp;
        }
        Some(x)
    }

    /// Joins the components of `a` and `b`; the smaller root becomes the root.
    fn union(&mut self, a: MethodId, b: MethodId) {
        let (Some(ra), Some(rb)) = (self.find(a), self.find(b)) else {
            return;
        };
        if ra == rb {
            return;
        }
        let (keep, child) = if ra < rb { (ra, rb) } else { (rb, ra) };
        if let Some(slot) = self.parent.get_mut(child as usize) {
            *slot = keep;
        }
    }

    /// The declared methods of `m`'s group, smallest id first, when the group may be
    /// renamed (no framework method in it). A static, private or constructor method is a
    /// group of its own.
    pub(crate) fn renamable_group(&self, m: MethodId) -> Option<&[MethodId]> {
        let mut x = m.0;
        for _ in 0..self.parent.len() {
            let p = *self.parent.get(x as usize)?;
            if p == x {
                break;
            }
            x = p;
        }
        if self.tainted.get(x as usize).copied().unwrap_or(true) {
            return None;
        }
        self.members.get(&x).map(Vec::as_slice)
    }
}

/// Whether an access lets a method take part in overriding.
fn overridable(access: dexrs_model::AccessFlags) -> bool {
    !access.is_static() && !access.is_private() && !access.is_constructor()
}

/// The links class `c` makes between each interface method it must implement and does not
/// declare itself and the method of the same name and descriptor it inherits from its
/// superclass chain; a link reaching a framework method on either side taints the program's
/// method instead.
fn inherited_links(program: &Program<'_>, c: &ClassDef) -> Links {
    let mut out = Links::default();
    if c.access.is_interface() {
        return out;
    }
    let s = program.symbols();
    let set = program.framework();
    let declares_own = |name: StringId, proto: ProtoId| {
        s.find_method(c.ty, name, proto)
            .and_then(|m| program.method_def(m))
            .is_some_and(|(d, _)| d.id == c.id)
    };
    // The first class of the superclass chain declaring `name` and `proto` (by descriptor
    // text for a framework class): `Ok(Some(m))` for a defined one, `Err(())` for a
    // framework one, `Ok(None)` when none does.
    let inherited = |name: &str, name_id: StringId, proto: ProtoId, desc: &str| {
        for sup in program.superclass_chain(c.ty) {
            if let Some(def) = program.class(sup) {
                let found = s.find_method(sup, name_id, proto).and_then(|m| {
                    let (d, i) = program.method_def(m)?;
                    (d.id == def.id && d.methods.get(i).is_some_and(|x| overridable(x.access)))
                        .then_some(m)
                });
                if let Some(m) = found {
                    return Ok(Some(m));
                }
            } else if let Some(fc) = set.and_then(|set| set.find(s.type_desc(sup))) {
                if fc
                    .method(name, desc)
                    .is_some_and(|m| m.access() & (ACC_STATIC | ACC_PRIVATE) == 0)
                {
                    return Err(());
                }
            }
        }
        Ok(None)
    };
    let mut budget = MAX_SUPERTYPE_WALK;
    for i in superinterfaces(program, c.ty, &mut budget) {
        if let Some(idef) = program.class(i) {
            for im in &idef.methods {
                if !overridable(im.access) {
                    continue;
                }
                let Some(sym) = s.get_method(im.id) else {
                    continue;
                };
                if declares_own(sym.name, sym.proto) {
                    continue;
                }
                let name = s.get_string(sym.name).unwrap_or("");
                let desc = s.proto_descriptor(sym.proto);
                match inherited(name, sym.name, sym.proto, &desc) {
                    Ok(Some(m)) => out.pairs.push((im.id, m)),
                    Err(()) => out.tainted.push(im.id),
                    Ok(None) => {}
                }
            }
        } else if let Some(fc) = set.and_then(|set| set.find(s.type_desc(i))) {
            for fm in fc.methods() {
                if fm.access() & (ACC_STATIC | ACC_PRIVATE) != 0 || fm.name().starts_with('<') {
                    continue;
                }
                // A descriptor the program never interned names no method of it.
                let (Some(name_id), Some(proto)) = (
                    s.lookup_string(fm.name()),
                    s.lookup_proto_desc(fm.descriptor()),
                ) else {
                    continue;
                };
                if declares_own(name_id, proto) {
                    continue;
                }
                if let Ok(Some(m)) = inherited(fm.name(), name_id, proto, fm.descriptor()) {
                    out.tainted.push(m);
                }
            }
        }
    }
    out
}

/// JVM `ACC_STATIC`.
const ACC_STATIC: u32 = 0x0008;
/// JVM `ACC_PRIVATE`.
const ACC_PRIVATE: u32 = 0x0002;

/// How many supertypes one class's interface walk visits at most.
const MAX_SUPERTYPE_WALK: usize = 100_000;

/// Every superinterface of `ty`, through its superclasses and the interfaces' own
/// superinterfaces, framework ones included, in discovery order without repeats.
pub(crate) fn superinterfaces(
    program: &Program<'_>,
    ty: TypeId,
    budget: &mut usize,
) -> Vec<TypeId> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue: VecDeque<TypeId> = VecDeque::new();
    let mut classes = vec![ty];
    classes.extend(program.superclass_chain(ty));
    for c in classes {
        if let Some(d) = program.class_decl(c) {
            queue.extend(d.interfaces.iter().copied());
        }
    }
    while let Some(i) = queue.pop_front() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        if !seen.insert(i) {
            continue;
        }
        out.push(i);
        if let Some(d) = program.class_decl(i) {
            queue.extend(d.interfaces.iter().copied());
        }
    }
    out
}

/// Applies analyst-requested class renames (`UserRenames::classes`) in deterministic
/// `ClassId` order, validating identifiers and disambiguating collisions in the class's
/// scope (package for top-level classes; siblings, enclosing classes, and nested classes
/// for member/local classes).
fn apply_user_classes(
    program: &Program<'_>,
    units: &Units,
    kotlin: bool,
    user_classes: &BTreeMap<ClassId, Box<str>>,
    t: &mut AliasTable,
) {
    let s = program.symbols();
    let count = units.membership.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    for i in 0..count {
        if let Some(p) = nesting_parent(units, i) {
            if let Some(list) = children.get_mut(p) {
                list.push(i);
            }
        }
    }
    let mut prefixes: BTreeSet<String> = BTreeSet::new();
    let mut pkg_counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut sibling_counts: BTreeMap<usize, BTreeMap<String, usize>> = BTreeMap::new();
    for c in program.classes() {
        let i = c.id.index();
        let cn = t.class_name(s, c.ty);
        let simple = cn.simple.into_owned();
        if let Some(p) = nesting_parent(units, i) {
            if cn.nesting == ClassNesting::Member {
                *sibling_counts
                    .entry(p)
                    .or_default()
                    .entry(simple)
                    .or_insert(0) += 1;
            }
        } else {
            let pkg = cn.package.into_owned();
            *pkg_counts
                .entry(pkg.clone())
                .or_default()
                .entry(simple)
                .or_insert(0) += 1;
            let mut acc = String::new();
            for seg in pkg.split('.').filter(|x| !x.is_empty()) {
                if !acc.is_empty() {
                    acc.push('.');
                }
                acc.push_str(seg);
                prefixes.insert(acc.clone());
            }
        }
    }
    let dec = |map: &mut BTreeMap<String, usize>, k: &str| {
        if let Some(n) = map.get_mut(k) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                map.remove(k);
            }
        }
    };
    for (&cid, wanted) in user_classes {
        if !is_valid_user_identifier(wanted, true, kotlin) {
            continue;
        }
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        let i = cid.index();
        let cn = t.class_name(s, def.ty);
        if cn.nesting == ClassNesting::Anonymous {
            continue;
        }
        let pkg = cn.package.into_owned();
        let old_simple = cn.simple.into_owned();
        let outer = cn.outer;
        let nesting = cn.nesting;
        let parent = nesting_parent(units, i);
        // Collect names currently printed by enclosing classes and classes nested inside `cid`.
        let mut forbidden: BTreeSet<String> = BTreeSet::new();
        let mut cur = parent;
        for _ in 0..MAX_NESTING_WALK {
            let Some(p) = cur else { break };
            if let Some(pdef) = u32::try_from(p)
                .ok()
                .and_then(|id| program.get_class_by_id(ClassId(id)))
            {
                forbidden.insert(t.class_name(s, pdef.ty).simple.into_owned());
            }
            cur = nesting_parent(units, p);
        }
        let mut stack: Vec<usize> = children.get(i).cloned().unwrap_or_default();
        let mut seen_sub: BTreeSet<usize> = BTreeSet::new();
        while let Some(sub) = stack.pop() {
            if !seen_sub.insert(sub) {
                continue;
            }
            if let Some(sdef) = u32::try_from(sub)
                .ok()
                .and_then(|id| program.get_class_by_id(ClassId(id)))
            {
                forbidden.insert(t.class_name(s, sdef.ty).simple.into_owned());
            }
            if let Some(ch) = children.get(sub) {
                stack.extend(ch.iter().copied());
            }
        }
        // Temporarily remove old simple name from scope counts so renaming to self or swapping works.
        if let Some(p) = parent {
            if nesting == ClassNesting::Member {
                if let Some(m) = sibling_counts.get_mut(&p) {
                    dec(m, &old_simple);
                }
            }
        } else if let Some(m) = pkg_counts.get_mut(&pkg) {
            dec(m, &old_simple);
        }
        let is_free = |cand: &str| -> bool {
            if !is_valid_user_identifier(cand, true, kotlin) || forbidden.contains(cand) {
                return false;
            }
            if let Some(p) = parent {
                nesting != ClassNesting::Member
                    || sibling_counts
                        .get(&p)
                        .is_none_or(|m| m.get(cand).copied().unwrap_or(0) == 0)
            } else {
                let qualified = if pkg.is_empty() {
                    cand.to_owned()
                } else {
                    format!("{pkg}.{cand}")
                };
                !prefixes.contains(&qualified)
                    && pkg_counts
                        .get(&pkg)
                        .is_none_or(|m| m.get(cand).copied().unwrap_or(0) == 0)
            }
        };
        let chosen = disambiguate_user_name(wanted, cid.0, is_free);
        if let Some(p) = parent {
            if nesting == ClassNesting::Member {
                *sibling_counts
                    .entry(p)
                    .or_default()
                    .entry(chosen.clone())
                    .or_insert(0) += 1;
            }
        } else {
            *pkg_counts
                .entry(pkg.clone())
                .or_default()
                .entry(chosen.clone())
                .or_insert(0) += 1;
        }
        let mut alias = match t.class(def.ty).cloned() {
            Some(existing) => existing,
            None => match outer {
                Some(outer_ty) => {
                    let mut member_alias = ClassAlias::member(&pkg, outer_ty, &chosen);
                    member_alias.nesting = nesting;
                    member_alias
                }
                None => ClassAlias::top_level(&pkg, &chosen),
            },
        };
        alias.simple = chosen.clone().into();
        if alias.renamed_from.is_none() {
            let orig_own = own_name(program, units, i);
            if orig_own.as_deref() != Some(chosen.as_str()) {
                alias.renamed_from = Some(binary_name(s, def.ty).replace('/', ".").into());
            }
        }
        t.set_class(def.ty, alias);
    }
}

/// Field-name index for [`apply_user_fields`], keyed by printed name to declaring
/// [`FieldId`]s for program classes so a field never collides with itself while still
/// detecting collisions across the full inheritance hierarchy and framework classes.
#[derive(Default)]
struct UserFieldIndex {
    program: BTreeMap<TypeId, BTreeMap<Box<str>, Vec<FieldId>>>,
    framework: BTreeMap<TypeId, Option<BTreeSet<Box<str>>>>,
}

impl UserFieldIndex {
    fn holds_other(
        &mut self,
        program: &Program<'_>,
        t: &AliasTable,
        hierarchy: &mut Hierarchy,
        ty: TypeId,
        self_fid: FieldId,
        name: &str,
    ) -> bool {
        let s = program.symbols();
        if let Some(def) = program.class(ty) {
            let names = match self.program.entry(ty) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => {
                    if !hierarchy.charge(def.fields.len().max(1)) {
                        return true;
                    }
                    let mut map: BTreeMap<Box<str>, Vec<FieldId>> = BTreeMap::new();
                    for d in &def.fields {
                        let printed = t.field_name(s, d.id);
                        map.entry(printed.into()).or_default().push(d.id);
                    }
                    e.insert(map)
                }
            };
            if !hierarchy.charge(1) {
                return true;
            }
            return names
                .get(name)
                .is_some_and(|list| list.iter().any(|&id| id != self_fid));
        }
        let names = match self.framework.entry(ty) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let set = program
                    .framework()
                    .and_then(|fw| fw.find(s.type_desc(ty)))
                    .map(|c| c.fields().map(|f| f.name().into()).collect::<BTreeSet<_>>());
                if !hierarchy.charge(set.as_ref().map_or(1, |n| n.len().max(1))) {
                    return true;
                }
                e.insert(set)
            }
        };
        if !hierarchy.charge(1) {
            return true;
        }
        names.as_ref().is_none_or(|set| set.contains(name))
    }

    fn rename(&mut self, ty: TypeId, fid: FieldId, old_name: &str, new_name: &str) {
        if let Some(names) = self.program.get_mut(&ty) {
            if let Some(list) = names.get_mut(old_name) {
                list.retain(|&id| id != fid);
                if list.is_empty() {
                    names.remove(old_name);
                }
            }
            names.entry(new_name.into()).or_default().push(fid);
        }
    }
}

/// Best-effort known related types of `ty` (itself, its known subtypes/implementers, and
/// their known supertypes, plus `java.lang.Object` when known) used as a fallback when
/// [`Hierarchy::related`] declines because an unrelated branch has an unknown type.
fn collect_known_related(program: &Program<'_>, ty: TypeId) -> Arc<[TypeId]> {
    let mut subtypes: Vec<TypeId> = vec![ty];
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([ty]);
    let mut at = 0usize;
    while let Some(&t) = subtypes.get(at) {
        at += 1;
        if seen.len() >= MAX_RELATED_TYPES {
            break;
        }
        for &c in program.subclasses(t).iter().chain(program.implementers(t)) {
            let Some(d) = program.get_class_by_id(c) else {
                continue;
            };
            if seen.insert(d.ty) {
                subtypes.push(d.ty);
                if seen.len() >= MAX_RELATED_TYPES {
                    break;
                }
            }
        }
    }
    let mut out: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack: Vec<TypeId> = subtypes;
    while let Some(t) = stack.pop() {
        if out.len() >= MAX_RELATED_TYPES {
            break;
        }
        if !out.insert(t) {
            continue;
        }
        let Some(decl) = program.class_decl(t) else {
            out.remove(&t);
            continue;
        };
        stack.extend(
            decl.superclass
                .into_iter()
                .chain(decl.interfaces.iter().copied())
                .filter(|x| !out.contains(x)),
        );
    }
    let object_ty = program.object_type();
    if program.class_decl(object_ty).is_some() {
        out.insert(object_ty);
    }
    out.insert(ty);
    out.into_iter().collect()
}

/// Whether `ty` has any unresolved/external ancestor in its superclass chain or
/// superinterface closure (or a cyclic/truncated hierarchy).
fn has_unknown_ancestor(program: &Program<'_>, ty: TypeId) -> bool {
    let mut chain = program.superclass_chain(ty);
    if chain.by_ref().any(|t| program.class_decl(t).is_none()) {
        return true;
    }
    if !matches!(chain.end(), Some(dexrs_model::ChainEnd::Root)) {
        return true;
    }
    let mut budget = MAX_SUPERTYPE_WALK;
    let ifaces = superinterfaces(program, ty, &mut budget);
    budget == 0 || ifaces.iter().any(|&i| program.class_decl(i).is_none())
}

/// Applies analyst-requested field renames (`UserRenames::fields`) in deterministic
/// `FieldId` order, validating identifiers, avoiding root-package obscuring and
/// hierarchy field shadowing via [`Hierarchy::related`]/[`UserFieldIndex`], skipping
/// `renamed_from` when `chosen == original`, and recording each renamed declaring field
/// in `renamed` so [`resolve_renamed_fields`] propagates the rename to all resolving
/// subclass references.
#[allow(
    clippy::too_many_arguments,
    reason = "user field alias resolution needs units, decl_refs, shared hierarchy, and alias table"
)]
fn apply_user_fields(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    kotlin: bool,
    user_fields: &BTreeMap<FieldId, Box<str>>,
    hierarchy: &mut Hierarchy,
    renamed: &mut BTreeSet<FieldId>,
    t: &mut AliasTable,
) {
    let s = program.symbols();
    let roots = root_packages(program);
    let wanted_roots: BTreeSet<String> = user_fields
        .values()
        .filter(|n| roots.contains(n.as_ref()))
        .map(ToString::to_string)
        .collect();
    let mut scopes = if wanted_roots.is_empty() {
        BTreeMap::new()
    } else {
        root_scopes(program, units, decl_refs, &wanted_roots)
    };
    hierarchy.start();
    let mut index = UserFieldIndex::default();
    let mut done_fields: BTreeSet<FieldId> = BTreeSet::new();
    for (&fid, wanted) in user_fields {
        if !is_valid_user_identifier(wanted, false, kotlin) {
            continue;
        }
        let Some((c_def, decl_fid)) = resolve_declaring_field(program, fid) else {
            continue;
        };
        if !done_fields.insert(decl_fid) {
            continue;
        }
        let related = hierarchy
            .related(program, c_def.ty)
            .unwrap_or_else(|| collect_known_related(program, c_def.ty));
        let old_printed = t.field_name(s, decl_fid).to_owned();
        let chosen = disambiguate_user_name(wanted, decl_fid.0, |cand| {
            if !is_valid_user_identifier(cand, false, kotlin) {
                return false;
            }
            if roots.contains(cand) {
                let marked = scopes.entry(cand.to_owned()).or_insert_with(|| {
                    let single = BTreeSet::from([cand.to_owned()]);
                    root_scopes(program, units, decl_refs, &single)
                        .remove(cand)
                        .unwrap_or_default()
                });
                if marked.contains(&c_def.ty) {
                    return false;
                }
            }
            !related
                .iter()
                .any(|&ty| index.holds_other(program, t, hierarchy, ty, decl_fid, cand))
        });
        index.rename(c_def.ty, decl_fid, &old_printed, &chosen);
        let original = s
            .get_field(decl_fid)
            .and_then(|x| s.get_string(x.name))
            .unwrap_or("");
        if chosen == original {
            t.clear_field(decl_fid);
            renamed.remove(&decl_fid);
        } else {
            t.rename_field(decl_fid, &chosen, original);
            t.mark_user_field(decl_fid);
            renamed.insert(decl_fid);
        }
    }
}

/// Resolves `fid` to its declaring `(ClassDef, FieldId)` in `program`.
fn resolve_declaring_field<'p>(
    program: &'p Program<'_>,
    fid: FieldId,
) -> Option<(&'p ClassDef, FieldId)> {
    if let Some((c, _)) = program.field_def(fid) {
        return Some((c, fid));
    }
    match program.resolve_field(fid) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => {
            let c = program.get_class_by_id(class)?;
            let decl_id = c.fields.get(def)?.id;
            Some((c, decl_id))
        }
        _ => None,
    }
}

/// Precomputed hierarchy metadata for one member of a user-renamed method override group.
struct UserMethodGroupMember {
    id: MethodId,
    class_ty: TypeId,
    arity: usize,
    varargs: bool,
    related: Arc<[TypeId]>,
    old_printed: String,
}

/// Applies analyst-requested method renames (`UserRenames::methods`) in deterministic
/// `MethodId` order, enforcing identifier validation, refusing `<init>`/`<clinit>`,
/// framework-tainted override groups, and overridable groups with external/unresolved
/// ancestors (`docs/DAEMON.md` §3.6), closing over the override group, disambiguating
/// hierarchy-wide collisions (including `java.lang.Object` and framework supertypes), and
/// skipping `renamed_from` when `chosen == original`.
#[allow(
    clippy::too_many_arguments,
    reason = "user method alias resolution needs bridges, override groups, shared hierarchy, and alias table"
)]
fn apply_user_methods(
    program: &Program<'_>,
    bridges: &Bridges,
    groups: &OverrideGroups,
    kotlin: bool,
    user_methods: &BTreeMap<MethodId, Box<str>>,
    hierarchy: &mut Hierarchy,
    renamed: &mut BTreeSet<MethodId>,
    t: &mut AliasTable,
) {
    let resolve_kinds = [
        InvokeKind::Virtual,
        InvokeKind::Interface,
        InvokeKind::Direct,
        InvokeKind::Static,
    ];
    let object_ty = program.object_type();
    let object_known = program.class_decl(object_ty).is_some();
    hierarchy.start();
    let mut index = MethodIndex::all();
    let mut done_groups: BTreeSet<MethodId> = BTreeSet::new();
    for (&m_key, wanted) in user_methods {
        if !is_valid_user_identifier(wanted, false, kotlin) {
            continue;
        }
        let decl_m = if program.method_def(m_key).is_some() {
            Some(m_key)
        } else {
            resolve_kinds.iter().find_map(|&k| {
                program
                    .resolve_method_def(m_key, k)
                    .and_then(|(c, i)| program.get_class_by_id(c)?.methods.get(i).map(|d| d.id))
            })
        };
        let Some(decl_m) = decl_m else {
            continue;
        };
        let orig = method_name(program, decl_m);
        if orig == "<init>" || orig == "<clinit>" {
            continue;
        }
        let Some(group) = groups.renamable_group(decl_m) else {
            continue;
        };
        if group.iter().any(|&gm| {
            let n = method_name(program, gm);
            n == "<init>" || n == "<clinit>"
        }) {
            continue;
        }
        let Some(&rep) = group.first() else {
            continue;
        };
        if !done_groups.insert(rep) {
            continue;
        }
        // Refuse renaming overridable groups if any declaring class has an unresolved/external
        // ancestor (`docs/DAEMON.md` §3.6).
        let unknown_ancestor = group.iter().any(|&gm| {
            let Some((c_def, idx)) = program.method_def(gm) else {
                return false;
            };
            c_def
                .methods
                .get(idx)
                .is_some_and(|d| overridable(d.access))
                && has_unknown_ancestor(program, c_def.ty)
        });
        if unknown_ancestor {
            continue;
        }
        let group_set: BTreeSet<MethodId> = group.iter().copied().collect();
        let member_info: Vec<UserMethodGroupMember> = group
            .iter()
            .filter_map(|&gm| {
                let (c_def, idx) = program.method_def(gm)?;
                let count = arity(program, gm);
                let is_varargs = c_def
                    .methods
                    .get(idx)
                    .is_some_and(|d| d.access.is_varargs());
                let related = hierarchy
                    .related(program, c_def.ty)
                    .unwrap_or_else(|| collect_known_related(program, c_def.ty));
                let old_printed = t.method_name(program.symbols(), gm).to_owned();
                Some(UserMethodGroupMember {
                    id: gm,
                    class_ty: c_def.ty,
                    arity: count,
                    varargs: is_varargs,
                    related,
                    old_printed,
                })
            })
            .collect();
        let chosen = disambiguate_user_name(wanted, rep.0, |cand| {
            if !is_valid_user_identifier(cand, false, kotlin) {
                return false;
            }
            for info in &member_info {
                let mut hit = info.related.iter().any(|&ty| {
                    index.clashes_group(
                        program,
                        t,
                        hierarchy,
                        bridges,
                        ty,
                        &group_set,
                        cand,
                        info.arity,
                        info.varargs,
                    )
                });
                if !hit && object_known && !info.related.contains(&object_ty) {
                    hit = index.clashes_group(
                        program,
                        t,
                        hierarchy,
                        bridges,
                        object_ty,
                        &group_set,
                        cand,
                        info.arity,
                        info.varargs,
                    );
                }
                if hit {
                    return false;
                }
            }
            true
        });
        for info in member_info {
            index.rename(
                info.class_ty,
                &info.old_printed,
                &chosen,
                (info.id, info.arity, info.varargs),
            );
            let orig_gm = method_name(program, info.id);
            if chosen == orig_gm {
                t.clear_method(info.id);
                renamed.remove(&info.id);
            } else {
                t.rename_method(info.id, &chosen, orig_gm);
                t.mark_user_method(info.id);
                renamed.insert(info.id);
            }
        }
    }
}

/// Picks `wanted` if `is_free(wanted)`, else `wanted_<id>`, else `wanted_<id>_<k>` until free.
fn disambiguate_user_name(wanted: &str, id: u32, mut is_free: impl FnMut(&str) -> bool) -> String {
    if is_free(wanted) {
        return wanted.to_owned();
    }
    let numbered = format!("{wanted}_{id}");
    if is_free(&numbered) {
        return numbered;
    }
    let mut k = 1u32;
    loop {
        let cand = format!("{wanted}_{id}_{k}");
        if is_free(&cand) || k == u32::MAX {
            return cand;
        }
        k = k.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_made_printable() {
        assert_eq!(java_package("com/x/Y"), ("com.x".to_owned(), false));
        assert_eq!(java_package("Y"), (String::new(), false));
        assert_eq!(java_package("a/if/b/C"), ("a._if.b".to_owned(), true));
        assert_eq!(java_package("a/b-c/9/C"), ("a.b_c._9".to_owned(), true));
        // Under --target kotlin, all-underscore package segments (including those sanitised
        // from punctuation) cannot be written even in backticks and get a `p` prefix.
        assert_eq!(java_package_for("_/Foo", true), ("p__".to_owned(), true));
        assert_eq!(java_package_for("__/Foo", true), ("p__".to_owned(), true));
        assert_eq!(java_package_for("---/Foo", true), ("p___".to_owned(), true));
        assert_eq!(
            java_package_for("a/_/b/Foo", true),
            ("a.p__.b".to_owned(), true)
        );
        assert_eq!(
            java_package_for("com/x/Y", true),
            ("com.x".to_owned(), false)
        );
    }

    #[test]
    fn names_that_cannot_be_declared() {
        assert!(is_valid_name("Outer$0"));
        assert!(!is_valid_name("Outer-IA"));
        assert!(!is_valid_name("class"));
        assert!(!is_valid_name("1"));
        assert!(is_valid_name("lambda$main$0"));
    }
}
