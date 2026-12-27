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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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
    // Cache slash-separated raw package -> dotted package so `replace('/', ".")` runs once per package.
    let mut raw_pkg_cache: HashMap<&str, Box<str>> = HashMap::new();
    // Packages of the defined classes, by printed name.
    let mut packages: HashSet<Box<str>> = HashSet::new();
    for c in program.classes() {
        if let Some(a) = aliases.class(c.ty) {
            if a.nesting == ClassNesting::TopLevel {
                env.add_package_type(&a.package, &a.simple);
                if !packages.contains(a.package.as_ref()) {
                    packages.insert(a.package.clone());
                }
            }
            continue;
        }
        let desc = s.type_desc(c.ty);
        if let Some(inner) = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')) {
            if let Some((raw_pkg, simple)) = inner.rsplit_once('/') {
                let dotted = raw_pkg_cache
                    .entry(raw_pkg)
                    .or_insert_with(|| raw_pkg.replace('/', ".").into_boxed_str());
                env.add_package_type(dotted, simple);
                if !packages.contains(dotted.as_ref()) {
                    packages.insert(dotted.clone());
                }
            } else {
                env.add_package_type("", inner);
                if !packages.contains("") {
                    packages.insert(Box::from(""));
                }
            }
        } else {
            let name = aliases.class_name(s, c.ty);
            if name.nesting == ClassNesting::TopLevel {
                env.add_package_type(&name.package, &name.simple);
                if !packages.contains(name.package.as_ref()) {
                    packages.insert(name.package.into_owned().into_boxed_str());
                }
            }
        }
    }
    if let Some(set) = program.framework() {
        for c in set.classes() {
            let desc = c.descriptor();
            let Some(ty) = s.lookup_type(desc) else {
                continue;
            };
            if program.is_defined(ty) {
                continue;
            }
            if let Some(a) = aliases.class(ty) {
                if a.nesting == ClassNesting::TopLevel
                    && (packages.contains(a.package.as_ref()) || a.package.as_ref() == JAVA_LANG)
                {
                    env.add_package_type(&a.package, &a.simple);
                }
                continue;
            }
            if let Some(inner) = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')) {
                if let Some((raw_pkg, simple)) = inner.rsplit_once('/') {
                    let dotted = raw_pkg_cache
                        .entry(raw_pkg)
                        .or_insert_with(|| raw_pkg.replace('/', ".").into_boxed_str());
                    if packages.contains(dotted.as_ref()) || dotted.as_ref() == JAVA_LANG {
                        env.add_package_type(dotted, simple);
                    }
                } else if packages.contains("") {
                    env.add_package_type("", inner);
                }
            } else {
                let name = aliases.class_name(s, ty);
                if name.nesting == ClassNesting::TopLevel
                    && (packages.contains(name.package.as_ref()) || name.package == JAVA_LANG)
                {
                    env.add_package_type(&name.package, &name.simple);
                }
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
    for (class, m, via) in super::headers::default_supers(program) {
        env.add_super_via(class, m, via);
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
        object_ty: s.lookup_type("Ljava/lang/Object;"),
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// Declared directly on `java.lang.Object` (used by Kotlin override filtering for
    /// `finalize()` and `clone()`).
    from_object: bool,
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
    object_ty: Option<TypeId>,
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
                        let entry = out.entry(name.clone()).or_default();
                        if !entry.contains(m) {
                            entry.push(m.clone());
                        }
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
        let from_object = self.object_ty == Some(t);
        let mut out = MemberMap::new();
        let mut add = |name: &str, params: &str, access: AccessFlags| {
            if name.starts_with('<')
                || (access.is_synthetic() && !access.is_bridge())
                || !self.wanted.contains(name)
            {
                return;
            }
            let entry = out.entry(name.to_owned()).or_default();
            let member = MethodMember {
                params: params.to_owned(),
                private: access.is_private(),
                is_static: access.is_static(),
                package_access: !access.is_public()
                    && !access.is_protected()
                    && !access.is_private(),
                package: package.to_owned(),
                from_object,
            };
            if !entry.contains(&member) {
                entry.push(member);
            }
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

/// Completes `env` with the Kotlin-printer facts (`docs/KOTLIN.md` §5.2, §5.3, §5.6):
/// supertypes and field names of referenced types, generic type-parameter counts, `override`
/// marks for JVM-faithful declarations, Kotlin facades, and cross-unit Kotlin property names.
/// Called only for a Kotlin unit, so Java's `NameEnv` is untouched.
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors for_unit plus the Kotlin plan and unit signatures"
)]
pub(crate) fn add_kotlin_facts(
    program: &Program<'_>,
    aliases: &AliasTable,
    plan: &dexrs_idioms::Plan,
    planned: &dexrs_kotlin::KotlinPlanned,
    sigs: &dexrs_types::UnitSignatures,
    ast: &dexrs_ast::UnitAst,
    classes: &[TypeId],
    referenced: &BTreeSet<TypeId>,
    user_renames: Option<&crate::renames::UserRenames>,
    env: &mut NameEnv,
) {
    let s = program.symbols();
    let kp = &planned.program;
    let ku = &planned.units;
    // 1. Direct supertypes (and own field names for Java property syntax) for every class and
    //    referenced type and its supertype closure, in one shared BFS so shared ancestors are
    //    traversed once.
    let mut direct = Direct::new();
    let mut visited: BTreeSet<TypeId> = BTreeSet::new();
    let mut queue: std::collections::VecDeque<TypeId> = std::collections::VecDeque::new();
    for &root in classes.iter().chain(referenced) {
        if visited.insert(root) {
            queue.push_back(root);
        }
    }
    let bfs_limit = visited.len().saturating_add(MAX_SUPERTYPES);
    while let Some(ty) = queue.pop_front() {
        let sups = direct
            .entry(ty)
            .or_insert_with(|| direct_supertypes_with_lib(program, kp, ty));
        if !sups.is_empty() {
            env.add_supertypes(ty, sups);
        }
        for f in field_names(program, aliases, ty) {
            env.add_field_name(ty, &f);
        }
        if visited.len() < bfs_limit {
            for &sup in sups.iter() {
                if visited.insert(sup) {
                    queue.push_back(sup);
                    if visited.len() >= bfs_limit {
                        break;
                    }
                }
            }
        }
    }
    // 2. Type-parameter counts for raw types (`List<*>`), and Kotlin facades.
    for &ty in classes.iter().chain(referenced) {
        if let Some(n) = type_param_count(program, kp, sigs, ty) {
            if n > 0 {
                env.add_type_param_count(ty, n);
            }
        }
        if let Some(cid) = program.class_id(ty) {
            let is_facade = kp.metadata(cid).is_some_and(|m| {
                matches!(
                    m.metadata,
                    dexrs_kotlin::KotlinMetadata::FileFacade(_)
                        | dexrs_kotlin::KotlinMetadata::MultiFileClassFacade(_)
                        | dexrs_kotlin::KotlinMetadata::MultiFileClassPart { .. }
                )
            });
            if is_facade && plan.unit_of(cid).is_some_and(|u| ku.is_kotlin_unit(u)) {
                env.add_kotlin_facade(ty);
            }
        } else {
            if let Some(meta) = kp.library().metadata(ty) {
                match &meta.metadata {
                    dexrs_kotlin::KotlinMetadata::FileFacade(_)
                    | dexrs_kotlin::KotlinMetadata::MultiFileClassFacade(_)
                    | dexrs_kotlin::KotlinMetadata::MultiFileClassPart { .. } => {
                        env.add_kotlin_facade(ty);
                    }
                    dexrs_kotlin::KotlinMetadata::Class(kc)
                        if kc.flags.kind() == Some(dexrs_kotlin::km::KmClassKind::Interface) =>
                    {
                        env.add_interface(ty);
                    }
                    _ => {}
                }
            }
            // External nested classes like `Lkotlin/jvm/internal/Ref$ObjectRef;` have no
            // `InnerClasses` attribute in the DEX; record them as nested when the outer class
            // exists in the loaded Kotlin libraries or framework and every segment is a plain
            // identifier (not an anonymous `$0`).
            let desc = s.type_desc(ty);
            if let Some(inner) = desc.strip_prefix('L').and_then(|d| d.strip_suffix(';')) {
                let simple = inner.rsplit('/').next().unwrap_or(inner);
                if simple.contains('$')
                    && simple.split('$').all(|seg| {
                        seg.chars()
                            .next()
                            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
                    })
                {
                    if let Some((outer_stem, _)) = inner.rsplit_once('$') {
                        let outer_desc = format!("L{outer_stem};");
                        let known_outer = s.lookup_type(&outer_desc).is_some_and(|ot| {
                            kp.library().declares_class(ot) || program.class_decl(ot).is_some()
                        }) || outer_stem == "kotlin/jvm/internal/Ref";
                        if known_outer {
                            env.add_kotlin_external_nested(ty);
                        }
                    }
                }
            }
        }
    }
    // 3. `override` marks for methods of the unit's classes (`docs/KOTLIN.md` §5.2).
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for c in &ast.classes {
        for m in c.methods() {
            if m.access.is_static()
                || m.access.is_private()
                || matches!(
                    m.kind,
                    dexrs_ast::MethodKind::Constructor | dexrs_ast::MethodKind::StaticInit
                )
            {
                continue;
            }
            wanted.insert(aliases.method_name(s, m.id).to_owned());
        }
    }
    if !wanted.is_empty() {
        let object_ty = s.lookup_type("Ljava/lang/Object;");
        let cloneable_ty = s.lookup_type("Ljava/lang/Cloneable;");
        let mut members = Members {
            program,
            aliases,
            wanted: &wanted,
            object_ty,
            shapes: BTreeMap::new(),
            memo: BTreeMap::new(),
        };
        for c in &ast.classes {
            let supers: Vec<TypeId> = members
                .shape(c.ty)
                .map(|(sups, _)| sups.to_vec())
                .unwrap_or_default();
            if supers.is_empty() {
                continue;
            }
            let closure = supertype_closure_from(&direct, c.ty);
            let implements_cloneable = cloneable_ty.is_some_and(|cl| closure.contains(&cl));
            let lib_supers: Vec<TypeId> = closure
                .iter()
                .copied()
                .filter(|&ty| ty != c.ty && kp.library().declares_class(ty))
                .collect();
            let pkg = aliases.class_name(s, c.ty).package.into_owned();
            for m in c.methods() {
                if m.access.is_static()
                    || m.access.is_private()
                    || matches!(
                        m.kind,
                        dexrs_ast::MethodKind::Constructor | dexrs_ast::MethodKind::StaticInit
                    )
                {
                    continue;
                }
                let name = aliases.method_name(s, m.id);
                let params = param_desc(s, m.id);
                let overrides_program_or_fw = supers.iter().any(|&sup| {
                    members.of(sup).get(name).is_some_and(|list| {
                        list.iter().any(|sm| {
                            if sm.private
                                || sm.is_static
                                || (sm.package_access && sm.package != pkg)
                                || sm.params != params
                            {
                                return false;
                            }
                            if sm.from_object {
                                match (name, params.as_str()) {
                                    // `kotlin.Any` only exposes `equals`, `hashCode`, `toString`.
                                    // `finalize()` is never an override of `Any`; `clone()` is an
                                    // override of `Object.clone()` only when `Cloneable` is
                                    // implemented.
                                    ("finalize", "") => return false,
                                    ("clone", "") => return implements_cloneable,
                                    _ => {}
                                }
                            }
                            true
                        })
                    })
                });
                let overrides_lib = !overrides_program_or_fw
                    && !lib_supers.is_empty()
                    && overrides_kotlin_lib(s, kp.library(), &lib_supers, m.id, &params);
                let overrides_via_bridge = !overrides_program_or_fw
                    && !overrides_lib
                    && c.methods().any(|b| {
                        if !b.access.is_bridge()
                            || b.hidden.as_ref().and_then(|h| h.absorbed_by)
                                != Some(dexrs_ast::MemberKey::Method(m.id))
                        {
                            return false;
                        }
                        let bname = aliases.method_name(s, b.id);
                        let bparams = param_desc(s, b.id);
                        supers.iter().any(|&sup| {
                            members.of(sup).get(bname).is_some_and(|list| {
                                list.iter().any(|sm| {
                                    !sm.private
                                        && !sm.is_static
                                        && (!sm.package_access || sm.package == pkg)
                                        && sm.params == bparams
                                })
                            })
                        }) || (!lib_supers.is_empty()
                            && overrides_kotlin_lib(s, kp.library(), &lib_supers, b.id, &bparams))
                    });
                if overrides_program_or_fw || overrides_lib || overrides_via_bridge {
                    env.add_override(m.id);
                }
            }
        }
    }
    // 3b. Kotlin metadata parameter flags (`crossinline`, `noinline`) and `@UnsafeVariance`.
    for c in &ast.classes {
        // `@UnsafeVariance` has `AnnotationRetention.SOURCE` so kotlinc erases it from
        // `@Metadata`. A non-private member function of a class with a covariant (`out`) type
        // parameter `T` whose parameter type directly uses `T` (not shadowed by a function-level
        // type parameter) requires `@UnsafeVariance` to compile in Kotlin.
        let out_class_tps: BTreeSet<&str> = c
            .kotlin
            .as_deref()
            .map(|kd| {
                kd.type_params
                    .iter()
                    .filter(|tp| tp.variance == dexrs_ast::KVariance::Out)
                    .map(|tp| tp.name.as_ref())
                    .collect()
            })
            .unwrap_or_default();
        let km_fns: &[dexrs_kotlin::KmFunction] = match kp.metadata(c.id).map(|m| &m.metadata) {
            Some(dexrs_kotlin::KotlinMetadata::Class(kc)) => &kc.functions,
            Some(
                dexrs_kotlin::KotlinMetadata::FileFacade(kp_pkg)
                | dexrs_kotlin::KotlinMetadata::MultiFileClassPart {
                    package: kp_pkg, ..
                },
            ) => &kp_pkg.functions,
            _ => &[],
        };
        for m in c.methods() {
            let Some(kf_ast) = m.kotlin.as_deref() else {
                continue;
            };
            if !out_class_tps.is_empty()
                && kf_ast.modifiers.visibility != dexrs_ast::KVisibility::Private
            {
                let shadowed: BTreeSet<&str> = kf_ast
                    .type_params
                    .iter()
                    .map(|tp| tp.name.as_ref())
                    .collect();
                for (idx, p) in kf_ast.params.iter().enumerate() {
                    if let dexrs_ast::JType::TypeVar { name: tv, .. } = &p.ty.ty {
                        if out_class_tps.contains(tv.as_ref()) && !shadowed.contains(tv.as_ref()) {
                            env.add_kotlin_param_unsafe_variance(m.id, idx);
                        }
                    }
                }
            }
            if km_fns.is_empty() {
                continue;
            }
            let msym = s.method(m.id);
            let mname = s.get_string(msym.name).unwrap_or("");
            let mdesc = s.proto_descriptor(msym.proto);
            let Some(km_fn) = km_fns.iter().find(|f| {
                f.signature
                    .as_ref()
                    .is_some_and(|sig| sig.name == mname && sig.descriptor == mdesc)
                    || (f.name == kf_ast.name.as_ref()
                        && f.value_parameters.len() == kf_ast.params.len())
            }) else {
                continue;
            };
            for (idx, vp) in km_fn.value_parameters.iter().enumerate() {
                let mut pf = dexrs_ast::KFlags::NONE;
                if vp.flags.is_crossinline() {
                    pf = pf.with(dexrs_ast::KFlags::CROSSINLINE);
                }
                if vp.flags.is_noinline() {
                    pf = pf.with(dexrs_ast::KFlags::NOINLINE);
                }
                // Both need `inline`, which a native method does not print.
                if pf != dexrs_ast::KFlags::NONE && !m.access.is_native() {
                    env.add_kotlin_param_flags(m.id, idx, pf);
                }
                if vp
                    .type_
                    .annotations
                    .iter()
                    .any(|a| a.class_name == "kotlin/UnsafeVariance")
                {
                    env.add_kotlin_param_unsafe_variance(m.id, idx);
                }
            }
        }
    }
    // 3c. Rename Kotlin-only private JVM `$lambda$` helpers to `$lmb$` so recompiled
    //     Kotlin lambdas inside the enclosing function do not clash with kotlinc's
    //     synthesised `foo$lambda$N` JVM method names (`CONFLICTING_JVM_DECLARATIONS`).
    for c in &ast.classes {
        for m in c.methods() {
            if m.hidden.is_none()
                && m.kotlin.is_none()
                && m.access.is_private()
                && !matches!(
                    m.kind,
                    dexrs_ast::MethodKind::Constructor | dexrs_ast::MethodKind::StaticInit
                )
            {
                let name = aliases.method_name(s, m.id);
                if name.contains("$lambda$") {
                    env.add_kotlin_method_rename(m.id, &name.replace("$lambda$", "$lmb$"));
                }
            }
        }
    }
    // 4. Cross-unit Kotlin property names referenced by `PropRef::Kotlin(p)`, or by an access to
    //    the property's backing field.
    let mut props: BTreeSet<dexrs_ast::PropertyId> = BTreeSet::new();
    let mut fields: BTreeSet<dexrs_model::FieldId> = BTreeSet::new();
    let mut collect_prop = |e: &dexrs_ast::Expr| match &e.kind {
        dexrs_ast::ExprKind::PropertyRead {
            prop: dexrs_ast::PropRef::Kotlin(p),
            ..
        }
        | dexrs_ast::ExprKind::CallableRef {
            target: dexrs_ast::RefTarget::Property(dexrs_ast::PropRef::Kotlin(p)),
            ..
        } => {
            props.insert(*p);
        }
        dexrs_ast::ExprKind::Field { field, .. } => {
            fields.insert(*field);
        }
        _ => {}
    };
    for c in &ast.classes {
        for m in &c.members {
            match m {
                dexrs_ast::MemberAst::Method(x) => {
                    dexrs_idioms::walk::for_each_expr(&x.body.stmts, &mut collect_prop);
                    if let Some(kf) = &x.kotlin {
                        for p in &kf.params {
                            if let Some(def) = &p.default {
                                dexrs_idioms::walk::for_each_expr_in(def, &mut collect_prop);
                            }
                        }
                    }
                }
                dexrs_ast::MemberAst::Synth(s) => {
                    dexrs_idioms::walk::for_each_expr(&s.body.stmts, &mut collect_prop);
                }
                dexrs_ast::MemberAst::Field(f) => {
                    if let Some(init) = &f.init {
                        dexrs_idioms::walk::for_each_expr_in(init, &mut collect_prop);
                    }
                }
                dexrs_ast::MemberAst::Class(_) => {}
            }
        }
        for k in &c.enum_constants {
            for a in &k.args {
                dexrs_idioms::walk::for_each_expr_in(a, &mut collect_prop);
            }
        }
        if let Some(kd) = &c.kotlin {
            if let Some(primary) = &kd.primary {
                for p in &primary.params {
                    if let Some(def) = &p.default {
                        dexrs_idioms::walk::for_each_expr_in(def, &mut collect_prop);
                    }
                }
                if let Some(deleg) = &primary.delegation {
                    for e in deleg {
                        dexrs_idioms::walk::for_each_expr_in(e, &mut collect_prop);
                    }
                }
            }
            for prop in &kd.properties {
                if let Some(e) = &prop.init {
                    dexrs_idioms::walk::for_each_expr_in(e, &mut collect_prop);
                }
                if let Some(e) = &prop.delegate {
                    dexrs_idioms::walk::for_each_expr_in(e, &mut collect_prop);
                }
                if let Some(b) = &prop.get_body {
                    dexrs_idioms::walk::for_each_expr(&b.stmts, &mut collect_prop);
                }
                if let Some(b) = &prop.set_body {
                    dexrs_idioms::walk::for_each_expr(&b.stmts, &mut collect_prop);
                }
            }
            for init in &kd.init_order {
                if let dexrs_ast::KInit::Block(stmts) = init {
                    dexrs_idioms::walk::for_each_expr(stmts, &mut collect_prop);
                }
            }
        }
    }
    let own_props: BTreeMap<dexrs_model::FieldId, &dexrs_ast::PropertyAst> = ast
        .classes
        .iter()
        .filter_map(|c| c.kotlin.as_deref())
        .flat_map(|k| &k.properties)
        .filter_map(|p| Some((p.field?, p)))
        .collect();
    let mut field_props: Vec<(dexrs_model::FieldId, dexrs_ast::PropertyId)> = Vec::new();
    for f in fields {
        let decl_f = crate::finish::resolve_declaring_field_id(program, f);
        if let Some(p) = own_props.get(&decl_f) {
            // The printer names `decl_f` itself; `f` differs when it goes through a subclass.
            if f != decl_f && p.delegate.is_none() && p.get_body.is_none() && p.set_body.is_none() {
                env.add_kotlin_field_property(f, &p.name);
            }
        } else if let Some(pid) = dexrs_kotlin::field_property(program, kp, decl_f) {
            let elsewhere_in_kotlin = ast.classes.iter().all(|c| c.id != pid.class)
                && plan
                    .unit_of(pid.class)
                    .is_some_and(|u| ku.is_kotlin_unit(u));
            if elsewhere_in_kotlin {
                props.insert(pid);
                field_props.push((f, pid));
            }
        }
    }
    let user_field_targets: BTreeSet<dexrs_model::FieldId> = user_renames
        .filter(|u| !u.fields.is_empty())
        .map(|ur| {
            ur.fields
                .keys()
                .map(|&f| crate::finish::resolve_declaring_field_id(program, f))
                .collect()
        })
        .unwrap_or_default();
    for p in props {
        let km_prop = kp.metadata(p.class).and_then(|m| match &m.metadata {
            dexrs_kotlin::KotlinMetadata::Class(c) => c.properties.get(p.index as usize),
            dexrs_kotlin::KotlinMetadata::FileFacade(pkg)
            | dexrs_kotlin::KotlinMetadata::MultiFileClassPart { package: pkg, .. } => {
                pkg.properties.get(p.index as usize)
            }
            _ => None,
        });
        let user_override = if user_field_targets.is_empty() {
            None
        } else {
            let (field, getter, setter) =
                crate::finish::resolve_kotlin_property_members(program, aliases, kp, p);
            field.and_then(|f| {
                let decl_f = crate::finish::resolve_declaring_field_id(program, f);
                if !aliases.is_user_renamed_field(decl_f) || !user_field_targets.contains(&decl_f) {
                    return None;
                }
                let alias = aliases.field(decl_f)?;
                let pr = km_prop?;
                if !kotlin_km_property_rename_allowed(
                    program,
                    aliases,
                    p.class,
                    pr,
                    getter,
                    setter,
                    &alias.name,
                ) {
                    return None;
                }
                Some(alias.name.as_ref())
            })
        };
        let name = user_override.or_else(|| km_prop.map(|pr| pr.name.as_str()));
        if let Some(name) = name {
            env.add_kotlin_property(p, name);
            if let Some(def) = program.get_class_by_id(p.class) {
                env.add_kotlin_property_owner(p, def.ty);
            }
        }
    }
    for (f, p) in field_props {
        if let Some(name) = env.kotlin_property(p).map(str::to_owned) {
            env.add_kotlin_field_property(f, &name);
        }
    }
}

/// Whether rewriting a cross-unit Kotlin property `pr` (declared on `owner`) to `new_name`
/// matches `finish::kotlin_property_rename_allowed` (refusing `open`/`abstract`/`override`
/// properties whose getter/setter JVM names cannot print in lockstep).
fn kotlin_km_property_rename_allowed(
    program: &Program<'_>,
    aliases: &AliasTable,
    owner: dexrs_model::ClassId,
    pr: &dexrs_kotlin::KmProperty,
    getter: Option<dexrs_model::MethodId>,
    setter: Option<dexrs_model::MethodId>,
    new_name: &str,
) -> bool {
    let mut modality = match pr.flags.modality() {
        dexrs_kotlin::KmModality::Final => dexrs_ast::Modality::Final,
        dexrs_kotlin::KmModality::Open => dexrs_ast::Modality::Open,
        dexrs_kotlin::KmModality::Abstract => dexrs_ast::Modality::Abstract,
        dexrs_kotlin::KmModality::Sealed => dexrs_ast::Modality::Sealed,
    };
    let visibility = match pr.flags.visibility() {
        Some(dexrs_kotlin::KmVisibility::Private | dexrs_kotlin::KmVisibility::PrivateToThis) => {
            dexrs_ast::KVisibility::Private
        }
        Some(dexrs_kotlin::KmVisibility::Protected) => dexrs_ast::KVisibility::Protected,
        Some(dexrs_kotlin::KmVisibility::Internal) => dexrs_ast::KVisibility::Internal,
        _ => dexrs_ast::KVisibility::Public,
    };
    if program
        .get_class_by_id(owner)
        .is_some_and(|d| d.access.is_interface())
        && modality == dexrs_ast::Modality::Final
        && visibility != dexrs_ast::KVisibility::Private
    {
        modality = dexrs_ast::Modality::Open;
    }
    let is_override = getter.is_some_and(|g| !program.overridden_by(g).is_empty())
        || setter.is_some_and(|st| !program.overridden_by(st).is_empty());
    let mut flags = dexrs_ast::KFlags::NONE;
    if is_override {
        flags = flags.with(dexrs_ast::KFlags::OVERRIDE);
    }
    let modifiers = dexrs_ast::KModifiers {
        visibility,
        modality,
        flags,
        jvm: Vec::new(),
    };
    let is_internal = visibility == dexrs_ast::KVisibility::Internal;
    let setter_internal = match pr.setter.as_ref().and_then(|st| st.flags.visibility()) {
        Some(dexrs_kotlin::KmVisibility::Internal) => true,
        Some(_) => false,
        None => is_internal,
    };
    let s = program.symbols();
    let getter_ok = getter.is_none_or(|g| {
        dexrs_ast::kotlin_accessor_name_prints(
            &modifiers,
            new_name,
            aliases.method_name(s, g),
            true,
            is_internal,
        )
    });
    let setter_ok = setter.is_none_or(|st| {
        dexrs_ast::kotlin_accessor_name_prints(
            &modifiers,
            new_name,
            aliases.method_name(s, st),
            false,
            setter_internal,
        )
    });
    getter_ok && setter_ok
}

/// Direct supertypes of `ty` from the program/framework, falling back to `--kotlin-lib`
/// metadata supertypes when `ty` is only known via library metadata.
fn direct_supertypes_with_lib(
    program: &Program<'_>,
    kp: &dexrs_kotlin::KotlinProgram,
    ty: TypeId,
) -> Box<[TypeId]> {
    if let Some(d) = program.class_decl(ty) {
        return d
            .superclass
            .into_iter()
            .chain(d.interfaces.iter().copied())
            .collect();
    }
    if let Some(dexrs_kotlin::KotlinMetadata::Class(kc)) =
        kp.library().metadata(ty).map(|m| &m.metadata)
    {
        let s = program.symbols();
        let mut out = Vec::new();
        for sup in &kc.supertypes {
            if let dexrs_kotlin::KmClassifier::Class(name) = &sup.classifier {
                let desc = km_class_to_desc(name);
                if let Some(sup_ty) = s.lookup_type(&desc) {
                    if !out.contains(&sup_ty) {
                        out.push(sup_ty);
                    }
                }
            }
        }
        return out.into_boxed_slice();
    }
    Box::new([])
}

/// Converts a Kotlin metadata class name (`foo/Bar.Baz` or `kotlin/collections/List`) to a
/// JVM descriptor (`Lfoo/Bar$Baz;` or `Ljava/util/List;`).
fn km_class_to_desc(name: &str) -> String {
    match name {
        "kotlin/Any" => return "Ljava/lang/Object;".to_owned(),
        "kotlin/String" => return "Ljava/lang/String;".to_owned(),
        "kotlin/CharSequence" => return "Ljava/lang/CharSequence;".to_owned(),
        "kotlin/Throwable" => return "Ljava/lang/Throwable;".to_owned(),
        "kotlin/Comparable" => return "Ljava/lang/Comparable;".to_owned(),
        "kotlin/Cloneable" => return "Ljava/lang/Cloneable;".to_owned(),
        "kotlin/Number" => return "Ljava/lang/Number;".to_owned(),
        "kotlin/collections/Iterable" | "kotlin/collections/MutableIterable" => {
            return "Ljava/lang/Iterable;".to_owned();
        }
        "kotlin/collections/Iterator" | "kotlin/collections/MutableIterator" => {
            return "Ljava/util/Iterator;".to_owned();
        }
        "kotlin/collections/ListIterator" | "kotlin/collections/MutableListIterator" => {
            return "Ljava/util/ListIterator;".to_owned();
        }
        "kotlin/collections/Collection" | "kotlin/collections/MutableCollection" => {
            return "Ljava/util/Collection;".to_owned();
        }
        "kotlin/collections/List" | "kotlin/collections/MutableList" => {
            return "Ljava/util/List;".to_owned();
        }
        "kotlin/collections/Set" | "kotlin/collections/MutableSet" => {
            return "Ljava/util/Set;".to_owned();
        }
        "kotlin/collections/Map" | "kotlin/collections/MutableMap" => {
            return "Ljava/util/Map;".to_owned();
        }
        "kotlin/collections/Map.Entry" | "kotlin/collections/MutableMap.MutableEntry" => {
            return "Ljava/util/Map$Entry;".to_owned();
        }
        _ => {}
    }
    let mut out = String::with_capacity(name.len() + 2);
    out.push('L');
    for ch in name.chars() {
        out.push(if ch == '.' { '$' } else { ch });
    }
    out.push(';');
    out
}

/// Supertype closure of `root` using the already-populated `direct` map (bounded by
/// [`MAX_SUPERTYPES`]).
fn supertype_closure_from(direct: &Direct, root: TypeId) -> BTreeSet<TypeId> {
    let mut seen = BTreeSet::from([root]);
    let mut queue = std::collections::VecDeque::from([root]);
    while let Some(ty) = queue.pop_front() {
        if seen.len() >= MAX_SUPERTYPES {
            break;
        }
        if let Some(sups) = direct.get(&ty) {
            for &sup in sups {
                if seen.insert(sup) {
                    queue.push_back(sup);
                    if seen.len() >= MAX_SUPERTYPES {
                        break;
                    }
                }
            }
        }
    }
    seen
}

/// Whether method `m` (with parameter descriptor `params`) overrides a method declared by one
/// of the `--kotlin-lib` supertypes `lib_supers`.
fn overrides_kotlin_lib(
    s: &dexrs_model::Symbols,
    lib: &dexrs_kotlin::LibraryMetadata,
    lib_supers: &[TypeId],
    m: dexrs_model::MethodId,
    params: &str,
) -> bool {
    let Some(sym) = s.get_method(m) else {
        return false;
    };
    let Some(orig_name) = s.get_string(sym.name) else {
        return false;
    };
    let desc = s.proto_descriptor(sym.proto);
    let param_prefix = format!("({params})");
    for &sup in lib_supers {
        if lib.declares_method(sup, orig_name, &desc) {
            return true;
        }
        if let Some(dexrs_kotlin::KotlinMetadata::Class(kc)) =
            lib.metadata(sup).map(|meta| &meta.metadata)
        {
            let fn_match = kc.functions.iter().any(|f| {
                f.signature.as_ref().is_some_and(|sig| {
                    sig.name == orig_name && sig.descriptor.starts_with(&param_prefix)
                })
            });
            if fn_match {
                return true;
            }
            let prop_match = kc.properties.iter().any(|p| {
                p.getter_signature.as_ref().is_some_and(|sig| {
                    sig.name == orig_name && sig.descriptor.starts_with(&param_prefix)
                }) || p.setter_signature.as_ref().is_some_and(|sig| {
                    sig.name == orig_name && sig.descriptor.starts_with(&param_prefix)
                })
            });
            if prop_match {
                return true;
            }
        }
    }
    false
}

/// The parameter-list descriptor of method `m` without parentheses (matching `Members`),
/// empty when absent.
fn param_desc(s: &dexrs_model::Symbols, m: dexrs_model::MethodId) -> String {
    s.get_method(m)
        .and_then(|x| s.get_proto(x.proto))
        .map(|p| p.params.iter().map(|&t| s.type_desc(t)).collect())
        .unwrap_or_default()
}

/// How many generic type parameters class `ty` declares, from the unit's signatures, program
/// Kotlin metadata, `--kotlin-lib` library metadata, or the framework class set.
fn type_param_count(
    program: &Program<'_>,
    kp: &dexrs_kotlin::KotlinProgram,
    sigs: &dexrs_types::UnitSignatures,
    ty: TypeId,
) -> Option<u16> {
    if let Some(sig) = sigs.class(ty) {
        return u16::try_from(sig.type_params.len()).ok();
    }
    if let Some(cid) = program.class_id(ty) {
        if let Some(dexrs_kotlin::KotlinMetadata::Class(c)) = kp.metadata(cid).map(|m| &m.metadata)
        {
            return u16::try_from(c.type_parameters.len()).ok();
        }
    }
    if let Some(dexrs_kotlin::KotlinMetadata::Class(c)) =
        kp.library().metadata(ty).map(|m| &m.metadata)
    {
        return u16::try_from(c.type_parameters.len()).ok();
    }
    if program.symbols().type_desc(ty) == "Lkotlin/jvm/internal/Ref$ObjectRef;" {
        return Some(1);
    }
    if let Some(set) = program.framework() {
        if let Some(c) = set.find(program.symbols().type_desc(ty)) {
            if let Some(raw) = c.signature() {
                return count_sig_type_params(raw);
            }
        }
    }
    None
}

/// Counts formal type parameters in a JVMS §4.7.9.1 class signature using `dexrs_types::signature::parse_class`.
fn count_sig_type_params(sig: &str) -> Option<u16> {
    let parsed = dexrs_types::signature::parse_class(sig).ok()?;
    u16::try_from(parsed.type_params.len()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_sig_type_params_handles_multi_bound_and_interface_bound_signatures() {
        assert_eq!(
            count_sig_type_params("<T:Ljava/lang/Object;>Ljava/lang/Object;"),
            Some(1)
        );
        assert_eq!(
            count_sig_type_params("<K:Ljava/lang/Object;V:Ljava/lang/Object;>Ljava/lang/Object;"),
            Some(2)
        );
        // Class bound + interface bound on a single type parameter: must be 1, not 2.
        assert_eq!(
            count_sig_type_params(
                "<T:Ljava/lang/Object;:Ljava/lang/Comparable<TT;>;>Ljava/lang/Object;"
            ),
            Some(1)
        );
        // Empty class bound + two interface bounds on a single type parameter: must be 1, not 2.
        assert_eq!(
            count_sig_type_params(
                "<T::Ljava/lang/Runnable;:Ljava/io/Serializable;>Ljava/lang/Object;"
            ),
            Some(1)
        );
        // jdk.internal.foreign.layout.AbstractGroupLayout signature with class + interface bound.
        assert_eq!(
            count_sig_type_params(
                "<L:Ljdk/internal/foreign/layout/AbstractGroupLayout<TL;>;:Ljava/lang/foreign/MemoryLayout;>Ljdk/internal/foreign/layout/AbstractLayout<TL;>;"
            ),
            Some(1)
        );
        // Non-generic signature has 0 formal type parameters.
        assert_eq!(count_sig_type_params("Ljava/lang/Object;"), Some(0));
    }
}
