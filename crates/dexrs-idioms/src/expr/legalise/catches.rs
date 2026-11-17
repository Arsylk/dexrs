//! Legalise's catch clause: a catch clause for a checked exception class its try body
//! cannot throw is a compile-time error (JLS §11.2.3); the clause keeps its type and the
//! try body gains a first statement `if (false) { throw (E) null; }`, which javac compiles
//! to nothing but counts as a statement that throws `E` (the `if` makes it reachable, JLS
//! §14.22). When the body holds a bare `throw null` outside nested `try` statements, that
//! statement becomes `throw (E) null` instead: it throws the same `NullPointerException`
//! and javac counts it as a throw of `E`, so no statement is added.
//!
//! The statement is added unless the body surely throws a checked exception that is a
//! subclass or a superclass of `E`: a call or instance creation declaring one (the unit's
//! methods as they print their `throws`, other program methods as the plan's throws table
//! has them, framework methods by their declarations, extern calls by the declaration JVM
//! method resolution finds in the class set), or a `throw` of a value whose type is
//! decided and is not a variable (a rethrown variable's precise type is javac's to compute)
//! nor the null type (`throw null` throws a `NullPointerException`; javac counts no checked
//! exception for it, while `throw (T) null` counts as a throw of `T`, JLS §11.2.2), not
//! caught on the way by a nested catch clause. Adding it where javac would not need it
//! changes nothing, so every doubt adds it. `Exception`, `Throwable`, and unchecked classes
//! never need it.

use dexrs_ast::{CatchClause, Expr, ExprKind, JType, Literal, Stmt, UnitAst};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{InvokeKind, MethodId, Subtype, TypeId};

use crate::expr::cx::{Cx, rewrite_code};
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::walk;

/// The checked exception types `m` declares, as far as they are known.
pub(crate) fn declared_throws(cx: &Cx<'_>, m: MethodId, kind: InvokeKind) -> Vec<JType> {
    if let Some((_, ast)) = cx.index.method(m) {
        return ast.throws.clone();
    }
    if let Some(t) = cx.facts.plan.throws(m) {
        return t.printed.iter().map(|x| JType::class(*x)).collect();
    }
    let decl = cx
        .program()
        .resolve_method_decl(m, kind)
        .map(|(_, d)| d)
        .or_else(|| cx.program().method_decl(m));
    decl.map(|d| d.throws.iter().map(|x| JType::class(*x)).collect())
        .unwrap_or_default()
}

/// How many classes the search for a resource's `close()` visits.
const MAX_CLOSE_SEARCH: usize = 32;

/// The exceptions the `close()` of a resource of class type `ty` declares: the first
/// `close()` taking no argument found in the class, its superclasses, then their
/// interfaces.
fn close_throws(cx: &Cx<'_>, ty: TypeId) -> Vec<JType> {
    let program = cx.program();
    let symbols = cx.symbols();
    let mut queue = vec![ty];
    let mut seen: Vec<TypeId> = Vec::new();
    while let Some(t) = (!queue.is_empty()).then(|| queue.remove(0)) {
        if seen.contains(&t) || seen.len() >= MAX_CLOSE_SEARCH {
            continue;
        }
        seen.push(t);
        if let Some(def) = program.class(t) {
            for md in &def.methods {
                if crate::expr::util::method_is(symbols, md.id, "close", &[], "V") {
                    return declared_throws(cx, md.id, InvokeKind::Virtual);
                }
            }
        } else if let Some(fm) = program
            .framework_methods(t, "close")
            .into_iter()
            .find(|m| &*m.descriptor == "()V")
        {
            return fm.decl.throws.iter().map(|x| JType::class(*x)).collect();
        }
        if let Some(d) = program.class_decl(t) {
            queue.extend(d.superclass);
            queue.extend(d.interfaces.iter().copied());
        }
    }
    Vec::new()
}

/// The checked types a statement list surely throws out of itself, with the nested catch
/// clauses taken into account.
struct Thrown<'c, 'a> {
    cx: &'c Cx<'a>,
}

impl Thrown<'_, '_> {
    fn list(&self, stmts: &[Stmt], depth: usize) -> Vec<JType> {
        let mut found = Vec::new();
        if depth > walk::WALK_DEPTH {
            return found;
        }
        for s in stmts {
            match s {
                Stmt::Try {
                    resources,
                    body,
                    catches,
                    finally,
                } => {
                    let mut inner = self.list(body, depth + 1);
                    for r in resources {
                        inner.extend(self.resource(r));
                    }
                    // What a nested clause surely catches does not propagate; a clause whose
                    // relation is not decided is taken to catch it.
                    inner.retain(|t| {
                        catches.iter().all(|c| {
                            c.types
                                .iter()
                                .all(|ct| self.cx.subtype(t, ct) == Subtype::No)
                        })
                    });
                    found.extend(inner);
                    for c in catches {
                        found.extend(self.list(&c.body, depth + 1));
                    }
                    if let Some(f) = finally {
                        found.extend(self.list(f, depth + 1));
                    }
                }
                Stmt::Throw(e) => {
                    found.extend(self.expr(e));
                    if !matches!(e.kind, ExprKind::Local(_)) {
                        // A bare `throw null` throws a `NullPointerException`, and javac
                        // counts no checked exception for it (its operand has the null
                        // type): it surely throws nothing a checked clause needs.
                        if let Some(t) = self.cx.sure_type(e).filter(|t| *t != JType::Null) {
                            found.push(t);
                        }
                    }
                }
                _ => {
                    s.for_each_expr(|e| found.extend(self.expr(e)));
                    walk::stmt_parts(s, &mut |p| {
                        if let walk::Part::Stmts(list) = p {
                            found.extend(self.list(list, depth + 1));
                        }
                    });
                }
            }
        }
        found
    }

    /// What a resource's initialiser and its implicit `close()` declare.
    fn resource(&self, r: &dexrs_ast::TryResource) -> Vec<JType> {
        let mut out = r.init.as_ref().map(|e| self.expr(e)).unwrap_or_default();
        if let Some(c) = self.cx.local_type(r.local).and_then(JType::class_id) {
            out.extend(close_throws(self.cx, c));
        }
        out
    }

    /// The types the calls and creations of `e` declare (not inside lambdas).
    fn expr(&self, e: &Expr) -> Vec<JType> {
        let mut found = Vec::new();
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
                    target: InvokeTarget::Method(m),
                    kind,
                    ..
                } => found.extend(declared_throws(self.cx, *m, *kind)),
                ExprKind::New { ctor: Some(c), .. } => {
                    found.extend(declared_throws(self.cx, *c, InvokeKind::Direct));
                }
                ExprKind::ExternCall {
                    class,
                    name,
                    descriptor,
                    ..
                } => {
                    if let Some((_, d)) = dexrs_types::resolve_framework_method(
                        self.cx.program(),
                        *class,
                        name,
                        descriptor,
                    ) {
                        found.extend(d.throws.iter().map(|x| JType::class(*x)));
                    }
                }
                _ => {}
            }
            walk::expr_parts(x, &mut |p| {
                if let walk::Part::Expr(c) = p {
                    stack.push(c);
                }
            });
        }
        found
    }
}

/// Whether `t` is a checked exception class that a catch clause needs thrown: a subclass
/// of `Throwable` that is no `RuntimeException`, no `Error`, and neither `Exception` nor
/// `Throwable` itself.
fn needs_thrown(cx: &Cx<'_>, t: &JType, exception: Option<TypeId>) -> bool {
    let known = cx.facts.plan.known();
    let Some(c) = t.class_id() else {
        return false;
    };
    let throwable = cx.program().throwable_type();
    if c == throwable || Some(c) == exception {
        return false;
    }
    let unchecked = [known.runtime_exception, known.error]
        .into_iter()
        .flatten()
        .any(|u| cx.subtype(t, &JType::class(u)) == Subtype::Yes);
    !unchecked && cx.subtype(t, &JType::class(throwable)) == Subtype::Yes
}

/// Whether statement `s` is the `if (false) { throw (T) null; }` this clause adds.
fn is_marker(s: &Stmt, t: &JType) -> bool {
    let Stmt::If { cond, then, else_ } = s else {
        return false;
    };
    matches!(cond.kind, ExprKind::Lit(Literal::Bool(false)))
        && else_.is_empty()
        && matches!(then.as_slice(), [Stmt::Throw(Expr { kind: ExprKind::Cast { ty, e }, .. })]
            if ty == t && matches!(e.kind, ExprKind::Lit(Literal::Null)))
}

/// Adds the statements the catch clauses of try statement `s` need.
fn fix_try(cx: &Cx<'_>, s: &mut Stmt, exception: Option<TypeId>) -> bool {
    let Stmt::Try {
        resources,
        body,
        catches,
        ..
    } = s
    else {
        return false;
    };
    let wanted: Vec<JType> = catches
        .iter()
        .flat_map(|c: &CatchClause| c.types.iter())
        .filter(|t| needs_thrown(cx, t, exception))
        .filter(|t| !body.iter().any(|b| is_marker(b, t)))
        .cloned()
        .collect();
    if wanted.is_empty() {
        return false;
    }
    let thrown = Thrown { cx };
    let mut surely = thrown.list(body, 0);
    for r in resources.iter() {
        surely.extend(thrown.resource(r));
    }
    let mut markers = Vec::new();
    let mut changed = false;
    for t in wanted {
        let related = surely
            .iter()
            .any(|x| cx.subtype(x, &t) == Subtype::Yes || cx.subtype(&t, x) == Subtype::Yes);
        if related {
            continue;
        }
        if claim_bare_throw(body, &t, 0) {
            // The body's own `throw null` now counts as a throw of `t`.
            surely.push(t);
            changed = true;
        } else {
            markers.push(Stmt::If {
                cond: Expr::lit(Literal::Bool(false), JType::BOOLEAN),
                then: vec![Stmt::Throw(cast(t.clone(), walk::null_of(JType::Null)))],
                else_: Vec::new(),
            });
        }
    }
    if markers.is_empty() {
        return changed;
    }
    body.splice(0..0, markers);
    true
}

/// Turns the first bare `throw null` of `stmts` (in source order, outside nested `try`
/// statements, lambdas and local classes) into `throw (t) null`, and says whether there was
/// one. Both throw the same `NullPointerException` (a cast of `null` always succeeds), but
/// javac counts the second as a throw of `t` (JLS §11.2.2), so a clause of the enclosing
/// try statement for `t` needs no `if (false)` statement. A nested `try` is left alone: its
/// own clauses could catch the throw, and a `finally` that cannot complete normally would
/// discard it (JLS §11.2.2).
fn claim_bare_throw(stmts: &mut [Stmt], t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    stmts.iter_mut().any(|s| claim_in(s, t, depth))
}

/// [`claim_bare_throw`] for one statement.
fn claim_in(s: &mut Stmt, t: &JType, depth: usize) -> bool {
    match s {
        Stmt::Throw(e) if matches!(e.kind, ExprKind::Lit(Literal::Null)) => {
            let null = std::mem::replace(e, walk::null_of(JType::Null));
            *e = cast(t.clone(), null);
            true
        }
        Stmt::Try { .. } | Stmt::LocalClass(_) => false,
        _ => {
            let mut hit = false;
            walk::stmt_parts_mut(s, &mut |p| {
                if hit {
                    return;
                }
                hit = match p {
                    walk::PartMut::Stmts(list) => claim_bare_throw(list, t, depth + 1),
                    walk::PartMut::Stmt(x) => claim_in(x, t, depth + 1),
                    walk::PartMut::Expr(_) => false,
                };
            });
            hit
        }
    }
}

/// Runs the clause over every body of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let exception = facts.symbols().lookup_type("Ljava/lang/Exception;");
    rewrite_code(
        unit,
        facts,
        fuel,
        |m| {
            !walk::find_stmts(
                &m.body.stmts,
                |s| matches!(s, Stmt::Try { catches, .. } if !catches.is_empty()),
            )
            .items
            .is_empty()
        },
        super::rewrites_synth,
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            walk::rewrite_stmt_lists(stmts, |list| {
                let mut changed = false;
                for s in list.iter_mut() {
                    changed |= fix_try(cx, s, exception);
                }
                changed
            })
            .changed
        },
    )
}
