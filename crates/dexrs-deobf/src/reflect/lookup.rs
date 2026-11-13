//! The member lookups of §8.1 (`docs/DEOBF.md`): `getMethod`, `getField`, `getConstructor`
//! and their `getDeclared*` forms over the classes DEX entries define and the framework
//! class set, with the rules the module documentation lists.

use std::collections::{BTreeSet, HashMap};

use dexrs_ir::Fuel;
use dexrs_model::classset::SetClass;
use dexrs_model::{AccessFlags, ClassDef, FieldId, MethodId, Program, TypeId};

use super::{
    LookupScope, ReflectClassKind, ReflectField, ReflectMethod, ReflectOrigin, ReflectRefusal,
    WALK_LIMIT, class_of_desc, class_public_memo, framework_class, shadowed, tick,
};

/// The verdicts of [`class_public_memo`] within one lookup.
type PublicMemo = HashMap<TypeId, (bool, u32)>;

/// A class of a walk: its node, type and descriptor.
type Link<'p> = (Node<'p>, TypeId, &'p str);

/// A class of the walk: one a DEX entry defines, or one of the class set.
#[derive(Clone, Copy)]
enum Node<'p> {
    Dex(&'p ClassDef),
    Fw(SetClass<'p>),
}

/// The class `desc` as a walk sees it; [`ReflectRefusal::Hierarchy`] when neither defines
/// it, or when both do (on a device the boot class path's class wins over the APK's, but
/// not on a device older than the class set: the walk refuses to choose, as
/// [`class_of_desc`] does).
fn node<'p>(program: &'p Program<'_>, desc: &str) -> Result<(Node<'p>, TypeId), ReflectRefusal> {
    let ty = program
        .symbols()
        .lookup_type(desc)
        .ok_or(ReflectRefusal::Hierarchy)?;
    if let Some(cd) = program.class(ty) {
        if shadowed(program, ty) {
            return Err(ReflectRefusal::Hierarchy);
        }
        return Ok((Node::Dex(cd), ty));
    }
    framework_class(program, desc)
        .map(|c| (Node::Fw(c), ty))
        .ok_or(ReflectRefusal::Hierarchy)
}

impl<'p> Node<'p> {
    fn is_interface(&self) -> bool {
        match self {
            Self::Dex(cd) => cd.is_interface(),
            Self::Fw(c) => AccessFlags(c.access()).is_interface(),
        }
    }

    /// The superclass's descriptor (none for an interface: `getSuperclass` is `null`).
    fn superclass(&self, program: &'p Program<'_>) -> Option<&'p str> {
        if self.is_interface() {
            return None;
        }
        match self {
            Self::Dex(cd) => cd.superclass.map(|t| program.symbols().type_desc(t)),
            Self::Fw(c) => c.superclass(),
        }
    }

    /// Queues the listed interfaces' descriptors, counting each in `entries` and charging a
    /// unit of fuel for it; refused as [`ReflectRefusal::Hierarchy`] as soon as more than
    /// `8 * WALK_LIMIT` entries were read.
    fn queue_interfaces(
        &self,
        program: &'p Program<'_>,
        queue: &mut std::collections::VecDeque<&'p str>,
        entries: &mut usize,
        fuel: &mut Fuel,
    ) -> Result<(), ReflectRefusal> {
        let mut push = |desc: &'p str| {
            *entries += 1;
            if *entries > 8 * WALK_LIMIT {
                return Err(ReflectRefusal::Hierarchy);
            }
            tick(fuel, 1)?;
            queue.push_back(desc);
            Ok(())
        };
        match self {
            Self::Dex(cd) => {
                for &t in cd.interfaces.iter() {
                    push(program.symbols().type_desc(t))?;
                }
            }
            Self::Fw(c) => {
                for i in c.interfaces() {
                    push(i)?;
                }
            }
        }
        Ok(())
    }
}

/// A member candidate of one class.
#[derive(Clone, Debug)]
struct Cand {
    descriptor: String,
    name: Box<str>,
    access: AccessFlags,
    method: Option<MethodId>,
    field: Option<FieldId>,
}

/// The parameter part `(..)` of a method descriptor.
fn param_part(desc: &str) -> &str {
    desc.split_once(')').map_or(desc, |(p, _)| p)
}

/// The methods named `name` with parameter part `params` (`(..`, without the `)`) that
/// class `n` declares.
fn declared_methods(
    program: &Program<'_>,
    n: Node<'_>,
    ty: TypeId,
    name: &str,
    params: &str,
    fuel: &mut Fuel,
) -> Result<Vec<Cand>, ReflectRefusal> {
    let s = program.symbols();
    let mut out: Vec<Cand> = Vec::new();
    match n {
        Node::Dex(cd) => {
            let mut seen = BTreeSet::new();
            for md in &cd.methods {
                tick(fuel, 1)?;
                if !seen.insert(md.id) {
                    continue;
                }
                let Some(sym) = s.get_method(md.id) else {
                    continue;
                };
                if s.get_string(sym.name) != Some(name) {
                    continue;
                }
                let desc = s.proto_descriptor(sym.proto);
                if param_part(&desc) != params {
                    continue;
                }
                out.push(Cand {
                    descriptor: desc,
                    name: name.into(),
                    access: md.access,
                    method: Some(md.id),
                    field: None,
                });
            }
        }
        Node::Fw(c) => {
            for m in c.methods_named(name) {
                tick(fuel, 1)?;
                if param_part(m.descriptor()) != params {
                    continue;
                }
                let id = s
                    .lookup_proto_desc(m.descriptor())
                    .and_then(|p| s.lookup_method(ty, name, p));
                out.push(Cand {
                    descriptor: m.descriptor().to_owned(),
                    name: name.into(),
                    access: AccessFlags(m.access()),
                    method: id,
                    field: None,
                });
            }
        }
    }
    Ok(out)
}

/// The fields named `name` that class `n` declares.
fn declared_fields(
    program: &Program<'_>,
    n: Node<'_>,
    ty: TypeId,
    name: &str,
    fuel: &mut Fuel,
) -> Result<Vec<Cand>, ReflectRefusal> {
    let s = program.symbols();
    let mut out: Vec<Cand> = Vec::new();
    match n {
        Node::Dex(cd) => {
            let mut seen = BTreeSet::new();
            for fd in &cd.fields {
                tick(fuel, 1)?;
                if !seen.insert(fd.id) {
                    continue;
                }
                let Some(sym) = s.get_field(fd.id) else {
                    continue;
                };
                if s.get_string(sym.name) != Some(name) {
                    continue;
                }
                out.push(Cand {
                    descriptor: s.type_desc(sym.ty).to_owned(),
                    name: name.into(),
                    access: fd.access,
                    method: None,
                    field: Some(fd.id),
                });
            }
        }
        Node::Fw(c) => {
            for f in c.fields() {
                tick(fuel, 1)?;
                if f.name() != name {
                    continue;
                }
                let id = s
                    .lookup_type(f.descriptor())
                    .and_then(|t| s.lookup_field(ty, name, t));
                out.push(Cand {
                    descriptor: f.descriptor().to_owned(),
                    name: name.into(),
                    access: AccessFlags(f.access()),
                    method: None,
                    field: id,
                });
            }
        }
    }
    Ok(out)
}

/// The method of one class that a lookup selects among `cands` (same name and parameters):
/// the only one. Candidates that differ only in return type are refused (§8.1): ART prefers
/// a non-synthetic virtual one (`art/runtime/mirror/class.cc`, `GetDeclaredMethodInternal`,
/// android-16.0.0_r1), the JDK the most specific return type, and Dalvik took the last of the
/// declared methods that matches (`ClassCache.findMethodByName`, android-1.6_r1), which for a
/// javac bridge depends on how the return types sort.
fn select(cands: Vec<Cand>) -> Result<Option<Cand>, ReflectRefusal> {
    match cands.len() {
        0 => Ok(None),
        1 => Ok(cands.into_iter().next()),
        _ => Err(ReflectRefusal::Ambiguous),
    }
}

/// The superclass chain of `class` (itself first) with its nodes; refused past the walk
/// bound or through an unknown class. It ends below the first superclass that a DEX entry
/// defines again over a class of the class set, and then says so (`true`): a class of that
/// name exists on every device, so `class` links, but which one, and so its members and
/// supertypes, depends on the device. A lookup that would search it is refused; one that
/// finds its member below it, or searches `class` alone, is not.
fn chain<'p>(
    program: &'p Program<'_>,
    class: &str,
    fuel: &mut Fuel,
) -> Result<(Vec<Link<'p>>, bool), ReflectRefusal> {
    let (first, ty) = node(program, class)?;
    let first_desc: &'p str = program.symbols().type_desc(ty);
    let mut out = vec![(first, ty, first_desc)];
    let mut seen = BTreeSet::from([ty]);
    let mut cur = first;
    while let Some(sup) = cur.superclass(program) {
        tick(fuel, 1)?;
        if out.len() >= WALK_LIMIT {
            return Err(ReflectRefusal::Hierarchy);
        }
        if program
            .symbols()
            .lookup_type(sup)
            .is_some_and(|t| shadowed(program, t))
        {
            return Ok((out, true));
        }
        let (n, t) = node(program, sup)?;
        if !seen.insert(t) {
            // A cyclic hierarchy: ART refuses to link it.
            return Err(ReflectRefusal::Hierarchy);
        }
        out.push((n, t, program.symbols().type_desc(t)));
        cur = n;
    }
    Ok((out, false))
}

/// Every superinterface of the classes of `chain`, transitively, each once, in a
/// breadth-first order.
fn superinterfaces<'p>(
    program: &'p Program<'_>,
    chain: &[Link<'p>],
    fuel: &mut Fuel,
) -> Result<Vec<Link<'p>>, ReflectRefusal> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<TypeId> = chain.iter().map(|(_, t, _)| *t).collect();
    let mut queue: std::collections::VecDeque<&'p str> = std::collections::VecDeque::new();
    let mut entries = 0usize;
    for (n, _, _) in chain {
        n.queue_interfaces(program, &mut queue, &mut entries, fuel)?;
    }
    while let Some(desc) = queue.pop_front() {
        tick(fuel, 1)?;
        if out.len() >= WALK_LIMIT {
            return Err(ReflectRefusal::Hierarchy);
        }
        let (n, t) = node(program, desc)?;
        if !seen.insert(t) {
            continue;
        }
        n.queue_interfaces(program, &mut queue, &mut entries, fuel)?;
        out.push((n, t, program.symbols().type_desc(t)));
    }
    Ok(out)
}

/// The class a public member declared at position `k` of `chain` prints against: the
/// declaring class when it is public, else the nearest public class below it on the chain,
/// else the lookup's class. Each class declaration is read once per lookup (`memo`), for a
/// unit of fuel.
fn rehome(
    program: &Program<'_>,
    chain: &[Link<'_>],
    k: usize,
    memo: &mut PublicMemo,
    fuel: &mut Fuel,
) -> Result<TypeId, ReflectRefusal> {
    let own = chain.first().map_or(TypeId(u32::MAX), |c| c.1);
    for j in (0..=k).rev() {
        if let Some((_, t, _)) = chain.get(j) {
            if class_public_memo(program, *t, memo, fuel)? {
                return Ok(*t);
            }
        }
    }
    Ok(own)
}

/// The class a lookup is made on, as a class with members: a primitive or array class has
/// none.
fn member_class(program: &Program<'_>, class: &str) -> Result<(), ReflectRefusal> {
    match class_of_desc(program, class)?.kind {
        ReflectClassKind::Primitive | ReflectClassKind::Array => Err(ReflectRefusal::NoMembers),
        ReflectClassKind::Program | ReflectClassKind::Framework => Ok(()),
    }
}

/// Whether the JDK table of §3.2 names member `name` `descriptor` on framework class
/// `class` itself (the rows were checked against libcore at their tags).
fn table_names(class: &str, name: &str, descriptor: &str) -> bool {
    crate::jdk::lookup(class, name, descriptor).is_some_and(|m| m.class == class)
}

/// The text of name `name`, refused when it is not well-formed UTF-16.
fn name_text(name: &[u16]) -> Result<String, ReflectRefusal> {
    String::from_utf16(name).map_err(|_| ReflectRefusal::NotFound)
}

/// The parameter part of a lookup's parameter list: `(` and the descriptors.
fn params_text(params: &[&str]) -> String {
    let mut out = String::from("(");
    for p in params {
        out.push_str(p);
    }
    out
}

/// `class.getMethod(name, params)` ([`LookupScope::Public`]) or
/// `class.getDeclaredMethod(name, params)` ([`LookupScope::Declared`]) for the class of
/// descriptor `class`, the method's name as UTF-16 code units and the parameter classes'
/// descriptors (empty for no parameters or a `null` array), by the rules of §8.1 (see the
/// module documentation).
pub fn find_method(
    program: &Program<'_>,
    class: &str,
    name: &[u16],
    params: &[&str],
    scope: LookupScope,
    fuel: &mut Fuel,
) -> Result<ReflectMethod, ReflectRefusal> {
    member_class(program, class)?;
    let name = name_text(name)?;
    if name == "<init>" || name == "<clinit>" {
        return Err(ReflectRefusal::NotFound);
    }
    let want = params_text(params);
    let (chain, cut) = chain(program, class, fuel)?;
    let make = |c: Cand, declaring: TypeId, home: TypeId, origin: ReflectOrigin| ReflectMethod {
        declaring,
        home,
        name: c.name,
        descriptor: c.descriptor.into(),
        access: c.access,
        origin,
        id: c.method,
    };
    let origin = |n: &Node<'_>| match n {
        Node::Dex(_) => ReflectOrigin::Program,
        Node::Fw(_) => ReflectOrigin::Framework,
    };
    if scope == LookupScope::Declared {
        let Some(&(n, ty, desc)) = chain.first() else {
            return Err(ReflectRefusal::NotFound);
        };
        let cands = declared_methods(program, n, ty, &name, &want, fuel)?;
        let c = select(cands)?.ok_or(ReflectRefusal::NotFound)?;
        if matches!(n, Node::Fw(_)) && !table_names(desc, &name, &c.descriptor) {
            return Err(ReflectRefusal::FrameworkDeclared);
        }
        return Ok(make(c, ty, ty, origin(&n)));
    }
    // Public: the class and its superclasses, then the superinterfaces.
    let mut memo = PublicMemo::new();
    for (k, &(n, ty, _)) in chain.iter().enumerate() {
        let cands = declared_methods(program, n, ty, &name, &want, fuel)?;
        let any_public = cands.iter().any(|c| c.access.is_public());
        match select(cands)? {
            Some(c) if c.access.is_public() => {
                let home = rehome(program, &chain, k, &mut memo, fuel)?;
                return Ok(make(c, ty, home, origin(&n)));
            }
            // ART skips a selected method that is not public; the JDK would take a public
            // one of the same class.
            Some(_) if any_public => return Err(ReflectRefusal::Ambiguous),
            _ => {}
        }
    }
    if cut {
        // The search would go on through a class that differs between devices.
        return Err(ReflectRefusal::Hierarchy);
    }
    let mut found: Option<(Cand, Node<'_>, TypeId)> = None;
    for (n, ty, _) in superinterfaces(program, &chain, fuel)? {
        let cands = declared_methods(program, n, ty, &name, &want, fuel)?;
        let Some(c) = select(cands)? else {
            continue;
        };
        if !c.access.is_public() {
            continue;
        }
        if found.is_some() || c.access.is_static() {
            return Err(ReflectRefusal::Ambiguous);
        }
        found = Some((c, n, ty));
    }
    let (c, n, ty) = found.ok_or(ReflectRefusal::NotFound)?;
    let home = if class_public_memo(program, ty, &mut memo, fuel)? {
        ty
    } else {
        chain.first().map_or(ty, |f| f.1)
    };
    Ok(make(c, ty, home, origin(&n)))
}

/// `class.getConstructor(params)` ([`LookupScope::Public`]) or
/// `class.getDeclaredConstructor(params)` ([`LookupScope::Declared`]): a constructor the
/// class itself declares (public ones only for the first), with exactly these parameter
/// classes. An interface, a primitive or an array class has none
/// ([`ReflectRefusal::NoMembers`]). The class may be abstract: `newInstance` refuses that
/// itself.
pub fn find_constructor(
    program: &Program<'_>,
    class: &str,
    params: &[&str],
    scope: LookupScope,
    fuel: &mut Fuel,
) -> Result<ReflectMethod, ReflectRefusal> {
    member_class(program, class)?;
    let (n, ty) = node(program, class)?;
    if n.is_interface() {
        return Err(ReflectRefusal::NoMembers);
    }
    let want = params_text(params);
    let cands = declared_methods(program, n, ty, "<init>", &want, fuel)?;
    let c = select(cands)?.ok_or(ReflectRefusal::NotFound)?;
    if c.access.is_static() || (scope == LookupScope::Public && !c.access.is_public()) {
        return Err(ReflectRefusal::NotFound);
    }
    Ok(ReflectMethod {
        declaring: ty,
        home: ty,
        name: c.name,
        descriptor: c.descriptor.into(),
        access: c.access,
        origin: match n {
            Node::Dex(_) => ReflectOrigin::Program,
            Node::Fw(_) => ReflectOrigin::Framework,
        },
        id: c.method,
    })
}

/// `class.getField(name)` ([`LookupScope::Public`]) or `class.getDeclaredField(name)`
/// ([`LookupScope::Declared`]) for the class of descriptor `class` and the field's name as
/// UTF-16 code units, by the rules of §8.1 (see the module documentation).
pub fn find_field(
    program: &Program<'_>,
    class: &str,
    name: &[u16],
    scope: LookupScope,
    fuel: &mut Fuel,
) -> Result<ReflectField, ReflectRefusal> {
    member_class(program, class)?;
    let name = name_text(name)?;
    let (chain, cut) = chain(program, class, fuel)?;
    let make = |c: Cand, declaring: TypeId, home: TypeId, n: &Node<'_>| ReflectField {
        declaring,
        home,
        name: c.name,
        ty: c.descriptor.into(),
        access: c.access,
        origin: match n {
            Node::Dex(_) => ReflectOrigin::Program,
            Node::Fw(_) => ReflectOrigin::Framework,
        },
        id: c.field,
    };
    // One field of the name per class, or the runtimes may take different ones.
    let one = |cands: Vec<Cand>| -> Result<Option<Cand>, ReflectRefusal> {
        match cands.len() {
            0 => Ok(None),
            1 => Ok(cands.into_iter().next()),
            _ => Err(ReflectRefusal::Ambiguous),
        }
    };
    if scope == LookupScope::Declared {
        let Some(&(n, ty, desc)) = chain.first() else {
            return Err(ReflectRefusal::NotFound);
        };
        let c =
            one(declared_fields(program, n, ty, &name, fuel)?)?.ok_or(ReflectRefusal::NotFound)?;
        if matches!(n, Node::Fw(_)) && !table_names(desc, &name, &c.descriptor) {
            return Err(ReflectRefusal::FrameworkDeclared);
        }
        return Ok(make(c, ty, ty, &n));
    }
    if cut {
        // A public field is checked against every superinterface, and the shadowed class's
        // differ between devices.
        return Err(ReflectRefusal::Hierarchy);
    }
    let mut on_chain: Option<(Cand, usize)> = None;
    for (k, &(n, ty, _)) in chain.iter().enumerate() {
        if let Some(c) = one(declared_fields(program, n, ty, &name, fuel)?)? {
            if c.access.is_public() {
                on_chain = Some((c, k));
                break;
            }
        }
    }
    let mut in_ifaces: Option<(Cand, Node<'_>, TypeId)> = None;
    for (n, ty, _) in superinterfaces(program, &chain, fuel)? {
        if let Some(c) = one(declared_fields(program, n, ty, &name, fuel)?)? {
            if !c.access.is_public() {
                continue;
            }
            if in_ifaces.is_some() || on_chain.is_some() {
                return Err(ReflectRefusal::Ambiguous);
            }
            in_ifaces = Some((c, n, ty));
        }
    }
    let mut memo = PublicMemo::new();
    if let Some((c, k)) = on_chain {
        let &(n, ty, _) = chain.get(k).ok_or(ReflectRefusal::NotFound)?;
        let home = rehome(program, &chain, k, &mut memo, fuel)?;
        return Ok(make(c, ty, home, &n));
    }
    let (c, n, ty) = in_ifaces.ok_or(ReflectRefusal::NotFound)?;
    let home = if class_public_memo(program, ty, &mut memo, fuel)? {
        ty
    } else {
        chain.first().map_or(ty, |f| f.1)
    };
    Ok(make(c, ty, home, &n))
}

/// The field `MethodHandles.Lookup`'s `findGetter`, `findSetter`, `findStaticGetter`,
/// `findStaticSetter`, `findVarHandle` and `findStaticVarHandle` find for the class of
/// descriptor `class` and the field's name as UTF-16 code units: Android's
/// `Lookup.findFieldOfType` (libcore `ojluni/src/main/java/java/lang/invoke/MethodHandles.java`
/// at android-16.0.0_r1) takes `getDeclaredField(name)` of the class, then of each superclass
/// in turn, the first that declares a field of that name at any access; superinterfaces are
/// not searched. The field's type, whether it is static and the caller's access are the
/// lookup's own checks after that, which this does not make.
///
/// A class of the class set on the way is refused ([`ReflectRefusal::FrameworkDeclared`])
/// unless the class set lists a field of the name on it and the JDK table of §3.2 names it
/// there (a framework class may declare fields the class set does not list); every class
/// above it is a framework class too. Reaching a class a DEX entry defines again over one of
/// the class set is refused ([`ReflectRefusal::Hierarchy`]).
pub fn find_lookup_field(
    program: &Program<'_>,
    class: &str,
    name: &[u16],
    fuel: &mut Fuel,
) -> Result<ReflectField, ReflectRefusal> {
    member_class(program, class)?;
    let name = name_text(name)?;
    let (chain, cut) = chain(program, class, fuel)?;
    for &(n, ty, desc) in &chain {
        let mut cands = declared_fields(program, n, ty, &name, fuel)?;
        let is_fw = matches!(n, Node::Fw(_));
        if cands.len() > 1 {
            // One field of the name per class, or the runtimes may take different ones.
            return Err(ReflectRefusal::Ambiguous);
        }
        let Some(c) = cands.pop() else {
            if is_fw {
                return Err(ReflectRefusal::FrameworkDeclared);
            }
            continue;
        };
        if is_fw && !table_names(desc, &name, &c.descriptor) {
            return Err(ReflectRefusal::FrameworkDeclared);
        }
        return Ok(ReflectField {
            declaring: ty,
            home: ty,
            name: c.name,
            ty: c.descriptor.into(),
            access: c.access,
            origin: if is_fw {
                ReflectOrigin::Framework
            } else {
                ReflectOrigin::Program
            },
            id: c.field,
        });
    }
    // Not below a class that differs between devices: it may declare the name.
    Err(if cut {
        ReflectRefusal::Hierarchy
    } else {
        ReflectRefusal::NotFound
    })
}
