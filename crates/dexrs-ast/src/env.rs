//! The name environment: which simple names are taken where (`docs/DECOMPILE.md` §2).
//!
//! For every class the printer needs the simple names that a type reference by simple
//! name could resolve to instead of the type it means: the top-level types of the class's
//! package, the member types of the class and of all its supertypes (framework ones
//! included), and the names of the fields visible in it (a field obscures a type of the
//! same name where an expression name may stand, JLS §6.4.2). The same names decide
//! whether a qualified type name can be printed at all: its first segment, the root of its
//! package, means a type or variable of that name wherever one is in scope (JLS §6.4.2), so
//! the printer asks [`NameEnv::package_has`] of the unit's package (and of `java.lang`) for
//! the first segment of the package of every type it names, and [`NameEnv::has_field`] of
//! the enclosing classes where an expression names one (`docs/DECOMPILE.md` §7, "Obscured
//! packages"). The plan fills it; the printer only queries the classes of the unit it
//! prints and their packages, so the plan may fill it program-wide or per unit.
//!
//! Fill contract, for the plan: `add_package_type(pkg, simple)` for every top-level class
//! of every package that a printed unit belongs to (DEX-defined and framework); a plan that
//! records a package only in part must still record, for each unit's package, its types
//! named like a type the unit names, like a class of the unit, like a `java.lang` type,
//! and like the first segment of the package of a type the unit names. For the
//! classes: either, per type, its own member types (`add_member_type`), the fields it
//! declares (`add_field_name`) and its direct supertypes (`add_supertypes`), so that the
//! queries find what a class inherits by walking its supertypes, which lets one
//! environment serve the whole program in space linear in it; or, per printed class,
//! everything it declares or inherits recorded on the class itself. The two mix: a query
//! about a class sees the names recorded on the class and on every supertype its walk
//! reaches. Names are printed names, after aliasing.
//!
//! The walk starts at the class, visits each type once (hierarchies may be cyclic in the
//! input) and stops after [`MAX_SUPERTYPE_WALK`] types.
//!
//! Optional, and only for what it knows for certain, the plan records the method names that
//! are members of a printed class, declared or inherited by Java's rules
//! ([`NameEnv::add_method_member`]); no walk reads them, and the printer uses them only for
//! the `this` qualifiers of the tidy switch.
//!
//! One fact is not a name: which types are interfaces ([`NameEnv::add_interface`]). Where
//! no name reaches the class of a static member, the printer qualifies it through a cast,
//! `((X) null).m()`, which JLS §15.12.3 forbids for a static method of an interface. The
//! printer knows the kind of the unit's own classes; for every other type it asks
//! [`NameEnv::is_interface`], and a type the plan did not record prints as a class. The
//! plan records every interface of the program and of the framework, or, per unit, those
//! whose static methods the unit calls.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use dexrs_model::{FieldId, MethodId, TypeId};

use crate::kotlin::{KType, PropertyId};

/// The most types a query's walk over a class and its supertypes visits, the class
/// included; a name recorded only past it is not found.
pub const MAX_SUPERTYPE_WALK: usize = 4096;

/// The per-class name environment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameEnv {
    packages: BTreeMap<Box<str>, BTreeSet<Box<str>>>,
    member_types: BTreeMap<TypeId, BTreeSet<Box<str>>>,
    fields: BTreeMap<TypeId, BTreeSet<Box<str>>>,
    methods: BTreeMap<TypeId, BTreeSet<Box<str>>>,
    method_members: BTreeMap<TypeId, BTreeSet<Box<str>>>,
    supertypes: BTreeMap<TypeId, Vec<TypeId>>,
    interfaces: BTreeSet<TypeId>,
    /// The supertype through which a class calls a default method ([`NameEnv::add_super_via`]).
    super_via: BTreeMap<(TypeId, MethodId), Option<TypeId>>,
    /// Kotlin printer facts ([`NameEnv::add_type_param_count`] and the others).
    kotlin: KotlinEnv,
}

/// Backing field, getter, and setter of a cross-unit Kotlin property.
type PropertyMembers = (Option<FieldId>, Option<MethodId>, Option<MethodId>);

/// The facts only the Kotlin printer reads (`docs/KOTLIN.md` §5); unset, every query
/// answers as for a Java class.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct KotlinEnv {
    type_params: BTreeMap<TypeId, u16>,
    overrides: BTreeSet<MethodId>,
    override_rets: BTreeMap<MethodId, KType>,
    facades: BTreeSet<TypeId>,
    properties: BTreeMap<PropertyId, Box<str>>,
    property_owners: BTreeMap<PropertyId, TypeId>,
    property_members: BTreeMap<PropertyId, PropertyMembers>,
    field_properties: BTreeMap<FieldId, Box<str>>,
    external_nested: BTreeSet<TypeId>,
    param_flags: BTreeMap<(MethodId, usize), crate::kotlin::KFlags>,
    param_unsafe_variance: BTreeSet<(MethodId, usize)>,
    method_renames: BTreeMap<MethodId, Box<str>>,
}

impl NameEnv {
    /// An empty environment.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            packages: BTreeMap::new(),
            member_types: BTreeMap::new(),
            fields: BTreeMap::new(),
            methods: BTreeMap::new(),
            method_members: BTreeMap::new(),
            supertypes: BTreeMap::new(),
            interfaces: BTreeSet::new(),
            super_via: BTreeMap::new(),
            kotlin: KotlinEnv {
                type_params: BTreeMap::new(),
                overrides: BTreeSet::new(),
                override_rets: BTreeMap::new(),
                facades: BTreeSet::new(),
                properties: BTreeMap::new(),
                property_owners: BTreeMap::new(),
                property_members: BTreeMap::new(),
                field_properties: BTreeMap::new(),
                external_nested: BTreeSet::new(),
                param_flags: BTreeMap::new(),
                param_unsafe_variance: BTreeSet::new(),
                method_renames: BTreeMap::new(),
            },
        }
    }

    /// Kotlin: records that class `ty` declares `n` type parameters, so that a raw use of
    /// it prints with `n` star projections (`List<*>`) and a raw creation with `n` `Any?`
    /// arguments (`docs/KOTLIN.md` §5.3). The unit's own classes and the mapped JDK types
    /// need no record; a generic type without one prints raw, which kotlinc rejects.
    pub fn add_type_param_count(&mut self, ty: TypeId, n: u16) {
        self.kotlin.type_params.insert(ty, n);
    }

    /// The number of type parameters recorded for `ty` ([`NameEnv::add_type_param_count`]).
    #[must_use]
    pub fn type_param_count(&self, ty: TypeId) -> Option<u16> {
        self.kotlin.type_params.get(&ty).copied()
    }

    /// Kotlin: records that method `m` overrides or implements a method of a supertype
    /// (framework ones included), so that its JVM-faithful declaration prints `override`
    /// (`docs/KOTLIN.md` §5.2, which kotlinc requires). A method with a Kotlin declaration
    /// takes it from [`KFlags::OVERRIDE`](crate::KFlags::OVERRIDE) instead.
    pub fn add_override(&mut self, m: MethodId) {
        self.kotlin.overrides.insert(m);
    }

    /// Whether `m` was recorded as overriding ([`NameEnv::add_override`]).
    #[must_use]
    pub fn is_override(&self, m: MethodId) -> bool {
        self.kotlin.overrides.contains(&m)
    }

    /// Kotlin: records the overridden Kotlin return type of JVM-faithful method `m`
    /// (`docs/KOTLIN.md` §5.3), so that its declaration prints that return type instead of
    /// a nullable reference type.
    pub fn add_override_ret(&mut self, m: MethodId, ty: KType) {
        self.kotlin.override_rets.insert(m, ty);
    }

    /// The overridden Kotlin return type recorded for `m` ([`NameEnv::add_override_ret`]).
    #[must_use]
    pub fn override_ret(&self, m: MethodId) -> Option<&KType> {
        self.kotlin.override_rets.get(&m)
    }

    /// Kotlin: records class `ty` as a file facade or multi-file part printed as Kotlin,
    /// so that a call of one of its static methods prints as a call of the top-level
    /// function (`f(..)`, the function imported) rather than `FacadeKt.f(..)`.
    pub fn add_kotlin_facade(&mut self, ty: TypeId) {
        self.kotlin.facades.insert(ty);
    }

    /// Whether `ty` was recorded as a Kotlin facade ([`NameEnv::add_kotlin_facade`]).
    #[must_use]
    pub fn is_kotlin_facade(&self, ty: TypeId) -> bool {
        self.kotlin.facades.contains(&ty)
    }

    /// Kotlin: records external class `ty` (`Outer$Inner`) as a nested member class so the
    /// Kotlin printer imports `Outer` and writes `Outer.Inner` rather than `` `Outer$Inner` ``.
    pub fn add_kotlin_external_nested(&mut self, ty: TypeId) {
        self.kotlin.external_nested.insert(ty);
    }

    /// Whether `ty` was recorded as an external nested class
    /// ([`NameEnv::add_kotlin_external_nested`]).
    #[must_use]
    pub fn is_kotlin_external_nested(&self, ty: TypeId) -> bool {
        self.kotlin.external_nested.contains(&ty)
    }

    /// Kotlin: records parameter modifiers (`crossinline`, `noinline`) for parameter `idx` of `m`.
    pub fn add_kotlin_param_flags(
        &mut self,
        m: MethodId,
        idx: usize,
        flags: crate::kotlin::KFlags,
    ) {
        self.kotlin.param_flags.insert((m, idx), flags);
    }

    /// Parameter modifiers recorded for parameter `idx` of `m` ([`NameEnv::add_kotlin_param_flags`]).
    #[must_use]
    pub fn kotlin_param_flags(&self, m: MethodId, idx: usize) -> crate::kotlin::KFlags {
        self.kotlin
            .param_flags
            .get(&(m, idx))
            .copied()
            .unwrap_or(crate::kotlin::KFlags::NONE)
    }

    /// Kotlin: records that parameter `idx` of `m` carries `@UnsafeVariance` on its type.
    pub fn add_kotlin_param_unsafe_variance(&mut self, m: MethodId, idx: usize) {
        self.kotlin.param_unsafe_variance.insert((m, idx));
    }

    /// Whether parameter `idx` of `m` carries `@UnsafeVariance`
    /// ([`NameEnv::add_kotlin_param_unsafe_variance`]).
    #[must_use]
    pub fn is_kotlin_param_unsafe_variance(&self, m: MethodId, idx: usize) -> bool {
        self.kotlin.param_unsafe_variance.contains(&(m, idx))
    }

    /// Kotlin: records an alternate printed name for private JVM helper `m` (e.g. renaming
    /// `foo$lambda$0` -> `foo$lmb$0` so kotlinc's recompiled lambdas do not collide with it).
    pub fn add_kotlin_method_rename(&mut self, m: MethodId, name: &str) {
        self.kotlin.method_renames.insert(m, name.into());
    }

    /// Alternate printed name recorded for `m` ([`NameEnv::add_kotlin_method_rename`]).
    #[must_use]
    pub fn kotlin_method_rename(&self, m: MethodId) -> Option<&str> {
        self.kotlin.method_renames.get(&m).map(|s| &**s)
    }

    /// Kotlin: records the printed name of property `p` of another unit, for a
    /// [`PropRef::Kotlin`](crate::PropRef::Kotlin) naming it (a property of the unit being
    /// printed is named by its declaration).
    pub fn add_kotlin_property(&mut self, p: PropertyId, name: &str) {
        self.kotlin.properties.insert(p, name.into());
    }

    /// The name recorded for property `p` ([`NameEnv::add_kotlin_property`]).
    #[must_use]
    pub fn kotlin_property(&self, p: PropertyId) -> Option<&str> {
        self.kotlin.properties.get(&p).map(|s| &**s)
    }

    /// Kotlin: records the owning class or facade type of cross-unit property `p`, so that
    /// an unqualified [`PropRef::Kotlin`](crate::PropRef::Kotlin) can import or qualify it.
    pub fn add_kotlin_property_owner(&mut self, p: PropertyId, owner: TypeId) {
        self.kotlin.property_owners.insert(p, owner);
    }

    /// The owning type recorded for cross-unit property `p`
    /// ([`NameEnv::add_kotlin_property_owner`]).
    #[must_use]
    pub fn kotlin_property_owner(&self, p: PropertyId) -> Option<TypeId> {
        self.kotlin.property_owners.get(&p).copied()
    }

    /// Kotlin: records the backing field, getter, and setter for cross-unit property `p` so
    /// navigation spans on [`PropRef::Kotlin`](crate::PropRef::Kotlin) resolve to its
    /// underlying member.
    pub fn add_kotlin_property_members(
        &mut self,
        p: PropertyId,
        field: Option<FieldId>,
        getter: Option<MethodId>,
        setter: Option<MethodId>,
    ) {
        self.kotlin
            .property_members
            .insert(p, (field, getter, setter));
    }

    /// The backing field, getter, and setter recorded for cross-unit property `p`
    /// ([`NameEnv::add_kotlin_property_members`]).
    #[must_use]
    pub fn kotlin_property_members(
        &self,
        p: PropertyId,
    ) -> Option<(Option<FieldId>, Option<MethodId>, Option<MethodId>)> {
        self.kotlin.property_members.get(&p).copied()
    }

    /// Kotlin: records the printed name of the property whose backing field a reference to `f`
    /// reaches, when the unit being printed does not say so itself: the property belongs to
    /// another unit, or `f` names the field through a subclass. (A field of a property the unit
    /// declares takes the declaration's name without this.)
    pub fn add_kotlin_field_property(&mut self, f: FieldId, name: &str) {
        self.kotlin.field_properties.insert(f, name.into());
    }

    /// The property name recorded for field `f` ([`NameEnv::add_kotlin_field_property`]).
    #[must_use]
    pub fn kotlin_field_property(&self, f: FieldId) -> Option<&str> {
        self.kotlin.field_properties.get(&f).map(|s| &**s)
    }

    /// Records `ty` as an interface (an annotation type included).
    pub fn add_interface(&mut self, ty: TypeId) {
        self.interfaces.insert(ty);
    }

    /// Records how class `class` names default method `m` of an interface it lists, which
    /// `I.super.m()` cannot where another direct supertype extends `I` (JLS §15.12.3):
    /// through interface `via`, or through its superclass (`None`), both of which inherit it.
    pub fn add_super_via(&mut self, class: TypeId, m: MethodId, via: Option<TypeId>) {
        self.super_via.insert((class, m), via);
    }

    /// The supertype recorded for class `class` and method `m` ([`NameEnv::add_super_via`]).
    #[must_use]
    pub fn super_via(&self, class: TypeId, m: MethodId) -> Option<Option<TypeId>> {
        self.super_via.get(&(class, m)).copied()
    }

    /// Whether `ty` was recorded as an interface ([`NameEnv::add_interface`]); false for a
    /// type the plan did not record.
    #[must_use]
    pub fn is_interface(&self, ty: TypeId) -> bool {
        self.interfaces.contains(&ty)
    }

    /// Records `supers` as direct supertypes of `ty` (superclass and interfaces, framework
    /// ones included), after those recorded before, each once.
    pub fn add_supertypes(&mut self, ty: TypeId, supers: &[TypeId]) {
        let list = self.supertypes.entry(ty).or_default();
        for s in supers {
            if !list.contains(s) {
                list.push(*s);
            }
        }
    }

    /// The direct supertypes recorded for `ty`, in order.
    #[must_use]
    pub fn supertypes(&self, ty: TypeId) -> &[TypeId] {
        self.supertypes.get(&ty).map_or(&[], Vec::as_slice)
    }

    /// Whether a type of `class`'s supertype walk, `class` first, satisfies `f`. A class
    /// without recorded supertypes costs one call of `f` and no allocation.
    pub(crate) fn any_in_walk(&self, class: TypeId, mut f: impl FnMut(TypeId) -> bool) -> bool {
        if f(class) {
            return true;
        }
        if self.supertypes(class).is_empty() {
            return false;
        }
        let mut walk = Walk::new(class);
        let _ = walk.next(self);
        while let Some(t) = walk.next(self) {
            if f(t) {
                return true;
            }
        }
        false
    }

    /// Records a top-level type `simple` of `package` (dotted, empty for the unnamed
    /// package).
    pub fn add_package_type(&mut self, package: &str, simple: &str) {
        self.packages
            .entry(package.into())
            .or_default()
            .insert(simple.into());
    }

    /// Records a member type named `simple` of `class`, or, for a plan that records
    /// inherited names per class, of one of its supertypes.
    pub fn add_member_type(&mut self, class: TypeId, simple: &str) {
        self.member_types
            .entry(class)
            .or_default()
            .insert(simple.into());
    }

    /// Records a field named `name` declared in `class`, or, for a plan that records
    /// inherited names per class, inherited by it.
    pub fn add_field_name(&mut self, class: TypeId, name: &str) {
        self.fields.entry(class).or_default().insert(name.into());
    }

    /// Records a method named `name` (its printed name) declared in `class`, or, for a plan
    /// that records inherited names per class, inherited by it. Optional: the printer reads
    /// it for the `this` qualifiers of the tidy switch ([`PrintOptions::tidy`]), where a
    /// method of an enclosing class with the name of a method called on `this` keeps the
    /// call qualified; it finds the methods of the unit's own classes without it.
    ///
    /// [`PrintOptions::tidy`]: crate::PrintOptions::tidy
    pub fn add_method_name(&mut self, class: TypeId, name: &str) {
        self.methods.entry(class).or_default().insert(name.into());
    }

    /// Whether a method named `name` was recorded as declared in or inherited by `class`:
    /// for `class` or for a type of its supertype walk ([`NameEnv::add_method_name`]).
    #[must_use]
    pub fn has_method(&self, class: TypeId, name: &str) -> bool {
        if self.methods.is_empty() {
            return false;
        }
        self.any_in_walk(class, |t| {
            self.methods.get(&t).is_some_and(|s| s.contains(name))
        })
    }

    /// Records that a method named `name` (its printed name) is a member of `class`
    /// (JLS §8.2, §8.4.8): declared by it, or inherited from a supertype by Java's rules, so
    /// that the recompiled `class` has it. Optional, and only for what the plan knows for
    /// certain: under the tidy switch ([`PrintOptions::tidy`]) the printer then writes a call
    /// on `this` of a method of that name in `class` as `m()`, since `m()` and `this.m()`
    /// both search `class` when it has a member `m` (JLS §15.12.1), whatever the enclosing
    /// classes declare. Unlike [`NameEnv::add_method_name`], no supertype walk reads it.
    ///
    /// [`PrintOptions::tidy`]: crate::PrintOptions::tidy
    pub fn add_method_member(&mut self, class: TypeId, name: &str) {
        self.method_members
            .entry(class)
            .or_default()
            .insert(name.into());
    }

    /// Whether a method named `name` was recorded as a member of `class` itself
    /// ([`NameEnv::add_method_member`]); a supertype's record does not count.
    #[must_use]
    pub fn is_method_member(&self, class: TypeId, name: &str) -> bool {
        self.method_members
            .get(&class)
            .is_some_and(|s| s.contains(name))
    }

    /// Whether `package` has a top-level type named `simple`.
    #[must_use]
    pub fn package_has(&self, package: &str, simple: &str) -> bool {
        self.packages
            .get(package)
            .is_some_and(|s| s.contains(simple))
    }

    /// The top-level type names of `package`, sorted.
    pub fn package_types(&self, package: &str) -> impl Iterator<Item = &str> {
        self.packages
            .get(package)
            .into_iter()
            .flat_map(|s| s.iter().map(AsRef::as_ref))
    }

    /// Whether `class` or one of its supertypes has a member type named `simple`: one
    /// recorded for `class` or for a type of its supertype walk.
    #[must_use]
    pub fn has_member_type(&self, class: TypeId, simple: &str) -> bool {
        self.any_in_walk(class, |t| {
            self.member_types
                .get(&t)
                .is_some_and(|s| s.contains(simple))
        })
    }

    /// The member type names of `class` and its supertypes (recorded for `class` or for a
    /// type of its supertype walk), sorted, each once.
    pub fn member_types(&self, class: TypeId) -> impl Iterator<Item = &str> {
        if self.supertypes(class).is_empty() {
            return Names::Own(self.own_member_types(class));
        }
        let mut names: BTreeSet<&str> = BTreeSet::new();
        let mut walk = Walk::new(class);
        while let Some(t) = walk.next(self) {
            if let Some(s) = self.member_types.get(&t) {
                names.extend(s.iter().map(AsRef::as_ref));
            }
        }
        Names::Walked(names.into_iter())
    }

    /// The member type names recorded for `class` itself, sorted, without its walk.
    pub fn own_member_types(&self, class: TypeId) -> impl Iterator<Item = &str> {
        self.member_types
            .get(&class)
            .into_iter()
            .flat_map(|s| s.iter().map(AsRef::as_ref))
    }

    /// Whether a field named `name` is declared in or inherited by `class`: recorded for
    /// `class` or for a type of its supertype walk.
    #[must_use]
    pub fn has_field(&self, class: TypeId, name: &str) -> bool {
        self.any_in_walk(class, |t| {
            self.fields.get(&t).is_some_and(|s| s.contains(name))
        })
    }

    /// Whether, inside `class` of `package`, the simple name `simple` resolves to something
    /// other than a top-level type of another package: a member type of the class or its
    /// supertypes, or a type of its own package.
    #[must_use]
    pub fn hides(&self, class: TypeId, package: &str, simple: &str) -> bool {
        self.has_member_type(class, simple) || self.package_has(package, simple)
    }
}

/// The names [`NameEnv::member_types`] returns: those recorded for the class alone when it
/// has no recorded supertypes (no allocation), else those its walk collected.
enum Names<'a, I: Iterator<Item = &'a str>> {
    Own(I),
    Walked(std::collections::btree_set::IntoIter<&'a str>),
}

impl<'a, I: Iterator<Item = &'a str>> Iterator for Names<'a, I> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        match self {
            Self::Own(i) => i.next(),
            Self::Walked(i) => i.next(),
        }
    }
}

/// How many types a walk keeps in a plain list before it indexes them in a set.
const SMALL_WALK: usize = 32;

/// A breadth-first walk over a class and its recorded supertypes, each type once, at most
/// [`MAX_SUPERTYPE_WALK`] types. A walk over a class without recorded supertypes, or over
/// a short hierarchy, allocates one small list.
struct Walk {
    /// The types reached, in order; those before `next` were returned.
    order: Vec<TypeId>,
    /// The types reached, once there are more than [`SMALL_WALK`].
    seen: Option<HashSet<TypeId>>,
    next: usize,
}

impl Walk {
    fn new(class: TypeId) -> Self {
        Self {
            order: vec![class],
            seen: None,
            next: 0,
        }
    }

    /// The next type of the walk, after reaching the direct supertypes of the one before.
    fn next(&mut self, env: &NameEnv) -> Option<TypeId> {
        let t = *self.order.get(self.next)?;
        self.next += 1;
        for &s in env.supertypes(t) {
            if self.order.len() >= MAX_SUPERTYPE_WALK {
                break;
            }
            if self.reach(s) {
                self.order.push(s);
            }
        }
        Some(t)
    }

    /// Records `t` as reached; false when it was already.
    fn reach(&mut self, t: TypeId) -> bool {
        if self.seen.is_none() && self.order.len() > SMALL_WALK {
            self.seen = Some(self.order.iter().copied().collect());
        }
        match &mut self.seen {
            Some(set) => set.insert(t),
            None => !self.order.contains(&t),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries() {
        let mut env = NameEnv::new();
        let c = TypeId(1);
        env.add_package_type("com.x", "Util");
        env.add_member_type(c, "Entry");
        env.add_field_name(c, "count");
        assert!(env.package_has("com.x", "Util"));
        assert!(!env.package_has("com.y", "Util"));
        assert!(env.hides(c, "com.x", "Entry"));
        assert!(env.hides(c, "com.x", "Util"));
        assert!(!env.hides(c, "com.x", "String"));
        assert!(env.has_field(c, "count"));
        assert_eq!(env.member_types(c).collect::<Vec<_>>(), ["Entry"]);
        assert_eq!(env.package_types("com.x").collect::<Vec<_>>(), ["Util"]);
        assert!(!env.is_interface(c));
        env.add_interface(c);
        assert!(env.is_interface(c) && !env.is_interface(TypeId(2)));
    }

    /// `Sub extends Base implements Iface`, `Base extends Root`: names recorded only on the
    /// type that declares them are found from every subtype.
    #[test]
    fn queries_walk_the_supertypes() {
        let (sub, base, iface, root, other) =
            (TypeId(1), TypeId(2), TypeId(3), TypeId(4), TypeId(5));
        let mut env = NameEnv::new();
        env.add_supertypes(sub, &[base, iface]);
        env.add_supertypes(base, &[root]);
        env.add_supertypes(base, &[root]);
        env.add_member_type(root, "Entry");
        env.add_member_type(iface, "Builder");
        env.add_member_type(sub, "Own");
        env.add_field_name(base, "count");
        env.add_field_name(iface, "CONST");
        assert_eq!(env.supertypes(base), [root]);
        assert_eq!(env.supertypes(other), []);
        for name in ["Entry", "Builder", "Own"] {
            assert!(env.has_member_type(sub, name), "{name}");
        }
        assert!(env.has_member_type(base, "Entry"));
        assert!(!env.has_member_type(base, "Builder"));
        assert!(!env.has_member_type(root, "Own"));
        assert_eq!(
            env.member_types(sub).collect::<Vec<_>>(),
            ["Builder", "Entry", "Own"]
        );
        assert_eq!(env.own_member_types(sub).collect::<Vec<_>>(), ["Own"]);
        assert!(env.has_field(sub, "count") && env.has_field(sub, "CONST"));
        assert!(env.has_field(base, "count") && !env.has_field(base, "CONST"));
        assert!(!env.has_field(other, "count"));
        assert!(env.hides(sub, "com.y", "Entry"));
        assert!(!env.hides(other, "com.y", "Entry"));
    }

    /// The direct recording of inherited names (what the plan does per unit) answers as
    /// before, with or without supertypes.
    #[test]
    fn names_recorded_on_the_class_need_no_walk() {
        let (c, s) = (TypeId(1), TypeId(2));
        let mut env = NameEnv::new();
        env.add_member_type(c, "Inherited");
        env.add_field_name(c, "f");
        assert!(env.has_member_type(c, "Inherited") && env.has_field(c, "f"));
        env.add_supertypes(c, &[s]);
        env.add_member_type(s, "Inherited");
        assert!(env.has_member_type(c, "Inherited") && env.has_field(c, "f"));
        assert_eq!(env.member_types(c).collect::<Vec<_>>(), ["Inherited"]);
        assert!(!env.has_field(s, "f"));
    }

    /// Cyclic hierarchies, which the input may hold, end; each type is visited once.
    #[test]
    fn cyclic_hierarchies_end() {
        let (a, b, c) = (TypeId(1), TypeId(2), TypeId(3));
        let mut env = NameEnv::new();
        env.add_supertypes(a, &[b, a]);
        env.add_supertypes(b, &[c, a]);
        env.add_supertypes(c, &[a, b, c]);
        env.add_field_name(c, "x");
        assert!(env.has_field(a, "x"));
        assert!(!env.has_field(a, "y"));
        assert!(!env.has_member_type(b, "Nothing"));
        assert_eq!(env.member_types(c).count(), 0);
    }

    /// A chain longer than the walk's bound: names past it are not found, and the queries
    /// stay linear in the bound. A wide hierarchy switches the walk to a set.
    #[test]
    fn walks_stop_at_their_bound() {
        let mut env = NameEnv::new();
        let n = u32::try_from(MAX_SUPERTYPE_WALK).unwrap() + 10;
        for i in 0..n {
            env.add_supertypes(TypeId(i), &[TypeId(i + 1)]);
        }
        let last_in = TypeId(n - 11);
        let first_out = TypeId(n - 10);
        env.add_field_name(last_in, "reached");
        env.add_field_name(first_out, "beyond");
        assert!(env.has_field(TypeId(0), "reached"));
        assert!(!env.has_field(TypeId(0), "beyond"));
        assert!(env.has_field(TypeId(1), "beyond"));
        // Every type has every other as a supertype: each is visited once.
        let mut wide = NameEnv::new();
        let all: Vec<TypeId> = (0..200).map(TypeId).collect();
        for t in &all {
            wide.add_supertypes(*t, &all);
        }
        wide.add_member_type(TypeId(199), "Last");
        assert!(wide.has_member_type(TypeId(0), "Last"));
        assert!(!wide.has_member_type(TypeId(0), "None"));
    }
}
