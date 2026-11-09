//! The assert pass of `docs/DECOMPILE.md` §8: `$assertionsDisabled` tests guarding `throw new
//! AssertionError(..)` are `assert` statements.
//!
//! **The field.** A class's assertion field is a static synthetic `boolean` field of the
//! class, whatever its name (R8 renames it), whose value is `!X.class
//! .desiredAssertionStatus()` (printed `X.class.desiredAssertionStatus() ^ true`), `X` the
//! top-level class enclosing it, as javac computes it for every class holding an `assert`:
//! the field's initialiser once the field-initialisers pass folded the `<clinit>` store, or
//! that store, the only write of the field in the unit.
//!
//! **Pattern.** In the code of the field's own class (javac reads the field of the class
//! the `assert` lies in), each of the structured forms of javac's `if (!F && !c) throw new
//! AssertionError(m);`:
//! - `if (!F) { if (c') { throw new AssertionError(m); } }`, any further conjuncts in the
//!   conditions or nested `if`s without `else` (`if (!F && a) { if (b) { throw .. } }`, the
//!   source's `assert !a || !b`): the failure condition is the conjunction of everything
//!   after `!F`, and the assertion its negation (comparisons flipped, De Morgan through
//!   `&&` and `||`, `!` otherwise), which evaluates the same operands in the same order;
//! - the loop form, where the structurer moved the throw out of a loop: `L: { loop; throw
//!   new AssertionError(m); }` with a loop that completes only through `break` (`while
//!   (true)`, `do .. while (true)`, `for (;;)`), whose one `break` of itself lies in the
//!   guard form above (`if (!F) { if (c') { break; } }`): the guard becomes the assertion
//!   and the block the labelled loop `L: loop` (a `break L` still leaves it to the same
//!   place). The message reads only variables declared before the loop, unchanged between
//!   the `break` and the throw.
//!
//! d8 may keep the field in a variable (`boolean z = F;`, never assigned again) that the
//! guards test (`if (!z)`); its declaration goes once nothing reads it. A message d8 built in
//! a variable before the throw (`StringBuilder sb = new StringBuilder(..); sb.append(x);
//! throw new AssertionError(sb);`, `sb` named nowhere else) folds back into the chain
//! `new StringBuilder(..).append(x)`, which `append` returning its receiver makes the same
//! object.
//!
//! The `AssertionError` constructor called must be the one javac picks for the printed
//! message (`assert c : m;` calls `AssertionError(Object)`, `(boolean)`, `(char)`, `(int)`
//! for `byte`, `short` and `int`, `(long)`, `(float)` or `(double)` by `m`'s type, the
//! no-argument one without a message); otherwise the guard is left alone.
//!
//! **Hiding.** Once no code of the unit reads the field, every reference to it lies in the
//! unit and its value is its initialiser, the field is hidden
//! ([`HideKind::AssertionsDisabled`]); a store still in `<clinit>` keeps the field printed
//! (renamed by the alias table, so javac's own `$assertionsDisabled` does not collide), so
//! that a body rebuilt by finish that reads it still sees its value.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Expr, ExprKind, HiddenReason, HideKind, JBinOp, JType, JUnOp, Literal, LocalId, MemberAst,
    MethodKind, Stmt, UnitAst,
};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{FieldId, Prim, TypeId};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::util::{method_name, type_desc};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::walk;

/// `$assertionsDisabled` tests to `assert`.
pub(crate) struct Assert;

/// The most enclosing classes the walk to a top-level class follows.
const NESTING: usize = 64;

/// How deep the search for a loop's own `break` statements goes.
const DEPTH: usize = 64;

/// Where an assertion field gets its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// Its initialiser (the field-initialisers pass folded the `<clinit>` store).
    Init,
    /// A top-level store of `<clinit>`.
    Clinit,
}

impl Pass for Assert {
    fn name(&self) -> &'static str {
        "assert"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let fields = assertion_fields(unit, facts);
        if fields.is_empty() {
            return false;
        }
        let changed = rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                !walk::find_exprs(
                    &m.body.stmts,
                    |e| matches!(walk::as_field(e), Some((None, f)) if fields.contains_key(&f)),
                )
                .items
                .is_empty()
            },
            |cx, stmts| {
                let own: BTreeSet<FieldId> = fields
                    .iter()
                    .filter(|(_, (c, _))| *c == cx.class.ty)
                    .map(|(f, _)| *f)
                    .collect();
                if own.is_empty() {
                    return false;
                }
                let Some(g) = Guards::new(&own, stmts) else {
                    return false;
                };
                let changed =
                    walk::rewrite_stmt_lists(stmts, |list| rewrite_list(cx, &g, list)).changed;
                if changed {
                    drop_unread_aliases(stmts, &g.aliases);
                }
                changed
            },
        );
        hide_unread(unit, facts, &fields) || changed
    }
}

/// The assertion fields of the unit's classes: field -> (its class, where its value is).
fn assertion_fields(unit: &UnitAst, facts: &UnitFacts<'_>) -> BTreeMap<FieldId, (TypeId, Source)> {
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        let Some(top) = top_level(facts, c.ty) else {
            continue;
        };
        let clinit = c.methods().find(|m| m.kind == MethodKind::StaticInit);
        for f in c.fields() {
            if !f.access.is_static() || !f.access.is_synthetic() || f.ty != JType::BOOLEAN {
                continue;
            }
            // The value: the initialiser, or the one top-level store of `<clinit>`.
            let stores: Vec<&Expr> = clinit
                .map(|m| {
                    m.body
                        .stmts
                        .iter()
                        .filter_map(|s| walk::as_assignment(s))
                        .filter(|(t, _)| matches!(walk::as_field(t), Some((None, g)) if g == f.id))
                        .map(|(_, v)| v)
                        .collect()
                })
                .unwrap_or_default();
            let (value, source) = match (&f.init, stores.as_slice()) {
                (Some(v), []) => (v, Source::Init),
                (None, [v]) => (*v, Source::Clinit),
                _ => continue,
            };
            if !is_status(value, top, facts) {
                continue;
            }
            // Written nowhere else in the unit.
            let mut writes = 0usize;
            let complete = crate::class::util::for_each_unit_expr(unit, &mut |_, _, e| {
                let target = match &e.kind {
                    ExprKind::Assign { target, .. } => Some(target),
                    ExprKind::Unary { op, e: target } if op.is_increment() => Some(target),
                    _ => None,
                };
                if target.is_some_and(|t| matches!(walk::as_field(t), Some((None, g)) if g == f.id))
                {
                    writes += 1;
                }
            });
            let expected = usize::from(source == Source::Clinit);
            if complete && writes == expected {
                out.insert(f.id, (c.ty, source));
            }
        }
    }
    out
}

/// The top-level class enclosing class `ty` (itself when it is one).
fn top_level(facts: &UnitFacts<'_>, ty: TypeId) -> Option<TypeId> {
    let mut cur = ty;
    for _ in 0..NESTING {
        match crate::class::util::outer_class(facts, cur) {
            Some(o) => cur = o,
            None => return Some(cur),
        }
    }
    None
}

/// Whether `e` is `!X.class.desiredAssertionStatus()` (or `X.class
/// .desiredAssertionStatus() ^ true`, `.. == false`) with `X` the class `top`.
fn is_status(e: &Expr, top: TypeId, facts: &UnitFacts<'_>) -> bool {
    let call = match &e.kind {
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } => inner,
        ExprKind::Binary {
            op: JBinOp::Xor | JBinOp::Eq,
            l,
            r,
        } => {
            let want = matches!(
                e.kind,
                ExprKind::Binary {
                    op: JBinOp::Xor,
                    ..
                }
            );
            if !matches!(r.kind, ExprKind::Lit(Literal::Bool(b)) if b == want) {
                return false;
            }
            l
        }
        _ => return false,
    };
    let ExprKind::Call {
        recv: Some(r),
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &call.kind
    else {
        return false;
    };
    let symbols = facts.symbols();
    args.is_empty()
        && method_name(symbols, *m) == Some("desiredAssertionStatus")
        && symbols
            .get_method(*m)
            .and_then(|s| type_desc(symbols, s.class))
            == Some("Ljava/lang/Class;")
        && matches!(&r.kind, ExprKind::ClassLit(t) if t.class_id() == Some(top))
}

/// What the guards of one method body test: the assertion fields of its class, and the
/// variables d8 keeps one in (`boolean z = F;`, never assigned again), with how many times
/// each variable of the body is named.
struct Guards<'a> {
    own: &'a BTreeSet<FieldId>,
    aliases: BTreeSet<LocalId>,
    named: BTreeMap<LocalId, usize>,
}

impl<'a> Guards<'a> {
    /// The guards of body `stmts`; `None` when a walk of it is cut short.
    fn new(own: &'a BTreeSet<FieldId>, stmts: &[Stmt]) -> Option<Self> {
        let mut named: BTreeMap<LocalId, usize> = BTreeMap::new();
        let mut assigned: BTreeSet<LocalId> = BTreeSet::new();
        let mut decls: Vec<LocalId> = Vec::new();
        let w = walk::for_each_node(
            stmts,
            &mut |s| {
                if let Stmt::Declare {
                    local,
                    init: Some(e),
                } = s
                {
                    if matches!(walk::as_field(walk::strip_casts(e)), Some((None, f)) if own.contains(&f))
                    {
                        decls.push(*local);
                    }
                }
            },
            &mut |e| match &e.kind {
                ExprKind::Local(l) => *named.entry(*l).or_default() += 1,
                ExprKind::Assign { target, .. } => {
                    if let Some(l) = walk::as_local(target) {
                        assigned.insert(l);
                    }
                }
                ExprKind::Unary { op, e: target } if op.is_increment() => {
                    if let Some(l) = walk::as_local(target) {
                        assigned.insert(l);
                    }
                }
                _ => {}
            },
        );
        if w.truncated {
            return None;
        }
        let mut aliases = BTreeSet::new();
        for l in decls {
            // Declared once, never assigned.
            if !assigned.contains(&l) && !aliases.insert(l) {
                aliases.remove(&l);
            }
        }
        Some(Self {
            own,
            aliases,
            named,
        })
    }

    /// Whether `e` is `!F` (or `!z` for a variable holding `F`): the assertions are on.
    fn enabled_test(&self, e: &Expr) -> bool {
        let ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } = &e.kind
        else {
            return false;
        };
        let inner = walk::strip_casts(inner);
        matches!(walk::as_field(inner), Some((None, f)) if self.own.contains(&f))
            || walk::as_local(inner).is_some_and(|l| self.aliases.contains(&l))
    }

    /// Whether `e` reads an assertion field or a variable holding one.
    fn reads_flag(&self, e: &Expr) -> bool {
        let mut hit = false;
        let w = walk::for_each_expr_in(e, &mut |x| {
            hit |= matches!(walk::as_field(x), Some((None, f)) if self.own.contains(&f))
                || walk::as_local(x).is_some_and(|l| self.aliases.contains(&l));
        });
        hit || w.truncated
    }
}

/// Removes the declarations of the variables of `aliases` that nothing reads any more.
fn drop_unread_aliases(stmts: &mut Vec<Stmt>, aliases: &BTreeSet<LocalId>) {
    if aliases.is_empty() {
        return;
    }
    let mut read: BTreeSet<LocalId> = BTreeSet::new();
    let w = walk::for_each_expr(stmts, &mut |e| {
        if let Some(l) = walk::as_local(e) {
            read.insert(l);
        }
    });
    if w.truncated {
        return;
    }
    walk::rewrite_stmt_lists(stmts, |list| {
        let before = list.len();
        list.retain(|s| {
            !matches!(s, Stmt::Declare { local, .. } if aliases.contains(local) && !read.contains(local))
        });
        list.len() != before
    });
}

/// Rewrites the guards of `list` into assertions; the plain form first, then the loop
/// form.
fn rewrite_list(cx: &Cx<'_>, g: &Guards<'_>, list: &mut [Stmt]) -> bool {
    let mut changed = false;
    for s in list.iter_mut() {
        if let Some(a) = guard(cx, g, s, Terminal::Throw) {
            *s = a;
            changed = true;
        } else if let Some(l) = loop_form(cx, g, s) {
            *s = l;
            changed = true;
        }
    }
    changed
}

/// What ends a guard: the throw itself, or the `break` that leads to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Terminal<'m> {
    /// `throw new AssertionError(m);`
    Throw,
    /// `break;` out of the loop, with the throw after it.
    Break(&'m Expr),
}

/// The assertion `s` is when it is a guard of a field of `own` ending in `terminal`.
fn guard(cx: &Cx<'_>, g: &Guards<'_>, s: &Stmt, terminal: Terminal<'_>) -> Option<Stmt> {
    let Stmt::If { cond, then, else_ } = s else {
        return None;
    };
    if !else_.is_empty() {
        return None;
    }
    let mut conj: Vec<&Expr> = Vec::new();
    conjuncts(cond, &mut conj, 0)?;
    let (first, rest) = conj.split_first()?;
    if !g.enabled_test(first) {
        return None;
    }
    let mut fail: Vec<&Expr> = rest.to_vec();
    let mut body: &[Stmt] = then;
    for _ in 0..DEPTH {
        match body {
            [Stmt::If { cond, then, else_ }] if else_.is_empty() => {
                conjuncts(cond, &mut fail, 0)?;
                body = then;
            }
            _ => break,
        }
    }
    let message = match (terminal, body) {
        (Terminal::Throw, [Stmt::Throw(e)]) | (Terminal::Break(e), [Stmt::Break(None)]) => {
            assertion_error(cx, e)?
        }
        (Terminal::Throw, [built @ .., Stmt::Throw(e)]) => {
            let m = built_message(cx, g, built, e)?;
            assertion_error(cx, &m)?
        }
        _ => return None,
    }
    .into_iter()
    .next();
    // Nothing in the condition may read the flag again (javac reads it once).
    if fail.iter().any(|e| g.reads_flag(e)) {
        return None;
    }
    let cond = match fail.split_first() {
        None => Expr::lit(Literal::Bool(false), JType::BOOLEAN),
        Some((a, more)) => {
            let mut all = (*a).clone();
            for b in more {
                all = Expr::synth(
                    ExprKind::Binary {
                        op: JBinOp::CondAnd,
                        l: Box::new(all),
                        r: Box::new((*b).clone()),
                    },
                    JType::BOOLEAN,
                );
            }
            negate(all, &|x| floating(cx, x))
        }
    };
    Some(Stmt::Assert { cond, message })
}

/// The throw `thrown` with its message built by statements `built` folded into it, when d8
/// split a `new StringBuilder(..).append(..)` message into a variable: `T v = e;` then
/// `v.append(x);` calls of a `StringBuilder` or `StringBuffer` method returning its own
/// class (which returns `v`), the throw passing `v`, which nothing else names.
fn built_message(cx: &Cx<'_>, g: &Guards<'_>, built: &[Stmt], thrown: &Expr) -> Option<Expr> {
    let (
        Stmt::Declare {
            local: v,
            init: Some(first),
        },
        appends,
    ) = built.split_first()?
    else {
        return None;
    };
    let ExprKind::New {
        args,
        outer: None,
        body: None,
        ..
    } = &walk::strip_casts(thrown).kind
    else {
        return None;
    };
    if !matches!(args.as_slice(), [a] if walk::as_local(a) == Some(*v)) {
        return None;
    }
    if g.named.get(v).copied() != Some(appends.len() + 1) {
        return None;
    }
    let symbols = cx.symbols();
    let mut chain = first.clone();
    for s in appends {
        let Stmt::Expr(call) = s else {
            return None;
        };
        let ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            ..
        } = &call.kind
        else {
            return None;
        };
        let sym = symbols.get_method(*m)?;
        let class = type_desc(symbols, sym.class)?;
        let returns_self = symbols
            .get_proto(sym.proto)
            .is_some_and(|p| p.ret == sym.class);
        if walk::as_local(r) != Some(*v)
            || !matches!(
                class,
                "Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;"
            )
            || method_name(symbols, *m) != Some("append")
            || !returns_self
        {
            return None;
        }
        let mut next = call.clone();
        if let ExprKind::Call { recv: Some(r), .. } = &mut next.kind {
            **r = chain;
        }
        chain = next;
    }
    let mut out = walk::strip_casts(thrown).clone();
    if let ExprKind::New { args, .. } = &mut out.kind {
        *args = vec![chain];
    }
    Some(out)
}

/// Appends the operands of the `&&` chain `e` to `out`; `None` when it nests too deep.
fn conjuncts<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>, depth: usize) -> Option<()> {
    if depth > DEPTH {
        return None;
    }
    if let ExprKind::Binary {
        op: JBinOp::CondAnd,
        l,
        r,
    } = &e.kind
    {
        conjuncts(l, out, depth + 1)?;
        conjuncts(r, out, depth + 1)
    } else {
        out.push(e);
        Some(())
    }
}

/// The message arguments of `new AssertionError(m?)` (none or one), when the constructor it
/// calls is the one javac picks for `assert c : m;` with the printed `m`.
fn assertion_error(cx: &Cx<'_>, e: &Expr) -> Option<Vec<Expr>> {
    let ExprKind::New {
        ctor: Some(x),
        args,
        outer: None,
        body: None,
        ..
    } = &walk::strip_casts(e).kind
    else {
        return None;
    };
    let symbols = cx.symbols();
    let sym = symbols.get_method(*x)?;
    if type_desc(symbols, sym.class)? != "Ljava/lang/AssertionError;"
        || method_name(symbols, *x)? != "<init>"
    {
        return None;
    }
    let desc = symbols.proto_descriptor(sym.proto);
    match args.as_slice() {
        [] => (desc == "()V").then(Vec::new),
        [m] => {
            let picked = match cx.sure_type(m)? {
                JType::Prim(Prim::Boolean) => "(Z)V",
                JType::Prim(Prim::Char) => "(C)V",
                JType::Prim(Prim::Byte | Prim::Short | Prim::Int) => "(I)V",
                JType::Prim(Prim::Long) => "(J)V",
                JType::Prim(Prim::Float) => "(F)V",
                JType::Prim(Prim::Double) => "(D)V",
                JType::Prim(_) => return None,
                _ => "(Ljava/lang/Object;)V",
            };
            (desc == picked).then(|| vec![m.clone()])
        }
        _ => None,
    }
}

/// The labelled block `L: { loop; throw new AssertionError(m); }` whose loop's one `break`
/// of itself is a guard: the labelled loop with the guard an assertion.
fn loop_form(cx: &Cx<'_>, g: &Guards<'_>, s: &Stmt) -> Option<Stmt> {
    let Stmt::Labeled { label, stmt } = s else {
        return None;
    };
    let Stmt::Nested(inner) = &**stmt else {
        return None;
    };
    let [lp, Stmt::Throw(thrown)] = inner.as_slice() else {
        return None;
    };
    let only_breaks = match lp {
        Stmt::While {
            cond, label: None, ..
        }
        | Stmt::DoWhile {
            cond, label: None, ..
        } => {
            matches!(cond.kind, ExprKind::Lit(Literal::Bool(true)))
        }
        Stmt::For {
            cond: None,
            label: None,
            ..
        } => true,
        _ => false,
    };
    if !only_breaks {
        return None;
    }
    let mut lp = lp.clone();
    let (Stmt::While { body, .. } | Stmt::DoWhile { body, .. } | Stmt::For { body, .. }) = &mut lp
    else {
        return None;
    };
    // The loop's own `break`s: exactly one, the last statement of a guard.
    let mut sites = 0usize;
    count_breaks(body, &mut sites, 0)?;
    if sites != 1 {
        return None;
    }
    if !replace_guard(cx, g, body, thrown, 0)? {
        return None;
    }
    Some(Stmt::Labeled {
        label: *label,
        stmt: Box::new(lp),
    })
}

/// Counts the unlabelled `break`s in `stmts` that leave the enclosing loop (not those of
/// nested loops and switches); `None` when the statements nest too deep.
fn count_breaks(stmts: &[Stmt], n: &mut usize, depth: usize) -> Option<()> {
    if depth > DEPTH {
        return None;
    }
    for s in stmts {
        match s {
            Stmt::Break(None) => *n += 1,
            Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::Switch { .. } => {}
            // A `break` out of a `try` or `synchronized` block runs its `finally` (or
            // releases the monitor) before the throw after the loop: an assertion in its
            // place would throw first.
            Stmt::Try { .. } | Stmt::Synchronized { .. } => {
                let mut inner = 0usize;
                for l in s.child_lists() {
                    count_breaks(l, &mut inner, depth + 1)?;
                }
                if inner > 0 {
                    return None;
                }
            }
            _ => {
                for l in s.child_lists() {
                    count_breaks(l, n, depth + 1)?;
                }
            }
        }
    }
    Some(())
}

/// Replaces, in `stmts` (outside nested loops and switches), the guard whose terminal is
/// the loop's `break` with its assertion carrying the message of `thrown`; whether it found
/// one, `None` when the statements nest too deep.
fn replace_guard(
    cx: &Cx<'_>,
    g: &Guards<'_>,
    stmts: &mut [Stmt],
    thrown: &Expr,
    depth: usize,
) -> Option<bool> {
    if depth > DEPTH {
        return None;
    }
    for s in stmts.iter_mut() {
        if let Some(a) = guard(cx, g, s, Terminal::Break(thrown)) {
            *s = a;
            return Some(true);
        }
        match s {
            Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::Switch { .. } => {}
            _ => {
                for l in lists_mut(s) {
                    if replace_guard(cx, g, l, thrown, depth + 1)? {
                        return Some(true);
                    }
                }
            }
        }
    }
    Some(false)
}

/// The statement lists nested directly in `s`, mutably, for statements other than loops,
/// switches, `try` and `synchronized` (whose own `break`s [`count_breaks`] refuses).
fn lists_mut(s: &mut Stmt) -> Vec<&mut [Stmt]> {
    match s {
        Stmt::If { then, else_, .. } => vec![then.as_mut_slice(), else_.as_mut_slice()],
        Stmt::Nested(body) => vec![body.as_mut_slice()],
        Stmt::Labeled { stmt, .. } => vec![std::slice::from_mut(&mut **stmt)],
        _ => Vec::new(),
    }
}

/// Whether comparison operand `x` may be floating: `float`, `double`, a box of either (a
/// comparison unboxes it: the boxing pass took the `doubleValue()` call away), or a type
/// variable or wildcard, whose bound may be one.
fn floating(cx: &Cx<'_>, x: &Expr) -> bool {
    matches!(cx.unboxed(&x.ty), Some(Prim::Float | Prim::Double))
        || matches!(x.ty, JType::TypeVar { .. } | JType::Wildcard(_))
}

/// The negation of condition `e`: integer and reference comparisons flip their operator, a
/// comparison of an operand `float` says may be floating is wrapped in `!(..)` (which keeps
/// NaN's result), `!x` is `x`, and `&&` and `||` follow De Morgan.
fn negate(e: Expr, float: &dyn Fn(&Expr) -> bool) -> Expr {
    let Expr { kind, ty, prov } = e;
    match kind {
        ExprKind::Unary { op: JUnOp::Not, e } if prov.is_none() || e.prov.is_none() => {
            let mut inner = *e;
            inner.prov = inner.prov.or(prov);
            inner
        }
        ExprKind::Lit(Literal::Bool(b)) if prov.is_none() => Expr::lit(Literal::Bool(!b), ty),
        ExprKind::Binary { op, l, r } if op.is_comparison() && !float(&l) && !float(&r) => {
            let flipped = match op {
                JBinOp::Eq => JBinOp::Ne,
                JBinOp::Ne => JBinOp::Eq,
                JBinOp::Lt => JBinOp::Ge,
                JBinOp::Ge => JBinOp::Lt,
                JBinOp::Gt => JBinOp::Le,
                _ => JBinOp::Gt,
            };
            Expr::new(ExprKind::Binary { op: flipped, l, r }, ty, prov)
        }
        ExprKind::Binary {
            op: op @ (JBinOp::CondAnd | JBinOp::CondOr),
            l,
            r,
        } => {
            let op = if op == JBinOp::CondAnd {
                JBinOp::CondOr
            } else {
                JBinOp::CondAnd
            };
            Expr::new(
                ExprKind::Binary {
                    op,
                    l: Box::new(negate(*l, float)),
                    r: Box::new(negate(*r, float)),
                },
                ty,
                prov,
            )
        }
        kind => Expr::synth(
            ExprKind::Unary {
                op: JUnOp::Not,
                e: Box::new(Expr::new(kind, ty, prov)),
            },
            JType::BOOLEAN,
        ),
    }
}

/// Hides each assertion field whose value is its initialiser once no code of the unit
/// reads it and every reference to it lies in the unit; returns whether it hid one.
fn hide_unread(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fields: &BTreeMap<FieldId, (TypeId, Source)>,
) -> bool {
    let mut read: BTreeSet<FieldId> = BTreeSet::new();
    let complete = crate::class::util::for_each_unit_expr(unit, &mut |_, _, e| {
        if let Some((None, f)) = walk::as_field(e) {
            if fields.contains_key(&f) {
                read.insert(f);
            }
        }
    });
    if !complete {
        return false;
    }
    let mut hid = false;
    for c in &mut unit.classes {
        for m in &mut c.members {
            let MemberAst::Field(f) = m else {
                continue;
            };
            if f.hidden.is_some()
                || read.contains(&f.id)
                || fields.get(&f.id).map(|x| x.1) != Some(Source::Init)
                || !facts.all_refs_in_unit(RefKey::Field(f.id))
            {
                continue;
            }
            f.hidden = Some(HiddenReason::new(HideKind::AssertionsDisabled));
            hid = true;
        }
    }
    hid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(n: i32) -> Expr {
        Expr::lit(Literal::Int(n), JType::INT)
    }

    fn local(i: u32) -> Expr {
        Expr::local(dexrs_ast::LocalId(i), JType::INT)
    }

    fn cmp(op: JBinOp, l: Expr, r: Expr) -> Expr {
        Expr::synth(
            ExprKind::Binary {
                op,
                l: Box::new(l),
                r: Box::new(r),
            },
            JType::BOOLEAN,
        )
    }

    /// The operand test of the pass for primitives, and boxes of `Double` named by type 9.
    fn float(x: &Expr) -> bool {
        matches!(x.ty, JType::Prim(Prim::Float | Prim::Double))
            || x.ty.class_id() == Some(TypeId(9))
    }

    #[test]
    fn negation_flips_comparisons_and_follows_de_morgan() {
        let e = negate(cmp(JBinOp::Eq, local(0), int(0)), &float);
        assert!(matches!(e.kind, ExprKind::Binary { op: JBinOp::Ne, .. }));
        let both = cmp(
            JBinOp::CondAnd,
            cmp(JBinOp::Ne, local(0), int(1)),
            cmp(JBinOp::Lt, local(1), int(2)),
        );
        let ExprKind::Binary { op, l, r } = negate(both, &float).kind else {
            panic!("not a binary");
        };
        assert_eq!(op, JBinOp::CondOr);
        assert!(matches!(l.kind, ExprKind::Binary { op: JBinOp::Eq, .. }));
        assert!(matches!(r.kind, ExprKind::Binary { op: JBinOp::Ge, .. }));
        // A floating comparison keeps NaN's answer under `!`.
        let f = Expr::local(dexrs_ast::LocalId(3), JType::FLOAT);
        let e = negate(cmp(JBinOp::Lt, f.clone(), f), &float);
        assert!(matches!(e.kind, ExprKind::Unary { op: JUnOp::Not, .. }));
        // So does a comparison of boxed operands the boxing pass left unboxed implicitly:
        // `!(a > b)` of two `Double`s is true for NaN, `a <= b` false.
        let boxed = Expr::local(dexrs_ast::LocalId(4), JType::class(TypeId(9)));
        let e = negate(cmp(JBinOp::Gt, boxed.clone(), boxed), &float);
        assert!(matches!(e.kind, ExprKind::Unary { op: JUnOp::Not, .. }));
    }

    #[test]
    fn conjuncts_flatten_an_and_chain() {
        let e = cmp(
            JBinOp::CondAnd,
            cmp(JBinOp::CondAnd, local(0), local(1)),
            local(2),
        );
        let mut out = Vec::new();
        conjuncts(&e, &mut out, 0).unwrap();
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn a_break_through_a_try_is_refused() {
        let body = vec![Stmt::Try {
            resources: Vec::new(),
            body: vec![Stmt::Break(None)],
            catches: Vec::new(),
            finally: Some(vec![Stmt::Return(None)]),
        }];
        let mut n = 0;
        assert!(count_breaks(&body, &mut n, 0).is_none());
    }

    #[test]
    fn the_loop_counts_only_its_own_breaks() {
        let inner = Stmt::While {
            cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
            body: vec![Stmt::Break(None)],
            label: None,
        };
        let body = vec![
            inner,
            Stmt::If {
                cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
                then: vec![Stmt::Break(None)],
                else_: Vec::new(),
            },
        ];
        let mut n = 0;
        count_breaks(&body, &mut n, 0).unwrap();
        assert_eq!(n, 1);
    }
}
