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
use dexrs_format::AccessFlags;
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
    method_members(program, aliases, classes, &mut env);
    env
}

/// Records, for each class of a unit of several classes, the method names that are its
/// members (JLS §8.2, §8.4.8) among the names the unit's classes declare: the names for
/// which an enclosing class could otherwise decide what `m()` means
/// (`NameEnv::add_method_member`, the `this` qualifiers of `docs/DECOMPILE.md` §8.1). A
/// unit of one class has no enclosing class, so nothing is recorded for it.
fn method_members(
    program: &Program<'_>,
    aliases: &AliasTable,
    classes: &[TypeId],
    env: &mut NameEnv,
) {
    if classes.len() < 2 {
        return;
    }
    let s = program.symbols();
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for &c in classes {
        let Some(def) = program.class(c) else {
            continue;
        };
        for m in &def.methods {
            if !is_initialiser(program, m.id) {
                wanted.insert(aliases.method_name(s, m.id).to_owned());
            }
        }
    }
    if wanted.is_empty() {
        return;
    }
    let mut members = Members {
        program,
        aliases,
        wanted: &wanted,
        shapes: BTreeMap::new(),
        memo: BTreeMap::new(),
    };
    for &c in classes {
        let names: Vec<String> = members.of(c).keys().cloned().collect();
        for n in &names {
            env.add_method_member(c, n);
        }
    }
}

/// Whether method `m` is a constructor or a static initialiser, which are no members.
fn is_initialiser(program: &Program<'_>, m: dexrs_model::MethodId) -> bool {
    let s = program.symbols();
    s.get_method(m)
        .and_then(|m| s.get_string(m.name))
        .is_some_and(|n| n.starts_with('<'))
}

/// One method that is a member of a type, with what inheritance asks of it.
#[derive(Clone, Debug)]
struct MethodMember {
    /// The parameter part of its descriptor, between the parentheses: two methods of one
    /// name and these parameters override or hide each other.
    params: String,
    private: bool,
    is_static: bool,
    /// Neither public, protected nor private: inherited only within its package.
    package_access: bool,
    /// The printed package of the class that declares it.
    package: String,
}

/// A type's method members by printed name, restricted to the wanted names.
type MemberMap = BTreeMap<String, Vec<MethodMember>>;

/// What the member computation reads of one type: its direct supertypes and whether it is
/// an interface; `None` for a type neither the program nor the class set defines.
type Shape = Option<(Box<[TypeId]>, bool)>;

/// The method members of the types a unit's classes reach, for a fixed set of names,
/// computed once per type.
struct Members<'p, 'a, 'w> {
    program: &'p Program<'a>,
    aliases: &'p AliasTable,
    wanted: &'w BTreeSet<String>,
    shapes: BTreeMap<TypeId, Shape>,
    memo: BTreeMap<TypeId, MemberMap>,
}

impl Members<'_, '_, '_> {
    fn shape(&mut self, ty: TypeId) -> Shape {
        let program = self.program;
        self.shapes
            .entry(ty)
            .or_insert_with(|| {
                program.class_decl(ty).map(|d| {
                    let supers: Box<[TypeId]> = d
                        .superclass
                        .into_iter()
                        .chain(d.interfaces.iter().copied())
                        .collect();
                    (supers, d.access.is_interface())
                })
            })
            .clone()
    }

    /// The members of `ty` of the wanted names. Supertypes come first, in a depth-first
    /// post-order over an explicit stack (no recursion); a supertype met again on the stack
    /// (a cyclic hierarchy) and every type past [`MAX_SUPERTYPES`] count as having no
    /// members, which only leaves names out: what is recorded is a member for certain.
    fn of(&mut self, ty: TypeId) -> &MemberMap {
        if !self.memo.contains_key(&ty) {
            let mut stack: Vec<(TypeId, usize)> = vec![(ty, 0)];
            let mut on_stack: BTreeSet<TypeId> = BTreeSet::from([ty]);
            let mut pushed = 1usize;
            while let Some(&(t, i)) = stack.last() {
                let supers = self.shape(t).map(|(s, _)| s).unwrap_or_default();
                if let Some(&sup) = supers.get(i) {
                    if let Some(top) = stack.last_mut() {
                        top.1 = i.saturating_add(1);
                    }
                    if !self.memo.contains_key(&sup)
                        && !on_stack.contains(&sup)
                        && pushed < MAX_SUPERTYPES
                    {
                        on_stack.insert(sup);
                        stack.push((sup, 0));
                        pushed = pushed.saturating_add(1);
                    }
                    continue;
                }
                let members = self.compute(t, &supers);
                self.memo.insert(t, members);
                stack.pop();
                on_stack.remove(&t);
            }
        }
        self.memo.get(&ty).unwrap_or(&EMPTY_MEMBERS)
    }

    /// The members of `t` from its declarations and from those of its direct supertypes
    /// `supers` already computed (JLS §8.4.8, §9.4.1): a supertype's member is inherited
    /// unless it is private, a static method of an interface, of package access in another
    /// package, or overridden or hidden by a method `t` declares with its name and
    /// parameters.
    fn compute(&mut self, t: TypeId, supers: &[TypeId]) -> MemberMap {
        let package = self
            .aliases
            .class_name(self.program.symbols(), t)
            .package
            .into_owned();
        let declared = self.declared(t, &package);
        let mut out = declared.clone();
        for &sup in supers {
            let sup_interface = self.shape(sup).is_some_and(|(_, i)| i);
            let Some(theirs) = self.memo.get(&sup) else {
                continue;
            };
            for (name, list) in theirs {
                for m in list {
                    let inherited = !m.private
                        && (!sup_interface || !m.is_static)
                        && (!m.package_access || m.package == package);
                    if !inherited {
                        continue;
                    }
                    let overridden = declared
                        .get(name)
                        .is_some_and(|l| l.iter().any(|d| d.params == m.params));
                    if !overridden {
                        out.entry(name.clone()).or_default().push(m.clone());
                    }
                }
            }
        }
        out
    }

    /// The methods `t` declares of the wanted names, `package` being its printed package:
    /// a defined class's by the alias table, a framework class's from the class set.
    /// Constructors, static initialisers and synthetic methods other than bridges are left
    /// out: the recompiled class has no method of a synthetic one's name unless its source
    /// declares one, which then counts on its own. A bridge counts: it has the name of the
    /// method it bridges, which the class declares beside it, and when it prints itself (a
    /// bridge whose target the input lacks) it is that method.
    fn declared(&self, t: TypeId, package: &str) -> MemberMap {
        let program = self.program;
        let s = program.symbols();
        let mut out = MemberMap::new();
        let mut add = |name: &str, params: &str, access: AccessFlags| {
            if name.starts_with('<')
                || (access.is_synthetic() && !access.is_bridge())
                || !self.wanted.contains(name)
            {
                return;
            }
            out.entry(name.to_owned()).or_default().push(MethodMember {
                params: params.to_owned(),
                private: access.is_private(),
                is_static: access.is_static(),
                package_access: !access.is_public()
                    && !access.is_protected()
                    && !access.is_private(),
                package: package.to_owned(),
            });
        };
        if let Some(def) = program.class(t) {
            for m in &def.methods {
                let Some(sym) = s.get_method(m.id) else {
                    continue;
                };
                if s.get_string(sym.name).is_some_and(|n| n.starts_with('<')) {
                    continue;
                }
                let params: String = s
                    .get_proto(sym.proto)
                    .map(|p| p.params.iter().map(|&t| s.type_desc(t)).collect())
                    .unwrap_or_default();
                add(self.aliases.method_name(s, m.id), &params, m.access);
            }
            return out;
        }
        let Some(class) = program.framework().and_then(|set| set.find(s.type_desc(t))) else {
            return out;
        };
        for m in class.methods() {
            let desc = m.descriptor();
            let params = desc
                .strip_prefix('(')
                .and_then(|d| d.split_once(')'))
                .map_or("", |(p, _)| p);
            add(m.name(), params, AccessFlags(m.access()));
        }
        out
    }
}

/// The members of a type nothing is known of.
static EMPTY_MEMBERS: MemberMap = BTreeMap::new();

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
