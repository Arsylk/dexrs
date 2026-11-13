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
//!
//! **Widened** ([`WidenedArrayInit`], the tidy pass "array initialisers (widened)" of
//! `docs/DECOMPILE.md` §8.1): the array is stored before its elements are filled, the order
//! obfuscators and d8 leave, in three shapes:
//!
//! - `f = new T[n]; f[0] = c0; ..` with `f` a static field of the class in its own
//!   `<clinit>`, or a field of `this` in a constructor, becomes `f = new T[]{c0, ..};`;
//! - `T[] a = new T[n]; f = a; a[0] = c0; ..` with `f` such a field or a local becomes
//!   `T[] a = new T[]{c0, ..}; f = a;` (and `f = new T[]{c0, ..};` when `a` is read nowhere
//!   else, as the plain pass inlines it);
//! - a static field whose initialiser is `new T[n]` (the field initialisers pass took the
//!   creation already) and whose class's `static { .. }` starts with the stores
//!   `f[0] = c0; ..` takes `new T[]{c0, ..}` as its initialiser, and the stores leave the
//!   static block (hidden when nothing is left).
//!
//! Exact when nothing between the store and the last element store can read the array or let
//! another thread see it: the element stores directly follow, with constant indices in
//! bounds, each index once, and values free of effects (no call, no field access, nothing
//! that reads the array, nor a local a publication copied it into, which the moved values
//! would read before its declaration or before the copy); a static is filled inside its own
//! class's initialisation (the class initialisation lock keeps other threads out) and a field
//! of `this` in a constructor.
//! In the field-initialiser shape the stores move across the initialisers of the static
//! fields declared between the field and the static block, so those must be inert (literals,
//! array creations of literals, and creations of framework classes with such arguments, which
//! cannot reach the field) and the values literals (a class literal may fail to load, which
//! would then happen earlier). An element no store sets takes
//! its default, as in the plain pass, within the same bounds.
//!
//! Costs: a creation is charged its length only once stores that can fill it are found (a
//! creation of more than [`MAX_ELEMENTS`] elements, or one no store fills, costs at most one
//! unit, so a large buffer never spends the unit's budget), and the field-initialiser shape
//! takes one scan of the static block per class, with the field index, the inert members and
//! the alias checks computed once, so its work is linear in the class.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, Expr, ExprKind, HiddenReason, HideKind, JClassKind, LocalId, MemberAst, MethodKind,
    Stmt, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::FieldId;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewritable, rewrite_methods};
use crate::expr::for_each::uses_of;
use crate::expr::util::{default_value, inline_temp, int_literal, is_pure, mentions};
use crate::facts::UnitFacts;
use crate::walk::{self, LocalUses};

/// `T[] a = new T[n]; a[0] = x; ..` to `T[] a = new T[]{x, ..}`.
pub(crate) struct ArrayInit;

/// The widened array initialisers pass of the tidy passes ("array initialisers (widened)",
/// `docs/DECOMPILE.md` §8.1): the shapes of the module documentation where the array is
/// stored before it is filled.
pub(crate) struct WidenedArrayInit;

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

/// The length and the creation `new T[n]` of `e`, when it is one with a constant length.
fn sized_creation(e: &Expr) -> Option<usize> {
    match &e.kind {
        ExprKind::NewArray {
            dims, init: None, ..
        } if dims.len() == 1 => usize::try_from(dims.first().and_then(int_literal)?).ok(),
        _ => None,
    }
}

/// Whether two field accesses read the same field of the same object: a static field, or a
/// field of `this`.
fn same_field(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Field { obj: o1, field: f1 }, ExprKind::Field { obj: o2, field: f2 }) => {
            f1 == f2
                && match (o1.as_deref(), o2.as_deref()) {
                    (None, None) => true,
                    (Some(x), Some(y)) => {
                        matches!(x.kind, ExprKind::This) && matches!(y.kind, ExprKind::This)
                    }
                    _ => false,
                }
        }
        _ => false,
    }
}

/// The class that declares field `f`.
fn field_class(cx: &Cx<'_>, f: FieldId) -> Option<dexrs_model::TypeId> {
    cx.symbols().get_field(f).map(|s| s.class)
}

/// Whether the code may publish an array that is filled after the store `target = ..`: a
/// local, a static field of the class inside its own `<clinit>`, a field of `this` inside a
/// constructor of the class.
fn publish_ok(cx: &Cx<'_>, target: &Expr) -> bool {
    let kind = cx.method().map(|m| m.kind);
    match &target.kind {
        ExprKind::Local(_) => true,
        ExprKind::Field { obj: None, field } => {
            kind == Some(MethodKind::StaticInit) && field_class(cx, *field) == Some(cx.class.ty)
        }
        ExprKind::Field { obj: Some(o), .. } => {
            kind == Some(MethodKind::Constructor) && matches!(o.kind, ExprKind::This)
        }
        _ => false,
    }
}

/// The element stores `arr[j] = v;` of `stmts` from position `from` into an array of length
/// `n` that `is_arr` recognises, each index once and in bounds, each value accepted by
/// `value_ok`: the values by index, and how many statements they span. `None` when there is
/// none, or when stores leave elements to their defaults in an array longer than
/// [`MAX_FILLED`].
///
/// `charge` pays for the work: the statements scanned, then the `n` slots, only once a store
/// is known to follow and the stores found can fill the array (so `n` is at most the larger
/// of [`MAX_FILLED`] and their number). A creation that no store fills costs one unit,
/// whatever its length, in every round that looks at it.
fn element_stores(
    stmts: &[Stmt],
    from: usize,
    n: usize,
    is_arr: impl Fn(&Expr) -> bool,
    value_ok: impl Fn(&Expr) -> bool,
    mut charge: impl FnMut(u64) -> bool,
) -> Option<(Vec<Option<Expr>>, usize)> {
    if n > MAX_ELEMENTS {
        return None;
    }
    // The leading statements shaped as stores of accepted values at constant indices in
    // bounds. With each index stored once, more than `n` of them cannot all be taken.
    let found: Vec<(usize, &Expr)> = stmts
        .iter()
        .skip(from)
        .take(n)
        .map_while(|s| {
            let (target, v) = walk::as_assignment(s)?;
            let ExprKind::ArrayIndex { arr, idx } = &target.kind else {
                return None;
            };
            if !is_arr(arr) || !value_ok(v) {
                return None;
            }
            let j = int_literal(idx).and_then(|j| usize::try_from(j).ok())?;
            (j < n).then_some((j, v))
        })
        .collect();
    if !charge(found.len() as u64 + 1)
        || found.is_empty()
        || (found.len() < n && n > MAX_FILLED)
        || !charge(n as u64)
    {
        return None;
    }
    let mut values: Vec<Option<Expr>> = vec![None; n];
    let mut count = 0;
    for (j, v) in found {
        let Some(slot) = values.get_mut(j) else {
            break;
        };
        if slot.is_some() {
            break;
        }
        *slot = Some(v.clone());
        count += 1;
    }
    if count == 0 || (count < n && n > MAX_FILLED) {
        return None;
    }
    Some((values, count))
}

/// `new T[]{..}` with `values` (defaults where none), from creation `creation`.
fn filled(creation: &Expr, values: Vec<Option<Expr>>) -> Option<Expr> {
    let ExprKind::NewArray { ty, .. } = &creation.kind else {
        return None;
    };
    let component = ty.component()?;
    let elems: Vec<Expr> = values
        .into_iter()
        .map(|v| v.unwrap_or_else(|| default_value(component)))
        .collect();
    Some(Expr::new(
        ExprKind::NewArray {
            ty: ty.clone(),
            dims: Vec::new(),
            init: Some(elems),
        },
        creation.ty.clone(),
        creation.prov,
    ))
}

/// The widened fold of `f = new T[n]; f[0] = c0; ..` at `stmts[k]`, `f` a field.
fn fold_field_store(cx: &Cx<'_>, stmts: &mut Vec<Stmt>, k: usize) -> bool {
    let Some((target, creation)) = stmts.get(k).and_then(walk::as_assignment) else {
        return false;
    };
    if !matches!(target.kind, ExprKind::Field { .. }) || !publish_ok(cx, target) {
        return false;
    }
    let Some(n) = sized_creation(creation) else {
        return false;
    };
    let string = cx.facts.plan.known().string;
    let Some((values, count)) = element_stores(
        stmts,
        k + 1,
        n,
        |arr| same_field(arr, target),
        |v| is_pure(v, string),
        |units| cx.charge(units),
    ) else {
        return false;
    };
    let Some(folded) = filled(creation, values) else {
        return false;
    };
    let Some(Stmt::Expr(Expr {
        kind: ExprKind::Assign { value, .. },
        ..
    })) = stmts.get_mut(k)
    else {
        return false;
    };
    **value = folded;
    stmts.drain(k + 1..=k + count);
    true
}

/// Whether `s` publishes local array `a`: `f = a;` with `f` a place [`publish_ok`] accepts,
/// or `T[] b = a;`.
fn publishes(cx: &Cx<'_>, s: &Stmt, a: LocalId) -> bool {
    match s {
        Stmt::Declare {
            local,
            init: Some(v),
        } => walk::as_local(v) == Some(a) && *local != a,
        _ => walk::as_assignment(s).is_some_and(|(target, v)| {
            walk::as_local(v) == Some(a) && !mentions(target, a) && publish_ok(cx, target)
        }),
    }
}

/// The local a publication [`publishes`] accepts copies the array into: the declared local
/// of `T[] b = a;`, the target of `b = a;`; `None` for a field.
fn alias_of(s: &Stmt) -> Option<LocalId> {
    match s {
        Stmt::Declare { local, .. } => Some(*local),
        _ => walk::as_assignment(s).and_then(|(target, _)| walk::as_local(target)),
    }
}

/// Whether `e` mentions local `a` or one of `others` (a walk cut short answers yes).
fn mentions_any(e: &Expr, a: LocalId, others: &BTreeSet<LocalId>) -> bool {
    let mut hit = false;
    let w = walk::for_each_expr_in(e, &mut |x| {
        hit |= walk::as_local(x).is_some_and(|l| l == a || others.contains(&l));
    });
    hit || w.truncated
}

/// The widened fold of `T[] a = new T[n]; f = a; a[0] = c0; ..` at `stmts[k]` (one or more
/// publications before the stores). A value may read neither `a` nor a local a publication
/// copies it into (`T[] b = a;`, `b = a;`): moved into the creation, it would read that
/// local before its declaration, or its value from before the publication.
fn fold_published_local(cx: &Cx<'_>, stmts: &mut Vec<Stmt>, k: usize, uses: &[LocalUses]) -> bool {
    let Some((a, creation)) = stmts.get(k).and_then(creation) else {
        return false;
    };
    let Some(n) = sized_creation(creation) else {
        return false;
    };
    if n > MAX_ELEMENTS {
        return false;
    }
    let published = stmts
        .iter()
        .skip(k + 1)
        .take_while(|s| publishes(cx, s, a))
        .count();
    if published == 0 {
        return false;
    }
    let first_store = k + 1 + published;
    let aliases: BTreeSet<LocalId> = stmts
        .get(k + 1..first_store)
        .unwrap_or(&[])
        .iter()
        .filter_map(alias_of)
        .collect();
    let string = cx.facts.plan.known().string;
    let Some((values, count)) = element_stores(
        stmts,
        first_store,
        n,
        |arr| walk::as_local(arr) == Some(a),
        |v| is_pure(v, string) && !mentions_any(v, a, &aliases),
        |units| cx.charge(units),
    ) else {
        return false;
    };
    let Some(folded) = filled(creation, values) else {
        return false;
    };
    let is_declare = matches!(stmts.get(k), Some(Stmt::Declare { .. }));
    match stmts.get_mut(k) {
        Some(Stmt::Declare { init: Some(e), .. }) => *e = folded,
        Some(Stmt::Expr(Expr {
            kind: ExprKind::Assign { value, .. },
            ..
        })) => **value = folded,
        _ => return false,
    }
    stmts.drain(first_store..first_store + count);
    if is_declare && published == 1 {
        // The stores read the array; the declaration may now be read once, by the
        // publication right after.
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

/// Whether a field initialiser reads nothing of the program and runs none of its code: a
/// literal, an array creation whose dimensions and elements are such, or the creation of a
/// class the program does not define (a framework class, `new Object()`,
/// `new StringBuilder()`) with such arguments, whose constructor can reach the program only
/// through its arguments.
fn inert(facts: &UnitFacts<'_>, e: &Expr, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    let all = |v: &[Expr]| v.iter().all(|x| inert(facts, x, depth + 1));
    match &e.kind {
        ExprKind::Lit(_) => true,
        ExprKind::NewArray { dims, init, .. } => all(dims) && init.as_deref().is_none_or(all),
        ExprKind::ArrayLit(items) => all(items),
        ExprKind::New {
            outer: None,
            ty,
            args,
            body: None,
            ..
        } => ty.class_id().is_some_and(|c| {
            // Known to the framework class set, not defined by the program.
            facts.program.class(c).is_none() && facts.program.class_decl(c).is_some() && all(args)
        }),
        _ => false,
    }
}

/// Where the top-level statements of a static block write and mention each local, for the
/// alias checks of [`fold_static_inits`] in constant time: one walk of the block instead of
/// one walk of its rest per fold.
#[derive(Default)]
struct BlockUses {
    /// The last top-level statement that writes each local (a declaration, a for-each
    /// variable, an assignment or an increment, as `for_each::writes` counts them).
    writes: BTreeMap<LocalId, usize>,
    /// The last top-level statement in which each local occurs as an expression.
    mentions: BTreeMap<LocalId, usize>,
    /// The last top-level statement whose walk was cut short (it may write or mention any
    /// local).
    truncated: Option<usize>,
}

impl BlockUses {
    /// The uses of the locals of `stmts`, and the statements and expressions walked.
    fn of(stmts: &[Stmt]) -> (Self, usize) {
        let mut out = Self::default();
        let mut nodes: usize = 0;
        for (i, s) in stmts.iter().enumerate() {
            let mut declared: Vec<LocalId> = Vec::new();
            let (writes, mentions) = (&mut out.writes, &mut out.mentions);
            let w = walk::for_each_node(
                std::slice::from_ref(s),
                &mut |s| {
                    if let Stmt::Declare { local, .. } | Stmt::ForEach { var: local, .. } = s {
                        declared.push(*local);
                    }
                },
                &mut |e| {
                    let written = match &e.kind {
                        ExprKind::Assign { target, .. } => walk::as_local(target),
                        ExprKind::Unary { op, e: x } if op.is_increment() => walk::as_local(x),
                        _ => None,
                    };
                    if let Some(l) = written {
                        writes.insert(l, i);
                    }
                    if let Some(l) = walk::as_local(e) {
                        mentions.insert(l, i);
                    }
                },
            );
            for l in declared {
                out.writes.insert(l, i);
            }
            if w.truncated {
                out.truncated = Some(i);
            }
            nodes = nodes.saturating_add(w.nodes);
        }
        (out, nodes)
    }

    /// Whether a statement after position `p` may write `l`.
    fn written_after(&self, l: LocalId, p: usize) -> bool {
        self.writes.get(&l).is_some_and(|i| *i > p) || self.truncated.is_some_and(|i| i > p)
    }

    /// Whether a statement from position `p` on may mention `l`.
    fn mentioned_from(&self, l: LocalId, p: usize) -> bool {
        self.mentions.get(&l).is_some_and(|i| *i >= p) || self.truncated.is_some_and(|i| i >= p)
    }
}

/// The static field whose elements the statements of `stmts` from position `p` store, and
/// the local they store them through when `stmts[p]` is `T[] a = f;` (`a` written nowhere
/// after it, which `uses` answers, computing it on first need and charging its walk).
fn static_array_target(
    stmts: &[Stmt],
    p: usize,
    uses: &mut Option<BlockUses>,
    charge: &mut impl FnMut(u64) -> bool,
) -> Option<(FieldId, Option<LocalId>)> {
    let static_field = |e: &Expr| match &e.kind {
        ExprKind::Field { obj: None, field } => Some(*field),
        _ => None,
    };
    match stmts.get(p)? {
        Stmt::Declare {
            local,
            init: Some(v),
        } => {
            let field = static_field(v)?;
            if uses.is_none() {
                let (u, nodes) = BlockUses::of(stmts);
                if !charge(nodes as u64) {
                    return None;
                }
                *uses = Some(u);
            }
            let u = uses.as_ref()?;
            (!u.written_after(*local, p)).then_some((field, Some(*local)))
        }
        s => {
            let (target, _) = walk::as_assignment(s)?;
            let ExprKind::ArrayIndex { arr, .. } = &target.kind else {
                return None;
            };
            Some((static_field(arr)?, None))
        }
    }
}

/// The folds [`fold_static_inits`] found in one scan of a static block.
struct StaticFolds {
    /// The new initialiser of each folded field, by member index.
    inits: BTreeMap<usize, Expr>,
    /// The leading statements the folds take (`stmts[..end]`).
    end: usize,
    /// The position below `end` of an alias declaration that stays (it is read later).
    keep: Option<usize>,
}

/// One forward scan of the leading statements of static block `stmts`, member `mi` of
/// `class`: each run of element stores into a static field whose initialiser is `new T[n]`
/// (directly, or through a leading `T[] a = f;`) folds, until a statement that is not such a
/// run. The field index, the inert suffix of the members and the alias uses are computed at
/// most once, so the scan is linear in the class; `charge` pays for the members and
/// statements it walks.
fn scan_static_folds(
    class: &ClassAst,
    stmts: &[Stmt],
    mi: usize,
    facts: &UnitFacts<'_>,
    mut charge: impl FnMut(u64) -> bool,
) -> StaticFolds {
    let mut out = StaticFolds {
        inits: BTreeMap::new(),
        end: 0,
        keep: None,
    };
    let mut fields: Option<BTreeMap<FieldId, usize>> = None;
    // The members from this index to the static block hold no static field whose
    // initialiser is not inert. Folding keeps every initialiser it touches inert (`new T[n]`
    // becomes `new T[]{literals}`), so it holds for the whole scan.
    let mut inert_from: Option<usize> = None;
    let mut uses: Option<BlockUses> = None;
    let mut p = 0;
    while let Some((field, alias)) = static_array_target(stmts, p, &mut uses, &mut charge) {
        if fields.is_none() {
            if !charge(class.members.len() as u64) {
                break;
            }
            let mut map = BTreeMap::new();
            for (i, m) in class.members.iter().enumerate() {
                if let MemberAst::Field(f) = m {
                    map.entry(f.id).or_insert(i);
                }
            }
            fields = Some(map);
        }
        let Some(fi) = fields.as_ref().and_then(|m| m.get(&field)).copied() else {
            break;
        };
        // A field folded already: its initialiser is no longer `new T[n]`.
        if out.inits.contains_key(&fi) {
            break;
        }
        let Some(MemberAst::Field(fd)) = class.members.get(fi) else {
            break;
        };
        let Some(n) = fd.init.as_ref().and_then(sized_creation) else {
            break;
        };
        if inert_from.is_none() {
            let before = class.members.get(..mi).unwrap_or(&[]);
            let mut from = before.len();
            while let Some(m) = from.checked_sub(1).and_then(|i| before.get(i)) {
                let ok = match m {
                    MemberAst::Field(g) if g.access.is_static() => {
                        g.init.as_ref().is_none_or(|e| inert(facts, e, 0))
                    }
                    _ => true,
                };
                if !ok {
                    break;
                }
                from -= 1;
            }
            if !charge((before.len() - from) as u64 + 1) {
                break;
            }
            inert_from = Some(from);
        }
        // The initialisers that run between the field's and the static block's are inert.
        let between_inert =
            fi < mi && fd.access.is_static() && inert_from.is_some_and(|j| fi + 1 >= j);
        if !between_inert {
            break;
        }
        let from = p + usize::from(alias.is_some());
        let Some((values, count)) = element_stores(
            stmts,
            from,
            n,
            |arr| match alias {
                Some(a) => walk::as_local(arr) == Some(a),
                None => {
                    matches!(&arr.kind, ExprKind::Field { obj: None, field: f } if *f == field)
                }
            },
            |v| matches!(v.kind, ExprKind::Lit(_)),
            &mut charge,
        ) else {
            break;
        };
        let Some(folded) = fd.init.as_ref().and_then(|c| filled(c, values)) else {
            break;
        };
        out.inits.insert(fi, folded);
        out.end = from + count;
        p = out.end;
        // The alias's declaration goes with the stores when nothing else reads it; when it
        // stays, it leads the block, and no fold follows (its field is folded).
        if let Some(a) = alias {
            if uses.as_ref().is_none_or(|u| u.mentioned_from(a, out.end)) {
                out.keep = Some(from - 1);
                break;
            }
        }
    }
    out
}

/// The field-initialiser shape of the widened pass over class `ci` of `unit`: the leading
/// element stores of `static { .. }` into a static field whose initialiser is `new T[n]`
/// fold into it. Returns whether something changed.
fn fold_static_inits(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    fuel: &mut Fuel,
) -> bool {
    let Some(class) = unit.classes.get(ci) else {
        return false;
    };
    if matches!(class.kind, JClassKind::Interface | JClassKind::Annotation) {
        return false;
    }
    let Some(mi) = class.members.iter().position(|m| {
        matches!(m, MemberAst::Method(x)
            if x.kind == MethodKind::StaticInit && x.hidden.is_none() && rewritable(x))
    }) else {
        return false;
    };
    let Some(MemberAst::Method(clinit)) = class.members.get(mi) else {
        return false;
    };
    let folds = scan_static_folds(class, &clinit.body.stmts, mi, facts, |units| {
        fuel.consume(units).is_ok()
    });
    if folds.inits.is_empty() {
        return false;
    }
    let Some(class) = unit.classes.get_mut(ci) else {
        return false;
    };
    for (fi, init) in folds.inits {
        if let Some(MemberAst::Field(fd)) = class.members.get_mut(fi) {
            fd.init = Some(init);
        }
    }
    if let Some(MemberAst::Method(clinit)) = class.members.get_mut(mi) {
        let stmts = &mut clinit.body.stmts;
        let end = folds.end.min(stmts.len());
        let kept = {
            let mut taken = stmts.drain(..end);
            folds.keep.and_then(|k| taken.nth(k))
        };
        if let Some(s) = kept {
            stmts.insert(0, s);
        }
        if stmts.iter().all(|s| matches!(s, Stmt::Comment(_))) {
            clinit.hidden = Some(HiddenReason::new(HideKind::Pass(
                "array initialisers (widened)",
            )));
        }
    }
    true
}

impl Pass for WidenedArrayInit {
    fn name(&self) -> &'static str {
        "array initialisers (widened)"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let a = rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                !walk::find_exprs(&m.body.stmts, |e| sized_creation(e).is_some())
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
                        changed |= fold_field_store(cx, list, k);
                        changed |= fold_published_local(cx, list, k, &uses);
                        k += 1;
                    }
                    changed
                })
                .changed
            },
        );
        let mut b = false;
        for ci in 0..unit.classes.len() {
            if fuel.is_exhausted() {
                break;
            }
            b |= fold_static_inits(unit, facts, ci, fuel);
        }
        a | b
    }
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
