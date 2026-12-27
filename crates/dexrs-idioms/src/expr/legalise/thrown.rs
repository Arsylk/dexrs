//! The checked exceptions javac's flow analysis (JLS §11.2) sees code throw, for the
//! clauses that depend on them: a catch clause needs a body that can throw its type
//! ([`super::catches`]), and a method or lambda may leave no checked exception unreported
//! ([`super::sneaky`]).
//!
//! What counts is the printed code, not the bytecode: a call throws what the method *javac*
//! finds declares, which is a member of the receiver's static type and may declare less than
//! the method the reference names (`StringBuilder.append` through a reference to
//! `Appendable.append`, a `clone()` a superclass redeclares). A `throw` of a catch parameter
//! that is never assigned throws what its `try` body can throw and its clause catches
//! (precise rethrow, JLS §11.2.2); any other `throw` its operand's static type; a bare
//! `throw null` nothing. A nested catch clause takes what it surely catches, a lambda's body
//! is the lambda's, and a `finally` that cannot complete normally discards everything.
//!
//! Each class comes with whether the rules decide it ([`Thrown::sure`]). An undecided one
//! (a receiver whose type is not known, an exception typed by a type variable) counts for
//! what may be unreported and not for what a catch clause needs.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    CatchClause, Expr, ExprKind, JType, Literal, LocalId, Stmt, can_complete_normally,
};
use dexrs_ir::InvokeTarget;
use dexrs_model::{InvokeKind, MethodId, Subtype, TypeId};

use crate::expr::cx::Cx;
use crate::expr::overload::{LookupNames, methods_named, printed_method_name};
use crate::walk;

/// How many classes a member search visits at most.
const MAX_SEARCH: usize = 64;

/// One checked exception class code throws, or a superclass of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Thrown {
    /// The class.
    pub(crate) ty: TypeId,
    /// Whether javac surely sees it thrown.
    pub(crate) sure: bool,
}

/// The classes a `throws` clause names, a type variable by its erasure and not sure.
fn listed(cx: &Cx<'_>, throws: &[JType]) -> Vec<Thrown> {
    throws
        .iter()
        .filter_map(|t| match t {
            JType::Class { ty, .. } => Some(Thrown {
                ty: *ty,
                sure: true,
            }),
            _ => Some(Thrown {
                ty: cx.erased_class(t)?,
                sure: false,
            }),
        })
        .collect()
}

/// The exceptions the `throws` clause of `m`, invoked as `kind`, prints, as far as they are
/// known: of a method of the unit as it stands there, of another program method as the plan
/// has it, of a framework method as it is declared.
pub(crate) fn declared_throws(cx: &Cx<'_>, m: MethodId, kind: InvokeKind) -> Vec<JType> {
    let program = cx.program();
    // The plan and the unit know a method by its declaration's id, not by the id of a
    // reference through a subclass.
    let m = crate::class::declaration_of(program, m, kind);
    if let Some((_, ast)) = cx.index.method(m) {
        return ast.throws.clone();
    }
    if let Some(t) = cx.facts.plan.throws(m) {
        return t.printed.iter().map(|x| JType::class(*x)).collect();
    }
    let decl = program
        .resolve_method_decl(m, kind)
        .map(|(_, d)| d)
        .or_else(|| program.method_decl(m));
    decl.map(|d| d.throws.iter().map(|x| JType::class(*x)).collect())
        .unwrap_or_default()
}

/// The parameter part of method descriptor `d`.
fn params_of(d: &str) -> &str {
    d.rsplit_once(')').map_or(d, |(p, _)| p)
}

/// The `throws` clause of the member printed as `name` with the parameters of `descriptor`
/// that javac finds from class `from`: the nearest declaration on its superclass chain, then in
/// its interfaces. `None` when there is none or a class of the walk is not known.
fn member_throws(cx: &Cx<'_>, from: TypeId, name: &str, descriptor: &str) -> Option<Vec<JType>> {
    let params = params_of(descriptor);
    let program = cx.program();
    let symbols = cx.symbols();
    let mut interfaces: Vec<TypeId> = Vec::new();
    let mut seen: BTreeSet<TypeId> = BTreeSet::new();
    let mut next = Some(from);
    let mut at = 0;
    loop {
        let t = if let Some(t) = next {
            t
        } else {
            at += 1;
            *interfaces.get(at - 1)?
        };
        if !seen.insert(t) {
            next = None;
            continue;
        }
        if seen.len() > MAX_SEARCH {
            return None;
        }
        cx.charge(1);
        let decl = program.class_decl(t)?;
        if let Some(def) = program.class(t) {
            // By printed names alone: a method renamed because another shares its name and
            // parameters is no candidate for the other's.
            let same_name = methods_named(cx, t, def, LookupNames::new(name, None));
            let methods = || {
                same_name
                    .iter()
                    .filter_map(|&i| def.methods.get(i))
                    .filter(|md| printed_method_name(cx, md.id) == Some(name))
            };
            let hit = methods()
                .filter_map(|md| {
                    let d = symbols.proto_descriptor(symbols.get_method(md.id)?.proto);
                    let key = (md.access.is_bridge(), d != descriptor);
                    (params_of(&d) == params).then_some((key, md))
                })
                .min_by_key(|(key, _)| *key)
                .map(|(_, md)| md);
            if let Some(md) = hit {
                if !md.access.is_bridge() {
                    return Some(declared_throws(cx, md.id, InvokeKind::Virtual));
                }
                // A bridge does not print: the member is the method it stands for, when only
                // one can be it.
                let arity = |m: MethodId| {
                    let p = symbols.get_proto(symbols.get_method(m)?.proto)?;
                    Some(p.params.len())
                };
                let mut targets = methods().filter(|x| {
                    !x.access.is_bridge() && !x.access.is_static() && arity(x.id) == arity(md.id)
                });
                return match (targets.next(), targets.next()) {
                    (Some(x), None) => Some(declared_throws(cx, x.id, InvokeKind::Virtual)),
                    _ => None,
                };
            }
        } else {
            let methods = program.framework_methods(t, name);
            cx.charge(methods.len() as u64);
            // A class set lists a class file's bridges, which javac does not call.
            let hit = methods
                .iter()
                .filter(|f| params_of(&f.descriptor) == params)
                .min_by_key(|f| f.decl.access.is_bridge());
            if let Some(fm) = hit {
                return Some(fm.decl.throws.iter().map(|x| JType::class(*x)).collect());
            }
        }
        interfaces.extend(decl.interfaces.iter().copied());
        next = decl.superclass;
    }
}

/// The catch parameters of a body.
#[derive(Debug, Default)]
pub(crate) struct Parameters {
    /// Every one of them.
    all: BTreeSet<LocalId>,
    /// The locals the body assigns: a parameter among them has no precise type.
    assigned: BTreeSet<LocalId>,
}

/// The catch parameters of `body`, a whole body.
pub(crate) fn parameters(body: &[Stmt]) -> Parameters {
    let mut out = Parameters::default();
    walk::for_each_stmt(body, &mut |s| {
        if let Stmt::Try { catches, .. } = s {
            out.all.extend(catches.iter().map(|c| c.param));
        }
    });
    if !out.all.is_empty() {
        walk::for_each_expr(body, &mut |e| {
            let target = match &e.kind {
                ExprKind::Assign { target, .. } => Some(target),
                ExprKind::Unary { op, e } if op.is_increment() => Some(e),
                _ => None,
            };
            out.assigned.extend(target.and_then(|t| walk::as_local(t)));
        });
    }
    out
}

/// The checked exceptions code throws, over one body.
pub(crate) struct Throws<'c, 'a> {
    cx: &'c Cx<'a>,
    /// The catch parameters of the whole body ([`parameters`]).
    parameters: &'c Parameters,
    /// What a `throw` of each catch parameter in scope throws.
    params: RefCell<BTreeMap<LocalId, Vec<Thrown>>>,
}

impl<'c, 'a> Throws<'c, 'a> {
    /// The analysis of code of a body with the catch parameters `parameters`.
    pub(crate) const fn new(cx: &'c Cx<'a>, parameters: &'c Parameters) -> Self {
        Self {
            cx,
            parameters,
            params: RefCell::new(BTreeMap::new()),
        }
    }

    fn sub(&self, a: TypeId, b: TypeId) -> Subtype {
        if a == b {
            return Subtype::Yes;
        }
        self.cx.program().is_subtype(a, b)
    }

    /// Whether `t` is a checked exception class (`Exception` and `Throwable` included); a
    /// class whose hierarchy is not known is not.
    pub(crate) fn is_checked(&self, t: TypeId) -> bool {
        let known = self.cx.facts.plan.known();
        self.sub(t, self.cx.program().throwable_type()) == Subtype::Yes
            && [known.runtime_exception, known.error]
                .into_iter()
                .flatten()
                .all(|u| self.sub(t, u) == Subtype::No)
    }

    fn add(&self, out: &mut Vec<Thrown>, items: impl IntoIterator<Item = Thrown>) {
        for i in items {
            if !out.contains(&i) && self.is_checked(i.ty) {
                out.push(i);
            }
        }
    }

    /// The checked exceptions `stmts` throw out of themselves, each once.
    pub(crate) fn list(&self, stmts: &[Stmt]) -> Vec<Thrown> {
        let mut out = Vec::new();
        self.stmts(stmts, 0, &mut out);
        out
    }

    /// The checked exceptions the evaluation of `e` throws, each once.
    pub(crate) fn expression(&self, e: &Expr) -> Vec<Thrown> {
        let mut out = Vec::new();
        self.expr(e, &mut out);
        out
    }

    /// The checked exceptions a call declaring `throws` throws.
    pub(crate) fn clause(&self, throws: &[JType]) -> Vec<Thrown> {
        let mut out = Vec::new();
        self.add(&mut out, listed(self.cx, throws));
        out
    }

    fn stmts(&self, stmts: &[Stmt], depth: usize, out: &mut Vec<Thrown>) {
        if depth > walk::WALK_DEPTH {
            return;
        }
        for s in stmts {
            self.stmt(s, depth, out);
        }
    }

    fn stmt(&self, s: &Stmt, depth: usize, out: &mut Vec<Thrown>) {
        match s {
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                let mut inner = Vec::new();
                for r in resources {
                    self.add(&mut inner, self.resource(r));
                }
                self.stmts(body, depth + 1, &mut inner);
                let mut left = Vec::new();
                for c in catches {
                    let caught = self.caught(&mut inner, c);
                    self.params.borrow_mut().insert(c.param, caught);
                    self.stmts(&c.body, depth + 1, &mut left);
                }
                if let Some(f) = finally {
                    if !can_complete_normally(f) {
                        inner.clear();
                        left.clear();
                    }
                    self.stmts(f, depth + 1, &mut left);
                }
                self.add(out, inner);
                self.add(out, left);
            }
            Stmt::Throw(e) => {
                self.expr(e, out);
                self.add(out, self.thrown_value(e));
            }
            Stmt::CtorCall {
                ctor: Some(c),
                args,
                outer,
                ..
            } => {
                for a in outer.iter().chain(args) {
                    self.expr(a, out);
                }
                let throws = declared_throws(self.cx, *c, InvokeKind::Direct);
                self.add(out, listed(self.cx, &throws));
            }
            _ => {
                s.for_each_expr(|e| self.expr(e, out));
                walk::stmt_parts(s, &mut |p| {
                    if let walk::Part::Stmts(list) = p {
                        self.stmts(list, depth + 1, out);
                    }
                });
            }
        }
    }

    /// Takes out of `inner`, what a `try` body throws, what clause `c` catches of it, and
    /// returns what a `throw` of its parameter throws.
    fn caught(&self, inner: &mut Vec<Thrown>, c: &CatchClause) -> Vec<Thrown> {
        let types: Vec<TypeId> = c.types.iter().filter_map(JType::class_id).collect();
        let mut caught = Vec::new();
        inner.retain_mut(|t| {
            for &ct in &types {
                match (self.sub(t.ty, ct), self.sub(ct, t.ty)) {
                    (Subtype::Yes, _) => {
                        caught.push(*t);
                        return false;
                    }
                    (_, Subtype::Yes) => caught.push(Thrown {
                        ty: ct,
                        sure: t.sure,
                    }),
                    (Subtype::No, Subtype::No) => {}
                    _ => {
                        t.sure = false;
                        caught.push(Thrown {
                            ty: ct,
                            sure: false,
                        });
                    }
                }
            }
            true
        });
        if self.parameters.assigned.contains(&c.param) {
            caught = types.iter().map(|&ty| Thrown { ty, sure: true }).collect();
        }
        caught
    }

    /// What `throw e` throws.
    fn thrown_value(&self, e: &Expr) -> Vec<Thrown> {
        if matches!(e.kind, ExprKind::Lit(Literal::Null)) {
            return Vec::new();
        }
        if let Some(l) = walk::as_local(e) {
            if let Some(p) = self.params.borrow().get(&l) {
                return p.clone();
            }
        }
        let t = self.cx.typed(e);
        // The parameter of a clause around the code looked at: what it rethrows is some of
        // what its type says.
        let outer = walk::as_local(e).is_some_and(|l| {
            self.parameters.all.contains(&l) && !self.parameters.assigned.contains(&l)
        });
        self.cx
            .erased_class(&t.ty)
            .map(|ty| Thrown {
                ty,
                sure: t.sure && !outer,
            })
            .into_iter()
            .collect()
    }

    /// What a resource's initialiser and its implicit `close()` throw.
    pub(crate) fn resource(&self, r: &dexrs_ast::TryResource) -> Vec<Thrown> {
        let mut out = Vec::new();
        if let Some(e) = &r.init {
            self.expr(e, &mut out);
        }
        let close = self
            .cx
            .local_type(r.local)
            .and_then(|t| self.cx.erased_class(t))
            .and_then(|c| member_throws(self.cx, c, "close", "()V"));
        if let Some(throws) = close {
            self.add(&mut out, listed(self.cx, &throws));
        }
        out
    }

    /// What the calls and creations of `e` throw (not inside lambdas).
    fn expr(&self, e: &Expr, out: &mut Vec<Thrown>) {
        let mut stack: Vec<&Expr> = vec![e];
        let mut n = 0;
        while let Some(x) = stack.pop() {
            n += 1;
            if n > 1 << 16 {
                break;
            }
            match &x.kind {
                ExprKind::Lambda { .. } => continue,
                ExprKind::Call {
                    recv,
                    target: InvokeTarget::Method(m),
                    kind,
                    ..
                } => self.add(out, self.call(recv.as_deref(), *m, *kind)),
                ExprKind::New { ctor: Some(c), .. } => {
                    let throws = declared_throws(self.cx, *c, InvokeKind::Direct);
                    self.add(out, listed(self.cx, &throws));
                }
                ExprKind::ExternCall {
                    class,
                    name,
                    descriptor,
                    recv,
                    ..
                } => {
                    let declared = dexrs_types::resolve_framework_method(
                        self.cx.program(),
                        *class,
                        name,
                        descriptor,
                    )
                    .map(|(_, d)| {
                        d.throws
                            .iter()
                            .map(|x| JType::class(*x))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                    self.add(
                        out,
                        self.member(recv.as_deref(), name, descriptor, &declared),
                    );
                }
                ExprKind::SynthCall { class, name, .. } => {
                    // `dexrs$sneaky` throws a type variable no argument fixes, which javac
                    // infers as `RuntimeException` (JLS §18.4).
                    let throws = self
                        .cx
                        .unit
                        .classes
                        .iter()
                        .find(|c| c.ty == *class)
                        .and_then(|c| c.synth_method(name))
                        .filter(|s| s.type_params.is_empty())
                        .map(|s| s.throws.as_slice());
                    self.add(out, listed(self.cx, throws.unwrap_or_default()));
                }
                _ => {}
            }
            walk::expr_parts(x, &mut |p| {
                if let walk::Part::Expr(c) = p {
                    stack.push(c);
                }
            });
        }
    }

    /// What a call of `m`, invoked as `kind` on `recv`, throws.
    fn call(&self, recv: Option<&Expr>, m: MethodId, kind: InvokeKind) -> Vec<Thrown> {
        let declared = declared_throws(self.cx, m, kind);
        if declared.is_empty() || !matches!(kind, InvokeKind::Virtual | InvokeKind::Interface) {
            return listed(self.cx, &declared);
        }
        let symbols = self.cx.symbols();
        let (Some(sym), Some(name)) = (symbols.get_method(m), printed_method_name(self.cx, m))
        else {
            return listed(self.cx, &declared);
        };
        let descriptor = symbols.proto_descriptor(sym.proto);
        self.member(recv, name, &descriptor, &declared)
    }

    /// What a call of the member printed as `name` with `descriptor`, whose reference resolves to a
    /// declaration of `declared`, throws on `recv`. The member is looked up again even in the
    /// class the reference names: it may name a bridge (`StringBuilder.append` returning
    /// `Appendable`), which javac does not call.
    fn member(
        &self,
        recv: Option<&Expr>,
        name: &str,
        descriptor: &str,
        declared: &[JType],
    ) -> Vec<Thrown> {
        let mut out = listed(self.cx, declared);
        let Some(recv) = recv.filter(|_| !out.is_empty()) else {
            return out;
        };
        let t = self.cx.typed(recv);
        if let JType::Array(_) = t.ty {
            // `clone()` of an array declares nothing (JLS §10.7).
            if name == "clone" {
                out.clear();
            }
            return out;
        }
        let from = self.cx.erased_class(&t.ty);
        if let Some(throws) = from.and_then(|f| member_throws(self.cx, f, name, descriptor)) {
            out = listed(self.cx, &throws);
        }
        if !t.sure {
            for x in &mut out {
                x.sure = false;
            }
        }
        out
    }

    /// The exceptions of `thrown` that a clause declaring `declared` leaves unreported, and
    /// the classes a catch clause for them names: the maximal ones, or `Throwable` alone when
    /// one is not decided (javac refuses a clause for a checked class it does not see thrown,
    /// and never one for `Throwable`). `None` when everything is reported.
    pub(crate) fn unreported(
        &self,
        thrown: Vec<Thrown>,
        declared: &[JType],
    ) -> Option<Vec<TypeId>> {
        // A type variable covers a call that throws one (typed by its erasure and not sure),
        // not a class.
        let declared = listed(self.cx, declared);
        let left: Vec<Thrown> = thrown
            .into_iter()
            .filter(|t| {
                !declared
                    .iter()
                    .any(|d| (d.sure || !t.sure) && self.sub(t.ty, d.ty) == Subtype::Yes)
            })
            .collect();
        if left.is_empty() {
            return None;
        }
        if left.iter().any(|t| !t.sure) {
            return Some(vec![self.cx.program().throwable_type()]);
        }
        let mut out: Vec<TypeId> = Vec::new();
        for t in &left {
            let dominated = left
                .iter()
                .any(|o| o.ty != t.ty && self.sub(t.ty, o.ty) == Subtype::Yes);
            if !dominated && !out.contains(&t.ty) {
                out.push(t.ty);
            }
        }
        out.sort_unstable();
        Some(out)
    }
}

/// The function type of a functional interface (JLS §9.9).
pub(crate) struct Function {
    /// The `throws` clause of its method.
    pub(crate) throws: Vec<JType>,
    /// Whether its method returns nothing.
    pub(crate) void: bool,
    /// Whether each parameter of its method is of a primitive type.
    pub(crate) primitive: Vec<bool>,
}

/// An instance method an interface declares.
struct Member {
    name: Box<str>,
    descriptor: Box<str>,
    is_abstract: bool,
    /// Its `throws` clause.
    throws: Vec<JType>,
}

/// The function type of `ty`, the type of a lambda or method reference: its one abstract
/// method, the nearest declaration of it. `None` when a supertype is not known or `ty` is no
/// functional interface.
pub(crate) fn function_of(cx: &Cx<'_>, ty: &JType) -> Option<Function> {
    let program = cx.program();
    let symbols = cx.symbols();
    let first = match ty {
        JType::Intersection(parts) => parts.first()?,
        t => t,
    };
    let mut queue: Vec<TypeId> = vec![cx.erased_class(first)?];
    let mut at = 0;
    let mut found: Option<(Box<str>, Function)> = None;
    // The default methods seen: they implement an inherited declaration.
    let mut defaults: BTreeSet<(Box<str>, Box<str>)> = BTreeSet::new();
    while let Some(&t) = queue.get(at) {
        at += 1;
        if at > MAX_SEARCH {
            return None;
        }
        let mut methods: Vec<Member> = Vec::new();
        if let Some(def) = program.class(t) {
            if !def.is_interface() {
                return None;
            }
            for md in def.methods.iter().filter(|m| !m.access.is_static()) {
                let Some(name) = printed_method_name(cx, md.id) else {
                    continue;
                };
                let desc = symbols.proto_descriptor(symbols.get_method(md.id)?.proto);
                methods.push(Member {
                    name: name.into(),
                    descriptor: desc.into(),
                    is_abstract: md.access.is_abstract(),
                    throws: declared_throws(cx, md.id, InvokeKind::Interface),
                });
            }
        } else {
            let set = program.framework()?.find(symbols.type_desc(t))?;
            for m in set.methods() {
                let access = dexrs_model::AccessFlags(m.access());
                if access.is_static() || access.is_private() {
                    continue;
                }
                let throws = program
                    .framework_methods(t, m.name())
                    .into_iter()
                    .find(|f| &*f.descriptor == m.descriptor())
                    .map(|f| f.decl.throws.iter().map(|x| JType::class(*x)).collect());
                methods.push(Member {
                    name: m.name().into(),
                    descriptor: m.descriptor().into(),
                    is_abstract: access.is_abstract(),
                    throws: throws.unwrap_or_default(),
                });
            }
        }
        cx.charge(methods.len() as u64 + 1);
        for m in methods {
            let name = m.name;
            let params: Box<str> = params_of(&m.descriptor).into();
            if !m.is_abstract {
                defaults.insert((name, params));
                continue;
            }
            // A public method of `Object` counts for nothing (JLS §9.8).
            let of_object = matches!(
                (&*name, &*params),
                ("equals", "(Ljava/lang/Object;") | ("hashCode" | "toString", "(")
            );
            if of_object || defaults.contains(&(name.clone(), params.clone())) {
                continue;
            }
            let f = Function {
                throws: m.throws,
                void: m.descriptor.ends_with(")V"),
                primitive: primitives(&params),
            };
            match &found {
                None => found = Some((name, f)),
                // The same method declared again, by a supertype or with other erasures.
                Some((n, g)) if *n == name && g.primitive.len() == f.primitive.len() => {}
                Some(_) => return None,
            }
        }
        let decl = program.class_decl(t)?;
        for &i in &decl.interfaces {
            if !queue.contains(&i) {
                queue.push(i);
            }
        }
    }
    found.map(|(_, f)| f)
}

/// Whether each parameter of the parameter part `(..` of a method descriptor is primitive.
fn primitives(params: &str) -> Vec<bool> {
    let mut out = Vec::new();
    let mut array = false;
    let mut in_class = false;
    for b in params.bytes().skip(1) {
        match b {
            b';' => in_class = false,
            _ if in_class => {}
            b'[' => array = true,
            b => {
                in_class = b == b'L';
                out.push(!in_class && !array);
                array = false;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{params_of, primitives};

    #[test]
    fn parameters_of_descriptors() {
        assert_eq!(
            params_of("(I[Ljava/lang/String;)V"),
            "(I[Ljava/lang/String;"
        );
        assert!(primitives("(").is_empty());
        assert_eq!(
            primitives("(I[Ljava/lang/String;[[JLa/b;J"),
            [true, false, false, false, true]
        );
    }
}
