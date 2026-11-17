//! Interface static initialisers that are not all initialisers (`docs/DECOMPILE.md` §8,
//! field initialisers row): R8 keeps calls whose results it discards between the stores of
//! an interface's `<clinit>`, and Java gives an interface no static block. Each field's
//! initialiser then becomes a call of a synthesised `private static` helper of the
//! interface (Java 9 and later) that runs the statements before that field's store and
//! returns its value; the statements after the last store go into the last helper, after
//! its value is computed:
//!
//! ```text
//! static { A = a(); log(); B = b(); flush(); }
//! // becomes
//! T A = a();
//! U B = dexrs$clinit();
//! private static U dexrs$clinit() { log(); U v = b(); flush(); return v; }
//! ```
//!
//! The initialisers run in the order of the fields, so every statement before a store runs
//! where it ran: after the previous field is assigned and before its own. The statements
//! after the last store are the exception: they now run before the last field is assigned,
//! where they ran after it, so they move only when they can run no code at all (below). A
//! store with no statement before it (and, for the last, none after) keeps a plain
//! initialiser when the rules of the row allow one.
//!
//! **Conditions.** Every statement of `<clinit>` (comments aside) is a first store of a
//! static field the interface declares or joins the group of the next store (the last
//! store's group takes the rest); there is at least one store. As for the static stores of
//! the row, a declaration `T x = e;` directly followed by `F = x;` counts as the store
//! `F = e` when `x` is written once and that is `F`'s only store, and `x` then reads as `F`.
//! The pass proves that nothing in the statements that move into helpers reads (or writes)
//! a field of the interface; that they hold no `return`, no local class and no anonymous
//! class capturing a variable; that every variable is used within one group (a helper has
//! its own variables); and that `<clinit>` raises no checked exception (an initialiser may
//! throw none, JLS §11.2.3). The statements after the last store must moreover run no code
//! but their own ([`runs_no_code`]): no call, creation, invokedynamic, static field access
//! (which may initialise another class, whose initialiser could read the last field before
//! it is assigned), string conversion of an object, `assert`, enhanced `for` or
//! try-with-resources, or `switch` on a reference; anything else could read the last field
//! while it still holds its default value. A value computed in a helper reads no field of
//! the interface that is not initialised before it, nor the field itself; a plain
//! initialiser meets the row's usual rules. Helpers are named `dexrs$clinit`,
//! `dexrs$clinit$2`, .. (names the alias table never assigns), at most [`MAX_HELPERS`] per
//! interface. An annotation type, whose body may declare nothing but its elements and
//! constants, gets none. Otherwise the interface keeps its fallback.
//!
//! The helpers' bodies go through legalise like a method's
//! ([`crate::expr::legalise::rewrites_synth`]): the statements moved out of `<clinit>` get
//! the casts and copies javac needs there (a `null` argument of an overloaded call, ..).
//!
//! **Cost.** Every statement the pass reads is charged to the class passes' fuel, as the
//! static stores are ([`plan`] refuses with `budget` when it runs out), and the reverse index
//! is read once per field ([`only_store`] stops at the second store).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Expr, ExprKind, FieldAst, HiddenReason, HideKind, JBinOp, JType, LocalDecl, LocalId, MemberAst,
    MemberKey, MethodKind, Stmt, SynthMethodAst, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, FieldId, TypeId};

use super::util;
use crate::facts::UnitFacts;
use crate::walk;

/// The name of an interface's first helper; more get a `$N` suffix.
pub(crate) const CLINIT_HELPER: &str = "dexrs$clinit";

/// The most helpers one interface gets.
pub(crate) const MAX_HELPERS: usize = 64;

/// One store of `<clinit>` with the statements that join it.
struct Group {
    /// The statements before the store (after the previous one), by index.
    before: Vec<usize>,
    /// The field stored.
    field: FieldId,
    /// The value stored.
    value: Expr,
    /// The statements after the last store (the last group only), by index.
    after: Vec<usize>,
}

/// What [`plan`] proved: `<clinit>`'s statements as the groups read them (comments left
/// out, each `T x = e; F = x;` pair as the store `F = e`, the later reads of `x` reading `F`),
/// the groups in order (by index into that list) with whether each gets a helper, and the
/// `<clinit>` statements that leave (every one but the comments).
pub(crate) struct Plan {
    work: Vec<Stmt>,
    groups: Vec<(Group, bool)>,
    taken: BTreeSet<usize>,
}

/// Why the pass refuses when the fuel runs out.
pub(crate) const BUDGET: &str = "budget";

/// Whether static field `f`'s store is the only one the program has (a final field too,
/// since bytecode may store one twice in `<clinit>`). The scan of the reverse index stops at
/// the second store.
pub(crate) fn only_store(facts: &UnitFacts<'_>, f: FieldId) -> bool {
    facts
        .program
        .xrefs_to_field(f)
        .iter()
        .filter(|site| site.op.name().starts_with("sput"))
        .take(2)
        .count()
        == 1
}

/// The fuel reading one statement costs: one unit, and one per node.
fn stmt_cost(s: &Stmt) -> u64 {
    walk::node_count(std::slice::from_ref(s)) as u64 + 1
}

/// `<clinit>`'s statements `stmts` as the groups read them, and the indices of those that
/// leave: comments left out; a declaration `T x = e;` directly followed by `F = x;`, with
/// `x` written once and that store the only one `F` has, becomes the store `F = e`, and `x`
/// reads as `F` after it (d8 keeps the value in a register instead of reading the field
/// back; the field holds it for the rest of the initialiser). Each statement read is
/// charged to `fuel`, and whether a field has one store is read from the reverse index once
/// per field. `Err` with the reason when the code is too deep to search or the fuel ran
/// out.
fn normalise(
    facts: &UnitFacts<'_>,
    fields: &BTreeMap<FieldId, &FieldAst>,
    stmts: &[Stmt],
    fuel: &mut Fuel,
) -> Result<(Vec<Stmt>, BTreeSet<usize>), &'static str> {
    const DEEP: &str = "too deep";
    let (writes, _) = super::field_init::local_counts(stmts).ok_or(DEEP)?;
    let idx: Vec<usize> = stmts
        .iter()
        .enumerate()
        .filter(|(_, s)| !matches!(s, Stmt::Comment(_)))
        .map(|(i, _)| i)
        .collect();
    let mut work: Vec<Stmt> = Vec::with_capacity(idx.len());
    let mut alias: BTreeMap<LocalId, Expr> = BTreeMap::new();
    // Per field: whether its store is the only one the program has.
    let mut single: BTreeMap<FieldId, bool> = BTreeMap::new();
    let mut only = |f: FieldId| *single.entry(f).or_insert_with(|| only_store(facts, f));
    let mut at = 0;
    while let Some(&i) = idx.get(at) {
        let stmt = stmts.get(i).ok_or(DEEP)?;
        if fuel.consume(stmt_cost(stmt)).is_err() {
            return Err(BUDGET);
        }
        let pair = match stmt {
            Stmt::Declare {
                local,
                init: Some(init),
            } if writes.get(local) == Some(&1) => idx
                .get(at + 1)
                .and_then(|j| walk::as_assignment(stmts.get(*j)?))
                .filter(|(_, v)| walk::as_local(v) == Some(*local))
                .and_then(|(t, _)| match walk::as_field(t) {
                    Some((None, f)) => Some(f),
                    _ => None,
                })
                .and_then(|f| fields.get(&f).map(|fa| (f, *fa)))
                .filter(|(f, fa)| {
                    fa.access.is_static() && fa.hidden.is_none() && fa.init.is_none() && only(*f)
                })
                .map(|(f, fa)| (*local, f, fa.ty.clone(), init)),
            _ => None,
        };
        if let Some((local, f, ty, init)) = pair {
            let mut value = init.clone();
            if !alias.is_empty() && !util::subst_locals_expr(&mut value, &alias) {
                return Err(DEEP);
            }
            let field = Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: f,
                },
                ty.clone(),
            );
            work.push(Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(field.clone()),
                    op: None,
                    value: Box::new(value),
                },
                ty,
            )));
            alias.insert(local, field);
            at += 2;
            continue;
        }
        let mut one = vec![stmt.clone()];
        if !alias.is_empty() && !util::subst_locals(&mut one, &alias) {
            return Err(DEEP);
        }
        work.extend(one);
        at += 1;
    }
    Ok((work, idx.into_iter().collect()))
}

/// The class a field reference names.
fn field_owner(facts: &UnitFacts<'_>, f: FieldId) -> Option<TypeId> {
    facts
        .program
        .resolve_field_decl(f)
        .map(|(t, _)| t)
        .or_else(|| util::field_class(facts, f))
}

/// Every local `stmts` declare or mention (lambda parameters and the variables of lambda
/// bodies included), and whether the walk saw everything.
fn locals_of(stmts: &[Stmt]) -> (BTreeSet<LocalId>, bool) {
    let mut declared = BTreeSet::new();
    let mut mentioned = BTreeSet::new();
    let w = walk::for_each_node(
        stmts,
        &mut |s| match s {
            Stmt::Declare { local, .. } => {
                declared.insert(*local);
            }
            Stmt::ForEach { var, .. } => {
                declared.insert(*var);
            }
            Stmt::Try {
                resources, catches, ..
            } => {
                declared.extend(resources.iter().map(|r| r.local));
                declared.extend(catches.iter().map(|c| c.param));
            }
            _ => {}
        },
        &mut |e| match &e.kind {
            ExprKind::Local(l) => {
                mentioned.insert(*l);
            }
            ExprKind::Lambda { params, .. } => mentioned.extend(params.iter().copied()),
            _ => {}
        },
    );
    declared.extend(mentioned);
    (declared, !w.truncated)
}

/// The statements of group `g` (before, the value as a statement, after), cloned.
fn group_code(stmts: &[Stmt], g: &Group) -> Vec<Stmt> {
    let mut out: Vec<Stmt> = g
        .before
        .iter()
        .filter_map(|i| stmts.get(*i).cloned())
        .collect();
    out.push(Stmt::Expr(g.value.clone()));
    out.extend(g.after.iter().filter_map(|i| stmts.get(*i).cloned()));
    out
}

/// Why the statements `stmts` cannot move into a helper of interface `iface`, if they cannot.
fn movable(
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    iface: TypeId,
    stmts: &[&Stmt],
) -> Result<(), &'static str> {
    for s in stmts {
        let one = std::slice::from_ref(*s);
        let bad_stmt = walk::find_stmts(one, |x| {
            matches!(
                x,
                Stmt::Return(_) | Stmt::LocalClass(_) | Stmt::CtorCall { .. }
            )
        });
        if !bad_stmt.surely_none() {
            return Err("a statement before a store returns or declares a class");
        }
        let mut why: Option<&'static str> = None;
        let w = walk::for_each_expr(one, &mut |e| match &e.kind {
            ExprKind::Field { field, .. } if field_owner(facts, *field) == Some(iface) => {
                why.get_or_insert("a statement before a store reads a field of the interface");
            }
            ExprKind::This | ExprKind::Super | ExprKind::OuterThis(_) | ExprKind::OuterSuper(_) => {
                why.get_or_insert("a statement before a store uses this");
            }
            ExprKind::New { body: Some(b), .. } if super::field_init::captures(unit, *b) => {
                why.get_or_insert("an anonymous class captures variables");
            }
            _ => {}
        });
        if w.truncated {
            return Err("too deep");
        }
        if let Some(w) = why {
            return Err(w);
        }
    }
    Ok(())
}

/// Why statements `stmts`, which move from after the last store of an interface's
/// `<clinit>` into the last helper and so run before the last field is assigned, could read
/// that field while it still holds its default value, if they could: they run code other
/// than their own. Rejected are calls (an extern or synthesised one too), creations (a
/// constructor, or an anonymous class's), invokedynamic sites and method-handle constants,
/// static field accesses (they may initialise another class), a string conversion of an
/// operand that is neither a primitive, `String` nor `null` (it calls `toString()`), `assert`
/// (javac adds a static field read), enhanced `for` (it calls `iterator()` on an
/// `Iterable`), try-with-resources (`close()`), a `switch` on a reference (`hashCode()`, an
/// enum's switch map class) and raw nodes. Lambda bodies count as code here although a
/// lambda's creation runs none of it.
pub(crate) fn runs_no_code(facts: &UnitFacts<'_>, stmts: &[&Stmt]) -> Result<(), &'static str> {
    const WHY: &str =
        "a statement after the last store may run code before the last field is assigned";
    let string = facts.plan.known().string;
    let plain = |t: &JType| match t {
        JType::Prim(_) | JType::Null => true,
        JType::Class { ty, .. } => Some(*ty) == string,
        _ => false,
    };
    let is_string = |t: &JType| matches!(t, JType::Class { ty, .. } if Some(*ty) == string);
    for s in stmts {
        let bad = std::cell::Cell::new(false);
        let w = walk::for_each_node(
            std::slice::from_ref(*s),
            &mut |x| match x {
                Stmt::Assert { .. } | Stmt::ForEach { .. } => bad.set(true),
                Stmt::Try { resources, .. } if !resources.is_empty() => bad.set(true),
                Stmt::Switch { subject, .. } if !subject.ty.is_primitive() => bad.set(true),
                _ => {}
            },
            &mut |e| match &e.kind {
                ExprKind::Call { .. }
                | ExprKind::SynthCall { .. }
                | ExprKind::ExternCall { .. }
                | ExprKind::New { .. }
                | ExprKind::CallSite { .. }
                | ExprKind::MethodHandleConst(_)
                | ExprKind::MethodTypeConst(_)
                | ExprKind::Field { obj: None, .. }
                | ExprKind::ExternField { .. } => bad.set(true),
                ExprKind::Binary {
                    op: JBinOp::Add,
                    l,
                    r,
                } if is_string(&e.ty) && !(plain(&l.ty) && plain(&r.ty)) => bad.set(true),
                ExprKind::Assign {
                    op: Some(JBinOp::Add),
                    target,
                    value,
                } if is_string(&target.ty) && !plain(&value.ty) => bad.set(true),
                k if k.raw_name().is_some() => bad.set(true),
                _ => {}
            },
        );
        if w.truncated {
            return Err("too deep");
        }
        if bad.get() {
            return Err(WHY);
        }
    }
    Ok(())
}

/// Why `v`, the value of field `field` computed in a helper of interface `iface`, cannot be,
/// if it cannot: it reads the field itself or a field of the interface without initialiser
/// so far (`initialised`), assigns a field of the interface, uses `this`, calls a
/// synthesised method or holds a raw node, or creates an anonymous class capturing a
/// variable.
fn helper_value_ok(
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    iface: TypeId,
    field: FieldId,
    v: &Expr,
    initialised: &dyn Fn(FieldId) -> bool,
) -> Result<(), &'static str> {
    let mut why: Option<&'static str> = None;
    let w = walk::for_each_expr_in(v, &mut |e| match &e.kind {
        ExprKind::Field { field: f, .. } if field_owner(facts, *f) == Some(iface) => {
            if *f == field {
                why.get_or_insert("reads the field itself");
            } else if !initialised(*f) {
                why.get_or_insert("reads a field without initialiser");
            }
        }
        ExprKind::This | ExprKind::Super | ExprKind::OuterThis(_) | ExprKind::OuterSuper(_) => {
            why.get_or_insert("uses this");
        }
        ExprKind::SynthCall { .. } => {
            why.get_or_insert("calls a synthesised method");
        }
        ExprKind::New { body: Some(b), .. } if super::field_init::captures(unit, *b) => {
            why.get_or_insert("anonymous class captures variables");
        }
        k if k.raw_name().is_some() => {
            why.get_or_insert("raw node");
        }
        _ => {}
    });
    if w.truncated {
        return Err("too deep");
    }
    why.map_or(Ok(()), Err)
}

/// Proves the helper form for interface `ci`'s `<clinit>` (`clinit`): the groups, which of
/// them need a helper, or why the interface keeps its fallback ([`BUDGET`] when `fuel` ran
/// out: each statement read is charged to it).
pub(crate) fn plan(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    clinit: &dexrs_ast::MethodAst,
    fuel: &mut Fuel,
) -> Result<Plan, &'static str> {
    let c = unit.classes.get(ci).ok_or("no class")?;
    let iface = c.ty;
    if facts
        .plan
        .throws(clinit.id)
        .is_some_and(|t| !t.raised.is_empty() || !t.undeclarable.is_empty())
    {
        return Err("interface static initialiser raises a checked exception");
    }
    let fields: BTreeMap<FieldId, &FieldAst> = c.fields().map(|f| (f.id, f)).collect();
    let (work, taken) = normalise(facts, &fields, &clinit.body.stmts, fuel)?;
    let stmts = &work;
    let mut groups: Vec<Group> = Vec::new();
    let mut pending: Vec<usize> = Vec::new();
    let mut stored: BTreeSet<FieldId> = BTreeSet::new();
    for (i, s) in stmts.iter().enumerate() {
        let store = walk::as_assignment(s).and_then(|(t, v)| match walk::as_field(t) {
            Some((None, f)) => fields
                .get(&f)
                .filter(|fa| {
                    fa.access.is_static()
                        && !fa.access.is_enum()
                        && fa.hidden.is_none()
                        && fa.init.is_none()
                        && !stored.contains(&f)
                })
                .map(|_| (f, v)),
            _ => None,
        });
        match store {
            Some((f, v)) => {
                stored.insert(f);
                groups.push(Group {
                    before: std::mem::take(&mut pending),
                    field: f,
                    value: v.clone(),
                    after: Vec::new(),
                });
            }
            None => pending.push(i),
        }
    }
    let last = groups
        .last_mut()
        .ok_or("interface static initialiser stores no field")?;
    // The statements after the last store run before the last field is assigned in its
    // helper, where they ran after it: only when they can run no code that reads it.
    let after: Vec<&Stmt> = pending.iter().filter_map(|i| stmts.get(*i)).collect();
    runs_no_code(facts, &after)?;
    last.after = pending;
    // Every variable within one group.
    let mut owner: BTreeMap<LocalId, usize> = BTreeMap::new();
    for (k, g) in groups.iter().enumerate() {
        let (ls, complete) = locals_of(&group_code(stmts, g));
        if !complete {
            return Err("too deep");
        }
        for l in ls {
            if owner.insert(l, k).is_some_and(|o| o != k) {
                return Err("a variable spans two fields' initialisers");
            }
        }
    }
    let mut out: Vec<(Group, bool)> = Vec::with_capacity(groups.len());
    let mut done: BTreeSet<FieldId> = BTreeSet::new();
    let mut helpers = 0usize;
    for g in groups {
        let fa = fields.get(&g.field).copied().ok_or("no field")?;
        let initialised =
            |f: FieldId| done.contains(&f) || fields.get(&f).is_some_and(|x| x.init.is_some());
        let plain = g.before.is_empty()
            && g.after.is_empty()
            && !super::field_init::becomes_constant(facts, fa, &g.value)
            && super::field_init::rhs_ok(&g.value, g.field, &initialised, false, unit).is_ok();
        if !plain {
            let moved: Vec<&Stmt> = g
                .before
                .iter()
                .chain(&g.after)
                .filter_map(|i| stmts.get(*i))
                .collect();
            movable(facts, unit, iface, &moved)?;
            helper_value_ok(facts, unit, iface, g.field, &g.value, &initialised)?;
            helpers += 1;
            if helpers > MAX_HELPERS {
                return Err("more helpers than an interface may get");
            }
        }
        done.insert(g.field);
        out.push((g, !plain));
    }
    Ok(Plan {
        work,
        groups: out,
        taken,
    })
}

/// Whether `name` is one [`helper_name`] gives: `dexrs$clinit`, or `dexrs$clinit$<digits>`
/// (finish's `dexrs$clinitFailed` is not).
pub(crate) fn is_helper_name(name: &str) -> bool {
    name == CLINIT_HELPER
        || name
            .strip_prefix(CLINIT_HELPER)
            .and_then(|r| r.strip_prefix('$'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The name of the `k`-th helper (from 1) of a class: `dexrs$clinit`, `dexrs$clinit$2`, ..
fn helper_name(k: usize) -> String {
    if k == 1 {
        CLINIT_HELPER.to_owned()
    } else {
        format!("{CLINIT_HELPER}${k}")
    }
}

/// Applies `plan` to interface `ci` whose `<clinit>` is `src`: the fields' initialisers, the
/// helpers, and `<clinit>` emptied and hidden. Returns the initialisers for
/// `field_init::set_inits`, or `None` (nothing changed) when the helpers cannot be named or
/// their code cannot be renumbered.
pub(crate) fn apply(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    src: dexrs_model::MethodId,
    plan: Plan,
) -> Option<Vec<(FieldId, Expr, Vec<LocalDecl>)>> {
    let c = unit.classes.get(ci)?;
    let iface = c.ty;
    let m = c.method(src)?;
    let stmts = &plan.work;
    let locals = &m.body.locals;
    let fields: BTreeMap<FieldId, &FieldAst> = c.fields().map(|f| (f.id, f)).collect();
    // Free helper names, in order.
    let mut names = (1..=MAX_HELPERS)
        .map(helper_name)
        .filter(|n| c.synth_method(n).is_none() && !util::declares_method_named(facts, c, n));
    let mut values: Vec<(FieldId, Expr, Vec<LocalDecl>)> = Vec::new();
    let mut helpers: Vec<SynthMethodAst> = Vec::new();
    for (g, helper) in plan.groups {
        let fa = fields.get(&g.field)?;
        if !helper {
            let (v, table) = super::field_init::detach(g.value, locals, src);
            values.push((g.field, v, table));
            continue;
        }
        let name = names.next()?;
        let mut h = SynthMethodAst::new(
            name.clone().into(),
            MemberKey::Method(src),
            AccessFlags(AccessFlags::PRIVATE.0 | AccessFlags::STATIC.0),
            fa.ty.clone(),
        );
        let (used, complete) = locals_of(&group_code(stmts, &g));
        if !complete {
            return None;
        }
        let mut before: Vec<Stmt> = g
            .before
            .iter()
            .filter_map(|i| stmts.get(*i).cloned())
            .collect();
        let mut after: Vec<Stmt> = g
            .after
            .iter()
            .filter_map(|i| stmts.get(*i).cloned())
            .collect();
        let mut value = g.value;
        let mut map: BTreeMap<LocalId, LocalId> = BTreeMap::new();
        for l in used {
            let mut d = locals.get(l.index())?.clone();
            d.values.clear();
            map.insert(l, h.body.add_local(d)?);
        }
        if !util::renumber(&mut before, &map, 0)
            || !util::renumber(&mut after, &map, 0)
            || !util::renumber_expr(&mut value, &map, 0)
        {
            return None;
        }
        let mut body = before;
        if after.is_empty() {
            body.push(Stmt::Return(Some(value)));
        } else {
            let v = h.body.add_local(LocalDecl::var(fa.ty.clone()))?;
            body.push(Stmt::Declare {
                local: v,
                init: Some(value),
            });
            body.extend(after);
            body.push(Stmt::Return(Some(Expr::local(v, fa.ty.clone()))));
        }
        h.body.stmts = body;
        values.push((
            g.field,
            Expr::synth(
                ExprKind::SynthCall {
                    class: iface,
                    name: name.into(),
                    recv: None,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                fa.ty.clone(),
            ),
            Vec::new(),
        ));
        helpers.push(h);
    }
    let c = unit.classes.get_mut(ci)?;
    if let Some(m) = c.method_mut(src) {
        let kept: Vec<Stmt> = std::mem::take(&mut m.body.stmts)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !plan.taken.contains(i))
            .map(|(_, s)| s)
            .collect();
        m.body.stmts = kept;
        if m.kind == MethodKind::StaticInit {
            m.hidden = Some(HiddenReason::new(HideKind::Pass("field initialisers")));
        }
    }
    c.members.extend(helpers.into_iter().map(MemberAst::Synth));
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::{helper_name, is_helper_name};

    #[test]
    fn helpers_are_numbered_from_the_second() {
        assert_eq!(helper_name(1), "dexrs$clinit");
        assert_eq!(helper_name(2), "dexrs$clinit$2");
        assert_eq!(helper_name(64), "dexrs$clinit$64");
    }

    #[test]
    fn helper_names_are_recognised_and_finishs_fallback_is_not() {
        for k in [1, 2, 64] {
            assert!(is_helper_name(&helper_name(k)), "{k}");
        }
        for other in [
            "dexrs$clinitFailed",
            "dexrs$clinit$",
            "dexrs$clinit$x",
            "dexrs$clinit$+2",
            "dexrs$clinit2",
            "dexrs$arg",
        ] {
            assert!(!is_helper_name(other), "{other}");
        }
    }
}
