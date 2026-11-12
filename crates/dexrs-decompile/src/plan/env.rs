//! The name environment (`docs/DECOMPILE.md` §2, "Name environment"): for every class the
//! top-level types of its package, the member types of the class and of all its
//! supertypes (framework ones included), and the fields it declares or inherits, all by
//! their printed names.
//!
//! Materialising the inherited names of every class program-wide costs (classes x
//! inherited names), which a hostile input makes quadratic in time and memory (one
//! interface with N fields named like classes, implemented by N classes). The plan's
//! [`compute`] therefore keeps only what is linear in the program: the top-level types of
//! every package of a defined class (framework ones included) and of `java.lang`, and each
//! class's *own* member types. [`for_unit`] completes it for one unit when it prints, which
//! is all the printer asks about (`dexrs_ast::NameEnv`): the member types and field names
//! each class of the unit declares or inherits, the field names of the classes enclosing
//! the member types the unit names, and the types of the unit's package that the printer
//! may confuse with a type of another package. Each unit pays for the names visible in its
//! own classes, as its printing does.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{AliasTable, ClassNesting, NameEnv};
use dexrs_model::{Program, TypeId};

/// How many supertypes one class's walk visits at most.
const MAX_SUPERTYPES: usize = 4096;

/// How many enclosing classes the walk from a member type to its outer classes visits.
const MAX_OUTERS: usize = 256;

/// The package every compilation unit imports on demand (JLS §7.3).
const JAVA_LANG: &str = "java.lang";

/// Builds the program-wide part of the name environment: the top-level types of every
/// package of a defined class and of `java.lang`, and every class's own member types.
pub(crate) fn compute(program: &Program<'_>, aliases: &AliasTable) -> NameEnv {
    let s = program.symbols();
    let mut env = NameEnv::new();
    // Packages of the defined classes, by printed name.
    let mut packages: BTreeSet<String> = BTreeSet::new();
    for c in program.classes() {
        let name = aliases.class_name(s, c.ty);
        if name.nesting == ClassNesting::TopLevel {
            env.add_package_type(&name.package, &name.simple);
            packages.insert(name.package.into_owned());
        }
    }
    if let Some(set) = program.framework() {
        for c in set.classes() {
            let Some(ty) = s.lookup_type(c.descriptor()) else {
                continue;
            };
            if program.is_defined(ty) {
                continue;
            }
            let name = aliases.class_name(s, ty);
            if name.nesting == ClassNesting::TopLevel
                && (packages.contains(name.package.as_ref()) || name.package == JAVA_LANG)
            {
                env.add_package_type(&name.package, &name.simple);
            }
        }
    }
    // Own member types by outer class: every class the alias table prints as a member.
    for (_, a) in aliases.classes() {
        if a.nesting == ClassNesting::Member {
            if let Some(outer) = a.outer {
                env.add_member_type(outer, &a.simple);
            }
        }
    }
    env
}

/// The name environment one unit prints with: `base` (the plan's, from [`compute`])
/// completed for the unit's classes `classes`, of printed package `package`, whose printed
/// code names the types `referenced`.
///
/// - Every class of the unit gets the member types and field names it declares or
///   inherits.
/// - Every class enclosing a member type the unit names (or one of the unit's classes)
///   gets those of its inherited field names that equal one of its own member types' names:
///   the printer asks whether `Outer.Inner` would read a field `Inner` of `Outer`.
/// - Every interface the unit declares or names is recorded as one
///   (`NameEnv::add_interface`).
/// - The unit's package gets those of its top-level types whose simple name is the name of
///   a `java.lang` type, of a type the unit names, of the first segment of the package of
///   a type the unit names, or of a class of the unit: a type of the package shadows a
///   `java.lang` type, which the printer would otherwise write by its simple name, and
///   obscures a package of its name (JLS §6.4.2: in package `p` holding a class `k`, the
///   qualified name `k.d` of class `d` of package `k` means a member of `p.k`); for a type
///   of another package that a single-type import brings in, the import shadows the
///   package's type in that file (JLS §6.4.1), so only the names the unit prints matter.
pub(crate) fn for_unit(
    program: &Program<'_>,
    aliases: &AliasTable,
    base: &NameEnv,
    package: &str,
    classes: &[TypeId],
    referenced: &BTreeSet<TypeId>,
) -> NameEnv {
    let s = program.symbols();
    let mut env = NameEnv::new();
    let mut direct = Direct::new();
    let mut own_fields: BTreeMap<TypeId, BTreeSet<String>> = BTreeMap::new();
    // Packages.
    let mut names: BTreeSet<String> = base.package_types(JAVA_LANG).map(str::to_owned).collect();
    for &t in classes.iter().chain(referenced) {
        let a = aliases.class_name(s, t);
        // The first segment of its package: a type of the unit's package of that name
        // obscures the qualified name (JLS §6.4.2), which the printer must then avoid.
        if let Some(root) = a.package.split('.').next().filter(|r| !r.is_empty()) {
            names.insert(root.to_owned());
        }
        names.insert(a.simple.into_owned());
    }
    for n in &names {
        if base.package_has(package, n) {
            env.add_package_type(package, n);
        }
    }
    // The interfaces the unit declares or names (`docs/DECOMPILE.md` §2): a static method
    // of one is qualified only by its name (JLS §15.12.3), which the printer must know when a
    // field obscures it.
    for &t in classes.iter().chain(referenced) {
        if program
            .class_decl(t)
            .is_some_and(|d| d.access.is_interface())
        {
            env.add_interface(t);
        }
    }
    // The unit's classes: everything they declare or inherit.
    for &c in classes {
        for t in supertypes(program, c, &mut direct) {
            for m in base.member_types(t) {
                env.add_member_type(c, m);
            }
            let fields = own_fields
                .entry(t)
                .or_insert_with(|| field_names(program, aliases, t));
            for f in fields.iter() {
                env.add_field_name(c, f);
            }
        }
    }
    // The outer classes of the member types the unit names: a field named like one of their
    // own member types.
    let mut outers: BTreeSet<TypeId> = BTreeSet::new();
    for &t in referenced.iter().chain(classes) {
        let mut at = t;
        for _ in 0..MAX_OUTERS {
            let a = aliases.class_name(s, at);
            match (a.nesting, a.outer) {
                (ClassNesting::Member, Some(o)) => {
                    if !outers.insert(o) {
                        break;
                    }
                    at = o;
                }
                _ => break,
            }
        }
    }
    for o in outers {
        let own: BTreeSet<&str> = base.member_types(o).collect();
        if own.is_empty() {
            continue;
        }
        for t in supertypes(program, o, &mut direct) {
            let fields = own_fields
                .entry(t)
                .or_insert_with(|| field_names(program, aliases, t));
            for f in fields.iter().filter(|f| own.contains(f.as_str())) {
                env.add_field_name(o, f);
            }
        }
    }
    env
}

/// The direct supertypes of each type the walks visited, read once.
type Direct = BTreeMap<TypeId, Box<[TypeId]>>;

/// `ty` and all its supertypes, superclasses and interfaces, framework ones included.
fn supertypes(program: &Program<'_>, ty: TypeId, direct: &mut Direct) -> Vec<TypeId> {
    let mut out = vec![ty];
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([ty]);
    let mut i = 0;
    while let Some(&t) = out.get(i) {
        i += 1;
        if out.len() > MAX_SUPERTYPES {
            break;
        }
        let sups = direct.entry(t).or_insert_with(|| {
            program
                .class_decl(t)
                .map(|d| {
                    d.superclass
                        .into_iter()
                        .chain(d.interfaces.iter().copied())
                        .collect()
                })
                .unwrap_or_default()
        });
        for &sup in sups.iter() {
            if seen.insert(sup) {
                out.push(sup);
            }
        }
    }
    out
}

/// The printed names of the fields class `ty` declares: a defined class's by the alias
/// table, a framework class's from the class set.
fn field_names(program: &Program<'_>, aliases: &AliasTable, ty: TypeId) -> BTreeSet<String> {
    let s = program.symbols();
    if let Some(def) = program.class(ty) {
        return def
            .fields
            .iter()
            .map(|f| aliases.field_name(s, f.id).to_owned())
            .collect();
    }
    let Some(set) = program.framework() else {
        return BTreeSet::new();
    };
    set.find(s.type_desc(ty))
        .map(|c| c.fields().map(|f| f.name().to_owned()).collect())
        .unwrap_or_default()
}
