//! How class headers, overrides and bridges print, decided per hierarchy
//! (`docs/DECOMPILE.md` §9, "Headers and overrides").
//!
//! A DEX file overrides by name and descriptor; Java overrides by name and generic
//! signature, seen through the type arguments of the class's supertypes. kotlinc, R8 and
//! obfuscators leave combinations the two disagree on: a `Signature` dropped from one class
//! of a hierarchy, a bridge merged into its target, a bridge no Java compiler writes
//! (`Object invoke()` calling `void invoke()`). Printed one by one the declarations are
//! right and javac rejects them together. This table decides them together, supertypes
//! first, so that each class is judged against its supertypes as they print:
//!
//! - **Header.** A class sees each generic supertype with one parameterisation, or raw, on
//!   every path (JLS §8.1.5). When its paths disagree, a direct supertype it names raw takes
//!   the type arguments the other path fixes, `Object` for a parameter nothing fixes
//!   (`extends SuspendLambda implements Function2<Object, Object, Object>`, `SuspendLambda`
//!   being a `Function<Object>`); else the direct supertypes naming the other
//!   parameterisation print raw; else the program class that fixes it above prints its own
//!   supertypes raw, and the table is decided again. The type parameters of a class always
//!   stay, since the types naming it need them.
//! - **Overrides.** Every method must fit each method it overrides as the class sees it: the
//!   same parameter types or their erasures (JLS §8.4.2), and a return type that may stand
//!   for the overridden one (JLS §8.4.5). One that does not fit prints its erased parameters
//!   or return type; one whose descriptor is wider than what the supertype requires (R8 kept
//!   the bridge's descriptor) prints the required types ([`NarrowedMethod`]). When a method
//!   fits neither way, the class is tried with raw supertypes, and the header leaving fewer
//!   misfits is kept.
//! - **Bridges.** A bridge is hidden when its target fits everything the bridge overrides,
//!   so that javac writes it again, or when it only widens the return type of a method of the
//!   same class, whose name and parameters every call of the bridge reaches in the source.
//!   Any other bridge prints, and a target that would then have the bridge's own parameter
//!   types is renamed with its override group. Methods with one name, one parameter list and
//!   the same instructions, which R8 leaves where it merged a covariant bridge into its
//!   target and dropped the flags, print as the one with the narrowest return type.
//! - **Missing methods.** A concrete class that neither declares nor inherits an
//!   implementation of an abstract method gets one that throws `AbstractMethodError`, what
//!   the call does on a device.
//! - **Confused methods.** A method that overrides nothing in the DEX file, but would
//!   override or hide a method of a supertype in Java (another return type, `static` against
//!   instance, private against public: obfuscators overload by these), is listed for the
//!   alias table, which renames one of the two.
//!
//! What cannot be made to fit keeps its declared form: javac then rejects it, which is
//! better than code that dispatches elsewhere. The walks are bounded, and past a bound a
//! class keeps its declared form too. Levels of the hierarchy are decided in order and the
//! classes of a level in parallel, so the table does not depend on the thread count.

#![allow(
    clippy::many_single_char_names,
    reason = "type comparisons name the two sides of each pair a, b, then x, y"
)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use dexrs_idioms::{HiddenBridge, HierarchyPlan, MissingMethod, MissingName, NarrowedMethod};
use dexrs_model::{
    AccessFlags, ClassDef, ClassId, Enclosing, InvokeKind, MethodDef, MethodId, Opcode, Overridden,
    Prim, Program, ProtoId, StringId, Subtype, TypeId,
};
use dexrs_types::signature::parse_method;
use dexrs_types::{
    ClassGeneric, MethodGeneric, Type, TypeArg, TypeVar, TypeVarOwner, UnitSignatures, Variance,
};
use rayon::prelude::*;

use super::bridges;
use crate::supertypes::{is_type_var, narrower, sig_type};

/// How often the table is decided again with more classes' supertypes raw.
const MAX_ROUNDS: usize = 6;
/// How many supertypes one walk up a hierarchy visits at most.
const MAX_WALK: usize = 1024;
/// How often one class's header is changed at most.
const MAX_HEADER_STEPS: usize = 8;
/// How many overloads of one name in generic supertypes a method is compared with at most.
const MAX_SAME_NAME: usize = 64;
/// How deep the comparison of two types goes.
const MAX_DEPTH: usize = 32;

/// Decides the table of `program`, the classes of `erased` printing with erased
/// declarations.
pub(crate) fn compute(program: &Program<'_>, erased: &BTreeSet<ClassId>) -> HierarchyPlan {
    let levels = levels(program);
    let framework = FrameworkMethods::of(program);
    let mut raw: BTreeSet<TypeId> = BTreeSet::new();
    let mut round = 0;
    loop {
        round += 1;
        let mut out = HierarchyPlan::default();
        let mut wanted: BTreeSet<TypeId> = BTreeSet::new();
        for level in &levels {
            let decided: Vec<(ClassId, Decision)> = level
                .par_iter()
                .filter_map(|&c| {
                    let def = program.get_class_by_id(c)?;
                    let cx = Cx {
                        program,
                        erased,
                        raw: &raw,
                        out: &out,
                        exact: Cell::new(true),
                        refused: Cell::new(false),
                    };
                    Some((c, cx.decide(def)?))
                })
                .collect();
            for (c, d) in decided {
                wanted.extend(d.blamed);
                if let Some(h) = d.header {
                    out.decls.classes.insert(h.ty, h);
                }
                for (m, form) in d.forms {
                    match form {
                        Form::Own => {}
                        Form::Erased(g) => {
                            out.decls.methods.insert(m, g);
                        }
                        Form::Narrowed(n) => {
                            out.narrowed.insert(m, n);
                        }
                    }
                }
                out.access.extend(d.access);
                out.hidden.extend(d.hidden);
                out.renamed.extend(d.renamed);
                if !d.missing.is_empty() {
                    out.missing.insert(c, d.missing);
                }
            }
        }
        let before = raw.len();
        raw.extend(wanted);
        if raw.len() == before || round >= MAX_ROUNDS {
            out.confused = confused(program, &out, &framework);
            return out;
        }
    }
}

/// The classes of the program by their depth in its hierarchy: every class after its
/// superclass and interfaces. A class on or below a cycle is in no level and keeps its
/// declared form.
fn levels(program: &Program<'_>) -> Vec<Vec<ClassId>> {
    let n = program.class_count();
    let mut below: Vec<Vec<ClassId>> = vec![Vec::new(); n];
    let mut open: Vec<usize> = vec![0; n];
    for c in program.classes() {
        for t in c.superclass.iter().chain(c.interfaces.iter()) {
            let Some(sup) = program.class_id(*t) else {
                continue;
            };
            if let (Some(list), Some(count)) =
                (below.get_mut(sup.index()), open.get_mut(c.id.index()))
            {
                list.push(c.id);
                *count += 1;
            }
        }
    }
    let mut out: Vec<Vec<ClassId>> = Vec::new();
    let mut level: Vec<ClassId> = program
        .classes()
        .filter(|c| open.get(c.id.index()) == Some(&0))
        .map(|c| c.id)
        .collect();
    while !level.is_empty() {
        let mut next = Vec::new();
        for c in &level {
            for &sub in below.get(c.index()).map_or(&[][..], Vec::as_slice) {
                if let Some(count) = open.get_mut(sub.index()) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        next.push(sub);
                    }
                }
            }
        }
        next.sort_unstable();
        out.push(std::mem::replace(&mut level, next));
    }
    out
}

/// How one method prints.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Form {
    /// As its declaration says.
    Own,
    /// Without its generic parameter types, or without its generic return type too.
    Erased(MethodGeneric),
    /// With the types a supertype requires.
    Narrowed(NarrowedMethod),
}

/// What was decided for one class.
#[derive(Default)]
struct Decision {
    header: Option<ClassGeneric>,
    forms: Vec<(MethodId, Form)>,
    hidden: Vec<(MethodId, HiddenBridge)>,
    renamed: Vec<MethodId>,
    access: Vec<(MethodId, AccessFlags)>,
    missing: Vec<MissingMethod>,
    /// The classes above that must print their supertypes raw.
    blamed: Vec<TypeId>,
    /// How many methods do not fit.
    misfits: usize,
}

/// A method's types: how many type parameters it declares, its parameters and its result.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shape {
    type_params: usize,
    params: Vec<Type>,
    ret: Type,
}

/// A method a method overrides, as the class sees it.
#[derive(Clone, Debug)]
struct Expected {
    shape: Shape,
    /// Its parameters and result erased.
    erased: Shape,
    /// Its type parameters have no owner (a generic method of the framework): only the
    /// erasures say anything.
    opaque: bool,
    /// It is a bridge that does not print, standing for its target.
    hidden: bool,
}

/// A method of the class under decision.
struct Member<'p> {
    def: &'p MethodDef,
    name: StringId,
    proto: ProtoId,
    /// The descriptor's types.
    erased: Shape,
    /// The declared types.
    own: Shape,
    expected: Vec<Expected>,
    /// The widest access of the methods it overrides.
    over_access: AccessFlags,
    /// Whether every method it overrides is one of the program's.
    renamable: bool,
    /// The method it forwards to, when it is a bridge.
    target: Option<(MethodId, bool)>,
}

/// The type arguments a class sees each of its generic supertypes with; none for raw.
type Views = BTreeMap<TypeId, Box<[TypeArg]>>;

struct Cx<'x, 'a> {
    program: &'x Program<'a>,
    erased: &'x BTreeSet<ClassId>,
    raw: &'x BTreeSet<TypeId>,
    out: &'x HierarchyPlan,
    /// Whether a method keeps a parameter its code casts to a wider type than the header
    /// requires ([`casts_wider`]).
    exact: Cell<bool>,
    /// Whether that kept a method from fitting.
    refused: Cell<bool>,
}

impl<'x> Cx<'x, '_> {
    /// The decision for class `def`, `None` when everything prints as declared.
    fn decide(&self, def: &'x ClassDef) -> Option<Decision> {
        let program = self.program;
        let erased = self.erased.contains(&def.id);
        if !erased
            && def.interfaces.is_empty()
            && def.superclass == Some(program.object_type())
            && !def.methods.iter().any(|m| m.access.is_bridge())
        {
            return None;
        }
        let supers = self.program_supers(def);
        let mut b = UnitSignatures::builder(program).with_printed(Some(&self.out.decls));
        b.add_class(def.ty);
        let s = program.symbols();
        let mut listed: Vec<(&MethodDef, Vec<Overridden>)> = Vec::new();
        let mut names: HashSet<StringId> = HashSet::new();
        let mut seen: HashSet<MethodId> = HashSet::new();
        for m in &def.methods {
            if m.access.is_static() || m.access.is_private() || m.access.is_constructor() {
                continue;
            }
            let Some(sym) = s.get_method(m.id) else {
                continue;
            };
            if !seen.insert(m.id) {
                continue;
            }
            names.insert(sym.name);
            b.add_method(m.id);
            // What the return type is a subtype of decides whether it fits.
            if let Some(ret) = s.get_proto(sym.proto).and_then(|p| s.element_type(p.ret)) {
                b.add_class(ret);
            }
            let over = program.overridden_by(m.id);
            for o in &over {
                if let Overridden::Method(id) = o {
                    self.add_printed(&mut b, *id);
                }
            }
            listed.push((m, over));
        }
        // The methods of generic supertypes the class may override without the DEX file
        // saying so.
        for &t in &supers {
            let Some(sup) = program.class(t) else {
                continue;
            };
            for m in &sup.methods {
                if s.get_method(m.id).is_some_and(|x| names.contains(&x.name)) {
                    b.add_method(m.id);
                }
            }
        }
        let mut sigs = b.finish();
        let declared = sigs.class(def.ty)?.clone();
        let targets: BTreeMap<MethodId, (MethodId, bool)> = listed
            .iter()
            .filter(|(m, _)| m.access.is_bridge() && m.code.is_some())
            .filter_map(|(m, _)| Some((m.id, bridges::forwarded(program, def, m, true)?)))
            .collect();
        if erased {
            let header = raw_header(&declared, true);
            sigs.replace_class(header.clone());
            let mut d = self.methods(def, &sigs, &listed, &targets, true);
            d.header = Some(header);
            return Some(d);
        }
        let mut blamed = Vec::new();
        let start = if self.raw.contains(&def.ty) {
            raw_header(&declared, false)
        } else {
            declared.clone()
        };
        let mut best: Option<Decision> = None;
        for exact in [true, false] {
            self.exact.set(exact);
            for first in [start.clone(), raw_header(&declared, false)] {
                sigs.replace_class(first.clone());
                let header = match reconcile(program, &mut sigs, first) {
                    Ok(h) => h,
                    Err(target) => {
                        if exact {
                            blamed.extend(self.at_fault(&sigs, def.ty, target));
                        }
                        continue;
                    }
                };
                let mut d = self.methods(def, &sigs, &listed, &targets, false);
                d.header = (header != declared).then_some(header);
                if best.as_ref().is_none_or(|b| d.misfits < b.misfits) {
                    best = Some(d);
                }
                if best.as_ref().is_some_and(|b| b.misfits == 0) {
                    break;
                }
            }
            if !self.refused.get() || best.as_ref().is_some_and(|b| b.misfits == 0) {
                break;
            }
        }
        let mut d = best.unwrap_or_else(|| {
            // No header fits: the class above that is at fault changes, or else the
            // declared one prints.
            sigs.replace_class(declared.clone());
            Decision {
                blamed,
                ..self.methods(def, &sigs, &listed, &targets, false)
            }
        });
        sigs.replace_class(d.header.clone().unwrap_or(declared));
        if d.blamed.is_empty() {
            d.missing = self.missing(def, &sigs, &d);
        }
        Some(d)
    }

    /// Adds method `id` to `b` when the program defines it, and the method it stands for
    /// when it is a bridge that does not print.
    fn add_printed(&self, b: &mut dexrs_types::SignaturesBuilder<'_, '_>, id: MethodId) {
        if self.program.method_def(id).is_none() {
            return;
        }
        b.add_method(id);
        if let Some(h) = self.out.hidden.get(&id) {
            if self.program.method_def(h.target).is_some() {
                b.add_method(h.target);
            }
        }
    }

    /// The program classes above `def` that declare type parameters.
    fn program_supers(&self, def: &ClassDef) -> Vec<TypeId> {
        let mut out = Vec::new();
        for t in ancestors(self.program, def).0 {
            if self.program.class(t).is_some()
                && self
                    .program
                    .class_decl(t)
                    .and_then(|d| d.signature)
                    .is_some_and(|sig| sig.starts_with('<'))
            {
                out.push(t);
            }
        }
        out
    }

    /// The program classes above `ty` whose own header names a supertype through which they
    /// see `target` parameterised.
    fn at_fault(&self, sigs: &UnitSignatures, ty: TypeId, target: TypeId) -> Vec<TypeId> {
        let mut out = Vec::new();
        for info in sigs.classes() {
            if info.ty == ty
                || self.program.class(info.ty).is_none()
                || self.program.is_subtype(ty, info.ty) != Subtype::Yes
            {
                continue;
            }
            let fixes = info
                .superclass
                .iter()
                .chain(info.interfaces.iter())
                .any(|t| {
                    matches!(t, Type::Class { args, .. } if !args.is_empty())
                        && sigs.as_super(t, target).is_some()
                });
            if fixes {
                out.push(info.ty);
            }
        }
        out
    }

    /// The forms of the methods `listed` of class `def` as `sigs` describes it. `erase`
    /// prints them all erased.
    fn methods(
        &self,
        def: &'x ClassDef,
        sigs: &UnitSignatures,
        listed: &[(&'x MethodDef, Vec<Overridden>)],
        targets: &BTreeMap<MethodId, (MethodId, bool)>,
        erase: bool,
    ) -> Decision {
        let program = self.program;
        let s = program.symbols();
        let (views, _) = views(program, sigs, def.ty);
        let mut members: Vec<Member<'x>> = Vec::with_capacity(listed.len());
        for (m, over) in listed {
            let (Some(sym), Some(erased)) = (s.get_method(m.id), descriptor_shape(program, m.id))
            else {
                continue;
            };
            let own = match sigs.method(m.id) {
                Some(g) if !erase && g.params.len() == erased.params.len() => shape_of(g),
                _ => erased.clone(),
            };
            members.push(Member {
                def: m,
                name: sym.name,
                proto: sym.proto,
                own,
                erased,
                expected: over
                    .iter()
                    .filter_map(|o| self.expected(sigs, &views, o))
                    .collect(),
                over_access: over
                    .iter()
                    .map(|o| {
                        match o {
                            Overridden::Method(id) => self.out.access.get(id).copied(),
                            Overridden::Framework { .. } => None,
                        }
                        .unwrap_or_else(|| overridden_access(program, o))
                    })
                    .max_by_key(|&a| access_rank(a))
                    .unwrap_or(AccessFlags::PRIVATE),
                renamable: over.iter().all(
                    |o| matches!(o, Overridden::Method(id) if program.method_def(*id).is_some()),
                ),
                target: targets.get(&m.id).copied(),
            });
        }
        let index: HashMap<MethodId, usize> = members
            .iter()
            .enumerate()
            .map(|(i, m)| (m.def.id, i))
            .collect();
        let inherited_names = self.generic_methods(&views);
        let mut renamed: BTreeSet<MethodId> = BTreeSet::new();
        let mut d = Decision::default();
        let mut shapes: Vec<Shape> = members.iter().map(|m| m.own.clone()).collect();
        let mut forms: Vec<Form> = vec![Form::Own; members.len()];
        let mut hidden: Vec<bool> = vec![false; members.len()];
        let mut misfit: Vec<bool> = vec![false; members.len()];
        // The methods that are no bridges, against what they override themselves.
        for (i, m) in members.iter().enumerate() {
            if m.target.is_none() {
                self.settle(def, sigs, &members, i, &mut forms, &mut shapes, &mut misfit);
            }
        }
        // The bridges, against their targets.
        for (i, m) in members.iter().enumerate() {
            let Some((target, inherited)) = m.target else {
                continue;
            };
            if self.stands_for(
                sigs,
                &views,
                &members,
                i,
                target,
                inherited,
                index.get(&target).copied(),
                &mut forms,
                &mut shapes,
            ) {
                if let Some(h) = hidden.get_mut(i) {
                    *h = true;
                }
                d.hidden
                    .push((m.def.id, HiddenBridge { target, inherited }));
            }
        }
        // Duplicates R8 left of a covariant bridge.
        for (i, j) in self.duplicates(def, &members, &hidden) {
            if let (Some(h), Some(m), Some(k)) = (hidden.get_mut(i), members.get(i), members.get(j))
            {
                *h = true;
                d.hidden.push((
                    m.def.id,
                    HiddenBridge {
                        target: k.def.id,
                        inherited: false,
                    },
                ));
            }
        }
        // The bridges that print.
        for (i, m) in members.iter().enumerate() {
            if hidden.get(i) == Some(&true) {
                continue;
            }
            let Some((target, _)) = m.target else {
                continue;
            };
            self.settle(def, sigs, &members, i, &mut forms, &mut shapes, &mut misfit);
            let clash = index.get(&target).copied().filter(|&t| {
                matches!((shapes.get(i), shapes.get(t)), (Some(a), Some(b))
                    if same_erasure(program, sigs, &a.params, &b.params))
            });
            if let Some(t) = clash.and_then(|t| members.get(t)) {
                if t.renamable {
                    renamed.insert(t.def.id);
                } else {
                    d.misfits += 1;
                }
            }
        }
        // Methods Java would take for overriding one the DEX file says they do not.
        for (i, m) in members.iter().enumerate() {
            if hidden.get(i) == Some(&true) || m.target.is_some() || renamed.contains(&m.def.id) {
                continue;
            }
            if shapes
                .get(i)
                .is_some_and(|shape| self.mistaken(sigs, &views, &inherited_names, m, shape))
            {
                if m.renamable {
                    renamed.insert(m.def.id);
                } else {
                    d.misfits += 1;
                }
            }
        }
        // A method may not be less accessible than one it overrides (JLS §8.4.8.3), those its
        // hidden bridges override included.
        let mut through: HashMap<MethodId, AccessFlags> = HashMap::new();
        for (bridge, stands) in &d.hidden {
            let over = index
                .get(bridge)
                .and_then(|&b| members.get(b))
                .map_or(AccessFlags::PRIVATE, |b| b.over_access);
            let widest = through.entry(stands.target).or_insert(over);
            if access_rank(over) > access_rank(*widest) {
                *widest = over;
            }
        }
        for m in &members {
            let widest = through
                .get(&m.def.id)
                .copied()
                .into_iter()
                .chain([m.over_access])
                .max_by_key(|&a| access_rank(a))
                .unwrap_or(AccessFlags::PRIVATE);
            if access_rank(widest) > access_rank(m.def.access)
                && (access_rank(m.def.access) > 1 || self.one_package(def))
            {
                d.access.push((m.def.id, widest));
            }
        }
        for (i, (m, form)) in members.iter().zip(forms).enumerate() {
            if hidden.get(i) == Some(&true) {
                continue;
            }
            if misfit.get(i) == Some(&true) {
                d.misfits += 1;
            }
            if erase && sigs.method(m.def.id).is_some_and(|g| g.from_signature) {
                d.forms.push((
                    m.def.id,
                    Form::Erased(Self::generic(def, m, m.erased.clone())),
                ));
            } else if form != Form::Own {
                d.forms.push((m.def.id, form));
            }
        }
        d.renamed.extend(renamed);
        d
    }

    /// Whether each program subclass of `def` overrides all of the members `same`, which
    /// share a name and parameters, or none.
    fn overridden_together(&self, def: &ClassDef, same: &[usize], members: &[Member<'_>]) -> bool {
        let s = self.program.symbols();
        let wanted: BTreeSet<(StringId, ProtoId)> = same
            .iter()
            .filter_map(|&i| members.get(i))
            .map(|m| (m.name, m.proto))
            .collect();
        let mut queue: Vec<ClassId> = self.program.subclasses(def.ty).to_vec();
        let mut seen: HashSet<ClassId> = HashSet::new();
        while let Some(c) = queue.pop() {
            if !seen.insert(c) {
                continue;
            }
            let Some(sub) = self.program.get_class_by_id(c) else {
                return false;
            };
            let declared: BTreeSet<(StringId, ProtoId)> = sub
                .methods
                .iter()
                .filter_map(|m| s.get_method(m.id).map(|x| (x.name, x.proto)))
                .filter(|x| wanted.contains(x))
                .collect();
            if seen.len() > MAX_WALK || !(declared.is_empty() || declared.len() == wanted.len()) {
                return false;
            }
            queue.extend(self.program.subclasses(sub.ty));
        }
        true
    }

    /// Whether every program subclass of `def` is in its package: a package-private method of
    /// it made more accessible is then overridden by no other method than before.
    fn one_package(&self, def: &ClassDef) -> bool {
        let s = self.program.symbols();
        let mut queue: Vec<ClassId> = self.program.subclasses(def.ty).to_vec();
        let mut seen: HashSet<ClassId> = HashSet::new();
        while let Some(c) = queue.pop() {
            if !seen.insert(c) {
                continue;
            }
            let Some(sub) = self.program.get_class_by_id(c) else {
                return false;
            };
            if seen.len() > MAX_WALK || s.package(sub.ty) != s.package(def.ty) {
                return false;
            }
            queue.extend(self.program.subclasses(sub.ty));
        }
        true
    }

    /// `shape` as the declaration of method `m`.
    fn generic(def: &ClassDef, m: &Member<'_>, shape: Shape) -> MethodGeneric {
        MethodGeneric {
            method: m.def.id,
            declaring: def.ty,
            type_params: Box::default(),
            from_signature: shape != m.erased,
            params: shape.params.into(),
            ret: shape.ret,
            throws: Box::default(),
        }
    }

    /// The first form of member `i` that fits every method it overrides; its own, marked a
    /// misfit, when none does.
    #[allow(
        clippy::too_many_arguments,
        reason = "the state of one class's methods, updated member by member"
    )]
    fn settle(
        &self,
        def: &ClassDef,
        sigs: &UnitSignatures,
        members: &[Member<'_>],
        i: usize,
        forms: &mut [Form],
        shapes: &mut [Shape],
        misfit: &mut [bool],
    ) {
        let Some(m) = members.get(i) else { return };
        let (form, shape, wrong) = match self.form(def, sigs, members, m) {
            Some((form, shape)) => (form, shape, false),
            None => (Form::Own, m.own.clone(), true),
        };
        if let Some(x) = forms.get_mut(i) {
            *x = form;
        }
        if let Some(x) = shapes.get_mut(i) {
            *x = shape;
        }
        if let Some(x) = misfit.get_mut(i) {
            *x = wrong;
        }
    }

    /// The first form of `m` that fits every method it overrides.
    fn form(
        &self,
        def: &ClassDef,
        sigs: &UnitSignatures,
        members: &[Member<'_>],
        m: &Member<'_>,
    ) -> Option<(Form, Shape)> {
        let program = self.program;
        // What overrides a bridge that does not print overrides its target in the source,
        // which the DEX file does not say unless it is a bridge itself.
        let expected: Vec<&Expected> = m
            .expected
            .iter()
            .filter(|e| !e.hidden || m.target.is_some())
            .collect();
        let fits = |x: &Shape| expected.iter().all(|e| fits(program, sigs, x, e));
        if fits(&m.own) {
            return Some(
                self.named(sigs, m, &expected)
                    .unwrap_or_else(|| (Form::Own, m.own.clone())),
            );
        }
        let first = expected.first()?;
        if expected
            .iter()
            .any(|e| e.erased.params != first.erased.params)
        {
            return None;
        }
        let narrowed_ret = expected
            .iter()
            .map(|e| &e.shape.ret)
            .find(|r| {
                m.erased.ret != Type::Prim(Prim::Void)
                    && matches!(r, Type::Class { .. } | Type::Array(_) | Type::TypeVar(_))
                    && matches!(m.erased.ret, Type::Class { .. } | Type::Array(_))
                    && narrower(program, &sigs.erasure(program, r), &m.erased.ret)
            })
            .cloned();
        if first.erased.params == m.erased.params {
            // The parameters stay the descriptor's; the return type is the widest that fits.
            let own_ret = if m.own.type_params == 0 {
                m.own.ret.clone()
            } else {
                m.erased.ret.clone()
            };
            for shape in [
                Shape {
                    ret: m.erased.ret.clone(),
                    ..m.own.clone()
                },
                Shape {
                    type_params: 0,
                    params: m.erased.params.clone(),
                    ret: own_ret,
                },
                m.erased.clone(),
            ] {
                if shape.type_params == 0 && fits(&shape) {
                    let g = Self::generic(def, m, shape.clone());
                    return Some((Form::Erased(g), shape));
                }
            }
            let ret = narrowed_ret?;
            for params in [&m.own.params, &m.erased.params] {
                let shape = Shape {
                    type_params: 0,
                    params: params.clone(),
                    ret: ret.clone(),
                };
                if m.own.type_params == 0 && fits(&shape) {
                    return Some((narrowed(&shape, true), shape));
                }
            }
            return None;
        }
        // R8 kept the bridge's descriptor: the supertype requires narrower types.
        let own_name = program.symbols().get_string(m.name)?;
        if m.own.type_params != 0
            || sigs.method(m.def.id).is_some_and(|g| g.from_signature)
            || m.erased.params.len() != first.erased.params.len()
            || !first
                .erased
                .params
                .iter()
                .zip(&m.erased.params)
                .all(|(new, own)| narrower(program, new, own))
        {
            return None;
        }
        let target = m.target.map(|(t, _)| t);
        let declared = members.iter().any(|x| {
            x.def.id != m.def.id
                && Some(x.def.id) != target
                && x.name == m.name
                && x.erased.params == first.erased.params
        });
        if declared
            || crate::supertypes::inherits_except(
                program,
                def.ty,
                own_name,
                &first.erased.params,
                &self.out.renamed,
            )
        {
            return None;
        }
        if self.exact.get() && casts_wider(program, def, m.def, &first.erased.params) {
            self.refused.set(true);
            return None;
        }
        let same = expected
            .iter()
            .all(|e| !e.opaque && e.shape.params == first.shape.params);
        let params = if same && first.shape.type_params == 0 {
            first.shape.params.clone()
        } else {
            first.erased.params.clone()
        };
        let rets = [Some(m.erased.ret.clone()), narrowed_ret];
        for params in [&params, &first.erased.params] {
            for (k, ret) in rets.iter().enumerate() {
                let Some(ret) = ret else { continue };
                let shape = Shape {
                    type_params: 0,
                    params: params.clone(),
                    ret: ret.clone(),
                };
                if fits(&shape) {
                    return Some((narrowed(&shape, k == 1), shape));
                }
            }
        }
        None
    }

    /// Method `m`, which fits by its erasure alone, with the type variables of its class the
    /// supertype requires: a subclass that fixes them (`extends AbstractList<Integer>`) sees
    /// `add(E)` implement `List<Integer>`, and an erased `add(Object)` not.
    fn named(
        &self,
        sigs: &UnitSignatures,
        m: &Member<'_>,
        expected: &[&Expected],
    ) -> Option<(Form, Shape)> {
        let program = self.program;
        if sigs.method(m.def.id).is_some_and(|g| g.from_signature) {
            return None;
        }
        let fits = |x: &Shape| expected.iter().all(|e| fits(program, sigs, x, e));
        let e = expected
            .iter()
            .find(|e| !e.opaque && e.shape.params.iter().any(is_type_var))?;
        let types = Shape {
            type_params: 0,
            params: e.shape.params.clone(),
            ret: m.own.ret.clone(),
        };
        if e.shape.type_params != 0 || e.erased.params != m.erased.params {
            return None;
        }
        if fits(&types) {
            return Some((narrowed(&types, false), types));
        }
        let types = Shape {
            ret: e.shape.ret.clone(),
            ..types
        };
        (is_type_var(&types.ret) && fits(&types)).then(|| (narrowed(&types, true), types))
    }

    /// Whether bridge `i` need not print: `target` fits everything the bridge overrides
    /// (erased, when only that does), or has its parameters and a narrower return type.
    #[allow(
        clippy::too_many_arguments,
        reason = "the state of one class's methods, updated member by member"
    )]
    fn stands_for(
        &self,
        sigs: &UnitSignatures,
        views: &Views,
        members: &[Member<'_>],
        i: usize,
        target: MethodId,
        inherited: bool,
        at: Option<usize>,
        forms: &mut [Form],
        shapes: &mut [Shape],
    ) -> bool {
        let program = self.program;
        let Some(bridge) = members.get(i) else {
            return false;
        };
        // A narrower return type of the same parameters: every call of the bridge reaches
        // the target by its name and parameters.
        let widens = descriptor_shape(program, target).is_some_and(|t| {
            t.params == bridge.erased.params && covariant(program, &t.ret, &bridge.erased.ret)
        });
        let all = |x: &Shape| {
            (widens || !bridge.expected.is_empty())
                && bridge.expected.iter().all(|e| fits(program, sigs, x, e))
        };
        if inherited {
            return widens
                || self
                    .expected(sigs, views, &Overridden::Method(target))
                    .is_some_and(|t| all(&t.shape) || all(&t.erased));
        }
        let Some(t) = at else {
            return false;
        };
        let (Some(m), Some(shape)) = (members.get(t), shapes.get(t).cloned()) else {
            return false;
        };
        if !widens && m.erased.params == bridge.erased.params {
            return false;
        }
        if all(&shape) {
            return true;
        }
        // With less of its generic types, the target may fit both what it overrides and what
        // the bridge does.
        let own = |x: &Shape| m.expected.iter().all(|e| fits(program, sigs, x, e));
        for (params, ret) in [
            (&shape.params, &m.erased.ret),
            (&m.erased.params, &shape.ret),
            (&m.erased.params, &m.erased.ret),
        ] {
            let erased = Shape {
                type_params: 0,
                params: params.clone(),
                ret: ret.clone(),
            };
            if (m.own.type_params == 0 || erased == m.erased) && own(&erased) && all(&erased) {
                let form = Form::Erased(MethodGeneric {
                    method: m.def.id,
                    declaring: program
                        .symbols()
                        .get_method(m.def.id)
                        .map_or(program.object_type(), |x| x.class),
                    type_params: Box::default(),
                    from_signature: erased != m.erased,
                    params: erased.params.clone().into(),
                    ret: erased.ret.clone(),
                    throws: Box::default(),
                });
                if let (Some(f), Some(s)) = (forms.get_mut(t), shapes.get_mut(t)) {
                    *f = form;
                    *s = erased;
                }
                return true;
            }
        }
        // R8 erased the return type a type variable stood for.
        if m.own.type_params == 0 {
            for e in &bridge.expected {
                let named = Shape {
                    ret: e.shape.ret.clone(),
                    ..shape.clone()
                };
                let erased = sigs.erasure(program, &named.ret);
                if is_type_var(&named.ret)
                    && narrower(program, &erased, &m.erased.ret)
                    && own(&named)
                    && all(&named)
                {
                    if let (Some(f), Some(s)) = (forms.get_mut(t), shapes.get_mut(t)) {
                        *f = narrowed(&named, true);
                        *s = named;
                    }
                    return true;
                }
            }
        }
        widens
    }

    /// The pairs of members `(duplicate, kept)`: one name, one parameter list, the same
    /// instructions, the kept one returning a subtype of what the duplicate does. A subclass
    /// overriding one and not the other tells them apart.
    fn duplicates(
        &self,
        def: &ClassDef,
        members: &[Member<'_>],
        hidden: &[bool],
    ) -> Vec<(usize, usize)> {
        let program = self.program;
        let s = program.symbols();
        let mut groups: BTreeMap<(StringId, &[TypeId]), Vec<usize>> = BTreeMap::new();
        for (i, m) in members.iter().enumerate() {
            if hidden.get(i) == Some(&true) || m.def.code.is_none() {
                continue;
            }
            if let Some(p) = s.get_proto(m.proto) {
                groups.entry((m.name, &p.params)).or_default().push(i);
            }
        }
        let mut out = Vec::new();
        for (_, group) in groups {
            if group.len() < 2 {
                continue;
            }
            // Those with the same instructions, among them the one the others only widen.
            let mut left = group;
            while let Some(&first) = left.first() {
                let (same, rest): (Vec<usize>, Vec<usize>) = left.iter().partition(|&&i| {
                    i == first
                        || matches!((members.get(first), members.get(i)), (Some(a), Some(b))
                            if same_code(program, def, a.def, b.def))
                });
                left = rest;
                let ret = |i: usize| members.get(i).map(|m| &m.erased.ret);
                let kept = same.iter().copied().find(|&k| {
                    same.iter().all(|&o| {
                        o == k
                            || matches!((ret(k), ret(o)), (Some(a), Some(b)) if covariant(program, a, b))
                    })
                });
                let Some(kept) = kept.filter(|_| same.len() > 1) else {
                    continue;
                };
                if members.get(kept).is_some_and(|k| k.def.access.is_final())
                    || self.overridden_together(def, &same, members)
                {
                    out.extend(same.into_iter().filter(|&i| i != kept).map(|i| (i, kept)));
                }
            }
        }
        out
    }

    /// The instance methods of the program classes `views` sees parameterised, by name.
    fn generic_methods(&self, views: &Views) -> HashMap<StringId, Vec<MethodId>> {
        let s = self.program.symbols();
        let mut out: HashMap<StringId, Vec<MethodId>> = HashMap::new();
        for (&t, _) in views.iter().filter(|(_, args)| !args.is_empty()) {
            for m in self.program.class(t).into_iter().flat_map(|c| &c.methods) {
                if m.access.is_static() || m.access.is_private() {
                    continue;
                }
                if let Some(sym) = s.get_method(m.id) {
                    out.entry(sym.name).or_default().push(m.id);
                }
            }
        }
        out
    }

    /// Whether Java takes `m`, printed as `shape`, for an override of a method of a generic
    /// supertype that the DEX file keeps apart from it, with a return type that cannot stand
    /// for the other's.
    fn mistaken(
        &self,
        sigs: &UnitSignatures,
        views: &Views,
        generic: &HashMap<StringId, Vec<MethodId>>,
        m: &Member<'_>,
        shape: &Shape,
    ) -> bool {
        let program = self.program;
        let s = program.symbols();
        let Some(name) = s.get_string(m.name) else {
            return false;
        };
        let erased: Vec<Type> = shape
            .params
            .iter()
            .map(|t| sigs.erasure(program, t))
            .collect();
        let other = |e: Expected| {
            !e.hidden && e.erased.params == erased && !returns(program, sigs, &shape.ret, &e, true)
        };
        let ours = generic
            .get(&m.name)
            .into_iter()
            .flatten()
            .take(MAX_SAME_NAME);
        if ours
            .copied()
            .filter(|x| {
                !self.out.renamed.contains(x)
                    && s.get_method(*x).is_some_and(|y| y.proto != m.proto)
            })
            .filter_map(|x| self.expected_method(sigs, views, x))
            .any(other)
        {
            return true;
        }
        let descriptor = s.proto_descriptor(m.proto);
        views
            .iter()
            .filter(|&(&t, args)| !args.is_empty() && program.class(t).is_none())
            .any(|(&t, _)| {
                program
                    .framework_methods(t, name)
                    .into_iter()
                    .filter(|f| {
                        !f.decl.access.is_static()
                            && !f.decl.access.is_private()
                            && *f.descriptor != *descriptor
                    })
                    .filter_map(|f| {
                        let o = Overridden::Framework {
                            ty: t,
                            name: name.into(),
                            descriptor: f.descriptor,
                        };
                        self.expected(sigs, views, &o)
                    })
                    .any(other)
            })
    }

    /// Overridden method `o` as the class whose supertypes are seen as `views` sees it;
    /// `None` when its class or its types are not known.
    fn expected(&self, sigs: &UnitSignatures, views: &Views, o: &Overridden) -> Option<Expected> {
        let program = self.program;
        let s = program.symbols();
        let (ty, name, descriptor): (TypeId, &str, Box<str>) = match o {
            Overridden::Method(id) if program.method_def(*id).is_some() => {
                return self.expected_method(sigs, views, *id);
            }
            Overridden::Method(id) => {
                let sym = s.get_method(*id)?;
                (
                    sym.class,
                    s.get_string(sym.name)?,
                    s.proto_descriptor(sym.proto).into(),
                )
            }
            Overridden::Framework {
                ty,
                name,
                descriptor,
            } => (*ty, name, descriptor.clone()),
        };
        let decl = program
            .framework_methods(ty, name)
            .into_iter()
            .find(|f| f.descriptor == descriptor)?
            .decl;
        // javac reads the method a framework bridge stands for, not the bridge.
        if decl.access.is_bridge() {
            return None;
        }
        let erased = text_shape(program, &descriptor)?;
        let generic = decl
            .signature
            .as_deref()
            .and_then(|text| parse_method(text).ok())
            .filter(|sig| sig.params.len() == erased.params.len());
        let Some(sig) = generic else {
            return self.seen(sigs, views, ty, erased.clone(), erased, false);
        };
        if !sig.type_params.is_empty() {
            return self.seen(
                sigs,
                views,
                ty,
                Shape {
                    type_params: sig.type_params.len(),
                    ..erased.clone()
                },
                erased,
                true,
            );
        }
        let vars: Vec<&str> = sigs
            .class(ty)?
            .type_params
            .iter()
            .map(|p| p.name.as_ref())
            .collect();
        let params = sig
            .params
            .iter()
            .map(|t| sig_type(s, t, &vars, ty))
            .collect::<Option<Vec<_>>>();
        let ret = match &sig.ret {
            Some(r) => sig_type(s, r, &vars, ty),
            None => Some(Type::Prim(Prim::Void)),
        };
        let shape = match (params, ret) {
            (Some(params), Some(ret)) => Shape {
                type_params: 0,
                params,
                ret,
            },
            // A type the program does not name: only the erasure is known.
            _ => return self.seen(sigs, views, ty, erased.clone(), erased, true),
        };
        self.seen(sigs, views, ty, shape, erased, false)
    }

    /// [`expected`](Self::expected) of method `id` of the program.
    fn expected_method(
        &self,
        sigs: &UnitSignatures,
        views: &Views,
        id: MethodId,
    ) -> Option<Expected> {
        if let Some(h) = self.out.hidden.get(&id) {
            if h.target != id && !self.out.hidden.contains_key(&h.target) {
                let mut e = self.expected(sigs, views, &Overridden::Method(h.target))?;
                e.hidden = true;
                return Some(e);
            }
            return None;
        }
        let ty = self.program.symbols().get_method(id)?.class;
        let erased = descriptor_shape(self.program, id)?;
        let shape = match (self.out.narrowed.get(&id), sigs.method(id)) {
            (Some(n), _) => Shape {
                type_params: 0,
                params: n.params.to_vec(),
                ret: n.ret.clone().unwrap_or_else(|| erased.ret.clone()),
            },
            (None, Some(g)) if g.params.len() == erased.params.len() => shape_of(g),
            _ => erased.clone(),
        };
        self.seen(sigs, views, ty, shape, erased, false)
    }

    /// `shape`, declared by class `ty`, through the arguments the class sees `ty` with.
    fn seen(
        &self,
        sigs: &UnitSignatures,
        views: &Views,
        ty: TypeId,
        shape: Shape,
        descriptor: Shape,
        opaque: bool,
    ) -> Option<Expected> {
        let info = sigs.class(ty)?;
        let erase = |x: &Shape| Shape {
            type_params: 0,
            params: x
                .params
                .iter()
                .map(|t| sigs.erasure(self.program, t))
                .collect(),
            ret: sigs.erasure(self.program, &x.ret),
        };
        if info.type_params.is_empty() && !views.contains_key(&ty) {
            let erased = if opaque { descriptor } else { erase(&shape) };
            return Some(Expected {
                shape,
                erased,
                opaque,
                hidden: false,
            });
        }
        let args = views.get(&ty)?;
        if args.is_empty() {
            // A member of a raw type is erased (JLS §4.8).
            let erased = if opaque { descriptor } else { erase(&shape) };
            return Some(Expected {
                shape: erased.clone(),
                erased,
                opaque: false,
                hidden: false,
            });
        }
        if opaque {
            return Some(Expected {
                shape,
                erased: descriptor,
                opaque,
                hidden: false,
            });
        }
        let one = |t: &Type| sigs.substitute_class_args(t, TypeVarOwner::Class(ty), args);
        // A type parameter of the method erases to its bound as the class sees it: `R extends
        // T` to `String` in a `Box<String>`.
        let seen_erasure = |t: &Type| -> Option<Type> {
            let (dims, element) = elements(t);
            let bound = match element {
                Type::TypeVar(v) if v.owner != TypeVarOwner::Class(ty) => {
                    sigs.type_param(*v).and_then(|p| p.bounds.first())
                }
                _ => None,
            };
            let mut out = sigs.erasure(self.program, &one(bound.unwrap_or(element))?);
            for _ in 0..dims {
                out = Type::Array(Box::new(out));
            }
            Some(out)
        };
        let erased = Shape {
            type_params: 0,
            params: shape
                .params
                .iter()
                .map(seen_erasure)
                .collect::<Option<_>>()?,
            ret: seen_erasure(&shape.ret)?,
        };
        let shape = Shape {
            type_params: shape.type_params,
            params: shape.params.iter().map(one).collect::<Option<_>>()?,
            ret: one(&shape.ret)?,
        };
        Some(Expected {
            shape,
            erased,
            opaque: false,
            hidden: false,
        })
    }

    /// The abstract methods concrete class `def` neither declares nor inherits an
    /// implementation of. Nothing when a class above is not known.
    fn missing(&self, def: &ClassDef, sigs: &UnitSignatures, d: &Decision) -> Vec<MissingMethod> {
        let program = self.program;
        if def.access.is_abstract() || def.access.is_interface() || def.access.is_annotation() {
            return Vec::new();
        }
        let (above, known) = ancestors(program, def);
        if !known {
            return Vec::new();
        }
        let s = program.symbols();
        // What a concrete superclass leaves out it prints itself.
        let settled: BTreeSet<TypeId> = def
            .superclass
            .filter(|&t| {
                program
                    .class_decl(t)
                    .is_some_and(|x| !x.class_access.is_abstract())
            })
            .map(|t| {
                let mut all: BTreeSet<TypeId> = above_type(program, t).0.into_iter().collect();
                all.insert(t);
                all
            })
            .unwrap_or_default();
        let mut chain: Vec<TypeId> = vec![def.ty];
        let mut cur = def.superclass;
        while let Some(t) = cur {
            if chain.len() > MAX_WALK {
                return Vec::new();
            }
            chain.push(t);
            cur = program.class_decl(t).and_then(|x| x.superclass);
        }
        // What the class chain implements, and the default methods of the interfaces.
        let interfaces: Vec<TypeId> = above
            .iter()
            .copied()
            .filter(|&t| {
                program
                    .class_decl(t)
                    .is_some_and(|x| x.access.is_interface())
            })
            .collect();
        let sources: Vec<TypeId> = chain.iter().chain(&interfaces).copied().collect();
        let written: HashSet<(StringId, ProtoId)> = sources
            .iter()
            .filter_map(|&t| program.class(t))
            .flat_map(|k| &k.methods)
            .filter(|m| !m.access.is_abstract() && !m.access.is_static())
            .filter_map(|m| s.get_method(m.id).map(|x| (x.name, x.proto)))
            .collect();
        // The class of the chain that implements each: an abstract method of a class is
        // implemented only below it, whatever a class above it had.
        let mut nearest: HashMap<(StringId, ProtoId), usize> = HashMap::new();
        for (i, &t) in chain.iter().enumerate() {
            for m in program.class(t).into_iter().flat_map(|k| &k.methods) {
                if m.access.is_abstract() || m.access.is_static() {
                    continue;
                }
                if let Some(sym) = s.get_method(m.id) {
                    nearest.entry((sym.name, sym.proto)).or_insert(i);
                }
            }
        }
        let framework: Vec<TypeId> = sources
            .into_iter()
            .filter(|&t| program.class(t).is_none())
            .collect();
        let implemented = |ids: Option<(StringId, ProtoId)>, name: &str, desc: &str| {
            ids.is_some_and(|x| written.contains(&x))
                || framework
                    .iter()
                    .any(|&t| framework_implements(program, t, name, desc))
        };
        let mut open: Vec<Open> = Vec::new();
        for &t in above.iter().filter(|t| !settled.contains(t)) {
            if let Some(sup) = program.class(t) {
                let at = chain.iter().position(|&c| c == t);
                for m in &sup.methods {
                    if !m.access.is_abstract() || m.access.is_static() || m.access.is_private() {
                        continue;
                    }
                    let Some(sym) = s.get_method(m.id) else {
                        continue;
                    };
                    let ids = (sym.name, sym.proto);
                    let below = at.map(|at| nearest.get(&ids).is_some_and(|&i| i < at));
                    if below.unwrap_or_else(|| written.contains(&ids)) {
                        continue;
                    }
                    let name = s.get_string(sym.name).unwrap_or("");
                    let desc = s.proto_descriptor(sym.proto);
                    if at.is_some() || !implemented(None, name, &desc) {
                        open.push((t, Some(m.id), name.to_owned(), desc, m.access));
                    }
                }
            } else if let Some(c) = program.framework().and_then(|set| set.find(s.type_desc(t))) {
                for m in c.methods() {
                    let access = AccessFlags(m.access());
                    if !access.is_abstract() || access.is_static() {
                        continue;
                    }
                    let ids = s
                        .lookup_string(m.name())
                        .zip(s.lookup_proto_desc(m.descriptor()));
                    if !implemented(ids, m.name(), m.descriptor()) {
                        open.push((
                            t,
                            None,
                            m.name().to_owned(),
                            m.descriptor().to_owned(),
                            access,
                        ));
                    }
                }
            }
        }
        if open.is_empty() {
            return Vec::new();
        }
        self.unimplemented(def, sigs, d, &chain, &above, &open)
    }

    /// The methods of `open` that no method of the class chain `chain` implements in the
    /// printed source either (a target whose bridge R8 removed as uncalled does), as the
    /// class sees them.
    fn unimplemented(
        &self,
        def: &ClassDef,
        sigs: &UnitSignatures,
        d: &Decision,
        chain: &[TypeId],
        above: &[TypeId],
        open: &[Open],
    ) -> Vec<MissingMethod> {
        let program = self.program;
        let s = program.symbols();
        let mut b = UnitSignatures::builder(program).with_printed(Some(&self.out.decls));
        b.add_class(def.ty);
        for &t in above {
            b.add_class(t);
        }
        let names: BTreeSet<&str> = open.iter().map(|x| x.2.as_str()).collect();
        let mut candidates: Vec<MethodId> = Vec::new();
        for &t in chain {
            if let Some(k) = program.class(t) {
                for m in &k.methods {
                    if !m.access.is_static()
                        && !m.access.is_private()
                        && !m.access.is_abstract()
                        && !self.out.hidden.contains_key(&m.id)
                        && !d.hidden.iter().any(|(h, _)| *h == m.id)
                        && !self.out.renamed.contains(&m.id)
                        && !d.renamed.contains(&m.id)
                        && s.get_method(m.id)
                            .and_then(|x| s.get_string(x.name))
                            .is_some_and(|n| names.contains(n))
                    {
                        b.add_method(m.id);
                        candidates.push(m.id);
                    }
                }
            }
        }
        for (_, id, _, _, _) in open {
            if let Some(id) = id {
                b.add_method(*id);
            }
        }
        let mut all = b.finish();
        if let Some(info) = sigs.class(def.ty) {
            all.replace_class(info.clone());
        }
        let sigs = &all;
        let (mut views, _) = views(program, sigs, def.ty);
        // The class itself, through its own type variables.
        if let Type::Class { ty, args } = sigs.this_type(def.ty) {
            views.insert(ty, args);
        }
        let forms: BTreeMap<MethodId, &Form> = d.forms.iter().map(|(m, f)| (*m, f)).collect();
        let mut printed: HashMap<StringId, Vec<Shape>> = HashMap::new();
        for (name, shape) in candidates.iter().filter_map(|&m| {
            let name = s.get_method(m)?.name;
            let shape = match forms.get(&m) {
                Some(Form::Erased(g)) => shape_of(g),
                Some(Form::Narrowed(n)) => Shape {
                    type_params: 0,
                    params: n.params.to_vec(),
                    ret: match &n.ret {
                        Some(r) => r.clone(),
                        None => descriptor_shape(program, m)?.ret,
                    },
                },
                _ => self.expected_method(sigs, &views, m)?.shape,
            };
            Some((name, shape))
        }) {
            printed.entry(name).or_default().push(shape);
        }
        let mut out: Vec<MissingMethod> = Vec::new();
        let mut done: HashMap<&str, Vec<(Vec<Type>, usize)>> = HashMap::new();
        for (owner, id, name, desc, access) in open {
            let o = match id {
                Some(id) => {
                    if self.out.hidden.contains_key(id) {
                        continue;
                    }
                    Overridden::Method(*id)
                }
                None => Overridden::Framework {
                    ty: *owner,
                    name: name.as_str().into(),
                    descriptor: desc.as_str().into(),
                },
            };
            let Some(e) = self.expected(sigs, &views, &o) else {
                continue;
            };
            let known = id
                .and_then(|m| s.get_method(m))
                .map(|x| x.name)
                .or_else(|| s.lookup_string(name));
            if !id.is_some_and(|m| self.out.renamed.contains(&m))
                && known
                    .and_then(|n| printed.get(&n))
                    .into_iter()
                    .flatten()
                    .any(|shape| {
                        same_erasure(program, sigs, &shape.params, &e.erased.params)
                            && returns(program, sigs, &shape.ret, &e, true)
                    })
            {
                continue;
            }
            // A package-private method of another package cannot be implemented.
            let modifier = if access.is_public() {
                AccessFlags::PUBLIC
            } else if access.is_protected() {
                AccessFlags::PROTECTED
            } else if s.package(*owner) == s.package(def.ty) {
                AccessFlags::NONE
            } else {
                continue;
            };
            let shape = if e.opaque || e.shape.type_params > 0 {
                &e.erased
            } else {
                &e.shape
            };
            // Two abstract methods one implementation serves: the narrower result stays.
            if let Some((_, at)) = done
                .get(name.as_str())
                .into_iter()
                .flatten()
                .find(|(p, _)| *p == e.erased.params)
            {
                if let Some(first) = out.get_mut(*at) {
                    if covariant(program, &e.erased.ret, &sigs.erasure(program, &first.ret)) {
                        first.ret = shape.ret.clone();
                    }
                    if modifier.is_public() {
                        first.access = modifier;
                    }
                }
                continue;
            }
            done.entry(name)
                .or_default()
                .push((e.erased.params.clone(), out.len()));
            out.push(MissingMethod {
                name: id.map_or_else(
                    || MissingName::Framework(name.as_str().into()),
                    MissingName::Method,
                ),
                access: modifier,
                params: shape.params.clone().into(),
                ret: shape.ret.clone(),
            });
        }
        out
    }
}

/// The access modifier of overridden method `o`; none when nothing declares it.
fn overridden_access(program: &Program<'_>, o: &Overridden) -> AccessFlags {
    let modifier = |a: AccessFlags| {
        if a.is_public() {
            AccessFlags::PUBLIC
        } else if a.is_protected() {
            AccessFlags::PROTECTED
        } else {
            AccessFlags::NONE
        }
    };
    match o {
        Overridden::Method(id) => program
            .method_decl(*id)
            .map_or(AccessFlags::NONE, |d| modifier(d.access)),
        Overridden::Framework {
            ty,
            name,
            descriptor,
        } => program
            .framework()
            .and_then(|set| set.find(program.symbols().type_desc(*ty)))
            .and_then(|c| c.method(name, descriptor))
            .map_or(AccessFlags::NONE, |m| modifier(AccessFlags(m.access()))),
    }
}

/// How accessible a method with flags `a` is: private, package, protected, public.
fn access_rank(a: AccessFlags) -> u8 {
    if a.is_public() {
        3
    } else if a.is_protected() {
        2
    } else {
        u8::from(!a.is_private())
    }
}

/// An abstract method without an implementation: the supertype declaring it, its id when it
/// is the program's, its name, descriptor and access.
type Open = (TypeId, Option<MethodId>, String, String, AccessFlags);

/// `info` with its supertypes raw; `all` drops its type parameters too.
fn raw_header(info: &ClassGeneric, all: bool) -> ClassGeneric {
    ClassGeneric {
        ty: info.ty,
        type_params: if all {
            Box::default()
        } else {
            info.type_params.clone()
        },
        superclass: info.superclass.as_ref().map(Type::raw),
        interfaces: info.interfaces.iter().map(Type::raw).collect(),
        outer: info.outer,
        from_signature: info.from_signature && !all,
    }
}

/// `shape` as the types a supertype requires, its return type listed when `ret`.
fn narrowed(shape: &Shape, ret: bool) -> Form {
    Form::Narrowed(NarrowedMethod {
        params: shape.params.clone().into(),
        ret: ret.then(|| shape.ret.clone()),
    })
}

/// The proper supertypes of class `def` of the program and the framework, nearest first,
/// and whether every one of them is known.
fn ancestors(program: &Program<'_>, def: &ClassDef) -> (Vec<TypeId>, bool) {
    above_type(program, def.ty)
}

/// [`ancestors`] of type `ty`.
fn above_type(program: &Program<'_>, ty: TypeId) -> (Vec<TypeId>, bool) {
    let mut out: Vec<TypeId> = Vec::new();
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([ty]);
    let mut queue: VecDeque<TypeId> = VecDeque::from([ty]);
    let mut known = true;
    while let Some(t) = queue.pop_front() {
        let sups: Vec<TypeId> = if let Some(c) = program.class(t) {
            c.superclass
                .iter()
                .chain(c.interfaces.iter())
                .copied()
                .collect()
        } else if let Some(d) = program.class_decl(t) {
            d.superclass
                .iter()
                .chain(d.interfaces.iter())
                .copied()
                .collect()
        } else {
            known = false;
            continue;
        };
        for sup in sups {
            if seen.insert(sup) {
                if out.len() >= MAX_WALK {
                    return (out, false);
                }
                out.push(sup);
                queue.push_back(sup);
            }
        }
    }
    (out, known)
}

/// Whether framework class `ty` declares an implementation of `name` with descriptor `desc`.
fn framework_implements(program: &Program<'_>, ty: TypeId, name: &str, desc: &str) -> bool {
    program
        .framework()
        .and_then(|set| set.find(program.symbols().type_desc(ty)))
        .and_then(|c| c.method(name, desc))
        .is_some_and(|m| {
            let a = AccessFlags(m.access());
            !a.is_abstract() && !a.is_static()
        })
}

/// `info` changed until every generic supertype is seen one way, and described in `sigs`;
/// the supertype no header of this class sees one way otherwise.
pub(crate) fn reconcile(
    program: &Program<'_>,
    sigs: &mut UnitSignatures,
    mut info: ClassGeneric,
) -> Result<ClassGeneric, TypeId> {
    let mut last = info.ty;
    for _ in 0..MAX_HEADER_STEPS {
        let (_, conflicts) = views(program, sigs, info.ty);
        let Some((target, args)) = conflicts.first() else {
            return Ok(info);
        };
        last = *target;
        info = args
            .as_ref()
            .and_then(|a| infer_raw(sigs, &info, last, a))
            .or_else(|| drop_arguments(sigs, &info, last))
            .ok_or(last)?;
        sigs.replace_class(info.clone());
    }
    Err(last)
}

/// The arguments class `ty` sees each generic supertype with (none for raw), the first path
/// to each deciding, and the supertypes its paths disagree on, each with the
/// parameterisation one of them gives.
#[allow(clippy::type_complexity, reason = "the two results of one walk")]
fn views(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    ty: TypeId,
) -> (Views, Vec<(TypeId, Option<Box<[TypeArg]>>)>) {
    let mut out = Views::new();
    let mut conflicts: Vec<(TypeId, Option<Box<[TypeArg]>>)> = Vec::new();
    let scope = enclosing_classes(program, ty);
    // Each type with whether a raw type above it erased it.
    let mut queue: VecDeque<(Type, bool)> = VecDeque::from([(sigs.this_type(ty), false)]);
    let mut seen: HashSet<(Type, bool)> = HashSet::new();
    while let Some((t, erased)) = queue.pop_front() {
        if seen.len() > MAX_WALK || !seen.insert((t.clone(), erased)) {
            continue;
        }
        let Type::Class { ty: cur, args } = &t else {
            continue;
        };
        let Some(info) = sigs.class(*cur) else {
            continue;
        };
        let generic = !info.type_params.is_empty();
        // An inner class of a generic class named from outside it is raw: the outer type's
        // arguments, which a type here cannot hold, print nowhere. javac erases every
        // supertype of a raw type, those of the classes without parameters above it too.
        let inner = *cur != ty && inner_to_generic(program, sigs, *cur, &scope);
        if inner && !generic {
            out.insert(*cur, Box::default());
        }
        let erased = erased || inner || (generic && args.is_empty() && *cur != ty);
        if generic && *cur != ty {
            match out.get(cur) {
                None => {
                    out.insert(*cur, args.clone());
                }
                Some(first) if !same_args(first, args) => {
                    let given = [first, args]
                        .into_iter()
                        .find(|a| !a.is_empty())
                        .filter(|_| first.is_empty() || args.is_empty())
                        .cloned();
                    if !conflicts.iter().any(|(c, _)| c == cur) {
                        conflicts.push((*cur, given));
                    }
                }
                Some(_) => {}
            }
        }
        for sup in info.superclass.iter().chain(info.interfaces.iter()) {
            let sup = if erased {
                sup.raw()
            } else if !generic {
                sup.clone()
            } else if args.is_empty() {
                sup.raw()
            } else {
                sigs.substitute_class_args(sup, TypeVarOwner::Class(*cur), args)
                    .unwrap_or_else(|| sup.raw())
            };
            queue.push_back((sup, erased));
        }
    }
    (out, conflicts)
}

/// The classes lexically enclosing class `ty`, itself first.
fn enclosing_classes(program: &Program<'_>, ty: TypeId) -> Vec<TypeId> {
    let mut out = vec![ty];
    let mut cur = ty;
    while out.len() <= MAX_DEPTH {
        cur = match program.class_decl(cur).map(|d| d.enclosing) {
            Some(Enclosing::Class(o)) => o,
            Some(Enclosing::Method(m)) => match program.symbols().get_method(m) {
                Some(sym) => sym.class,
                None => break,
            },
            _ => break,
        };
        if out.contains(&cur) {
            break;
        }
        out.push(cur);
    }
    out
}

/// Whether class `ty` is an inner member class of a generic class not among `scope`, the
/// classes whose type variables the code naming it can name.
fn inner_to_generic(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    ty: TypeId,
    scope: &[TypeId],
) -> bool {
    let mut cur = ty;
    for _ in 0..MAX_DEPTH {
        let Some(d) = program.class_decl(cur) else {
            return false;
        };
        let Enclosing::Class(outer) = d.enclosing else {
            return false;
        };
        if d.access.is_static() || d.access.is_interface() || scope.contains(&outer) {
            return false;
        }
        let generic = sigs.class(outer).map_or_else(
            || {
                program
                    .class_decl(outer)
                    .and_then(|o| o.signature)
                    .is_some_and(|s| s.starts_with('<'))
            },
            |o| !o.type_params.is_empty(),
        );
        if generic {
            return true;
        }
        cur = outer;
    }
    false
}

/// `info` with a direct supertype it names raw given the type arguments under which it sees
/// `target` as `target<args>`: those the pattern fixes, `Object` for a parameter without
/// bounds it does not.
fn infer_raw(
    sigs: &UnitSignatures,
    info: &ClassGeneric,
    target: TypeId,
    args: &[TypeArg],
) -> Option<ClassGeneric> {
    let object = Type::class(sigs.object()?);
    let infer = |t: &Type| -> Option<Type> {
        let Type::Class { ty, args: own } = t else {
            return None;
        };
        let decl = sigs.class(*ty)?;
        if !own.is_empty() || decl.type_params.is_empty() {
            return None;
        }
        let pattern = sigs.as_super(&sigs.this_type(*ty), target)?;
        let mut bound: HashMap<TypeVar, Type> = HashMap::new();
        if pattern.len() != args.len()
            || !pattern
                .iter()
                .zip(args)
                .all(|(p, a)| unify(p, a, TypeVarOwner::Class(*ty), &mut bound, 0))
        {
            return None;
        }
        let args = decl
            .type_params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let v = TypeVar {
                    owner: TypeVarOwner::Class(*ty),
                    index: u16::try_from(i).ok()?,
                };
                match bound.remove(&v) {
                    Some(t) => Some(TypeArg::Type(t)),
                    None => p
                        .bounds
                        .iter()
                        .all(|b| *b == object)
                        .then(|| TypeArg::Type(object.clone())),
                }
            })
            .collect::<Option<Box<[_]>>>()?;
        Some(Type::Class { ty: *ty, args })
    };
    let mut out = info.clone();
    let mut changed = false;
    for t in out.superclass.iter_mut().chain(out.interfaces.iter_mut()) {
        if let Some(new) = infer(t) {
            *t = new;
            changed = true;
        }
    }
    // The header prints from the declaration now, whether or not the class had a signature.
    out.from_signature = true;
    changed.then_some(out)
}

/// Binds the variables of `owner` in `pattern` so that it equals `arg`.
fn unify(
    pattern: &TypeArg,
    arg: &TypeArg,
    owner: TypeVarOwner,
    bound: &mut HashMap<TypeVar, Type>,
    depth: usize,
) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match (pattern, arg) {
        (TypeArg::Type(Type::TypeVar(v)), TypeArg::Type(t)) if v.owner == owner => {
            if let Some(b) = bound.get(v) {
                return b == t;
            }
            bound.insert(*v, t.clone());
            true
        }
        (
            TypeArg::Type(Type::Class { ty: a, args: x }),
            TypeArg::Type(Type::Class { ty: b, args: y }),
        ) => {
            a == b
                && x.len() == y.len()
                && x.iter()
                    .zip(y.iter())
                    .all(|(p, q)| unify(p, q, owner, bound, depth + 1))
        }
        (TypeArg::Wildcard(Some((v, x))), TypeArg::Wildcard(Some((w, y)))) => {
            v == w
                && unify(
                    &TypeArg::Type(x.clone()),
                    &TypeArg::Type(y.clone()),
                    owner,
                    bound,
                    depth + 1,
                )
        }
        (p, a) => p == a,
    }
}

/// `info` with the direct supertypes through which it sees `target` parameterised raw.
fn drop_arguments(
    sigs: &UnitSignatures,
    info: &ClassGeneric,
    target: TypeId,
) -> Option<ClassGeneric> {
    let mut out = info.clone();
    let mut changed = false;
    for t in out.superclass.iter_mut().chain(out.interfaces.iter_mut()) {
        if matches!(t, Type::Class { args, .. } if !args.is_empty())
            && sigs.as_super(t, target).is_some()
        {
            *t = t.raw();
            changed = true;
        }
    }
    changed.then_some(out)
}

/// The dimensions of `t` and its element type.
fn elements(t: &Type) -> (usize, &Type) {
    let (mut dims, mut cur) = (0, t);
    while let Type::Array(c) = cur {
        dims += 1;
        cur = c;
    }
    (dims, cur)
}

/// The types of declaration `g`.
fn shape_of(g: &MethodGeneric) -> Shape {
    Shape {
        type_params: g.type_params.len(),
        params: g.params.to_vec(),
        ret: g.ret.clone(),
    }
}

/// The types of the descriptor of method `m`.
fn descriptor_shape(program: &Program<'_>, m: MethodId) -> Option<Shape> {
    let s = program.symbols();
    let proto = s.get_proto(s.get_method(m)?.proto)?;
    Some(Shape {
        type_params: 0,
        params: proto
            .params
            .iter()
            .map(|&t| Type::of_descriptor(s, t))
            .collect::<Option<_>>()?,
        ret: Type::of_descriptor(s, proto.ret).unwrap_or(Type::Prim(Prim::Void)),
    })
}

/// The types of descriptor text `desc`, `None` when it names a class the program does not.
fn text_shape(program: &Program<'_>, desc: &str) -> Option<Shape> {
    let s = program.symbols();
    let (params, ret) = dexrs_ir::split_method_descriptor(desc)?;
    Some(Shape {
        type_params: 0,
        params: params
            .iter()
            .map(|d| Type::of_descriptor_text(s, d))
            .collect::<Option<_>>()?,
        ret: if ret == "V" {
            Type::Prim(Prim::Void)
        } else {
            Type::of_descriptor_text(s, ret)?
        },
    })
}

/// Whether a method of types `x` may override `e` (JLS §8.4.8.1, §8.4.8.3).
fn fits(program: &Program<'_>, sigs: &UnitSignatures, x: &Shape, e: &Expected) -> bool {
    if x.params.len() != e.erased.params.len() {
        return false;
    }
    let same = if e.opaque {
        x.type_params == e.shape.type_params
            && same_erasure(program, sigs, &x.params, &e.erased.params)
    } else {
        x.type_params == e.shape.type_params
            && x.params
                .iter()
                .zip(&e.shape.params)
                .all(|(a, b)| same_type(program, sigs, a, b, 0))
    };
    let erased = x.type_params == 0 && x.params == e.erased.params;
    (same || erased) && returns(program, sigs, &x.ret, e, same)
}

/// Whether a method returning `ret` may override `e` (JLS §8.4.5), `same` when the two have
/// the same signature.
fn returns(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    ret: &Type,
    e: &Expected,
    same: bool,
) -> bool {
    let want = &e.shape.ret;
    match (ret, want) {
        (Type::Prim(a), Type::Prim(b)) => return a == b,
        (Type::Prim(_), _) | (_, Type::Prim(_)) => return false,
        _ => {}
    }
    let erased = sigs.erasure(program, ret);
    if !covariant(program, &erased, &e.erased.ret) {
        return false;
    }
    if e.opaque || same_type(program, sigs, ret, want, 0) {
        return true;
    }
    if !same && erased == e.erased.ret && *ret == erased {
        return true;
    }
    if is_type_var(want) {
        // Nothing but the variable itself, or one bounded by it, is a subtype of it.
        return match (ret, want) {
            (Type::TypeVar(v), Type::TypeVar(_)) => sigs
                .type_param(*v)
                .is_some_and(|p| p.bounds.first() == Some(want)),
            _ => false,
        };
    }
    match want {
        Type::Class { ty, args } if !args.is_empty() => match sigs.as_super(ret, *ty) {
            Some(own) => {
                own.len() == args.len()
                    && own
                        .iter()
                        .zip(args.iter())
                        .all(|(a, b)| contains(program, sigs, b, a))
            }
            // Raw there: an unchecked conversion.
            None => true,
        },
        _ => true,
    }
}

/// Whether type argument `outer` contains `inner` (JLS §4.5.1), as far as their erasures
/// say.
fn contains(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    outer: &TypeArg,
    inner: &TypeArg,
) -> bool {
    match (outer, inner) {
        (TypeArg::Wildcard(None | Some((Variance::Super, _))), _) => true,
        (TypeArg::Wildcard(Some((Variance::Extends, b))), a) => match a {
            TypeArg::Type(x) | TypeArg::Wildcard(Some((Variance::Extends, x))) => covariant(
                program,
                &sigs.erasure(program, x),
                &sigs.erasure(program, b),
            ),
            TypeArg::Wildcard(_) => sigs.erasure(program, b) == Type::class(program.object_type()),
        },
        (TypeArg::Type(b), TypeArg::Type(a)) => same_type(program, sigs, a, b, 0),
        (TypeArg::Type(_), TypeArg::Wildcard(_)) => false,
    }
}

/// Whether erased type `a` is `b` or converts to it: a value of `a` is one of `b`. A class
/// nothing is known about counts as one.
fn covariant(program: &Program<'_>, a: &Type, b: &Type) -> bool {
    let object = program.object_type();
    match (a, b) {
        (Type::Hole(_), _) | (_, Type::Hole(_)) => true,
        (Type::Class { .. } | Type::Array(_), Type::Class { ty, .. }) if *ty == object => true,
        (Type::Class { ty: x, .. }, Type::Class { ty: y, .. }) => {
            x == y || program.is_subtype(*x, *y) != Subtype::No
        }
        (Type::Array(x), Type::Array(y)) => match (&**x, &**y) {
            (Type::Prim(p), Type::Prim(q)) => p == q,
            (x, y) => covariant(program, x, y),
        },
        (Type::Array(_), Type::Class { ty, .. }) => matches!(
            program.symbols().type_desc(*ty),
            "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;"
        ),
        _ => false,
    }
}

/// Whether the parameter lists `a` and `b` erase alike.
fn same_erasure(program: &Program<'_>, sigs: &UnitSignatures, a: &[Type], b: &[Type]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| sigs.erasure(program, x) == sigs.erasure(program, y))
}

fn same_args(a: &[TypeArg], b: &[TypeArg]) -> bool {
    a.len() == b.len() && a == b
}

/// Whether `a` and `b` are one type, the type variables of two methods compared by
/// position. A part naming a class the program does not know counts as equal.
fn same_type(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    a: &Type,
    b: &Type,
    depth: usize,
) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match (a, b) {
        (Type::Hole(_), _) | (_, Type::Hole(_)) => true,
        (Type::TypeVar(x), Type::TypeVar(y)) => {
            x == y
                || (x.index == y.index
                    && matches!(x.owner, TypeVarOwner::Method(_))
                    && matches!(y.owner, TypeVarOwner::Method(_)))
        }
        (Type::Array(x), Type::Array(y)) => same_type(program, sigs, x, y, depth + 1),
        (Type::Class { ty: x, args: p }, Type::Class { ty: y, args: q }) => {
            x == y
                && p.len() == q.len()
                && p.iter()
                    .zip(q.iter())
                    .all(|(m, n)| same_arg(program, sigs, m, n, depth + 1))
        }
        (x, y) => x == y,
    }
}

fn same_arg(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    a: &TypeArg,
    b: &TypeArg,
    depth: usize,
) -> bool {
    // `? extends Object` is `?`.
    let plain = |t: &TypeArg| match t {
        TypeArg::Wildcard(None) => true,
        TypeArg::Wildcard(Some((Variance::Extends, Type::Class { ty, .. }))) => {
            *ty == program.object_type()
        }
        _ => false,
    };
    match (a, b) {
        (TypeArg::Type(x), TypeArg::Type(y)) => same_type(program, sigs, x, y, depth),
        (a, b) if plain(a) && plain(b) => true,
        (TypeArg::Wildcard(Some((v, x))), TypeArg::Wildcard(Some((w, y)))) => {
            v == w && same_type(program, sigs, x, y, depth)
        }
        _ => false,
    }
}

/// Whether methods `a` and `b` of class `def` have the same instructions and no exception
/// handlers.
fn same_code(program: &Program<'_>, def: &ClassDef, a: &MethodDef, b: &MethodDef) -> bool {
    let code = |m: &MethodDef| program.dex(def.dex).code(m.code?).ok();
    match (code(a), code(b)) {
        (Some(x), Some(y)) => {
            x.registers_size == y.registers_size
                && x.ins_size == y.ins_size
                && x.tries_size() == 0
                && y.tries_size() == 0
                && x.insns == y.insns
        }
        _ => false,
    }
}

/// Whether instance method `m` of class `def` casts a parameter to a wider class than its
/// type in `params`, other than `Object`: kotlinc's bridges take an `Int` as a `Number`. javac
/// casts to the narrower type first, which fails for other values. The code is read in order,
/// whatever its branches: a cast found too many only makes the header raw.
fn casts_wider(program: &Program<'_>, def: &ClassDef, m: &MethodDef, params: &[Type]) -> bool {
    let (Some(Ok(code)), Some(map)) = (
        m.code.map(|off| program.dex(def.dex).code(off)),
        program.dex_map(def.dex),
    ) else {
        return false;
    };
    // The parameter each register holds.
    let mut held: HashMap<u16, &Type> = HashMap::new();
    let mut reg = code
        .registers_size
        .saturating_sub(code.ins_size)
        .saturating_add(1);
    for t in params {
        held.insert(reg, t);
        let wide = matches!(t, Type::Prim(Prim::Long | Prim::Double));
        reg = reg.saturating_add(1 + u16::from(wide));
    }
    for insn in dexrs_insn::insns(code.insns) {
        let Ok(insn) = insn else { return false };
        match insn.opcode() {
            Opcode::MoveObject | Opcode::MoveObjectFrom16 | Opcode::MoveObject16 => {
                match held.get(&insn.vb()).copied() {
                    Some(t) => held.insert(insn.va(), t),
                    None => held.remove(&insn.va()),
                };
            }
            Opcode::CheckCast => {
                let to = match insn.index() {
                    Some((dexrs_insn::RefKind::Type, t)) => map.ty(dexrs_format::TypeIdx(t)),
                    _ => None,
                };
                let wider = match (to, held.get(&insn.va())) {
                    (Some(to), Some(Type::Class { ty, .. })) => {
                        to != *ty
                            && to != program.object_type()
                            && program.is_subtype(*ty, to) == Subtype::Yes
                    }
                    _ => false,
                };
                if wider {
                    return true;
                }
            }
            _ => {
                if let Some(d) = insn.dest_register() {
                    held.remove(&d);
                    if insn.is_wide_dest() {
                        held.remove(&d.saturating_add(1));
                    }
                }
            }
        }
    }
    false
}

/// The calls `super.m()` of a default method of an interface the class lists while another
/// direct supertype extends that interface, which `I.super.m()` cannot name (JLS §15.12.3):
/// the class, the method, and the direct supertype to name instead, `None` for the
/// superclass. Only where that supertype inherits the same method: nothing on its way up
/// declares another with the same name and parameters.
pub(crate) fn default_supers(program: &Program<'_>) -> Vec<(TypeId, MethodId, Option<TypeId>)> {
    let s = program.symbols();
    let classes: Vec<&ClassDef> = program.classes().collect();
    let found: Vec<Vec<(TypeId, MethodId, Option<TypeId>)>> = classes
        .par_iter()
        .map(|def| {
            let mut out = Vec::new();
            let extends = |t: TypeId, i: TypeId| t != i && program.is_subtype(t, i) == Subtype::Yes;
            let redundant: Vec<TypeId> = def
                .interfaces
                .iter()
                .copied()
                .filter(|&i| {
                    def.superclass
                        .iter()
                        .chain(def.interfaces.iter())
                        .any(|&t| extends(t, i))
                })
                .collect();
            if redundant.is_empty() || def.access.is_interface() {
                return out;
            }
            for m in &def.methods {
                for (_, callee, kind) in program.callees(m.id) {
                    let Some(sym) = s.get_method(callee).copied() else {
                        continue;
                    };
                    if kind != InvokeKind::Super || !redundant.contains(&sym.class) {
                        continue;
                    }
                    let Some((declaring, _)) = program
                        .resolve_method_decl(callee, kind)
                        .or_else(|| program.resolve_method_decl(callee, InvokeKind::Interface))
                    else {
                        continue;
                    };
                    let Some(params) = s.get_proto(sym.proto).map(|p| &p.params) else {
                        continue;
                    };
                    // Whether a class or interface above `t`, itself included, declares
                    // another method of that name and those parameters.
                    let same = |t: TypeId| {
                        above_type(program, t).0.into_iter().chain([t]).all(|k| {
                            k == declaring
                                || program.is_subtype(declaring, k) == Subtype::Yes
                                || program.class(k).map_or_else(
                                    || {
                                        s.get_string(sym.name).is_some_and(|n| {
                                            program.framework_methods(k, n).is_empty()
                                        })
                                    },
                                    |c| {
                                        !c.methods.iter().any(|x| {
                                            s.get_method(x.id).is_some_and(|y| {
                                                y.name == sym.name
                                                    && s.get_proto(y.proto)
                                                        .is_some_and(|p| p.params == *params)
                                            })
                                        })
                                    },
                                )
                        })
                    };
                    let via = def
                        .superclass
                        .filter(|&t| extends(t, sym.class) && same(t))
                        .map(|_| None)
                        .or_else(|| {
                            def.interfaces
                                .iter()
                                .copied()
                                .filter(|&t| extends(t, sym.class))
                                .find(|&t| {
                                    same(t)
                                        && !def
                                            .superclass
                                            .iter()
                                            .chain(def.interfaces.iter())
                                            .any(|&o| extends(o, t))
                                })
                                .map(Some)
                        });
                    if let Some(via) = via {
                        out.push((def.ty, callee, via));
                    }
                }
            }
            out
        })
        .collect();
    found.into_iter().flatten().collect()
}

/// One method of a class as the search for confused methods compares them.
#[derive(Clone, Copy)]
struct Listed {
    id: MethodId,
    proto: ProtoId,
    access: AccessFlags,
}

/// The methods of the framework classes above the program's, by name and parameters, as far
/// as the program names both.
struct FrameworkMethods {
    by_type: HashMap<TypeId, HashMap<StringId, Vec<(ProtoId, AccessFlags)>>>,
}

impl FrameworkMethods {
    fn of(program: &Program<'_>) -> Self {
        let s = program.symbols();
        let mut out = HashMap::new();
        let Some(set) = program.framework() else {
            return Self { by_type: out };
        };
        let mut queue: Vec<TypeId> = Vec::new();
        for c in program.classes() {
            queue.extend(c.superclass.iter().chain(c.interfaces.iter()));
        }
        while let Some(t) = queue.pop() {
            if program.class(t).is_some() || out.contains_key(&t) {
                continue;
            }
            let mut names: HashMap<StringId, Vec<(ProtoId, AccessFlags)>> = HashMap::new();
            if let Some(c) = set.find(s.type_desc(t)) {
                for m in c.methods() {
                    if let (Some(name), Some(proto)) = (
                        s.lookup_string(m.name()),
                        s.lookup_proto_desc(m.descriptor()),
                    ) {
                        names
                            .entry(name)
                            .or_default()
                            .push((proto, AccessFlags(m.access())));
                    }
                }
            }
            out.insert(t, names);
            if let Some(d) = program.class_decl(t) {
                queue.extend(d.superclass.iter().chain(d.interfaces.iter()));
            }
        }
        Self { by_type: out }
    }
}

/// The pairs `(method, method of a supertype)` Java takes for one overriding or hiding the
/// other while the DEX file keeps them apart. A framework method is paired as the method
/// itself: only the program's can be renamed.
fn confused(
    program: &Program<'_>,
    out: &HierarchyPlan,
    framework: &FrameworkMethods,
) -> Vec<(MethodId, MethodId)> {
    let s = program.symbols();
    let classes: Vec<&ClassDef> = program.classes().collect();
    // The descriptors a method answers to through the bridges that do not print.
    let mut answers: HashMap<MethodId, Vec<ProtoId>> = HashMap::new();
    for (h, t) in &out.hidden {
        if let Some(sym) = s.get_method(*h) {
            answers.entry(t.target).or_default().push(sym.proto);
        }
    }
    let found: Vec<Vec<(MethodId, MethodId)>> = classes
        .par_iter()
        .map(|def| {
            let mut pairs = Vec::new();
            if def.interfaces.is_empty() && def.superclass == Some(program.object_type()) {
                return pairs;
            }
            let mut own: HashMap<(StringId, &[TypeId]), Vec<Listed>> = HashMap::new();
            for m in &def.methods {
                if m.access.is_constructor() || out.hidden.contains_key(&m.id) {
                    continue;
                }
                let Some((sym, p)) = s
                    .get_method(m.id)
                    .and_then(|x| Some((x, s.get_proto(x.proto)?)))
                else {
                    continue;
                };
                own.entry((sym.name, &p.params)).or_default().push(Listed {
                    id: m.id,
                    proto: sym.proto,
                    access: m.access,
                });
            }
            if own.is_empty() {
                return pairs;
            }
            let interface = def.access.is_interface();
            // Whether `m` and a supertype's method of proto `proto` are confused.
            let clash = |m: &Listed, proto: ProtoId, access: AccessFlags| {
                if m.proto == proto {
                    // One of them static, or the lower one private.
                    return m.access.is_static() != access.is_static()
                        || (m.access.is_private() && !access.is_static());
                }
                let (Some(a), Some(b)) = (s.get_proto(m.proto), s.get_proto(proto)) else {
                    return false;
                };
                // The class has the other descriptor too: the pair is the class's own.
                let both = own
                    .get(&(
                        s.get_method(m.id).map_or(StringId(u32::MAX), |x| x.name),
                        &*a.params,
                    ))
                    .is_some_and(|l| l.iter().any(|x| x.proto == proto))
                    || answers.get(&m.id).is_some_and(|l| l.contains(&proto));
                if both {
                    return false;
                }
                // An abstract method the narrower one can stand for is left to it: R8
                // removed the bridge nothing calls.
                let stands = access.is_abstract()
                    && !m.access.is_static()
                    && !m.access.is_private()
                    && matches!((Type::of_descriptor(s, a.ret), Type::of_descriptor(s, b.ret)),
                        (Some(x), Some(y)) if covariant(program, &x, &y));
                !stands
            };
            for t in ancestors(program, def).0 {
                if let Some(sup) = program.class(t) {
                    for x in &sup.methods {
                        if x.access.is_private()
                            || x.access.is_constructor()
                            || out.hidden.contains_key(&x.id)
                            || (x.access.is_static() && sup.access.is_interface())
                        {
                            continue;
                        }
                        if !x.access.is_public()
                            && !x.access.is_protected()
                            && s.package(t) != s.package(def.ty)
                        {
                            continue;
                        }
                        let Some((sym, p)) = s
                            .get_method(x.id)
                            .and_then(|y| Some((y, s.get_proto(y.proto)?)))
                        else {
                            continue;
                        };
                        for m in own.get(&(sym.name, &*p.params)).into_iter().flatten() {
                            if clash(m, sym.proto, x.access) {
                                pairs.push((m.id, x.id));
                            }
                        }
                    }
                } else if let Some(names) = framework.by_type.get(&t) {
                    for (&(name, params), list) in &own {
                        for &(proto, access) in names.get(&name).into_iter().flatten() {
                            if access.is_private()
                                || (interface && !access.is_public())
                                || !(access.is_public() || access.is_protected())
                                || s.get_proto(proto).is_none_or(|p| *p.params != *params)
                            {
                                continue;
                            }
                            for m in list {
                                if clash(m, proto, access) {
                                    pairs.push((m.id, m.id));
                                }
                            }
                        }
                    }
                }
            }
            pairs.sort_unstable();
            pairs.dedup();
            pairs
        })
        .collect();
    found.into_iter().flatten().collect()
}
