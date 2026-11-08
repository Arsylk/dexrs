//! The array initialisers pass: `new T[n]` followed by constant-index stores is an array
//! creation with an initialiser (`docs/DECOMPILE.md` §8). d8's `fill-array-data` reaches
//! the passes as one store per element (`docs/STRUCTURE.md` §2), and javac's initialisers
//! of non-constant elements as stores too; `filled-new-array` is already an initialiser.
//!
//! The array does not escape before the last store: the stores follow the creation
//! directly, every value is free of the array, and each index is stored once. The values
//! keep their evaluation order (stores in increasing index order), or are all pure. An
//! element no store sets takes its default, for arrays of at most [`MAX_FILLED`] elements;
//! no initialiser gets more than [`MAX_ELEMENTS`].
//! A folded array declared and read once right after (`return arr;`) is inlined there.

use dexrs_ast::{Expr, ExprKind, LocalId, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::for_each::uses_of;
use crate::expr::util::{default_value, inline_temp, int_literal, is_pure, mentions};
use crate::facts::UnitFacts;
use crate::walk::{self, LocalUses};

/// `T[] a = new T[n]; a[0] = x; ..` to `T[] a = new T[]{x, ..}`.
pub(crate) struct ArrayInit;

/// The most elements an initialiser gets when stores leave some of them to their default.
pub(crate) const MAX_FILLED: usize = 1024;

/// The most elements an initialiser gets at all.
pub(crate) const MAX_ELEMENTS: usize = 65_536;

/// The array local a statement creates with `new T[n]`, with the creation.
fn creation(s: &Stmt) -> Option<(LocalId, &Expr)> {
    let (l, e) = match s {
        Stmt::Declare {
            local,
            init: Some(e),
        } => (*local, e),
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => (walk::as_local(target)?, &**value),
        _ => return None,
    };
    match &e.kind {
        ExprKind::NewArray {
            dims, init: None, ..
        } if dims.len() == 1 => Some((l, e)),
        _ => None,
    }
}

/// The index and value of a store `a[j] = v;` into local `a`.
fn store(s: &Stmt, a: LocalId) -> Option<(i32, &Expr)> {
    let Stmt::Expr(Expr {
        kind:
            ExprKind::Assign {
                target,
                op: None,
                value,
            },
        ..
    }) = s
    else {
        return None;
    };
    let ExprKind::ArrayIndex { arr, idx } = &target.kind else {
        return None;
    };
    if walk::as_local(arr) != Some(a) {
        return None;
    }
    Some((int_literal(idx)?, value))
}

/// Folds the stores after `stmts[k]` into its creation; returns whether it did.
#[allow(
    clippy::many_single_char_names,
    reason = "a for the array, n its length, j and v a store's index and value, k the position"
)]
fn fold(cx: &Cx<'_>, stmts: &mut Vec<Stmt>, k: usize, uses: &[LocalUses]) -> bool {
    let Some((a, creation)) = stmts.get(k).and_then(creation) else {
        return false;
    };
    let ExprKind::NewArray { ty, dims, .. } = &creation.kind else {
        return false;
    };
    let Some(n) = dims.first().and_then(int_literal) else {
        return false;
    };
    let Ok(n) = usize::try_from(n) else {
        return false;
    };
    if n > MAX_ELEMENTS || !cx.charge(n as u64) {
        return false;
    }
    let Some(component) = ty.component() else {
        return false;
    };
    let mut values: Vec<Option<Expr>> = vec![None; n];
    let mut count = 0;
    let mut ordered = true;
    let mut last: Option<usize> = None;
    let mut all_pure = true;
    for s in stmts.iter().skip(k + 1) {
        let Some((j, v)) = store(s, a) else {
            break;
        };
        let Ok(j) = usize::try_from(j) else {
            break;
        };
        if j >= n || mentions(v, a) {
            break;
        }
        let Some(slot) = values.get_mut(j) else {
            break;
        };
        if slot.is_some() {
            break;
        }
        *slot = Some(v.clone());
        ordered &= last.is_none_or(|p| p < j);
        last = Some(j);
        all_pure &= is_pure(v, cx.facts.plan.known().string);
        count += 1;
    }
    if count == 0 || (count < n && n > MAX_FILLED) || (!ordered && !all_pure) {
        return false;
    }
    let elems: Vec<Expr> = values
        .into_iter()
        .take(n)
        .map(|v| v.unwrap_or_else(|| default_value(component)))
        .collect();
    let folded = Expr::new(
        ExprKind::NewArray {
            ty: ty.clone(),
            dims: Vec::new(),
            init: Some(elems),
        },
        creation.ty.clone(),
        creation.prov,
    );
    let is_declare = matches!(stmts.get(k), Some(Stmt::Declare { .. }));
    match stmts.get_mut(k) {
        Some(Stmt::Declare { init: Some(e), .. }) => *e = folded,
        Some(Stmt::Expr(Expr {
            kind: ExprKind::Assign { value, .. },
            ..
        })) => **value = folded,
        _ => return false,
    }
    stmts.drain(k + 1..=k + count);
    if is_declare {
        // The stores read the array; the declaration may now be read once, right after.
        if let Some(u) = uses.get(a.index()) {
            let mut patched = *u;
            patched.reads = patched.reads.saturating_sub(count as u32);
            let mut local_uses = vec![LocalUses::default(); a.index() + 1];
            if let Some(slot) = local_uses.get_mut(a.index()) {
                *slot = patched;
            }
            inline_temp(cx, stmts, k, &local_uses);
        }
    }
    true
}

impl Pass for ArrayInit {
    fn name(&self) -> &'static str {
        "array initialisers"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                !walk::find_exprs(&m.body.stmts, |e| {
                    matches!(e.kind, ExprKind::NewArray { init: None, .. })
                })
                .items
                .is_empty()
            },
            |cx, stmts| {
                let (uses, complete) = uses_of(cx, stmts);
                if !complete {
                    return false;
                }
                let cx: &Cx<'_> = cx;
                walk::rewrite_stmt_lists(stmts, |list| {
                    let mut changed = false;
                    let mut k = 0;
                    while k < list.len() {
                        changed |= fold(cx, list, k, &uses);
                        k += 1;
                    }
                    changed
                })
                .changed
            },
        )
    }
}
