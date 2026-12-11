//! [`UnitIndex`]: the classes and members of a unit by id, so that the typing rules find a
//! declaration in logarithmic time rather than by scanning the unit.
//!
//! `UnitAst::class`, `UnitAst::method` and `UnitAst::field` scan every class and member, so
//! typing every member access of a large class that way costs accesses times members. An
//! index is built once per unit ([`UnitIndex::new`]) and handed to every scope of the unit
//! ([`Scope::with_index`](crate::Scope::with_index)). A typing query whose scope has none
//! scans for its first few lookups and then builds its own for the rest of the query.

use std::cell::{Cell, OnceCell};
use std::fmt;

use dexrs_ast::{ClassAst, FieldAst, MemberAst, MethodAst, UnitAst};
use dexrs_model::{FieldId, MethodId, TypeId};

/// Borrow-free sorted lookup tables for one unit's classes, methods and fields.
///
/// Built once per pass run so that a pass can temporarily move a method's body out of the
/// unit without rebuilding the index.
#[derive(Clone, Debug)]
pub(crate) struct UnitIndexTable {
    /// Each class type with the position of its first class, by type.
    classes: Vec<(TypeId, u32)>,
    /// Each method with the positions of its class and member, by id.
    methods: Vec<(MethodId, u32, u32)>,
    /// Each field with the positions of its class and member, by id.
    fields: Vec<(FieldId, u32, u32)>,
}

/// Sorts `v` by key, keeping the entry that comes first in unit order for a repeated key.
fn sort_first<K: Ord + Copy, P: Ord + Copy>(v: &mut Vec<(K, P)>) {
    v.sort_unstable();
    v.dedup_by_key(|e| e.0);
}

/// Sorts `v` by `(key, class_idx, member_idx)`, keeping the first entry in unit order.
fn sort_first_members<K: Ord + Copy>(v: &mut Vec<(K, u32, u32)>) {
    v.sort_unstable();
    v.dedup_by_key(|e| e.0);
}

impl UnitIndexTable {
    /// Indexes the classes, fields and methods of `unit`, in time linear in its size.
    #[must_use]
    pub(crate) fn new(unit: &UnitAst) -> Self {
        let mut classes = Vec::with_capacity(unit.classes.len());
        let total_members: usize = unit.classes.iter().map(|c| c.members.len()).sum();
        let mut methods = Vec::with_capacity(total_members);
        let mut fields = Vec::with_capacity(total_members / 4);
        for (ci, c) in unit.classes.iter().enumerate() {
            let Ok(ci) = u32::try_from(ci) else {
                break;
            };
            classes.push((c.ty, ci));
            for (mi, m) in c.members.iter().enumerate() {
                let Ok(mi) = u32::try_from(mi) else {
                    break;
                };
                match m {
                    MemberAst::Method(x) => methods.push((x.id, ci, mi)),
                    MemberAst::Field(x) => fields.push((x.id, ci, mi)),
                    MemberAst::Synth(_) | MemberAst::Class(_) => {}
                }
            }
        }
        sort_first(&mut classes);
        sort_first_members(&mut methods);
        sort_first_members(&mut fields);
        Self {
            classes,
            methods,
            fields,
        }
    }
}

#[derive(Clone)]
enum IndexTable<'u> {
    Owned(UnitIndexTable),
    Borrowed(&'u UnitIndexTable),
}

impl IndexTable<'_> {
    #[inline]
    const fn as_table(&self) -> &UnitIndexTable {
        match self {
            Self::Owned(t) => t,
            Self::Borrowed(t) => t,
        }
    }
}

/// The classes and members of one unit by id. It borrows the unit, so it always describes
/// the unit as it is.
///
/// Lookups answer as `UnitAst::class` (by type), `UnitAst::method` and `UnitAst::field` do,
/// the first class and member in unit order when an id repeats.
#[derive(Clone)]
pub struct UnitIndex<'u> {
    unit: &'u UnitAst,
    table: IndexTable<'u>,
}

impl fmt::Debug for UnitIndex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let table = self.table.as_table();
        f.debug_struct("UnitIndex")
            .field("top", &self.unit.top)
            .field("classes", &table.classes.len())
            .field("methods", &table.methods.len())
            .field("fields", &table.fields.len())
            .finish()
    }
}

impl<'u> UnitIndex<'u> {
    /// Indexes the classes, fields and methods of `unit`, in time linear in its size.
    #[must_use]
    pub fn new(unit: &'u UnitAst) -> Self {
        Self {
            unit,
            table: IndexTable::Owned(UnitIndexTable::new(unit)),
        }
    }

    /// Pairs a pre-built [`UnitIndexTable`] with `unit` in O(1) without allocating.
    #[must_use]
    pub(crate) const fn from_table(unit: &'u UnitAst, table: &'u UnitIndexTable) -> Self {
        Self {
            unit,
            table: IndexTable::Borrowed(table),
        }
    }

    /// The unit indexed.
    #[must_use]
    pub const fn unit(&self) -> &'u UnitAst {
        self.unit
    }

    /// The first class of the unit whose type is `ty`.
    #[must_use]
    pub fn class(&self, ty: TypeId) -> Option<&'u ClassAst> {
        let unit: &'u UnitAst = self.unit;
        let table = self.table.as_table();
        let i = table.classes.binary_search_by_key(&ty, |e| e.0).ok()?;
        let (_, ci) = table.classes.get(i)?;
        unit.classes.get(usize::try_from(*ci).ok()?)
    }

    /// Method `m` and the class that holds it.
    #[must_use]
    pub fn method(&self, m: MethodId) -> Option<(&'u ClassAst, &'u MethodAst)> {
        let unit: &'u UnitAst = self.unit;
        let table = self.table.as_table();
        let i = table.methods.binary_search_by_key(&m, |e| e.0).ok()?;
        let (_, ci, mi) = table.methods.get(i)?;
        let c = unit.classes.get(usize::try_from(*ci).ok()?)?;
        match c.members.get(usize::try_from(*mi).ok()?)? {
            MemberAst::Method(x) => Some((c, x)),
            _ => None,
        }
    }

    /// Field `f` and the class that holds it.
    #[must_use]
    pub fn field(&self, f: FieldId) -> Option<(&'u ClassAst, &'u FieldAst)> {
        let unit: &'u UnitAst = self.unit;
        let table = self.table.as_table();
        let i = table.fields.binary_search_by_key(&f, |e| e.0).ok()?;
        let (_, ci, mi) = table.fields.get(i)?;
        let c = unit.classes.get(usize::try_from(*ci).ok()?)?;
        match c.members.get(usize::try_from(*mi).ok()?)? {
            MemberAst::Field(x) => Some((c, x)),
            _ => None,
        }
    }
}

/// How many lookups one typing query makes by scanning before it builds its own index.
const SCANS: u32 = 16;

/// The lookups of one typing query: through the scope's index when it has one for the
/// scope's unit, else by scanning for the first [`SCANS`] lookups and then through an
/// index of the query's own.
pub(crate) struct Lookup<'a> {
    unit: Option<&'a UnitAst>,
    shared: Option<&'a UnitIndex<'a>>,
    own: OnceCell<UnitIndex<'a>>,
    scans: Cell<u32>,
}

impl<'a> Lookup<'a> {
    pub(crate) fn new(unit: Option<&'a UnitAst>, shared: Option<&'a UnitIndex<'a>>) -> Self {
        let shared = match (unit, shared) {
            (Some(u), Some(i)) if std::ptr::eq(u, i.unit()) => Some(i),
            _ => None,
        };
        Self {
            unit,
            shared,
            own: OnceCell::new(),
            scans: Cell::new(0),
        }
    }

    /// The index to use, `None` to scan.
    fn index(&self) -> Option<&UnitIndex<'a>> {
        if let Some(i) = self.shared {
            return Some(i);
        }
        if let Some(i) = self.own.get() {
            return Some(i);
        }
        let unit = self.unit?;
        let n = self.scans.get();
        if n < SCANS {
            self.scans.set(n + 1);
            return None;
        }
        Some(self.own.get_or_init(|| UnitIndex::new(unit)))
    }

    pub(crate) fn class(&self, ty: TypeId) -> Option<&'a ClassAst> {
        let unit = self.unit?;
        match self.index() {
            Some(i) => i.class(ty),
            None => unit.classes.iter().find(|c| c.ty == ty),
        }
    }

    pub(crate) fn method(&self, m: MethodId) -> Option<(&'a ClassAst, &'a MethodAst)> {
        let unit = self.unit?;
        match self.index() {
            Some(i) => i.method(m),
            None => unit.method(m),
        }
    }

    pub(crate) fn field(&self, f: FieldId) -> Option<(&'a ClassAst, &'a FieldAst)> {
        let unit = self.unit?;
        match self.index() {
            Some(i) => i.field(f),
            None => unit.field(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use dexrs_ast::{JType, MethodKind};
    use dexrs_model::{AccessFlags, ClassId};

    use super::*;

    fn unit() -> UnitAst {
        let mut a = ClassAst::new(ClassId(0), TypeId(10), AccessFlags::PUBLIC);
        let mut b = ClassAst::new(ClassId(1), TypeId(11), AccessFlags::PUBLIC);
        let method = |id| {
            MemberAst::Method(MethodAst::new(
                MethodId(id),
                MethodKind::Static,
                AccessFlags::STATIC,
                JType::VOID,
            ))
        };
        let field =
            |id| MemberAst::Field(FieldAst::new(FieldId(id), AccessFlags::STATIC, JType::INT));
        a.members = vec![method(3), field(5), method(1)];
        // A repeated id: the first class in unit order wins, as the scans answer.
        b.members = vec![field(4), method(1), method(2)];
        UnitAst::new(ClassId(0), vec![a, b])
    }

    #[test]
    fn lookups_agree_with_the_scans() {
        let u = unit();
        let idx = UnitIndex::new(&u);
        for ty in [TypeId(10), TypeId(11), TypeId(12)] {
            assert_eq!(
                idx.class(ty).map(|c| c.id),
                u.classes.iter().find(|c| c.ty == ty).map(|c| c.id)
            );
        }
        for m in 0..5 {
            assert_eq!(
                idx.method(MethodId(m)).map(|(c, x)| (c.id, x.id)),
                u.method(MethodId(m)).map(|(c, x)| (c.id, x.id)),
                "method {m}"
            );
        }
        for f in 0..7 {
            assert_eq!(
                idx.field(FieldId(f)).map(|(c, x)| (c.id, x.id)),
                u.field(FieldId(f)).map(|(c, x)| (c.id, x.id)),
                "field {f}"
            );
        }
        assert_eq!(idx.method(MethodId(1)).map(|(c, _)| c.id), Some(ClassId(0)));
        // A query without a shared index scans first, then builds its own.
        let l = Lookup::new(Some(&u), None);
        for _ in 0..(SCANS + 4) {
            assert_eq!(l.method(MethodId(2)).map(|(c, _)| c.id), Some(ClassId(1)));
        }
        assert!(l.own.get().is_some());
        // An index of another unit is not used.
        let other = unit();
        let l = Lookup::new(Some(&other), Some(&idx));
        assert!(l.shared.is_none());
        // A borrowed table pairs with the unit with identical answers.
        let table = UnitIndexTable::new(&u);
        let borrowed = UnitIndex::from_table(&u, &table);
        for ty in [TypeId(10), TypeId(11), TypeId(12)] {
            assert_eq!(
                borrowed.class(ty).map(|c| c.id),
                idx.class(ty).map(|c| c.id)
            );
        }
        for m in 0..5 {
            assert_eq!(
                borrowed.method(MethodId(m)).map(|(c, x)| (c.id, x.id)),
                idx.method(MethodId(m)).map(|(c, x)| (c.id, x.id))
            );
        }
        for f in 0..7 {
            assert_eq!(
                borrowed.field(FieldId(f)).map(|(c, x)| (c.id, x.id)),
                idx.field(FieldId(f)).map(|(c, x)| (c.id, x.id))
            );
        }
    }
}
