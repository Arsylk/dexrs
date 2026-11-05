//! Framework classes: the classes of a [`ClassSet`] that no DEX entry
//! defines, joined to the program at [`Program::finish`].
//!
//! Each gets a [`TypeId`] and a node of the hierarchy after the defined
//! classes. Its superclass and interfaces, the types and strings its
//! declarations name (member and outer classes, declared exceptions,
//! constant strings, the types and names in annotation defaults) are
//! interned then, so that the declarations view answers by lookups alone.
//! Its members are not interned: a member reference of the program is
//! matched against them by name and descriptor text.
//!
//! Access flags are read as d8 writes them into a DEX file, so that the
//! declarations view answers alike for both: a class loses the class-file
//! `ACC_SUPER` (0x20, which a DEX class never has) and an interface is
//! abstract; a synchronized method that is not native becomes
//! `ACC_DECLARED_SYNCHRONIZED` (0x20000) instead of `ACC_SYNCHRONIZED`
//! (0x20), and `<init>` and `<clinit>` get `ACC_CONSTRUCTOR`.

use std::collections::{HashMap, HashSet};

use dexrs_format::AccessFlags;

use crate::classset::{ClassSet, NONE, SetClass, SetField, SetMethod, ValueRef};
use crate::error::Result;
use crate::ids::{ProtoId, StringId, TypeId};
use crate::program::{Classes, Program};
use crate::symbols::Symbols;

/// One framework class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FwClass {
    /// Its type.
    pub(crate) ty: TypeId,
    /// Its access flags as a DEX file gives them ([`class_access`]).
    pub(crate) access: AccessFlags,
    /// Its superclass.
    pub(crate) superclass: Option<TypeId>,
    /// The interfaces it lists, in order.
    pub(crate) interfaces: Box<[TypeId]>,
    /// Its position in the set.
    pub(crate) set_class: u32,
}

/// The framework classes of a program, empty without a set.
#[derive(Clone, Debug, Default)]
pub(crate) struct FwTable {
    /// The framework classes in the set's (descriptor) order.
    pub(crate) classes: Box<[FwClass]>,
    /// Per type: its framework class plus one, or zero.
    by_type: Box<[u32]>,
    /// For every member name of a framework class that the program has
    /// interned: its string id and its index in the set's string table.
    names: HashMap<u32, u32>,
    /// The distinct values (constants and annotation defaults) the join
    /// walked: each offset once, however many members share it.
    pub(crate) values: usize,
}

/// Whether method `m` of the set is a constructor or class initializer.
fn is_init(m: &SetMethod<'_>) -> bool {
    matches!(m.name(), "<init>" | "<clinit>")
}

/// The access flags of method `m` of the set as d8 writes them: a
/// synchronized method that is not native is declared synchronized
/// (`ACC_DECLARED_SYNCHRONIZED`, 0x20000) and loses `ACC_SYNCHRONIZED`,
/// which a DEX file keeps for native methods only; `<init>` and `<clinit>`
/// get `ACC_CONSTRUCTOR`.
pub(crate) fn method_access(m: &SetMethod<'_>) -> AccessFlags {
    let mut a = m.access();
    if a & AccessFlags::SYNCHRONIZED.0 != 0 && a & AccessFlags::NATIVE.0 == 0 {
        a = (a & !AccessFlags::SYNCHRONIZED.0) | AccessFlags::DECLARED_SYNCHRONIZED.0;
    }
    if is_init(m) {
        a |= AccessFlags::CONSTRUCTOR.0;
    }
    AccessFlags(a)
}

/// The access flags of class `c` of the set as d8 writes them: without the
/// class file's `ACC_SUPER` (0x20), and abstract when it is an interface.
pub(crate) fn class_access(c: &SetClass<'_>) -> AccessFlags {
    let mut a = c.access() & !AccessFlags::SUPER.0;
    if a & AccessFlags::INTERFACE.0 != 0 {
        a |= AccessFlags::ABSTRACT.0;
    }
    AccessFlags(a)
}

/// Whether prototype `proto` is spelled `desc`, compared without
/// allocating.
pub(crate) fn proto_matches(symbols: &Symbols, proto: ProtoId, desc: &str) -> bool {
    let Some(p) = symbols.get_proto(proto) else {
        return false;
    };
    let Some(mut rest) = desc.strip_prefix('(') else {
        return false;
    };
    for &t in &p.params {
        match rest.strip_prefix(symbols.type_desc(t)) {
            Some(tail) => rest = tail,
            None => return false,
        }
    }
    rest.strip_prefix(')') == Some(symbols.type_desc(p.ret))
}

/// Interns the strings and types of a set, each string index once.
struct Memo<'s> {
    set: &'s ClassSet,
    types: Vec<u32>,
    strings: Vec<u32>,
}

impl<'s> Memo<'s> {
    fn new(set: &'s ClassSet) -> Self {
        Self {
            set,
            types: vec![NONE; set.string_count()],
            strings: vec![NONE; set.string_count()],
        }
    }

    /// The type whose descriptor is string `s` of the set, interned.
    fn ty(&mut self, symbols: &mut Symbols, s: u32) -> Result<Option<TypeId>> {
        let Some(slot) = self.types.get_mut(s as usize) else {
            return Ok(None);
        };
        if *slot == NONE {
            let Some(text) = self.set.string(s) else {
                return Ok(None);
            };
            *slot = symbols.intern_type(text)?.0;
        }
        Ok(Some(TypeId(*slot)))
    }

    /// String `s` of the set, interned.
    fn string(&mut self, symbols: &mut Symbols, s: u32) -> Result<Option<StringId>> {
        let Some(slot) = self.strings.get_mut(s as usize) else {
            return Ok(None);
        };
        if *slot == NONE {
            let Some(text) = self.set.string(s) else {
                return Ok(None);
            };
            *slot = symbols.intern_string(text)?.0;
        }
        Ok(Some(StringId(*slot)))
    }
}

impl FwTable {
    /// Interns the framework classes of `set` and what their declarations
    /// name, skipping the classes that an entry of `classes` defines.
    pub(crate) fn join(
        symbols: &mut Symbols,
        classes: &Classes,
        set: &ClassSet,
    ) -> Result<FwTable> {
        let mut memo = Memo::new(set);
        let mut fw: Vec<FwClass> = Vec::new();
        for c in set.classes() {
            // A class an entry defines is interned already; interning
            // finds it.
            let Some(ty) = memo.ty(symbols, set.class_word(c.index() as u32, 0))? else {
                continue;
            };
            if classes.id_of(ty).is_some() {
                continue;
            }
            fw.push(FwClass {
                ty,
                access: class_access(&c),
                superclass: None,
                interfaces: Box::default(),
                set_class: c.index() as u32,
            });
        }
        let mut is_name = vec![false; set.string_count()];
        // Values shared by many members are walked once: `from_bytes`
        // bounded the decoding of each distinct offset, not of each member.
        let mut walked = HashSet::new();
        let mut values = 0usize;
        for f in &mut fw {
            let i = f.set_class;
            let sup = set.class_word(i, 2);
            if sup != NONE {
                f.superclass = memo.ty(symbols, sup)?;
            }
            let mut interfaces = Vec::new();
            for s in set.pool_indices(set.class_word(i, 7), set.class_word(i, 8)) {
                interfaces.extend(memo.ty(symbols, s)?);
            }
            f.interfaces = interfaces.into_boxed_slice();
            values += intern_declarations(symbols, &mut memo, i, &mut is_name, &mut walked)?;
        }
        let mut names = HashMap::new();
        for (i, _) in is_name.iter().enumerate().filter(|&(_, &n)| n) {
            let i = i as u32;
            let known = match memo.strings.get(i as usize) {
                Some(&s) if s != NONE => Some(StringId(s)),
                _ => set.string(i).and_then(|s| symbols.lookup_string(s)),
            };
            if let Some(s) = known {
                names.insert(s.0, i);
            }
        }
        let mut by_type = vec![0u32; symbols.type_count()];
        for (i, f) in fw.iter().enumerate() {
            if let Some(slot) = by_type.get_mut(f.ty.index()) {
                *slot = i as u32 + 1;
            }
        }
        Ok(FwTable {
            classes: fw.into_boxed_slice(),
            by_type: by_type.into_boxed_slice(),
            names,
            values,
        })
    }

    /// The framework class of type `ty`.
    #[inline]
    pub(crate) fn of(&self, ty: TypeId) -> Option<u32> {
        match self.by_type.get(ty.index()) {
            Some(&n) if n != 0 => Some(n - 1),
            _ => None,
        }
    }

    /// Framework class `i`.
    #[inline]
    pub(crate) fn get(&self, i: u32) -> Option<&FwClass> {
        self.classes.get(i as usize)
    }

    /// Number of framework classes.
    pub(crate) fn len(&self) -> usize {
        self.classes.len()
    }

    /// The set's string index of member name `name`, when some framework
    /// class has a member of that name.
    #[inline]
    pub(crate) fn set_name(&self, name: StringId) -> Option<u32> {
        self.names.get(&name.0).copied()
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.classes.len() * size_of::<FwClass>()
            + self
                .classes
                .iter()
                .map(|c| c.interfaces.len() * 4)
                .sum::<usize>()
            + self.by_type.len() * 4
            + self.names.capacity() * 12
    }
}

/// Interns the types and strings the declarations of set class `class`
/// name, and marks its member names in `is_name`. A value whose offset is
/// in `walked` was interned before and is skipped; the others are added.
/// Returns the number of values walked.
fn intern_declarations(
    symbols: &mut Symbols,
    memo: &mut Memo<'_>,
    class: u32,
    is_name: &mut [bool],
    walked: &mut HashSet<u32>,
) -> Result<usize> {
    let set = memo.set;
    let Some(c) = set.class(class as usize) else {
        return Ok(0);
    };
    for s in set.pool_indices(set.class_word(class, 9), set.class_word(class, 10)) {
        memo.ty(symbols, s)?;
    }
    let outer = set.class_word(class, 5);
    if outer != NONE {
        memo.ty(symbols, outer)?;
    }
    for f in c.fields() {
        if let Some(slot) = is_name.get_mut(f.name_index() as usize) {
            *slot = true;
        }
    }
    for m in c.methods() {
        if let Some(slot) = is_name.get_mut(m.name_index() as usize) {
            *slot = true;
        }
        let i = m.index() as u32;
        for s in set.pool_indices(set.method_word(i, 4), set.method_word(i, 5)) {
            memo.ty(symbols, s)?;
        }
    }
    let mut failed = None;
    let mut visit = |r: ValueRef| {
        if failed.is_some() {
            return;
        }
        let done = match r {
            ValueRef::String(s) => memo.string(symbols, s).map(drop),
            // A class literal may name a primitive or an array; every
            // well-formed descriptor becomes a type.
            ValueRef::Class(s) => memo.ty(symbols, s).map(drop),
            ValueRef::Enum(t, n) => (|| {
                if let (Some(t), Some(n)) = (memo.ty(symbols, t)?, memo.string(symbols, n)?) {
                    symbols.intern_field(t, n, t)?;
                }
                Ok(())
            })(),
        };
        if let Err(e) = done {
            failed = Some(e);
        }
    };
    let offsets = c
        .fields()
        .map(|f| f.constant_offset())
        .chain(c.methods().map(|m| m.default_offset()));
    let mut walks = 0;
    for off in offsets {
        if off != NONE && walked.insert(off) {
            set.visit_value(off, &mut visit);
            walks += 1;
        }
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(walks),
    }
}

impl Program<'_> {
    /// The framework class set joined to the program by
    /// [`set_framework`](Self::set_framework), if any.
    #[must_use]
    pub fn framework(&self) -> Option<&ClassSet> {
        self.framework
    }

    /// Whether `ty` is a framework class: a class of the framework set that
    /// no DEX entry defines. `false` before [`finish`](Self::finish).
    #[must_use]
    pub fn is_framework(&self, ty: TypeId) -> bool {
        self.fw.of(ty).is_some()
    }

    /// The set class behind framework class `fw`.
    pub(crate) fn fw_set_class(&self, fw: u32) -> Option<SetClass<'_>> {
        self.framework?.class(self.fw.get(fw)?.set_class as usize)
    }

    /// The set class of framework type `ty`.
    pub(crate) fn fw_class_of(&self, ty: TypeId) -> Option<SetClass<'_>> {
        self.fw_set_class(self.fw.of(ty)?)
    }

    /// The method (`name`, `proto`) that framework class `fw` declares: its
    /// index in the set's method table.
    pub(crate) fn fw_method(&self, fw: u32, name: StringId, proto: ProtoId) -> Option<u32> {
        let set = self.framework?;
        let n = self.fw.set_name(name)?;
        let c = self.fw_set_class(fw)?;
        c.methods_named_index(n)
            .find(|&m| proto_matches(&self.symbols, proto, SetMethod::at(set, m).descriptor()))
    }

    /// The field (`name`, `fty`) that framework class `fw` declares: its
    /// index in the set's field table.
    pub(crate) fn fw_field(&self, fw: u32, name: StringId, fty: TypeId) -> Option<u32> {
        let n = self.fw.set_name(name)?;
        let c = self.fw_set_class(fw)?;
        let desc = self
            .symbols
            .get_type_string(fty)
            .map(|s| self.symbols.string(s))?;
        c.fields()
            .find(|f| f.name_index() == n && f.descriptor() == desc)
            .map(|f| f.index() as u32)
    }

    /// Field `f` of the set's field table.
    pub(crate) fn set_field(&self, f: u32) -> Option<SetField<'_>> {
        let set = self.framework?;
        (f < set.field_count() as u32).then(|| SetField::at(set, f))
    }

    /// Method `m` of the set's method table.
    pub(crate) fn set_method(&self, m: u32) -> Option<SetMethod<'_>> {
        let set = self.framework?;
        (m < set.method_count() as u32).then(|| SetMethod::at(set, m))
    }

    /// The access flags of method `m` of the set, constructors marked.
    pub(crate) fn set_method_access(&self, m: u32) -> AccessFlags {
        self.set_method(m)
            .map_or(AccessFlags(0), |m| method_access(&m))
    }
}

#[cfg(test)]
#[path = "framework_tests.rs"]
mod tests;
