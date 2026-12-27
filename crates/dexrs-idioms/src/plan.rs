//! The program-wide plan of `docs/DECOMPILE.md` §2: the units, the alias table and name
//! environment the printer reads, the throws table, the references that no instruction
//! makes, and the framework identity.
//!
//! `dexrs-decompile` computes the parts once per program, deterministically in `ClassId`
//! order, and builds the [`Plan`] with [`Plan::new`]; the plan never changes afterwards and
//! is the only state the units share. The passes read it through
//! [`UnitFacts::plan`](crate::UnitFacts::plan).
//!
//! When an IR stage ran (`docs/PLUGINS.md` §3.3, `docs/DEOBF.md` §1), the plan also holds the
//! stage's results behind [`StagePlan`], a data-only view in this crate's vocabulary that
//! `dexrs-decompile` implements and [`Plan::with_stage`] stores.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

static NEXT_PLAN_ID: AtomicU64 = AtomicU64::new(1);

fn next_plan_id() -> u64 {
    NEXT_PLAN_ID.fetch_add(1, Ordering::Relaxed)
}

use dexrs_ast::{AliasTable, GroupId, NameEnv};
use dexrs_ir::MethodIr;
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Prim, Program, Symbols, TypeId};
<<<<<<< HEAD
=======
use dexrs_types::{PrintedDecls, Type};
>>>>>>> t3/generic-hierarchy-bridges

use crate::class::framework_ctors::ThisKeepingCtors;
use crate::error::{Error, Result};

/// A unit of the plan: its index in [`Plan::units`], which lists the units in the order of
/// their top-level classes' ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitId(pub u32);

impl UnitId {
    /// The id as an index into [`Plan::units`].
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for UnitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unit {}", self.0)
    }
}

/// One unit: a top-level class and every class printed inside it (`docs/DECOMPILE.md` §2,
/// "Units").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitPlan {
    top: ClassId,
    classes: Box<[ClassId]>,
}

impl UnitPlan {
    /// The top-level class; the unit is named after it.
    #[must_use]
    pub const fn top(&self) -> ClassId {
        self.top
    }

    /// Every class of the unit, the top-level one included, in id order.
    #[must_use]
    pub fn classes(&self) -> &[ClassId] {
        &self.classes
    }

    /// Whether `class` belongs to the unit.
    #[must_use]
    pub fn contains(&self, class: ClassId) -> bool {
        self.classes.binary_search(&class).is_ok()
    }
}

/// The parts of one unit, as `dexrs-decompile` computes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitParts {
    /// The top-level class.
    pub top: ClassId,
    /// The classes of the unit, in any order; the top-level class is added when missing.
    pub classes: Vec<ClassId>,
}

/// What the plan knows about the checked exceptions of one method (`docs/DECOMPILE.md` §2,
/// "Throws").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodThrows {
    /// The `throws` clause the method prints: its `Throws` annotation exactly, or else its
    /// computed set reduced to its maximal elements.
    pub printed: Box<[TypeId]>,
    /// Whether [`printed`](Self::printed) comes from a `Throws` annotation.
    pub from_annotation: bool,
    /// The checked exceptions the body can raise uncaught, as the program-wide fixpoint
    /// computed them, in id order.
    pub raised: Box<[TypeId]>,
    /// The checked exceptions of [`raised`](Self::raised) that the method may not declare
    /// because a method it overrides does not declare them (or a supertype of them), in id
    /// order. Legalise rethrows each through the `dexrs$sneaky` helper.
    pub undeclarable: Box<[TypeId]>,
}

/// Which framework class set the program was built with (`docs/DECOMPILE.md` §2,
/// "Framework"); the report shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FrameworkInfo {
    /// The set's label, when it has one.
    pub label: Option<Box<str>>,
    /// How many classes it declares.
    pub classes: usize,
    /// A digest of its bytes, when the caller computed one (the cache key).
    pub digest: Option<Box<str>>,
}

/// What a reference names: a class, a field or a method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefKey {
    /// A class or interface, by its type.
    Class(TypeId),
    /// A field, by the id the reference uses.
    Field(FieldId),
    /// A method, by the id the reference uses.
    Method(MethodId),
}

/// The references no instruction makes, which the reverse-reference index therefore does
/// not hold (`docs/DECOMPILE.md` §2, "References"): for every class, field and method, the
/// classes whose declarations name it. Declarations are method prototypes, field types,
/// superclasses and interfaces, and annotations (annotation types, `Class` and enum element
/// values, reflective field and method values) of a class, its fields, its methods and
/// their parameters.
///
/// `dexrs-decompile` fills it while it computes the plan; [`referring_classes`] adds the
/// instruction sites of the program's index to it.
///
/// [`referring_classes`]: crate::referring_classes
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeclRefs {
    map: BTreeMap<RefKey, Vec<ClassId>>,
}

impl DeclRefs {
    /// An empty table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            map: BTreeMap::new(),
        }
    }

    /// Records that a declaration of class `from` names `key`.
    pub fn add(&mut self, key: RefKey, from: ClassId) {
        let list = self.map.entry(key).or_default();
        if list.last() != Some(&from) {
            list.push(from);
        }
    }

    /// Sorts and deduplicates every entry; [`Plan::new`] calls it.
    pub fn finish(&mut self) {
        for list in self.map.values_mut() {
            list.sort_unstable();
            list.dedup();
        }
    }

    /// The classes whose declarations name `key`, in id order once
    /// [`finish`](Self::finish)ed.
    #[must_use]
    pub fn of(&self, key: RefKey) -> &[ClassId] {
        self.map.get(&key).map_or(&[], Vec::as_slice)
    }

    /// Every entry, in key order.
    pub fn iter(&self) -> impl Iterator<Item = (RefKey, &[ClassId])> {
        self.map.iter().map(|(k, v)| (*k, v.as_slice()))
    }
}

/// The types Java's typing rules name, looked up once in the program's symbols: each is
/// `None` when the program neither references it nor joins a class set that declares it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownTypes {
    /// `java.lang.Object`.
    pub object: Option<TypeId>,
    /// `java.lang.String`.
    pub string: Option<TypeId>,
    /// `java.lang.Class`.
    pub class: Option<TypeId>,
    /// `java.lang.Throwable`.
    pub throwable: Option<TypeId>,
    /// `java.lang.RuntimeException`.
    pub runtime_exception: Option<TypeId>,
    /// `java.lang.Error`.
    pub error: Option<TypeId>,
    /// `java.lang.Iterable`.
    pub iterable: Option<TypeId>,
    /// `java.lang.Enum`.
    pub enum_: Option<TypeId>,
    /// `java.lang.Cloneable`.
    pub cloneable: Option<TypeId>,
    /// `java.io.Serializable`.
    pub serializable: Option<TypeId>,
    /// `java.lang.Void`.
    pub void: Option<TypeId>,
    /// The box classes of `boolean`, `byte`, `char`, `short`, `int`, `long`, `float` and
    /// `double`, in that order.
    pub boxes: [Option<TypeId>; 8],
}

/// The primitives with a box class, in the order of [`KnownTypes::boxes`].
const BOXED: [(Prim, &str); 8] = [
    (Prim::Boolean, "Ljava/lang/Boolean;"),
    (Prim::Byte, "Ljava/lang/Byte;"),
    (Prim::Char, "Ljava/lang/Character;"),
    (Prim::Short, "Ljava/lang/Short;"),
    (Prim::Int, "Ljava/lang/Integer;"),
    (Prim::Long, "Ljava/lang/Long;"),
    (Prim::Float, "Ljava/lang/Float;"),
    (Prim::Double, "Ljava/lang/Double;"),
];

impl KnownTypes {
    /// Looks the types up in `symbols`.
    #[must_use]
    pub fn of(symbols: &Symbols) -> Self {
        let t = |d: &str| symbols.lookup_type(d);
        Self {
            object: t("Ljava/lang/Object;"),
            string: t("Ljava/lang/String;"),
            class: t("Ljava/lang/Class;"),
            throwable: t("Ljava/lang/Throwable;"),
            runtime_exception: t("Ljava/lang/RuntimeException;"),
            error: t("Ljava/lang/Error;"),
            iterable: t("Ljava/lang/Iterable;"),
            enum_: t("Ljava/lang/Enum;"),
            cloneable: t("Ljava/lang/Cloneable;"),
            serializable: t("Ljava/io/Serializable;"),
            void: t("Ljava/lang/Void;"),
            boxes: BOXED.map(|(_, d)| t(d)),
        }
    }

    /// The box class of primitive `p` (`void` has none here; see [`void`](Self::void)).
    #[must_use]
    pub fn box_of(&self, p: Prim) -> Option<TypeId> {
        let i = BOXED.iter().position(|(q, _)| *q == p)?;
        self.boxes.get(i).copied().flatten()
    }

    /// The primitive that box class `ty` holds, `None` for any other type.
    #[must_use]
    pub fn unbox(&self, ty: TypeId) -> Option<Prim> {
        let i = self.boxes.iter().position(|b| *b == Some(ty))?;
        BOXED.get(i).map(|(p, _)| *p)
    }
}

/// The plan's decision that one class is inner (`docs/DECOMPILE.md` §8, inner and local
/// classes row): which synthetic fields and constructor parameters drop. It is made once for
/// the program ([`inner_table()`](crate::inner_table())), so that every unit that creates or
/// extends the class applies the same one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InnerDecision {
    /// The synthetic field holding the outer instance, when the class has one.
    pub outer_field: Option<FieldId>,
    /// The synthetic fields holding captured values, in id order.
    pub captures: Vec<FieldId>,
    /// Per constructor, the parameters that drop (by declaration position, `this` not
    /// counted), in order, each with the field it provides.
    pub dropped: BTreeMap<MethodId, Vec<(usize, FieldId)>>,
}

impl InnerDecision {
    /// Every field that drops: the outer instance, then the captures.
    pub fn fields(&self) -> impl Iterator<Item = FieldId> + '_ {
        self.outer_field.iter().chain(&self.captures).copied()
    }
}

/// The inner-class decisions of the program, by class (`docs/DECOMPILE.md` §8): a class it
/// does not list is not inner.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InnerTable {
    map: BTreeMap<ClassId, InnerDecision>,
}

impl InnerTable {
    /// An empty table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            map: BTreeMap::new(),
        }
    }

    /// Records the decision for `class`, replacing an earlier one.
    pub fn insert(&mut self, class: ClassId, decision: InnerDecision) {
        self.map.insert(class, decision);
    }

    /// The decision for `class`, `None` when the class is not inner.
    #[must_use]
    pub fn get(&self, class: ClassId) -> Option<&InnerDecision> {
        self.map.get(&class)
    }

    /// The classes and their decisions, in id order.
    pub fn iter(&self) -> impl Iterator<Item = (ClassId, &InnerDecision)> {
        self.map.iter().map(|(k, v)| (*k, v))
    }

    /// How many classes the table makes inner.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether the table makes no class inner.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// The plan's view of an IR stage's results (`docs/PLUGINS.md` §3.3): which methods the stage
/// cleaned, the cleaned IRs the plan kept, the comment lines rendered for each cleaned method,
/// the references the cleaned IRs add, and the run's fatal error.
///
/// It is data only: the value holds no hook object, and every answer was computed when the
/// plan was built, so the plan stays a pure function of its inputs. `dexrs-decompile`
/// implements it (its `StageRun`, which also owns the stage's facts, records and report) and
/// reaches its own type again through [`as_any`](Self::as_any); this crate never names a
/// plugin type.
pub trait StagePlan: Send + Sync + fmt::Debug {
    /// The cleaned IR of method `m`, when the stage cleaned it and the plan kept the IR
    /// (`DecompileOptions::keep_stage_irs`); `None` otherwise, and a consumer then reaches the
    /// IR through `dexrs-decompile`'s `ir_of`.
    fn kept_ir(&self, m: MethodId) -> Option<&MethodIr>;

    /// Whether the stage cleaned method `m` (its `ir_of` is a cleaned IR, kept or not).
    fn cleaned(&self, m: MethodId) -> bool;

    /// The comment lines the stage rendered for method `m` when the plan recorded it
    /// (`IrStage::notes`, `docs/DEOBF.md` §12.2), in order; empty when it rendered none.
    fn notes(&self, m: MethodId) -> &[Box<str>];

    /// The references the cleaned IRs make that their lifted IRs do not
    /// (`docs/DEOBF.md` §1.4), already joined to the plan's declaration references.
    fn added_refs(&self) -> &DeclRefs;

    /// The run's fatal error (a JVM helper infrastructure failure, `docs/DEOBF.md` §3.4), the
    /// first in method order, as its message; `None` when the stage met none.
    fn fatal(&self) -> Option<&str>;

    /// The implementation as [`Any`], so that `dexrs-decompile` can reach its own type.
    fn as_any(&self) -> &dyn Any;
}

/// The plan's view of the Kotlin plan (`docs/KOTLIN.md` §2.1), present under
/// `--target kotlin` only: which units print as Kotlin and the file group of each.
///
/// It is data only, on the pattern of [`StagePlan`]: `dexrs-kotlin` implements it for its
/// own plan value, which this crate cannot name, and the Kotlin passes reach that value
/// through [`as_any`](Self::as_any). `dexrs-decompile` reads
/// [`is_kotlin_unit`](Self::is_kotlin_unit) to choose a unit's pass list,
/// [`file_group`](Self::file_group) in `export`, and the rest through `as_any`.
pub trait KotlinPlan: Send + Sync + fmt::Debug {
    /// Whether unit `unit` prints as Kotlin: its final language, after every Java fallback
    /// of `docs/KOTLIN.md` §6.2. The only place that decides (§1.2).
    fn is_kotlin_unit(&self, unit: UnitId) -> bool;

    /// The file group of unit `unit` (`docs/KOTLIN.md` §1.3): the units of one group print
    /// into one `.kt` file. A Java unit, and a Kotlin unit alone in its file, is its own
    /// group.
    fn file_group(&self, unit: UnitId) -> GroupId;

    /// The implementation as [`Any`], so that the Kotlin passes and `dexrs-decompile` can
    /// reach it.
    fn as_any(&self) -> &dyn Any;
}

/// A constructor a class prints for a superclass constructor the program runs directly on a
/// new instance of the class (`docs/DECOMPILE.md` §9, "Constructors R8 removed"):
/// `C(params) { super(params); }`. Code that creates the class keeps naming
/// [`ctor`](Self::ctor), the constructor the instruction calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassedCtor {
    /// The superclass constructor it runs, of any class above the one that prints it.
    pub ctor: MethodId,
    /// Its parameter types (that constructor's), without the markers.
    pub params: Box<[TypeId]>,
    /// Its access modifier, and `ACC_VARARGS` when that constructor has it.
    pub access: AccessFlags,
    /// How many marker parameters it leads with
    /// ([`AliasTable::ctor_markers`](dexrs_ast::AliasTable::ctor_markers)).
    pub markers: u8,
}

/// The parts of a plan, computed by `dexrs-decompile`'s `plan()`.
#[derive(Clone, Debug, Default)]
pub struct PlanParts {
    /// The units, in any order.
    pub units: Vec<UnitParts>,
    /// The printed names of every class, field and method.
    pub aliases: AliasTable,
    /// The name environment of every class.
    pub env: NameEnv,
    /// The throws summary of every method that has one.
    pub throws: BTreeMap<MethodId, MethodThrows>,
    /// The framework class set, `None` when none is joined.
    pub framework: Option<FrameworkInfo>,
    /// The references declarations make.
    pub decl_refs: DeclRefs,
}

/// The access a class prints with because code of another unit names it
/// ([`Plan::class_access`]), when its declared flags allow less.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClassAccess {
    /// Another unit of its package names it: not `private`.
    Package,
    /// A class of another package names it: `public`.
    Public,
}

/// The types a method takes in place of its descriptor's, those a generic supertype
/// requires of it (`docs/DECOMPILE.md` §9), in the type variables of its class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NarrowedMethod {
    /// The parameter types.
    pub params: Box<[Type]>,
    /// The return type, when it differs from the descriptor's.
    pub ret: Option<Type>,
}

/// A bridge or duplicate that does not print: javac writes it again, or every call of it in
/// the printed source reaches the method it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HiddenBridge {
    /// The method it stands for: its declaration when the program defines it.
    pub target: MethodId,
    /// Whether the class inherits the target instead of declaring it.
    pub inherited: bool,
}

/// What names a method a class lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MissingName {
    /// The abstract method of the program, under its printed name.
    Method(MethodId),
    /// An abstract method of the framework.
    Framework(Box<str>),
}

/// An abstract method of a supertype that a concrete class does not implement (R8 removes an
/// implementation it proves uncalled): calling it throws `AbstractMethodError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingMethod {
    /// Its name.
    pub name: MissingName,
    /// Its access modifier.
    pub access: AccessFlags,
    /// The parameter types as the class sees them.
    pub params: Box<[Type]>,
    /// The return type, `Prim(Void)` for `void`.
    pub ret: Type,
}

/// How the class headers, overrides and bridges of the program print, decided per hierarchy
/// (`docs/DECOMPILE.md` §9, "Headers and overrides").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HierarchyPlan {
    /// The classes and methods that print otherwise than their `Signature` says.
    pub decls: PrintedDecls,
    /// The methods that print with the types a generic supertype requires.
    pub narrowed: BTreeMap<MethodId, NarrowedMethod>,
    /// The methods that print with a wider access modifier than their own, that of a method
    /// they override.
    pub access: BTreeMap<MethodId, AccessFlags>,
    /// The bridges and duplicates that do not print.
    pub hidden: BTreeMap<MethodId, HiddenBridge>,
    /// The methods that cannot keep their name beside another method Java would confuse
    /// them with (a `void invoke(T)` next to the bridge implementing `R invoke(T)`): each is
    /// renamed with its override group.
    pub renamed: BTreeSet<MethodId>,
    /// Pairs of unrelated methods of a class and a supertype that Java would take for one
    /// overriding or hiding the other: one of the two is renamed.
    pub confused: Vec<(MethodId, MethodId)>,
    /// The abstract methods each concrete class lacks.
    pub missing: BTreeMap<ClassId, Vec<MissingMethod>>,
}

/// The program-wide plan (`docs/DECOMPILE.md` §2). Immutable once built, `Send + Sync`,
/// shared by every unit.
#[derive(Clone, Debug)]
pub struct Plan {
    instance_id: u64,
    units: Arc<[UnitPlan]>,
    /// For each `ClassId` index, the unit's index plus one; zero for a class in no unit.
    unit_of: Arc<[u32]>,
    aliases: AliasTable,
    env: NameEnv,
    throws: Arc<BTreeMap<MethodId, MethodThrows>>,
    framework: Option<FrameworkInfo>,
    decl_refs: Arc<DeclRefs>,
    known: KnownTypes,
    inner: Option<Arc<InnerTable>>,
    this_keeping: ThisKeepingCtors,
    stage: Option<Arc<dyn StagePlan>>,
    kotlin: Option<Arc<dyn KotlinPlan>>,
    /// The `throws` clause of the constructor `docs/DECOMPILE.md` §9 synthesises for each
    /// class that gets one, `None` when the plan holds no such table.
    synthesised_ctors: Option<Arc<BTreeMap<ClassId, Box<[TypeId]>>>>,
    /// The constructors each class prints for the superclass constructors the program runs on
    /// it directly ([`passed_ctors`](Self::passed_ctors)).
    passed_ctors: Arc<BTreeMap<ClassId, Box<[PassedCtor]>>>,
    /// The classes declaring a constructor some class prints one for.
    passed_from: Arc<BTreeSet<TypeId>>,
    /// The classes other units need wider than declared ([`class_access`](Self::class_access)).
    class_access: Arc<BTreeMap<ClassId, ClassAccess>>,
    /// How the hierarchies print, `None` when nothing decided it.
    hierarchy: Option<Arc<HierarchyPlan>>,
    /// The program's root packages ([`root_packages`](Self::root_packages)), computed on
    /// first use and shared by the plan's clones.
    roots: Arc<OnceLock<BTreeSet<Box<str>>>>,
}

impl Plan {
    /// Builds the plan from its computed parts. The units are ordered by their top-level
    /// classes, which gives each its [`UnitId`]; each unit's classes are sorted and the
    /// top-level class added when missing.
    ///
    /// # Errors
    ///
    /// [`Error::ClassInTwoUnits`] when a class is listed in two units,
    /// [`Error::DuplicateUnit`] when two units have one top-level class, and
    /// [`Error::TooMany`] past `u32::MAX` units or classes.
    pub fn new(program: &Program<'_>, parts: PlanParts) -> Result<Self> {
        let PlanParts {
            units,
            aliases,
            env,
            throws,
            framework,
            mut decl_refs,
        } = parts;
        let mut units: Vec<UnitPlan> = units
            .into_iter()
            .map(|u| {
                let mut classes = u.classes;
                classes.push(u.top);
                classes.sort_unstable();
                classes.dedup();
                UnitPlan {
                    top: u.top,
                    classes: classes.into_boxed_slice(),
                }
            })
            .collect();
        units.sort_by_key(|u| u.top);
        if let Some(w) = units
            .windows(2)
            .find(|w| matches!(w, [a, b] if a.top == b.top))
        {
            if let Some(u) = w.first() {
                return Err(Error::DuplicateUnit { top: u.top });
            }
        }
        if u32::try_from(units.len()).is_err() {
            return Err(Error::TooMany {
                what: "units",
                count: units.len(),
            });
        }
        let len = units
            .iter()
            .flat_map(|u| u.classes.iter())
            .map(|c| c.index().saturating_add(1))
            .max()
            .unwrap_or(0)
            .max(program.class_count());
        let mut unit_of = vec![0u32; len];
        for (i, u) in units.iter().enumerate() {
            let tag =
                u32::try_from(i)
                    .ok()
                    .and_then(|i| i.checked_add(1))
                    .ok_or(Error::TooMany {
                        what: "units",
                        count: units.len(),
                    })?;
            for &c in &u.classes {
                let Some(slot) = unit_of.get_mut(c.index()) else {
                    continue;
                };
                if *slot != 0 {
                    let first = units
                        .get((*slot as usize).saturating_sub(1))
                        .map_or(c, |f| f.top);
                    return Err(Error::ClassInTwoUnits {
                        class: c,
                        first,
                        second: u.top,
                    });
                }
                *slot = tag;
            }
        }
        decl_refs.finish();
        Ok(Self {
            instance_id: next_plan_id(),
            units: Arc::from(units),
            unit_of: Arc::from(unit_of),
            aliases,
            env,
            throws: Arc::new(throws),
            framework,
            decl_refs: Arc::new(decl_refs),
            known: KnownTypes::of(program.symbols()),
            inner: None,
            this_keeping: ThisKeepingCtors::builtin(),
            stage: None,
            kotlin: None,
            synthesised_ctors: None,
            passed_ctors: Arc::default(),
            passed_from: Arc::default(),
            class_access: Arc::default(),
            hierarchy: None,
            roots: Arc::default(),
        })
    }

    /// The first segments of the packages of every class of `program` and of its framework
    /// class set (`java`, `javax`, `android`, `dalvik` and `kotlin` always): a field named
    /// like one obscures the qualified names that start with it (JLS §6.4.2). Computed once,
    /// on the first call, from `program`, the program the plan was built for.
    pub fn root_packages(&self, program: &Program<'_>) -> &BTreeSet<Box<str>> {
        self.roots.get_or_init(|| {
            let mut out: BTreeSet<Box<str>> = ["java", "javax", "android", "dalvik", "kotlin"]
                .into_iter()
                .map(Into::into)
                .collect();
            let mut add = |desc: &str| {
                let d = desc.strip_prefix('L').unwrap_or(desc);
                if let Some((root, _)) = d.split_once('/') {
                    if !out.contains(root) {
                        out.insert(root.into());
                    }
                }
            };
            let s = program.symbols();
            for c in program.classes() {
                add(s.type_desc(c.ty));
            }
            if let Some(set) = program.framework() {
                for c in set.classes() {
                    add(c.descriptor());
                }
            }
            out
        })
    }

    /// The plan with an IR stage's results (`docs/PLUGINS.md` §3.3); without them (the
    /// default) no stage ran and every method's IR is its lift.
    /// Unique monotonic identifier for this plan instance (bumped whenever aliases, Kotlin plan,
    /// stage, or inner tables are replaced), safe for keying thread-local caches without pointer ABA.
    #[must_use]
    pub const fn instance_id(&self) -> u64 {
        self.instance_id
    }

    /// The plan with the IR stage's results (`docs/DEOBF.md` §1.3).
    #[must_use]
    pub fn with_stage(mut self, stage: Arc<dyn StagePlan>) -> Self {
        self.instance_id = next_plan_id();
        self.stage = Some(stage);
        self
    }

    /// Returns this plan with its [`AliasTable`] and [`NameEnv`] replaced while reusing all
    /// other computed tables (units, throws, declaration references, inner table, synthesised
    /// constructors, IR stage results, and Kotlin plan) via `Arc` sharing.
    #[must_use]
    pub fn with_aliases_and_env(mut self, aliases: AliasTable, env: NameEnv) -> Self {
        self.instance_id = next_plan_id();
        self.aliases = aliases;
        self.env = env;
        self
    }

    /// The IR stage's results, `None` when no stage ran.
    #[must_use]
    pub fn stage(&self) -> Option<&dyn StagePlan> {
        self.stage.as_deref()
    }

    /// Clones the shared handle to the IR stage's results, `None` when no stage ran.
    #[must_use]
    pub fn stage_arc(&self) -> Option<Arc<dyn StagePlan>> {
        self.stage.as_ref().map(Arc::clone)
    }

    /// The plan with the Kotlin plan (`docs/KOTLIN.md` §2.1), under `--target kotlin`;
    /// without it (the default, and always under `--target java`) every unit is Java.
    #[must_use]
    pub fn with_kotlin(mut self, kotlin: Arc<dyn KotlinPlan>) -> Self {
        self.instance_id = next_plan_id();
        self.kotlin = Some(kotlin);
        self
    }

    /// The Kotlin plan, `None` under `--target java`.
    #[must_use]
    pub fn kotlin(&self) -> Option<&dyn KotlinPlan> {
        self.kotlin.as_deref()
    }

    /// Clones the shared handle to the Kotlin plan, `None` under `--target java`.
    #[must_use]
    pub fn kotlin_arc(&self) -> Option<Arc<dyn KotlinPlan>> {
        self.kotlin.as_ref().map(Arc::clone)
    }

    /// The plan with the program's inner-class decisions ([`inner_table()`]); without them
    /// (the default) each unit decides for itself which of its classes are inner.
    ///
    /// [`inner_table()`]: crate::inner_table()
    #[must_use]
    pub fn with_inner(mut self, table: InnerTable) -> Self {
        self.inner = Some(Arc::new(table));
        self
    }

    /// The plan with `table` as the framework constructors that keep `this` to themselves
    /// (`docs/DECOMPILE.md` §8, constructor-prologue row); without it (the default) the
    /// built-in table, [`ThisKeepingCtors::builtin`]. A plugin crate extends the built-in
    /// table with its own checked entries and hands it here.
    #[must_use]
    pub fn with_this_keeping_ctors(mut self, table: ThisKeepingCtors) -> Self {
        self.this_keeping = table;
        self
    }

    /// The framework constructors that keep `this` to themselves.
    #[must_use]
    pub const fn this_keeping_ctors(&self) -> &ThisKeepingCtors {
        &self.this_keeping
    }

    /// The plan with `table` as the classes R8 left without a constructor that get one
    /// synthesised (`docs/DECOMPILE.md` §9), each with the `throws` clause of that
    /// constructor: decided once for the program, so that a class and its subclasses read the
    /// same answer and no unit walks a chain of such superclasses again. Without it (the
    /// default) a superclass without a constructor offers none.
    #[must_use]
    pub fn with_synthesised_ctors(mut self, table: BTreeMap<ClassId, Box<[TypeId]>>) -> Self {
        self.synthesised_ctors = Some(Arc::new(table));
        self
    }

    /// The plan with `table` as the way the program's class headers, overrides and bridges
    /// print. Without it (the default, and under `--target kotlin`) each class prints as its
    /// signatures say.
    #[must_use]
    pub fn with_hierarchy(mut self, table: Arc<HierarchyPlan>) -> Self {
        self.instance_id = next_plan_id();
        self.hierarchy = Some(table);
        self
    }

    /// How the program's hierarchies print, `None` when nothing decided it.
    #[must_use]
    pub fn hierarchy(&self) -> Option<&HierarchyPlan> {
        self.hierarchy.as_deref()
    }

    /// Whether the plan holds the table of [`with_synthesised_ctors`](Self::with_synthesised_ctors).
    #[must_use]
    pub const fn has_synthesised_ctors(&self) -> bool {
        self.synthesised_ctors.is_some()
    }

    /// The `throws` clause of the constructor `docs/DECOMPILE.md` §9 synthesises for `class`,
    /// `None` when the class gets none or the plan holds no table.
    #[must_use]
    pub fn synthesised_ctor(&self, class: ClassId) -> Option<&[TypeId]> {
        self.synthesised_ctors.as_deref()?.get(&class).map(|t| &**t)
    }

    /// The plan with `table` as the constructors classes print for the superclass
    /// constructors the program runs on them directly (`docs/DECOMPILE.md` §9), decided once
    /// for the program so that the class, its subclasses and the code that creates it agree.
    /// `symbols` are the program's. Without it (the default) no class prints any.
    #[must_use]
    pub fn with_passed_ctors(
        mut self,
        symbols: &Symbols,
        table: BTreeMap<ClassId, Box<[PassedCtor]>>,
    ) -> Self {
        self.instance_id = next_plan_id();
        self.passed_from = Arc::new(
            table
                .values()
                .flat_map(|v| v.iter())
                .filter_map(|p| symbols.get_method(p.ctor).map(|m| m.class))
                .collect(),
        );
        self.passed_ctors = Arc::new(table);
        self
    }

    /// The constructors `class` prints for the superclass constructors the program runs on it
    /// directly, by constructor id; empty for most classes. One that javac's default
    /// constructor stands for is not listed.
    #[must_use]
    pub fn passed_ctors(&self, class: ClassId) -> &[PassedCtor] {
        self.passed_ctors.get(&class).map_or(&[], |v| &**v)
    }

    /// Whether some class prints a constructor for one that class `ty` declares: the
    /// constructors of `ty` must then print with the parameters the input gives them.
    #[must_use]
    pub fn passes_ctors_of(&self, ty: TypeId) -> bool {
        self.passed_from.contains(&ty)
    }

    /// The plan with `table` as the classes other units need wider than declared; without it
    /// (the default) every class prints with its own flags.
    #[must_use]
    pub fn with_class_access(mut self, table: BTreeMap<ClassId, ClassAccess>) -> Self {
        self.class_access = Arc::new(table);
        self
    }

    /// The access `class` must at least print with because another unit names it
    /// (`docs/DECOMPILE.md` §9, "Modifiers"), `None` when its declared flags do.
    #[must_use]
    pub fn class_access(&self, class: ClassId) -> Option<ClassAccess> {
        self.class_access.get(&class).copied()
    }

    /// The plan's decision that `class` is inner, `None` when the plan holds no table or
    /// the table does not make the class inner.
    #[must_use]
    pub fn inner(&self, class: ClassId) -> Option<&InnerDecision> {
        self.inner.as_deref()?.get(class)
    }

    /// The inner-class decisions, `None` when the plan holds none.
    #[must_use]
    pub fn inner_table(&self) -> Option<&InnerTable> {
        self.inner.as_deref()
    }

    /// The units, in the order of their top-level classes.
    #[must_use]
    pub fn units(&self) -> &[UnitPlan] {
        &self.units
    }

    /// The ids of the units, in order.
    pub fn unit_ids(&self) -> impl Iterator<Item = UnitId> + '_ {
        (0..self.units.len()).filter_map(|i| u32::try_from(i).ok().map(UnitId))
    }

    /// Unit `id`.
    #[must_use]
    pub fn unit(&self, id: UnitId) -> Option<&UnitPlan> {
        self.units.get(id.index())
    }

    /// The unit `class` belongs to, `None` for a class no unit lists.
    #[must_use]
    pub fn unit_of(&self, class: ClassId) -> Option<UnitId> {
        let tag = *self.unit_of.get(class.index())?;
        tag.checked_sub(1).map(UnitId)
    }

    /// The unit whose top-level class is `top`.
    #[must_use]
    pub fn unit_of_top(&self, top: ClassId) -> Option<UnitId> {
        let i = self.units.binary_search_by_key(&top, |u| u.top).ok()?;
        u32::try_from(i).ok().map(UnitId)
    }

    /// The unit of the class that `ty` names in `program`, `None` for a type no DEX entry
    /// defines or a class no unit lists.
    #[must_use]
    pub fn unit_of_type(&self, program: &Program<'_>, ty: TypeId) -> Option<UnitId> {
        self.unit_of(program.class_id(ty)?)
    }

    /// The printed names of every class, field and method.
    #[must_use]
    pub const fn aliases(&self) -> &AliasTable {
        &self.aliases
    }

    /// The name environment.
    #[must_use]
    pub const fn env(&self) -> &NameEnv {
        &self.env
    }

    /// The throws summary of method `m`, `None` when the plan computed none (a method
    /// outside the program's code, or one that raises nothing and declares nothing).
    #[must_use]
    pub fn throws(&self, m: MethodId) -> Option<&MethodThrows> {
        self.throws.get(&m)
    }

    /// Every throws summary, in method order.
    pub fn throws_table(&self) -> impl Iterator<Item = (MethodId, &MethodThrows)> {
        self.throws.iter().map(|(k, v)| (*k, v))
    }

    /// The framework class set the program joined, `None` without one.
    #[must_use]
    pub const fn framework(&self) -> Option<&FrameworkInfo> {
        self.framework.as_ref()
    }

    /// The references declarations make.
    #[must_use]
    pub fn decl_refs(&self) -> &DeclRefs {
        &self.decl_refs
    }

    /// The types Java's typing rules name.
    #[must_use]
    pub const fn known(&self) -> &KnownTypes {
        &self.known
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_program() -> Program<'static> {
        let mut p = Program::new();
        p.finish().unwrap();
        p
    }

    fn unit(top: u32, classes: &[u32]) -> UnitParts {
        UnitParts {
            top: ClassId(top),
            classes: classes.iter().map(|c| ClassId(*c)).collect(),
        }
    }

    #[test]
    fn units_are_ordered_by_their_top_level_class() {
        let p = empty_program();
        let parts = PlanParts {
            units: vec![unit(2, &[5, 2, 5]), unit(1, &[3])],
            ..PlanParts::default()
        };
        let plan = Plan::new(&p, parts).unwrap();
        let tops: Vec<ClassId> = plan.units().iter().map(UnitPlan::top).collect();
        assert_eq!(tops, [ClassId(1), ClassId(2)]);
        assert_eq!(
            plan.units()[0].classes(),
            [ClassId(1), ClassId(3)],
            "top added"
        );
        assert_eq!(
            plan.units()[1].classes(),
            [ClassId(2), ClassId(5)],
            "sorted, deduplicated"
        );
        assert_eq!(plan.unit_of(ClassId(5)), Some(UnitId(1)));
        assert_eq!(plan.unit_of(ClassId(3)), Some(UnitId(0)));
        assert_eq!(plan.unit_of(ClassId(4)), None);
        assert_eq!(plan.unit_of(ClassId(400)), None);
        assert_eq!(plan.unit_of_top(ClassId(2)), Some(UnitId(1)));
        assert_eq!(plan.unit_of_top(ClassId(5)), None);
        assert!(plan.unit(UnitId(1)).unwrap().contains(ClassId(5)));
        assert_eq!(plan.unit_ids().collect::<Vec<_>>(), [UnitId(0), UnitId(1)]);
        assert!(plan.framework().is_none());
        assert!(plan.throws(dexrs_model::MethodId(0)).is_none());
    }

    #[test]
    fn inconsistent_units_are_refused() {
        let p = empty_program();
        let twice = PlanParts {
            units: vec![unit(1, &[3]), unit(2, &[3])],
            ..PlanParts::default()
        };
        assert_eq!(
            Plan::new(&p, twice).unwrap_err(),
            Error::ClassInTwoUnits {
                class: ClassId(3),
                first: ClassId(1),
                second: ClassId(2)
            }
        );
        let dup = PlanParts {
            units: vec![unit(1, &[]), unit(1, &[4])],
            ..PlanParts::default()
        };
        assert_eq!(
            Plan::new(&p, dup).unwrap_err(),
            Error::DuplicateUnit { top: ClassId(1) }
        );
    }

    #[test]
    fn the_plan_keeps_its_tables() {
        let p = empty_program();
        let m = dexrs_model::MethodId(7);
        let mut throws = BTreeMap::new();
        throws.insert(
            m,
            MethodThrows {
                printed: vec![TypeId(1)].into_boxed_slice(),
                from_annotation: true,
                raised: Box::default(),
                undeclarable: Box::default(),
            },
        );
        let mut decl_refs = DeclRefs::new();
        decl_refs.add(RefKey::Class(TypeId(9)), ClassId(4));
        decl_refs.add(RefKey::Class(TypeId(9)), ClassId(2));
        decl_refs.add(RefKey::Class(TypeId(9)), ClassId(4));
        let plan = Plan::new(
            &p,
            PlanParts {
                throws,
                decl_refs,
                framework: Some(FrameworkInfo {
                    label: Some("android-37".into()),
                    classes: 3,
                    digest: None,
                }),
                ..PlanParts::default()
            },
        )
        .unwrap();
        assert!(plan.throws(m).is_some_and(|t| t.from_annotation));
        assert_eq!(plan.throws_table().count(), 1);
        assert_eq!(
            plan.decl_refs().of(RefKey::Class(TypeId(9))),
            [ClassId(2), ClassId(4)]
        );
        assert_eq!(plan.decl_refs().of(RefKey::Class(TypeId(8))), []);
        assert_eq!(plan.framework().map(|f| f.classes), Some(3));
        assert_eq!(plan.known().object, Some(p.object_type()));
        assert_eq!(plan.known().throwable, Some(p.throwable_type()));
        assert_eq!(plan.known().string, None, "not referenced, no class set");
    }

    #[test]
    fn the_inner_table_is_absent_until_given() {
        let p = empty_program();
        let plan = Plan::new(&p, PlanParts::default()).unwrap();
        assert!(plan.inner_table().is_none());
        assert!(plan.inner(ClassId(3)).is_none());
        let mut t = InnerTable::new();
        let d = InnerDecision {
            outer_field: Some(FieldId(4)),
            captures: vec![FieldId(5)],
            dropped: BTreeMap::from([(MethodId(7), vec![(0, FieldId(4)), (1, FieldId(5))])]),
        };
        t.insert(ClassId(3), d.clone());
        let plan = plan.with_inner(t);
        assert_eq!(plan.inner(ClassId(3)), Some(&d));
        assert_eq!(plan.inner(ClassId(2)), None);
        assert_eq!(plan.inner_table().map(InnerTable::len), Some(1));
        assert_eq!(d.fields().collect::<Vec<_>>(), [FieldId(4), FieldId(5)]);
    }

    /// A stage that cleaned method 3 and kept its IR, rendered one note for it, added one
    /// reference and met a fatal error.
    #[derive(Debug)]
    struct FakeStage {
        ir: MethodIr,
        notes: Vec<Box<str>>,
        refs: DeclRefs,
    }

    impl StagePlan for FakeStage {
        fn kept_ir(&self, m: MethodId) -> Option<&MethodIr> {
            (m == MethodId(3)).then_some(&self.ir)
        }
        fn cleaned(&self, m: MethodId) -> bool {
            m == MethodId(3)
        }
        fn notes(&self, m: MethodId) -> &[Box<str>] {
            if m == MethodId(3) { &self.notes } else { &[] }
        }
        fn added_refs(&self) -> &DeclRefs {
            &self.refs
        }
        fn fatal(&self) -> Option<&str> {
            Some("helper crashed")
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    #[test]
    fn the_stage_is_absent_until_given() {
        let p = empty_program();
        let plan = Plan::new(&p, PlanParts::default()).unwrap();
        assert!(plan.stage().is_none());
        let mut refs = DeclRefs::new();
        refs.add(RefKey::Method(MethodId(9)), ClassId(1));
        let mut b = dexrs_ir::IrBuilder::new(MethodId(3), dexrs_ir::MethodMeta::default());
        let entry = b.new_block(dexrs_model::CodeUnit(0));
        b.set_entry(entry);
        b.set_term(entry, dexrs_ir::Terminator::Return(None), None);
        let fake = FakeStage {
            ir: b.finish().unwrap(),
            notes: vec!["/* dex-rs deobf: 1 folds */".into()],
            refs,
        };
        let plan = plan.with_stage(Arc::new(fake));
        let stage = plan.stage().unwrap();
        assert!(stage.cleaned(MethodId(3)));
        assert!(!stage.cleaned(MethodId(4)));
        assert!(stage.kept_ir(MethodId(3)).is_some());
        assert!(stage.kept_ir(MethodId(4)).is_none());
        assert_eq!(stage.notes(MethodId(3)).len(), 1);
        assert!(stage.notes(MethodId(4)).is_empty());
        assert_eq!(
            stage.added_refs().of(RefKey::Method(MethodId(9))),
            [ClassId(1)]
        );
        assert_eq!(stage.fatal(), Some("helper crashed"));
        assert!(stage.as_any().downcast_ref::<FakeStage>().is_some());
        // A clone of the plan shares the stage's results.
        let copy = plan.clone();
        assert!(copy.stage().is_some_and(|s| s.cleaned(MethodId(3))));
        assert!(format!("{plan:?}").contains("FakeStage"));
    }

    #[test]
    fn known_types_box_and_unbox() {
        let mut s = Symbols::new();
        let integer = s.intern_type("Ljava/lang/Integer;").unwrap();
        let ch = s.intern_type("Ljava/lang/Character;").unwrap();
        let k = KnownTypes::of(&s);
        assert_eq!(k.box_of(Prim::Int), Some(integer));
        assert_eq!(k.box_of(Prim::Char), Some(ch));
        assert_eq!(k.box_of(Prim::Long), None);
        assert_eq!(k.box_of(Prim::Void), None);
        assert_eq!(k.unbox(integer), Some(Prim::Int));
        assert_eq!(k.unbox(ch), Some(Prim::Char));
        assert_eq!(k.unbox(TypeId(999)), None);
    }

    #[test]
    fn with_aliases_and_env_replaces_aliases_and_reuses_other_tables() {
        let p = empty_program();
        let m = MethodId(5);
        let mut throws = BTreeMap::new();
        throws.insert(
            m,
            MethodThrows {
                printed: vec![TypeId(1)].into_boxed_slice(),
                from_annotation: true,
                raised: Box::default(),
                undeclarable: Box::default(),
            },
        );
        let mut decl_refs = DeclRefs::new();
        decl_refs.add(RefKey::Class(TypeId(4)), ClassId(2));
        let mut inner = InnerTable::new();
        inner.insert(ClassId(1), InnerDecision::default());
        let mut synth = BTreeMap::new();
        synth.insert(ClassId(1), vec![TypeId(2)].into_boxed_slice());

        let base = Plan::new(
            &p,
            PlanParts {
                units: vec![unit(1, &[2])],
                throws,
                decl_refs,
                ..PlanParts::default()
            },
        )
        .unwrap()
        .with_inner(inner)
        .with_synthesised_ctors(synth);

        let mut new_aliases = AliasTable::default();
        new_aliases.rename_field(FieldId(7), "apiToken", "a");
        let mut new_env = NameEnv::default();
        new_env.add_field_name(TypeId(1), "apiToken");

        let replanned = base.clone().with_aliases_and_env(new_aliases, new_env);
        assert_eq!(
            replanned.aliases().field(FieldId(7)).map(|a| &*a.name),
            Some("apiToken")
        );
        assert!(base.aliases().field(FieldId(7)).is_none());
        assert!(replanned.env().has_field(TypeId(1), "apiToken"));
        assert!(!base.env().has_field(TypeId(1), "apiToken"));
        // Shared via Arc::clone — pointer identity preserved.
        assert!(std::ptr::eq(base.units(), replanned.units()));
        assert!(std::ptr::eq(base.decl_refs(), replanned.decl_refs()));
        assert!(std::ptr::eq(
            base.inner_table().unwrap(),
            replanned.inner_table().unwrap()
        ));
        assert_eq!(replanned.throws(m), base.throws(m));
        assert_eq!(
            replanned.synthesised_ctor(ClassId(1)),
            base.synthesised_ctor(ClassId(1))
        );
    }
}
