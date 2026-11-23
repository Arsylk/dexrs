//! Lookups of a unit's classes and members by id in constant time.
//!
//! [`UnitAst::class`], [`UnitAst::method`], [`UnitAst::field`] and their `_mut` forms scan
//! every class and member of the unit, so a pass that looks up every call target or field
//! access of a large unit that way costs (lookups x members). [`UnitAstIndex`]
//! ([`UnitAst::index`]) answers the same questions from hash tables built once, in time
//! linear in the unit, while the unit is borrowed immutably. [`UnitSlots`] holds the same
//! positions without borrowing the unit, for passes that edit it: its lookups take the
//! unit, `&mut` included, check that the recorded position still holds the id, and scan
//! when it does not.
//!
//! The index is not a field of [`UnitAst`]: other crates build units with struct literals
//! (`UnitAst { top, classes }`), and the unit's `classes` and `members` are public vectors
//! that passes edit directly, which no cache inside the unit could observe.

use std::collections::HashMap;

use dexrs_model::{ClassId, FieldId, MethodId, TypeId};

use crate::unit::{ClassAst, FieldAst, MemberAst, MethodAst, UnitAst};

/// The positions of a unit's classes (in [`UnitAst::classes`]) and of their fields and
/// methods (class position, position in [`ClassAst::members`]), by id. It owns its data,
/// so it outlives a mutable borrow of the unit it was built from.
///
/// Lookups answer as the scans of [`UnitAst`] do, the first class or member in unit order
/// when an id repeats, as of when the slots were built ([`new`](Self::new),
/// [`reindex`](Self::reindex)). A lookup whose recorded position no longer holds the id
/// (the unit's classes or members moved since) falls back to the scan, so it is never
/// wrong; an id added to the unit since is not found until the slots are rebuilt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitSlots {
    classes: HashMap<ClassId, u32>,
    types: HashMap<TypeId, u32>,
    methods: HashMap<MethodId, (u32, u32)>,
    fields: HashMap<FieldId, (u32, u32)>,
}

/// A position as an index, `None` past the address space.
fn at(p: u32) -> Option<usize> {
    usize::try_from(p).ok()
}

impl UnitSlots {
    /// The positions of every class, method and field of `unit`, in time linear in its
    /// size.
    #[must_use]
    pub fn new(unit: &UnitAst) -> Self {
        let mut s = Self::default();
        s.reindex(unit);
        s
    }

    /// Records the positions of `unit` again, after classes or members were added,
    /// removed or reordered, reusing the tables' memory.
    pub fn reindex(&mut self, unit: &UnitAst) {
        self.classes.clear();
        self.types.clear();
        self.methods.clear();
        self.fields.clear();
        self.classes.reserve(unit.classes.len());
        self.types.reserve(unit.classes.len());
        for (ci, c) in unit.classes.iter().enumerate() {
            let Ok(ci) = u32::try_from(ci) else {
                break;
            };
            self.classes.entry(c.id).or_insert(ci);
            self.types.entry(c.ty).or_insert(ci);
            for (mi, m) in c.members.iter().enumerate() {
                let Ok(mi) = u32::try_from(mi) else {
                    break;
                };
                match m {
                    MemberAst::Method(x) => {
                        self.methods.entry(x.id).or_insert((ci, mi));
                    }
                    MemberAst::Field(x) => {
                        self.fields.entry(x.id).or_insert((ci, mi));
                    }
                    MemberAst::Class(_) | MemberAst::Synth(_) => {}
                }
            }
        }
    }

    /// The position of class `id` in [`UnitAst::classes`].
    #[must_use]
    pub fn class_pos(&self, id: ClassId) -> Option<usize> {
        self.classes.get(&id).copied().and_then(at)
    }

    /// The position of the first class whose type is `ty`.
    #[must_use]
    pub fn type_pos(&self, ty: TypeId) -> Option<usize> {
        self.types.get(&ty).copied().and_then(at)
    }

    /// The positions of method `id`: its class's in [`UnitAst::classes`] and its own in
    /// that class's [`members`](ClassAst::members).
    #[must_use]
    pub fn method_pos(&self, id: MethodId) -> Option<(usize, usize)> {
        let (c, m) = self.methods.get(&id).copied()?;
        Some((at(c)?, at(m)?))
    }

    /// The positions of field `id`, as [`method_pos`](Self::method_pos) gives a method's.
    #[must_use]
    pub fn field_pos(&self, id: FieldId) -> Option<(usize, usize)> {
        let (c, f) = self.fields.get(&id).copied()?;
        Some((at(c)?, at(f)?))
    }

    /// The class `id` of `unit`.
    #[must_use]
    pub fn class<'u>(&self, unit: &'u UnitAst, id: ClassId) -> Option<&'u ClassAst> {
        let p = self.class_pos(id)?;
        match unit.classes.get(p) {
            Some(c) if c.id == id => Some(c),
            _ => unit.class(id),
        }
    }

    /// The class `id` of `unit` mutably.
    pub fn class_mut<'u>(&self, unit: &'u mut UnitAst, id: ClassId) -> Option<&'u mut ClassAst> {
        let p = self.class_pos(id)?;
        if unit.classes.get(p).is_some_and(|c| c.id == id) {
            return unit.classes.get_mut(p);
        }
        unit.class_mut(id)
    }

    /// The first class of `unit` whose type is `ty`.
    #[must_use]
    pub fn class_of_type<'u>(&self, unit: &'u UnitAst, ty: TypeId) -> Option<&'u ClassAst> {
        let p = self.type_pos(ty)?;
        match unit.classes.get(p) {
            Some(c) if c.ty == ty => Some(c),
            _ => unit.classes.iter().find(|c| c.ty == ty),
        }
    }

    /// The method `id` of `unit` and the class that holds it.
    #[must_use]
    pub fn method<'u>(
        &self,
        unit: &'u UnitAst,
        id: MethodId,
    ) -> Option<(&'u ClassAst, &'u MethodAst)> {
        let (cp, mp) = self.method_pos(id)?;
        if let Some(c) = unit.classes.get(cp) {
            if let Some(MemberAst::Method(m)) = c.members.get(mp) {
                if m.id == id {
                    return Some((c, m));
                }
            }
        }
        unit.method(id)
    }

    /// The method `id` of `unit` mutably.
    pub fn method_mut<'u>(&self, unit: &'u mut UnitAst, id: MethodId) -> Option<&'u mut MethodAst> {
        let (cp, mp) = self.method_pos(id)?;
        let here = unit
            .classes
            .get(cp)
            .and_then(|c| c.members.get(mp))
            .is_some_and(|m| matches!(m, MemberAst::Method(x) if x.id == id));
        if here {
            return match unit.classes.get_mut(cp)?.members.get_mut(mp)? {
                MemberAst::Method(m) => Some(m),
                _ => None,
            };
        }
        unit.method_mut(id)
    }

    /// The field `id` of `unit` and the class that holds it.
    #[must_use]
    pub fn field<'u>(
        &self,
        unit: &'u UnitAst,
        id: FieldId,
    ) -> Option<(&'u ClassAst, &'u FieldAst)> {
        let (cp, fp) = self.field_pos(id)?;
        if let Some(c) = unit.classes.get(cp) {
            if let Some(MemberAst::Field(f)) = c.members.get(fp) {
                if f.id == id {
                    return Some((c, f));
                }
            }
        }
        unit.field(id)
    }

    /// The field `id` of `unit` mutably.
    pub fn field_mut<'u>(&self, unit: &'u mut UnitAst, id: FieldId) -> Option<&'u mut FieldAst> {
        let (cp, fp) = self.field_pos(id)?;
        let here = unit
            .classes
            .get(cp)
            .and_then(|c| c.members.get(fp))
            .is_some_and(|m| matches!(m, MemberAst::Field(x) if x.id == id));
        if here {
            return match unit.classes.get_mut(cp)?.members.get_mut(fp)? {
                MemberAst::Field(f) => Some(f),
                _ => None,
            };
        }
        unit.field_mut(id)
    }
}

/// A unit with its classes and members by id ([`UnitAst::index`]): the lookups of
/// [`UnitAst`] in constant time, for callers that hold the unit immutably across many of
/// them. It borrows the unit, so it always describes the unit as it is.
#[derive(Clone, Debug)]
pub struct UnitAstIndex<'u> {
    unit: &'u UnitAst,
    slots: UnitSlots,
}

impl<'u> UnitAstIndex<'u> {
    /// Indexes `unit`, in time linear in its size.
    #[must_use]
    pub fn new(unit: &'u UnitAst) -> Self {
        Self {
            unit,
            slots: UnitSlots::new(unit),
        }
    }

    /// The unit indexed.
    #[must_use]
    pub const fn unit(&self) -> &'u UnitAst {
        self.unit
    }

    /// The positions, for use after the borrow of the unit ends.
    #[must_use]
    pub fn into_slots(self) -> UnitSlots {
        self.slots
    }

    /// The class `id`.
    #[must_use]
    pub fn class(&self, id: ClassId) -> Option<&'u ClassAst> {
        self.slots.class(self.unit, id)
    }

    /// The first class whose type is `ty`.
    #[must_use]
    pub fn class_of_type(&self, ty: TypeId) -> Option<&'u ClassAst> {
        self.slots.class_of_type(self.unit, ty)
    }

    /// The top-level class.
    #[must_use]
    pub fn top_class(&self) -> Option<&'u ClassAst> {
        self.class(self.unit.top)
    }

    /// The method `id` and the class that holds it.
    #[must_use]
    pub fn method(&self, id: MethodId) -> Option<(&'u ClassAst, &'u MethodAst)> {
        self.slots.method(self.unit, id)
    }

    /// The field `id` and the class that holds it.
    #[must_use]
    pub fn field(&self, id: FieldId) -> Option<(&'u ClassAst, &'u FieldAst)> {
        self.slots.field(self.unit, id)
    }
}

#[cfg(test)]
mod tests {
    use dexrs_model::AccessFlags;

    use super::*;
    use crate::ty::JType;
    use crate::unit::MethodKind;

    fn method(id: u32) -> MemberAst {
        MemberAst::Method(MethodAst::new(
            MethodId(id),
            MethodKind::Static,
            AccessFlags::STATIC,
            JType::VOID,
        ))
    }

    fn field(id: u32) -> MemberAst {
        MemberAst::Field(FieldAst::new(FieldId(id), AccessFlags::STATIC, JType::INT))
    }

    /// Three classes; class 1 repeats method 1 and field 5 of class 0, and class 2 repeats
    /// class 0's type and id.
    fn unit() -> UnitAst {
        let mut a = ClassAst::new(ClassId(0), TypeId(10), AccessFlags::PUBLIC);
        let mut b = ClassAst::new(ClassId(1), TypeId(11), AccessFlags::PUBLIC);
        let mut c = ClassAst::new(ClassId(0), TypeId(10), AccessFlags::PUBLIC);
        a.members = vec![method(3), field(5), MemberAst::Class(ClassId(1)), method(1)];
        b.members = vec![field(4), method(1), method(2), field(5)];
        c.members = vec![method(6), field(7)];
        UnitAst {
            top: ClassId(1),
            classes: vec![a, b, c],
            kotlin: None,
        }
    }

    fn ids<'a>(r: Option<(&'a ClassAst, &'a MethodAst)>) -> Option<(ClassId, TypeId, MethodId)> {
        r.map(|(c, m)| (c.id, c.ty, m.id))
    }

    fn fids<'a>(r: Option<(&'a ClassAst, &'a FieldAst)>) -> Option<(ClassId, TypeId, FieldId)> {
        r.map(|(c, f)| (c.id, c.ty, f.id))
    }

    #[test]
    fn lookups_agree_with_the_scans() {
        let u = unit();
        let idx = u.index();
        for id in 0..4 {
            let id = ClassId(id);
            assert_eq!(
                idx.class(id).map(|c| c.ty),
                u.class(id).map(|c| c.ty),
                "{id}"
            );
        }
        for ty in 9..13 {
            let ty = TypeId(ty);
            assert_eq!(
                idx.class_of_type(ty).map(|c| (c.id, c.members.len())),
                u.classes
                    .iter()
                    .find(|c| c.ty == ty)
                    .map(|c| (c.id, c.members.len())),
            );
        }
        for m in 0..9 {
            assert_eq!(
                ids(idx.method(MethodId(m))),
                ids(u.method(MethodId(m))),
                "m{m}"
            );
        }
        for f in 0..9 {
            assert_eq!(
                fids(idx.field(FieldId(f))),
                fids(u.field(FieldId(f))),
                "f{f}"
            );
        }
        // Repeated ids: the first class and member in unit order.
        assert_eq!(
            ids(idx.method(MethodId(1))),
            Some((ClassId(0), TypeId(10), MethodId(1)))
        );
        assert_eq!(
            fids(idx.field(FieldId(5))),
            Some((ClassId(0), TypeId(10), FieldId(5)))
        );
        assert_eq!(idx.class(ClassId(0)).map(|c| c.members.len()), Some(4));
        assert_eq!(idx.top_class().map(|c| c.id), Some(ClassId(1)));
        // Misses.
        assert!(idx.method(MethodId(99)).is_none());
        assert!(idx.class(ClassId(99)).is_none());
        let slots = idx.into_slots();
        assert_eq!(slots.method_pos(MethodId(2)), Some((1, 2)));
        assert_eq!(slots.field_pos(FieldId(4)), Some((1, 0)));
        assert_eq!(slots.class_pos(ClassId(1)), Some(1));
        assert_eq!(slots.type_pos(TypeId(10)), Some(0));
        assert_eq!(slots.method_pos(MethodId(99)), None);
    }

    #[test]
    fn slots_survive_mutation_and_fall_back_when_stale() {
        let mut u = unit();
        let mut slots = UnitSlots::new(&u);
        // Mutation through the slots.
        slots.method_mut(&mut u, MethodId(2)).unwrap().compact = true;
        assert!(u.method(MethodId(2)).unwrap().1.compact);
        slots.field_mut(&mut u, FieldId(4)).unwrap().access = AccessFlags::FINAL;
        assert_eq!(u.field(FieldId(4)).unwrap().1.access, AccessFlags::FINAL);
        slots.class_mut(&mut u, ClassId(1)).unwrap().non_sealed = true;
        assert!(u.class(ClassId(1)).unwrap().non_sealed);
        // Members moved: the recorded positions are stale and the lookups scan.
        u.classes.swap(0, 1);
        if let Some(c) = u.classes.get_mut(0) {
            c.members.reverse();
        }
        assert_eq!(slots.class(&u, ClassId(1)).map(|c| c.ty), Some(TypeId(11)));
        assert_eq!(
            ids(slots.method(&u, MethodId(2))),
            Some((ClassId(1), TypeId(11), MethodId(2)))
        );
        assert_eq!(
            fids(slots.field(&u, FieldId(5))),
            fids(u.field(FieldId(5))),
            "a stale position answers as the scan"
        );
        assert_eq!(
            slots.class_of_type(&u, TypeId(10)).map(|c| c.members.len()),
            Some(4)
        );
        assert!(slots.method_mut(&mut u, MethodId(3)).is_some());
        assert!(slots.field_mut(&mut u, FieldId(7)).is_some());
        assert!(slots.class_mut(&mut u, ClassId(0)).is_some());
        // An id added since is found after reindexing.
        if let Some(c) = u.classes.get_mut(2) {
            c.members.push(method(8));
        }
        assert!(slots.method(&u, MethodId(8)).is_none());
        slots.reindex(&u);
        assert_eq!(slots.method_pos(MethodId(8)), Some((2, 2)));
        assert_eq!(slots, UnitSlots::new(&u));
    }
}
