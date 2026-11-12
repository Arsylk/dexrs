//! Class aliases for obscured root packages (`docs/DECOMPILE.md` §7, "Obscured packages",
//! and §2, "Aliases").
//!
//! A qualified name whose first segment is the simple name of a variable or a type in scope
//! where it prints resolves to that variable or type (JLS §6.4.2), so the printer imports
//! such a type and prints its simple name. That is possible only when the simple name is
//! free in the compilation unit; obfuscated applications (classes `k`, `d` beside root
//! packages `k`, `d`) break it constantly. The plan guarantees it: a top-level type
//! referenced from a unit in which its root package is obscured, and whose simple name is
//! that of another type in the unit's scope or of another type the unit references, gets
//! a class alias `C<id>`, unique program-wide.
//!
//! Per unit, from the alias table as the earlier rules left it (fields named like a root
//! package used in their scope are renamed already, except enum constants, whose names
//! `name()` returns; the caller names the roots those obscure in each unit):
//!
//! - the types it **references**: by instruction (the class an instruction names, the class
//!   of a member it names, the return type of a method it calls and the type of a field it
//!   accesses, which its printed code may declare a variable of), by the IR stage's cleaned
//!   IRs (`docs/DEOBF.md` §1.4: the members they name that the lifted IRs do not, read as
//!   instructions are, and a method's parameter types too, since a cleaned IR need not hold
//!   the `check-cast` that lifted code carries before a call, so the printed code may cast an
//!   argument to its parameter's type) and by declaration (the plan's declaration
//!   references: prototypes, field types, supertypes, annotations, and the classes the
//!   cleaned IRs add), each as its top-level class (a member type prints qualified by it);
//! - the simple names in its **scope**: its classes, the member types of its classes and of
//!   all their supertypes (framework ones included), and the top-level types of its
//!   package;
//! - a root package is **obscured** when it is one of those names, the simple name of a
//!   type the unit references (the printer may import it), or the name of an enum constant
//!   of the unit;
//! - every referenced type of another package under an obscured root must be imported; one
//!   whose simple name is in the scope or is that of another referenced type is renamed;
//! - a referenced type of the unit's own package whose simple name a member type in scope
//!   shadows prints qualified, so under an obscured root it is renamed too (package `j0`
//!   holding an interface `j0.j0`, a class of `j0` with a member type `a` naming `j0.a`).
//!
//! The units are read in parallel, the renamed classes merged and named in `ClassId` order;
//! a framework class cannot be renamed and is left as it is. A unit whose enum constant
//! obscures a root under which such a framework class would need the rename is reported
//! back, so that the constant is renamed instead.
//!
//! Each unit pays for its references and the member types its classes see; the top-level
//! types of its package are looked up, never copied, so a program repackaged into one
//! package costs linear time.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use dexrs_ast::{AliasTable, ClassAlias, ClassNesting};
use dexrs_idioms::{DeclRefs, RefKey};
use dexrs_model::{ClassId, Program, TypeId};
use rayon::prelude::*;

use super::aliases::class_rename;
use super::units::Units;
use crate::names::binary_name;

/// How many enclosing classes the walk to a member type's top-level class follows.
const MAX_OUTERS: usize = 256;

/// How many supertypes one class's walk visits at most.
const MAX_SUPERTYPES: usize = 4096;

/// A type's printed identity, as the walks need it.
struct Printed {
    /// Its printed simple name.
    simple: Box<str>,
    /// The first segment of its printed package, `None` in the unnamed package.
    root: Option<Box<str>>,
    /// Its printed package.
    package: Box<str>,
}

/// What [`rename`] did.
#[derive(Debug, Default)]
pub(crate) struct Renamed {
    /// How many classes it renamed.
    pub count: usize,
    /// The units (by top-level class) and roots of `variables` that the renames could not
    /// make printable: a framework type under the root would need a new name.
    pub unresolved: BTreeSet<(ClassId, String)>,
}

/// Renames the classes that obscured root packages make unprintable (module docs) in `t`.
/// `stage_refs` holds the references the IR stage's cleaned IRs add (`None` when no stage
/// ran), whose class keys `decl_refs` holds too; `variables` lists, per unit (by top-level
/// class), the root packages that enum constants of the unit obscure.
pub(crate) fn rename(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    stage_refs: Option<&DeclRefs>,
    variables: &BTreeMap<ClassId, BTreeSet<String>>,
    t: &mut AliasTable,
) -> Renamed {
    let s = program.symbols();
    // The top-level class of every member class, and the printed member types of each
    // class, by the alias table (framework member classes included).
    let mut members_of: HashMap<TypeId, Vec<Box<str>>> = HashMap::new();
    for (_, a) in t.classes() {
        if a.nesting == ClassNesting::Member {
            if let Some(o) = a.outer {
                members_of.entry(o).or_default().push(a.simple.clone());
            }
        }
    }
    let top_of = |ty: TypeId| -> Option<TypeId> {
        let mut at = ty;
        for _ in 0..MAX_OUTERS {
            let a = t.class_name(s, at);
            match (a.nesting, a.outer) {
                (ClassNesting::TopLevel, _) => return Some(at),
                (ClassNesting::Member, Some(o)) => at = o,
                // Local and anonymous classes are named only in their own unit.
                _ => return None,
            }
        }
        None
    };
    let printed = |ty: TypeId| -> Printed {
        let a = t.class_name(s, ty);
        let root = a
            .package
            .split('.')
            .next()
            .filter(|r| !r.is_empty())
            .map(Into::into);
        Printed {
            simple: a.simple.as_ref().into(),
            root,
            package: a.package.as_ref().into(),
        }
    };
    // The class type an instruction or declaration names: an array's element class.
    let class_type = |ty: TypeId| -> Option<TypeId> {
        let d = s.type_desc(ty);
        let e = d.trim_start_matches('[');
        if !e.starts_with('L') {
            return None;
        }
        if e.len() == d.len() {
            Some(ty)
        } else {
            s.lookup_type(e)
        }
    };
    let unit_of = |c: ClassId| units.top.get(c.index()).copied();
    let unit_of_site = |site: &dexrs_model::Site| -> Option<ClassId> {
        unit_of(program.class_id(s.get_method(site.method)?.class)?)
    };
    // (unit, referenced top-level type) pairs: instructions by the type they name, then by
    // the member they name, then declarations.
    let mut pairs: Vec<(ClassId, TypeId)> = s
        .type_ids()
        .collect::<Vec<_>>()
        .par_iter()
        .flat_map_iter(|&ty| {
            let top = class_type(ty).and_then(top_of);
            let sites = program.xrefs_to_type(ty);
            top.into_iter()
                .flat_map(move |top| {
                    sites
                        .iter()
                        .filter_map(move |x| Some((unit_of_site(x)?, top)))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    pairs.par_extend(
        s.method_ids()
            .collect::<Vec<_>>()
            .par_iter()
            .flat_map_iter(|&m| {
                let named: Vec<TypeId> = s
                    .get_method(m)
                    .map(|x| {
                        let ret = s.get_proto(x.proto).map(|p| p.ret);
                        std::iter::once(x.class).chain(ret).collect()
                    })
                    .unwrap_or_default();
                let tops: Vec<TypeId> = named
                    .into_iter()
                    .filter_map(|ty| class_type(ty).and_then(top_of))
                    .collect();
                let sites = program
                    .xrefs_to_method(m)
                    .iter()
                    .chain(program.handle_refs_to_method(m));
                let units: BTreeSet<ClassId> = if tops.is_empty() {
                    BTreeSet::new()
                } else {
                    sites.filter_map(unit_of_site).collect()
                };
                units
                    .into_iter()
                    .flat_map(|u| tops.iter().map(move |&ty| (u, ty)))
                    .collect::<Vec<_>>()
            }),
    );
    pairs.par_extend(
        s.field_ids()
            .collect::<Vec<_>>()
            .par_iter()
            .flat_map_iter(|&f| {
                let tops: Vec<TypeId> = s
                    .get_field(f)
                    .map(|x| [x.class, x.ty])
                    .into_iter()
                    .flatten()
                    .filter_map(|ty| class_type(ty).and_then(top_of))
                    .collect();
                let sites = program
                    .xrefs_to_field(f)
                    .iter()
                    .chain(program.handle_refs_to_field(f));
                let units: BTreeSet<ClassId> = if tops.is_empty() {
                    BTreeSet::new()
                } else {
                    sites.filter_map(unit_of_site).collect()
                };
                units
                    .into_iter()
                    .flat_map(|u| tops.iter().map(move |&ty| (u, ty)))
                    .collect::<Vec<_>>()
            }),
    );
    for (key, classes) in decl_refs.iter() {
        let RefKey::Class(ty) = key else {
            continue;
        };
        let Some(top) = class_type(ty).and_then(top_of) else {
            continue;
        };
        pairs.extend(classes.iter().filter_map(|&c| Some((unit_of(c)?, top))));
    }
    // The members the cleaned IRs name that their lifted IRs do not (`docs/DEOBF.md` §1.4),
    // read as an instruction's are, and a method's parameter types too (module docs). Only
    // the stage's member keys: the declaration references' own member keys (annotation
    // values) stay unread, as without a plugin.
    for (key, classes) in stage_refs.into_iter().flat_map(DeclRefs::iter) {
        let named: Vec<TypeId> = match key {
            RefKey::Field(f) => s.get_field(f).map(|x| vec![x.class, x.ty]),
            RefKey::Method(m) => s.get_method(m).map(|x| {
                let mut named = vec![x.class];
                if let Some(p) = s.get_proto(x.proto) {
                    named.push(p.ret);
                    named.extend(p.params.iter().copied());
                }
                named
            }),
            // Read with the declaration references, which hold them too.
            RefKey::Class(_) => None,
        }
        .unwrap_or_default();
        let tops: BTreeSet<TypeId> = named
            .into_iter()
            .filter_map(|ty| class_type(ty).and_then(top_of))
            .collect();
        for &c in classes {
            if let Some(u) = unit_of(c) {
                pairs.extend(tops.iter().map(|&ty| (u, ty)));
            }
        }
    }
    pairs.par_sort_unstable();
    pairs.dedup();
    // Per unit: its classes, and the types it references.
    let mut classes_of: BTreeMap<ClassId, Vec<ClassId>> = BTreeMap::new();
    for (i, &top) in units.top.iter().enumerate() {
        if let Ok(i) = u32::try_from(i) {
            classes_of.entry(top).or_default().push(ClassId(i));
        }
    }
    let mut refs_of: BTreeMap<ClassId, Vec<TypeId>> = BTreeMap::new();
    for (u, ty) in pairs {
        refs_of.entry(u).or_default().push(ty);
    }
    // The top-level types of every package, by printed simple name.
    let mut package_types: HashMap<Box<str>, HashSet<Box<str>>> = HashMap::new();
    for ty in s.type_ids() {
        if !s.type_desc(ty).starts_with('L')
            || !(program.is_defined(ty) || program.class_decl(ty).is_some())
        {
            continue;
        }
        let a = t.class_name(s, ty);
        if a.nesting == ClassNesting::TopLevel {
            package_types
                .entry(a.package.as_ref().into())
                .or_default()
                .insert(a.simple.as_ref().into());
        }
    }
    let units: Vec<(&ClassId, &Vec<ClassId>)> = classes_of.iter().collect();
    let none = BTreeSet::new();
    let found: Vec<Colliding> = units
        .par_iter()
        .map(|&(top, classes)| {
            let refs = refs_of.get(top).map_or(&[][..], Vec::as_slice);
            colliding(
                program,
                *top,
                classes,
                refs,
                variables.get(top).unwrap_or(&none),
                &printed,
                &members_of,
                &package_types,
            )
        })
        .collect();
    let mut out = Renamed::default();
    let mut renamed: BTreeSet<ClassId> = BTreeSet::new();
    for (&(top, _), c) in units.iter().zip(found) {
        renamed.extend(c.classes);
        out.unresolved
            .extend(c.unresolved.into_iter().map(|r| (*top, r.into())));
    }
    if renamed.is_empty() {
        return out;
    }
    // New names, unique program-wide: no printed simple name of any class nor any root
    // package (a class named like a root package would obscure it in its turn).
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for ty in s.type_ids() {
        if s.type_desc(ty).starts_with('L') {
            let p = printed(ty);
            taken.insert(p.simple.into());
            if let Some(r) = p.root {
                taken.insert(r.into());
            }
        }
    }
    let mut aliases: Vec<(TypeId, ClassAlias)> = Vec::with_capacity(renamed.len());
    for &c in &renamed {
        let Some(def) = program.get_class_by_id(c) else {
            continue;
        };
        let p = printed(def.ty);
        let name = class_rename(c, &taken);
        taken.insert(name.clone());
        let original = binary_name(s, def.ty).replace('/', ".");
        aliases.push((
            def.ty,
            ClassAlias::top_level(&p.package, &name).renamed(&original),
        ));
    }
    out.count = aliases.len();
    for (ty, a) in aliases {
        t.set_class(ty, a);
    }
    out
}

/// A referenced type and its printed identity.
type Referenced = (TypeId, Printed);

/// What [`colliding`] found in one unit.
#[derive(Default)]
struct Colliding {
    /// The program classes to rename.
    classes: Vec<ClassId>,
    /// The roots of the unit's enum constants under which a framework class would need a
    /// new name.
    unresolved: BTreeSet<Box<str>>,
}

/// The program classes unit `top` (of classes `classes`, referencing the top-level types
/// `refs`, its enum constants obscuring the roots `variables`) needs renamed: the
/// referenced top-level types of other packages whose root package the unit obscures and
/// whose simple name is in the unit's scope or is that of another referenced type, and the
/// referenced types of its own package that a member type in scope shadows, under an
/// obscured root. A framework type that would need the rename under a root of `variables`
/// is reported instead.
#[allow(
    clippy::too_many_arguments,
    reason = "the unit, and the program-wide indexes every unit reads"
)]
fn colliding(
    program: &Program<'_>,
    top: ClassId,
    classes: &[ClassId],
    refs: &[TypeId],
    variables: &BTreeSet<String>,
    printed: &(dyn Fn(TypeId) -> Printed + Sync),
    members_of: &HashMap<TypeId, Vec<Box<str>>>,
    package_types: &HashMap<Box<str>, HashSet<Box<str>>>,
) -> Colliding {
    let Some(top_ty) = program.get_class_by_id(top).map(|d| d.ty) else {
        return Colliding::default();
    };
    let package = printed(top_ty).package;
    let own: BTreeSet<TypeId> = classes
        .iter()
        .filter_map(|&c| program.get_class_by_id(c).map(|d| d.ty))
        .collect();
    // The referenced types, of other packages and of the unit's own.
    let (foreign, same): (Vec<Referenced>, Vec<Referenced>) = refs
        .iter()
        .filter(|ty| !own.contains(ty))
        .map(|&ty| (ty, printed(ty)))
        .partition(|(_, p)| p.package != package);
    if foreign.is_empty() && same.is_empty() {
        return Colliding::default();
    }
    let mut by_simple: HashMap<&str, usize> = HashMap::new();
    for (_, p) in &foreign {
        *by_simple.entry(&p.simple).or_default() += 1;
    }
    let members = member_names(program, &own, members_of);
    let package_has = package_types.get(package.as_ref());
    let in_scope = |n: &str| package_has.is_some_and(|p| p.contains(n)) || members.contains(n);
    // A type of the unit's package prints qualified where a member type shadows it.
    let shadowed: Vec<&Referenced> = same
        .iter()
        .filter(|(_, p)| p.root.is_some() && members.contains(p.simple.as_ref()))
        .collect();
    // A root no name of the unit can obscure needs nothing more.
    let roots: HashSet<&str> = foreign
        .iter()
        .chain(shadowed.iter().copied())
        .filter_map(|(_, p)| p.root.as_deref())
        .collect();
    let obscured: HashSet<&str> = roots
        .into_iter()
        .filter(|r| in_scope(r) || by_simple.contains_key(r) || variables.contains(*r))
        .collect();
    if obscured.is_empty() {
        return Colliding::default();
    }
    let under = |p: &Printed| p.root.as_deref().is_some_and(|r| obscured.contains(r));
    let foreign_hits = foreign.iter().filter(|(_, p)| {
        under(p)
            && (in_scope(p.simple.as_ref())
                || by_simple.get(p.simple.as_ref()).is_some_and(|&n| n > 1))
    });
    let same_hits = shadowed.into_iter().filter(|(_, p)| under(p));
    let mut out = Colliding::default();
    for (ty, p) in foreign_hits.chain(same_hits) {
        match program.class_id(*ty) {
            Some(c) => out.classes.push(c),
            None => {
                if let Some(r) = p.root.as_deref().filter(|r| variables.contains(*r)) {
                    out.unresolved.insert(r.into());
                }
            }
        }
    }
    out
}

/// The simple names of the member types of the classes `own` and of all their supertypes
/// (framework ones included).
fn member_names<'m>(
    program: &Program<'_>,
    own: &BTreeSet<TypeId>,
    members_of: &'m HashMap<TypeId, Vec<Box<str>>>,
) -> HashSet<&'m str> {
    let mut out: HashSet<&'m str> = HashSet::new();
    let mut seen: HashSet<TypeId> = HashSet::new();
    let mut stack: Vec<TypeId> = own.iter().copied().collect();
    while let Some(ty) = stack.pop() {
        if seen.len() > MAX_SUPERTYPES.saturating_mul(own.len().max(1)) {
            break;
        }
        if !seen.insert(ty) {
            continue;
        }
        if let Some(m) = members_of.get(&ty) {
            out.extend(m.iter().map(AsRef::as_ref));
        }
        if let Some(d) = program.class_decl(ty) {
            stack.extend(d.superclass);
            stack.extend(d.interfaces.iter().copied());
        }
    }
    out
}
