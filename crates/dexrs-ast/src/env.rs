//! The name environment: which simple names are taken where (`docs/DECOMPILE.md` §2).
//!
//! For every class the printer needs the simple names that a type reference by simple
//! name could resolve to instead of the type it means: the top-level types of the class's
//! package, the member types of the class and of all its supertypes (framework ones
//! included), and the names of the fields visible in it (a field obscures a type of the
//! same name where an expression name may stand, JLS §6.4.2). The plan fills it; the
//! printer only queries the classes of the unit it prints and their packages, so the plan
//! may fill it program-wide or per unit.
//!
//! Fill contract, for the plan: `add_package_type(pkg, simple)` for every top-level class
//! of every package that a printed unit belongs to (DEX-defined and framework);
//! `add_member_type(class, simple)` for every member type of `class` and of each of its
//! supertypes; `add_field_name(class, name)` for every field declared in or inherited by
//! `class` (printed names, after aliasing).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::TypeId;

/// The per-class name environment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameEnv {
    packages: BTreeMap<Box<str>, BTreeSet<Box<str>>>,
    member_types: BTreeMap<TypeId, BTreeSet<Box<str>>>,
    fields: BTreeMap<TypeId, BTreeSet<Box<str>>>,
}

impl NameEnv {
    /// An empty environment.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            packages: BTreeMap::new(),
            member_types: BTreeMap::new(),
            fields: BTreeMap::new(),
        }
    }

    /// Records a top-level type `simple` of `package` (dotted, empty for the unnamed
    /// package).
    pub fn add_package_type(&mut self, package: &str, simple: &str) {
        self.packages
            .entry(package.into())
            .or_default()
            .insert(simple.into());
    }

    /// Records a member type named `simple` of `class` or of one of its supertypes.
    pub fn add_member_type(&mut self, class: TypeId, simple: &str) {
        self.member_types
            .entry(class)
            .or_default()
            .insert(simple.into());
    }

    /// Records a field named `name` declared in or inherited by `class`.
    pub fn add_field_name(&mut self, class: TypeId, name: &str) {
        self.fields.entry(class).or_default().insert(name.into());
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

    /// Whether `class` or one of its supertypes has a member type named `simple`.
    #[must_use]
    pub fn has_member_type(&self, class: TypeId, simple: &str) -> bool {
        self.member_types
            .get(&class)
            .is_some_and(|s| s.contains(simple))
    }

    /// The member type names of `class` and its supertypes, sorted.
    pub fn member_types(&self, class: TypeId) -> impl Iterator<Item = &str> {
        self.member_types
            .get(&class)
            .into_iter()
            .flat_map(|s| s.iter().map(AsRef::as_ref))
    }

    /// Whether a field named `name` is declared in or inherited by `class`.
    #[must_use]
    pub fn has_field(&self, class: TypeId, name: &str) -> bool {
        self.fields.get(&class).is_some_and(|s| s.contains(name))
    }

    /// Whether, inside `class` of `package`, the simple name `simple` resolves to something
    /// other than a top-level type of another package: a member type of the class or its
    /// supertypes, or a type of its own package.
    #[must_use]
    pub fn hides(&self, class: TypeId, package: &str, simple: &str) -> bool {
        self.has_member_type(class, simple) || self.package_has(package, simple)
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
    }
}
