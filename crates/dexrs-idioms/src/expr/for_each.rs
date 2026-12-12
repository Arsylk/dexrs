//! The for-each pass: array index loops over a local copy of the array and its length, and
//! `iterator()`, `hasNext()`, `next()` loops, are enhanced `for` loops
//! (`docs/DECOMPILE.md` §8, JLS §14.14.2).
//!
//! The array form is `int len = a.length; for (int i = 0; i < len; i++) { .. a[i] .. }`
//! (the for loops pass runs first), with `i` and `len` used only by the loop and `a` (a
//! local) not assigned in it; a copy `T[] a = e;` right before, used only by the loop and
//! without a source name (javac's synthetic copy), makes the loop iterate `e`. The iterator form is `Iterator it = e.iterator(); while
//! (it.hasNext()) { .. it.next() .. }` with `it` used only by the loop and `e` an
//! `Iterable`. The element is the variable a leading `T x = a[i];` (or `T x = (T)
//! it.next();`) declares when the element type is assignable to `T` and every cast on the
//! element is to `T` itself (the only conversion the enhanced for regenerates; a narrowing
//! cast to another type, `Object o = (String) a[i];`, may throw and stays), otherwise a
//! fresh variable of the element type replacing the one element read, which must then be
//! evaluated first in the body's first statement (as the loop evaluates it first). When
//! that read is a leading declaration's whole initialiser whose type the element type does
//! not convert to (`Map.Entry e = it.next();` typed through the iterator's argument while
//! the iterable is raw), the fresh variable is cast to the declaration's erasure, `for
//! (Object o : c) { Map.Entry e = (Map.Entry) o; .. }` (a downcast, which the bytecode's
//! `check-cast` performed); a cast that is no downcast leaves the loop alone.

use dexrs_ast::{Expr, ExprKind, JType, LocalDecl, LocalId, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Subtype;
use dexrs_types::{TypeArg, Variance};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::util::{Flow, as_call, first_read, head_expr, head_expr_mut, method_is};
use crate::facts::UnitFacts;
use crate::typing::{Ctx, jtype_to_type};
use crate::walk::{self, LocalUses};

/// Index and iterator loops to enhanced `for` loops.
pub(crate) struct ForEach;

/// The uses of every local of the method whose statements are `stmts`, and whether the walk
/// saw everything.
pub(crate) fn uses_of(cx: &Cx<'_>, stmts: &[Stmt]) -> (Vec<LocalUses>, bool) {
    let (uses, w) = walk::local_uses_in(stmts, cx.locals.len());
    (uses, !w.truncated)
}

/// Whether `stmts` assigns local `l` (plainly, compoundly, by increment, or by declaring it).
pub(crate) fn writes(stmts: &[Stmt], l: LocalId) -> bool {
    let hit = std::cell::Cell::new(false);
    let w = walk::for_each_node(
        stmts,
        &mut |s| {
            if let Stmt::Declare { local, .. } | Stmt::ForEach { var: local, .. } = s {
                if *local == l {
                    hit.set(true);
                }
            }
        },
        &mut |e| match &e.kind {
            ExprKind::Assign { target, .. } if walk::as_local(target) == Some(l) => hit.set(true),
            ExprKind::Unary { op, e: x } if op.is_increment() && walk::as_local(x) == Some(l) => {
                hit.set(true);
            }
            _ => {}
        },
    );
    hit.get() || w.truncated
}

/// Whether `e` reads `a[i]` for locals `a` and `i`.
fn is_element(e: &Expr, a: LocalId, i: LocalId) -> bool {
    matches!(&e.kind, ExprKind::ArrayIndex { arr, idx }
        if walk::as_local(arr) == Some(a) && walk::as_local(idx) == Some(i))
}

/// The number of `pred` matches in `stmts`, and whether one is the target of an
/// assignment or increment; `None` when the walk was cut short.
fn count(stmts: &[Stmt], pred: impl Fn(&Expr) -> bool) -> Option<(usize, bool)> {
    let mut n = 0;
    let mut stored = false;
    let w = walk::for_each_expr(stmts, &mut |e| {
        if pred(e) {
            n += 1;
        }
        match &e.kind {
            ExprKind::Assign { target, .. } if pred(target) => stored = true,
            ExprKind::Unary { op, e: x } if op.is_increment() && pred(x) => stored = true,
            _ => {}
        }
    });
    (!w.truncated).then_some((n, stored))
}

/// Whether `e` increments `i` by one: `i++`, `++i`, `i += 1` or `i = i + 1`.
fn increments(e: &Expr, i: LocalId) -> bool {
    match &e.kind {
        ExprKind::Unary {
            op: dexrs_ast::JUnOp::PostInc | dexrs_ast::JUnOp::PreInc,
            e: x,
        } => walk::as_local(x) == Some(i),
        ExprKind::Assign { target, op, value } if walk::as_local(target) == Some(i) => match op {
            Some(dexrs_ast::JBinOp::Add) => {
                matches!(value.kind, ExprKind::Lit(dexrs_ast::Literal::Int(1)))
            }
            None => matches!(&value.kind, ExprKind::Binary { op: dexrs_ast::JBinOp::Add, l, r }
                    if walk::as_local(l) == Some(i)
                        && matches!(r.kind, ExprKind::Lit(dexrs_ast::Literal::Int(1)))),
            _ => false,
        },
        _ => false,
    }
}

/// Where the element of the loop comes from.
#[derive(Clone, Copy, Debug)]
enum Element {
    /// A leading declaration `T x = <element>;` of a type the element type converts to.
    Declared(LocalId),
    /// A fresh variable replacing the one element read in the body's first statement (or
    /// no read at all).
    Fresh,
    /// The leading declaration's type does not accept the element type: a fresh variable
    /// replaces the read inside the declaration, which stays.
    FreshInDeclaration,
}

/// Whether every cast `e` starts with (the ones [`walk::strip_casts`] strips) has `ty` as
/// its target.
fn only_casts_to(e: &Expr, ty: &JType) -> bool {
    let mut cur = e;
    for _ in 0..=walk::WALK_DEPTH {
        let ExprKind::Cast {
            ty: target,
            e: inner,
        } = &cur.kind
        else {
            return true;
        };
        if !crate::typing::same_type(target, ty) {
            return false;
        }
        cur = inner;
    }
    false
}

/// How the element of a loop is taken, when it can be: `n` element reads, `body` the
/// loop's body, `is_elem` recognising the read (stripping a cast for the declared form),
/// `elem_ty` the element type.
fn element_of(
    cx: &Cx<'_>,
    body: &[Stmt],
    n: usize,
    is_elem: &dyn Fn(&Expr) -> bool,
    elem_ty: &JType,
) -> Option<Element> {
    if n == 0 {
        return Some(Element::Fresh);
    }
    if n != 1 {
        return None;
    }
    let first = body.first()?;
    if let Stmt::Declare {
        local,
        init: Some(init),
    } = first
    {
        if is_elem(walk::strip_casts(init)) {
            let declared = cx.local_type(*local)?.clone();
            // The enhanced for converts the element to the declared type and nothing else:
            // a cast to another type (`Object o = (String) a[i];`, a narrowing checkcast
            // that may throw) stays in a declaration of its own.
            let regenerated = only_casts_to(init, &declared);
            let ok = cx.with_typer(|t| t.type_compatible(elem_ty, &declared, None, Ctx::Assign));
            return Some(if regenerated && ok == Subtype::Yes {
                Element::Declared(*local)
            } else {
                Element::FreshInDeclaration
            });
        }
    }
    // The one read must be evaluated first in the first statement.
    let head = head_expr(first)?;
    let mut probe = head.clone();
    let marker = LocalId(u32::MAX);
    let mut replaced = false;
    walk::rewrite_expr_tree(&mut probe, |e| {
        if !replaced && is_elem(e) {
            *e = Expr::local(marker, e.ty.clone());
            replaced = true;
            return true;
        }
        false
    });
    let string = cx.facts.plan.known().string;
    (replaced && first_read(&probe, marker, string) == Flow::First).then_some(Element::Fresh)
}

/// Replaces the one element read of `stmts` with `with`.
fn replace_element(stmts: &mut [Stmt], is_elem: &dyn Fn(&Expr) -> bool, with: &Expr) {
    let mut done = false;
    for s in stmts {
        if done {
            break;
        }
        let Some(head) = head_expr_mut(s) else {
            continue;
        };
        walk::rewrite_expr_tree(head, |e| {
            if !done && is_elem(e) {
                walk::replace_expr(e, with.clone());
                done = true;
                return true;
            }
            false
        });
    }
}

/// Builds the loop: takes the element from `body` as `element` says, with a fresh variable
/// of type `elem_ty` when needed.
fn finish_loop(
    cx: &mut Cx<'_>,
    mut body: Vec<Stmt>,
    element: Element,
    is_elem: &dyn Fn(&Expr) -> bool,
    elem_ty: &JType,
) -> Option<(LocalId, Vec<Stmt>)> {
    match element {
        Element::Declared(x) => {
            body.remove(0);
            Some((x, body))
        }
        Element::Fresh => {
            let v = cx.add_local(LocalDecl::var(elem_ty.clone()))?;
            let read = Expr::local(v, elem_ty.clone());
            replace_element(&mut body, is_elem, &read);
            Some((v, body))
        }
        Element::FreshInDeclaration => {
            // The declaration's own conversion: kept as a cast when the element type does
            // not convert to the declared type (`T x = it.next();` typed through the
            // iterator's argument, which the loop's element type may not carry).
            let narrow = declaration_cast(cx, &body, is_elem, elem_ty)?;
            let v = cx.add_local(LocalDecl::var(elem_ty.clone()))?;
            let read = Expr::local(v, elem_ty.clone());
            let read = match narrow {
                Conversion::Cast(t) => crate::expr::util::cast(t, read),
                Conversion::Fits => read,
            };
            replace_element(&mut body, is_elem, &read);
            Some((v, body))
        }
    }
}

/// How a variable of the loop's element type reads where the element was.
enum Conversion {
    /// As it is.
    Fits,
    /// Cast to this type.
    Cast(JType),
}

/// The conversion the leading declaration `T x = <element>;` of `body` needs once a
/// variable of the element type `elem_ty` replaces the element: none when the element is
/// cast already or `elem_ty` converts to `T`, a cast to `T`'s erasure when that is a
/// subtype of `elem_ty`'s (a downcast, which javac accepts and which the bytecode's
/// `check-cast` performed), and no answer (the loop stays) otherwise.
fn declaration_cast(
    cx: &Cx<'_>,
    body: &[Stmt],
    is_elem: &dyn Fn(&Expr) -> bool,
    elem_ty: &JType,
) -> Option<Conversion> {
    let Some(Stmt::Declare {
        local,
        init: Some(init),
    }) = body.first()
    else {
        return Some(Conversion::Fits);
    };
    if !is_elem(init) {
        return Some(Conversion::Fits);
    }
    let declared = cx.local_type(*local)?.clone();
    let fits = cx.with_typer(|t| t.type_compatible(elem_ty, &declared, None, Ctx::Assign));
    if fits == Subtype::Yes {
        return Some(Conversion::Fits);
    }
    let erased = cx.erasure(&declared);
    if !erased.is_reference() || cx.subtype(&erased, &cx.erasure(elem_ty)) != Subtype::Yes {
        return None;
    }
    Some(Conversion::Cast(erased))
}

/// The array form at `stmts[k]` (a `for` loop); returns the index of the new loop.
#[allow(
    clippy::many_single_char_names,
    reason = "a the array, i the index, n the element reads, c the component, k the position"
)]
fn array_loop(
    cx: &mut Cx<'_>,
    stmts: &mut Vec<Stmt>,
    k: usize,
    uses: &[LocalUses],
) -> Option<usize> {
    let Some(Stmt::For {
        init,
        cond: Some(cond),
        update,
        body,
        ..
    }) = stmts.get(k)
    else {
        return None;
    };
    // for (int i = 0; i < len; i++)
    let [
        Stmt::Declare {
            local: i,
            init: Some(zero),
        },
    ] = init.as_slice()
    else {
        return None;
    };
    if !matches!(zero.kind, ExprKind::Lit(dexrs_ast::Literal::Int(0))) {
        return None;
    }
    let ExprKind::Binary {
        op: dexrs_ast::JBinOp::Lt,
        l,
        r,
    } = &cond.kind
    else {
        return None;
    };
    let (Some(ci), Some(len)) = (walk::as_local(l), walk::as_local(r)) else {
        return None;
    };
    let [upd] = update.as_slice() else {
        return None;
    };
    if ci != *i || !increments(upd, *i) {
        return None;
    }
    // int len = a.length; right before.
    let Some(Stmt::Declare {
        local: len_decl,
        init: Some(len_init),
    }) = k.checked_sub(1).and_then(|p| stmts.get(p))
    else {
        return None;
    };
    let ExprKind::ArrayLength(arr) = &len_init.kind else {
        return None;
    };
    let a = walk::as_local(arr)?;
    if *len_decl != len || a == *i || a == len {
        return None;
    }
    let i = *i;
    let (ui, ul, ua) = (
        uses.get(i.index())?,
        uses.get(len.index())?,
        uses.get(a.index())?,
    );
    let elem = |e: &Expr| is_element(e, a, i);
    let (n, stored) = count(body, elem)?;
    let (i_in_body, _) = count(body, |e| walk::as_local(e) == Some(i))?;
    if stored || i_in_body != n || ul.reads != 1 || ul.writes != 1 || ul.in_lambda {
        return None;
    }
    // i: read by the condition, the update and the element reads; written by its
    // declaration and the update.
    if ui.writes != 2 || ui.reads != 2 + n as u32 || ui.in_lambda {
        return None;
    }
    if writes(body, a) {
        return None;
    }
    let arr_ty = cx.sure_type(arr)?;
    let JType::Array(c) = &arr_ty else {
        return None;
    };
    let elem_ty = (**c).clone();
    let element = element_of(cx, body, n, &elem, &elem_ty)?;
    // A copy `T[] a = e;` right before, used only by the loop, is iterated directly.
    let copy = k
        .checked_sub(2)
        .and_then(|p| stmts.get(p))
        .and_then(|s| match s {
            Stmt::Declare {
                local,
                init: Some(e),
            } if *local == a
                && ua.writes == 1
                && ua.reads == 1 + n as u32
                && !ua.in_lambda
                && cx
                    .locals
                    .get(a.index())
                    .is_some_and(|d| d.name_hint.is_none()) =>
            {
                Some(e.clone())
            }
            _ => None,
        });
    let label = match stmts.get(k) {
        Some(Stmt::For { label, .. }) => *label,
        _ => None,
    };
    let body = match stmts.get(k) {
        Some(Stmt::For { body, .. }) => body.clone(),
        _ => return None,
    };
    let (var, body) = finish_loop(cx, body, element, &elem, &elem_ty)?;
    let iter = copy.clone().unwrap_or_else(|| (**arr).clone());
    let start = if copy.is_some() { k - 2 } else { k - 1 };
    stmts.splice(
        start..=k,
        [Stmt::ForEach {
            var,
            iter,
            body,
            label,
        }],
    );
    Some(start)
}

/// The element type of `Iterable` type `t`: its argument for `Iterable`, the bound of a
/// `? extends` argument, `Object` otherwise.
fn iterable_element(cx: &Cx<'_>, t: &JType) -> Option<JType> {
    let iterable = cx.facts.plan.known().iterable?;
    if cx.subtype(&t.raw(), &JType::class(iterable)) != Subtype::Yes {
        return None;
    }
    let object = JType::class(cx.program().object_type());
    let Some(args) = jtype_to_type(t).and_then(|x| cx.facts.sigs.as_super(&x, iterable)) else {
        return Some(object);
    };
    let arg = match args.first() {
        Some(TypeArg::Type(x) | TypeArg::Wildcard(Some((Variance::Extends, x)))) => x.clone(),
        _ => return Some(object),
    };
    Some(cx.with_typer(|ty| ty.to_j(&arg)).unwrap_or(object))
}

/// The iterator form at `stmts[k]` (a `while` loop); returns the index of the new loop.
fn iterator_loop(
    cx: &mut Cx<'_>,
    stmts: &mut Vec<Stmt>,
    k: usize,
    uses: &[LocalUses],
) -> Option<usize> {
    let symbols = cx.symbols();
    let Some(Stmt::While { cond, body, label }) = stmts.get(k) else {
        return None;
    };
    let (has_next, Some(recv), []) = as_call(cond)? else {
        return None;
    };
    let it = walk::as_local(recv)?;
    if !method_is(symbols, has_next, "hasNext", &[], "Z") {
        return None;
    }
    let Some(Stmt::Declare {
        local,
        init: Some(init),
    }) = k.checked_sub(1).and_then(|p| stmts.get(p))
    else {
        return None;
    };
    if *local != it {
        return None;
    }
    let (iterator, Some(source), []) = as_call(init)? else {
        return None;
    };
    if !method_is(symbols, iterator, "iterator", &[], "Ljava/util/Iterator;") {
        return None;
    }
    let u = uses.get(it.index())?;
    if u.reads != 2 || u.writes != 1 || u.in_lambda {
        return None;
    }
    let is_next = |e: &Expr| {
        as_call(e).is_some_and(|(m, r, a)| {
            a.is_empty()
                && r.and_then(walk::as_local) == Some(it)
                && method_is(symbols, m, "next", &[], "Ljava/lang/Object;")
        })
    };
    let (n, _) = count(body, is_next)?;
    if n != 1 {
        return None;
    }
    let source_ty = cx.sure_type(source)?;
    let elem_ty = iterable_element(cx, &source_ty)?;
    let element = element_of(cx, body, n, &is_next, &elem_ty)?;
    // When a fresh element read `it.next()` is directly cast only to a strict supertype of
    // `elem_ty` (e.g. Kotlin's `((Number) it.next()).intValue()` on `List<Integer>`), use that
    // cast type for the enhanced-for variable so javac emits `check-cast Number` instead of
    // inventing a narrower `check-cast Integer` absent from the bytecode.
    let loop_elem_ty = if matches!(element, Element::Fresh) {
        let mut widened: Option<JType> = None;
        if let Some(head) = body.first().and_then(head_expr) {
            let elem_erased = cx.erasure(&elem_ty);
            let _ = walk::for_each_expr_in(head, &mut |e| {
                if widened.is_none() {
                    if let ExprKind::Cast { ty, e: inner } = &e.kind {
                        if is_next(inner) {
                            let cast_erased = cx.erasure(ty);
                            if !crate::typing::same_type(&elem_erased, &cast_erased)
                                && cx.subtype(&elem_erased, &cast_erased) == Subtype::Yes
                            {
                                widened = Some(ty.clone());
                            }
                        }
                    }
                }
            });
        }
        widened.unwrap_or(elem_ty)
    } else {
        elem_ty
    };
    let label = *label;
    let body = body.clone();
    let iter = source.clone();
    let (var, body) = finish_loop(cx, body, element, &is_next, &loop_elem_ty)?;
    let start = k - 1;
    stmts.splice(
        start..=k,
        [Stmt::ForEach {
            var,
            iter,
            body,
            label,
        }],
    );
    Some(start)
}

impl Pass for ForEach {
    fn name(&self) -> &'static str {
        "for-each"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                walk::any_stmt(&m.body.stmts, |s| {
                    matches!(s, Stmt::While { .. } | Stmt::For { .. })
                })
            },
            |cx, stmts| {
                let (uses, complete) = uses_of(cx, stmts);
                if !complete {
                    return false;
                }
                walk::rewrite_stmt_lists(stmts, |list| {
                    let mut changed = false;
                    let mut k = 0;
                    while k < list.len() {
                        let done = match list.get(k) {
                            Some(Stmt::For { .. }) => array_loop(cx, list, k, &uses),
                            Some(Stmt::While { .. }) => iterator_loop(cx, list, k, &uses),
                            _ => None,
                        };
                        k = match done {
                            Some(at) => {
                                changed = true;
                                at + 1
                            }
                            None => k + 1,
                        };
                    }
                    changed
                })
                .changed
            },
        )
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}
