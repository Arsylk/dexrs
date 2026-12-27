//! Helpers the class passes share: lookups over the unit and the program, walks over every
//! piece of code in a unit, comparisons that ignore provenance, local substitution and
//! renumbering, and the shapes several passes match.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, ClassAst, Expr, ExprKind, HiddenReason, JRefQualifier, JType, JTypeArg, JTypeVarOwner,
    LabelId, LambdaBody, Literal, LocalDecl, LocalId, LocalRole, MemberAst, MemberKey, MethodAst,
    Stmt, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, ClassId, Enclosing, FieldId, MethodId, Prim, TypeId};

use crate::facts::UnitFacts;
use crate::plan::KnownTypes;
use crate::walk::{self, PartMut, WALK_DEPTH};

// ---------------------------------------------------------------------------------------
// The program

/// The name of method `m`.
pub(crate) fn method_name<'p>(facts: &UnitFacts<'p>, m: MethodId) -> Option<&'p str> {
    let s = facts.symbols().get_method(m)?;
    facts.symbols().get_string(s.name)
}

/// Whether class `c` declares a method printed (under its alias, or its own name) as
/// `name`: a synthesised helper must not take that name.
pub(crate) fn declares_method_named(facts: &UnitFacts<'_>, c: &ClassAst, name: &str) -> bool {
    c.methods().filter(|m| m.hidden.is_none()).any(|m| {
        facts
            .plan
            .aliases()
            .method(m.id)
            .map(|a| &*a.name)
            .or_else(|| method_name(facts, m.id))
            == Some(name)
    })
}

/// The name of field `f`.
pub(crate) fn field_name<'p>(facts: &UnitFacts<'p>, f: FieldId) -> Option<&'p str> {
    let s = facts.symbols().get_field(f)?;
    facts.symbols().get_string(s.name)
}

/// Whether `t` can be written in a cast or declaration a pass synthesises: no wildcard used
/// as a type, no `null` type, no intersection, and type variables only when `vars` allows
/// them and they are a class's (a method's own are inferred at each call, and a
/// synthesised member cannot name them).
pub(crate) fn writable(t: &JType, vars: bool, depth: usize) -> bool {
    if depth > 64 {
        return false;
    }
    match t {
        JType::Wildcard(_) | JType::Null | JType::Intersection(_) => false,
        JType::TypeVar { owner, .. } => vars && matches!(owner, JTypeVarOwner::Class(_)),
        JType::Array(c) => writable(c, vars, depth + 1),
        JType::Class { args, outer, .. } => {
            outer
                .as_deref()
                .is_none_or(|o| writable(o, vars, depth + 1))
                && args.iter().all(|a| match a {
                    JTypeArg::Any => true,
                    JTypeArg::Type(x) | JTypeArg::Extends(x) | JTypeArg::Super(x) => {
                        writable(x, vars, depth + 1)
                    }
                })
        }
        JType::Prim(_) => true,
    }
}

/// The erasure of type `ty` as a Java type: a primitive, a class, or an array of them;
/// `None` for an array whose element type the program does not intern.
pub(crate) fn erased_type(facts: &UnitFacts<'_>, ty: TypeId) -> Option<JType> {
    let symbols = facts.symbols();
    if let Some(p) = symbols.prim(ty) {
        return Some(JType::Prim(p));
    }
    let d = symbols.type_desc(ty);
    let elem = d.trim_start_matches('[');
    let dims = d.len().saturating_sub(elem.len());
    if dims == 0 {
        return Some(JType::class(ty));
    }
    let e = symbols.lookup_type(elem)?;
    let mut t = symbols.prim(e).map_or_else(|| JType::class(e), JType::Prim);
    for _ in 0..dims {
        t = t.array_of();
    }
    Some(t)
}

/// The class method reference `m` names.
pub(crate) fn method_class(facts: &UnitFacts<'_>, m: MethodId) -> Option<TypeId> {
    facts.symbols().get_method(m).map(|s| s.class)
}

/// The class field reference `f` names.
pub(crate) fn field_class(facts: &UnitFacts<'_>, f: FieldId) -> Option<TypeId> {
    facts.symbols().get_field(f).map(|s| s.class)
}

/// The type of field `f`.
pub(crate) fn field_type(facts: &UnitFacts<'_>, f: FieldId) -> Option<TypeId> {
    facts.symbols().get_field(f).map(|s| s.ty)
}

/// The parameter types of method `m`'s descriptor.
pub(crate) fn param_types<'p>(facts: &UnitFacts<'p>, m: MethodId) -> &'p [TypeId] {
    facts
        .symbols()
        .get_method(m)
        .and_then(|s| facts.symbols().get_proto(s.proto))
        .map_or(&[], |p| &p.params)
}

/// The return type of method `m`'s descriptor.
pub(crate) fn return_type(facts: &UnitFacts<'_>, m: MethodId) -> Option<TypeId> {
    facts
        .symbols()
        .get_method(m)
        .and_then(|s| facts.symbols().get_proto(s.proto))
        .map(|p| p.ret)
}

/// Whether `m` is a constructor (`<init>`).
pub(crate) fn is_ctor(facts: &UnitFacts<'_>, m: MethodId) -> bool {
    method_name(facts, m) == Some("<init>")
}

/// The access flags of method `m` as its definition declares them.
pub(crate) fn method_access(facts: &UnitFacts<'_>, m: MethodId) -> Option<AccessFlags> {
    let (def, i) = facts.program.method_def(m)?;
    def.methods.get(i).map(|d| d.access)
}

/// Where class `ty` is declared, from its `EnclosingClass` or `EnclosingMethod` annotation.
pub(crate) fn enclosing(facts: &UnitFacts<'_>, ty: TypeId) -> Enclosing {
    facts
        .program
        .class_decl(ty)
        .map_or(Enclosing::None, |d| d.enclosing)
}

/// Whether class `ty` is anonymous (`docs/DECOMPILE.md` §8): an `InnerClass` annotation
/// without a name (whatever its flags: kotlinc marks lambda classes created in static code
/// `static`), or an `EnclosingMethod` annotation without an `InnerClass` one.
pub(crate) fn is_anonymous(facts: &UnitFacts<'_>, ty: TypeId) -> bool {
    facts.program.class_decl(ty).is_some_and(|d| {
        if d.nested {
            d.simple_name.is_none()
        } else {
            matches!(d.enclosing, Enclosing::Method(_))
        }
    })
}

/// The class lexically enclosing class `ty`: the class `EnclosingClass` names, or the class
/// of the method `EnclosingMethod` names.
pub(crate) fn outer_class(facts: &UnitFacts<'_>, ty: TypeId) -> Option<TypeId> {
    match enclosing(facts, ty) {
        Enclosing::Class(t) => Some(t),
        Enclosing::Method(m) => method_class(facts, m),
        Enclosing::None => None,
    }
}

/// Whether class `ty` is Kotlin coroutine machinery: a subclass, through any number of
/// superclasses, of `kotlin.coroutines.jvm.internal.BaseContinuationImpl` (the runtime parent
/// of `ContinuationImpl`, `SuspendLambda` and their restricted forms), by its name or, renamed
/// (R8), by its shape ([`is_base_continuation`]). Phase 4 (Kotlin) reconstructs those classes
/// as suspend functions and lambdas; the anonymous-classes pass leaves them to it. Bounded by
/// 64 superclasses.
pub(crate) fn is_coroutine_machinery(facts: &UnitFacts<'_>, ty: TypeId) -> bool {
    let mut cur = facts.program.class(ty).and_then(|d| d.superclass);
    for _ in 0..64 {
        let Some(s) = cur else {
            return false;
        };
        if desc(facts, s).starts_with("Lkotlin/coroutines/jvm/internal/") {
            return true;
        }
        let Some(def) = facts.program.class(s) else {
            return false;
        };
        if is_base_continuation(facts, def) {
            return true;
        }
        cur = def.superclass;
    }
    false
}

/// Whether program class `def` has the shape of Kotlin's `BaseContinuationImpl` whatever its
/// name: an abstract class implementing `java.io.Serializable` and an interface that its one
/// constructor parameter has (the completion `Continuation`), declaring an abstract method
/// `Object m(Object)` (`invokeSuspend`).
fn is_base_continuation(facts: &UnitFacts<'_>, def: &dexrs_model::ClassDef) -> bool {
    if !def.is_abstract() || def.is_interface() {
        return false;
    }
    let Some(ser) = lookup_type(facts, "Ljava/io/Serializable;") else {
        return false;
    };
    if !def.interfaces.contains(&ser) {
        return false;
    }
    let object = facts.program.object_type();
    let invoke_suspend = def.methods.iter().any(|m| {
        m.access.is_abstract()
            && param_types(facts, m.id) == [object]
            && return_type(facts, m.id) == Some(object)
    });
    let completion = def.methods.iter().any(|m| {
        is_ctor(facts, m.id)
            && matches!(param_types(facts, m.id), [p] if *p != ser && def.interfaces.contains(p))
    });
    invoke_suspend && completion
}

/// Whether class `from` or one of its supertypes declares a public instance method `name`
/// with descriptor `proto` (`(..)..`), on the program's and the class set's hierarchy: a
/// method of that signature that a subclass declares overrides it, so a call of it through
/// an expression of type `from` dispatches to the subclass's. Bounded by 64 classes; an
/// unknown supertype answers `false`.
pub(crate) fn inherits_public_method(
    facts: &UnitFacts<'_>,
    from: TypeId,
    name: &str,
    proto: &str,
) -> bool {
    let symbols = facts.symbols();
    let mut todo = vec![from];
    let mut seen: BTreeSet<TypeId> = BTreeSet::new();
    while let Some(t) = todo.pop() {
        if !seen.insert(t) || seen.len() > 64 {
            continue;
        }
        let public = |a: AccessFlags| a.is_public() && !a.is_static();
        if let Some(def) = facts.program.class(t) {
            let found = def.methods.iter().any(|m| {
                public(m.access)
                    && symbols.get_method(m.id).is_some_and(|s| {
                        symbols.get_string(s.name) == Some(name)
                            && symbols.proto_descriptor(s.proto) == proto
                    })
            });
            if found {
                return true;
            }
            todo.extend(def.superclass);
            todo.extend(def.interfaces.iter().copied());
            continue;
        }
        if facts
            .program
            .framework_methods(t, name)
            .iter()
            .any(|m| &*m.descriptor == proto && public(m.decl.access))
        {
            return true;
        }
        if let Some(d) = facts.program.class_decl(t) {
            todo.extend(d.superclass);
            todo.extend(d.interfaces.iter().copied());
        }
    }
    false
}

/// The descriptor of type `ty`.
pub(crate) fn desc<'p>(facts: &UnitFacts<'p>, ty: TypeId) -> &'p str {
    facts.symbols().type_desc(ty)
}

/// The type named by descriptor `d`, when the program interns it.
pub(crate) fn lookup_type(facts: &UnitFacts<'_>, d: &str) -> Option<TypeId> {
    facts.symbols().lookup_type(d)
}

/// Whether method `m` is `<class d>-><name>` with descriptor `proto` (`(..)..`).
pub(crate) fn is_method(
    facts: &UnitFacts<'_>,
    m: MethodId,
    d: &str,
    name: &str,
    proto: &str,
) -> bool {
    let Some(s) = facts.symbols().get_method(m) else {
        return false;
    };
    facts.symbols().type_desc(s.class) == d
        && facts.symbols().get_string(s.name) == Some(name)
        && facts.symbols().proto_descriptor(s.proto) == proto
}

// ---------------------------------------------------------------------------------------
// The unit

/// Positions of a unit's classes and members, built once per pass run.
#[derive(Debug, Default)]
pub(crate) struct Where {
    by_id: BTreeMap<ClassId, usize>,
    by_ty: BTreeMap<TypeId, usize>,
    methods: BTreeMap<MethodId, (usize, usize)>,
    fields: BTreeMap<FieldId, (usize, usize)>,
}

impl Where {
    /// The positions in `unit` (the first of repeated ids wins, as the scans of the unit do).
    pub(crate) fn new(unit: &UnitAst) -> Self {
        let mut w = Self::default();
        for (ci, c) in unit.classes.iter().enumerate() {
            w.by_id.entry(c.id).or_insert(ci);
            w.by_ty.entry(c.ty).or_insert(ci);
            for (mi, m) in c.members.iter().enumerate() {
                match m {
                    MemberAst::Method(x) => {
                        w.methods.entry(x.id).or_insert((ci, mi));
                    }
                    MemberAst::Field(f) => {
                        w.fields.entry(f.id).or_insert((ci, mi));
                    }
                    MemberAst::Class(_) | MemberAst::Synth(_) => {}
                }
            }
        }
        w
    }

    /// The position of the class of type `ty`.
    pub(crate) fn class(&self, ty: TypeId) -> Option<usize> {
        self.by_ty.get(&ty).copied()
    }

    /// The position of method `m`.
    pub(crate) fn method(&self, m: MethodId) -> Option<(usize, usize)> {
        self.methods.get(&m).copied()
    }

    /// Hides `key` for `reason` as [`crate::hide::hide`] does, finding it by its position
    /// instead of a scan of the unit (the positions must still be `unit`'s). Returns whether
    /// it changed something.
    pub(crate) fn hide(&self, unit: &mut UnitAst, key: MemberKey, reason: HiddenReason) -> bool {
        let slot = match key {
            MemberKey::Class(c) => self
                .by_id
                .get(&c)
                .and_then(|ci| unit.classes.get_mut(*ci))
                .filter(|x| x.id == c)
                .map(|x| &mut x.hidden),
            MemberKey::Method(m) => self
                .method(m)
                .and_then(|pos| method_at_mut(unit, pos))
                .filter(|x| x.id == m)
                .map(|x| &mut x.hidden),
            MemberKey::Field(f) => self
                .fields
                .get(&f)
                .and_then(|(ci, mi)| unit.classes.get_mut(*ci)?.members.get_mut(*mi))
                .and_then(|x| match x {
                    MemberAst::Field(x) if x.id == f => Some(&mut x.hidden),
                    _ => None,
                }),
        };
        match slot {
            Some(s @ None) => {
                *s = Some(reason);
                true
            }
            _ => false,
        }
    }

    /// The class position of member `k`.
    pub(crate) fn class_of(&self, k: MemberKey) -> Option<usize> {
        match k {
            MemberKey::Method(m) => self.methods.get(&m).map(|p| p.0),
            MemberKey::Field(f) => self.fields.get(&f).map(|p| p.0),
            MemberKey::Class(_) => None,
        }
    }
}

/// The method at `pos`.
pub(crate) fn method_at(unit: &UnitAst, pos: (usize, usize)) -> Option<&MethodAst> {
    match unit.classes.get(pos.0)?.members.get(pos.1)? {
        MemberAst::Method(m) => Some(m),
        _ => None,
    }
}

/// The method at `pos`, mutably.
pub(crate) fn method_at_mut(unit: &mut UnitAst, pos: (usize, usize)) -> Option<&mut MethodAst> {
    match unit.classes.get_mut(pos.0)?.members.get_mut(pos.1)? {
        MemberAst::Method(m) => Some(m),
        _ => None,
    }
}

/// Whether a method body can be read and rewritten: tier 1 or 2, with a body.
pub(crate) fn has_code(m: &MethodAst) -> bool {
    matches!(
        m.tier,
        dexrs_ast::Tier::Expression | dexrs_ast::Tier::Statement
    ) && !m.has_no_body()
}

/// The constructors of `c`, in member order.
pub(crate) fn ctors(c: &ClassAst) -> impl Iterator<Item = &MethodAst> {
    c.methods()
        .filter(|m| m.kind == dexrs_ast::MethodKind::Constructor)
}

/// A piece of code of a unit: a method body, a field initialiser or an enum constant's
/// arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owner {
    /// The body of a method.
    Method(MethodId),
    /// The initialiser of a field.
    Field(FieldId),
    /// The arguments of an enum constant.
    Constant(FieldId),
    /// The arguments of the constants of this enum that no field names.
    NamedConstants(dexrs_model::ClassId),
    /// The body of a synthesised method: class position, member position, and the member
    /// it was synthesised for.
    Synth(usize, usize, MemberKey),
}

impl Owner {
    /// The member the code counts for: its own, or for a synthesised method the member it
    /// was synthesised for (the guard checks and leaves alone the two together).
    pub(crate) const fn key(self) -> MemberKey {
        match self {
            Self::Method(m) => MemberKey::Method(m),
            Self::Field(f) | Self::Constant(f) => MemberKey::Field(f),
            Self::NamedConstants(c) => MemberKey::Class(c),
            Self::Synth(_, _, cause) => cause,
        }
    }
}

/// Calls `f` on every piece of code of `unit`: the class position, the owner, the statements
/// (empty for an expression owner) and the expressions (an initialiser, a constant's
/// arguments). Hidden members are included.
pub(crate) fn for_each_code<'a>(
    unit: &'a UnitAst,
    f: &mut impl FnMut(usize, Owner, &'a [Stmt], &[&'a Expr]),
) {
    for (ci, c) in unit.classes.iter().enumerate() {
        for (mi, m) in c.members.iter().enumerate() {
            match m {
                MemberAst::Method(x) => f(ci, Owner::Method(x.id), &x.body.stmts, &[]),
                MemberAst::Field(x) => {
                    if let Some(e) = &x.init {
                        f(ci, Owner::Field(x.id), &[], &[e]);
                    }
                }
                MemberAst::Synth(s) => f(ci, Owner::Synth(ci, mi, s.cause), &s.body.stmts, &[]),
                MemberAst::Class(_) => {}
            }
        }
        for k in &c.enum_constants {
            let args: Vec<&Expr> = k.args.iter().collect();
            f(ci, Owner::Constant(k.field), &[], &args);
        }
        for (_, k) in &c.named_enum_constants {
            let args: Vec<&Expr> = k.args.iter().collect();
            f(ci, Owner::NamedConstants(c.id), &[], &args);
        }
    }
}

/// Calls `f` on every expression of every piece of code of `unit`, pre-order, with the
/// class position and owner; returns whether every walk was complete.
pub(crate) fn for_each_unit_expr<'a>(
    unit: &'a UnitAst,
    f: &mut impl FnMut(usize, Owner, &'a Expr),
) -> bool {
    let mut complete = true;
    for_each_code(unit, &mut |ci, owner, stmts, exprs| {
        let w = walk::for_each_expr(stmts, &mut |e| f(ci, owner, e));
        complete &= !w.truncated;
        for e in exprs {
            let w = walk::for_each_expr_in(e, &mut |x| f(ci, owner, x));
            complete &= !w.truncated;
        }
    });
    complete
}

/// The size of `unit`'s code, what a pass that walks all of it once charges: its statements
/// and expressions, plus one.
pub(crate) fn unit_size(unit: &UnitAst) -> u64 {
    let mut n: u64 = 1;
    for_each_code(unit, &mut |_, _, stmts, exprs| {
        n = n.saturating_add(walk::node_count(stmts) as u64);
        n = n.saturating_add(exprs.len() as u64);
    });
    n
}

/// Calls `f` on every statement of every piece of code of `unit`, pre-order, with the class
/// position and owner; returns whether every walk was complete.
pub(crate) fn for_each_unit_stmt<'a>(
    unit: &'a UnitAst,
    f: &mut impl FnMut(usize, Owner, &'a Stmt),
) -> bool {
    let mut complete = true;
    for_each_code(unit, &mut |ci, owner, stmts, _| {
        let w = walk::for_each_stmt(stmts, &mut |s| f(ci, owner, s));
        complete &= !w.truncated;
    });
    complete
}

/// Mutable code of a unit, as [`for_each_code`] gives it.
pub(crate) enum CodeMut<'a> {
    /// A method body (or a synthesised method's).
    Body(&'a mut Body),
    /// An expression with its local table (a field initialiser).
    Expr(&'a mut Expr),
    /// The arguments of an enum constant.
    Args(&'a mut Vec<Expr>),
}

/// Calls `f` on every piece of code of `unit`, mutably, with the class position, the class
/// type and the owner.
pub(crate) fn for_each_code_mut(
    unit: &mut UnitAst,
    f: &mut impl FnMut(usize, TypeId, Owner, CodeMut<'_>),
) {
    for (ci, c) in unit.classes.iter_mut().enumerate() {
        let ty = c.ty;
        for (mi, m) in c.members.iter_mut().enumerate() {
            match m {
                MemberAst::Method(x) => f(ci, ty, Owner::Method(x.id), CodeMut::Body(&mut x.body)),
                MemberAst::Field(x) => {
                    let id = x.id;
                    if let Some(e) = &mut x.init {
                        f(ci, ty, Owner::Field(id), CodeMut::Expr(e));
                    }
                }
                MemberAst::Synth(s) => {
                    let owner = Owner::Synth(ci, mi, s.cause);
                    f(ci, ty, owner, CodeMut::Body(&mut s.body));
                }
                MemberAst::Class(_) => {}
            }
        }
        for k in &mut c.enum_constants {
            f(ci, ty, Owner::Constant(k.field), CodeMut::Args(&mut k.args));
        }
        let owner = Owner::NamedConstants(c.id);
        for (_, k) in &mut c.named_enum_constants {
            f(ci, ty, owner, CodeMut::Args(&mut k.args));
        }
    }
}

/// Rewrites every expression of every piece of code of `unit` bottom-up, as
/// [`walk::rewrite_exprs`] does; `f` gets the class type and owner too. Returns whether
/// something changed and whether every walk was complete.
pub(crate) fn rewrite_unit_exprs(
    unit: &mut UnitAst,
    f: &mut impl FnMut(TypeId, Owner, &mut Expr) -> bool,
) -> (bool, bool) {
    let mut changed = false;
    let mut complete = true;
    for_each_code_mut(unit, &mut |_, ty, owner, code| match code {
        CodeMut::Body(b) => {
            let r = walk::rewrite_exprs(&mut b.stmts, |e| f(ty, owner, e));
            changed |= r.changed;
            complete &= !r.walked.truncated;
        }
        CodeMut::Expr(e) => {
            let r = walk::rewrite_expr_tree(e, |x| f(ty, owner, x));
            changed |= r.changed;
            complete &= !r.walked.truncated;
        }
        CodeMut::Args(args) => {
            for a in args.iter_mut() {
                let r = walk::rewrite_expr_tree(a, |x| f(ty, owner, x));
                changed |= r.changed;
                complete &= !r.walked.truncated;
            }
        }
    });
    (changed, complete)
}

/// Every class type `ty` names, through type arguments, arrays, bounds and intersections.
pub(crate) fn type_classes(ty: &JType, out: &mut Vec<TypeId>) {
    fn go(t: &JType, out: &mut Vec<TypeId>, depth: usize) {
        if depth > 64 {
            return;
        }
        match t {
            JType::Class { ty, args, outer } => {
                out.push(*ty);
                for a in args {
                    if let Some(x) = a.ty() {
                        go(x, out, depth + 1);
                    }
                }
                if let Some(o) = outer {
                    go(o, out, depth + 1);
                }
            }
            JType::Array(x) => go(x, out, depth + 1),
            JType::Wildcard(a) => {
                if let Some(x) = a.ty() {
                    go(x, out, depth + 1);
                }
            }
            JType::Intersection(parts) => {
                for p in parts {
                    go(p, out, depth + 1);
                }
            }
            JType::Prim(_) | JType::TypeVar { .. } | JType::Null => {}
        }
    }
    go(ty, out, 0);
}

/// Every class expression `e` itself (not its operands) names in a type or member
/// reference: its own type, `new C`, casts, `instanceof`, class literals, array creations,
/// `C.this` and `C.super`, the class of a method or field it uses, and a method reference's
/// method and type qualifier.
pub(crate) fn expr_classes(facts: &UnitFacts<'_>, e: &Expr, out: &mut Vec<TypeId>) {
    type_classes(&e.ty, out);
    let member = |m: Option<MethodId>, out: &mut Vec<TypeId>| {
        if let Some(c) = m.and_then(|m| method_class(facts, m)) {
            out.push(c);
        }
    };
    match &e.kind {
        ExprKind::New { ty, ctor, .. } => {
            type_classes(ty, out);
            member(*ctor, out);
        }
        ExprKind::Cast { ty, .. }
        | ExprKind::InstanceOf { ty, .. }
        | ExprKind::ClassLit(ty)
        | ExprKind::NewArray { ty, .. } => type_classes(ty, out),
        ExprKind::OuterThis(t) | ExprKind::OuterSuper(t) => out.push(*t),
        ExprKind::Call { target, .. } => member(target.method(), out),
        ExprKind::ExternCall { class, .. } | ExprKind::ExternField { class, .. } => {
            out.push(*class);
        }
        ExprKind::Field { field, .. } => {
            if let Some(c) = field_class(facts, *field) {
                out.push(c);
            }
        }
        ExprKind::MethodRef {
            qualifier, method, ..
        } => {
            member(*method, out);
            if let JRefQualifier::Type(t) = qualifier {
                type_classes(t, out);
            }
        }
        _ => {}
    }
}

/// The creations of a unit by class type: class position and owner of the code holding
/// each, and the constructor it calls.
pub(crate) type News = BTreeMap<TypeId, Vec<(usize, Owner, Option<MethodId>)>>;

/// The creations (`new C(..)` without a body) of a unit by class type: class position and
/// owner of the code, and the constructor called. Returns whether the walk was complete.
pub(crate) fn news_by_type(unit: &UnitAst) -> (News, bool) {
    let mut out: News = BTreeMap::new();
    let complete = for_each_unit_expr(unit, &mut |ci, owner, e| {
        if let ExprKind::New {
            ty,
            ctor,
            body: None,
            outer: None,
            ..
        } = &e.kind
        {
            if let Some(t) = ty.class_id() {
                out.entry(t).or_default().push((ci, owner, *ctor));
            }
        }
    });
    (out, complete)
}

/// Where a unit names classes, collected in one walk: the expressions naming each class
/// (with the class position and owner of their code), and the classes whose declarations
/// name it (variables, fields, methods, supertypes).
#[derive(Debug, Default)]
pub(crate) struct TypeUses {
    exprs: BTreeMap<TypeId, Vec<(usize, Owner)>>,
    decls: BTreeMap<TypeId, Vec<usize>>,
    /// The declarations naming each class: class position and where in that class.
    decl_at: BTreeMap<TypeId, Vec<(usize, DeclAt)>>,
    /// The classes some class nested in which is named by code or a declaration outside
    /// them ([`TypeUses::named_through`]).
    through: BTreeSet<TypeId>,
    /// Whether every walk was complete.
    pub(crate) complete: bool,
    /// Whether every declared type was shallow enough to list the classes it names (at most
    /// 64 levels of type arguments, arrays and bounds).
    pub(crate) decls_complete: bool,
}

/// Where in a class a declaration names another class ([`TypeUses::decl_at`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DeclAt {
    /// Its superclass or interfaces.
    Supertypes,
    /// The member at this position: a field's type, a method's return type or local table.
    Member(usize),
}

/// The classes `ty` is nested in, innermost first (at most 64).
fn outer_chain(facts: &UnitFacts<'_>, ty: TypeId) -> Vec<TypeId> {
    let mut out: Vec<TypeId> = Vec::new();
    let mut at = outer_class(facts, ty);
    while let Some(t) = at {
        if out.len() >= 64 || t == ty || out.contains(&t) {
            break;
        }
        out.push(t);
        at = outer_class(facts, t);
    }
    out
}

/// The classes of `unit` nested in another through which something outside names a class
/// nested in them, from the uses by code and by declarations ([`TypeUses`]).
fn named_through(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    exprs: &BTreeMap<TypeId, Vec<(usize, Owner)>>,
    decls: &BTreeMap<TypeId, Vec<usize>>,
) -> BTreeSet<TypeId> {
    let mut out = BTreeSet::new();
    let mut chains: BTreeMap<usize, Vec<TypeId>> = BTreeMap::new();
    for (ty, sites) in exprs
        .iter()
        .map(|(t, v)| (*t, v.iter().map(|(ci, _)| *ci).collect::<BTreeSet<usize>>()))
        .chain(
            decls
                .iter()
                .map(|(t, v)| (*t, v.iter().copied().collect::<BTreeSet<usize>>())),
        )
    {
        if !facts.type_in_unit(ty) {
            continue;
        }
        // The top-level class encloses every site.
        let mut outers = outer_chain(facts, ty);
        outers.retain(|o| outer_class(facts, *o).is_some() && !out.contains(o));
        if outers.is_empty() {
            continue;
        }
        for ci in sites {
            let within = chains.entry(ci).or_insert_with(|| {
                let Some(c) = unit.classes.get(ci) else {
                    return Vec::new();
                };
                let mut v = outer_chain(facts, c.ty);
                v.push(c.ty);
                v
            });
            for o in &outers {
                if !within.contains(o) {
                    out.insert(*o);
                }
            }
        }
    }
    out
}

impl TypeUses {
    /// The uses in `unit`.
    pub(crate) fn new(unit: &UnitAst, facts: &UnitFacts<'_>) -> Self {
        let mut u = Self {
            complete: true,
            decls_complete: true,
            ..Self::default()
        };
        let mut buf = Vec::new();
        u.complete = for_each_unit_expr(unit, &mut |ci, owner, e| {
            buf.clear();
            expr_classes(facts, e, &mut buf);
            buf.sort_unstable();
            buf.dedup();
            for t in &buf {
                u.exprs.entry(*t).or_default().push((ci, owner));
            }
        });
        let mut part = Vec::new();
        for (ci, k) in unit.classes.iter().enumerate() {
            buf.clear();
            let mut record = |at: DeclAt, part: &mut Vec<TypeId>, buf: &mut Vec<TypeId>| {
                part.sort_unstable();
                part.dedup();
                for t in part.iter() {
                    u.decl_at.entry(*t).or_default().push((ci, at));
                }
                buf.append(part);
            };
            part.clear();
            for t in k.superclass.iter().chain(&k.interfaces) {
                u.decls_complete &= type_classes_listed(t, &mut part);
            }
            record(DeclAt::Supertypes, &mut part, &mut buf);
            for (mi, m) in k.members.iter().enumerate() {
                part.clear();
                match m {
                    MemberAst::Method(m) => {
                        u.decls_complete &= type_classes_listed(&m.ret, &mut part);
                        for d in &m.body.locals {
                            u.decls_complete &= type_classes_listed(&d.ty, &mut part);
                        }
                    }
                    MemberAst::Field(f) => {
                        u.decls_complete &= type_classes_listed(&f.ty, &mut part);
                    }
                    MemberAst::Class(_) | MemberAst::Synth(_) => {}
                }
                record(DeclAt::Member(mi), &mut part, &mut buf);
            }
            buf.sort_unstable();
            buf.dedup();
            for t in &buf {
                u.decls.entry(*t).or_default().push(ci);
            }
        }
        // Kotlin's later passes fold the lambda classes that hold such names.
        if unit.kotlin.is_none() {
            u.through = named_through(unit, facts, &u.exprs, &u.decls);
        }
        u
    }

    /// Whether code or a declaration outside class `ty` names a class nested in it, so that
    /// the name, `Outer.Inner`, goes through `ty`: a local or anonymous class has no name
    /// there.
    pub(crate) fn named_through(&self, ty: TypeId) -> bool {
        self.through.contains(&ty)
    }

    /// The declarations naming `ty`: class position and where in it, in unit order.
    pub(crate) fn decl_at(&self, ty: TypeId) -> &[(usize, DeclAt)] {
        self.decl_at.get(&ty).map_or(&[], Vec::as_slice)
    }

    /// The expressions naming `ty`: class position and owner of each.
    pub(crate) fn exprs(&self, ty: TypeId) -> &[(usize, Owner)] {
        self.exprs.get(&ty).map_or(&[], Vec::as_slice)
    }

    /// The positions of the classes whose declarations (supertypes, fields, return types,
    /// local tables) name `ty`.
    pub(crate) fn decl_classes(&self, ty: TypeId) -> &[usize] {
        self.decls.get(&ty).map_or(&[], Vec::as_slice)
    }

    /// Whether a declaration outside class `ci` of the unit, or of another class of the
    /// program (the plan's declaration references), names `ty`. A class Java cannot name (an
    /// anonymous class, a lambda class) must not be named there (an R8 build strengthens a
    /// field's type to the class it holds).
    pub(crate) fn named_by_declarations(
        &self,
        unit: &UnitAst,
        facts: &UnitFacts<'_>,
        ci: usize,
        ty: TypeId,
    ) -> bool {
        let own = unit.classes.get(ci).map(|c| c.id);
        facts
            .plan
            .decl_refs()
            .of(crate::plan::RefKey::Class(ty))
            .iter()
            .any(|r| Some(*r) != own)
            || self
                .decls
                .get(&ty)
                .is_some_and(|v| v.iter().any(|c| *c != ci))
    }
}

// ---------------------------------------------------------------------------------------
// The type-check guard

/// A hash of every member's code: methods, field initialisers, enum constants' arguments,
/// and synthesised methods, which count for their cause (the member key [`Owner::key`]
/// gives their code).
fn code_prints(unit: &UnitAst) -> BTreeMap<MemberKey, u128> {
    let mut raw: Vec<(MemberKey, u32, bool, u128)> = Vec::new();
    let mut seq = 0u32;
    for c in &unit.classes {
        for m in &c.members {
            let (key, is_synth, h) = match m {
                MemberAst::Method(x) => (MemberKey::Method(x.id), false, crate::driver::hash_of(x)),
                MemberAst::Field(f) => (MemberKey::Field(f.id), false, crate::driver::hash_of(f)),
                MemberAst::Synth(s) => (s.cause, true, crate::driver::hash_of(s)),
                MemberAst::Class(_) => continue,
            };
            raw.push((key, seq, is_synth, h));
            seq = seq.wrapping_add(1);
        }
        for k in &c.enum_constants {
            raw.push((
                MemberKey::Field(k.field),
                seq,
                true,
                crate::driver::hash_of(k),
            ));
            seq = seq.wrapping_add(1);
        }
    }
    raw.sort_unstable_by_key(|&(k, s, _, _)| (k, s));
    let mut out: BTreeMap<MemberKey, u128> = BTreeMap::new();
    for (key, _, is_extra, h) in raw {
        out.entry(key)
            .and_modify(|acc| {
                *acc = if is_extra {
                    acc.rotate_left(7).wrapping_add(h)
                } else {
                    acc.wrapping_add(h)
                };
            })
            .or_insert(h);
    }
    out
}

/// The synthesised methods of a unit by cause: class and member positions.
type SynthsByCause = BTreeMap<MemberKey, Vec<(usize, usize)>>;

fn synths_by_cause(unit: &UnitAst) -> SynthsByCause {
    let mut out: SynthsByCause = BTreeMap::new();
    for (ci, c) in unit.classes.iter().enumerate() {
        for (mi, m) in c.members.iter().enumerate() {
            if let MemberAst::Synth(s) = m {
                out.entry(s.cause).or_default().push((ci, mi));
            }
        }
    }
    out
}

/// Runs one check of the guard on `fuel`: `verify` (charged its body's size) and then the
/// typing `check` (charged its steps). `None` when the fuel ran out, so the check could not
/// tell.
fn checked(
    fuel: &mut Fuel,
    body: Option<&dexrs_ast::Body>,
    verify: impl FnOnce() -> bool,
    check: impl FnOnce(&mut Fuel) -> bool,
) -> Option<bool> {
    if let Some(b) = body {
        fuel.consume(walk::node_count(&b.stmts) as u64 + 1).ok()?;
        if !verify() {
            return Some(false);
        }
    }
    let ok = check(fuel);
    if fuel.is_exhausted() {
        return None;
    }
    Some(ok)
}

/// Whether member `key` of `unit` passes the structural check and `check_types` (a method
/// at tier 1 or 2 with a body), or `check_expr` (a field initialiser, an enum constant's
/// arguments), and so does every method synthesised for it (`check_synth`). Members with
/// nothing to check, and hidden ones, pass. Every check is charged to `fuel`; `None` when
/// it ran out before the answer was known.
fn member_ok(
    unit: &UnitAst,
    index: &crate::UnitIndex<'_>,
    synths: &SynthsByCause,
    facts: &UnitFacts<'_>,
    key: MemberKey,
    fuel: &mut Fuel,
) -> Option<bool> {
    let own = match key {
        MemberKey::Method(id) => match index.method(id) {
            Some((c, m)) if m.hidden.is_none() && has_code(m) => checked(
                fuel,
                Some(&m.body),
                || dexrs_ast::verify(&m.body, m.kind).is_ok(),
                |fuel| {
                    let scope = crate::Scope::for_method(facts, unit, c, m).with_index(index);
                    crate::check_types_with_fuel(&m.body, &scope, fuel).is_ok()
                },
            )?,
            _ => true,
        },
        MemberKey::Field(id) => match index.field(id) {
            Some((c, f)) => {
                let mut ok = true;
                if let Some(init) = &f.init {
                    if f.hidden.is_none() {
                        ok &= checked(
                            fuel,
                            None,
                            || true,
                            |fuel| {
                                let scope =
                                    crate::Scope::for_field(facts, unit, c, f).with_index(index);
                                crate::check_expr_with_fuel(init, Some(&f.ty), &scope, fuel).is_ok()
                            },
                        )?;
                    }
                }
                if let Some(k) = c.enum_constants.iter().find(|k| k.field == id) {
                    for a in &k.args {
                        ok &= checked(
                            fuel,
                            None,
                            || true,
                            |fuel| {
                                let scope = crate::Scope::new(facts, c.ty).with_index(index);
                                crate::check_expr_with_fuel(a, None, &scope, fuel).is_ok()
                            },
                        )?;
                    }
                }
                ok
            }
            None => true,
        },
        MemberKey::Class(_) => true,
    };
    if !own {
        return Some(false);
    }
    for (ci, mi) in synths.get(&key).map(Vec::as_slice).unwrap_or_default() {
        let Some(c) = unit.classes.get(*ci) else {
            continue;
        };
        let Some(MemberAst::Synth(s)) = c.members.get(*mi) else {
            continue;
        };
        let ok = checked(
            fuel,
            Some(&s.body),
            || dexrs_ast::verify(&s.body, s.kind()).is_ok(),
            |fuel| {
                let scope = crate::Scope::for_synth(facts, unit, c, s).with_index(index);
                crate::check_types_with_fuel(&s.body, &scope, fuel).is_ok()
            },
        )?;
        if !ok {
            return Some(false);
        }
    }
    Some(true)
}

/// The members whose code differs between `before` and `after` and that pass their check in
/// `before` (or are new) but fail it in `after`. Hashing the code and every check are
/// charged to `fuel`; `None` when it ran out before the answer was known.
pub(crate) fn regressed(
    before: &UnitAst,
    after: &UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
) -> Option<Vec<MemberKey>> {
    fuel.consume(unit_size(before).saturating_add(unit_size(after)))
        .ok()?;
    let old = code_prints(before);
    let new = code_prints(after);
    let changed: Vec<MemberKey> = new
        .iter()
        .filter(|(k, h)| old.get(k) != Some(h))
        .map(|(k, _)| *k)
        .collect();
    if changed.is_empty() {
        return Some(Vec::new());
    }
    let (ia, sa) = (crate::UnitIndex::new(after), synths_by_cause(after));
    let (ib, sb) = (crate::UnitIndex::new(before), synths_by_cause(before));
    let mut out = Vec::new();
    for k in changed {
        if !member_ok(after, &ia, &sa, facts, k, fuel)?
            && member_ok(before, &ib, &sb, facts, k, fuel)?
        {
            out.push(k);
        }
    }
    Some(out)
}

/// The outcome of [`guarded`].
#[derive(Debug, Default)]
pub(crate) struct Guarded {
    /// Whether the unit holds a run of the rewrite that changed something.
    pub(crate) changed: bool,
    /// Whether every run made some member fail its check, so that the unit is as it was
    /// before the first: what the last run recorded on the side describes code that is
    /// gone, and must be discarded.
    pub(crate) gave_up: bool,
    /// The members whose rewritten code failed its check: the runs after the first left
    /// them alone.
    pub(crate) left: BTreeSet<MemberKey>,
}

/// The most runs [`guarded`] makes.
const GUARD_RUNS: usize = 8;

/// Runs `rewrite`, which leaves alone the code of the members its second argument lists
/// and spends the fuel it is given; when a member it changed checked before and fails after
/// (`regressed`), restores the unit and runs it again with those members left alone too, at
/// most [`GUARD_RUNS`] times, and then not at all ([`Guarded::gave_up`]).
///
/// The guard's own work is charged to `fuel` as well: the copy of the unit each run keeps,
/// the hashing of its code, and every check, on the pass's fuel rather than budgets of their
/// own. When the fuel runs out before the checks have answered, the run is undone as if it
/// had regressed and the guard stops ([`Guarded::gave_up`]): a rewrite is never kept
/// unchecked.
pub(crate) fn guarded(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    mut rewrite: impl FnMut(&mut UnitAst, &BTreeSet<MemberKey>, &mut Fuel) -> bool,
) -> Guarded {
    let mut left: BTreeSet<MemberKey> = BTreeSet::new();
    for _ in 0..GUARD_RUNS {
        if fuel.consume(unit_size(unit)).is_err() {
            return Guarded {
                changed: false,
                gave_up: false,
                left,
            };
        }
        let before = unit.clone();
        if !rewrite(unit, &left, fuel) {
            return Guarded {
                changed: false,
                gave_up: false,
                left,
            };
        }
        let Some(bad) = regressed(&before, unit, facts, fuel) else {
            *unit = before;
            return Guarded {
                changed: false,
                gave_up: true,
                left,
            };
        };
        if bad.is_empty() {
            return Guarded {
                changed: true,
                gave_up: false,
                left,
            };
        }
        *unit = before;
        left.extend(bad);
    }
    Guarded {
        changed: false,
        gave_up: true,
        left,
    }
}

// ---------------------------------------------------------------------------------------
// Comparison

/// Whether statements `a` and `b` are the same code, provenance aside.
pub(crate) fn same_stmt(a: &Stmt, b: &Stmt) -> bool {
    let strip = |s: &Stmt| {
        let mut v = vec![s.clone()];
        walk::rewrite_exprs(&mut v, |x| {
            x.prov = None;
            false
        });
        v
    };
    strip(a) == strip(b)
}

// ---------------------------------------------------------------------------------------
// Shapes

/// The arguments of a top-level `CtorCall` statement and where it stands in `stmts`.
pub(crate) fn ctor_call_at(stmts: &[Stmt]) -> Option<usize> {
    stmts
        .iter()
        .position(|s| matches!(s, Stmt::CtorCall { .. }))
}

/// The field of `obj.f` when `obj` is `this`.
pub(crate) fn this_field(e: &Expr) -> Option<FieldId> {
    match &e.kind {
        ExprKind::Field {
            obj: Some(o),
            field,
        } if matches!(o.kind, ExprKind::This) => Some(*field),
        _ => None,
    }
}

/// `e` without the casts that only repair its static type: reference casts without
/// provenance (no `check-cast` instruction stands behind them, `docs/STRUCTURE.md` §3), which
/// change nothing at run time.
pub(crate) fn strip_repairs(e: &Expr) -> &Expr {
    let mut cur = e;
    for _ in 0..walk::WALK_DEPTH {
        match &cur.kind {
            ExprKind::Cast { ty, e: inner }
                if cur.prov.is_none() && ty.is_reference() && inner.ty.is_reference() =>
            {
                cur = inner;
            }
            _ => break,
        }
    }
    cur
}

/// Whether evaluating `e` uses the object under construction: `this`, `super`, an
/// enclosing instance (read through `this`), a method reference on `super`, or an
/// anonymous class (whose body may read its enclosing instance). A walk too deep to finish
/// counts as using it.
pub(crate) fn expr_uses_this(e: &Expr) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr_in(e, &mut |x| hit |= names_this(x));
    hit || w.truncated
}

/// Whether statements `stmts` use the object under construction, as [`expr_uses_this`]
/// tells for their expressions; a local class declaration counts as using it.
pub(crate) fn stmts_use_this(stmts: &[Stmt]) -> bool {
    let (mut local_class, mut named) = (false, false);
    let w = walk::for_each_node(
        stmts,
        &mut |s| local_class |= matches!(s, Stmt::LocalClass(_)),
        &mut |x| named |= names_this(x),
    );
    local_class || named || w.truncated
}

/// Whether expression `x` itself (not its operands) names the object under construction.
pub(crate) fn names_this(x: &Expr) -> bool {
    match &x.kind {
        ExprKind::This
        | ExprKind::Super
        | ExprKind::OuterThis(_)
        | ExprKind::OuterSuper(_)
        | ExprKind::New { body: Some(_), .. } => true,
        ExprKind::MethodRef { qualifier, .. } => {
            matches!(
                qualifier,
                JRefQualifier::Super | JRefQualifier::IfaceSuper(_)
            )
        }
        _ => false,
    }
}

/// Whether `e` is the `null` literal.
pub(crate) const fn is_null(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Lit(Literal::Null))
}

/// Whether evaluating `e` has no effect and cannot throw, so that it may be evaluated
/// earlier, later or not at all: literals, locals, `this`, class literals, and operations
/// on such values that run no code and convert nothing, namely unary, binary (no integer
/// division or remainder) and conditional operations over primitive operands, `==` and
/// `!=` between two references, a string concatenation of primitives, `String`s and
/// `null` (concatenating any other object calls its `toString()`), a conditional choosing
/// between two references neither of which is a box, and primitive casts. A box operand of
/// an arithmetic or comparison operator, `!`, a condition, or a conditional's branch
/// against a primitive or another box is unboxed, which throws on `null`. `known` gives
/// `String` and the box classes.
pub(crate) fn is_pure_value(known: &KnownTypes, e: &Expr) -> bool {
    fn is_box(known: &KnownTypes, t: &JType) -> bool {
        matches!(t, JType::Class { ty, .. } if known.unbox(*ty).is_some())
    }
    fn is_string(known: &KnownTypes, t: &JType) -> bool {
        matches!(t, JType::Class { ty, .. } if known.string == Some(*ty))
    }
    fn go(known: &KnownTypes, e: &Expr, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        let prims = |xs: &[&Expr]| xs.iter().all(|x| x.ty.is_primitive());
        match &e.kind {
            ExprKind::Lit(_)
            | ExprKind::Local(_)
            | ExprKind::This
            | ExprKind::OuterThis(_)
            | ExprKind::ClassLit(_) => true,
            ExprKind::Unary { op, e: x } => {
                !op.is_increment() && prims(&[x]) && go(known, x, depth + 1)
            }
            ExprKind::Binary { op, l, r } => {
                let concat = *op == dexrs_ast::JBinOp::Add
                    && (is_string(known, &l.ty) || is_string(known, &r.ty));
                let operands_ok = if concat {
                    [l, r].iter().all(|x| {
                        x.ty.is_primitive()
                            || is_string(known, &x.ty)
                            || matches!(x.ty, JType::Null)
                    })
                } else if matches!(op, dexrs_ast::JBinOp::Eq | dexrs_ast::JBinOp::Ne)
                    && l.ty.is_reference()
                    && r.ty.is_reference()
                {
                    // A reference comparison: nothing is unboxed.
                    true
                } else {
                    let int_div = matches!(op, dexrs_ast::JBinOp::Div | dexrs_ast::JBinOp::Rem)
                        && !matches!(l.ty.prim(), Some(Prim::Float | Prim::Double));
                    !int_div && prims(&[l, r])
                };
                operands_ok && go(known, l, depth + 1) && go(known, r, depth + 1)
            }
            ExprKind::Cond { c, t, e: x } => {
                let branches_ok = prims(&[t, x])
                    || ([t, x]
                        .iter()
                        .all(|b| b.ty.is_reference() && !is_box(known, &b.ty))
                        && e.ty.is_reference());
                prims(&[c])
                    && branches_ok
                    && go(known, c, depth + 1)
                    && go(known, t, depth + 1)
                    && go(known, x, depth + 1)
            }
            ExprKind::Cast { ty, e: x } => {
                ty.is_primitive() && x.ty.is_primitive() && go(known, x, depth + 1)
            }
            _ => false,
        }
    }
    go(known, e, 0)
}

/// Adds the classes `ty` names to `out`, as [`type_classes`] does; returns whether `ty` was
/// shallow enough to list them all (at most 64 levels, where [`type_mentions`] answers
/// `true` for any class beyond).
pub(crate) fn type_classes_listed(ty: &JType, out: &mut Vec<TypeId>) -> bool {
    fn deep(t: &JType, depth: usize) -> bool {
        if depth > 64 {
            return true;
        }
        match t {
            JType::Class { args, outer, .. } => {
                args.iter()
                    .any(|a| a.ty().is_some_and(|x| deep(x, depth + 1)))
                    || outer.as_deref().is_some_and(|o| deep(o, depth + 1))
            }
            JType::Array(x) => deep(x, depth + 1),
            JType::Wildcard(a) => a.ty().is_some_and(|x| deep(x, depth + 1)),
            JType::Intersection(parts) => parts.iter().any(|p| deep(p, depth + 1)),
            JType::Prim(_) | JType::TypeVar { .. } | JType::Null => false,
        }
    }
    type_classes(ty, out);
    !deep(ty, 0)
}

/// Whether `ty` names class `c` anywhere (type arguments, arrays, bounds included).
pub(crate) fn type_mentions(ty: &JType, c: TypeId) -> bool {
    fn go(t: &JType, c: TypeId, depth: usize) -> bool {
        if depth > 64 {
            return true;
        }
        match t {
            JType::Class { ty, args, outer } => {
                *ty == c
                    || args
                        .iter()
                        .any(|a| a.ty().is_some_and(|x| go(x, c, depth + 1)))
                    || outer.as_deref().is_some_and(|o| go(o, c, depth + 1))
            }
            JType::Array(x) => go(x, c, depth + 1),
            JType::Wildcard(a) => a.ty().is_some_and(|x| go(x, c, depth + 1)),
            JType::Intersection(parts) => parts.iter().any(|p| go(p, c, depth + 1)),
            JType::Prim(_) | JType::TypeVar { .. } | JType::Null => false,
        }
    }
    go(ty, c, 0)
}

// ---------------------------------------------------------------------------------------
// Locals

/// Replaces every read of a local that `subst` maps with a copy of its replacement (keeping
/// the read's provenance when the replacement has none) in `stmts`; returns whether every
/// part was reached.
pub(crate) fn subst_locals(stmts: &mut Vec<Stmt>, subst: &BTreeMap<LocalId, Expr>) -> bool {
    if subst.is_empty() {
        return true;
    }
    let r = walk::rewrite_exprs(stmts, |e| subst_one(e, subst));
    !r.walked.truncated
}

/// [`subst_locals`] over one expression.
pub(crate) fn subst_locals_expr(e: &mut Expr, subst: &BTreeMap<LocalId, Expr>) -> bool {
    if subst.is_empty() {
        return true;
    }
    let r = walk::rewrite_expr_tree(e, |x| subst_one(x, subst));
    !r.walked.truncated
}

fn subst_one(e: &mut Expr, subst: &BTreeMap<LocalId, Expr>) -> bool {
    if let ExprKind::Local(l) = e.kind {
        if let Some(r) = subst.get(&l) {
            walk::replace_expr(e, r.clone());
            return true;
        }
    }
    false
}

/// Renumbers every local and label of `stmts`: locals through `locals` (ids it does not map
/// stay), labels by adding `label_base`. Declarations, loop variables, catch parameters,
/// resources and lambda parameters included. Returns whether every part was reached.
pub(crate) fn renumber(
    stmts: &mut [Stmt],
    locals: &BTreeMap<LocalId, LocalId>,
    label_base: u32,
) -> bool {
    let mut complete = true;
    renumber_list(stmts, locals, label_base, 0, &mut complete);
    complete
}

/// [`renumber`] over one expression.
pub(crate) fn renumber_expr(
    e: &mut Expr,
    locals: &BTreeMap<LocalId, LocalId>,
    label_base: u32,
) -> bool {
    let mut complete = true;
    renumber_e(e, locals, label_base, 0, &mut complete);
    complete
}

fn map_local(l: &mut LocalId, locals: &BTreeMap<LocalId, LocalId>) {
    if let Some(n) = locals.get(l) {
        *l = *n;
    }
}

fn map_label(l: &mut LabelId, base: u32) {
    l.0 = l.0.saturating_add(base);
}

fn renumber_list(
    stmts: &mut [Stmt],
    locals: &BTreeMap<LocalId, LocalId>,
    base: u32,
    depth: usize,
    complete: &mut bool,
) {
    if depth > WALK_DEPTH {
        *complete = false;
        return;
    }
    for s in stmts.iter_mut() {
        renumber_s(s, locals, base, depth, complete);
    }
}

fn renumber_s(
    s: &mut Stmt,
    locals: &BTreeMap<LocalId, LocalId>,
    base: u32,
    depth: usize,
    complete: &mut bool,
) {
    if depth > WALK_DEPTH {
        *complete = false;
        return;
    }
    match s {
        Stmt::Declare { local, .. } => map_local(local, locals),
        Stmt::ForEach { var, label, .. } => {
            map_local(var, locals);
            if let Some(l) = label {
                map_label(l, base);
            }
        }
        Stmt::While { label, .. } | Stmt::DoWhile { label, .. } | Stmt::For { label, .. } => {
            if let Some(l) = label {
                map_label(l, base);
            }
        }
        Stmt::Try {
            resources, catches, ..
        } => {
            for r in resources.iter_mut() {
                map_local(&mut r.local, locals);
            }
            for c in catches.iter_mut() {
                map_local(&mut c.param, locals);
            }
        }
        Stmt::Break(Some(l)) | Stmt::Continue(Some(l)) => map_label(l, base),
        Stmt::Labeled { label, .. } => map_label(label, base),
        _ => {}
    }
    walk::stmt_parts_mut(s, &mut |p| match p {
        PartMut::Stmts(list) => renumber_list(list, locals, base, depth + 1, complete),
        PartMut::Stmt(inner) => renumber_s(inner, locals, base, depth + 1, complete),
        PartMut::Expr(e) => renumber_e(e, locals, base, depth + 1, complete),
    });
}

fn renumber_e(
    e: &mut Expr,
    locals: &BTreeMap<LocalId, LocalId>,
    base: u32,
    depth: usize,
    complete: &mut bool,
) {
    if depth > WALK_DEPTH {
        *complete = false;
        return;
    }
    match &mut e.kind {
        ExprKind::Local(l) => map_local(l, locals),
        ExprKind::Lambda { params, .. } => {
            for p in params.iter_mut() {
                map_local(p, locals);
            }
        }
        _ => {}
    }
    walk::expr_parts_mut(e, &mut |p| match p {
        PartMut::Stmts(list) => renumber_list(list, locals, base, depth + 1, complete),
        PartMut::Stmt(inner) => renumber_s(inner, locals, base, depth + 1, complete),
        PartMut::Expr(x) => renumber_e(x, locals, base, depth + 1, complete),
    });
}

/// The highest label number used in `stmts`, plus one (0 when none).
pub(crate) fn next_label(stmts: &[Stmt]) -> u32 {
    let mut next = 0u32;
    walk::for_each_stmt(stmts, &mut |s| {
        let l = match s {
            Stmt::Labeled { label, .. } => Some(*label),
            Stmt::While { label, .. }
            | Stmt::DoWhile { label, .. }
            | Stmt::For { label, .. }
            | Stmt::ForEach { label, .. } => *label,
            _ => None,
        };
        if let Some(l) = l {
            next = next.max(l.0.saturating_add(1));
        }
    });
    next
}

/// The parameter locals of `m`, in order.
pub(crate) fn param_locals(m: &MethodAst) -> Vec<LocalId> {
    m.params.iter().map(|p| p.local).collect()
}

/// The position of local `l` among the parameters of `m`.
pub(crate) fn param_index(m: &MethodAst, l: LocalId) -> Option<usize> {
    m.params.iter().position(|p| p.local == l)
}

/// Whether local `l` of `body` is effectively final: a parameter never assigned, or a
/// variable assigned once (its declaration or one assignment), from the uses
/// [`walk::local_uses`] counted for `body` (`None` when the count did not see everything,
/// which answers no). A pass asking about many locals of one body counts once.
pub(crate) fn effectively_final_in(
    uses: Option<&[walk::LocalUses]>,
    body: &Body,
    l: LocalId,
) -> bool {
    let Some(u) = uses.and_then(|u| u.get(l.index())) else {
        return false;
    };
    match body.local(l).map(|d| d.role) {
        Some(LocalRole::Param | LocalRole::Captured(_)) => u.writes == 0,
        Some(LocalRole::Var) => u.writes <= 1,
        None => false,
    }
}

/// A new variable of type `ty` named `hint`, appended to `body`'s table.
pub(crate) fn new_var(
    body: &mut Body,
    ty: JType,
    hint: Option<dexrs_model::StringId>,
) -> Option<LocalId> {
    let mut d = LocalDecl::var(ty);
    d.name_hint = hint.map(dexrs_ast::NameHint::Dex);
    body.add_local(d)
}

/// `T.this` for an enclosing class `ty`.
pub(crate) fn outer_this(ty: TypeId) -> Expr {
    Expr::synth(ExprKind::OuterThis(ty), JType::class(ty))
}

/// Removes the parameters at `drop` (positions) from `m`'s parameter list.
pub(crate) fn drop_params(m: &mut MethodAst, drop: &[usize]) {
    let mut i = 0;
    m.params.retain(|_| {
        let keep = !drop.contains(&i);
        i += 1;
        keep
    });
}

/// `args` without the positions in `drop`.
pub(crate) fn drop_args(args: &mut Vec<Expr>, drop: &[usize]) {
    let mut i = 0;
    args.retain(|_| {
        let keep = !drop.contains(&i);
        i += 1;
        keep
    });
}

/// Whether every expression in `stmts` that `pred` accepts was found, and none: the walk
/// reached everything and nothing matched.
pub(crate) fn surely_none(stmts: &[Stmt], pred: impl FnMut(&Expr) -> bool) -> bool {
    walk::find_exprs(stmts, pred).surely_none()
}

/// The value a lambda's body returns when it is `return e;` alone, or the statement
/// expression when it is one expression statement.
pub(crate) fn lambda_body_of(stmts: Vec<Stmt>, void: bool) -> LambdaBody {
    if let [single] = stmts.as_slice() {
        match single {
            Stmt::Return(Some(_)) if !void => {
                if let Some(Stmt::Return(Some(e))) = stmts.into_iter().next() {
                    return LambdaBody::Expr(Box::new(e));
                }
                return LambdaBody::Block(Vec::new());
            }
            Stmt::Expr(e) if void && e.is_statement_expression() => {
                if let Some(Stmt::Expr(e)) = stmts.into_iter().next() {
                    return LambdaBody::Expr(Box::new(e));
                }
                return LambdaBody::Block(Vec::new());
            }
            _ => {}
        }
    }
    LambdaBody::Block(stmts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(v: i32) -> Expr {
        Expr::lit(Literal::Int(v), JType::INT)
    }

    #[test]
    fn same_stmt_ignores_provenance() {
        let prov = dexrs_ast::Provenance {
            method: MethodId(1),
            at: dexrs_model::CodeUnit(3),
        };
        let a = int(1).with_prov(Some(prov));
        assert!(!same_stmt(
            &Stmt::Return(Some(a.clone())),
            &Stmt::Return(Some(int(2)))
        ));
        assert!(same_stmt(
            &Stmt::Return(Some(a)),
            &Stmt::Return(Some(int(1)))
        ));
    }

    #[test]
    fn pure_values_exclude_effects_and_integer_division() {
        let l = Expr::local(LocalId(0), JType::INT);
        let mul = Expr::synth(
            ExprKind::Binary {
                op: dexrs_ast::JBinOp::Mul,
                l: Box::new(l.clone()),
                r: Box::new(int(10)),
            },
            JType::INT,
        );
        let known = KnownTypes::default();
        assert!(is_pure_value(&known, &mul));
        let div = Expr::synth(
            ExprKind::Binary {
                op: dexrs_ast::JBinOp::Div,
                l: Box::new(l.clone()),
                r: Box::new(int(10)),
            },
            JType::INT,
        );
        assert!(!is_pure_value(&known, &div));
        let inc = Expr::synth(
            ExprKind::Unary {
                op: dexrs_ast::JUnOp::PostInc,
                e: Box::new(l),
            },
            JType::INT,
        );
        assert!(!is_pure_value(&known, &inc));
    }

    #[test]
    fn pure_values_exclude_concatenated_objects_and_unboxing() {
        let string = TypeId(1);
        let integer = TypeId(2);
        let object = TypeId(3);
        let mut known = KnownTypes {
            string: Some(string),
            ..KnownTypes::default()
        };
        known.boxes[4] = Some(integer);
        known.boxes[5] = Some(TypeId(4));
        let bin = |op, l: Expr, r: Expr, ty: JType| {
            Expr::synth(
                ExprKind::Binary {
                    op,
                    l: Box::new(l),
                    r: Box::new(r),
                },
                ty,
            )
        };
        let lit_s = Expr::lit(Literal::Str("v".into()), JType::class(string));
        let s = Expr::local(LocalId(0), JType::class(string));
        let o = Expr::local(LocalId(1), JType::class(object));
        let n = Expr::local(LocalId(2), JType::class(integer));
        let add = dexrs_ast::JBinOp::Add;
        // "v" + s and "v" + 1 run no code; "v" + o calls o.toString().
        assert!(is_pure_value(
            &known,
            &bin(add, lit_s.clone(), s.clone(), JType::class(string))
        ));
        assert!(is_pure_value(
            &known,
            &bin(add, lit_s.clone(), int(1), JType::class(string))
        ));
        assert!(!is_pure_value(
            &known,
            &bin(add, lit_s, o.clone(), JType::class(string))
        ));
        // n + 1 unboxes n; n == o compares references, n == 1 unboxes.
        assert!(!is_pure_value(
            &known,
            &bin(add, n.clone(), int(1), JType::INT)
        ));
        let eq = dexrs_ast::JBinOp::Eq;
        assert!(is_pure_value(
            &known,
            &bin(eq, n.clone(), o.clone(), JType::BOOLEAN)
        ));
        assert!(!is_pure_value(
            &known,
            &bin(eq, n.clone(), int(1), JType::BOOLEAN)
        ));
        // A conditional between two boxes may unbox (an Integer and a Long are promoted to
        // long); between other references it does not.
        let cond = |t: Expr, e: Expr, ty: JType| {
            Expr::synth(
                ExprKind::Cond {
                    c: Box::new(Expr::lit(Literal::Bool(true), JType::BOOLEAN)),
                    t: Box::new(t),
                    e: Box::new(e),
                },
                ty,
            )
        };
        assert!(!is_pure_value(
            &known,
            &cond(
                n,
                Expr::local(LocalId(3), JType::class(TypeId(4))),
                JType::LONG
            )
        ));
        assert!(is_pure_value(&known, &cond(s, o, JType::class(object))));
    }

    #[test]
    fn renumbering_maps_locals_labels_and_declarations() {
        let mut stmts = vec![
            Stmt::Declare {
                local: LocalId(0),
                init: Some(int(1)),
            },
            Stmt::Labeled {
                label: LabelId(0),
                stmt: Box::new(Stmt::Break(Some(LabelId(0)))),
            },
            Stmt::Return(Some(Expr::local(LocalId(0), JType::INT))),
        ];
        let map = BTreeMap::from([(LocalId(0), LocalId(5))]);
        assert!(renumber(&mut stmts, &map, 3));
        assert!(matches!(
            stmts[0],
            Stmt::Declare {
                local: LocalId(5),
                ..
            }
        ));
        assert!(
            matches!(&stmts[1], Stmt::Labeled { label: LabelId(3), stmt } if matches!(**stmt, Stmt::Break(Some(LabelId(3)))))
        );
        assert!(
            matches!(&stmts[2], Stmt::Return(Some(e)) if walk::as_local(e) == Some(LocalId(5)))
        );
        assert_eq!(next_label(&stmts), 4);
    }

    #[test]
    fn substitution_replaces_reads_and_keeps_provenance() {
        let prov = dexrs_ast::Provenance {
            method: MethodId(1),
            at: dexrs_model::CodeUnit(3),
        };
        let mut stmts = vec![Stmt::Return(Some(
            Expr::local(LocalId(1), JType::INT).with_prov(Some(prov)),
        ))];
        let map = BTreeMap::from([(LocalId(1), int(7))]);
        assert!(subst_locals(&mut stmts, &map));
        let Stmt::Return(Some(e)) = &stmts[0] else {
            panic!("shape");
        };
        assert!(matches!(e.kind, ExprKind::Lit(Literal::Int(7))));
        assert_eq!(e.prov, Some(prov));
    }

    #[test]
    fn lambda_bodies_collapse_to_expressions() {
        let b = lambda_body_of(vec![Stmt::Return(Some(int(1)))], false);
        assert!(matches!(b, LambdaBody::Expr(_)));
        let b = lambda_body_of(vec![Stmt::Return(None)], true);
        assert!(matches!(b, LambdaBody::Block(_)));
    }
}
