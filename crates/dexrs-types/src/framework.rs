//! JVM method resolution over the class set, for the framework methods an `Extern` call
//! names without a `MethodId` (`docs/DEOBF.md` §2.1, `docs/IR.md` §1).

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use dexrs_model::{AccessFlags, MethodDecl, Program, Subtype, TypeId};

/// How many classes and interfaces one resolution visits or queues at most.
const MAX_RESOLVE_WALK: usize = 512;

/// How many entries of interface lists one resolution reads at most: an entry already
/// queued costs a lookup however often the lists repeat it.
const MAX_RESOLVE_ENTRIES: usize = 64 * MAX_RESOLVE_WALK;

/// The framework declaration that a call of `name` with `descriptor` on class `ty`
/// reaches by JVM method resolution (JVMS §5.4.3.3), with the class that declares it.
///
/// The walk visits `ty` and its superclass chain, then the superinterfaces of all of them
/// breadth first in the order the classes list them. On the chain the first class that
/// declares the method wins. Among the superinterfaces, the maximally specific
/// declarations (those no other found declaration's interface extends) decide: the one
/// that is not abstract when exactly one is not, else the first found; private and static
/// interface methods are not inherited and do not count. Only class-set classes declare
/// anything here ([`Program::framework_methods`]); a class a DEX entry defines is passed
/// through, since its methods have ids. `None` when nothing declares the method, or when
/// the walk would visit or queue more than 512 classes or read more than 32,768 entries
/// of interface lists (a hostile hierarchy): each class is visited and queued once, so a
/// cyclic hierarchy ends without reaching the bound.
///
/// This stands in for `Program::resolve_framework_method` of `docs/DEOBF.md` §2.1, which
/// `dexrs-model` does not have yet; the two are meant to answer alike.
#[must_use]
pub fn resolve_framework_method(
    program: &Program<'_>,
    ty: TypeId,
    name: &str,
    descriptor: &str,
) -> Option<(TypeId, MethodDecl)> {
    let h = ProgramHierarchy {
        program,
        name,
        descriptor,
    };
    resolve(&h, ty).0
}

/// What the walk reads of the program, so that it can be tested over made-up hierarchies.
trait Hierarchy {
    /// The framework declaration of the method being resolved on class `c`, if any.
    fn declared(&self, c: TypeId) -> Option<MethodDecl>;
    /// The superclass and the listed interfaces of class `c`; `None` when nothing defines
    /// it.
    fn supertypes(&self, c: TypeId) -> Option<(Option<TypeId>, Arc<[TypeId]>)>;
    /// Whether `sub` is known to be a subtype of `sup`.
    fn is_subtype(&self, sub: TypeId, sup: TypeId) -> bool;
}

/// The program, resolving one method.
struct ProgramHierarchy<'a, 'p> {
    program: &'a Program<'p>,
    name: &'a str,
    descriptor: &'a str,
}

impl Hierarchy for ProgramHierarchy<'_, '_> {
    fn declared(&self, c: TypeId) -> Option<MethodDecl> {
        self.program
            .framework_methods(c, self.name)
            .into_iter()
            .find(|m| &*m.descriptor == self.descriptor)
            .map(|m| m.decl)
    }

    fn supertypes(&self, c: TypeId) -> Option<(Option<TypeId>, Arc<[TypeId]>)> {
        // A DEX class's list is shared, not copied (a hostile file makes it long); a
        // framework class's comes from its declaration.
        if let Some(def) = self.program.class(c) {
            return Some((def.superclass, Arc::clone(&def.interfaces)));
        }
        let d = self.program.class_decl(c)?;
        Some((d.superclass, Arc::from(d.interfaces)))
    }

    fn is_subtype(&self, sub: TypeId, sup: TypeId) -> bool {
        self.program.is_subtype(sub, sup) == Subtype::Yes
    }
}

/// What one walk cost: classes visited ([`Hierarchy::supertypes`] calls), interfaces
/// queued at most at once, and interface-list entries read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WalkCost {
    visited: usize,
    queued: usize,
    entries: usize,
}

/// [`resolve_framework_method`] over `h`, with what the walk cost.
fn resolve(h: &impl Hierarchy, ty: TypeId) -> (Option<(TypeId, MethodDecl)>, WalkCost) {
    let mut cost = WalkCost::default();
    let found = match walk(h, ty, &mut cost) {
        None => return (None, cost),
        Some(Walked::OnChain(c, decl)) => return (Some((c, decl)), cost),
        Some(Walked::Interfaces(found)) => found,
    };
    let maximal: Vec<usize> = (0..found.len())
        .filter(|&a| {
            found.iter().enumerate().all(|(b, (other, _))| {
                b == a
                    || found
                        .get(a)
                        .is_none_or(|(this, _)| other == this || !h.is_subtype(*other, *this))
            })
        })
        .collect();
    let concrete: Vec<usize> = maximal
        .iter()
        .copied()
        .filter(|&a| {
            found
                .get(a)
                .is_some_and(|(_, d)| !d.access.contains(AccessFlags::ABSTRACT))
        })
        .collect();
    let pick = match concrete.as_slice() {
        [one] => *one,
        _ => 0,
    };
    (found.into_iter().nth(pick), cost)
}

/// Where the walk found declarations.
enum Walked {
    /// The first class of the superclass chain that declares the method.
    OnChain(TypeId, MethodDecl),
    /// The inherited declarations of the superinterfaces, in the order found.
    Interfaces(Vec<(TypeId, MethodDecl)>),
}

/// The superclass chain of `ty`, then its superinterfaces breadth first; `None` past the
/// bounds.
fn walk(h: &impl Hierarchy, ty: TypeId, cost: &mut WalkCost) -> Option<Walked> {
    // The class and its superclass chain, each class read once.
    let mut chain: BTreeSet<TypeId> = BTreeSet::new();
    let mut lists: Vec<Arc<[TypeId]>> = Vec::new();
    let mut cur = Some(ty);
    while let Some(c) = cur {
        if !chain.insert(c) {
            break;
        }
        if chain.len() > MAX_RESOLVE_WALK {
            return None;
        }
        if let Some(decl) = h.declared(c) {
            return Some(Walked::OnChain(c, decl));
        }
        cost.visited += 1;
        let Some((superclass, interfaces)) = h.supertypes(c) else {
            break;
        };
        lists.push(interfaces);
        cur = superclass;
    }
    // Their superinterfaces, breadth first: each queued once, the queue bounded with the
    // classes seen.
    let mut queue = Queue {
        chain,
        queued: BTreeSet::new(),
        order: VecDeque::new(),
    };
    for list in &lists {
        queue.extend(list, cost)?;
    }
    let mut found: Vec<(TypeId, MethodDecl)> = Vec::new();
    while let Some(i) = queue.order.pop_front() {
        if let Some(decl) = h.declared(i) {
            let inherited = !decl.access.contains(AccessFlags::PRIVATE)
                && !decl.access.contains(AccessFlags::STATIC);
            if inherited {
                found.push((i, decl));
            }
        }
        cost.visited += 1;
        if let Some((_, interfaces)) = h.supertypes(i) {
            queue.extend(&interfaces, cost)?;
        }
    }
    Some(Walked::Interfaces(found))
}

/// The superinterfaces still to visit, and every class seen.
struct Queue {
    /// The superclass chain.
    chain: BTreeSet<TypeId>,
    /// Every interface ever queued.
    queued: BTreeSet<TypeId>,
    /// The interfaces to visit, in order.
    order: VecDeque<TypeId>,
}

impl Queue {
    /// Queues the interfaces of `list` not seen yet; `None` past the bounds.
    fn extend(&mut self, list: &[TypeId], cost: &mut WalkCost) -> Option<()> {
        for &i in list {
            cost.entries += 1;
            if cost.entries > MAX_RESOLVE_ENTRIES {
                return None;
            }
            if self.chain.contains(&i) || !self.queued.insert(i) {
                continue;
            }
            if self.chain.len() + self.queued.len() > MAX_RESOLVE_WALK {
                return None;
            }
            self.order.push_back(i);
            cost.queued = cost.queued.max(self.order.len());
        }
        Some(())
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests assert on hierarchies they built themselves"
)]
mod tests {
    use std::cell::Cell;
    use std::collections::BTreeMap;

    use super::*;

    /// A made-up hierarchy: classes by id with their superclass and interfaces, the
    /// classes declaring the method (abstract or not), and a count of the classes read.
    #[derive(Default)]
    struct Fake {
        classes: BTreeMap<u32, (Option<u32>, Arc<[TypeId]>)>,
        declares: BTreeMap<u32, bool>,
        reads: Cell<usize>,
    }

    impl Fake {
        fn class(&mut self, c: u32, superclass: Option<u32>, interfaces: &[u32]) {
            let list: Arc<[TypeId]> = interfaces.iter().map(|&i| TypeId(i)).collect();
            self.classes.insert(c, (superclass, list));
        }

        fn ancestors(&self, c: u32, out: &mut BTreeSet<u32>) {
            if let Some((s, list)) = self.classes.get(&c) {
                for x in s.iter().copied().chain(list.iter().map(|t| t.0)) {
                    if out.insert(x) {
                        self.ancestors(x, out);
                    }
                }
            }
        }
    }

    impl Hierarchy for Fake {
        fn declared(&self, c: TypeId) -> Option<MethodDecl> {
            let abstract_ = *self.declares.get(&c.0)?;
            Some(MethodDecl {
                access: if abstract_ {
                    AccessFlags::PUBLIC.with(AccessFlags::ABSTRACT)
                } else {
                    AccessFlags::PUBLIC
                },
                signature: None,
                throws: Box::default(),
                parameters: None,
                annotation_default: None,
            })
        }

        fn supertypes(&self, c: TypeId) -> Option<(Option<TypeId>, Arc<[TypeId]>)> {
            self.reads.set(self.reads.get() + 1);
            let (s, list) = self.classes.get(&c.0)?;
            Some((s.map(TypeId), Arc::clone(list)))
        }

        fn is_subtype(&self, sub: TypeId, sup: TypeId) -> bool {
            let mut out = BTreeSet::new();
            self.ancestors(sub.0, &mut out);
            out.contains(&sup.0)
        }
    }

    #[test]
    fn the_chain_wins_then_the_maximally_specific_concrete_interface_method() {
        // C -> B -> A; B declares the method: found on the chain.
        let mut f = Fake::default();
        f.class(1, Some(2), &[10]);
        f.class(2, Some(3), &[]);
        f.class(3, None, &[11]);
        f.declares.insert(2, false);
        assert_eq!(resolve(&f, TypeId(1)).0.map(|(c, _)| c), Some(TypeId(2)));
        // Nothing on the chain: I10 extends I12 (abstract), I11 (default) is unrelated, and
        // I12 is reached twice. The one concrete maximally specific declaration wins.
        f.declares.clear();
        f.class(10, None, &[12]);
        f.class(11, None, &[12]);
        f.class(12, None, &[]);
        f.declares.insert(12, true);
        f.declares.insert(11, false);
        let (got, cost) = resolve(&f, TypeId(1));
        assert_eq!(got.map(|(c, _)| c), Some(TypeId(11)));
        // Each class read once: C, B, A, I10, I11, I12.
        assert_eq!(cost.visited, 6);
        assert_eq!(
            f.reads.get(),
            6 + 1,
            "plus the first resolution's chain prefix"
        );
        // An interface that the maximally specific one extends does not count.
        f.declares.insert(10, true);
        assert_eq!(resolve(&f, TypeId(1)).0.map(|(c, _)| c), Some(TypeId(11)));
        // Two concrete maximal declarations: the first found.
        f.declares.insert(10, false);
        assert_eq!(resolve(&f, TypeId(1)).0.map(|(c, _)| c), Some(TypeId(10)));
        // Nothing declares it.
        f.declares.clear();
        assert_eq!(resolve(&f, TypeId(1)).0, None);
    }

    #[test]
    fn a_cyclic_hierarchy_ends() {
        let mut f = Fake::default();
        f.class(1, Some(2), &[10]);
        f.class(2, Some(1), &[10, 1]);
        f.class(10, None, &[11, 10]);
        f.class(11, None, &[10]);
        f.declares.insert(11, false);
        let (got, cost) = resolve(&f, TypeId(1));
        assert_eq!(got.map(|(c, _)| c), Some(TypeId(11)));
        assert_eq!(cost.visited, 4);
    }

    #[test]
    fn hostile_interface_lists_cost_bounded_work() {
        // A chain of 256 classes sharing one list of 65,000 distinct interfaces: the walk
        // gives up once 512 classes are seen or queued instead of queueing every list.
        let mut f = Fake::default();
        let list: Vec<u32> = (100_000..165_000).collect();
        for c in 0..256 {
            f.class(c, if c < 255 { Some(c + 1) } else { None }, &list);
        }
        let (got, cost) = resolve(&f, TypeId(0));
        assert_eq!(got, None);
        assert!(cost.queued <= MAX_RESOLVE_WALK, "{cost:?}");
        assert!(cost.entries <= MAX_RESOLVE_WALK, "{cost:?}");
        assert_eq!(cost.visited, 256, "each chain class read once");
        // The same list of 200 interfaces on 64 classes, each interface listing 20 of them
        // (within both bounds): each interface is queued and read once.
        let mut f = Fake::default();
        let list: Vec<u32> = (100_000..100_200).collect();
        for c in 0..64 {
            f.class(c, if c < 63 { Some(c + 1) } else { None }, &list);
        }
        for &i in &list {
            f.class(i, None, &list[..20]);
        }
        f.declares.insert(100_199, false);
        let (got, cost) = resolve(&f, TypeId(0));
        assert_eq!(got.map(|(c, _)| c), Some(TypeId(100_199)));
        assert_eq!(cost.visited, 64 + 200);
        assert_eq!(cost.queued, 200, "{cost:?}");
        assert_eq!(cost.entries, 64 * 200 + 200 * 20, "{cost:?}");
        // Lists that repeat what is queued more often than the entry bound allows.
        let mut f = Fake::default();
        let list: Vec<u32> = (100_000..100_200).collect();
        for c in 0..256 {
            f.class(c, if c < 255 { Some(c + 1) } else { None }, &list);
        }
        let many: Vec<u32> = (0..400).map(|k| 100_000 + k % 200).collect();
        for &i in &list {
            f.class(i, None, &many);
        }
        let (got, cost) = resolve(&f, TypeId(0));
        assert_eq!(got, None);
        assert!(cost.entries <= MAX_RESOLVE_ENTRIES + 1, "{cost:?}");
    }
}
