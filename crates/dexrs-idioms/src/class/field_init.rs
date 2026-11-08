//! Field initialisers (`docs/DECOMPILE.md` §8): static fields take the leading stores of
//! `<clinit>`; instance fields the shared prefix, after `super(..)`, of every constructor
//! that calls `super(..)`.
//!
//! **Conditions.** Only the first store of a field becomes its initialiser, and the run of
//! folded statements stops at the first statement that cannot be folded, so no statement is
//! ever moved across another (no skipped store exists whose value a folded one could read,
//! and no effect changes order). A store folds when its right-hand side reads only
//! constants, static fields, instance fields of `this` that already have initialisers, and
//! calls, creations and operations over such values; never a parameter, a local, the field
//! itself, or `this` outside a field access (a lambda's own parameters and locals move into
//! the field's local table; an anonymous class that captures variables stays). A final
//! field of a primitive or `String` type does not take a constant expression: it would
//! become a constant variable, which it was not. A store to an enum constant (an `ACC_ENUM`
//! field) stops the run: the enums pass or the class-level fallback declares the constant,
//! and `E A = new E(..)` is no Java. Records keep their instance stores (a
//! record has no instance initialisers). In an interface every `<clinit>` statement must
//! become an initialiser, otherwise `<clinit>` is left whole (and falls back).
//!
//! **Rewrite.** The stores leave their code and become the fields' initialisers. Fields
//! print in the order their initialisers run: the fields this pass gives an initialiser
//! move, in that order, after the last field of their kind (static or instance) that
//! already has one, and `<clinit>` comes after the static ones. A `<clinit>` left empty is
//! hidden.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, Expr, ExprKind, FieldAst, HiddenReason, HideKind, JClassKind, JType, LocalDecl,
    LocalId, LocalRole, MemberAst, MemberKey, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::{FieldId, Prim};

use super::util::{self, Where};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::walk::{self, WALK_DEPTH};

/// The field-initialisers pass.
pub(crate) struct FieldInit;

/// The registered value.
pub(crate) static FIELD_INIT: FieldInit = FieldInit;

impl ClassPass for FieldInit {
    const NAME: &'static str = "field initialisers";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        // One guarded run over every class; a class whose new initialiser or rewritten
        // constructor fails the type check is left alone.
        let w = Where::new(unit);
        let mut scratch = log.scratch();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, fuel| {
            scratch = log.scratch();
            let bad: BTreeSet<usize> = exclude.iter().filter_map(|k| w.class_of(*k)).collect();
            let mut changed = false;
            for ci in 0..unit.classes.len() {
                if bad.contains(&ci) {
                    continue;
                }
                if fuel.consume(16).is_err() {
                    break;
                }
                changed |= statics(unit, facts, ci, fuel, &mut scratch);
                changed |= instances(unit, facts, ci, fuel, &mut scratch);
            }
            changed
        });
        // What a run the guard undid recorded describes code that is gone.
        if !guard.gave_up {
            log.append(scratch);
        }
        for k in &guard.left {
            log.skipped(Self::NAME, *k, "initialiser fails the type check");
        }
        guard.changed
    }
}

/// The fields of class `c` by id: the index the passes look stores up in, so that a class
/// with many fields costs no more per store than one with few.
fn field_index(c: &ClassAst) -> BTreeMap<FieldId, &FieldAst> {
    c.fields().map(|f| (f.id, f)).collect()
}

/// The fuel one statement the passes look at costs: one unit, and one per node.
fn stmt_cost(s: &Stmt) -> u64 {
    walk::node_count(std::slice::from_ref(s)) as u64 + 1
}

/// Folds the leading stores of class `ci`'s `<clinit>`. Each statement looked at is
/// charged to `fuel`; when it runs out the run of folds stops there.
fn statics(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    fuel: &mut Fuel,
    log: &mut Log,
) -> bool {
    let Some(c) = unit.classes.get(ci) else {
        return false;
    };
    let Some(clinit) = c
        .methods()
        .find(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none())
    else {
        return false;
    };
    if !util::has_code(clinit) {
        return false;
    }
    let interface = c.kind.is_interface();
    let fields = field_index(c);
    let initialised = |f: FieldId| fields.get(&f).is_some_and(|x| x.init.is_some());
    let mut folds: Vec<(usize, FieldId)> = Vec::new();
    let mut stored: BTreeSet<FieldId> = BTreeSet::new();
    let mut stop: Option<&'static str> = None;
    for (i, s) in clinit.body.stmts.iter().enumerate() {
        if matches!(s, Stmt::Comment(_)) {
            continue;
        }
        if fuel.consume(stmt_cost(s)).is_err() {
            stop = Some("budget");
            break;
        }
        let Some((t, v)) = walk::as_assignment(s) else {
            stop = Some("statement other than a store");
            break;
        };
        let Some((None, f)) = walk::as_field(t) else {
            stop = Some("store to no static field");
            break;
        };
        let Some(fa) = fields.get(&f).copied() else {
            stop = Some("store to another class's field");
            break;
        };
        if !fa.access.is_static() || fa.hidden.is_some() || fa.init.is_some() || stored.contains(&f)
        {
            stop = Some("not the field's first store");
            break;
        }
        // An enum constant is declared as a constant, by the enums pass or the class-level
        // fallback; `E A = new E(..)` is no Java (JLS §15.9.1).
        if fa.access.is_enum() {
            stop = Some("store to an enum constant");
            break;
        }
        if becomes_constant(facts, fa, v) {
            stop = Some("would make a constant variable");
            break;
        }
        if let Err(why) = rhs_ok(
            v,
            f,
            &|g| initialised(g) || stored.contains(&g),
            false,
            unit,
        ) {
            stop = Some(why);
            break;
        }
        stored.insert(f);
        folds.push((i, f));
    }
    let key = MemberKey::Method(clinit.id);
    if folds.is_empty() {
        if let Some(why) = stop {
            log.skipped(FieldInit::NAME, key, why);
        }
        return false;
    }
    if interface && stop.is_some() {
        log.skipped(
            FieldInit::NAME,
            key,
            "interface static initialiser not all initialisers",
        );
        return false;
    }
    let clinit_id = clinit.id;
    apply_folds(unit, ci, clinit_id, &folds);
    log.fired(FieldInit::NAME, key, "static stores became initialisers");
    true
}

/// Folds the shared prefix of class `ci`'s constructors that call `super(..)`. Each
/// statement looked at is charged to `fuel`, once per constructor compared.
fn instances(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    ci: usize,
    fuel: &mut Fuel,
    log: &mut Log,
) -> bool {
    let Some(c) = unit.classes.get(ci) else {
        return false;
    };
    if c.kind.is_interface() || c.kind == JClassKind::Record || is_record_shaped(facts, c) {
        return false;
    }
    let ctors: Vec<&MethodAst> = util::ctors(c).collect();
    if ctors.is_empty()
        || ctors
            .iter()
            .any(|m| !util::has_code(m) || m.hidden.is_some())
    {
        return false;
    }
    // The constructors that call super(..), each with the index after its call.
    let mut supers: Vec<(&MethodAst, usize)> = Vec::new();
    for m in &ctors {
        let first = m
            .body
            .stmts
            .iter()
            .position(|s| !matches!(s, Stmt::Comment(_)));
        match first.and_then(|i| m.body.stmts.get(i).map(|s| (i, s))) {
            Some((i, Stmt::CtorCall { kind, .. })) => {
                if *kind == dexrs_ast::CtorKind::Super {
                    supers.push((m, i + 1));
                }
            }
            _ => return false,
        }
    }
    let Some(((lead, lead_at), others)) = supers.split_first() else {
        return false;
    };
    let fields = field_index(c);
    let initialised = |f: FieldId| fields.get(&f).is_some_and(|x| x.init.is_some());
    let mut folds: Vec<(usize, FieldId)> = Vec::new();
    let mut stored: BTreeSet<FieldId> = BTreeSet::new();
    let mut stop: Option<&'static str> = None;
    let mut k = 0usize;
    while let Some(s) = lead.body.stmts.get(lead_at + k) {
        let cost = stmt_cost(s).saturating_mul(supers.len() as u64);
        if fuel.consume(cost).is_err() {
            stop = Some("budget");
            break;
        }
        let same = others.iter().all(|(m, at)| {
            m.body
                .stmts
                .get(at + k)
                .is_some_and(|x| util::same_stmt(x, s))
        });
        if !same {
            stop = Some("constructors differ");
            break;
        }
        let Some((t, v)) = walk::as_assignment(s) else {
            stop = Some("statement other than a store");
            break;
        };
        let Some(f) = util::this_field(t) else {
            stop = Some("store to no field of this");
            break;
        };
        let Some(fa) = fields.get(&f).copied() else {
            stop = Some("store to another class's field");
            break;
        };
        if fa.access.is_static() || fa.hidden.is_some() || fa.init.is_some() || stored.contains(&f)
        {
            stop = Some("not the field's first store");
            break;
        }
        if becomes_constant(facts, fa, v) {
            stop = Some("would make a constant variable");
            break;
        }
        if let Err(why) = rhs_ok(v, f, &|g| initialised(g) || stored.contains(&g), true, unit) {
            stop = Some(why);
            break;
        }
        stored.insert(f);
        folds.push((lead_at + k, f));
        k += 1;
    }
    if folds.is_empty() {
        if let Some(why) = stop {
            log.skipped(FieldInit::NAME, MemberKey::Class(c.id), why);
        }
        return false;
    }
    // The other constructors lose the same statements, at their own positions.
    let mut sources: Vec<MethodId> = vec![lead.id];
    sources.extend(others.iter().map(|(m, _)| m.id));
    let offsets: Vec<usize> = std::iter::once(*lead_at)
        .chain(others.iter().map(|(_, at)| *at))
        .collect();
    let n = folds.len();
    let id = c.id;
    apply_instance(unit, ci, &sources, &offsets, n, &folds);
    log.fired(
        FieldInit::NAME,
        MemberKey::Class(id),
        "constructor prefix became initialisers",
    );
    true
}

use dexrs_model::MethodId;

/// Whether class `c` has a record's superclass (`java.lang.Record` or R8's `RecordTag`).
fn is_record_shaped(facts: &UnitFacts<'_>, c: &ClassAst) -> bool {
    facts
        .program
        .class(c.ty)
        .and_then(|d| d.superclass)
        .is_some_and(|s| {
            matches!(
                util::desc(facts, s),
                "Ljava/lang/Record;" | "Lcom/android/tools/r8/RecordTag;"
            )
        })
}

/// Whether giving field `f` the initialiser `v` makes it a constant variable it was not: a
/// final field of a primitive or `String` type with a constant expression.
fn becomes_constant(facts: &UnitFacts<'_>, f: &dexrs_ast::FieldAst, v: &Expr) -> bool {
    if !f.access.is_final() {
        return false;
    }
    let constant_type = match &f.ty {
        JType::Prim(p) => !matches!(p, Prim::Void),
        JType::Class { ty, args, .. } => {
            args.is_empty() && util::lookup_type(facts, "Ljava/lang/String;") == Some(*ty)
        }
        _ => false,
    };
    constant_type && is_constant_expr(v, 0)
}

/// Whether `e` is a constant expression built from literals and operators (JLS §15.29,
/// without names).
fn is_constant_expr(e: &Expr, depth: usize) -> bool {
    if depth > 64 {
        return false;
    }
    match &e.kind {
        ExprKind::Lit(l) => !matches!(l, dexrs_ast::Literal::Null),
        ExprKind::Unary { op, e: x } => !op.is_increment() && is_constant_expr(x, depth + 1),
        ExprKind::Binary { l, r, .. } => {
            is_constant_expr(l, depth + 1) && is_constant_expr(r, depth + 1)
        }
        ExprKind::Cond { c, t, e: x } => {
            is_constant_expr(c, depth + 1)
                && is_constant_expr(t, depth + 1)
                && is_constant_expr(x, depth + 1)
        }
        ExprKind::Cast { e: x, .. } => is_constant_expr(x, depth + 1),
        _ => false,
    }
}

/// Whether `v`, the value stored into `field`, may be its initialiser: see the module
/// documentation. `has_init` says whether a field already has an initialiser; `instance`
/// allows `this.f` reads of such fields.
fn rhs_ok(
    v: &Expr,
    field: FieldId,
    has_init: &dyn Fn(FieldId) -> bool,
    instance: bool,
    unit: &UnitAst,
) -> Result<(), &'static str> {
    let own = lambda_locals(v);
    check(v, field, has_init, instance, unit, &own, 0)
}

fn check(
    e: &Expr,
    field: FieldId,
    has_init: &dyn Fn(FieldId) -> bool,
    instance: bool,
    unit: &UnitAst,
    own: &[LocalId],
    depth: usize,
) -> Result<(), &'static str> {
    if depth > WALK_DEPTH {
        return Err("too deep");
    }
    match &e.kind {
        ExprKind::Local(l) => {
            return if own.contains(l) {
                Ok(())
            } else {
                Err("reads a variable")
            };
        }
        ExprKind::Field { obj, field: f } => {
            if *f == field {
                return Err("reads the field itself");
            }
            if let Some(o) = obj {
                if matches!(o.kind, ExprKind::This) {
                    return if instance && has_init(*f) {
                        Ok(())
                    } else {
                        Err("reads a field without initialiser")
                    };
                }
            }
        }
        ExprKind::This | ExprKind::Super | ExprKind::OuterSuper(_) | ExprKind::OuterThis(_) => {
            return Err("uses this");
        }
        ExprKind::Assign { .. } => return Err("assigns"),
        ExprKind::Unary { op, .. } if op.is_increment() => return Err("assigns"),
        ExprKind::New { body: Some(b), .. } if captures(unit, *b) => {
            return Err("anonymous class captures variables");
        }
        ExprKind::SynthCall { .. } => return Err("calls a synthesised method"),
        k if k.raw_name().is_some() => return Err("raw node"),
        _ => {}
    }
    let mut r = Ok(());
    walk::expr_parts(e, &mut |p| {
        if r.is_err() {
            return;
        }
        r = match p {
            walk::Part::Expr(x) => check(x, field, has_init, instance, unit, own, depth + 1),
            walk::Part::Stmts(list) => {
                // A lambda's block body: its expressions follow the same rules.
                let mut inner = Ok(());
                let w = walk::for_each_stmt(list, &mut |s| {
                    if inner.is_err() {
                        return;
                    }
                    s.for_each_expr(|x| {
                        if inner.is_ok() {
                            inner = check(x, field, has_init, instance, unit, own, depth + 1);
                        }
                    });
                });
                if w.truncated { Err("too deep") } else { inner }
            }
        };
    });
    r
}

/// Whether the anonymous class `id` captures variables of the code creating it.
fn captures(unit: &UnitAst, id: dexrs_model::ClassId) -> bool {
    unit.class(id).is_none_or(|c| {
        c.methods().any(|m| {
            m.body
                .locals
                .iter()
                .any(|d| matches!(d.role, LocalRole::Captured(_)))
        })
    })
}

/// The locals the lambdas inside `v` declare: their parameters and the variables of their
/// block bodies.
fn lambda_locals(v: &Expr) -> Vec<LocalId> {
    let mut out = Vec::new();
    collect_declared(v, &mut out, 0, false);
    out
}

fn collect_declared(e: &Expr, out: &mut Vec<LocalId>, depth: usize, in_lambda: bool) {
    if depth > WALK_DEPTH {
        return;
    }
    if let ExprKind::Lambda { params, .. } = &e.kind {
        out.extend(params.iter().copied());
    }
    let inside = in_lambda || matches!(e.kind, ExprKind::Lambda { .. });
    walk::expr_parts(e, &mut |p| match p {
        walk::Part::Expr(x) => collect_declared(x, out, depth + 1, inside),
        walk::Part::Stmts(list) => {
            walk::for_each_stmt(list, &mut |s| match s {
                Stmt::Declare { local, .. } => out.push(*local),
                Stmt::ForEach { var, .. } => out.push(*var),
                Stmt::Try {
                    resources, catches, ..
                } => {
                    out.extend(resources.iter().map(|r| r.local));
                    out.extend(catches.iter().map(|c| c.param));
                }
                _ => {}
            });
            walk::for_each_expr(list, &mut |x| {
                if let ExprKind::Lambda { params, .. } = &x.kind {
                    out.extend(params.iter().copied());
                }
            });
        }
    });
}

/// Moves `v` (code of a body with table `locals`) into a field initialiser: its lambda
/// locals are copied into a fresh table and renumbered.
fn detach(mut v: Expr, locals: &[LocalDecl]) -> (Expr, Vec<LocalDecl>) {
    let own = lambda_locals(&v);
    if own.is_empty() {
        return (v, Vec::new());
    }
    let mut table = Vec::new();
    let mut map: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    for l in own {
        if map.contains_key(&l) {
            continue;
        }
        let Some(d) = locals.get(l.index()) else {
            continue;
        };
        let Some(n) = LocalId::from_index(table.len()) else {
            break;
        };
        table.push(d.clone());
        map.insert(l, n);
    }
    util::renumber_expr(&mut v, &map, 0);
    (v, table)
}

/// Applies static folds of class `ci`: statement `i` of `<clinit>` (method `src`) stores
/// field `f`, for each `(i, f)` of `folds`.
fn apply_folds(unit: &mut UnitAst, ci: usize, src: MethodId, folds: &[(usize, FieldId)]) {
    let at: BTreeMap<usize, FieldId> = folds.iter().copied().collect();
    let mut values: Vec<(FieldId, Expr, Vec<LocalDecl>)> = Vec::new();
    if let Some(m) = unit.classes.get_mut(ci).and_then(|c| c.method_mut(src)) {
        let locals = m.body.locals.clone();
        let mut kept = Vec::new();
        for (i, s) in std::mem::take(&mut m.body.stmts).into_iter().enumerate() {
            if let Some(f) = at.get(&i) {
                if let Stmt::Expr(Expr {
                    kind: ExprKind::Assign { value, .. },
                    ..
                }) = s
                {
                    let (v, table) = detach(*value, &locals);
                    values.push((*f, v, table));
                }
                continue;
            }
            kept.push(s);
        }
        m.body.stmts = kept;
        if m.body.stmts.iter().all(|s| matches!(s, Stmt::Comment(_)))
            && m.kind == MethodKind::StaticInit
        {
            m.hidden = Some(HiddenReason::new(HideKind::Pass("field initialisers")));
        }
    }
    set_inits(unit, ci, values, true);
}

/// Applies instance folds: the `n` statements after the constructor call of each source
/// constructor (`offsets`) go, the first source's become the initialisers.
fn apply_instance(
    unit: &mut UnitAst,
    ci: usize,
    sources: &[MethodId],
    offsets: &[usize],
    n: usize,
    folds: &[(usize, FieldId)],
) {
    let Some(c) = unit.classes.get_mut(ci) else {
        return;
    };
    // Each source by id: whether it is the first, and where its statements start. One walk
    // over the members finds them all.
    let at: BTreeMap<MethodId, (usize, usize)> = sources
        .iter()
        .zip(offsets)
        .enumerate()
        .map(|(k, (m, at))| (*m, (k, *at)))
        .collect();
    let mut values: Vec<(FieldId, Expr, Vec<LocalDecl>)> = Vec::new();
    for member in &mut c.members {
        let MemberAst::Method(method) = member else {
            continue;
        };
        let Some((k, at)) = at.get(&method.id).copied() else {
            continue;
        };
        let start = at.min(method.body.stmts.len());
        let end = (at + n).min(method.body.stmts.len());
        let removed: Vec<Stmt> = method.body.stmts.drain(start..end).collect();
        if k == 0 {
            for (s, (_, f)) in removed.into_iter().zip(folds) {
                if let Stmt::Expr(Expr {
                    kind: ExprKind::Assign { value, .. },
                    ..
                }) = s
                {
                    let (v, table) = detach(*value, &method.body.locals);
                    values.push((*f, v, table));
                }
            }
        }
    }
    set_inits(unit, ci, values, false);
}

/// Gives the fields their initialisers and moves them, in order, after the last field of
/// their kind that already had one; `<clinit>` follows the static ones. Linear in the
/// members (and logarithmic per field folded).
fn set_inits(
    unit: &mut UnitAst,
    ci: usize,
    values: Vec<(FieldId, Expr, Vec<LocalDecl>)>,
    is_static: bool,
) {
    let Some(c) = unit.classes.get_mut(ci) else {
        return;
    };
    // Each folded field by id: its position in the run, and its initialiser.
    let mut inits: BTreeMap<FieldId, (usize, Expr, Vec<LocalDecl>)> = BTreeMap::new();
    for (pos, (f, v, table)) in values.into_iter().enumerate() {
        inits.entry(f).or_insert((pos, v, table));
    }
    let anchor = c.members.iter().rposition(|m| {
        matches!(m, MemberAst::Field(f) if f.access.is_static() == is_static
            && f.init.is_some()
            && !inits.contains_key(&f.id))
    });
    // Take the folded fields out, with their initialisers, and put them back after the
    // anchor, in order.
    let mut taken: Vec<(usize, MemberAst)> = Vec::new();
    let mut rest: Vec<MemberAst> = Vec::new();
    let mut anchor_new: Option<usize> = None;
    for (i, mut m) in std::mem::take(&mut c.members).into_iter().enumerate() {
        if let MemberAst::Field(f) = &mut m {
            if let Some((pos, v, table)) = inits.remove(&f.id) {
                f.init = Some(v);
                f.locals = table;
                taken.push((pos, m));
                continue;
            }
        }
        if Some(i) == anchor {
            anchor_new = Some(rest.len());
        }
        rest.push(m);
    }
    taken.sort_by_key(|(pos, _)| *pos);
    let insert_at = match anchor_new {
        Some(a) => a + 1,
        None => rest
            .iter()
            .position(|m| matches!(m, MemberAst::Field(f) if f.access.is_static() == is_static))
            .unwrap_or(0),
    };
    let tail = rest.split_off(insert_at.min(rest.len()));
    rest.extend(taken.into_iter().map(|(_, m)| m));
    rest.extend(tail);
    // `static { .. }` after every static field with an initialiser.
    if is_static {
        let last_init = rest.iter().rposition(
            |m| matches!(m, MemberAst::Field(f) if f.access.is_static() && f.init.is_some()),
        );
        let clinit = rest
            .iter()
            .position(|m| matches!(m, MemberAst::Method(x) if x.kind == MethodKind::StaticInit));
        if let (Some(l), Some(k)) = (last_init, clinit) {
            if k < l {
                let m = rest.remove(k);
                rest.insert(l, m);
            }
        }
    }
    c.members = rest;
}
