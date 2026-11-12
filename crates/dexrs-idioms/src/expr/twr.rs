//! The try-with-resources pass: javac's expansion with `addSuppressed` is a
//! try-with-resources statement (`docs/DECOMPILE.md` §8, JLS §14.20.3).
//!
//! javac 9 and later expand `try (R r = e) { B }` to
//!
//! ```text
//! R r = e;
//! try { B } catch (Throwable t) {
//!     if (r != null) { try { r.close(); } catch (Throwable t2) { t.addSuppressed(t2); } }
//!     throw t;
//! }
//! if (r != null) { r.close(); }
//! ```
//!
//! with both null checks left out when `e` is an instance creation, and the close copied
//! before every jump out of `B`; R8 also drops the normal exit's null check when `B`
//! dereferences the resource first, which the pass then requires. The pass recognises that shape when `B` has no jump out
//! of it (no `return`, no `break` or `continue` to an outer statement), so the one close
//! after the statement is the one every normal exit runs. The resource variable is used
//! only as the expansion uses it: `B` does not assign it; it is declared right before the
//! `try` (declarations without initialiser of other variables may stand between: the
//! structurer declares there a variable `B` assigns and later code reads, and they stay
//! before the statement) and then nowhere used after the close, or, being effectively
//! final, named as a
//! Java 9 resource `try (r)`. Without null checks the resource must be an instance
//! creation. Copies of the resource into variables nothing reads (debug locals bound to its
//! value) are dropped. Nested statements then merge as JLS §14.20.3 defines them:
//! `try (A) { try (B) { .. } }` is `try (A; B) { .. }`, and `try { try (A) { .. } } catch ..
//! finally ..` is `try (A) { .. } catch .. finally ..`.

use dexrs_ast::{
    CatchClause, Expr, ExprKind, JBinOp, JType, LabelId, Literal, LocalId, LocalRole, Stmt,
    TryResource, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::Subtype;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::for_each::{uses_of, writes};
use crate::expr::util::{as_call, is_pure, mentions, method_is};
use crate::facts::UnitFacts;
use crate::walk::{self, LocalUses};

/// javac's try-with-resources expansion to the statement.
pub(crate) struct TryWithResources;

/// The local a `r.close()` statement closes.
fn close_of(cx: &Cx<'_>, s: &Stmt) -> Option<LocalId> {
    let Stmt::Expr(e) = s else {
        return None;
    };
    let (m, Some(r), []) = as_call(e)? else {
        return None;
    };
    method_is(cx.symbols(), m, "close", &[], "V").then(|| walk::as_local(r))?
}

/// Whether `e` is `r != null`.
fn non_null(e: &Expr, r: LocalId) -> bool {
    matches!(&e.kind, ExprKind::Binary { op: JBinOp::Ne, l, r: n }
        if walk::as_local(l) == Some(r) && matches!(n.kind, ExprKind::Lit(Literal::Null)))
}

/// The resource closed by the statement after the `try`: `if (r != null) { r.close(); }`
/// (`true`) or `r.close();` (`false`).
fn final_close(cx: &Cx<'_>, s: &Stmt) -> Option<(LocalId, bool)> {
    if let Some(r) = close_of(cx, s) {
        return Some((r, false));
    }
    let Stmt::If { cond, then, else_ } = s else {
        return None;
    };
    let [close] = then.as_slice() else {
        return None;
    };
    let r = close_of(cx, close)?;
    (else_.is_empty() && non_null(cond, r)).then_some((r, true))
}

/// Whether type `t` is `java.lang.Throwable`.
fn is_throwable(cx: &Cx<'_>, t: &JType) -> bool {
    t.class_id() == Some(cx.program().throwable_type())
}

/// Whether `s` copies local `r` into a variable nothing reads (`x = r;` or `T x = r;`).
fn dead_copy(s: &Stmt, r: LocalId, uses: &[LocalUses]) -> bool {
    let (x, v) = match s {
        Stmt::Declare {
            local,
            init: Some(v),
        } => (*local, v),
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => match walk::as_local(target) {
            Some(x) => (x, &**value),
            None => return false,
        },
        _ => return false,
    };
    walk::as_local(v) == Some(r) && x != r && uses.get(x.index()).is_some_and(|u| u.reads == 0)
}

/// Whether catch body `body` is the expansion's: close `r` with suppression into `t`, then
/// rethrow `t`, with the null check as `checked` says (dead copies of `r` allowed first).
fn closing_handler(
    cx: &Cx<'_>,
    body: &[Stmt],
    r: LocalId,
    t: LocalId,
    checked: bool,
    uses: &[LocalUses],
) -> bool {
    let rest: Vec<&Stmt> = body.iter().filter(|s| !dead_copy(s, r, uses)).collect();
    let [close, Stmt::Throw(thrown)] = rest.as_slice() else {
        return false;
    };
    if walk::as_local(thrown) != Some(t) {
        return false;
    }
    let inner = if checked {
        let Stmt::If { cond, then, else_ } = close else {
            return false;
        };
        if !else_.is_empty() || !non_null(cond, r) {
            return false;
        }
        let [inner] = then.as_slice() else {
            return false;
        };
        inner
    } else {
        close
    };
    let Stmt::Try {
        resources,
        body,
        catches,
        finally: None,
    } = inner
    else {
        return false;
    };
    if !resources.is_empty() {
        return false;
    }
    let (
        [c],
        [
            CatchClause {
                types,
                param: t2,
                body: sup,
            },
        ],
    ) = (body.as_slice(), catches.as_slice())
    else {
        return false;
    };
    if close_of(cx, c) != Some(r)
        || types.len() != 1
        || !types.first().is_some_and(|x| is_throwable(cx, x))
    {
        return false;
    }
    let [Stmt::Expr(add)] = sup.as_slice() else {
        return false;
    };
    let Some((m, Some(recv), [arg])) = as_call(add) else {
        return false;
    };
    method_is(
        cx.symbols(),
        m,
        "addSuppressed",
        &["Ljava/lang/Throwable;"],
        "V",
    ) && walk::as_local(recv) == Some(t)
        && walk::as_local(arg) == Some(*t2)
}

/// Whether `stmts` can leave by a jump to a statement outside it: a `return`, or a
/// `break`/`continue` whose target is not inside (a walk cut short answers yes).
fn jumps_out(stmts: &[Stmt]) -> bool {
    jumps_at(stmts, &mut Vec::new(), false, false, 0)
}

fn jumps_at(
    stmts: &[Stmt],
    labels: &mut Vec<LabelId>,
    in_loop: bool,
    in_switch: bool,
    depth: usize,
) -> bool {
    if depth > walk::WALK_DEPTH {
        return true;
    }
    for s in stmts {
        let out = match s {
            Stmt::Return(_) => true,
            Stmt::Break(None) => !(in_loop || in_switch),
            Stmt::Continue(None) => !in_loop,
            Stmt::Break(Some(l)) | Stmt::Continue(Some(l)) => !labels.contains(l),
            _ => false,
        };
        if out {
            return true;
        }
        let (lp, sw) = match s {
            Stmt::While { .. } | Stmt::DoWhile { .. } | Stmt::For { .. } | Stmt::ForEach { .. } => {
                (true, in_switch)
            }
            Stmt::Switch { .. } => (in_loop, true),
            _ => (in_loop, in_switch),
        };
        let own = match s {
            Stmt::Labeled { label, .. } => Some(*label),
            Stmt::While { label, .. }
            | Stmt::DoWhile { label, .. }
            | Stmt::For { label, .. }
            | Stmt::ForEach { label, .. } => *label,
            _ => None,
        };
        if let Some(l) = own {
            labels.push(l);
        }
        let mut hit = false;
        walk::stmt_parts(s, &mut |p| {
            if let walk::Part::Stmts(list) = p {
                hit |= jumps_at(list, labels, lp, sw, depth + 1);
            }
        });
        if own.is_some() {
            labels.pop();
        }
        if hit {
            return true;
        }
    }
    false
}

/// Whether resource `r` is effectively final: a parameter never assigned, or a variable
/// assigned only by its initialised declaration.
fn effectively_final(cx: &Cx<'_>, r: LocalId, u: &LocalUses, stmts_declare: bool) -> bool {
    match cx.locals.get(r.index()).map(|d| d.role) {
        Some(LocalRole::Param) => u.writes == 0,
        Some(LocalRole::Var) => u.writes == 1 && stmts_declare,
        _ => false,
    }
}

/// Converts the expansion at `stmts[k]`; returns whether it did.
fn convert(
    cx: &mut Cx<'_>,
    stmts: &mut Vec<Stmt>,
    k: usize,
    uses: &[LocalUses],
    declared_with_init: &[LocalId],
) -> bool {
    let Some(Stmt::Try {
        resources,
        body,
        catches,
        finally: None,
    }) = stmts.get(k)
    else {
        return false;
    };
    let [
        CatchClause {
            types,
            param: t,
            body: handler,
        },
    ] = catches.as_slice()
    else {
        return false;
    };
    if !resources.is_empty()
        || types.len() != 1
        || !types.first().is_some_and(|x| is_throwable(cx, x))
    {
        return false;
    }
    // Statements that cannot throw may lie between the `try` and the close (the value of
    // a `return` computed after the protected range): they move to the end of the body.
    let string = cx.facts.plan.known().string;
    let mut close_at = k + 1;
    while let Some(s) = stmts.get(close_at) {
        if !quiet(s, string) {
            break;
        }
        close_at += 1;
    }
    let Some((r, close_checked)) = stmts.get(close_at).and_then(|s| final_close(cx, s)) else {
        return false;
    };
    // R8 drops the normal exit's null check where the body has dereferenced the resource;
    // the handler keeps it. The body must then dereference it before anything else, so a
    // null resource throws inside the body as the statement's own null check would let it.
    let checked = close_checked
        || (closing_handler(cx, handler, r, *t, true, uses) && derefs_first(body, r, cx));
    let moved = stmts.get(k + 1..close_at).unwrap_or_default();
    if moved.iter().any(|s| head_mentions(s, r)) {
        return false;
    }
    if !closing_handler(cx, handler, r, *t, checked, uses) || jumps_out(body) || writes(body, r) {
        return false;
    }
    // The catch parameter: read by the suppression and the rethrow only.
    if uses
        .get(t.index())
        .is_none_or(|u| u.reads != 2 || u.in_lambda)
    {
        return false;
    }
    let Some(auto_closeable) = cx.symbols().lookup_type("Ljava/lang/AutoCloseable;") else {
        return false;
    };
    let Some(rt) = cx.local_type(r).cloned() else {
        return false;
    };
    if cx.subtype(&rt, &JType::class(auto_closeable)) != Subtype::Yes {
        return false;
    }
    let Some(ur) = uses.get(r.index()) else {
        return false;
    };
    // The resource's declaration right before, its reads all in the expansion. Declarations
    // without initialiser of other variables may stand between (the structurer declares a
    // variable the body assigns and later code reads right before the `try`); they stay,
    // before the statement.
    let mut decl_end = k;
    while let Some(p) = decl_end.checked_sub(1) {
        match stmts.get(p) {
            Some(Stmt::Declare { local, init: None }) if *local != r => decl_end = p,
            _ => break,
        }
    }
    let declared_before = match decl_end.checked_sub(1).and_then(|p| stmts.get(p)) {
        Some(Stmt::Declare {
            local,
            init: Some(e),
        }) if *local == r && ur.writes == 1 => Some(e.clone()),
        _ => None,
    };
    let mut reads_inside = 0u32;
    let parts = [
        body.as_slice(),
        handler.as_slice(),
        stmts.get(close_at..=close_at).unwrap_or_default(),
    ];
    for p in parts {
        walk::for_each_expr(p, &mut |e| {
            if walk::as_local(e) == Some(r) {
                reads_inside += 1;
            }
        });
    }
    let resource = match declared_before {
        Some(init) if reads_inside == ur.reads => {
            if !checked && !matches!(init.kind, ExprKind::New { .. }) {
                return false;
            }
            TryResource {
                local: r,
                init: Some(init),
            }
        }
        _ => {
            if !checked || !effectively_final(cx, r, ur, declared_with_init.contains(&r)) {
                return false;
            }
            TryResource {
                local: r,
                init: None,
            }
        }
    };
    let with_decl = resource.init.is_some();
    let mut body: Vec<Stmt> = body
        .iter()
        .filter(|s| !dead_copy(s, r, uses))
        .cloned()
        .collect();
    body.extend(moved.iter().cloned());
    let new = Stmt::Try {
        resources: vec![resource],
        body,
        catches: Vec::new(),
        finally: None,
    };
    let (start, kept) = if with_decl {
        (
            decl_end - 1,
            stmts.get(decl_end..k).unwrap_or_default().to_vec(),
        )
    } else {
        (k, Vec::new())
    };
    // A dead copy of the resource right before the statement goes too.
    let start = match start.checked_sub(1).and_then(|p| stmts.get(p)) {
        Some(s) if dead_copy(s, r, uses) => start - 1,
        _ => start,
    };
    stmts.splice(start..=close_at, kept.into_iter().chain([new]));
    true
}

/// Whether the first thing `stmts` does (past declarations without initialiser and into
/// nested `try` bodies) is a call or field access on local `r`.
fn derefs_first(stmts: &[Stmt], r: LocalId, cx: &Cx<'_>) -> bool {
    for s in stmts {
        match s {
            Stmt::Declare { init: None, .. } => {}
            Stmt::Try {
                resources, body, ..
            } if resources.is_empty() => return derefs_first(body, r, cx),
            _ => {
                let Some(head) = crate::expr::util::head_expr(s) else {
                    return false;
                };
                let marker = LocalId(u32::MAX);
                let mut probe = head.clone();
                let mut hit = false;
                walk::rewrite_expr_tree(&mut probe, |x| {
                    let on_r = match &x.kind {
                        ExprKind::Call { recv: Some(o), .. }
                        | ExprKind::ExternCall { recv: Some(o), .. }
                        | ExprKind::Field { obj: Some(o), .. } => walk::as_local(o) == Some(r),
                        _ => false,
                    };
                    if on_r && !hit {
                        hit = true;
                        *x = Expr::local(marker, x.ty.clone());
                        return true;
                    }
                    false
                });
                let string = cx.facts.plan.known().string;
                return hit
                    && crate::expr::util::first_read(&probe, marker, string)
                        == crate::expr::util::Flow::First;
            }
        }
    }
    false
}

/// Whether `s` assigns a local a value that cannot throw and has no effect.
fn quiet(s: &Stmt, string: Option<dexrs_model::TypeId>) -> bool {
    match s {
        Stmt::Declare { init: Some(v), .. } => is_pure(v, string),
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => walk::as_local(target).is_some() && is_pure(value, string),
        _ => false,
    }
}

/// Whether the expression statement `s` holds names local `r`.
fn head_mentions(s: &Stmt, r: LocalId) -> bool {
    let mut hit = false;
    s.for_each_expr(|e| hit |= mentions(e, r));
    hit
}

/// `try (A) { try (B) { .. } }` to `try (A; B) { .. }`, and `try { try (A) { .. } } catch ..
/// finally ..` to `try (A) { .. } catch .. finally ..`.
fn merge(s: &mut Stmt) -> bool {
    let Stmt::Try {
        resources,
        body,
        catches,
        finally,
    } = s
    else {
        return false;
    };
    let [
        Stmt::Try {
            resources: inner_res,
            catches: inner_catches,
            finally: None,
            ..
        },
    ] = body.as_slice()
    else {
        return false;
    };
    if inner_res.is_empty() || !inner_catches.is_empty() {
        return false;
    }
    let outer_plain = resources.is_empty();
    let outer_twr_only = !resources.is_empty() && catches.is_empty() && finally.is_none();
    if !(outer_plain || outer_twr_only) {
        return false;
    }
    let Some(Stmt::Try {
        resources: inner_res,
        body: inner_body,
        ..
    }) = body.pop()
    else {
        return false;
    };
    resources.extend(inner_res);
    *body = inner_body;
    true
}

/// Merges the statements of `list`; a `try` with resources whose body declares variables
/// (without initialisers) before one nested statement first moves those declarations
/// before itself.
fn merge_list(list: &mut Vec<Stmt>) -> bool {
    let mut changed = false;
    let mut k = 0;
    while k < list.len() {
        let hoist = match list.get(k) {
            Some(Stmt::Try {
                resources,
                body,
                catches,
                finally,
            }) if !body.is_empty() => {
                let n = body.len() - 1;
                let leading = body
                    .iter()
                    .take(n)
                    .all(|s| matches!(s, Stmt::Declare { init: None, .. }));
                let inner_twr = matches!(body.last(), Some(Stmt::Try { resources: r, catches: c, finally: None, .. }) if !r.is_empty() && c.is_empty());
                let outer_ok = resources.is_empty() || (catches.is_empty() && finally.is_none());
                (n > 0 && leading && inner_twr && outer_ok).then_some(n)
            }
            _ => None,
        };
        if let Some(n) = hoist {
            if let Some(Stmt::Try { body, .. }) = list.get_mut(k) {
                let decls: Vec<Stmt> = body.drain(..n).collect();
                let count = decls.len();
                list.splice(k..k, decls);
                k += count;
                changed = true;
            }
        }
        if let Some(s) = list.get_mut(k) {
            while merge(s) {
                changed = true;
            }
        }
        k += 1;
    }
    changed
}

/// The locals some statement of `stmts` declares with an initialiser.
fn declared_with_init(stmts: &[Stmt]) -> Vec<LocalId> {
    let mut out = Vec::new();
    walk::for_each_stmt(stmts, &mut |s| {
        if let Stmt::Declare {
            local,
            init: Some(_),
        } = s
        {
            out.push(*local);
        }
    });
    out
}

impl Pass for TryWithResources {
    fn name(&self) -> &'static str {
        "try-with-resources"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                !walk::find_stmts(&m.body.stmts, |s| matches!(s, Stmt::Try { .. }))
                    .items
                    .is_empty()
            },
            |cx, stmts| {
                let (uses, complete) = uses_of(cx, stmts);
                if !complete {
                    return false;
                }
                let inits = declared_with_init(stmts);
                walk::rewrite_stmt_lists(stmts, |list| {
                    let mut changed = false;
                    let mut k = 0;
                    while k < list.len() {
                        changed |= convert(cx, list, k, &uses, &inits);
                        k += 1;
                    }
                    changed |= merge_list(list);
                    changed
                })
                .changed
            },
        )
    }
}
