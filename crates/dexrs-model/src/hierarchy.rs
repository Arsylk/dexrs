//! The class hierarchy: superclass and interface edges, their reverse
//! edges, superclass chains, subtyping and the least upper bound.
//!
//! The hierarchy covers the classes the DEX entries define and, when a
//! framework class set is joined ([`Program::set_framework`]), the classes
//! of the set that no entry defines. Every walk runs over one node index:
//! the defined classes first, numbered as their [`ClassId`]s, then the
//! framework classes. Without a set the nodes are the `ClassId`s.
//!
//! A type that neither an entry nor the set defines is external: its
//! supertypes are unknown, so a walk that reaches it stops there and an
//! answer that depends on what lies beyond is [`Subtype::Unknown`] or a
//! widened [`Lub`]. Two facts are not left unknown, because the Java
//! platform fixes them rather than any file: `java.lang.Object` is the root
//! of every hierarchy, with no supertypes, and an array type is a subtype of
//! `java.lang.Object`, `java.lang.Cloneable` and `java.io.Serializable` and,
//! for reference components, covariant in its component type.
//!
//! The hierarchy may be cyclic, which ART's verifier accepts across classes
//! (and, before version 037, a class naming itself as superclass). Every
//! walk terminates: superclass chains are cut where they would repeat a
//! class, and interface walks keep a visited set.
//!
//! Classes of one entry may share one interface list (one `interfaces_off`),
//! which compilers do and which can make the class-by-interface edges far
//! more numerous than the bytes of the file. The hierarchy keeps each
//! distinct list once, walks it once per query, and holds the reverse
//! interface edges of each entry ([`Program::implementers`]) to one per byte
//! of the entry; past that a class's edges are left out of the reverse
//! edges ([`Anomaly::ImplementersTruncated`]), while subtyping and
//! resolution still see its interfaces.

use std::collections::{HashMap, HashSet};

use dexrs_format::AccessFlags;

use crate::framework::{FwClass, FwTable};
use crate::ids::{ClassId, TypeId};
use crate::program::{Anomaly, ClassDef, Classes, OBJECT, Program};
use crate::symbols::Symbols;

/// The descriptor of `java.lang.Cloneable`.
const CLONEABLE: &str = "Ljava/lang/Cloneable;";
/// The descriptor of `java.io.Serializable`.
const SERIALIZABLE: &str = "Ljava/io/Serializable;";

/// The supertype graph of the class reaches a cycle.
pub(crate) const CYCLIC: u8 = 1;
/// The supertype graph of the class reaches a type that neither an entry
/// nor the framework set defines, other than `java.lang.Object`.
pub(crate) const INCOMPLETE: u8 = 2;
/// The class is a framework class or its supertype graph reaches one: a
/// class of a set, which lists the members of the public API and may lack
/// others the platform has.
pub(crate) const STUB: u8 = 4;

/// A class without interfaces in the per-class list table.
const NO_LIST: u32 = u32::MAX;
/// A type link of the shape tables that leads to no interned type.
const NO_TYPE: u32 = u32::MAX;

/// A class of the hierarchy: a defined class, numbered as its [`ClassId`],
/// or a framework class, numbered after them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Node(pub(crate) u32);

impl Node {
    /// The node as a table index.
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

/// The classes of the hierarchy, defined and framework, by node.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Nodes<'p> {
    pub(crate) classes: &'p Classes,
    pub(crate) fw: &'p FwTable,
}

impl<'p> Nodes<'p> {
    /// Number of defined classes: the nodes below it are `ClassId`s.
    #[inline]
    pub(crate) fn defined(&self) -> u32 {
        self.classes.winners.len() as u32
    }

    /// Number of nodes.
    pub(crate) fn len(&self) -> usize {
        self.classes.winners.len() + self.fw.len()
    }

    /// The node of the class `ty` names, defined or framework.
    #[inline]
    pub(crate) fn of(&self, ty: TypeId) -> Option<Node> {
        if let Some(c) = self.classes.id_of(ty) {
            return Some(Node(c.0));
        }
        self.fw.of(ty).map(|f| Node(self.defined() + f))
    }

    /// The class id of a defined node.
    #[inline]
    pub(crate) fn class_id(&self, n: Node) -> Option<ClassId> {
        (n.0 < self.defined()).then_some(ClassId(n.0))
    }

    /// The winning definition of a defined node.
    #[inline]
    pub(crate) fn def(&self, n: Node) -> Option<&'p ClassDef> {
        self.classes.get(self.class_id(n)?)
    }

    /// The framework class index of a framework node.
    #[inline]
    pub(crate) fn fw_index(&self, n: Node) -> Option<u32> {
        n.0.checked_sub(self.defined())
    }

    /// The framework class of a framework node.
    #[inline]
    pub(crate) fn fw(&self, n: Node) -> Option<&'p FwClass> {
        self.fw.get(self.fw_index(n)?)
    }

    /// The type of a node.
    pub(crate) fn ty(&self, n: Node) -> Option<TypeId> {
        match self.def(n) {
            Some(d) => Some(d.ty),
            None => self.fw(n).map(|f| f.ty),
        }
    }

    /// The superclass a node's class names.
    pub(crate) fn superclass(&self, n: Node) -> Option<TypeId> {
        match self.def(n) {
            Some(d) => d.superclass,
            None => self.fw(n).and_then(|f| f.superclass),
        }
    }

    /// The access flags of a node's class.
    pub(crate) fn access(&self, n: Node) -> AccessFlags {
        match self.def(n) {
            Some(d) => d.access,
            None => self.fw(n).map_or(AccessFlags(0), |f| f.access),
        }
    }

    /// Whether a node's class is an interface.
    pub(crate) fn is_interface(&self, n: Node) -> bool {
        self.access(n).is_interface()
    }

    /// Whether a node's class is abstract (interfaces are).
    pub(crate) fn is_abstract(&self, n: Node) -> bool {
        self.access(n).is_abstract()
    }

    /// The interfaces a node's class lists, as its definition gives them.
    fn listed_interfaces(&self, n: Node) -> &'p [TypeId] {
        match self.def(n) {
            Some(d) => &d.interfaces,
            None => self.fw(n).map_or(&[], |f| &f.interfaces),
        }
    }
}

/// The answer to [`Program::is_subtype`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subtype {
    /// The first type is a subtype of the second.
    Yes,
    /// It is not, and the whole hierarchy that decides it is known.
    No,
    /// It is not as far as the loaded entries tell, but the answer depends
    /// on supertypes of an external type or lies beyond a cycle.
    Unknown,
}

/// The least upper bound of two types, see [`Program::lub`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Lub {
    /// The bound.
    pub ty: TypeId,
    /// Whether the bound is `java.lang.Object` (or an array of it) only
    /// because the real one could not be computed: whether one type is a
    /// subtype of the other is unknown, a type on the way is external, the
    /// hierarchy is cyclic, or the array type the bound would be is not
    /// interned.
    pub widened: bool,
}

/// How a [`SuperclassChain`] ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChainEnd {
    /// At a class with no superclass, or at `java.lang.Object`, whether or
    /// not an entry defines it: the chain is complete.
    Root,
    /// At a type that neither an entry nor the framework set defines, which
    /// was the chain's last item; its own superclasses are unknown.
    External,
    /// Where the chain would have repeated a class: the hierarchy is
    /// cyclic, and what lies beyond is treated as external.
    Cycle,
}

/// The superclasses of a type, nearest first, see
/// [`Program::superclass_chain`].
#[derive(Clone, Debug)]
pub struct SuperclassChain<'p> {
    nodes: Nodes<'p>,
    chain_len: &'p [u32],
    object: TypeId,
    state: ChainState,
}

#[derive(Clone, Copy, Debug)]
enum ChainState {
    /// Yield this type next, then continue with its own superclasses.
    Start(TypeId),
    /// The superclass of `node` comes next; `remaining` classes, `node`
    /// included, are left before the chain would repeat one.
    At {
        node: Node,
        remaining: u32,
    },
    Done(ChainEnd),
}

impl SuperclassChain<'_> {
    /// How the chain ended, once it has: `None` while items remain.
    #[must_use]
    pub fn end(&self) -> Option<ChainEnd> {
        match self.state {
            ChainState::Done(end) => Some(end),
            _ => None,
        }
    }

    fn end_at(&self, ty: TypeId) -> ChainEnd {
        if ty == self.object {
            ChainEnd::Root
        } else {
            ChainEnd::External
        }
    }
}

impl Iterator for SuperclassChain<'_> {
    type Item = TypeId;

    fn next(&mut self) -> Option<TypeId> {
        match self.state {
            ChainState::Start(ty) => {
                self.state = match self.nodes.of(ty) {
                    Some(node) => ChainState::At {
                        node,
                        remaining: self.chain_len.get(node.index()).copied().unwrap_or(1),
                    },
                    None => ChainState::Done(self.end_at(ty)),
                };
                Some(ty)
            }
            ChainState::At { node, remaining } => {
                let Some(sup) = self.nodes.superclass(node) else {
                    self.state = ChainState::Done(ChainEnd::Root);
                    return None;
                };
                match self.nodes.of(sup) {
                    None => {
                        self.state = ChainState::Done(self.end_at(sup));
                        Some(sup)
                    }
                    Some(_) if remaining <= 1 => {
                        // `node` is the last class before the chain repeats.
                        self.state = ChainState::Done(ChainEnd::Cycle);
                        None
                    }
                    Some(next) => {
                        self.state = ChainState::At {
                            node: next,
                            remaining: remaining - 1,
                        };
                        Some(sup)
                    }
                }
            }
            ChainState::Done(_) => None,
        }
    }
}

impl std::iter::FusedIterator for SuperclassChain<'_> {}

/// How many entries [`Visited`] and [`Stack`] hold before they allocate.
const INLINE: usize = 16;

/// A set of small integers that lives on the stack until it outgrows it.
#[derive(Debug)]
pub(crate) struct Visited {
    inline: [u32; INLINE],
    len: usize,
    spill: Option<HashSet<u32>>,
}

impl Visited {
    pub(crate) fn new() -> Self {
        Self {
            inline: [0; INLINE],
            len: 0,
            spill: None,
        }
    }

    /// Adds `x` and says whether it was new.
    pub(crate) fn insert(&mut self, x: u32) -> bool {
        if let Some(set) = &mut self.spill {
            return set.insert(x);
        }
        let used = self.inline.get(..self.len).unwrap_or(&[]);
        if used.contains(&x) {
            return false;
        }
        if let Some(slot) = self.inline.get_mut(self.len) {
            *slot = x;
            self.len += 1;
        } else {
            let mut set: HashSet<u32> = self.inline.iter().copied().collect();
            set.insert(x);
            self.spill = Some(set);
        }
        true
    }

    /// Whether `x` was added.
    pub(crate) fn contains(&self, x: u32) -> bool {
        match &self.spill {
            Some(set) => set.contains(&x),
            None => self.inline.get(..self.len).unwrap_or(&[]).contains(&x),
        }
    }
}

/// A stack that lives on the stack until it outgrows it.
#[derive(Debug)]
pub(crate) struct Stack<T> {
    inline: [T; INLINE],
    len: usize,
    spill: Vec<T>,
}

impl<T: Copy> Stack<T> {
    /// An empty stack; `fill` only initializes the unused slots.
    pub(crate) fn new(fill: T) -> Self {
        Self {
            inline: [fill; INLINE],
            len: 0,
            spill: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, x: T) {
        if self.spill.is_empty() {
            if let Some(slot) = self.inline.get_mut(self.len) {
                *slot = x;
                self.len += 1;
                return;
            }
            self.spill.extend_from_slice(&self.inline);
            self.len = 0;
        }
        self.spill.push(x);
    }

    pub(crate) fn pop(&mut self) -> Option<T> {
        if let Some(x) = self.spill.pop() {
            return Some(x);
        }
        self.len = self.len.checked_sub(1)?;
        self.inline.get(self.len).copied()
    }
}

/// A compressed list of classes per key.
#[derive(Clone, Debug, Default)]
struct Csr {
    offsets: Box<[usize]>,
    data: Box<[ClassId]>,
}

impl Csr {
    /// Groups the edges that `edges` gives (called twice, once to count and
    /// once to place them) by key, keeping their order within each key.
    /// Keys at or past `keys` are left out.
    fn build<I: Iterator<Item = (usize, ClassId)>>(keys: usize, edges: impl Fn() -> I) -> Self {
        let mut offsets = vec![0usize; keys + 1];
        for (k, _) in edges() {
            if let Some(o) = offsets.get_mut(k + 1).filter(|_| k < keys) {
                *o += 1;
            }
        }
        let mut sum = 0;
        for o in &mut offsets {
            sum += *o;
            *o = sum;
        }
        let mut next = offsets.clone();
        let mut data = vec![ClassId(0); sum];
        for (k, c) in edges() {
            let Some(n) = next.get_mut(k).filter(|_| k < keys) else {
                continue;
            };
            if let Some(slot) = data.get_mut(*n) {
                *slot = c;
                *n += 1;
            }
        }
        Self {
            offsets: offsets.into_boxed_slice(),
            data: data.into_boxed_slice(),
        }
    }

    fn get(&self, key: usize) -> &[ClassId] {
        match (self.offsets.get(key), self.offsets.get(key + 1)) {
            (Some(&s), Some(&e)) => self.data.get(s..e).unwrap_or(&[]),
            _ => &[],
        }
    }

    fn heap_bytes(&self) -> usize {
        self.offsets.len() * std::mem::size_of::<usize>()
            + self.data.len() * std::mem::size_of::<ClassId>()
    }
}

/// The nodes in `edges`, sorted by type, whose type is `ty`.
fn edges_of(edges: &[(TypeId, Node)], ty: TypeId) -> &[(TypeId, Node)] {
    let start = edges.partition_point(|&(t, _)| t < ty);
    let end = edges.partition_point(|&(t, _)| t <= ty);
    edges.get(start..end).unwrap_or(&[])
}

/// The hierarchy tables [`Program::finish`] builds.
#[derive(Clone, Debug, Default)]
pub(crate) struct Hierarchy {
    subclasses: Csr,
    implementers: Csr,
    /// The superclass and interface edges of the framework classes, by the
    /// type they name, sorted.
    fw_subclasses: Box<[(TypeId, Node)]>,
    fw_implementers: Box<[(TypeId, Node)]>,
    /// Per node: the classes on its superclass chain, itself included,
    /// before the chain would repeat one.
    chain_len: Box<[u32]>,
    /// Per node: [`CYCLIC`], [`INCOMPLETE`] and [`STUB`].
    flags: Box<[u8]>,
    /// Per node: its interface list, or [`NO_LIST`].
    class_list: Box<[u32]>,
    /// The distinct interface lists: list `l` is
    /// `list_data[list_offsets[l]..list_offsets[l + 1]]`, each interface
    /// once, in the order of its first listing.
    list_offsets: Box<[usize]>,
    list_data: Box<[TypeId]>,
    /// Per type: its element type (every `[` removed), if interned.
    element: Box<[u32]>,
    /// Per type: the array type whose component it is, if interned.
    array_of: Box<[u32]>,
    /// Per number of dimensions: the array of `java.lang.Object`, if interned.
    object_arrays: Box<[u32]>,
    cloneable: Option<TypeId>,
    serializable: Option<TypeId>,
}

/// The next edge of a node of the supertype graph, see [`Hierarchy::build`].
enum Edge {
    Done,
    Skip,
    Type(TypeId),
    List(u32),
}

impl Hierarchy {
    /// Builds the tables for the nodes of `nodes`: the winning definitions
    /// and the framework classes. `caps` holds, per entry, the most reverse
    /// interface edges its classes may add; an entry without one has no
    /// limit.
    #[allow(
        clippy::indexing_slicing,
        reason = "every array is indexed by a node below the number of nodes, or a graph \
                  vertex below the number of nodes plus lists, which are their lengths"
    )]
    pub(crate) fn build(
        symbols: &Symbols,
        nodes: Nodes<'_>,
        object: TypeId,
        caps: &[u64],
    ) -> (Hierarchy, Vec<Anomaly>) {
        let classes = nodes.classes;
        let n_def = classes.winners.len();
        let n = nodes.len();
        let n_types = symbols.type_count();
        let defs: Vec<&ClassDef> = (0..n_def)
            .filter_map(|c| classes.get(ClassId(c as u32)))
            .collect();
        debug_assert_eq!(defs.len(), n_def);
        let mut anomalies = Vec::new();

        // The distinct interface lists, one per shared list of an entry,
        // each interface once.
        let mut by_list: HashMap<*const TypeId, u32> = HashMap::new();
        let mut class_list = vec![NO_LIST; n];
        let mut list_offsets = vec![0usize];
        let mut list_data: Vec<TypeId> = Vec::new();
        let mut taken = vec![NO_LIST; n_types];
        for (c, slot) in class_list.iter_mut().enumerate() {
            let interfaces = nodes.listed_interfaces(Node(c as u32));
            if interfaces.is_empty() {
                continue;
            }
            let next = (list_offsets.len() - 1) as u32;
            let l = *by_list.entry(interfaces.as_ptr()).or_insert_with(|| {
                for &t in interfaces {
                    if let Some(mark) = taken.get_mut(t.index()) {
                        if *mark == next {
                            continue;
                        }
                        *mark = next;
                    }
                    list_data.push(t);
                }
                list_offsets.push(list_data.len());
                next
            });
            *slot = l;
        }
        drop((by_list, taken));
        let n_lists = list_offsets.len() - 1;
        let list = |l: u32| -> &[TypeId] {
            let l = l as usize;
            match (list_offsets.get(l), list_offsets.get(l + 1)) {
                (Some(&s), Some(&e)) => list_data.get(s..e).unwrap_or(&[]),
                _ => &[],
            }
        };

        // Reverse edges of the defined classes, each class once per
        // supertype however often it lists it, and the interface edges of
        // each entry held to its cap.
        let subclasses = Csr::build(n_types, || {
            defs.iter()
                .filter_map(|d| d.superclass.map(|s| (s.index(), d.id)))
        });
        let mut spent = vec![0u64; caps.len()];
        let mut keep = vec![true; n_def];
        for (c, def) in defs.iter().enumerate() {
            let edges = list(class_list[c]).len() as u64;
            let d = def.dex.index();
            let (Some(&cap), Some(used)) = (caps.get(d), spent.get_mut(d)) else {
                continue;
            };
            if edges == 0 {
                continue;
            }
            if let Some(sum) = used.checked_add(edges).filter(|&sum| sum <= cap) {
                *used = sum;
            } else {
                keep[c] = false;
                anomalies.push(Anomaly::ImplementersTruncated {
                    class: def.id,
                    interfaces: edges,
                });
            }
        }
        let implementers = Csr::build(n_types, || {
            (0..n_def).filter(|&c| keep[c]).flat_map(|c| {
                list(class_list[c])
                    .iter()
                    .map(move |t| (t.index(), ClassId(c as u32)))
            })
        });
        drop(keep);
        // The framework classes' edges, for the walks down the hierarchy.
        let mut fw_subclasses = Vec::new();
        let mut fw_implementers = Vec::new();
        for (c, &l) in class_list.iter().enumerate().skip(n_def) {
            let node = Node(c as u32);
            if let Some(s) = nodes.superclass(node) {
                fw_subclasses.push((s, node));
            }
            fw_implementers.extend(list(l).iter().map(|&t| (t, node)));
        }
        fw_subclasses.sort_unstable();
        fw_implementers.sort_unstable();

        // Superclass chains: a functional graph, cut where it would repeat.
        let super_of = |c: usize| {
            nodes
                .superclass(Node(c as u32))
                .and_then(|t| nodes.of(t))
                .map(Node::index)
        };
        let mut chain_len = vec![0u32; n];
        let mut on_path = vec![u32::MAX; n];
        let mut path: Vec<usize> = Vec::new();
        for start in 0..n {
            if chain_len[start] != 0 {
                continue;
            }
            path.clear();
            let mut c = start;
            let mut tail = loop {
                if chain_len[c] != 0 {
                    break chain_len[c];
                }
                if on_path[c] != u32::MAX {
                    let k = on_path[c] as usize;
                    let cycle = (path.len() - k) as u32;
                    for &x in &path[k..] {
                        chain_len[x] = cycle;
                        on_path[x] = u32::MAX;
                    }
                    path.truncate(k);
                    break cycle;
                }
                on_path[c] = path.len() as u32;
                path.push(c);
                match super_of(c) {
                    Some(s) => c = s,
                    None => break 0,
                }
            };
            for &x in path.iter().rev() {
                tail = tail.saturating_add(1);
                chain_len[x] = tail;
                on_path[x] = u32::MAX;
            }
        }

        // The supertype graph: a vertex per node and per distinct interface
        // list, a node pointing at its superclass and its list, a list at
        // its interfaces, so a list shared by many classes is walked once.
        // One depth-first search marks the nodes that reach a cycle, an
        // external type or a framework class.
        let vertices = n + n_lists;
        let edge = |u: usize, slot: u32| -> Edge {
            if u < n {
                match slot {
                    0 => nodes
                        .superclass(Node(u as u32))
                        .map_or(Edge::Skip, Edge::Type),
                    1 if class_list[u] != NO_LIST => Edge::List(class_list[u]),
                    1 => Edge::Skip,
                    _ => Edge::Done,
                }
            } else {
                list((u - n) as u32)
                    .get(slot as usize)
                    .map_or(Edge::Done, |&t| Edge::Type(t))
            }
        };
        let mut flags = vec![0u8; vertices];
        for f in flags.iter_mut().take(n).skip(n_def) {
            *f = STUB;
        }
        let mut color = vec![0u8; vertices];
        let mut at = vec![0u32; vertices];
        let mut stack: Vec<(usize, u32)> = Vec::new();
        for root in 0..n {
            if color[root] != 0 {
                continue;
            }
            color[root] = 1;
            stack.push((root, 0));
            while let Some(&(u, slot)) = stack.last() {
                let next = edge(u, slot);
                if let Some(top) = stack.last_mut() {
                    top.1 = slot.saturating_add(1);
                }
                let (v, ty) = match next {
                    Edge::Done => {
                        stack.pop();
                        color[u] = 2;
                        if let Some(&(parent, _)) = stack.last() {
                            flags[parent] |= flags[u];
                        }
                        continue;
                    }
                    Edge::Skip => continue,
                    Edge::List(l) => (n + l as usize, None),
                    Edge::Type(t) => match nodes.of(t) {
                        None if t == object => continue,
                        None => {
                            flags[u] |= INCOMPLETE;
                            continue;
                        }
                        Some(v) => (v.index(), Some(t)),
                    },
                };
                match color[v] {
                    0 => {
                        color[v] = 1;
                        at[v] = stack.len() as u32;
                        stack.push((v, 0));
                    }
                    1 => {
                        flags[u] |= CYCLIC;
                        // The class whose supertype edge closes the cycle: `u`,
                        // or the class that `u`, a list, belongs to. Into a list
                        // the edge leads through the interface its walk is at.
                        let class = if u < n {
                            u
                        } else {
                            stack.len().checked_sub(2).map_or(u, |i| stack[i].0)
                        };
                        let supertype = ty.or_else(|| {
                            let (_, slot) = stack[at[v] as usize];
                            list((v - n) as u32)
                                .get(slot.saturating_sub(1) as usize)
                                .copied()
                        });
                        // Only a defined class can be named by an anomaly.
                        if let (true, Some(supertype)) = (class < n_def, supertype) {
                            anomalies.push(Anomaly::CyclicHierarchy {
                                class: ClassId(class as u32),
                                supertype,
                            });
                        }
                    }
                    _ => flags[u] |= flags[v],
                }
            }
        }
        flags.truncate(n);

        // The shapes of the array types, so that subtyping and bounds of
        // arrays look nothing up by name.
        let mut element = vec![NO_TYPE; n_types];
        let mut array_of = vec![NO_TYPE; n_types];
        let mut object_arrays: Vec<u32> = Vec::new();
        for t in symbols.type_ids() {
            let dims = usize::from(symbols.array_dims(t));
            if dims == 0 {
                continue;
            }
            let desc = symbols.string_mutf8(symbols.type_string(t));
            let interned = |from: usize| {
                desc.get(from..)
                    .and_then(|d| symbols.lookup_mutf8(d))
                    .and_then(|d| symbols.type_of_string(d))
            };
            if let Some(c) = interned(1) {
                array_of[c.index()] = t.0;
            }
            if let Some(e) = interned(dims) {
                element[t.index()] = e.0;
                if e == object {
                    if object_arrays.len() <= dims {
                        object_arrays.resize(dims + 1, NO_TYPE);
                    }
                    object_arrays[dims] = t.0;
                }
            }
        }

        let hierarchy = Hierarchy {
            subclasses,
            implementers,
            fw_subclasses: fw_subclasses.into_boxed_slice(),
            fw_implementers: fw_implementers.into_boxed_slice(),
            chain_len: chain_len.into_boxed_slice(),
            flags: flags.into_boxed_slice(),
            class_list: class_list.into_boxed_slice(),
            list_offsets: list_offsets.into_boxed_slice(),
            list_data: list_data.into_boxed_slice(),
            element: element.into_boxed_slice(),
            array_of: array_of.into_boxed_slice(),
            object_arrays: object_arrays.into_boxed_slice(),
            cloneable: symbols.lookup_type(CLONEABLE),
            serializable: symbols.lookup_type(SERIALIZABLE),
        };
        (hierarchy, anomalies)
    }

    pub(crate) fn flags(&self, node: Node) -> u8 {
        self.flags.get(node.index()).copied().unwrap_or(0)
    }

    /// The interface list of `node` with its number, each interface once;
    /// `None` when the class lists none (or before `finish`).
    pub(crate) fn interfaces(&self, node: Node) -> Option<(u32, &[TypeId])> {
        let l = *self.class_list.get(node.index())?;
        let start = *self.list_offsets.get(l as usize)?;
        let end = *self.list_offsets.get(l as usize + 1)?;
        Some((l, self.list_data.get(start..end)?))
    }

    /// The framework classes whose superclass is `ty`.
    pub(crate) fn fw_subclasses(&self, ty: TypeId) -> impl Iterator<Item = Node> + '_ {
        edges_of(&self.fw_subclasses, ty).iter().map(|&(_, n)| n)
    }

    /// The framework classes that list `ty` among their interfaces.
    pub(crate) fn fw_implementers(&self, ty: TypeId) -> impl Iterator<Item = Node> + '_ {
        edges_of(&self.fw_implementers, ty).iter().map(|&(_, n)| n)
    }

    fn link(table: &[u32], ty: TypeId) -> Option<TypeId> {
        table
            .get(ty.index())
            .copied()
            .filter(|&t| t != NO_TYPE)
            .map(TypeId)
    }

    /// The element type of array type `ty`, if interned.
    pub(crate) fn element(&self, ty: TypeId) -> Option<TypeId> {
        Self::link(&self.element, ty)
    }

    /// The array type whose component is `ty`, if interned.
    pub(crate) fn array_of(&self, ty: TypeId) -> Option<TypeId> {
        Self::link(&self.array_of, ty)
    }

    /// The `dims`-dimensional array of `java.lang.Object`, if interned.
    fn object_array(&self, dims: u8) -> Option<TypeId> {
        self.object_arrays
            .get(usize::from(dims))
            .copied()
            .filter(|&t| t != NO_TYPE)
            .map(TypeId)
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.subclasses.heap_bytes()
            + self.implementers.heap_bytes()
            + (self.fw_subclasses.len() + self.fw_implementers.len()) * size_of::<(TypeId, Node)>()
            + self.chain_len.len() * 4
            + self.flags.len()
            + self.class_list.len() * 4
            + self.list_offsets.len() * size_of::<usize>()
            + self.list_data.len() * size_of::<TypeId>()
            + (self.element.len() + self.array_of.len()) * 4
            + self.object_arrays.len() * 4
    }
}

impl Program<'_> {
    /// The classes of the hierarchy by node.
    #[inline]
    pub(crate) fn nodes(&self) -> Nodes<'_> {
        Nodes {
            classes: &self.classes,
            fw: &self.fw,
        }
    }

    /// The defined classes whose superclass is `ty`, in [`ClassId`] order.
    /// `ty` need not be defined: the subclasses of an external type are
    /// known when they are. Framework classes are not listed.
    #[must_use]
    pub fn subclasses(&self, ty: TypeId) -> &[ClassId] {
        self.hierarchy.subclasses.get(ty.index())
    }

    /// The defined classes and interfaces that list `ty` among their
    /// interfaces, in [`ClassId`] order. An interface extending `ty` is one
    /// of them; a class that implements `ty` only through a supertype is
    /// not. A class whose entry's interface edges passed one per byte of the
    /// entry is left out ([`Anomaly::ImplementersTruncated`]). Framework
    /// classes are not listed.
    #[must_use]
    pub fn implementers(&self, ty: TypeId) -> &[ClassId] {
        self.hierarchy.implementers.get(ty.index())
    }

    /// The classes, defined and framework, whose superclass is `ty`, and
    /// with `implementers` those that list it among their interfaces: the
    /// nodes a walk down the hierarchy visits next.
    pub(crate) fn children(
        &self,
        ty: TypeId,
        implementers: bool,
    ) -> impl Iterator<Item = Node> + '_ {
        let h = &self.hierarchy;
        let listed = if implementers {
            self.implementers(ty)
        } else {
            &[]
        };
        self.subclasses(ty)
            .iter()
            .chain(listed)
            .map(|c| Node(c.0))
            .chain(h.fw_subclasses(ty))
            .chain(h.fw_implementers(ty).filter(move |_| implementers))
    }

    /// The superclass of `ty`: of a defined or framework class as its
    /// definition gives it, `java.lang.Object` for an array type, `None`
    /// otherwise.
    #[must_use]
    pub fn superclass(&self, ty: TypeId) -> Option<TypeId> {
        if self.symbols.is_array(ty) {
            return Some(self.object);
        }
        let nodes = self.nodes();
        nodes.superclass(nodes.of(ty)?)
    }

    /// The superclasses of `ty`, nearest first, ending at a root class, at
    /// the first type that neither an entry nor the framework set defines
    /// (which is the last item), or where the chain would repeat a class;
    /// [`SuperclassChain::end`] says which once the chain is exhausted. The
    /// chain of an array type is `java.lang.Object`'s; a primitive type, an
    /// external type and every type before [`finish`](Self::finish) have an
    /// empty chain.
    #[must_use]
    pub fn superclass_chain(&self, ty: TypeId) -> SuperclassChain<'_> {
        let s = &self.symbols;
        let nodes = self.nodes();
        let state = if !self.finished {
            ChainState::Done(ChainEnd::External)
        } else if s.is_array(ty) {
            ChainState::Start(self.object)
        } else if !s.is_class(ty) {
            ChainState::Done(ChainEnd::Root)
        } else {
            match nodes.of(ty) {
                Some(node) => ChainState::At {
                    node,
                    remaining: self
                        .hierarchy
                        .chain_len
                        .get(node.index())
                        .copied()
                        .unwrap_or(1),
                },
                None if ty == self.object => ChainState::Done(ChainEnd::Root),
                None => ChainState::Done(ChainEnd::External),
            }
        };
        SuperclassChain {
            nodes,
            chain_len: &self.hierarchy.chain_len,
            object: self.object,
            state,
        }
    }

    /// Whether `sub` is a subtype of `sup`, by the Java rules: a type is a
    /// subtype of itself, of its superclasses and of every interface it
    /// implements directly or through a supertype; every reference type is
    /// a subtype of `java.lang.Object`; arrays as the module documentation
    /// says. A primitive type is a subtype only of itself.
    ///
    /// [`Subtype::Unknown`] when the answer depends on the supertypes of a
    /// type that neither an entry nor the framework set defines, or of a
    /// cyclic hierarchy.
    #[must_use]
    pub fn is_subtype(&self, sub: TypeId, sup: TypeId) -> Subtype {
        if sub == sup {
            return Subtype::Yes;
        }
        let s = &self.symbols;
        if !s.is_reference(sub) || !s.is_reference(sup) {
            return Subtype::No;
        }
        if sup == self.object {
            return Subtype::Yes;
        }
        if sub == self.object {
            // The root has no supertypes, whether or not an entry defines it.
            return Subtype::No;
        }
        if s.is_array(sub) {
            return self.array_is_subtype(sub, sup);
        }
        if s.is_array(sup) {
            return Subtype::No;
        }
        let nodes = self.nodes();
        let Some(node) = nodes.of(sub) else {
            return Subtype::Unknown;
        };
        if !self.finished {
            return Subtype::Unknown;
        }
        let mut chain = self.superclass_chain(sub);
        if chain.by_ref().any(|t| t == sup) {
            return Subtype::Yes;
        }
        let complete = chain.end() == Some(ChainEnd::Root);
        if nodes.of(sup).is_some_and(|n| !nodes.is_interface(n)) {
            // A class can only be reached through superclasses.
            return if complete {
                Subtype::No
            } else {
                Subtype::Unknown
            };
        }
        if self.implements(node, sup) {
            return Subtype::Yes;
        }
        if self.is_known(node) {
            Subtype::No
        } else {
            Subtype::Unknown
        }
    }

    /// Whether every supertype of `node` is defined (by an entry or the
    /// framework set) and none lies on a cycle, so that what it is not a
    /// subtype of is known.
    pub(crate) fn is_known(&self, node: Node) -> bool {
        self.hierarchy.flags(node) & (CYCLIC | INCOMPLETE) == 0
    }

    /// Whether `iface` is among the interfaces of `start`, its superclasses
    /// and their superinterfaces. Allocates nothing for a hierarchy of up to
    /// 16 classes.
    fn implements(&self, start: Node, iface: TypeId) -> bool {
        let nodes = self.nodes();
        let mut seen = Visited::new();
        let mut lists = Visited::new();
        seen.insert(start.0);
        let mut stack = Stack::new(start);
        stack.push(start);
        while let Some(c) = stack.pop() {
            let listed = match self.hierarchy.interfaces(c) {
                Some((l, list)) if lists.insert(l) => list,
                _ => &[],
            };
            let superclass = nodes.superclass(c);
            for &t in listed.iter().chain(superclass.iter()) {
                if t == iface {
                    return true;
                }
                match nodes.of(t) {
                    Some(next) if seen.insert(next.0) => stack.push(next),
                    _ => {}
                }
            }
        }
        false
    }

    /// The descriptor bytes of the element type of array type `ty`.
    fn element_desc(&self, ty: TypeId) -> &[u8] {
        let s = &self.symbols;
        let desc = s.string_mutf8(s.type_string(ty));
        desc.get(usize::from(s.array_dims(ty))..).unwrap_or(&[])
    }

    fn array_is_subtype(&self, sub: TypeId, sup: TypeId) -> Subtype {
        let s = &self.symbols;
        if !s.is_array(sup) {
            let platform =
                Some(sup) == self.hierarchy.cloneable || Some(sup) == self.hierarchy.serializable;
            return if platform { Subtype::Yes } else { Subtype::No };
        }
        let (ds, dp) = (s.array_dims(sub), s.array_dims(sup));
        let ep = self.element_desc(sup);
        if ds > dp {
            // The component of `sub` at that depth is itself an array.
            let platform = [OBJECT, CLONEABLE, SERIALIZABLE]
                .iter()
                .any(|d| d.as_bytes() == ep);
            return if platform { Subtype::Yes } else { Subtype::No };
        }
        if ds < dp {
            return Subtype::No;
        }
        let es = self.element_desc(sub);
        if !(es.first() == Some(&b'L') && ep.first() == Some(&b'L')) {
            // Arrays of different primitives, or of a primitive and a class.
            return Subtype::No;
        }
        let h = &self.hierarchy;
        match (h.element(sub), h.element(sup)) {
            // Covariance: every class is a subtype of java.lang.Object,
            // whether or not its type is interned.
            (_, Some(p)) if p == self.object => Subtype::Yes,
            (Some(a), Some(b)) => self.is_subtype(a, b),
            // A class no entry names: its supertypes are unknown.
            (None, _) => Subtype::Unknown,
            // No entry names the element of `sup`, so no class lists it as a
            // supertype: it is reachable only beyond an unknown type.
            (Some(a), None) => match self.nodes().of(a) {
                Some(c) if self.is_known(c) => Subtype::No,
                _ if a == self.object => Subtype::No,
                _ => Subtype::Unknown,
            },
        }
    }

    /// The least upper bound of two types, for type inference; see
    /// [`lub`](Self::lub), which also says whether it was widened.
    #[must_use]
    pub fn join(&self, a: TypeId, b: TypeId) -> TypeId {
        self.lub(a, b).ty
    }

    /// The least upper bound of two reference types, as the verifier
    /// computes it: one of them when it is a subtype of the other, else
    /// their nearest common superclass (interfaces count as
    /// `java.lang.Object`), and for two arrays of references the array of
    /// the bound of their components.
    ///
    /// When the bound cannot be computed, because whether one type is a
    /// subtype of the other is unknown, a type on the way is external, the
    /// hierarchy is cyclic, or the array type the bound would be is not
    /// interned, it is `java.lang.Object` (or the deepest interned array of
    /// it that bounds both) with [`widened`](Lub::widened) set. Nothing is
    /// guessed from a package name. Two different types that are not both
    /// references also give a widened `java.lang.Object`. Allocates
    /// nothing.
    #[must_use]
    pub fn lub(&self, a: TypeId, b: TypeId) -> Lub {
        let object = self.object;
        let exact = |ty| Lub { ty, widened: false };
        if a == b {
            return exact(a);
        }
        let s = &self.symbols;
        if !s.is_reference(a) || !s.is_reference(b) {
            return Lub {
                ty: object,
                widened: true,
            };
        }
        if a == object || b == object {
            return exact(object);
        }
        let ab = self.is_subtype(a, b);
        if ab == Subtype::Yes {
            return exact(b);
        }
        let ba = self.is_subtype(b, a);
        if ba == Subtype::Yes {
            return exact(a);
        }
        match (s.is_array(a), s.is_array(b)) {
            (true, true) => self.array_lub(a, b),
            (true, false) | (false, true) => exact(object),
            (false, false) => {
                let bound = self.class_lub(a, b);
                // One of them may yet be a subtype of the other, an
                // interface included, which java.lang.Object would hide.
                let unknown = ab == Subtype::Unknown || ba == Subtype::Unknown;
                Lub {
                    widened: bound.widened || (unknown && bound.ty == object),
                    ..bound
                }
            }
        }
    }

    fn class_lub(&self, a: TypeId, b: TypeId) -> Lub {
        let chain = |t| std::iter::once(t).chain(self.superclass_chain(t));
        let (la, lb) = (chain(a).count(), chain(b).count());
        let mut ia = chain(a);
        let mut ib = chain(b);
        // Single inheritance: a common superclass sits at the same distance
        // from the end of both chains.
        for _ in lb..la {
            ia.next();
        }
        for _ in la..lb {
            ib.next();
        }
        for (x, y) in ia.zip(ib) {
            if x == y {
                return Lub {
                    ty: x,
                    widened: false,
                };
            }
        }
        Lub {
            ty: self.object,
            widened: true,
        }
    }

    /// The bound of two array types neither of which is a subtype of the
    /// other.
    fn array_lub(&self, a: TypeId, b: TypeId) -> Lub {
        let object = self.object;
        let (da, db) = (self.symbols.array_dims(a), self.symbols.array_dims(b));
        let (ra, rb) = (
            self.element_desc(a).first() == Some(&b'L'),
            self.element_desc(b).first() == Some(&b'L'),
        );
        let exact = Lub {
            ty: object,
            widened: false,
        };
        let shallow = da.min(db);
        // The bound of the components at the shallower depth, and the depth
        // at which it is wrapped into arrays again.
        let (inner, depth) = if da == db && ra && rb {
            let elements = (self.hierarchy.element(a), self.hierarchy.element(b));
            let inner = match elements {
                (Some(ea), Some(eb)) => self.lub(ea, eb),
                // A class no entry names is a subtype of java.lang.Object
                // and of nothing known besides.
                (Some(known), None) | (None, Some(known)) if known == object => exact,
                _ => Lub {
                    ty: object,
                    widened: true,
                },
            };
            (inner, shallow)
        } else if da == db {
            // Different primitives, or a primitive and a class: only the
            // platform types are common to the components.
            (exact, shallow - 1)
        } else {
            // At the shallower depth one component is an array and the other
            // its element, a class (not a platform supertype of arrays, or one
            // array would be a subtype of the other) or a primitive.
            let class = if da < db { ra } else { rb };
            (exact, if class { shallow } else { shallow - 1 })
        };
        self.wrap(inner, depth)
    }

    /// `inner` wrapped into `depth` array dimensions, or the deepest
    /// interned array of `java.lang.Object` that bounds it, widened.
    fn wrap(&self, inner: Lub, depth: u8) -> Lub {
        if depth == 0 {
            return inner;
        }
        let h = &self.hierarchy;
        let wrapped = if inner.ty == self.object {
            h.object_array(depth)
        } else {
            (0..depth).try_fold(inner.ty, |t, _| h.array_of(t))
        };
        if let Some(ty) = wrapped {
            return Lub {
                ty,
                widened: inner.widened,
            };
        }
        let ty = (1..=depth)
            .rev()
            .find_map(|d| h.object_array(d))
            .unwrap_or(self.object);
        Lub { ty, widened: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Role;
    use crate::testing::{class, interface, program, ty};

    const OBJ: &str = "Ljava/lang/Object;";

    /// A, B extends A implements I, C extends B, D extends A, interfaces I
    /// (extends J), J and K, View extends an undefined type, W extends View.
    fn shapes() -> Program<'static> {
        shapes_with(&[])
    }

    /// [`shapes`] with the types `extra` interned before `finish`.
    fn shapes_with(extra: &[&str]) -> Program<'static> {
        let mut p = program(&[(
            Role::Primary,
            &[
                class("LA;"),
                class("LB;").extends("LA;").implements(&["LI;", "LI;"]),
                class("LC;").extends("LB;"),
                interface("LI;").implements(&["LJ;"]),
                interface("LJ;"),
                interface("LK;"),
                class("LD;").extends("LA;"),
                class("LView;").extends("Landroid/view/View;"),
                class("LW;").extends("LView;"),
            ],
        )]);
        for t in [
            "I",
            "J",
            "[LC;",
            "[LB;",
            "[LA;",
            "[LD;",
            "[LW;",
            "[I",
            "[J",
            "[[I",
            "[[LC;",
            "[[LA;",
            "[Ljava/lang/Object;",
            "Ljava/lang/Cloneable;",
            "Ljava/io/Serializable;",
            "Lnot/Defined;",
        ]
        .iter()
        .chain(extra)
        {
            p.symbols.intern_type(t).unwrap();
        }
        p.finish().unwrap();
        p
    }

    #[test]
    fn superclass_chains_end_at_object_or_at_an_external_type() {
        let p = shapes();
        let t = |d| ty(&p, d);
        let mut chain = p.superclass_chain(t("LC;"));
        assert_eq!(chain.end(), None);
        assert_eq!(
            chain.by_ref().collect::<Vec<_>>(),
            [t("LB;"), t("LA;"), t(OBJ)]
        );
        assert_eq!(chain.end(), Some(ChainEnd::Root));
        let mut w = p.superclass_chain(t("LW;"));
        assert_eq!(
            w.by_ref().collect::<Vec<_>>(),
            [t("LView;"), t("Landroid/view/View;")]
        );
        assert_eq!(w.end(), Some(ChainEnd::External));
        let mut undefined = p.superclass_chain(t("Lnot/Defined;"));
        assert_eq!(undefined.next(), None);
        assert_eq!(undefined.end(), Some(ChainEnd::External));
        let mut object = p.superclass_chain(t(OBJ));
        assert_eq!(object.next(), None);
        assert_eq!(object.end(), Some(ChainEnd::Root));
        assert_eq!(p.superclass_chain(t("[LC;")).collect::<Vec<_>>(), [t(OBJ)]);
        assert_eq!(p.superclass_chain(t("I")).count(), 0);
        assert_eq!(p.superclass(t("LC;")), Some(t("LB;")));
        assert_eq!(p.superclass(t("[I")), Some(t(OBJ)));
        assert_eq!(p.superclass(t("Lnot/Defined;")), None);
    }

    #[test]
    fn subtyping_follows_superclasses_and_interfaces() {
        let p = shapes();
        let is = |a, b| p.is_subtype(ty(&p, a), ty(&p, b));
        assert_eq!(is("LC;", "LB;"), Subtype::Yes);
        assert_eq!(is("LC;", "LA;"), Subtype::Yes);
        assert_eq!(is("LC;", "LI;"), Subtype::Yes);
        assert_eq!(is("LC;", "LJ;"), Subtype::Yes);
        assert_eq!(is("LC;", OBJ), Subtype::Yes);
        assert_eq!(is("LI;", OBJ), Subtype::Yes);
        assert_eq!(is("LI;", "LJ;"), Subtype::Yes);
        assert_eq!(is("LJ;", "LI;"), Subtype::No);
        assert_eq!(is("LC;", "LK;"), Subtype::No);
        assert_eq!(is("LA;", "LC;"), Subtype::No);
        assert_eq!(is("LD;", "LB;"), Subtype::No);
        assert_eq!(is("LC;", "LC;"), Subtype::Yes);
        assert_eq!(is("I", "I"), Subtype::Yes);
        assert_eq!(is("I", "J"), Subtype::No);
        assert_eq!(is("I", OBJ), Subtype::No);
        assert_eq!(is(OBJ, "LA;"), Subtype::No);
    }

    #[test]
    fn external_supertypes_leave_answers_unknown() {
        let p = shapes();
        let is = |a, b| p.is_subtype(ty(&p, a), ty(&p, b));
        assert_eq!(is("LW;", "Landroid/view/View;"), Subtype::Yes);
        assert_eq!(is("LW;", "LView;"), Subtype::Yes);
        // Whatever View extends could be anything.
        assert_eq!(is("LW;", "LA;"), Subtype::Unknown);
        assert_eq!(is("LW;", "LK;"), Subtype::Unknown);
        assert_eq!(is("Lnot/Defined;", "LA;"), Subtype::Unknown);
        assert_eq!(is("Lnot/Defined;", OBJ), Subtype::Yes);
        // A class with a fully known hierarchy is not a subtype of an unknown type.
        assert_eq!(is("LC;", "Lnot/Defined;"), Subtype::No);
        assert_eq!(is("LW;", "Lnot/Defined;"), Subtype::Unknown);
    }

    #[test]
    fn arrays_are_covariant_and_have_the_platform_supertypes() {
        let p = shapes();
        let is = |a, b| p.is_subtype(ty(&p, a), ty(&p, b));
        assert_eq!(is("[LC;", "[LB;"), Subtype::Yes);
        assert_eq!(is("[LB;", "[LC;"), Subtype::No);
        assert_eq!(is("[LC;", OBJ), Subtype::Yes);
        assert_eq!(is("[I", OBJ), Subtype::Yes);
        assert_eq!(is("[I", "Ljava/lang/Cloneable;"), Subtype::Yes);
        assert_eq!(is("[LC;", "Ljava/io/Serializable;"), Subtype::Yes);
        assert_eq!(is("[I", "[J"), Subtype::No);
        assert_eq!(is("[[I", "[Ljava/lang/Object;"), Subtype::Yes);
        assert_eq!(is("[I", "[Ljava/lang/Object;"), Subtype::No);
        assert_eq!(is("[LC;", "LA;"), Subtype::No);
        assert_eq!(is("LA;", "[LA;"), Subtype::No);
        assert_eq!(is("[[LC;", "[[LA;"), Subtype::Yes);
        assert_eq!(is("[[LC;", "[LA;"), Subtype::No);
        assert_eq!(is("[LW;", "[LA;"), Subtype::Unknown);
    }

    #[test]
    fn least_upper_bounds() {
        let p = shapes();
        let t = |d| ty(&p, d);
        let lub = |a, b| p.lub(t(a), t(b));
        let exact = |d| Lub {
            ty: t(d),
            widened: false,
        };
        assert_eq!(lub("LC;", "LD;"), exact("LA;"));
        assert_eq!(lub("LC;", "LB;"), exact("LB;"));
        assert_eq!(lub("LB;", "LC;"), exact("LB;"));
        assert_eq!(lub("LC;", "LI;"), exact("LI;"));
        assert_eq!(lub("LI;", "LJ;"), exact("LJ;"));
        assert_eq!(lub("LI;", "LK;"), exact(OBJ));
        assert_eq!(lub("LW;", "LView;"), exact("LView;"));
        assert_eq!(lub("LC;", "LC;"), exact("LC;"));
        assert_eq!(lub("LC;", OBJ), exact(OBJ));
        // The chain of W ends at an external type: the bound is a fallback.
        assert_eq!(
            lub("LC;", "LW;"),
            Lub {
                ty: t(OBJ),
                widened: true
            }
        );
        assert_eq!(lub("[LC;", "[LD;"), exact("[LA;"));
        assert_eq!(lub("[[LC;", "[[LA;"), exact("[[LA;"));
        assert_eq!(lub("[I", "[J"), exact(OBJ));
        assert_eq!(lub("[LC;", "LA;"), exact(OBJ));
        assert_eq!(
            lub("[LC;", "[LW;"),
            Lub {
                ty: t("[Ljava/lang/Object;"),
                widened: true
            }
        );
        assert_eq!(
            lub("I", "J"),
            Lub {
                ty: t(OBJ),
                widened: true
            }
        );
        assert_eq!(p.join(t("LC;"), t("LD;")), t("LA;"));
    }

    #[test]
    fn reverse_edges_list_direct_subtypes_once() {
        let p = shapes();
        let names = |ids: &[ClassId]| -> Vec<String> {
            ids.iter()
                .map(|&c| p.symbols.type_desc(p.class_by_id(c).ty).to_owned())
                .collect()
        };
        assert_eq!(names(p.subclasses(ty(&p, "LA;"))), ["LB;", "LD;"]);
        assert_eq!(names(p.subclasses(ty(&p, "LB;"))), ["LC;"]);
        assert_eq!(names(p.implementers(ty(&p, "LI;"))), ["LB;"]);
        assert_eq!(names(p.implementers(ty(&p, "LJ;"))), ["LI;"]);
        assert_eq!(
            names(p.subclasses(ty(&p, "Landroid/view/View;"))),
            ["LView;"]
        );
        assert_eq!(
            names(p.subclasses(ty(&p, OBJ))),
            ["LA;", "LI;", "LJ;", "LK;"]
        );
        assert!(p.subclasses(ty(&p, "LC;")).is_empty());
        assert!(p.implementers(ty(&p, "LK;")).is_empty());
    }

    #[test]
    fn cyclic_hierarchies_terminate_and_are_reported() {
        let mut p = program(&[(
            Role::Primary,
            &[
                class("LX;").extends("LY;"),
                class("LY;").extends("LX;"),
                class("LZ;").extends("LX;"),
                class("LS;").extends("LS;"),
                interface("LP;").implements(&["LQ;"]),
                interface("LQ;").implements(&["LP;"]),
                class("LR;").implements(&["LP;"]),
                class("LU;"),
                interface("LV;"),
            ],
        )]);
        p.finish().unwrap();
        let t = |d| ty(&p, d);
        let mut two = p.superclass_chain(t("LX;"));
        assert_eq!(two.by_ref().collect::<Vec<_>>(), [t("LY;")]);
        assert_eq!(two.end(), Some(ChainEnd::Cycle));
        let mut into = p.superclass_chain(t("LZ;"));
        assert_eq!(into.by_ref().collect::<Vec<_>>(), [t("LX;"), t("LY;")]);
        assert_eq!(into.end(), Some(ChainEnd::Cycle));
        let mut own = p.superclass_chain(t("LS;"));
        assert_eq!(own.next(), None);
        assert_eq!(own.end(), Some(ChainEnd::Cycle));
        let is = |a, b| p.is_subtype(t(a), t(b));
        assert_eq!(is("LZ;", "LY;"), Subtype::Yes);
        assert_eq!(is("LZ;", "LU;"), Subtype::Unknown);
        assert_eq!(is("LS;", "LU;"), Subtype::Unknown);
        assert_eq!(is("LR;", "LQ;"), Subtype::Yes);
        assert_eq!(is("LR;", "LU;"), Subtype::No);
        assert_eq!(is("LR;", "LV;"), Subtype::Unknown);
        assert_eq!(is("LU;", "LV;"), Subtype::No);
        assert_eq!(p.join(t("LZ;"), t("LX;")), t("LX;"));
        assert_eq!(
            p.lub(t("LZ;"), t("LS;")),
            Lub {
                ty: p.object_type(),
                widened: true
            }
        );
        let cyclic: Vec<&str> = p
            .anomalies()
            .iter()
            .filter_map(|a| match a {
                Anomaly::CyclicHierarchy { class, .. } => {
                    Some(p.symbols.type_desc(p.class_by_id(*class).ty))
                }
                _ => None,
            })
            .collect();
        assert!(cyclic.contains(&"LS;"), "{cyclic:?}");
        assert!(
            cyclic.iter().any(|c| *c == "LX;" || *c == "LY;"),
            "{cyclic:?}"
        );
        assert!(
            cyclic.iter().any(|c| *c == "LP;" || *c == "LQ;"),
            "{cyclic:?}"
        );
    }

    #[test]
    fn the_first_definition_in_load_order_wins() {
        let mut p = program(&[
            (
                Role::Primary,
                &[class("LDup;").extends("LA;"), class("LA;")],
            ),
            (
                Role::Primary,
                &[class("LDup;").extends("LB2;"), class("LB2;")],
            ),
        ]);
        p.finish().unwrap();
        let dup = p.class(ty(&p, "LDup;")).unwrap();
        assert_eq!(dup.dex.0, 0);
        assert_eq!(dup.superclass, Some(ty(&p, "LA;")));
        assert_eq!(&*dup.duplicates, [crate::DexId(1)]);
        let shadowed: Vec<_> = p.shadowed(dup.id).collect();
        assert_eq!(shadowed.len(), 1);
        assert_eq!(shadowed[0].dex.0, 1);
        assert_eq!(shadowed[0].superclass, Some(ty(&p, "LB2;")));
        assert_eq!(shadowed[0].id, dup.id);
        assert!(p.wins(dup) && !p.wins(shadowed[0]));
        assert_eq!(p.subclasses(ty(&p, "LA;")), [dup.id]);
        assert!(p.subclasses(ty(&p, "LB2;")).is_empty());
        assert_eq!(p.class_count(), 3);
        assert_eq!(p.definitions().len(), 4);
        assert!(p.anomalies().iter().any(|a| matches!(
            a,
            Anomaly::DuplicateClass { class, dex, .. } if *class == dup.id && dex.0 == 1
        )));
    }

    #[test]
    fn queries_before_finish_see_no_hierarchy() {
        let p = program(&[(Role::Primary, &[class("LA;"), class("LB;").extends("LA;")])]);
        assert_eq!(p.superclass_chain(ty(&p, "LB;")).count(), 0);
        assert_eq!(p.is_subtype(ty(&p, "LB;"), ty(&p, "LA;")), Subtype::Unknown);
        assert!(p.subclasses(ty(&p, "LA;")).is_empty());
    }

    #[test]
    fn visited_sets_and_stacks_spill_to_the_heap() {
        let mut v = Visited::new();
        for i in 0..100 {
            assert!(v.insert(i));
            assert!(v.contains(i));
        }
        for i in 0..100 {
            assert!(!v.insert(i));
        }
        assert!(!v.contains(1000));
        assert!(v.insert(1000));
        let mut s = Stack::new(0u32);
        for i in 0..40 {
            s.push(i);
        }
        assert_eq!(s.pop(), Some(39));
        s.push(77);
        let rest: Vec<u32> = std::iter::from_fn(|| s.pop()).collect();
        assert_eq!(rest.len(), 40);
        assert_eq!((rest[0], rest[39]), (77, 0));
        assert_eq!(s.pop(), None);
    }

    #[test]
    fn arrays_of_classes_no_entry_names_are_object_arrays() {
        let p = shapes_with(&[
            "[Lext/X;",
            "[[Lext/X;",
            "[[Ljava/lang/Object;",
            "[Lext/Y;",
            "[[I",
            "[[J",
            "[[LD;",
            "[[[LC;",
            "[[[LD;",
        ]);
        let t = |d| ty(&p, d);
        let is = |a, b| p.is_subtype(t(a), t(b));
        // Lext/X; itself is not interned, but every class is an Object.
        assert!(p.symbols.lookup_type("Lext/X;").is_none());
        assert_eq!(is("[Lext/X;", "[Ljava/lang/Object;"), Subtype::Yes);
        assert_eq!(is("[[Lext/X;", "[[Ljava/lang/Object;"), Subtype::Yes);
        assert_eq!(is("[[Lext/X;", "[Ljava/lang/Object;"), Subtype::Yes);
        assert_eq!(is("[Lext/X;", "[LA;"), Subtype::Unknown);
        // A class with a known hierarchy is not a subtype of a class no entry names.
        assert_eq!(is("[LC;", "[Lext/X;"), Subtype::No);
        assert_eq!(is("[LW;", "[Lext/X;"), Subtype::Unknown);
        let exact = |d| Lub {
            ty: t(d),
            widened: false,
        };
        let widened = |d| Lub {
            ty: t(d),
            widened: true,
        };
        assert_eq!(
            p.lub(t("[Lext/X;"), t("[Ljava/lang/Object;")),
            exact("[Ljava/lang/Object;")
        );
        assert_eq!(
            p.lub(t("[Lext/X;"), t("[LA;")),
            widened("[Ljava/lang/Object;")
        );
        assert_eq!(
            p.lub(t("[Lext/X;"), t("[Lext/Y;")),
            widened("[Ljava/lang/Object;")
        );
        assert_eq!(
            p.lub(t("[[Lext/X;"), t("[[LC;")),
            widened("[[Ljava/lang/Object;")
        );
        // An array of arrays against an array of classes: their components
        // meet at java.lang.Object.
        assert_eq!(p.lub(t("[[I"), t("[LC;")), exact("[Ljava/lang/Object;"));
        assert_eq!(p.lub(t("[[I"), t("[I")), exact(OBJ));
        assert_eq!(p.lub(t("[[I"), t("[[J")), exact("[Ljava/lang/Object;"));
        // The bound of these is [[[LA;, which is not interned: the deepest
        // interned Object array bounds them instead.
        assert_eq!(p.lub(t("[[LC;"), t("[[LD;")), exact("[[LA;"));
        assert_eq!(
            p.lub(t("[[[LC;"), t("[[[LD;")),
            widened("[[Ljava/lang/Object;")
        );
    }

    #[test]
    fn bounds_are_widened_when_a_subtype_test_is_unknown() {
        // No framework: C implements an undefined interface, and J extends
        // one, so either may yet implement I.
        let mut p = program(&[(
            Role::Primary,
            &[
                interface("LI;"),
                class("LC;").implements(&["Lext/X;"]),
                interface("LJ;").implements(&["Lext/Y;"]),
                class("LD;"),
            ],
        )]);
        for d in ["[LC;", "[LI;", "[Ljava/lang/Object;"] {
            p.symbols.intern_type(d).unwrap();
        }
        p.finish().unwrap();
        let t = |d| ty(&p, d);
        let widened_object = Lub {
            ty: p.object_type(),
            widened: true,
        };
        assert_eq!(p.is_subtype(t("LC;"), t("LI;")), Subtype::Unknown);
        assert_eq!(p.lub(t("LC;"), t("LI;")), widened_object);
        assert_eq!(p.lub(t("LJ;"), t("LI;")), widened_object);
        assert_eq!(
            p.lub(t("[LC;"), t("[LI;")),
            Lub {
                ty: t("[Ljava/lang/Object;"),
                widened: true
            }
        );
        // D's hierarchy is known: it is not an I, and Object is exact.
        assert_eq!(
            p.lub(t("LD;"), t("LI;")),
            Lub {
                ty: p.object_type(),
                widened: false
            }
        );
    }

    #[test]
    fn shared_interface_lists_are_kept_once_and_their_edges_capped() {
        // Twenty classes share one list of twenty interfaces, as classes of
        // one entry sharing an interfaces_off do.
        let mut p = program(&[(Role::Primary, &[])]);
        let ifaces: std::sync::Arc<[TypeId]> = (0..20)
            .map(|i| p.symbols.intern_type(&format!("LI{i};")).unwrap())
            .collect();
        let object = p.object_type();
        let mut defs = Vec::new();
        for i in 0..20u32 {
            defs.push(ClassDef {
                id: ClassId(0),
                ty: p.symbols.intern_type(&format!("LC{i};")).unwrap(),
                dex: crate::DexId(1),
                def_idx: dexrs_format::ClassDefIdx(i),
                access: dexrs_format::AccessFlags(1),
                superclass: Some(object),
                interfaces: std::sync::Arc::clone(&ifaces),
                source_file: None,
                fields: Box::default(),
                methods: Box::default(),
                duplicates: Box::default(),
            });
        }
        p.commit(
            crate::DexId(1),
            crate::program::Loaded {
                map: crate::DexMap::default(),
                defs,
                anomalies: Vec::new(),
                interface_bytes: ifaces.len() * 4,
            },
        )
        .unwrap();
        // Entry 1 may add 50 reverse edges: two classes and a half.
        let (h, anomalies) = Hierarchy::build(&p.symbols, p.nodes(), object, &[0, 50]);
        assert_eq!(h.list_data.len(), 20, "one list, kept once");
        assert!((0..20).all(|c| h.interfaces(Node(c)).map(|(l, _)| l) == Some(0)));
        assert_eq!(
            h.implementers.get(ifaces[7].index()),
            [ClassId(0), ClassId(1)]
        );
        let left_out: Vec<ClassId> = anomalies
            .iter()
            .filter_map(|a| match a {
                Anomaly::ImplementersTruncated { class, interfaces } => {
                    assert_eq!(*interfaces, 20);
                    Some(*class)
                }
                _ => None,
            })
            .collect();
        assert_eq!(left_out, (2..20).map(ClassId).collect::<Vec<_>>());
        // Subtyping still sees every class's interfaces.
        p.hierarchy = h;
        p.finished = true;
        assert_eq!(p.is_subtype(ty(&p, "LC19;"), ty(&p, "LI19;")), Subtype::Yes);
        assert_eq!(p.is_subtype(ty(&p, "LC19;"), ty(&p, "LC0;")), Subtype::No);
    }
}
