//! Reflective resolution (`docs/DEOBF.md` §8.1): which class a constant binary name, a class
//! literal or a primitive `TYPE` field denotes, and which method, constructor or field a
//! `getMethod`, `getField`, `getConstructor` or `getDeclared*` call finds, over
//! `dexrs-model` and the framework class set, with the lookup rules of Android's runtime. It
//! executes nothing and needs no JVM helper.
//!
//! The evaluator evaluates `Class.forName`, the lookups, `Method.invoke`, `Field.get*` and
//! `Constructor.newInstance` through these functions, the stage de-indirects through them
//! (§8.2), and the facts (§4.3, §4.4) narrow reflective writes and lookups with them. A
//! `Class` value is named by its descriptor throughout (`I` for
//! `int.class`, `[Ljava/lang/String;`), as the evaluator holds it.
//!
//! The rules (§8.1):
//!
//! - [`class_for_name`]: a binary name (`a.b.C$D`, `[I`, `[Ljava.lang.String;`) of a class a
//!   DEX entry defines or the class set lists, never both (on a device the boot class path
//!   wins, so a class the APK defines again is refused); a name with `/`, a primitive's name
//!   or a class nothing defines is refused, never read as `ClassNotFoundException`.
//! - [`class_of_desc`] and [`class_of_type`]: a class literal; [`primitive_type_field`]:
//!   `Integer.TYPE` and the other primitive `TYPE` fields (`Void.TYPE` is `V`).
//! - [`find_method`] and [`find_field`] with [`LookupScope::Public`] (`getMethod`,
//!   `getField`) search the class and its superclasses, then its superinterfaces, for a
//!   public member; with [`LookupScope::Declared`] (`getDeclaredMethod`,
//!   `getDeclaredField`) only the class itself, at any access. [`find_constructor`] searches
//!   the class's own constructors (public ones for `getConstructor`). Parameter lists match
//!   exactly; an empty list stands for `(Class[]) null` too.
//! - Where Android's runtimes and the JDK may choose differently, the lookup is refused
//!   ([`ReflectRefusal::Ambiguous`]): candidates of one class that differ only in return
//!   type (javac's covariant bridges included: Dalvik took the last match in declaration
//!   order); a field name a class declares twice; a public field both a
//!   superclass and a superinterface declare (ART's `GetPublicFieldRecursive` and the JDK
//!   search a class, then its direct superinterfaces, then its superclass, so which one is
//!   found depends on where the interface is listed, which the lookup does not follow); a
//!   member several superinterfaces declare; a static interface method found through a
//!   superinterface (the JDK does not inherit it).
//! - A public member declared by a class that is not public resolves on its public subtype
//!   ([`ReflectMethod::home`], the plugin's re-homing): `StringBuilder.setLength` is
//!   declared by `AbstractStringBuilder`.
//! - A member of a framework class resolves only when the class set lists it, and with
//!   [`LookupScope::Declared`] only a constructor or a member the class set lists on that
//!   very class and the JDK table of §3.2 names on it ([`ReflectRefusal::FrameworkDeclared`]
//!   otherwise: releases differ in where they declare inherited members). The API level of
//!   a framework member is the caller's question (§3.1, §3.6 P16).
//! - [`find_lookup_field`] is the field search of `MethodHandles.Lookup`'s `find*Getter`,
//!   `find*Setter` and `find*VarHandle`: the class, then its superclasses, the first that
//!   declares the name at any access (Android's `findFieldOfType`).
//! - Every walk visits at most [`WALK_LIMIT`] classes and reads at most `8 * WALK_LIMIT`
//!   interface-list entries, charging one unit of fuel per class visited, per entry read,
//!   per member examined and per class declaration read for re-homing; past a bound, or
//!   through a supertype that neither a DEX entry defines nor the class set lists, the
//!   lookup is refused ([`ReflectRefusal::Hierarchy`]). So is a search that would go
//!   through a supertype both define (as for [`class_for_name`], the walk does not choose
//!   between the APK's class and the boot class path's): a `getDeclared*` lookup, and one
//!   that finds its member on a class below that supertype, still resolve.
//!
//! [`accessible`] is the access rule of §8.2 (2), which §8.1 (1) also applies.

mod lookup;

use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, ClassSet, FieldId, MethodId, Program, TypeId};

pub use lookup::{find_constructor, find_field, find_lookup_field, find_method};

/// The most classes one lookup visits (and interface-list entries it reads, times 8) before
/// it is refused as [`ReflectRefusal::Hierarchy`].
pub const WALK_LIMIT: usize = 4096;

/// Which members a lookup searches (§8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LookupScope {
    /// `getMethod`, `getField`, `getConstructor`: public members, inherited ones included
    /// (constructors are never inherited).
    Public,
    /// `getDeclaredMethod`, `getDeclaredField`, `getDeclaredConstructor`: the members the
    /// class itself declares, at any access.
    Declared,
}

/// Where a resolved member is declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReflectOrigin {
    /// By a class a DEX entry defines: it has a `MethodId` or `FieldId` of its own and code
    /// the evaluator can read.
    Program,
    /// By a class of the framework class set: §3 evaluates it, or nothing does.
    Framework,
}

/// What kind of class a [`ReflectClass`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReflectClassKind {
    /// A primitive class (`int.class`, `void.class`).
    Primitive,
    /// An array class.
    Array,
    /// A class a DEX entry defines.
    Program,
    /// A class of the framework class set that no DEX entry defines.
    Framework,
}

/// A class a `Class` value denotes (§8.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReflectClass {
    /// The class's descriptor: `I` for `int.class`, `[Ljava/lang/String;`, `La/b/C$D;`.
    pub desc: Box<str>,
    /// Its type id, when the program's symbols have one (every class a DEX entry defines or
    /// the class set lists has one; a primitive or array class only when the program names
    /// it). A fold whose result needs a class without one is refused (§2.1).
    pub ty: Option<TypeId>,
    /// What kind of class it is.
    pub kind: ReflectClassKind,
}

/// A method or constructor a lookup found (§8.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReflectMethod {
    /// The class that declares it.
    pub declaring: TypeId,
    /// The class a direct call prints against (§2.1's `ExternMethod::class`): the declaring
    /// class, or, for a public method of a class that is not public, its nearest public
    /// subtype on the path from the class the lookup was made on (the re-homing of §8.1);
    /// the lookup's class when none on the path is public.
    pub home: TypeId,
    /// Its name (`<init>` for a constructor).
    pub name: Box<str>,
    /// Its method descriptor, `(params)ret`.
    pub descriptor: Box<str>,
    /// Its access flags.
    pub access: AccessFlags,
    /// Where it is declared.
    pub origin: ReflectOrigin,
    /// The method reference `declaring.name descriptor` in the program's symbols: always
    /// for a [`ReflectOrigin::Program`] member, for a framework member only when the program
    /// references it.
    pub id: Option<MethodId>,
}

impl ReflectMethod {
    /// Whether it is static.
    #[must_use]
    pub fn is_static(&self) -> bool {
        self.access.is_static()
    }

    /// Whether it is a constructor.
    #[must_use]
    pub fn is_constructor(&self) -> bool {
        &*self.name == "<init>"
    }

    /// Its parameter descriptors, in order.
    #[must_use]
    pub fn params(&self) -> Vec<&str> {
        split_params(&self.descriptor).unwrap_or_default()
    }

    /// Its return descriptor.
    #[must_use]
    pub fn ret(&self) -> &str {
        self.descriptor.rsplit_once(')').map_or("", |(_, r)| r)
    }

    /// Whether it is accessible from class `referring` by the rule of §8.2 (2), with the
    /// receiver's static type `receiver` for an instance member (see [`accessible`]).
    #[must_use]
    pub fn accessible_from(
        &self,
        program: &Program<'_>,
        referring: TypeId,
        receiver: Option<TypeId>,
    ) -> bool {
        accessible(
            program,
            self.declaring,
            self.home,
            self.access,
            referring,
            receiver,
        )
    }
}

/// A field a lookup found (§8.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReflectField {
    /// The class that declares it.
    pub declaring: TypeId,
    /// The class an access prints against, as [`ReflectMethod::home`].
    pub home: TypeId,
    /// Its name.
    pub name: Box<str>,
    /// Its type's descriptor.
    pub ty: Box<str>,
    /// Its access flags.
    pub access: AccessFlags,
    /// Where it is declared.
    pub origin: ReflectOrigin,
    /// The field reference `declaring.name:ty` in the program's symbols: the resolved
    /// declaration the facts key on (§4) for a [`ReflectOrigin::Program`] field; for a
    /// framework field only when the program references it.
    pub id: Option<FieldId>,
}

impl ReflectField {
    /// Whether it is static.
    #[must_use]
    pub fn is_static(&self) -> bool {
        self.access.is_static()
    }

    /// Whether it is accessible from class `referring` by the rule of §8.2 (2) (see
    /// [`accessible`]).
    #[must_use]
    pub fn accessible_from(
        &self,
        program: &Program<'_>,
        referring: TypeId,
        receiver: Option<TypeId>,
    ) -> bool {
        accessible(
            program,
            self.declaring,
            self.home,
            self.access,
            referring,
            receiver,
        )
    }
}

/// Why a reflective resolution was refused (§8.1). None of them is ever read as the
/// exception the original would throw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReflectRefusal {
    /// The name is not a binary name `Class.forName` accepts (a `/`, a primitive's name, a
    /// malformed array name, code units that are not text).
    BadName,
    /// No DEX entry defines the class and the class set does not list it, or both do.
    UnknownClass,
    /// A supertype is neither defined nor listed, or the walk passed [`WALK_LIMIT`].
    Hierarchy,
    /// No member matches.
    NotFound,
    /// The runtimes may choose different members (see the module's rules).
    Ambiguous,
    /// A framework member looked up among the declared members of a framework class.
    FrameworkDeclared,
    /// The class has no members of that kind (a primitive or array class, an interface's
    /// or a primitive's constructor).
    NoMembers,
    /// The fuel ran out.
    Budget,
}

impl ReflectRefusal {
    /// The refusal's name, for reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::BadName => "bad-name",
            Self::UnknownClass => "unknown-class",
            Self::Hierarchy => "hierarchy",
            Self::NotFound => "not-found",
            Self::Ambiguous => "ambiguous",
            Self::FrameworkDeclared => "framework-declared",
            Self::NoMembers => "no-members",
            Self::Budget => "budget",
        }
    }
}

/// One unit of fuel, or [`ReflectRefusal::Budget`].
pub(crate) fn tick(fuel: &mut Fuel, n: u64) -> Result<(), ReflectRefusal> {
    fuel.consume(n).map_err(|_| ReflectRefusal::Budget)
}

/// The descriptors of the primitive classes, by the box class whose `TYPE` field holds one.
const PRIMITIVE_TYPES: [(&str, &str); 9] = [
    ("Ljava/lang/Boolean;", "Z"),
    ("Ljava/lang/Byte;", "B"),
    ("Ljava/lang/Character;", "C"),
    ("Ljava/lang/Short;", "S"),
    ("Ljava/lang/Integer;", "I"),
    ("Ljava/lang/Long;", "J"),
    ("Ljava/lang/Float;", "F"),
    ("Ljava/lang/Double;", "D"),
    ("Ljava/lang/Void;", "V"),
];

/// The primitive class descriptor the `TYPE` field of box class `owner` holds
/// (`Ljava/lang/Integer;` gives `I`).
#[must_use]
pub fn primitive_of_box(owner: &str) -> Option<&'static str> {
    PRIMITIVE_TYPES
        .iter()
        .find(|(b, _)| *b == owner)
        .map(|(_, p)| *p)
}

/// The primitive class a static read of `field` yields, when `field` is the `TYPE` field of
/// a framework box class (`Integer.TYPE` is `int.class`, `Void.TYPE` is `void.class`).
#[must_use]
pub fn primitive_type_field(program: &Program<'_>, field: FieldId) -> Option<ReflectClass> {
    let s = program.symbols();
    let fs = s.get_field(field)?;
    if s.get_string(fs.name)? != "TYPE" || s.type_desc(fs.ty) != "Ljava/lang/Class;" {
        return None;
    }
    // A box class the APK defines again is not the framework's.
    if program.class(fs.class).is_some() {
        return None;
    }
    let p = primitive_of_box(s.type_desc(fs.class))?;
    Some(ReflectClass {
        desc: p.into(),
        ty: s.lookup_type(p),
        kind: ReflectClassKind::Primitive,
    })
}

/// The class set's entry for a framework class `desc` that no DEX entry defines.
pub(crate) fn framework_class<'s>(
    program: &'s Program<'_>,
    desc: &str,
) -> Option<dexrs_model::classset::SetClass<'s>> {
    let set: &'s ClassSet = program.framework()?;
    if let Some(t) = program.symbols().lookup_type(desc) {
        if program.class(t).is_some() {
            return None;
        }
    }
    set.find(desc)
}

/// Whether the class a DEX entry defines as `ty` is one ART would load: its entry is
/// loadable.
fn loadable(program: &Program<'_>, ty: TypeId) -> bool {
    program
        .class(ty)
        .is_some_and(|cd| program.dex_info(cd.dex).is_none_or(|i| i.art_loadable))
}

/// The class a class literal or `Class` value of descriptor `desc` denotes: a primitive, an
/// array of a known element class, a class a (loadable) DEX entry defines, or a class the
/// class set lists, never both.
pub fn class_of_desc(program: &Program<'_>, desc: &str) -> Result<ReflectClass, ReflectRefusal> {
    let s = program.symbols();
    let ty = s.lookup_type(desc);
    let kind = if desc.len() == 1 {
        if !"ZBCSIJFDV".contains(desc) {
            return Err(ReflectRefusal::BadName);
        }
        ReflectClassKind::Primitive
    } else if let Some(elem) = desc.strip_prefix('[') {
        let elem = elem.trim_start_matches('[');
        if desc.len() - elem.len() > 255 {
            return Err(ReflectRefusal::BadName);
        }
        match elem.len() {
            1 if "ZBCSIJFD".contains(elem) => {}
            _ if elem.starts_with('L') && elem.ends_with(';') => {
                class_of_desc(program, elem)?;
            }
            _ => return Err(ReflectRefusal::BadName),
        }
        ReflectClassKind::Array
    } else if desc.starts_with('L') && desc.ends_with(';') && desc.len() > 2 {
        let defined = ty.is_some_and(|t| program.class(t).is_some());
        let listed = program.framework().and_then(|f| f.find(desc)).is_some();
        match (defined, listed) {
            (true, false) if ty.is_some_and(|t| loadable(program, t)) => ReflectClassKind::Program,
            (false, true) => ReflectClassKind::Framework,
            _ => return Err(ReflectRefusal::UnknownClass),
        }
    } else {
        return Err(ReflectRefusal::BadName);
    };
    Ok(ReflectClass {
        desc: desc.into(),
        ty,
        kind,
    })
}

/// The class a `const-class` of `ty` denotes (see [`class_of_desc`]).
pub fn class_of_type(program: &Program<'_>, ty: TypeId) -> Result<ReflectClass, ReflectRefusal> {
    class_of_desc(program, program.symbols().type_desc(ty))
}

/// The class `Class.forName(name)` loads, for the binary name `name` as UTF-16 code units
/// (`a.b.C$D`, `[I`, `[Ljava.lang.String;`).
///
/// A name `Class.forName` rejects (a `/`, a primitive's name such as `int`, an empty or
/// malformed name) is [`ReflectRefusal::BadName`]; a class neither defined nor listed, or
/// both, is [`ReflectRefusal::UnknownClass`].
pub fn class_for_name(program: &Program<'_>, name: &[u16]) -> Result<ReflectClass, ReflectRefusal> {
    let name = String::from_utf16(name).map_err(|_| ReflectRefusal::BadName)?;
    if name.is_empty()
        || name.contains('/')
        || name.contains(';') && !name.starts_with('[')
        || name.starts_with('.')
        || name.ends_with('.')
        || name.contains("..")
    {
        return Err(ReflectRefusal::BadName);
    }
    let desc = if name.starts_with('[') {
        name.replace('.', "/")
    } else {
        format!("L{};", name.replace('.', "/"))
    };
    if desc.len() == 1 {
        return Err(ReflectRefusal::BadName);
    }
    class_of_desc(program, &desc)
}

/// Whether class `ty` is public in the sense of §8.2 (2): its declaration is public
/// ("public" read from the `InnerClass` annotation's access flags for a member class, from
/// the `class_def` for the outermost class) and so is every class the `InnerClass` and
/// `EnclosingClass` annotations nest it in. A local or anonymous class is not public.
/// `false` when the declaration is unknown or the nesting is deeper than 64.
#[must_use]
pub fn class_public(program: &Program<'_>, ty: TypeId) -> bool {
    let mut cur = ty;
    for _ in 0..NEST_LIMIT {
        let Some(decl) = program.class_decl(cur) else {
            return false;
        };
        if !decl.access.is_public() {
            return false;
        }
        match decl.enclosing {
            dexrs_model::Enclosing::None => return true,
            dexrs_model::Enclosing::Class(outer) => cur = outer,
            dexrs_model::Enclosing::Method(_) => return false,
        }
    }
    false
}

/// The deepest nesting [`class_public`] follows.
const NEST_LIMIT: u32 = 64;

/// [`class_public`] for the classes of one lookup: each class declaration read once, one
/// unit of fuel per declaration read, the verdicts kept in `memo` (with the number of
/// declarations the verdict took, so that a class whose nest is deeper than
/// [`class_public`] follows is still not public).
pub(crate) fn class_public_memo(
    program: &Program<'_>,
    ty: TypeId,
    memo: &mut std::collections::HashMap<TypeId, (bool, u32)>,
    fuel: &mut Fuel,
) -> Result<bool, ReflectRefusal> {
    // The classes read, innermost first, and the verdict and steps of the last one. The
    // walk goes on past the nesting class_public follows, so that the classes it reads
    // get their own verdicts (a class nested 65 deep is not public, the class enclosing
    // it may be).
    let mut path: Vec<TypeId> = Vec::new();
    let mut on_path: std::collections::HashSet<TypeId> = std::collections::HashSet::new();
    let mut cur = ty;
    let (public, steps) = loop {
        if let Some(&(v, n)) = memo.get(&cur) {
            break (v, n);
        }
        if !on_path.insert(cur) {
            // A cycle of enclosing classes: no walk from it ends.
            break (false, u32::MAX);
        }
        if path.len() >= WALK_LIMIT {
            // Deeper than any lookup walks: not public. Only the classes more than
            // NEST_LIMIT above the cut are certainly not public themselves.
            let len = path.len();
            for (i, &t) in path.iter().enumerate() {
                if len - i > NEST_LIMIT as usize {
                    memo.insert(t, (false, u32::MAX));
                }
            }
            return Ok(false);
        }
        tick(fuel, 1)?;
        path.push(cur);
        let Some(decl) = program.class_decl(cur) else {
            break (false, 0);
        };
        if !decl.access.is_public() {
            break (false, 0);
        }
        match decl.enclosing {
            dexrs_model::Enclosing::None => break (true, 0),
            dexrs_model::Enclosing::Class(outer) => cur = outer,
            dexrs_model::Enclosing::Method(_) => break (false, 0),
        }
    };
    // The k-th class of the path (from the end) took k more declarations than the verdict.
    let mut n = steps;
    for &t in path.iter().rev() {
        n = n.saturating_add(1);
        memo.insert(t, (public && n <= NEST_LIMIT, n));
    }
    Ok(memo.get(&ty).is_some_and(|&(v, _)| v))
}

/// Whether a class a DEX entry defines is also listed by the class set: on a device the boot
/// class path's class wins, but on a device older than the class set the APK's may, so a
/// lookup refuses to choose (§8.1, as [`class_of_desc`] does).
pub(crate) fn shadowed(program: &Program<'_>, ty: TypeId) -> bool {
    program.class(ty).is_some()
        && program
            .framework()
            .and_then(|f| f.find(program.symbols().type_desc(ty)))
            .is_some()
}

/// Whether two classes are in the same runtime package: the same package name and both
/// defined by DEX entries (one class loader) or both of the framework (the boot class
/// loader); ART's `IsInSamePackage` compares the loaders too. A class a DEX entry defines
/// again over one of the class set is in no package here: which loader defines it depends on
/// the device.
#[must_use]
pub fn same_package(program: &Program<'_>, a: TypeId, b: TypeId) -> bool {
    let s = program.symbols();
    let side = |t: TypeId| program.class(t).is_some();
    if shadowed(program, a) || shadowed(program, b) {
        return false;
    }
    match (s.package(a), s.package(b)) {
        (Some(pa), Some(pb)) => pa == pb && side(a) == side(b),
        _ => false,
    }
}

/// Whether a member is accessible from class `referring` under §8.2 (2), a rule that does
/// not depend on how classes print: a private member only from its declaring class
/// `declaring` (no nest access); a package-private one from the same runtime package; a
/// protected one from the same package, or from a subclass of `declaring` when the
/// receiver's static type `receiver` is that subclass or below (JLS §6.6.2), or when the
/// member is static and `via` (the class the access names, [`ReflectMethod::home`]) is
/// accessible from `referring` too (JLS §6.6.1: `P.m()` does not compile where `P` is not
/// accessible); a public one when `via` is in the same package, or when `via` is public with
/// every class it is nested in ([`class_public`]).
#[must_use]
pub fn accessible(
    program: &Program<'_>,
    declaring: TypeId,
    via: TypeId,
    access: AccessFlags,
    referring: TypeId,
    receiver: Option<TypeId>,
) -> bool {
    let via_accessible =
        || via == referring || same_package(program, via, referring) || class_public(program, via);
    if access.is_private() {
        return declaring == referring;
    }
    if access.is_public() {
        return via_accessible();
    }
    if same_package(program, declaring, referring) {
        return true;
    }
    if access.is_protected()
        && program.is_subtype(referring, declaring) == dexrs_model::Subtype::Yes
    {
        return if access.is_static() {
            via_accessible()
        } else {
            receiver.is_some_and(|r| program.is_subtype(r, referring) == dexrs_model::Subtype::Yes)
        };
    }
    false
}

/// The parameter descriptors of method descriptor `desc`, `None` when it is malformed.
pub(crate) fn split_params(desc: &str) -> Option<Vec<&str>> {
    let inner = desc.strip_prefix('(')?.split_once(')')?.0;
    let mut out = Vec::new();
    let mut rest = inner;
    while !rest.is_empty() {
        let dims = rest.len() - rest.trim_start_matches('[').len();
        let after = rest.get(dims..)?;
        let len = match after.as_bytes().first()? {
            b'L' => after.find(';')? + 1,
            b'Z' | b'B' | b'C' | b'S' | b'I' | b'J' | b'F' | b'D' => 1,
            _ => return None,
        };
        let end = dims.checked_add(len)?;
        out.push(rest.get(..end)?);
        rest = rest.get(end..)?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptors_split_into_parameters() {
        assert_eq!(
            split_params("(I[[Ljava/lang/String;JLa/B;)V"),
            Some(vec!["I", "[[Ljava/lang/String;", "J", "La/B;"])
        );
        assert_eq!(split_params("()V"), Some(vec![]));
        assert_eq!(split_params("(X)V"), None);
        assert_eq!(split_params("(La/B)V"), None);
        assert_eq!(primitive_of_box("Ljava/lang/Void;"), Some("V"));
        assert_eq!(primitive_of_box("Ljava/lang/Object;"), None);
        assert_eq!(ReflectRefusal::Ambiguous.name(), "ambiguous");
    }
}
