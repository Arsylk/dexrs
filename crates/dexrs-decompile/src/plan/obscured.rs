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
//! The units are read in parallel, the renamed classes merged and named in `TypeId` order;
//! a framework class cannot be renamed and is left as it is. A unit whose enum constant
//! obscures a root under which such a framework class would need the rename is reported
//! back, so that the constant is renamed instead.
//!
//! A renamed class takes a derived name, so the run's name provider is asked about it as
//! about the other renames of `docs/DECOMPILE.md` §2 (`docs/PLUGINS.md` §4.3: the plan asks
//! wherever the table would print a derived name). Its proposal stands in for the original
//! name: one the class rules would rename (no valid type name, a short name under the
//! short-name rule, a qualified name that is a package) is ignored, and the proposal must
//! be as unique as the derived name, no printed simple name of any class, no root package
//! and no original simple name of any class. Else the proposal followed by the class's
//! number is tried, then the derived name. The renamed classes take their names in key
//! order, by `TypeId` (`docs/PLUGINS.md` §4.3), so of two classes given the same proposal
//! the one whose type sorts first keeps it unnumbered.
//!
//! Each unit pays for its references and the member types its classes see; the top-level
//! types of its package are looked up, never copied, so a program repackaged into one
//! package costs linear time.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use dexrs_ast::{AliasTable, ClassAlias, ClassNesting};
use dexrs_idioms::{DeclRefs, RefKey};
use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};
use rayon::prelude::*;

use dexrs_plugin::NameProvider;

use super::aliases::{
    FwSuperEntry, FwSupers, ShortRule, class_rename_with, is_valid_type_name_for, java_package_for,
    last_segment,
};
use super::units::Units;
use crate::names::binary_name;

/// How many enclosing classes the walk to a member type's top-level class follows.
const MAX_OUTERS: usize = 256;

/// How many supertypes one class's walk visits at most.
const MAX_SUPERTYPES: usize = 4096;

/// A type's printed identity, as the walks need it (borrowing from `Symbols` and
/// `AliasTable` wherever possible).
struct Printed<'a> {
    /// Its printed simple name.
    simple: Cow<'a, str>,
    /// The first segment of its printed package, `None` in the unnamed package.
    root: Option<&'a str>,
    /// Its printed package.
    package: Cow<'a, str>,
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

/// What the renames ask the run's name provider (module docs).
#[derive(Clone, Copy)]
pub(crate) struct Proposals<'r, 'a> {
    /// The run's name provider (`Hooks::names`).
    pub provider: Option<&'r dyn NameProvider>,
    /// The short-name rule, when it is on: a proposal it would rename is ignored.
    pub short: Option<&'r ShortRule<'a>>,
    /// Whether `--target kotlin` is active (`docs/KOTLIN.md` §5.1).
    pub kotlin: bool,
}

/// Renames the classes that obscured root packages make unprintable (module docs) in `t`.
/// `stage_refs` holds the references the IR stage's cleaned IRs add (`None` when no stage
/// ran), whose class keys `decl_refs` holds too; `variables` lists, per unit (by top-level
/// class), the root packages that enum constants of the unit obscure; `proposals` says whom
/// to ask for the new names' bases.
#[allow(
    clippy::too_many_arguments,
    reason = "shares precomputed framework supertypes from aliases::compute"
)]
pub(crate) fn rename(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    stage_refs: Option<&DeclRefs>,
    variables: &BTreeMap<ClassId, BTreeSet<String>>,
    proposals: Proposals<'_, '_>,
    fw_supers: &FwSupers,
    t: &mut AliasTable,
) -> Renamed {
    // Compute all new aliases while holding only a shared borrow of `t`, then apply them
    // after dropping the borrow.
    let (out, aliases) = compute_aliases(
        program, units, decl_refs, stage_refs, variables, proposals, fw_supers, t,
    );
    for (ty, a) in aliases {
        t.set_class(ty, a);
    }
    out
}

#[allow(
    clippy::too_many_arguments,
    reason = "inner read-only phase so `&AliasTable` borrows can drop before mutating `t`"
)]
fn compute_aliases(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    stage_refs: Option<&DeclRefs>,
    variables: &BTreeMap<ClassId, BTreeSet<String>>,
    proposals: Proposals<'_, '_>,
    fw_supers: &FwSupers,
    t: &AliasTable,
) -> (Renamed, Vec<(TypeId, ClassAlias)>) {
    // The per-unit lists below shadow the name.
    let unit_table = units;
    let s = program.symbols();
    let type_count = s.type_count();
    let method_count = s.method_count();
    let field_count = s.field_count();
    let class_count = units.top.len();
    // Dense printed member types of each class, by `TypeId` index (borrowing from `t`).
    let mut members_of: Vec<Vec<&str>> = vec![Vec::new(); type_count];
    for (_, a) in t.classes() {
        if a.nesting == ClassNesting::Member {
            if let Some(o) = a.outer {
                if let Some(list) = members_of.get_mut(o.index()) {
                    list.push(a.simple.as_ref());
                }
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
    let make_printed = |ty: TypeId| -> Printed<'_> {
        if let Some(a) = t.class(ty) {
            let root = a.package.split('.').next().filter(|r| !r.is_empty());
            return Printed {
                simple: Cow::Borrowed(a.simple.as_ref()),
                root,
                package: Cow::Borrowed(a.package.as_ref()),
            };
        }
        let desc = s.type_desc(ty);
        if let Some(inner) = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')) {
            if let Some((raw_pkg, simple)) = inner.rsplit_once('/') {
                let root = raw_pkg.split('/').next().filter(|r| !r.is_empty());
                let package = if raw_pkg.contains('/') {
                    Cow::Owned(raw_pkg.replace('/', "."))
                } else {
                    Cow::Borrowed(raw_pkg)
                };
                return Printed {
                    simple: Cow::Borrowed(simple),
                    root,
                    package,
                };
            }
            return Printed {
                simple: Cow::Borrowed(inner),
                root: None,
                package: Cow::Borrowed(""),
            };
        }
        let a = t.class_name(s, ty);
        let root = match &a.package {
            Cow::Borrowed(p) => p.split('.').next().filter(|r| !r.is_empty()),
            Cow::Owned(_) => None,
        };
        Printed {
            simple: a.simple,
            root,
            package: a.package,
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
    // Precompute `type_top[ty]` and `printed_table[ty]` once in parallel across all TypeIds.
    let fw_set = program.framework();
    let (type_top, printed_table): (Vec<Option<TypeId>>, Vec<Option<Printed<'_>>>) = (0
        ..type_count)
        .into_par_iter()
        .map(|idx| {
            let Ok(raw) = u32::try_from(idx) else {
                return (None, None);
            };
            let ty = TypeId(raw);
            let desc = s.type_desc(ty);
            let top = class_type(ty).and_then(top_of);
            let pr = desc.starts_with('L').then(|| make_printed(ty));
            (top, pr)
        })
        .unzip();
    let unit_of = |c: ClassId| units.top.get(c.index()).copied();
    // Dense `TypeId -> unit top ClassId` table (`u32::MAX` if not a defined class).
    let mut type_unit: Vec<u32> = vec![u32::MAX; type_count];
    for c in program.classes() {
        if let Some(u) = unit_of(c.id) {
            if let Some(slot) = type_unit.get_mut(c.ty.index()) {
                *slot = u.0;
            }
        }
    }
    let unit_of_site = |site: &dexrs_model::Site| -> Option<ClassId> {
        let m = s.get_method(site.method)?;
        let raw = *type_unit.get(m.class.index())?;
        (raw != u32::MAX).then_some(ClassId(raw))
    };
    // (unit, referenced top-level type) pairs: instructions by the type they name, then by
    // the member they name, then declarations. Chunked parallel loops avoid per-method/field
    // heap allocations.
    let type_chunks: Vec<Vec<(ClassId, TypeId)>> = (0..type_count)
        .into_par_iter()
        .chunks(1024)
        .map(|chunk| {
            let mut local = Vec::new();
            for idx in chunk {
                let Some(top) = type_top.get(idx).copied().flatten() else {
                    continue;
                };
                let Ok(raw) = u32::try_from(idx) else {
                    continue;
                };
                let mut last_u: Option<ClassId> = None;
                for x in program.xrefs_to_type(TypeId(raw)) {
                    if let Some(u) = unit_of_site(x) {
                        if last_u != Some(u) {
                            last_u = Some(u);
                            local.push((u, top));
                        }
                    }
                }
            }
            local
        })
        .collect();
    let method_chunks: Vec<Vec<(ClassId, TypeId)>> = (0..method_count)
        .into_par_iter()
        .chunks(2048)
        .map(|chunk| {
            let mut local = Vec::new();
            for idx in chunk {
                let Ok(raw) = u32::try_from(idx) else {
                    continue;
                };
                let m = MethodId(raw);
                let Some(x) = s.get_method(m) else {
                    continue;
                };
                let t0 = type_top.get(x.class.index()).copied().flatten();
                let t1_raw = s
                    .get_proto(x.proto)
                    .and_then(|p| type_top.get(p.ret.index()).copied().flatten());
                let t1 = t1_raw.filter(|&r| Some(r) != t0);
                if t0.is_none() && t1.is_none() {
                    continue;
                }
                let mut last_u: Option<ClassId> = None;
                let sites = program
                    .xrefs_to_method(m)
                    .iter()
                    .chain(program.handle_refs_to_method(m));
                for site in sites {
                    if let Some(u) = unit_of_site(site) {
                        if last_u != Some(u) {
                            last_u = Some(u);
                            if let Some(ty) = t0 {
                                local.push((u, ty));
                            }
                            if let Some(ty) = t1 {
                                local.push((u, ty));
                            }
                        }
                    }
                }
            }
            local
        })
        .collect();
    let field_chunks: Vec<Vec<(ClassId, TypeId)>> = (0..field_count)
        .into_par_iter()
        .chunks(2048)
        .map(|chunk| {
            let mut local = Vec::new();
            for idx in chunk {
                let Ok(raw) = u32::try_from(idx) else {
                    continue;
                };
                let f = FieldId(raw);
                let Some(x) = s.get_field(f) else {
                    continue;
                };
                let t0 = type_top.get(x.class.index()).copied().flatten();
                let t1 = type_top
                    .get(x.ty.index())
                    .copied()
                    .flatten()
                    .filter(|&r| Some(r) != t0);
                if t0.is_none() && t1.is_none() {
                    continue;
                }
                let mut last_u: Option<ClassId> = None;
                let sites = program
                    .xrefs_to_field(f)
                    .iter()
                    .chain(program.handle_refs_to_field(f));
                for site in sites {
                    if let Some(u) = unit_of_site(site) {
                        if last_u != Some(u) {
                            last_u = Some(u);
                            if let Some(ty) = t0 {
                                local.push((u, ty));
                            }
                            if let Some(ty) = t1 {
                                local.push((u, ty));
                            }
                        }
                    }
                }
            }
            local
        })
        .collect();
    let total_pairs: usize = type_chunks
        .iter()
        .chain(&method_chunks)
        .chain(&field_chunks)
        .map(Vec::len)
        .sum();
    let mut pairs: Vec<(ClassId, TypeId)> = Vec::with_capacity(total_pairs);
    for ch in type_chunks
        .into_iter()
        .chain(method_chunks)
        .chain(field_chunks)
    {
        pairs.extend(ch);
    }
    for (key, classes) in decl_refs.iter() {
        let RefKey::Class(ty) = key else {
            continue;
        };
        let Some(top) = type_top.get(ty.index()).copied().flatten() else {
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
            .filter_map(|ty| type_top.get(ty.index()).copied().flatten())
            .collect();
        for &c in classes {
            if let Some(u) = unit_of(c) {
                pairs.extend(tops.iter().map(|&ty| (u, ty)));
            }
        }
    }
    pairs.par_sort_unstable();
    pairs.dedup();
    // Per unit: its classes (dense by top ClassId), and its contiguous slice in `pairs`.
    let mut classes_of: Vec<Vec<ClassId>> = vec![Vec::new(); class_count];
    for (i, &top) in units.top.iter().enumerate() {
        if let Ok(i) = u32::try_from(i) {
            if let Some(list) = classes_of.get_mut(top.index()) {
                list.push(ClassId(i));
            }
        }
    }
    let mut ref_ranges: Vec<(usize, usize)> = vec![(0, 0); class_count];
    let mut pos = 0usize;
    while pos < pairs.len() {
        let Some(&(u, _)) = pairs.get(pos) else {
            break;
        };
        let start = pos;
        pos += 1;
        while pairs.get(pos).is_some_and(|&(u2, _)| u2 == u) {
            pos += 1;
        }
        if let Some(slot) = ref_ranges.get_mut(u.index()) {
            *slot = (start, pos);
        }
    }
    // The top-level types of every package that holds at least one defined class (borrowing
    // from `printed_table`). Framework types are only checked when their printed package
    // already holds a defined class, since `colliding` only looks up packages of defined units.
    let mut package_types: HashMap<&str, HashSet<&str>> = HashMap::new();
    for c in program.classes() {
        let is_top = t
            .class(c.ty)
            .is_none_or(|a| a.nesting == ClassNesting::TopLevel);
        if !is_top {
            continue;
        }
        if let Some(pr) = printed_table.get(c.ty.index()).and_then(Option::as_ref) {
            package_types
                .entry(pr.package.as_ref())
                .or_default()
                .insert(pr.simple.as_ref());
        }
    }
    if let Some(fw) = fw_set {
        for (idx, pr_opt) in printed_table.iter().enumerate() {
            let Some(pr) = pr_opt.as_ref() else {
                continue;
            };
            let Ok(raw) = u32::try_from(idx) else {
                continue;
            };
            let ty = TypeId(raw);
            if program.is_defined(ty) {
                continue;
            }
            let Some(pkg_set) = package_types.get_mut(pr.package.as_ref()) else {
                continue;
            };
            let is_top = t
                .class(ty)
                .is_none_or(|a| a.nesting == ClassNesting::TopLevel);
            if is_top && fw.find(s.type_desc(ty)).is_some() {
                pkg_set.insert(pr.simple.as_ref());
            }
        }
    }
    let active_units: Vec<ClassId> = classes_of
        .iter()
        .enumerate()
        .filter_map(|(i, list)| {
            if list.is_empty() {
                None
            } else {
                u32::try_from(i).ok().map(ClassId)
            }
        })
        .collect();
    let none = BTreeSet::new();
    let found: Vec<Colliding> = active_units
        .par_iter()
        .map(|&top| {
            let classes = classes_of.get(top.index()).map_or(&[][..], Vec::as_slice);
            let (rs, re) = ref_ranges.get(top.index()).copied().unwrap_or((0, 0));
            let refs = pairs.get(rs..re).unwrap_or(&[]);
            colliding(
                program,
                top,
                classes,
                refs,
                variables.get(&top).unwrap_or(&none),
                &printed_table,
                &members_of,
                fw_supers,
                &package_types,
            )
        })
        .collect();
    let mut out = Renamed::default();
    let mut renamed: BTreeSet<ClassId> = BTreeSet::new();
    for (&top, c) in active_units.iter().zip(found) {
        renamed.extend(c.classes);
        out.unresolved
            .extend(c.unresolved.into_iter().map(|r| (top, r.into())));
    }
    if renamed.is_empty() {
        return (out, Vec::new());
    }
    let asked = ask(program, unit_table, &renamed, proposals);
    // New names, unique program-wide: no printed simple name of any class nor any root
    // package (a class named like a root package would obscure it in its turn).
    // When no provider proposes names, every generated name has the form `C<digits>(_k)?`,
    // so only existing names starting with `C<digit>` can ever collide.
    let needs_all_taken = asked.is_some();
    let is_c_derived_shape = |name: &str| {
        let b = name.as_bytes();
        b.first() == Some(&b'C') && b.get(1).is_some_and(u8::is_ascii_digit)
    };
    let mut taken: HashSet<Cow<'_, str>> =
        HashSet::with_capacity(if needs_all_taken { type_count } else { 64 });
    for p in printed_table.iter().flatten() {
        if needs_all_taken || is_c_derived_shape(p.simple.as_ref()) {
            taken.insert(Cow::Borrowed(p.simple.as_ref()));
        }
        if let Some(r) = p.root {
            if needs_all_taken || is_c_derived_shape(r) {
                taken.insert(Cow::Borrowed(r));
            }
        }
    }
    // The names are decided in key order, classes by `TypeId` (`docs/PLUGINS.md` §4.3), as
    // the alias table's other class renames are: the first class to claim a proposal keeps
    // it unnumbered.
    let mut order: Vec<(TypeId, ClassId)> = renamed
        .iter()
        .filter_map(|&c| Some((program.get_class_by_id(c)?.ty, c)))
        .collect();
    order.sort_unstable();
    let mut aliases: Vec<(TypeId, ClassAlias)> = Vec::with_capacity(order.len());
    for &(_, c) in &order {
        let Some(def) = program.get_class_by_id(c) else {
            continue;
        };
        let pkg = printed_table
            .get(def.ty.index())
            .and_then(Option::as_ref)
            .map_or("", |p| p.package.as_ref());
        let name = asked
            .as_ref()
            .and_then(|a| a.name(c, def, pkg, proposals.short, proposals.kotlin, &taken))
            .unwrap_or_else(|| class_rename_with(c, taken.len(), |cand| taken.contains(cand)));
        taken.insert(Cow::Owned(name.clone()));
        let original = binary_name(s, def.ty).replace('/', ".");
        aliases.push((def.ty, ClassAlias::top_level(pkg, &name).renamed(&original)));
    }
    out.count = aliases.len();
    (out, aliases)
}

/// The name provider's answers about the classes the rule renames, with what a proposal is
/// checked against beyond the printed names.
struct Asked {
    /// The proposal for each renamed class that got one.
    bases: BTreeMap<ClassId, Box<str>>,
    /// Every package prefix of a top-level class, original (made printable) and printed: a
    /// class whose qualified name is one would clash with the package (JLS §7.1).
    prefixes: BTreeSet<String>,
    /// The original simple name of every class.
    originals: BTreeSet<String>,
}

impl Asked {
    /// The name class `c` (`def`, in printed package `package`) takes from its proposal:
    /// the proposal, else the proposal followed by the class's number, when free; `None`
    /// when it has no proposal, the class rules would rename the proposal, or neither form
    /// is free. A name is free when it is no printed simple name and no root package
    /// (`taken`) and no original simple name of any class.
    fn name(
        &self,
        c: ClassId,
        def: &dexrs_model::ClassDef,
        package: &str,
        short: Option<&ShortRule<'_>>,
        kotlin: bool,
        taken: &HashSet<Cow<'_, str>>,
    ) -> Option<String> {
        let base = self.bases.get(&c)?;
        let legal = |name: &str| {
            is_valid_type_name_for(name, kotlin)
                && !short.is_some_and(|r| r.class(def, name))
                && !self.prefixes.contains(&if package.is_empty() {
                    name.to_owned()
                } else {
                    format!("{package}.{name}")
                })
        };
        if !legal(base) {
            return None;
        }
        let free =
            |name: &str| legal(name) && !taken.contains(name) && !self.originals.contains(name);
        [base.to_string(), format!("{base}{}", c.0)]
            .into_iter()
            .find(|n| free(n))
    }
}

/// Asks the name provider about every class of `renamed`, in parallel; `None` when there
/// is no provider or it proposes nothing, so that no index is built.
fn ask(
    program: &Program<'_>,
    units: &Units,
    renamed: &BTreeSet<ClassId>,
    proposals: Proposals<'_, '_>,
) -> Option<Asked> {
    let provider = proposals.provider?;
    let s = program.symbols();
    let order: Vec<(ClassId, TypeId)> = renamed
        .iter()
        .filter_map(|&c| Some((c, program.get_class_by_id(c)?.ty)))
        .collect();
    let answers: Vec<Option<Box<str>>> = order
        .par_iter()
        .map(|&(_, ty)| provider.class_base(program, ty))
        .collect();
    let bases: BTreeMap<ClassId, Box<str>> = order
        .iter()
        .zip(answers)
        .filter_map(|(&(c, _), a)| Some((c, a?)))
        .collect();
    if bases.is_empty() {
        return None;
    }
    let mut prefixes: BTreeSet<String> = BTreeSet::new();
    let mut originals: BTreeSet<String> = BTreeSet::new();
    for c in program.classes() {
        let binary = binary_name(s, c.ty);
        originals.insert(last_segment(binary).to_owned());
        if let Some(n) = program.class_decl(c.ty).and_then(|d| d.simple_name.clone()) {
            originals.insert(n.to_string());
        }
        if units.top.get(c.id.index()) != Some(&c.id) {
            continue;
        }
        let (pkg, _) = java_package_for(binary, proposals.kotlin);
        let mut acc = String::new();
        for seg in pkg.split('.').filter(|x| !x.is_empty()) {
            if !acc.is_empty() {
                acc.push('.');
            }
            acc.push_str(seg);
            prefixes.insert(acc.clone());
        }
    }
    Some(Asked {
        bases,
        prefixes,
        originals,
    })
}

/// A referenced type and its borrowed printed identity.
type Referenced<'a> = (TypeId, &'a Printed<'a>);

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
fn colliding<'a>(
    program: &Program<'_>,
    top: ClassId,
    classes: &[ClassId],
    refs: &[(ClassId, TypeId)],
    variables: &BTreeSet<String>,
    printed_table: &'a [Option<Printed<'a>>],
    members_of: &[Vec<&str>],
    fw_supers: &[FwSuperEntry],
    package_types: &HashMap<&str, HashSet<&str>>,
) -> Colliding {
    if refs.is_empty() {
        return Colliding::default();
    }
    let Some(top_ty) = program.get_class_by_id(top).map(|d| d.ty) else {
        return Colliding::default();
    };
    let Some(top_printed) = printed_table.get(top_ty.index()).and_then(Option::as_ref) else {
        return Colliding::default();
    };
    let package = top_printed.package.as_ref();
    let own_vec: Vec<TypeId> = classes
        .iter()
        .filter_map(|&c| program.get_class_by_id(c).map(|d| d.ty))
        .collect();
    let own_set: Option<HashSet<TypeId>> =
        (own_vec.len() > 8).then(|| own_vec.iter().copied().collect());
    let is_own = |ty: TypeId| match &own_set {
        Some(set) => set.contains(&ty),
        None => own_vec.contains(&ty),
    };
    // The referenced types, of other packages and of the unit's own.
    let mut foreign: Vec<Referenced<'a>> = Vec::new();
    let mut same: Vec<Referenced<'a>> = Vec::new();
    for &(_, ty) in refs {
        if is_own(ty) {
            continue;
        }
        let Some(p) = printed_table.get(ty.index()).and_then(Option::as_ref) else {
            continue;
        };
        if p.package.as_ref() == package {
            same.push((ty, p));
        } else {
            foreign.push((ty, p));
        }
    }
    if foreign.is_empty() && same.is_empty() {
        return Colliding::default();
    }
    let mut by_simple: HashMap<&str, usize> = HashMap::with_capacity(foreign.len());
    for &(_, p) in &foreign {
        *by_simple.entry(p.simple.as_ref()).or_default() += 1;
    }
    let members = member_names(program, &own_vec, members_of, fw_supers);
    let package_has = package_types.get(package);
    let in_scope = |n: &str| package_has.is_some_and(|p| p.contains(n)) || members.contains(n);
    // A type of the unit's package prints qualified where a member type shadows it.
    let shadowed: Vec<Referenced<'a>> = same
        .iter()
        .copied()
        .filter(|&(_, p)| p.root.is_some() && members.contains(p.simple.as_ref()))
        .collect();
    // A root no name of the unit can obscure needs nothing more.
    let mut obscured: HashSet<&str> = HashSet::new();
    for &(_, p) in foreign.iter().chain(&shadowed) {
        if let Some(r) = p.root {
            if !obscured.contains(r)
                && (in_scope(r) || by_simple.contains_key(r) || variables.contains(r))
            {
                obscured.insert(r);
            }
        }
    }
    if obscured.is_empty() {
        return Colliding::default();
    }
    let under = |p: &Printed<'_>| p.root.is_some_and(|r| obscured.contains(r));
    let foreign_hits = foreign.iter().copied().filter(|&(_, p)| {
        under(p)
            && (in_scope(p.simple.as_ref())
                || by_simple.get(p.simple.as_ref()).is_some_and(|&n| n > 1))
    });
    let same_hits = shadowed.into_iter().filter(|&(_, p)| under(p));
    let mut out = Colliding::default();
    for (ty, p) in foreign_hits.chain(same_hits) {
        match program.class_id(ty) {
            Some(c) => out.classes.push(c),
            None => {
                if let Some(r) = p.root.filter(|r| variables.contains(*r)) {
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
    own: &[TypeId],
    members_of: &'m [Vec<&'m str>],
    fw_supers: &[FwSuperEntry],
) -> HashSet<&'m str> {
    let mut out: HashSet<&'m str> = HashSet::new();
    let mut seen: HashSet<TypeId> = HashSet::new();
    let mut stack: Vec<TypeId> = own.to_vec();
    let limit = MAX_SUPERTYPES.saturating_mul(own.len().max(1));
    while let Some(ty) = stack.pop() {
        if seen.len() > limit {
            break;
        }
        if !seen.insert(ty) {
            continue;
        }
        if let Some(m) = members_of.get(ty.index()) {
            if !m.is_empty() {
                out.extend(m.iter().copied());
            }
        }
        if let Some(def) = program.class(ty) {
            stack.extend(def.superclass);
            stack.extend(def.interfaces.iter().copied());
        } else if let Some((sup_opt, ifaces)) = fw_supers.get(ty.index()).and_then(Option::as_ref) {
            stack.extend(*sup_opt);
            stack.extend(ifaces.iter().copied());
        }
    }
    out
}
