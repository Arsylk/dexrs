//! Reference resolution: which definition a method or field reference
//! names, which methods override which, and where a virtual call can go.
//!
//! Lookups follow ART, whose rules are the JVM's (JVMS 5.4.3) with
//! Dalvik's details:
//!
//! - A method reference whose class is an interface is looked up as an
//!   interface method: the interface's own methods, then the methods of its
//!   superinterfaces, then the public instance methods of
//!   `java.lang.Object`. Any other class reference is looked up as a class
//!   method: the class and its superclasses, then the instance methods of
//!   their superinterfaces (default methods). Among superinterface methods
//!   the maximally specific one wins, a non-abstract one if exactly one is.
//!   Static and private interface methods are never inherited, and neither
//!   is a private method of a superclass: as in ART's `FindClassMethod`, an
//!   interface method copied into a class below it wins over it.
//! - The invoke kind is checked against the reference's class first, as
//!   ART's `CheckInvokeClassMismatch` does: `invoke-interface` must name an
//!   interface and `invoke-virtual` a class or an array type. (ART also
//!   holds `invoke-direct` to a class in files before version 037; a
//!   reference does not say which file it comes from, so that rule is not
//!   applied.)
//! - A field reference looks at the class's own fields, then its interfaces
//!   (depth first, in declaration order), then its superclass the same way.
//! - The invoke kind does not steer the lookup, as in ART; it decides
//!   whether the method found can be invoked that way. A method that the
//!   runtime would refuse with `IncompatibleClassChangeError`, such as an
//!   instance method under `invoke-static`, resolves to
//!   [`Resolution::Unresolved`].
//!
//! A lookup stops at the first type that no entry defines, since that type
//! may declare the member: the result is
//! [`ExternalKind::Unknown`]. That includes `java.lang.Object` when no
//! entry defines it, so a member not found below it is never claimed
//! missing. A cyclic hierarchy is treated the same way where its chain is
//! cut.

use dexrs_insn::Opcode;

use crate::hierarchy::{ChainEnd, Stack, Visited};
use crate::ids::{ClassId, FieldId, MethodId, ProtoId, StringId, TypeId};
use crate::program::{ClassDef, MethodDef, Program, Role};

/// How a method is invoked. Shared with the IR, which takes it from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InvokeKind {
    /// `invoke-virtual` and `invoke-virtual/range`.
    Virtual,
    /// `invoke-super` and `invoke-super/range`.
    Super,
    /// `invoke-direct` and `invoke-direct/range`.
    Direct,
    /// `invoke-static` and `invoke-static/range`.
    Static,
    /// `invoke-interface` and `invoke-interface/range`.
    Interface,
    /// `invoke-polymorphic` and `invoke-polymorphic/range`.
    Polymorphic,
    /// `invoke-custom` and `invoke-custom/range`, whose target is a call site.
    Custom,
}

impl InvokeKind {
    /// The kind of an invoke opcode, `None` for any other opcode.
    #[must_use]
    pub const fn of(op: Opcode) -> Option<Self> {
        match op {
            Opcode::InvokeVirtual | Opcode::InvokeVirtualRange => Some(Self::Virtual),
            Opcode::InvokeSuper | Opcode::InvokeSuperRange => Some(Self::Super),
            Opcode::InvokeDirect | Opcode::InvokeDirectRange => Some(Self::Direct),
            Opcode::InvokeStatic | Opcode::InvokeStaticRange => Some(Self::Static),
            Opcode::InvokeInterface | Opcode::InvokeInterfaceRange => Some(Self::Interface),
            Opcode::InvokePolymorphic | Opcode::InvokePolymorphicRange => Some(Self::Polymorphic),
            Opcode::InvokeCustom | Opcode::InvokeCustomRange => Some(Self::Custom),
            _ => None,
        }
    }

    /// The kind's name as the opcode spells it: `virtual`, `super`, ...
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Virtual => "virtual",
            Self::Super => "super",
            Self::Direct => "direct",
            Self::Static => "static",
            Self::Interface => "interface",
            Self::Polymorphic => "polymorphic",
            Self::Custom => "custom",
        }
    }

    /// Whether the call is dispatched on the receiver's class at run time.
    #[must_use]
    pub const fn is_dispatched(self) -> bool {
        matches!(self, Self::Virtual | Self::Interface | Self::Polymorphic)
    }
}

impl std::fmt::Display for InvokeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Where a member that the program's primary code does not define lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExternalKind {
    /// In a class of an entry added with [`Role::Framework`].
    Framework,
    /// In a class of an entry added with [`Role::Library`].
    Library,
    /// Beyond a type that no entry defines (or a cycle), which may declare it.
    Unknown,
}

/// What a method or field reference resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resolution {
    /// Declared by the reference's own class, a class of a primary entry.
    /// `def` indexes its [`ClassDef::methods`] or [`ClassDef::fields`].
    Defined {
        /// The class.
        class: ClassId,
        /// The member's position in the class's member list.
        def: usize,
    },
    /// Inherited: declared by a supertype of the reference's class, a class
    /// of a primary entry.
    DefinedInSuper {
        /// The class the reference names.
        declared: TypeId,
        /// The class that declares the member.
        found: ClassId,
        /// The member's position in that class's member list.
        def: usize,
    },
    /// Declared outside the primary code, or possibly beyond what the
    /// loaded entries define. [`Program::resolve_method_def`] and
    /// [`Program::resolve_field_def`] give a framework or library
    /// definition.
    External {
        /// Where.
        kind: ExternalKind,
    },
    /// The reference's class and every supertype that could declare the
    /// member are defined and none does, or the member found cannot be
    /// invoked with the given kind.
    Unresolved,
}

/// The outcome of a lookup, before it is classified by role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lookup {
    Found { class: ClassId, def: usize },
    External,
    NotFound,
}

/// Whether a method can be inherited from an interface or override another:
/// an instance method that is neither private nor a constructor.
fn is_overridable(m: &MethodDef) -> bool {
    !(m.access.is_static() || m.access.is_private() || m.access.is_constructor())
}

/// ART's notion of a direct method: static, private or a constructor.
fn is_direct(m: &MethodDef) -> bool {
    !is_overridable(m)
}

impl Program<'_> {
    /// The position of method (`name`, `proto`) in the methods of class
    /// `class` of type `ty`, if it declares it.
    fn declared_method(
        &self,
        class: ClassId,
        ty: TypeId,
        name: StringId,
        proto: ProtoId,
    ) -> Option<usize> {
        let m = self.symbols.find_method(ty, name, proto)?;
        match self.method_slots.get(m.index())?.get()? {
            (c, i) if c == class => Some(i),
            _ => None,
        }
    }

    /// The position of field (`name`, `fty`) in the fields of class `class`.
    fn declared_field(
        &self,
        class: ClassId,
        ty: TypeId,
        name: StringId,
        fty: TypeId,
    ) -> Option<usize> {
        let f = self.symbols.find_field(ty, name, fty)?;
        match self.field_slots.get(f.index())?.get()? {
            (c, i) if c == class => Some(i),
            _ => None,
        }
    }

    fn method_at(&self, class: ClassId, def: usize) -> Option<&MethodDef> {
        self.classes.get(class)?.methods.get(def)
    }

    /// The position of an inheritable method (`name`, `proto`) that interface
    /// `class` of type `ty` declares: not static, not private.
    fn interface_method(
        &self,
        class: ClassId,
        ty: TypeId,
        name: StringId,
        proto: ProtoId,
    ) -> Option<usize> {
        let cd = self.classes.get(class)?;
        if !cd.is_interface() {
            return None;
        }
        let i = self.declared_method(class, ty, name, proto)?;
        cd.methods.get(i).filter(|m| is_overridable(m)).map(|_| i)
    }

    /// The interface list of class `c` the first time a walk that keeps
    /// `lists` meets it, empty afterwards: a list shared by many classes
    /// is walked once.
    fn fresh_interfaces(&self, c: ClassId, lists: &mut Visited) -> &[TypeId] {
        match self.hierarchy.interfaces(c) {
            Some((l, list)) if lists.insert(l) => list,
            _ => &[],
        }
    }

    /// Adds class `from` and every supertype of it to `visited` and
    /// `lists`. False when one of them is a type no entry defines (other
    /// than `java.lang.Object` as a superclass), whose interfaces are
    /// unknown.
    fn mark_supertypes(&self, from: ClassId, visited: &mut Visited, lists: &mut Visited) -> bool {
        let mut known = true;
        visited.insert(from.0);
        let mut stack = Stack::new(from);
        stack.push(from);
        while let Some(c) = stack.pop() {
            let Some(def) = self.classes.get(c) else {
                continue;
            };
            for &t in self
                .fresh_interfaces(c, lists)
                .iter()
                .chain(def.superclass.iter())
            {
                match self.classes.id_of(t) {
                    Some(next) => {
                        if visited.insert(next.0) {
                            stack.push(next);
                        }
                    }
                    None if t == self.object && def.superclass == Some(t) => {}
                    None => known = false,
                }
            }
        }
        known
    }

    /// The superinterface methods (`name`, `proto`) of class `start` (and of
    /// its superclasses when `with_superclasses`), reduced to the maximally
    /// specific one. With `stop`, the superclass walk ends below class
    /// `stop`, and the interfaces that `stop` or its supertypes implement
    /// are left out: what ART copies into the classes from `start` up to
    /// `stop`.
    fn superinterface_lookup(
        &self,
        start: ClassId,
        with_superclasses: bool,
        name: StringId,
        proto: ProtoId,
        stop: Option<ClassId>,
    ) -> Lookup {
        let mut visited = Visited::new();
        let mut lists = Visited::new();
        visited.insert(start.0);
        if let Some(stop) = stop {
            if !self.mark_supertypes(stop, &mut visited, &mut lists) {
                return Lookup::External;
            }
        }
        let mut stack = Stack::new(start);
        stack.push(start);
        let mut candidates: Vec<(ClassId, usize)> = Vec::new();
        while let Some(c) = stack.pop() {
            let Some(def) = self.classes.get(c) else {
                continue;
            };
            let walk_super = with_superclasses && !def.is_interface();
            let supers = self
                .fresh_interfaces(c, &mut lists)
                .iter()
                .rev()
                .chain(def.superclass.iter().filter(|_| walk_super));
            for &t in supers {
                let Some(next) = self.classes.id_of(t) else {
                    if t == self.object && def.superclass == Some(t) {
                        // Object holds no interfaces; a missing Object does not hide any.
                        continue;
                    }
                    return Lookup::External;
                };
                if !visited.insert(next.0) {
                    continue;
                }
                if let Some(i) = self.interface_method(next, t, name, proto) {
                    candidates.push((next, i));
                }
                stack.push(next);
            }
        }
        self.most_specific(&candidates)
    }

    /// The maximally specific of interface method candidates: the only
    /// non-abstract one among those whose interface no other candidate's
    /// interface extends, else the first of those. One walk up from all
    /// candidates finds the interfaces that some candidate extends, so the
    /// cost is linear in the hierarchy above them, however many there are.
    fn most_specific(&self, candidates: &[(ClassId, usize)]) -> Lookup {
        let mut above = Visited::new();
        if candidates.len() > 1 {
            let mut lists = Visited::new();
            let mut stack = Stack::new(ClassId(0));
            for &(c, _) in candidates {
                stack.push(c);
            }
            while let Some(c) = stack.pop() {
                let Some(def) = self.classes.get(c) else {
                    continue;
                };
                for &t in self
                    .fresh_interfaces(c, &mut lists)
                    .iter()
                    .chain(def.superclass.iter())
                {
                    if let Some(next) = self.classes.id_of(t) {
                        if above.insert(next.0) {
                            stack.push(next);
                        }
                    }
                }
            }
        }
        let mut maximal = candidates
            .iter()
            .copied()
            .filter(|&(c, _)| !above.contains(c.0));
        let first = maximal.clone().next();
        let mut concrete = maximal.by_ref().filter(|&(c, i)| {
            self.method_at(c, i)
                .is_some_and(|m| !m.access.is_abstract())
        });
        let pick = match (concrete.next(), concrete.next()) {
            (Some(only), None) => Some(only),
            _ => first,
        };
        match pick {
            Some((class, def)) => Lookup::Found { class, def },
            None => Lookup::NotFound,
        }
    }

    /// Class method lookup from the class type `start`, as ART's
    /// `FindClassMethod`: the class, its superclasses, then the interface
    /// methods it inherits. A private method of a superclass is not
    /// inherited: an interface method that ART copies into a class below it
    /// (a default or miranda method) wins over it, and only without one is
    /// the private method the answer.
    fn class_method_lookup(&self, start: TypeId, name: StringId, proto: ProtoId) -> Lookup {
        let Some(first) = self.classes.id_of(start) else {
            return Lookup::External;
        };
        if let Some(def) = self.declared_method(first, start, name, proto) {
            return Lookup::Found { class: first, def };
        }
        let mut chain = self.superclass_chain(start);
        for t in &mut chain {
            let Some(class) = self.classes.id_of(t) else {
                return Lookup::External;
            };
            let Some(def) = self.declared_method(class, t, name, proto) else {
                continue;
            };
            let private = self
                .method_at(class, def)
                .is_some_and(|m| m.access.is_private());
            if !private {
                return Lookup::Found { class, def };
            }
            return match self.superinterface_lookup(first, true, name, proto, Some(class)) {
                Lookup::NotFound => Lookup::Found { class, def },
                copied => copied,
            };
        }
        if chain.end() != Some(ChainEnd::Root) {
            return Lookup::External;
        }
        self.superinterface_lookup(first, true, name, proto, None)
    }

    /// Interface method lookup in interface `iface` of type `ty`, in ART's
    /// order: declared, superinterfaces, then `java.lang.Object`.
    fn interface_method_lookup(
        &self,
        iface: ClassId,
        ty: TypeId,
        name: StringId,
        proto: ProtoId,
    ) -> Lookup {
        if let Some(def) = self.declared_method(iface, ty, name, proto) {
            return Lookup::Found { class: iface, def };
        }
        match self.superinterface_lookup(iface, false, name, proto, None) {
            Lookup::NotFound => {}
            other => return other,
        }
        let Some(object) = self.classes.id_of(self.object) else {
            return Lookup::External;
        };
        match self.declared_method(object, self.object, name, proto) {
            Some(def)
                if self
                    .method_at(object, def)
                    .is_some_and(|m| m.access.is_public() && !m.access.is_static()) =>
            {
                Lookup::Found { class: object, def }
            }
            _ => Lookup::NotFound,
        }
    }

    /// The lookup of method reference `m`, with the kind checks applied.
    fn method_lookup(&self, m: MethodId, kind: InvokeKind) -> Lookup {
        let Some(sym) = self.symbols.get_method(m) else {
            return Lookup::NotFound;
        };
        if !self.finished {
            return Lookup::External;
        }
        let s = &self.symbols;
        let start = sym.class;
        let found = if s.is_array(start) {
            // ART counts an array type as a class, which invoke-interface
            // cannot name; its methods are java.lang.Object's.
            if kind == InvokeKind::Interface {
                return Lookup::NotFound;
            }
            self.class_method_lookup(self.object, sym.name, sym.proto)
        } else if !s.is_class(start) {
            return Lookup::NotFound;
        } else {
            match self.classes.of_type(start) {
                None => return Lookup::External,
                Some(def) => {
                    // ART's CheckInvokeClassMismatch, before any lookup:
                    // invoke-interface names an interface, invoke-virtual a
                    // class. (Before version 037 invoke-direct names a class
                    // too; a reference does not say which file it is from.)
                    let mismatch = match kind {
                        InvokeKind::Interface => !def.is_interface(),
                        InvokeKind::Virtual | InvokeKind::Polymorphic => def.is_interface(),
                        _ => false,
                    };
                    if mismatch {
                        return Lookup::NotFound;
                    }
                    if def.is_interface() {
                        self.interface_method_lookup(def.id, start, sym.name, sym.proto)
                    } else {
                        self.class_method_lookup(start, sym.name, sym.proto)
                    }
                }
            }
        };
        match found {
            Lookup::Found { class, def } if !self.invokable(kind, class, def) => Lookup::NotFound,
            other => other,
        }
    }

    /// Whether method `def` of `class`, found for a reference whose class
    /// passed the class check of `kind`, can be invoked with `kind` (ART's
    /// `CheckIncompatibleClassChange`).
    fn invokable(&self, kind: InvokeKind, class: ClassId, def: usize) -> bool {
        let (Some(cd), Some(md)) = (self.classes.get(class), self.method_at(class, def)) else {
            return false;
        };
        let is_static = md.access.is_static();
        match kind {
            InvokeKind::Static => is_static,
            InvokeKind::Direct => is_direct(md) && !is_static,
            // The reference names a class, so an interface method found for
            // it is the copy ART makes in the class (a default or miranda
            // method), which is virtual.
            InvokeKind::Virtual | InvokeKind::Polymorphic => !is_direct(md),
            InvokeKind::Super => !is_static && !md.access.is_constructor(),
            InvokeKind::Interface => !is_direct(md) && (cd.is_interface() || cd.ty == self.object),
            InvokeKind::Custom => true,
        }
    }

    /// Classifies a found member by the role of its entry.
    fn classify(&self, declared: TypeId, lookup: Lookup) -> Resolution {
        match lookup {
            Lookup::Found { class, def } => {
                let Some(cd) = self.classes.get(class) else {
                    return Resolution::Unresolved;
                };
                match self.role(cd.dex) {
                    Role::Primary if self.classes.id_of(declared) == Some(class) => {
                        Resolution::Defined { class, def }
                    }
                    Role::Primary => Resolution::DefinedInSuper {
                        declared,
                        found: class,
                        def,
                    },
                    Role::Framework => Resolution::External {
                        kind: ExternalKind::Framework,
                    },
                    Role::Library => Resolution::External {
                        kind: ExternalKind::Library,
                    },
                }
            }
            Lookup::External => Resolution::External {
                kind: ExternalKind::Unknown,
            },
            Lookup::NotFound => Resolution::Unresolved,
        }
    }

    /// Resolves method reference `m` as invoked with `kind`; see the module
    /// documentation for the lookup order. Before [`finish`](Self::finish)
    /// every reference resolves to [`ExternalKind::Unknown`].
    #[must_use]
    pub fn resolve_method(&self, m: MethodId, kind: InvokeKind) -> Resolution {
        let declared = self.symbols.get_method(m).map(|s| s.class);
        match declared {
            Some(declared) => self.classify(declared, self.method_lookup(m, kind)),
            None => Resolution::Unresolved,
        }
    }

    /// The definition [`resolve_method`](Self::resolve_method) found, in an
    /// entry of any role: the class and the method's position in its
    /// [`ClassDef::methods`].
    #[must_use]
    pub fn resolve_method_def(&self, m: MethodId, kind: InvokeKind) -> Option<(ClassId, usize)> {
        match self.method_lookup(m, kind) {
            Lookup::Found { class, def } => Some((class, def)),
            _ => None,
        }
    }

    /// The fields (`name`, `fty`) of the interfaces of class `class`, depth
    /// first in declaration order.
    fn interface_field_lookup(&self, class: ClassId, name: StringId, fty: TypeId) -> Lookup {
        let mut visited = Visited::new();
        let mut lists = Visited::new();
        let mut stack = Stack::new(self.object);
        for &t in self.fresh_interfaces(class, &mut lists).iter().rev() {
            stack.push(t);
        }
        while let Some(t) = stack.pop() {
            let Some(c) = self.classes.id_of(t) else {
                return Lookup::External;
            };
            if !visited.insert(c.0) {
                continue;
            }
            if let Some(def) = self.declared_field(c, t, name, fty) {
                return Lookup::Found { class: c, def };
            }
            for &t in self.fresh_interfaces(c, &mut lists).iter().rev() {
                stack.push(t);
            }
        }
        Lookup::NotFound
    }

    fn field_lookup(&self, f: FieldId) -> Lookup {
        let Some(sym) = self.symbols.get_field(f) else {
            return Lookup::NotFound;
        };
        if !self.finished {
            return Lookup::External;
        }
        if !self.symbols.is_class(sym.class) {
            return Lookup::NotFound;
        }
        let at_class = |t: TypeId| -> Lookup {
            let Some(class) = self.classes.id_of(t) else {
                return Lookup::External;
            };
            if let Some(def) = self.declared_field(class, t, sym.name, sym.ty) {
                return Lookup::Found { class, def };
            }
            self.interface_field_lookup(class, sym.name, sym.ty)
        };
        match at_class(sym.class) {
            Lookup::NotFound => {}
            other => return other,
        }
        let mut chain = self.superclass_chain(sym.class);
        for t in &mut chain {
            match at_class(t) {
                Lookup::NotFound => {}
                other => return other,
            }
        }
        if chain.end() == Some(ChainEnd::Root) {
            Lookup::NotFound
        } else {
            Lookup::External
        }
    }

    /// Resolves field reference `f`; see the module documentation.
    #[must_use]
    pub fn resolve_field(&self, f: FieldId) -> Resolution {
        let declared = self.symbols.get_field(f).map(|s| s.class);
        match declared {
            Some(declared) => self.classify(declared, self.field_lookup(f)),
            None => Resolution::Unresolved,
        }
    }

    /// The definition [`resolve_field`](Self::resolve_field) found, in an
    /// entry of any role: the class and the field's position in its
    /// [`ClassDef::fields`].
    #[must_use]
    pub fn resolve_field_def(&self, f: FieldId) -> Option<(ClassId, usize)> {
        match self.field_lookup(f) {
            Lookup::Found { class, def } => Some((class, def)),
            _ => None,
        }
    }

    /// The methods that override method `m` in the defined subtypes of its
    /// class, nearest first: instance methods with the same name and
    /// prototype, honouring package-private access (an overrider in another
    /// package overrides a package-private method only through a public or
    /// protected overrider in between). Nothing overrides a static or
    /// private method or a constructor. When `m`'s class does not declare
    /// it, its access is unknown and it is taken to be overridable from
    /// anywhere; when the class is an interface, or no entry defines it, the
    /// implementers of the class are searched as well as its subclasses.
    #[must_use]
    pub fn overrides_of(&self, m: MethodId) -> Vec<MethodId> {
        let Some(sym) = self.symbols.get_method(m) else {
            return Vec::new();
        };
        let declaration = self
            .method_def(m)
            .and_then(|(cd, i)| cd.methods.get(i).map(|md| (cd, *md)));
        // An undefined class may be an interface: its implementers count too.
        let is_interface = self
            .classes
            .of_type(sym.class)
            .is_none_or(ClassDef::is_interface);
        let open = match declaration {
            Some((cd, md)) => {
                if !is_overridable(&md) {
                    return Vec::new();
                }
                md.access.is_public() || md.access.is_protected() || cd.is_interface()
            }
            None => true,
        };
        let package = self.symbols.package(sym.class);
        let mut out = Vec::new();
        let mut visited = Visited::new();
        // On a cyclic hierarchy the walk comes back to m's own class, which
        // does not override m.
        if let Some(own) = self.classes.id_of(sym.class) {
            visited.insert(own.0);
        }
        let mut queue = std::collections::VecDeque::new();
        queue.push_back((sym.class, open));
        while let Some((ty, open)) = queue.pop_front() {
            let children = self
                .subclasses(ty)
                .iter()
                .chain(self.implementers(ty).iter().filter(|_| is_interface));
            for &c in children {
                if !visited.insert(c.0) {
                    continue;
                }
                let Some(cd) = self.classes.get(c) else {
                    continue;
                };
                let mut child_open = open;
                let overrider = self
                    .declared_method(c, cd.ty, sym.name, sym.proto)
                    .and_then(|i| cd.methods.get(i))
                    .filter(|md| {
                        is_overridable(md) && (open || self.symbols.package(cd.ty) == package)
                    });
                if let Some(md) = overrider {
                    out.push(md.id);
                    child_open |= md.access.is_public() || md.access.is_protected();
                }
                queue.push_back((cd.ty, child_open));
            }
        }
        out
    }

    /// The methods that method `m` overrides, nearest first: up its class's
    /// superclass chain, then the interface methods it implements from every
    /// superinterface. Stops at the first supertype that no entry defines.
    /// Empty when `m` is not a method some defined class declares, or is
    /// static, private or a constructor.
    #[must_use]
    pub fn overridden_by(&self, m: MethodId) -> Vec<MethodId> {
        let Some((cd, i)) = self.method_def(m) else {
            return Vec::new();
        };
        let Some(md) = cd.methods.get(i) else {
            return Vec::new();
        };
        if !is_overridable(md) {
            return Vec::new();
        }
        let Some(sym) = self.symbols.get_method(m) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut reach = vec![self.symbols.package(cd.ty)];
        if !cd.is_interface() {
            for t in self.superclass_chain(cd.ty) {
                let Some(c) = self.classes.id_of(t) else {
                    break;
                };
                let Some(found) = self
                    .declared_method(c, t, sym.name, sym.proto)
                    .and_then(|i| self.method_at(c, i))
                else {
                    continue;
                };
                if !is_overridable(found) {
                    continue;
                }
                let package = self.symbols.package(t);
                if found.access.is_public()
                    || found.access.is_protected()
                    || reach.contains(&package)
                {
                    out.push(found.id);
                    if !reach.contains(&package) {
                        reach.push(package);
                    }
                }
            }
        }
        // Interface methods, from the class and every superclass.
        let mut visited = Visited::new();
        visited.insert(cd.id.0);
        let mut stack = vec![cd.id];
        let mut lists = Visited::new();
        while let Some(c) = stack.pop() {
            let Some(def) = self.classes.get(c) else {
                continue;
            };
            let listed = self.fresh_interfaces(c, &mut lists);
            for &t in listed.iter().rev().chain(def.superclass.iter()) {
                let Some(next) = self.classes.id_of(t) else {
                    continue;
                };
                if !visited.insert(next.0) {
                    continue;
                }
                if let Some(found) = self
                    .interface_method(next, t, sym.name, sym.proto)
                    .and_then(|i| self.method_at(next, i))
                {
                    out.push(found.id);
                }
                stack.push(next);
            }
        }
        out
    }

    /// The method that a call dispatched on an instance of class `class`
    /// selects (JVMS 5.4.6): the nearest declaration in its superclass
    /// chain, else the maximally specific default method.
    fn select(&self, class: ClassId, name: StringId, proto: ProtoId) -> Lookup {
        let Some(ty) = self.classes.get(class).map(|d| d.ty) else {
            return Lookup::NotFound;
        };
        let pick = |c: ClassId, t: TypeId| -> Option<Lookup> {
            let i = self.declared_method(c, t, name, proto)?;
            let md = self.method_at(c, i)?;
            if !is_overridable(md) {
                return None;
            }
            Some(if md.access.is_abstract() {
                Lookup::NotFound
            } else {
                Lookup::Found { class: c, def: i }
            })
        };
        if let Some(found) = pick(class, ty) {
            return found;
        }
        let mut chain = self.superclass_chain(ty);
        for t in &mut chain {
            let Some(c) = self.classes.id_of(t) else {
                return Lookup::External;
            };
            if let Some(found) = pick(c, t) {
                return found;
            }
        }
        if chain.end() != Some(ChainEnd::Root) {
            return Lookup::External;
        }
        match self.superinterface_lookup(class, true, name, proto, None) {
            Lookup::Found { class: c, def }
                if self
                    .method_at(c, def)
                    .is_some_and(|m| m.access.is_abstract()) =>
            {
                Lookup::NotFound
            }
            other => other,
        }
    }

    /// The methods a call of `m` with `kind` can reach, by class hierarchy
    /// analysis: for `invoke-static`, `invoke-direct`, `invoke-super` and
    /// `invoke-custom` the resolved method alone; for dispatched calls the
    /// method selected for every concrete defined subtype of the
    /// reference's class.
    ///
    /// `m` itself stands for targets that lie outside the loaded entries. It
    /// is included when the reference's class or a selection reaches a type
    /// that no entry defines, and when the reference's class is an
    /// interface, because classes made at run time (lambdas created through
    /// `invoke-custom`, `java.lang.reflect.Proxy` instances) can implement
    /// any interface. Sorted by id, without duplicates; empty when the
    /// reference does not resolve.
    #[must_use]
    pub fn possible_targets(&self, m: MethodId, kind: InvokeKind) -> Vec<MethodId> {
        let Some(sym) = self.symbols.get_method(m) else {
            return Vec::new();
        };
        let lookup = self.method_lookup(m, kind);
        let resolved = match lookup {
            Lookup::Found { class, def } => self.method_at(class, def).map(|md| md.id),
            Lookup::External => None,
            Lookup::NotFound => return Vec::new(),
        };
        if !kind.is_dispatched() || self.symbols.is_array(sym.class) {
            return vec![resolved.unwrap_or(m)];
        }
        let mut external = resolved.is_none()
            || self
                .classes
                .of_type(sym.class)
                .is_none_or(ClassDef::is_interface);
        let mut out = Vec::new();
        let mut visited = Visited::new();
        let mut receivers: Vec<ClassId> = Vec::new();
        if let Some(c) = self.class_id(sym.class) {
            visited.insert(c.0);
            receivers.push(c);
        }
        let mut stack = vec![sym.class];
        while let Some(ty) = stack.pop() {
            for &c in self.subclasses(ty).iter().chain(self.implementers(ty)) {
                if visited.insert(c.0) {
                    receivers.push(c);
                    if let Some(cd) = self.classes.get(c) {
                        stack.push(cd.ty);
                    }
                }
            }
        }
        for c in receivers {
            let Some(cd) = self.classes.get(c) else {
                continue;
            };
            if cd.is_abstract() || cd.is_interface() {
                continue;
            }
            match self.select(c, sym.name, sym.proto) {
                Lookup::Found { class, def } => {
                    out.extend(self.method_at(class, def).map(|md| md.id));
                }
                Lookup::External => external = true,
                Lookup::NotFound => {}
            }
        }
        if external {
            out.push(m);
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Role;
    use crate::testing::{
        ABSTRACT, CONSTRUCTOR, FINAL, OBJECT, PRIVATE, PUBLIC, STATIC, class, field_ref, id,
        interface, method_ref, program,
    };

    use InvokeKind::{Direct, Interface, Static, Super, Virtual};

    /// Base, Sub extends Base implements Iface, Leaf extends Sub, Iface,
    /// Iface2 extends Iface; java.lang.Object is not defined.
    fn app() -> (
        Program<'static>,
        impl Fn(&mut Program<'static>, &str, &str) -> MethodId,
    ) {
        let p = program(&[(
            Role::Primary,
            &[
                class("LBase;")
                    .methods(&[
                        ("<init>", "()V", PUBLIC | CONSTRUCTOR),
                        ("foo", "()V", PUBLIC),
                        ("s", "()V", PUBLIC | STATIC),
                        ("priv", "()V", PRIVATE),
                    ])
                    .fields(&[("f", "I", PUBLIC), ("sf", "I", PUBLIC | STATIC)]),
                class("LSub;")
                    .extends("LBase;")
                    .implements(&["LIface;"])
                    .methods(&[("foo", "()V", PUBLIC)]),
                class("LLeaf;").extends("LSub;"),
                interface("LIface;")
                    .methods(&[
                        ("d", "()V", PUBLIC),
                        ("a", "()V", PUBLIC | ABSTRACT),
                        ("st", "()V", PUBLIC | STATIC),
                    ])
                    .fields(&[("K", "I", PUBLIC | STATIC | FINAL)]),
                interface("LIface2;").implements(&["LIface;"]),
            ],
        )]);
        let m =
            |p: &mut Program<'static>, class: &str, name: &str| method_ref(p, class, name, "()V");
        (p, m)
    }

    fn defined(p: &Program<'_>, class: &str, m: MethodId) -> Resolution {
        let c = id(p, class);
        Resolution::Defined {
            class: c,
            def: p.class_by_id(c).method_index(m).unwrap(),
        }
    }

    fn inherited(p: &Program<'_>, declared: &str, found: &str, name: &str) -> Resolution {
        let c = id(p, found);
        let def = p
            .class_by_id(c)
            .methods
            .iter()
            .position(|m| p.symbols.string(p.symbols.method(m.id).name) == name)
            .unwrap();
        Resolution::DefinedInSuper {
            declared: crate::testing::ty(p, declared),
            found: c,
            def,
        }
    }

    const UNKNOWN: Resolution = Resolution::External {
        kind: ExternalKind::Unknown,
    };

    #[test]
    fn inherited_and_static_methods_resolve_up_the_chain() {
        let (mut p, m) = app();
        let leaf_foo = m(&mut p, "LLeaf;", "foo");
        let sub_foo = m(&mut p, "LSub;", "foo");
        let leaf_s = m(&mut p, "LLeaf;", "s");
        let base_foo = m(&mut p, "LBase;", "foo");
        let base_priv = m(&mut p, "LBase;", "priv");
        let base_init = m(&mut p, "LBase;", "<init>");
        p.finish().unwrap();
        assert_eq!(
            p.resolve_method(leaf_foo, Virtual),
            inherited(&p, "LLeaf;", "LSub;", "foo")
        );
        assert_eq!(
            p.resolve_method(sub_foo, Virtual),
            defined(&p, "LSub;", sub_foo)
        );
        assert_eq!(
            p.resolve_method(sub_foo, Super),
            defined(&p, "LSub;", sub_foo)
        );
        assert_eq!(
            p.resolve_method(leaf_s, Static),
            inherited(&p, "LLeaf;", "LBase;", "s")
        );
        assert_eq!(
            p.resolve_method(base_priv, Direct),
            defined(&p, "LBase;", base_priv)
        );
        assert_eq!(
            p.resolve_method(base_init, Direct),
            defined(&p, "LBase;", base_init)
        );
        // What the runtime refuses with IncompatibleClassChangeError.
        assert_eq!(p.resolve_method(leaf_s, Virtual), Resolution::Unresolved);
        assert_eq!(p.resolve_method(base_foo, Static), Resolution::Unresolved);
        assert_eq!(p.resolve_method(base_foo, Direct), Resolution::Unresolved);
        assert_eq!(p.resolve_method(base_priv, Virtual), Resolution::Unresolved);
        assert_eq!(p.resolve_method(base_init, Super), Resolution::Unresolved);
        assert_eq!(
            p.resolve_method(base_foo, Interface),
            Resolution::Unresolved
        );
        assert_eq!(
            p.resolve_method_def(leaf_foo, Virtual),
            Some((id(&p, "LSub;"), 0))
        );
    }

    #[test]
    fn lookups_stop_at_an_undefined_java_lang_object() {
        let (mut p, m) = app();
        let missing = m(&mut p, "LBase;", "zzz");
        let default_via_class = m(&mut p, "LSub;", "d");
        let to_string = method_ref(&mut p, "LIface2;", "toString", "()Ljava/lang/String;");
        let elsewhere = m(&mut p, "Lext/Undefined;", "m");
        let clone = method_ref(&mut p, "[I", "clone", "()Ljava/lang/Object;");
        p.finish().unwrap();
        // java.lang.Object may declare any of them.
        assert_eq!(p.resolve_method(missing, Virtual), UNKNOWN);
        assert_eq!(p.resolve_method(default_via_class, Virtual), UNKNOWN);
        assert_eq!(p.resolve_method(to_string, Interface), UNKNOWN);
        assert_eq!(p.resolve_method(elsewhere, Static), UNKNOWN);
        assert_eq!(p.resolve_method(clone, Virtual), UNKNOWN);
        assert_eq!(p.resolve_method_def(missing, Virtual), None);
    }

    #[test]
    fn interface_references_search_superinterfaces() {
        let (mut p, m) = app();
        let d2 = m(&mut p, "LIface2;", "d");
        let st = m(&mut p, "LIface;", "st");
        let d = m(&mut p, "LIface;", "d");
        let st_via_sub = m(&mut p, "LIface2;", "st");
        p.finish().unwrap();
        assert_eq!(
            p.resolve_method(d2, Interface),
            inherited(&p, "LIface2;", "LIface;", "d")
        );
        assert_eq!(p.resolve_method(d, Interface), defined(&p, "LIface;", d));
        assert_eq!(p.resolve_method(st, Static), defined(&p, "LIface;", st));
        // invoke-virtual on an interface method, invoke-interface on a static one.
        assert_eq!(p.resolve_method(d2, Virtual), Resolution::Unresolved);
        assert_eq!(p.resolve_method(st, Interface), Resolution::Unresolved);
        // Static interface methods are not inherited; Object is not defined.
        assert_eq!(p.resolve_method(st_via_sub, Static), UNKNOWN);
    }

    /// Object and Runnable in a framework entry; interfaces with default,
    /// overriding and re-abstracted methods in the application.
    fn with_framework() -> Program<'static> {
        program(&[
            (
                Role::Framework,
                &[
                    OBJECT,
                    interface("Ljava/lang/Runnable;").methods(&[("run", "()V", PUBLIC | ABSTRACT)]),
                ],
            ),
            (
                Role::Primary,
                &[
                    interface("LI1;").methods(&[
                        ("m", "()V", PUBLIC),
                        ("abs", "()V", PUBLIC | ABSTRACT),
                        ("st", "()V", PUBLIC | STATIC),
                    ]),
                    interface("LI2;")
                        .implements(&["LI1;"])
                        .methods(&[("m", "()V", PUBLIC)]),
                    interface("LI3;").implements(&["LI1;"]).methods(&[(
                        "m",
                        "()V",
                        PUBLIC | ABSTRACT,
                    )]),
                    class("LC1;").implements(&["LI2;", "LI1;"]),
                    class("LC2;").implements(&["LI3;"]),
                    class("LC3;").implements(&["LI2;", "LI3;"]),
                    class("LTask;")
                        .implements(&["Ljava/lang/Runnable;"])
                        .methods(&[("run", "()V", PUBLIC)]),
                ],
            ),
        ])
    }

    #[test]
    fn default_methods_resolve_to_the_maximally_specific_one() {
        let mut p = with_framework();
        let c1 = method_ref(&mut p, "LC1;", "m", "()V");
        let c2 = method_ref(&mut p, "LC2;", "m", "()V");
        let c3 = method_ref(&mut p, "LC3;", "m", "()V");
        let st = method_ref(&mut p, "LC1;", "st", "()V");
        let missing = method_ref(&mut p, "LC1;", "zzz", "()V");
        p.finish().unwrap();
        assert_eq!(
            p.resolve_method(c1, Virtual),
            inherited(&p, "LC1;", "LI2;", "m")
        );
        // Only I3's abstract method is maximally specific.
        assert_eq!(
            p.resolve_method(c2, Virtual),
            inherited(&p, "LC2;", "LI3;", "m")
        );
        // I2's default is the only non-abstract one among I2 and I3.
        assert_eq!(
            p.resolve_method(c3, Virtual),
            inherited(&p, "LC3;", "LI2;", "m")
        );
        assert_eq!(p.resolve_method(c1, Interface), Resolution::Unresolved);
        assert_eq!(p.resolve_method(st, Static), Resolution::Unresolved);
        assert_eq!(p.resolve_method(missing, Virtual), Resolution::Unresolved);
    }

    #[test]
    fn framework_members_resolve_as_external_framework() {
        let mut p = with_framework();
        let to_string = method_ref(&mut p, "LC1;", "toString", "()Ljava/lang/String;");
        let iface_to_string = method_ref(&mut p, "LI2;", "toString", "()Ljava/lang/String;");
        let iface_clone = method_ref(&mut p, "LI2;", "clone", "()Ljava/lang/Object;");
        let array_clone = method_ref(&mut p, "[I", "clone", "()Ljava/lang/Object;");
        let run = method_ref(&mut p, "Ljava/lang/Runnable;", "run", "()V");
        let task_run = method_ref(&mut p, "LTask;", "run", "()V");
        p.finish().unwrap();
        let framework = Resolution::External {
            kind: ExternalKind::Framework,
        };
        assert_eq!(p.resolve_method(to_string, Virtual), framework);
        let object = p.class_id(p.object_type()).unwrap();
        assert_eq!(
            p.resolve_method_def(to_string, Virtual).map(|(c, _)| c),
            Some(object)
        );
        assert_eq!(p.resolve_method(iface_to_string, Interface), framework);
        // Only public methods of Object are interface methods.
        assert_eq!(
            p.resolve_method(iface_clone, Interface),
            Resolution::Unresolved
        );
        assert_eq!(p.resolve_method(array_clone, Virtual), framework);
        assert_eq!(p.resolve_method(run, Interface), framework);
        assert_eq!(
            p.resolve_method(task_run, Virtual),
            defined(&p, "LTask;", task_run)
        );
        // Runnable is an interface: classes made at run time may implement it too.
        let mut both = vec![run, task_run];
        both.sort_unstable();
        assert_eq!(p.possible_targets(run, Interface), both);
    }

    #[test]
    fn fields_resolve_through_interfaces_then_superclasses() {
        let (mut p, _) = app();
        let leaf_f = field_ref(&mut p, "LLeaf;", "f", "I");
        let sub_k = field_ref(&mut p, "LSub;", "K", "I");
        let leaf_k = field_ref(&mut p, "LLeaf;", "K", "I");
        let base_sf = field_ref(&mut p, "LBase;", "sf", "I");
        let wrong_type = field_ref(&mut p, "LBase;", "f", "J");
        let missing = field_ref(&mut p, "LLeaf;", "nope", "I");
        let int_field = field_ref(&mut p, "I", "x", "I");
        p.finish().unwrap();
        let in_class = |declared: &str, found: &str, f: FieldId| {
            let c = id(&p, found);
            let def = p.class_by_id(c).field_index(f).unwrap();
            if declared == found {
                Resolution::Defined { class: c, def }
            } else {
                Resolution::DefinedInSuper {
                    declared: crate::testing::ty(&p, declared),
                    found: c,
                    def,
                }
            }
        };
        let base_f = p.symbols.lookup_field_desc("LBase;->f:I").unwrap();
        let iface_k = p.symbols.lookup_field_desc("LIface;->K:I").unwrap();
        assert_eq!(
            p.resolve_field(leaf_f),
            in_class("LLeaf;", "LBase;", base_f)
        );
        assert_eq!(
            p.resolve_field(sub_k),
            in_class("LSub;", "LIface;", iface_k)
        );
        assert_eq!(
            p.resolve_field(leaf_k),
            in_class("LLeaf;", "LIface;", iface_k)
        );
        assert_eq!(
            p.resolve_field(base_sf),
            in_class("LBase;", "LBase;", base_sf)
        );
        assert_eq!(p.resolve_field(wrong_type), UNKNOWN);
        assert_eq!(p.resolve_field(missing), UNKNOWN);
        assert_eq!(p.resolve_field(int_field), Resolution::Unresolved);
        assert_eq!(
            p.resolve_field_def(leaf_f).map(|(c, _)| c),
            Some(id(&p, "LBase;"))
        );
    }

    #[test]
    fn package_private_methods_are_overridden_only_from_their_package() {
        let mut p = program(&[(
            Role::Primary,
            &[
                class("Lp/A;").methods(&[("m", "()V", 0), ("hidden", "()V", PRIVATE)]),
                class("Lq/B;").extends("Lp/A;").methods(&[("m", "()V", 0)]),
                class("Lp/C;")
                    .extends("Lq/B;")
                    .methods(&[("m", "()V", 0), ("hidden", "()V", 0)]),
                class("Lr/E;").methods(&[("n", "()V", PUBLIC), ("s", "()V", STATIC)]),
                class("Ls/F;")
                    .extends("Lr/E;")
                    .methods(&[("n", "()V", PUBLIC), ("s", "()V", STATIC)]),
                class("Lt/G;")
                    .extends("Ls/F;")
                    .methods(&[("n", "()V", PUBLIC)]),
            ],
        )]);
        p.finish().unwrap();
        let lookup = |d: &str| p.symbols.lookup_method_desc(d).unwrap();
        let none = Vec::<MethodId>::new();
        let (in_p, in_q, in_p2) = (
            lookup("Lp/A;->m()V"),
            lookup("Lq/B;->m()V"),
            lookup("Lp/C;->m()V"),
        );
        assert_eq!(p.overrides_of(in_p), [in_p2]);
        assert_eq!(p.overrides_of(in_q), none);
        assert_eq!(p.overridden_by(in_p2), [in_p]);
        assert_eq!(p.overridden_by(in_q), none);
        assert_eq!(p.overrides_of(lookup("Lp/A;->hidden()V")), none);
        assert_eq!(p.overridden_by(lookup("Lp/C;->hidden()V")), none);
        let (top, mid, low) = (
            lookup("Lr/E;->n()V"),
            lookup("Ls/F;->n()V"),
            lookup("Lt/G;->n()V"),
        );
        assert_eq!(p.overrides_of(top), [mid, low]);
        assert_eq!(p.overridden_by(low), [mid, top]);
        assert_eq!(p.overrides_of(lookup("Lr/E;->s()V")), none);
        assert_eq!(p.overridden_by(lookup("Ls/F;->s()V")), none);
    }

    #[test]
    fn interface_methods_are_overridden_by_implementations() {
        let mut p = with_framework();
        let i1 = method_ref(&mut p, "LI1;", "m", "()V");
        p.finish().unwrap();
        let i2 = p.symbols.lookup_method_desc("LI2;->m()V").unwrap();
        let i3 = p.symbols.lookup_method_desc("LI3;->m()V").unwrap();
        assert_eq!(p.overrides_of(i1), [i2, i3]);
        assert_eq!(p.overridden_by(i2), [i1]);
        let mut targets = vec![i1, i2];
        targets.sort_unstable();
        assert_eq!(p.possible_targets(i1, Interface), targets);
        let task_run = p.symbols.lookup_method_desc("LTask;->run()V").unwrap();
        let run = p
            .symbols
            .lookup_method_desc("Ljava/lang/Runnable;->run()V")
            .unwrap();
        assert_eq!(p.overridden_by(task_run), [run]);
        assert_eq!(p.overrides_of(run), [task_run]);
    }

    #[test]
    fn overriders_of_undefined_and_inherited_interface_methods_are_found() {
        let mut p = program(&[(
            Role::Primary,
            &[
                class("LApp;")
                    .implements(&["Lext/Listener;"])
                    .methods(&[("onEvent", "()V", PUBLIC)]),
                class("LApp2;")
                    .extends("LApp;")
                    .methods(&[("onEvent", "()V", PUBLIC)]),
                interface("LJ1;").methods(&[("m", "()V", PUBLIC | ABSTRACT)]),
                interface("LJ2;").implements(&["LJ1;"]),
                class("LK;")
                    .implements(&["LJ2;"])
                    .methods(&[("m", "()V", PUBLIC)]),
            ],
        )]);
        let listener = method_ref(&mut p, "Lext/Listener;", "onEvent", "()V");
        let through_j2 = method_ref(&mut p, "LJ2;", "m", "()V");
        p.finish().unwrap();
        let app = p.symbols.lookup_method_desc("LApp;->onEvent()V").unwrap();
        let app2 = p.symbols.lookup_method_desc("LApp2;->onEvent()V").unwrap();
        let k = p.symbols.lookup_method_desc("LK;->m()V").unwrap();
        assert_eq!(p.overrides_of(listener), [app, app2]);
        assert_eq!(p.overrides_of(through_j2), [k]);
        let mut targets = vec![listener, app, app2];
        targets.sort_unstable();
        assert_eq!(p.possible_targets(listener, Interface), targets);
    }

    #[test]
    fn a_copied_interface_method_wins_over_a_private_superclass_method() {
        let mut p = program(&[
            (Role::Framework, &[OBJECT]),
            (
                Role::Primary,
                &[
                    // A default method copied into Pb, below Pa's private m.
                    class("LPa;").methods(&[("m", "()V", PRIVATE)]),
                    interface("LDi;").methods(&[("m", "()V", PUBLIC)]),
                    class("LPb;").extends("LPa;").implements(&["LDi;"]),
                    // A miranda method: Mb is abstract and implements Mi.
                    class("LMa;").methods(&[("m", "()V", PRIVATE)]),
                    interface("LMi;").methods(&[("m", "()V", PUBLIC | ABSTRACT)]),
                    class("LMb;")
                        .extends("LMa;")
                        .implements(&["LMi;"])
                        .access(PUBLIC | ABSTRACT),
                    class("LMc;")
                        .extends("LMb;")
                        .methods(&[("m", "()V", PUBLIC)]),
                    // The private method's own class implements the interface:
                    // the copy is made there, not below it.
                    class("LNa;")
                        .implements(&["LMi;"])
                        .access(PUBLIC | ABSTRACT)
                        .methods(&[("m", "()V", PRIVATE)]),
                    class("LNb;").extends("LNa;").implements(&["LMi;"]),
                    // Beyond the private method's class lies a type no entry
                    // defines, which may implement Di itself.
                    class("LQa;")
                        .extends("Lext/Base;")
                        .methods(&[("m", "()V", PRIVATE)]),
                    class("LQb;").extends("LQa;").implements(&["LDi;"]),
                ],
            ),
        ]);
        let pb = method_ref(&mut p, "LPb;", "m", "()V");
        let mb = method_ref(&mut p, "LMb;", "m", "()V");
        let nb = method_ref(&mut p, "LNb;", "m", "()V");
        let qb = method_ref(&mut p, "LQb;", "m", "()V");
        p.finish().unwrap();
        let lookup = |d: &str| p.symbols.lookup_method_desc(d).unwrap();
        assert_eq!(
            p.resolve_method(pb, Virtual),
            inherited(&p, "LPb;", "LDi;", "m")
        );
        assert_eq!(p.possible_targets(pb, Virtual), [lookup("LDi;->m()V")]);
        assert_eq!(
            p.resolve_method(mb, Virtual),
            inherited(&p, "LMb;", "LMi;", "m")
        );
        assert_eq!(p.possible_targets(mb, Virtual), [lookup("LMc;->m()V")]);
        // Na's private m is what ART finds, and invoke-virtual cannot call it.
        assert_eq!(p.resolve_method_def(nb, Direct), Some((id(&p, "LNa;"), 0)));
        assert_eq!(p.resolve_method(nb, Virtual), Resolution::Unresolved);
        assert_eq!(p.resolve_method(qb, Virtual), UNKNOWN);
    }

    #[test]
    fn the_reference_class_must_suit_the_invoke_kind() {
        let mut p = program(&[
            (
                Role::Framework,
                &[
                    OBJECT,
                    interface("Ljava/lang/Runnable;").methods(&[("run", "()V", PUBLIC | ABSTRACT)]),
                ],
            ),
            (
                Role::Primary,
                &[
                    interface("LI1;").methods(&[("d", "()V", PUBLIC)]),
                    interface("LI2;").implements(&["LI1;"]),
                    class("LC1;").implements(&["LI2;"]),
                ],
            ),
        ]);
        let string = "()Ljava/lang/String;";
        let iface_to_string = method_ref(&mut p, "LI2;", "toString", string);
        let runnable_hash = method_ref(&mut p, "Ljava/lang/Runnable;", "hashCode", "()I");
        let class_to_string = method_ref(&mut p, "LC1;", "toString", string);
        let array_clone = method_ref(&mut p, "[I", "clone", "()Ljava/lang/Object;");
        let array_hash = method_ref(&mut p, "[I", "hashCode", "()I");
        let class_default = method_ref(&mut p, "LC1;", "d", "()V");
        p.finish().unwrap();
        let framework = Resolution::External {
            kind: ExternalKind::Framework,
        };
        // invoke-virtual names an interface, invoke-interface a class or an
        // array: IncompatibleClassChangeError whatever the lookup finds.
        for (m, kind) in [
            (iface_to_string, Virtual),
            (runnable_hash, Virtual),
            (class_to_string, Interface),
            (array_clone, Interface),
            (array_hash, Interface),
            (class_default, Interface),
        ] {
            assert_eq!(p.resolve_method(m, kind), Resolution::Unresolved, "{m:?}");
            assert_eq!(p.resolve_method_def(m, kind), None);
            assert_eq!(p.possible_targets(m, kind), Vec::<MethodId>::new());
        }
        // The same references with the kinds that suit them.
        assert_eq!(p.resolve_method(iface_to_string, Interface), framework);
        assert_eq!(p.resolve_method(runnable_hash, Interface), framework);
        assert_eq!(p.resolve_method(class_to_string, Virtual), framework);
        assert_eq!(p.resolve_method(array_hash, Virtual), framework);
        assert_eq!(
            p.resolve_method(class_default, Virtual),
            inherited(&p, "LC1;", "LI1;", "d")
        );
    }

    #[test]
    fn many_candidates_still_give_the_maximally_specific_method() {
        // C implements 80 interfaces declaring m; one of them, Iabs,
        // re-abstracts the only default method, Idef's.
        const N: usize = 80;
        let names: Vec<&'static str> = (0..N)
            .map(|i| &*Box::leak(format!("LI{i:02};").into_boxed_str()))
            .collect();
        let mut classes = vec![
            OBJECT,
            interface("LIdef;").methods(&[("m", "()V", PUBLIC)]),
            interface("LIabs;")
                .implements(&["LIdef;"])
                .methods(&[("m", "()V", PUBLIC | ABSTRACT)]),
        ];
        for &name in &names {
            classes.push(interface(name).methods(&[("m", "()V", PUBLIC | ABSTRACT)]));
        }
        let mut supers = names.clone();
        supers.extend(["LIdef;", "LIabs;"]);
        let supers: &'static [&'static str] = Box::leak(supers.into_boxed_slice());
        classes.push(class("LC;").implements(supers).access(PUBLIC | ABSTRACT));
        let classes: &'static [crate::testing::Class] = Box::leak(classes.into_boxed_slice());
        let mut p = program(&[(Role::Primary, classes)]);
        let m = method_ref(&mut p, "LC;", "m", "()V");
        p.finish().unwrap();
        // Idef's default is not maximally specific: Iabs extends Idef. Every
        // maximally specific method is abstract, so the first one found is.
        let Some((found, _)) = p.resolve_method_def(m, Virtual) else {
            panic!("the abstract methods resolve");
        };
        assert_ne!(found, id(&p, "LIdef;"));
        assert!(p.class_by_id(found).is_interface());
        assert!(p.possible_targets(m, Virtual).is_empty());
    }

    #[test]
    fn a_method_does_not_override_itself_on_a_cyclic_hierarchy() {
        let mut p = program(&[(
            Role::Primary,
            &[
                class("LX;").extends("LY;").methods(&[("m", "()V", PUBLIC)]),
                class("LY;").extends("LX;").methods(&[("m", "()V", PUBLIC)]),
                class("LS;").extends("LS;").methods(&[("k", "()V", PUBLIC)]),
                interface("LP;")
                    .implements(&["LQ;"])
                    .methods(&[("n", "()V", PUBLIC | ABSTRACT)]),
                interface("LQ;")
                    .implements(&["LP;"])
                    .methods(&[("n", "()V", PUBLIC | ABSTRACT)]),
            ],
        )]);
        p.finish().unwrap();
        let lookup = |d: &str| p.symbols.lookup_method_desc(d).unwrap();
        assert_eq!(p.overrides_of(lookup("LX;->m()V")), [lookup("LY;->m()V")]);
        assert_eq!(p.overrides_of(lookup("LY;->m()V")), [lookup("LX;->m()V")]);
        assert_eq!(p.overrides_of(lookup("LS;->k()V")), Vec::<MethodId>::new());
        assert_eq!(p.overrides_of(lookup("LP;->n()V")), [lookup("LQ;->n()V")]);
    }

    #[test]
    fn possible_targets_follow_the_hierarchy() {
        let (mut p, m) = app();
        let base_foo = m(&mut p, "LBase;", "foo");
        let base_s = m(&mut p, "LBase;", "s");
        let missing = m(&mut p, "LBase;", "zzz");
        let elsewhere = m(&mut p, "Lext/Undefined;", "m");
        let iface_a = m(&mut p, "LIface;", "a");
        p.finish().unwrap();
        let sub_foo = p.symbols.lookup_method_desc("LSub;->foo()V").unwrap();
        let mut want = vec![base_foo, sub_foo];
        want.sort_unstable();
        assert_eq!(p.possible_targets(base_foo, Virtual), want);
        assert_eq!(p.possible_targets(base_s, Static), [base_s]);
        assert_eq!(p.possible_targets(base_foo, Static), Vec::<MethodId>::new());
        // Selection reaches the undefined java.lang.Object: the reference stands for it.
        assert_eq!(p.possible_targets(missing, Virtual), [missing]);
        assert_eq!(p.possible_targets(elsewhere, Virtual), [elsewhere]);
        // Sub and Leaf inherit nothing for `a` from a defined class.
        assert_eq!(p.possible_targets(iface_a, Interface), [iface_a]);
    }

    #[test]
    fn invoke_kinds_follow_the_opcodes() {
        assert_eq!(InvokeKind::of(Opcode::InvokeVirtualRange), Some(Virtual));
        assert_eq!(InvokeKind::of(Opcode::InvokeSuper), Some(Super));
        assert_eq!(InvokeKind::of(Opcode::InvokeDirectRange), Some(Direct));
        assert_eq!(InvokeKind::of(Opcode::InvokeStatic), Some(Static));
        assert_eq!(
            InvokeKind::of(Opcode::InvokeInterfaceRange),
            Some(Interface)
        );
        assert_eq!(
            InvokeKind::of(Opcode::InvokePolymorphic),
            Some(InvokeKind::Polymorphic)
        );
        assert_eq!(
            InvokeKind::of(Opcode::InvokeCustomRange),
            Some(InvokeKind::Custom)
        );
        assert_eq!(InvokeKind::of(Opcode::ConstString), None);
        assert_eq!(InvokeKind::of(Opcode::PackedSwitchPayload), None);
        let defined = (0..=255u8)
            .filter_map(|b| InvokeKind::of(Opcode::from_byte(b)))
            .count();
        assert_eq!(defined, 14);
        assert_eq!(Interface.to_string(), "interface");
        assert!(Virtual.is_dispatched() && !Static.is_dispatched());
    }
}
