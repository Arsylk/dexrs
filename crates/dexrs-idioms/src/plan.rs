//! The program-wide plan of `docs/DECOMPILE.md` §2: the units, the alias table and name
//! environment the printer reads, the throws table, the references that no instruction
//! makes, and the framework identity.
//!
//! `dexrs-decompile` computes the parts once per program, deterministically in `ClassId`
//! order, and builds the [`Plan`] with [`Plan::new`]; the plan never changes afterwards and
//! is the only state the units share. The passes read it through
//! [`UnitFacts::plan`](crate::UnitFacts::plan).

use std::collections::BTreeMap;
use std::fmt;

use dexrs_ast::{AliasTable, NameEnv};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, Program, Symbols, TypeId};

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

/// The program-wide plan (`docs/DECOMPILE.md` §2). Immutable once built, `Send + Sync`,
/// shared by every unit.
#[derive(Clone, Debug)]
pub struct Plan {
    units: Box<[UnitPlan]>,
    /// For each `ClassId` index, the unit's index plus one; zero for a class in no unit.
    unit_of: Box<[u32]>,
    aliases: AliasTable,
    env: NameEnv,
    throws: BTreeMap<MethodId, MethodThrows>,
    framework: Option<FrameworkInfo>,
    decl_refs: DeclRefs,
    known: KnownTypes,
    inner: Option<InnerTable>,
    this_keeping: ThisKeepingCtors,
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
            units: units.into_boxed_slice(),
            unit_of: unit_of.into_boxed_slice(),
            aliases,
            env,
            throws,
            framework,
            decl_refs,
            known: KnownTypes::of(program.symbols()),
            inner: None,
            this_keeping: ThisKeepingCtors::builtin(),
        })
    }

    /// The plan with the program's inner-class decisions ([`inner_table()`]); without them
    /// (the default) each unit decides for itself which of its classes are inner.
    ///
    /// [`inner_table()`]: crate::inner_table()
    #[must_use]
    pub fn with_inner(mut self, table: InnerTable) -> Self {
        self.inner = Some(table);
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

    /// The plan's decision that `class` is inner, `None` when the plan holds no table or
    /// the table does not make the class inner.
    #[must_use]
    pub fn inner(&self, class: ClassId) -> Option<&InnerDecision> {
        self.inner.as_ref()?.get(class)
    }

    /// The inner-class decisions, `None` when the plan holds none.
    #[must_use]
    pub const fn inner_table(&self) -> Option<&InnerTable> {
        self.inner.as_ref()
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
    pub const fn decl_refs(&self) -> &DeclRefs {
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
}
