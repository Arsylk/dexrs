//! The init graph of §4.2 (`docs/DEOBF.md`) over the scans, and the searches of it:
//! `during(D)` and the reach of a prefix's calls (§4.6 rule 3).
//!
//! Nodes are the methods of the scanned classes. A method's edges are its calls
//! (`possible_targets`, asked once per named method and kind), the methods it reaches
//! through method handles and `invoke-custom`, and the `<clinit>`s of the classes its
//! instructions initialise (with their superclasses' and superinterfaces' with default
//! methods). The edges unresolved reflection and framework callbacks add are taken after
//! the ordinary ones, one instruction at a time in method and code-unit order, so that the
//! methods each adds are counted (§12.3). A search that reaches an unscanned or native
//! method, an edge to every method, an initialisation whose superclass chain passes the
//! hierarchy bound, or more than [`DURING_LIMIT`] methods answers "every method", which is
//! sound.

use std::collections::{BTreeSet, HashMap, HashSet};

use dexrs_ir::Fuel;
use dexrs_model::{CodeUnit, InvokeKind, MethodId, Program, Role, TypeId};

use super::{ClassData, DURING_LIMIT, Denote, Edge, EnlargeCause};

/// The most types a hierarchy walk visits before it answers conservatively.
pub(crate) const HIERARCHY_LIMIT: usize = 4096;

/// What a node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A scanned method: `(class, method)` index into the scans.
    Scanned(u32, u32),
    /// A method whose code the facts do not see (unscanned, or native): reaching it means
    /// any method may run.
    Opaque,
    /// A method without code that runs nothing (abstract).
    Inert,
}

/// What a search reached.
#[derive(Clone, Debug, Default)]
pub(crate) struct Reach {
    /// Whether every method may run.
    pub everything: bool,
    /// The methods reached (meaningful when not [`everything`](Self::everything)), sorted.
    pub methods: Vec<MethodId>,
    /// The edges that enlarged the set, with the methods each added: method, code unit,
    /// cause, count.
    pub enlarged: Vec<(MethodId, CodeUnit, EnlargeCause, u64)>,
    /// Whether the search did not follow a framework-callback edge that would have added
    /// methods (rule (c) of `trust-statics`, §4.2).
    pub skipped: bool,
}

/// The `<clinit>` nodes an initialisation runs.
#[derive(Clone, Debug)]
pub(crate) enum Chain {
    /// These nodes.
    Nodes(Box<[u32]>),
    /// More superclasses or superinterfaces than a walk visits: any method may run.
    Truncated,
}

/// The init graph.
pub(crate) struct Graph<'a, 'p> {
    program: &'a Program<'p>,
    data: &'a [ClassData],
    ids: Vec<MethodId>,
    kinds: Vec<Kind>,
    /// Per node: whether its class is in a primary entry.
    primary: Vec<bool>,
    index: HashMap<MethodId, u32>,
    targets: HashMap<(MethodId, u8), Box<[u32]>>,
    /// Per call: whether a target is a primary-program method.
    program_calls: HashMap<(MethodId, u8), bool>,
    chains: HashMap<TypeId, Chain>,
    denotes: HashMap<Denote, Denoted>,
    init_denotes: HashMap<Denote, Denoted>,
    callback: Vec<u32>,
    clinits: Vec<u32>,
    /// The framework types some scanned class extends or implements.
    extended: HashSet<TypeId>,
    supers: Supers,
    /// The scanned classes below each type (built on first need).
    subtypes: Option<SubtypeIndex>,
    stamp: Vec<u32>,
    round: u32,
    /// Verified pure 1-arg static `hashCode()` proxies (populated ONLY when `cfg-deobf` is
    /// enabled): when called with a provably `Ljava/lang/String;` argument, the proxy executes
    /// only `String.hashCode()` (zero program overrides).
    hashcode_proxies: HashSet<MethodId>,
}

fn kind_key(k: InvokeKind) -> u8 {
    k as u8
}

impl<'a, 'p> Graph<'a, 'p> {
    /// The graph over `data`. `None` when the fuel runs out.
    pub(crate) fn new(
        program: &'a Program<'p>,
        data: &'a [ClassData],
        cfg_enabled: bool,
        fuel: &mut Fuel,
    ) -> Option<Self> {
        let mut hashcode_proxies = HashSet::new();
        if cfg_enabled {
            for d in data {
                if d.primary && d.unscanned.is_empty() {
                    hashcode_proxies.extend(d.hashcode_proxies.iter().copied());
                }
            }
        }
        let mut g = Self {
            program,
            data,
            ids: Vec::new(),
            kinds: Vec::new(),
            primary: Vec::new(),
            index: HashMap::new(),
            targets: HashMap::new(),
            program_calls: HashMap::new(),
            chains: HashMap::new(),
            denotes: HashMap::new(),
            init_denotes: HashMap::new(),
            callback: Vec::new(),
            clinits: Vec::new(),
            extended: HashSet::new(),
            supers: Supers::default(),
            subtypes: None,
            stamp: Vec::new(),
            round: 0,
            hashcode_proxies,
        };
        for (ci, d) in data.iter().enumerate() {
            fuel.consume(1).ok()?;
            let ci = u32::try_from(ci).ok()?;
            let Some(cd) = program.get_class_by_id(d.class) else {
                continue;
            };
            let unscanned: HashSet<MethodId> = d.unscanned.iter().map(|(m, _)| *m).collect();
            let mut scanned: HashMap<MethodId, u32> = HashMap::new();
            for (k, m) in d.methods.iter().enumerate() {
                scanned.insert(m.id, u32::try_from(k).ok()?);
            }
            for md in &cd.methods {
                fuel.consume(1).ok()?;
                if g.index.contains_key(&md.id) {
                    continue;
                }
                let kind = if let Some(&k) = scanned.get(&md.id) {
                    Kind::Scanned(ci, k)
                } else if unscanned.contains(&md.id) || md.access.is_native() {
                    Kind::Opaque
                } else if md.code.is_some() {
                    // A method with code the scan did not record (its class's scan was not
                    // one scan_class made): opaque.
                    Kind::Opaque
                } else {
                    Kind::Inert
                };
                let n = u32::try_from(g.ids.len()).ok()?;
                g.ids.push(md.id);
                g.kinds.push(kind);
                g.primary.push(program.role(cd.dex) == Role::Primary);
                g.index.insert(md.id, n);
                let name = super::sim::method_name(program, md.id);
                let overrides = match kind {
                    Kind::Scanned(c, k) => data
                        .get(c as usize)
                        .and_then(|d| d.methods.get(k as usize))
                        .is_some_and(|m| m.overrides_framework),
                    // A method the facts do not see may override one.
                    Kind::Opaque => !md.access.is_static(),
                    Kind::Inert => false,
                };
                if name == "<init>" || name == "<clinit>" || overrides {
                    g.callback.push(n);
                }
                if name == "<clinit>" {
                    g.clinits.push(n);
                }
            }
        }
        g.stamp = vec![0; g.ids.len()];
        g.extended = extended_types(program, data, fuel)?;
        Some(g)
    }

    /// The number of methods.
    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }

    /// The node of `m`.
    pub(crate) fn node(&self, m: MethodId) -> Option<u32> {
        self.index.get(&m).copied()
    }

    /// The nodes `possible_targets(m, kind)` gives.
    fn targets_of(&mut self, m: MethodId, kind: InvokeKind, fuel: &mut Fuel) -> Option<Box<[u32]>> {
        if let Some(t) = self.targets.get(&(m, kind_key(kind))) {
            fuel.consume(t.len() as u64).ok()?;
            return Some(t.clone());
        }
        let all = self.program.possible_targets(m, kind);
        fuel.consume(1 + all.len() as u64).ok()?;
        let nodes: Box<[u32]> = all
            .iter()
            .filter_map(|t| self.index.get(t).copied())
            .collect();
        self.targets.insert((m, kind_key(kind)), nodes.clone());
        Some(nodes)
    }

    /// Whether a call of `m` with `kind` may run a primary-program method (§4.7: a
    /// constructor whose calls cannot lets `this` escape nowhere through them). Asked once
    /// per call and kind; `None` when the fuel runs out.
    pub(crate) fn calls_program(
        &mut self,
        m: MethodId,
        kind: InvokeKind,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        fuel.consume(1).ok()?;
        if let Some(&b) = self.program_calls.get(&(m, kind_key(kind))) {
            return Some(b);
        }
        let targets = self.targets_of(m, kind, fuel)?;
        let out = targets
            .iter()
            .any(|&n| self.primary.get(n as usize).copied().unwrap_or(true));
        self.program_calls.insert((m, kind_key(kind)), out);
        Some(out)
    }

    /// The `<clinit>` nodes the initialisation of `ty` runs: its own, its program
    /// superclasses' and its program superinterfaces' that declare default methods.
    pub(crate) fn chain(&mut self, ty: TypeId, fuel: &mut Fuel) -> Option<Chain> {
        if let Some(c) = self.chains.get(&ty) {
            return Some(c.clone());
        }
        let p = self.program;
        let out = match init_classes(p, ty, fuel)? {
            InitClasses::Classes(classes) => {
                let mut out = Vec::new();
                for c in classes {
                    if let Some(cd) = p.class(c) {
                        if let Some(cl) = super::sim::clinit_of(p, cd) {
                            if let Some(n) = self.node(cl) {
                                out.push(n);
                            }
                        }
                    }
                }
                Chain::Nodes(out.into_boxed_slice())
            }
            InitClasses::Truncated => Chain::Truncated,
        };
        self.chains.insert(ty, out.clone());
        Some(out)
    }

    /// The scanned classes a `Sub(t)` denotation covers: `t` and its subtypes, and the
    /// classes whose supertypes are not all known. The index is built on first need, one
    /// walk up from each class. `None` when the fuel runs out.
    fn subtypes_of(&mut self, t: TypeId, fuel: &mut Fuel) -> Option<Vec<TypeId>> {
        if self.subtypes.is_none() {
            let mut index: HashMap<TypeId, Vec<TypeId>> = HashMap::new();
            let mut unknown: Vec<TypeId> = Vec::new();
            for d in self.data {
                fuel.consume(1).ok()?;
                match self.supers.of(self.program, d.ty, fuel)? {
                    Supertypes::Known(sup) => {
                        for &s in sup {
                            index.entry(s).or_default().push(d.ty);
                        }
                    }
                    Supertypes::Unknown => unknown.push(d.ty),
                }
            }
            self.subtypes = Some(SubtypeIndex {
                by_super: index,
                unknown,
            });
        }
        let SubtypeIndex {
            by_super: index,
            unknown,
        } = self.subtypes.as_ref()?;
        let mut out: Vec<TypeId> = index.get(&t).cloned().unwrap_or_default();
        fuel.consume(1 + (out.len() + unknown.len()) as u64).ok()?;
        out.extend(unknown.iter().copied());
        Some(out)
    }

    /// The classes a denotation names. `None` when the fuel runs out.
    fn classes_of(&mut self, d: Denote, fuel: &mut Fuel) -> Option<Classes> {
        Some(match d {
            Denote::Nothing => Classes::These(Vec::new()),
            Denote::All => Classes::All,
            Denote::One(t) => Classes::These(vec![t]),
            Denote::Sub(t) => Classes::These(self.subtypes_of(t, fuel)?),
        })
    }

    /// The nodes an unresolved reflective invocation on classes `d` may reach: every method
    /// of every class it denotes and their initialisations. `None` when the fuel runs out.
    fn denoted(&mut self, d: Denote, fuel: &mut Fuel) -> Option<Denoted> {
        if let Some(t) = self.denotes.get(&d) {
            return Some(t.clone());
        }
        let p = self.program;
        let Classes::These(classes) = self.classes_of(d, fuel)? else {
            self.denotes.insert(d, Denoted::Too);
            return Some(Denoted::Too);
        };
        let mut nodes: BTreeSet<u32> = BTreeSet::new();
        let mut too = false;
        for t in classes {
            if let Some(cd) = p.class(t) {
                for md in &cd.methods {
                    fuel.consume(1).ok()?;
                    if let Some(n) = self.node(md.id) {
                        nodes.insert(n);
                    }
                }
            }
            match self.chain(t, fuel)? {
                Chain::Nodes(ns) => nodes.extend(ns.iter().copied()),
                Chain::Truncated => too = true,
            }
            if too || nodes.len() > DURING_LIMIT {
                too = true;
                break;
            }
        }
        let out = if too {
            Denoted::Too
        } else {
            Denoted::Some(nodes.into_iter().collect())
        };
        self.denotes.insert(d, out.clone());
        Some(out)
    }

    /// The `<clinit>` nodes the initialisation of the classes `d` denotes runs (an
    /// unresolved reflective field access or `Unsafe.allocateInstance`). `None` when the
    /// fuel runs out.
    fn denoted_inits(&mut self, d: Denote, fuel: &mut Fuel) -> Option<Denoted> {
        if let Some(t) = self.init_denotes.get(&d) {
            return Some(t.clone());
        }
        let out = match self.classes_of(d, fuel)? {
            // Every <clinit>: the shared list, which `cross` takes itself.
            Classes::All => Denoted::Too,
            Classes::These(classes) => {
                let mut nodes: BTreeSet<u32> = BTreeSet::new();
                let mut too = false;
                for t in classes {
                    fuel.consume(1).ok()?;
                    match self.chain(t, fuel)? {
                        Chain::Nodes(ns) => nodes.extend(ns.iter().copied()),
                        Chain::Truncated => too = true,
                    }
                    if too || nodes.len() > DURING_LIMIT {
                        too = true;
                        break;
                    }
                }
                if too {
                    Denoted::Too
                } else {
                    Denoted::Some(nodes.into_iter().collect())
                }
            }
        };
        self.init_denotes.insert(d, out.clone());
        Some(out)
    }

    /// A new search: nothing reached yet. With `skip_callbacks` it does not follow the
    /// framework-callback edges of §4.2's first bullet (rule (c) of `trust-statics`, which
    /// `during(D)` and §4.6 rule 3 apply and init-purity does not), and records whether one
    /// would have added methods.
    pub(crate) fn start_with(&mut self, skip_callbacks: bool) -> Search {
        self.round = self.round.wrapping_add(1);
        if self.round == 0 {
            self.stamp.iter_mut().for_each(|s| *s = 0);
            self.round = 1;
        }
        Search {
            set: Vec::new(),
            leaf_proxies: BTreeSet::new(),
            stack: Vec::new(),
            pending: BTreeSet::new(),
            everything: false,
            enlarged: Vec::new(),
            skip_callbacks,
            skipped: false,
        }
    }

    /// Whether `edge` is a callback edge `search` does not follow; records that it skipped
    /// one that would have added methods.
    fn skips(&self, search: &mut Search, edge: &Edge) -> bool {
        if !search.skip_callbacks {
            return false;
        }
        match edge {
            Edge::Callback => {
                search.skipped = true;
                true
            }
            Edge::MaybeCallback(ts) => {
                if ts.iter().any(|t| self.extended.contains(t)) {
                    search.skipped = true;
                }
                true
            }
            _ => false,
        }
    }

    /// Extends `search` (the last one [`start`](Self::start)ed) with the methods `calls`
    /// may run, the `<clinit>`s of the initialisations of `inits` and the edges `extra`
    /// add first, and closes it over the graph. `None` when the fuel runs out.
    pub(crate) fn extend(
        &mut self,
        search: &mut Search,
        calls: &[(MethodId, InvokeKind)],
        inits: &[TypeId],
        extra: &[Edge],
        fuel: &mut Fuel,
    ) -> Option<()> {
        if search.everything {
            return Some(());
        }
        for &(m, k) in calls {
            for t in &self.targets_of(m, k, fuel)? {
                self.visit(search, *t);
            }
        }
        for &ty in inits {
            self.visit_chain(search, ty, fuel)?;
        }
        // The extra edges are the prefix's own: their enlargements are not reported.
        for e in extra {
            if self.skips(search, e) {
                continue;
            }
            self.cross(search, e, fuel)?;
            if search.everything {
                return Some(());
            }
        }
        self.close(search, fuel)
    }

    /// Follows every edge of the reached methods until nothing new is reached.
    fn close(&mut self, search: &mut Search, fuel: &mut Fuel) -> Option<()> {
        let mut current: Option<(MethodId, CodeUnit, EnlargeCause, usize)> = None;
        loop {
            self.drain(search, fuel)?;
            if let Some((m, at, cause, before)) = current.take() {
                let added = if search.everything {
                    self.len().saturating_sub(before)
                } else {
                    search.set.len().saturating_sub(before)
                };
                if added > 0 {
                    search.enlarged.push((m, at, cause, added as u64));
                }
            }
            if search.everything {
                return Some(());
            }
            let Some((m, at, n, k)) = search.pending.pop_first() else {
                return Some(());
            };
            fuel.consume(1).ok()?;
            let Some(edge) = self.edge(n, k) else {
                continue;
            };
            if self.skips(search, &edge) {
                continue;
            }
            let cause = match edge {
                Edge::Reflect(_) | Edge::AllClinits | Edge::Init(_) => EnlargeCause::Reflection,
                Edge::Callback | Edge::MaybeCallback(_) => EnlargeCause::FrameworkCallback,
            };
            current = Some((m, at, cause, search.set.len()));
            self.cross(search, &edge, fuel)?;
        }
    }

    /// The methods reachable from the methods `roots` and from the `<clinit>`s of the
    /// initialisations of `inits`, plus the edges `extra` add first. `None` when the fuel
    /// runs out.
    pub(crate) fn reach(
        &mut self,
        roots: &[u32],
        calls: &[(MethodId, InvokeKind)],
        inits: &[TypeId],
        extra: &[Edge],
        skip_callbacks: bool,
        fuel: &mut Fuel,
    ) -> Option<Reach> {
        let mut search = self.start_with(skip_callbacks);
        for &r in roots {
            self.visit(&mut search, r);
        }
        self.extend(&mut search, calls, inits, extra, fuel)?;
        let mut out = Reach {
            everything: search.everything,
            methods: Vec::new(),
            enlarged: std::mem::take(&mut search.enlarged),
            skipped: search.skipped,
        };
        if !out.everything {
            out.methods = self.methods(&search, 0);
            for &n in &search.leaf_proxies {
                if let Some(&id) = self.ids.get(n as usize) {
                    out.methods.push(id);
                }
            }
            out.methods.sort_unstable();
            out.methods.dedup();
        }
        Some(out)
    }

    /// The methods `search` reached from its `from`-th on, in the order it reached them.
    pub(crate) fn methods(&self, search: &Search, from: usize) -> Vec<MethodId> {
        search
            .set
            .get(from..)
            .unwrap_or(&[])
            .iter()
            .filter_map(|&n| self.ids.get(n as usize).copied())
            .collect()
    }

    /// Edge `k` of node `n`.
    fn edge(&self, n: u32, k: u32) -> Option<Edge> {
        let Kind::Scanned(c, i) = *self.kinds.get(n as usize)? else {
            return None;
        };
        let ms = self.data.get(c as usize)?.methods.get(i as usize)?;
        ms.edges.get(k as usize).map(|(_, e)| e.clone())
    }

    /// Adds the targets of a reflective or callback edge.
    fn cross(&mut self, search: &mut Search, edge: &Edge, fuel: &mut Fuel) -> Option<()> {
        let list: std::borrow::Cow<'_, [u32]> = match edge {
            Edge::Callback => std::borrow::Cow::Owned(std::mem::take(&mut self.callback)),
            Edge::MaybeCallback(ts) => {
                if ts.iter().any(|t| self.extended.contains(t)) {
                    std::borrow::Cow::Owned(std::mem::take(&mut self.callback))
                } else {
                    return Some(());
                }
            }
            Edge::AllClinits => std::borrow::Cow::Owned(std::mem::take(&mut self.clinits)),
            Edge::Reflect(d) => {
                let Denoted::Some(t) = self.denoted(*d, fuel)? else {
                    search.everything = true;
                    return Some(());
                };
                std::borrow::Cow::Owned(t.into_vec())
            }
            Edge::Init(d) => match self.denoted_inits(*d, fuel)? {
                Denoted::Some(t) => std::borrow::Cow::Owned(t.into_vec()),
                Denoted::Too if *d == Denote::All => {
                    std::borrow::Cow::Owned(std::mem::take(&mut self.clinits))
                }
                Denoted::Too => {
                    search.everything = true;
                    return Some(());
                }
            },
        };
        let result = if list.len() > DURING_LIMIT {
            search.everything = true;
            Some(())
        } else {
            let ok = fuel.consume(list.len() as u64).is_ok();
            for n in list.iter() {
                self.visit(search, *n);
            }
            ok.then_some(())
        };
        // Give the shared lists back.
        match edge {
            Edge::Callback | Edge::MaybeCallback(_) => self.callback = list.into_owned(),
            Edge::AllClinits => self.clinits = list.into_owned(),
            Edge::Init(Denote::All) => {
                if self.clinits.is_empty() {
                    self.clinits = list.into_owned();
                }
            }
            Edge::Reflect(_) | Edge::Init(_) => {}
        }
        result
    }

    /// Marks node `n` reached.
    fn visit(&mut self, search: &mut Search, n: u32) {
        let Some(s) = self.stamp.get_mut(n as usize) else {
            return;
        };
        if *s == self.round {
            return;
        }
        *s = self.round;
        search.set.push(n);
        search.stack.push(n);
        if search.set.len() > DURING_LIMIT {
            search.everything = true;
        }
    }

    /// Marks the `<clinit>`s of the initialisation of `ty` reached.
    fn visit_chain(&mut self, search: &mut Search, ty: TypeId, fuel: &mut Fuel) -> Option<()> {
        match self.chain(ty, fuel)? {
            Chain::Nodes(ns) => {
                for &t in &ns {
                    self.visit(search, t);
                }
            }
            Chain::Truncated => search.everything = true,
        }
        Some(())
    }

    /// Follows the ordinary edges of every node on the stack.
    fn drain(&mut self, search: &mut Search, fuel: &mut Fuel) -> Option<()> {
        while let Some(n) = search.stack.pop() {
            if search.everything {
                search.stack.clear();
                return Some(());
            }
            fuel.consume(1).ok()?;
            match self.kinds.get(n as usize).copied() {
                Some(Kind::Opaque) => {
                    search.everything = true;
                    return Some(());
                }
                Some(Kind::Scanned(c, i)) => {
                    let data = self.data;
                    let Some(ms) = data.get(c as usize).and_then(|d| d.methods.get(i as usize))
                    else {
                        continue;
                    };
                    for &(m, k) in &ms.calls {
                        if k == InvokeKind::Static && !self.hashcode_proxies.is_empty() {
                            if let Some(resolved) = resolve_primary_static_target(self.program, m) {
                                if self.hashcode_proxies.contains(&resolved)
                                    && ms.string_only_static_calls.binary_search(&resolved).is_ok()
                                {
                                    // Verified `hashcode_proxy(Object|String)` called with a
                                    // `java.lang.String`: executes only `String.hashCode()`
                                    // (zero program overrides). Record the proxy itself in
                                    // `leaf_proxies` without expanding `Object.hashCode()`.
                                    if let Some(t) = self.node(resolved) {
                                        search.leaf_proxies.insert(t);
                                        if search.set.len() + search.leaf_proxies.len()
                                            > DURING_LIMIT
                                        {
                                            search.everything = true;
                                        }
                                    }
                                    continue;
                                }
                            }
                        }
                        for t in &self.targets_of(m, k, fuel)? {
                            self.visit(search, *t);
                        }
                    }
                    for m in &ms.direct {
                        fuel.consume(1).ok()?;
                        if let Some(t) = self.node(*m) {
                            self.visit(search, t);
                        }
                    }
                    for &ty in &ms.inits {
                        self.visit_chain(search, ty, fuel)?;
                    }
                    for (k, (at, _)) in ms.edges.iter().enumerate() {
                        let k = u32::try_from(k).ok()?;
                        search.pending.insert((ms.id, *at, n, k));
                    }
                }
                Some(Kind::Inert) | None => {}
            }
        }
        Some(())
    }
}

/// The methods a denotation reaches.
#[derive(Clone, Debug)]
enum Denoted {
    /// These nodes.
    Some(Box<[u32]>),
    /// More than a search keeps: every method.
    Too,
}

/// Resolves a static `MethodId` to its primary program definition `MethodId`, if any.
fn resolve_primary_static_target(program: &Program<'_>, mid: MethodId) -> Option<MethodId> {
    match program.resolve_method(mid, InvokeKind::Static) {
        dexrs_model::Resolution::Defined { class, def }
        | dexrs_model::Resolution::DefinedInSuper {
            found: class, def, ..
        } => {
            let cd = program.get_class_by_id(class)?;
            if program.role(cd.dex) != Role::Primary {
                return None;
            }
            Some(cd.methods.get(def)?.id)
        }
        _ => None,
    }
}

/// The state of one search of the init graph.
pub(crate) struct Search {
    set: Vec<u32>,
    leaf_proxies: BTreeSet<u32>,
    stack: Vec<u32>,
    pending: BTreeSet<(MethodId, CodeUnit, u32, u32)>,
    everything: bool,
    enlarged: Vec<(MethodId, CodeUnit, EnlargeCause, u64)>,
    skip_callbacks: bool,
    skipped: bool,
}

impl Search {
    /// Whether every method may run.
    pub(crate) fn everything(&self) -> bool {
        self.everything
    }

    /// The number of methods reached so far.
    pub(crate) fn len(&self) -> usize {
        self.set.len()
    }
}

/// The supertypes of types, cached: the type, its superclasses and its superinterfaces,
/// transitively (the hierarchy walks of the denotation tests, §4.2, §4.3).
#[derive(Debug, Default)]
pub(crate) struct Supers {
    /// Per type: its supertypes.
    cache: HashMap<TypeId, Walk>,
}

/// What a walk up from a type found.
#[derive(Debug)]
enum Walk {
    /// Every supertype, the type included.
    Known(Box<[TypeId]>),
    /// Not every supertype is known.
    Unknown,
}

/// The supertypes of a type.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Supertypes<'a> {
    /// These, the type included.
    Known(&'a [TypeId]),
    /// Not all known (a type that neither an entry nor the framework set defines, or more
    /// than [`HIERARCHY_LIMIT`]): the type may be a subtype of anything.
    Unknown,
}

/// The classes a denotation names.
enum Classes {
    /// These.
    These(Vec<TypeId>),
    /// Every class.
    All,
}

/// The scanned classes below each type.
struct SubtypeIndex {
    /// Per type: the scanned classes that are subtypes of it.
    by_super: HashMap<TypeId, Vec<TypeId>>,
    /// The scanned classes whose supertypes are not all known.
    unknown: Vec<TypeId>,
}

impl Supers {
    /// The supertypes of `ty`. `None` when the fuel runs out.
    pub(crate) fn of(
        &mut self,
        program: &Program<'_>,
        ty: TypeId,
        fuel: &mut Fuel,
    ) -> Option<Supertypes<'_>> {
        let walked = match self.cache.entry(ty) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(walk_supers(program, ty, fuel)?)
            }
        };
        Some(match walked {
            Walk::Known(sup) => Supertypes::Known(sup),
            Walk::Unknown => Supertypes::Unknown,
        })
    }
}

/// The supertypes of `ty`, the type included (see [`Supers::of`]). `None` when the fuel
/// runs out.
fn walk_supers(program: &Program<'_>, ty: TypeId, fuel: &mut Fuel) -> Option<Walk> {
    let object = program.symbols().lookup_type("Ljava/lang/Object;");
    let mut seen: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack = vec![ty];
    while let Some(t) = stack.pop() {
        fuel.consume(1).ok()?;
        if !seen.insert(t) {
            continue;
        }
        if seen.len() > HIERARCHY_LIMIT {
            return Some(Walk::Unknown);
        }
        if let Some(cd) = program.class(t) {
            stack.extend(cd.superclass);
            stack.extend(cd.interfaces.iter().copied());
        } else if let Some(decl) = program.class_decl(t) {
            stack.extend(decl.superclass);
            stack.extend(decl.interfaces.iter().copied());
        } else if Some(t) != object {
            return Some(Walk::Unknown);
        }
    }
    Some(Walk::Known(seen.into_iter().collect()))
}

/// Whether interface `cd` declares a default method (an instance method with code).
pub(crate) fn has_defaults(cd: &dexrs_model::ClassDef) -> bool {
    cd.is_interface()
        && cd
            .methods
            .iter()
            .any(|m| !m.access.is_static() && !m.access.is_abstract() && m.code.is_some())
}

/// The program classes whose `<clinit>` an initialisation runs.
pub(crate) enum InitClasses {
    /// These, in order.
    Classes(Vec<TypeId>),
    /// More superclasses or superinterfaces than a walk visits.
    Truncated,
}

/// The program classes whose `<clinit>` the initialisation of `ty` runs (JLS §12.4.2 step
/// 7): for a class its superclasses, nearest last, and the superinterfaces that declare
/// default methods, then the class; for an interface only itself.
pub(crate) fn init_classes(
    program: &Program<'_>,
    ty: TypeId,
    fuel: &mut Fuel,
) -> Option<InitClasses> {
    let Some(cd) = program.class(ty) else {
        return Some(InitClasses::Classes(Vec::new()));
    };
    if cd.is_interface() {
        return Some(InitClasses::Classes(vec![ty]));
    }
    let mut chain: Vec<TypeId> = vec![ty];
    let mut supers = program.superclass_chain(ty);
    for s in supers.by_ref().take(HIERARCHY_LIMIT) {
        fuel.consume(1).ok()?;
        if program.class(s).is_some() {
            chain.push(s);
        }
    }
    if supers.next().is_some() {
        return Some(InitClasses::Truncated);
    }
    chain.reverse();
    let mut out: Vec<TypeId> = Vec::new();
    let mut seen: HashSet<TypeId> = HashSet::new();
    let mut steps = 0usize;
    for c in chain {
        // The superinterfaces with default methods of each class in the chain.
        let mut stack: Vec<TypeId> = program
            .class(c)
            .map(|d| d.interfaces.iter().rev().copied().collect())
            .unwrap_or_default();
        let mut ifaces = Vec::new();
        while let Some(i) = stack.pop() {
            steps += 1;
            fuel.consume(1).ok()?;
            if steps > HIERARCHY_LIMIT {
                return Some(InitClasses::Truncated);
            }
            if !seen.insert(i) {
                continue;
            }
            if let Some(id) = program.class(i) {
                if has_defaults(id) {
                    ifaces.push(i);
                }
                stack.extend(id.interfaces.iter().rev().copied());
            }
        }
        out.extend(ifaces);
        out.push(c);
    }
    Some(InitClasses::Classes(out))
}

/// The framework types some scanned class extends or implements, directly or through other
/// types (§4.2: a reference of such a type may be a program object).
fn extended_types(
    program: &Program<'_>,
    data: &[ClassData],
    fuel: &mut Fuel,
) -> Option<HashSet<TypeId>> {
    let mut seen: HashSet<TypeId> = HashSet::new();
    let mut out: HashSet<TypeId> = HashSet::new();
    let mut stack: Vec<TypeId> = Vec::new();
    for d in data {
        if let Some(cd) = program.class(d.ty) {
            stack.extend(cd.superclass);
            stack.extend(cd.interfaces.iter().copied());
        }
    }
    while let Some(t) = stack.pop() {
        fuel.consume(1).ok()?;
        if !seen.insert(t) {
            continue;
        }
        if let Some(cd) = program.class(t) {
            stack.extend(cd.superclass);
            stack.extend(cd.interfaces.iter().copied());
        } else {
            out.insert(t);
            if let Some(decl) = program.class_decl(t) {
                stack.extend(decl.superclass);
                stack.extend(decl.interfaces.iter().copied());
            }
        }
    }
    Some(out)
}
