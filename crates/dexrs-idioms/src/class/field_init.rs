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
//! record has no instance initialisers). A static store whose right-hand side calls a method
//! or constructor declaring a checked exception `<clinit>` raises (equal, a subtype or a
//! supertype of one the plan lists for it) stays in the static block, which legalise wraps
//! (an initialiser cannot be, JLS §11.2.3). In an interface every `<clinit>` statement must
//! become an initialiser; when one cannot, each field's initialiser calls a synthesised
//! helper that runs the statements before its store ([`super::iface_init`], which states its
//! conditions), and otherwise `<clinit>` is left whole (and falls back).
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
    ClassAst, Expr, ExprKind, FieldAst, HiddenReason, HideKind, JClassKind, JType, JavaFold,
    LocalDecl, LocalId, LocalRole, MemberAst, MemberKey, MethodAst, MethodKind, Stmt, UnitAst,
};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{FieldId, MethodId, Prim, Program, Subtype, TypeId};

use super::util::{self, Where};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::walk::{self, WALK_DEPTH};

/// The field-initialisers pass.
pub(crate) struct FieldInit;

/// The registered value.
pub(crate) static FIELD_INIT: FieldInit = FieldInit;

/// Fast read-only pre-check for [`FieldInit`]: whether class `c` has any `<clinit>` or
/// `super(..)` constructor whose first statement could fold into a field initialiser (or an
/// interface `<clinit>` that could become helpers). Returns `false` only when neither
/// [`statics`] nor [`instances`] can mutate `c`, avoiding a full-unit `UnitAst::clone` inside
/// [`util::guarded`].
fn class_may_fold(c: &ClassAst) -> bool {
    let mut has_uninit_static = false;
    let mut has_uninit_inst = false;
    for f in c.fields() {
        if f.hidden.is_none() && f.init.is_none() {
            if f.access.is_static() {
                if !f.access.is_enum() {
                    has_uninit_static = true;
                }
            } else {
                has_uninit_inst = true;
            }
        }
    }
    if let Some(clinit) = c
        .methods()
        .find(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none() && util::has_code(m))
    {
        if c.kind.is_interface() {
            return true;
        }
        if has_uninit_static {
            let stmts = &clinit.body.stmts;
            let first = stmts
                .iter()
                .enumerate()
                .find(|(_, s)| !matches!(s, Stmt::Comment(_)));
            match first {
                None => return true,
                Some((i, s)) => {
                    let target = if let Stmt::Declare {
                        local: x,
                        init: Some(_),
                    } = s
                    {
                        stmts
                            .iter()
                            .skip(i + 1)
                            .find(|n| !matches!(n, Stmt::Comment(_)))
                            .and_then(walk::as_assignment)
                            .filter(|(_, nv)| walk::as_local(nv) == Some(*x))
                            .map(|(t, _)| t)
                    } else {
                        walk::as_assignment(s).map(|(t, _)| t)
                    };
                    if let Some((None, fid)) = target.and_then(walk::as_field) {
                        if c.fields().any(|f| {
                            f.id == fid
                                && f.access.is_static()
                                && f.hidden.is_none()
                                && f.init.is_none()
                                && !f.access.is_enum()
                        }) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    if has_uninit_inst && !c.kind.is_interface() && c.kind != JClassKind::Record {
        let mut lead_super: Option<(&MethodAst, usize)> = None;
        let mut all_ok = true;
        for m in util::ctors(c) {
            if !util::has_code(m) || m.hidden.is_some() {
                all_ok = false;
                break;
            }
            let first = m
                .body
                .stmts
                .iter()
                .position(|s| !matches!(s, Stmt::Comment(_)));
            if let Some((i, Stmt::CtorCall { kind, .. })) =
                first.and_then(|i| m.body.stmts.get(i).map(|s| (i, s)))
            {
                if *kind == dexrs_ast::CtorKind::Super && lead_super.is_none() {
                    lead_super = Some((m, i + 1));
                }
            } else {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            if let Some((lead, at)) = lead_super {
                if let Some((t, _)) = lead.body.stmts.get(at).and_then(walk::as_assignment) {
                    if let Some(fid) = util::this_field(t) {
                        if c.fields().any(|f| {
                            f.id == fid
                                && !f.access.is_static()
                                && f.hidden.is_none()
                                && f.init.is_none()
                        }) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

impl ClassPass for FieldInit {
    const NAME: &'static str = "field initialisers";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        if !unit.classes.iter().any(class_may_fold) {
            let _ = fuel.consume(util::unit_size(unit));
            return false;
        }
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
    // The checked exceptions `<clinit>` raises, all undeclarable.
    let raised: &[TypeId] = facts
        .plan
        .throws(clinit.id)
        .map_or(&[], |t| &t.undeclarable);
    // How often each local is written (declared with a value or assigned) and read in the
    // whole `<clinit>`: a local written once by `T x = e;` right before `F = x;` holds F's
    // value wherever it is read.
    let Some((writes, reads)) = local_counts(&clinit.body.stmts) else {
        log.skipped(FieldInit::NAME, MemberKey::Method(clinit.id), "too deep");
        return false;
    };
    let stmts = &clinit.body.stmts;
    let mut folds: Vec<Fold> = Vec::new();
    let mut stored: BTreeSet<FieldId> = BTreeSet::new();
    // Locals that hold the value of a static field stored before, read as that field.
    let mut alias: BTreeMap<LocalId, Expr> = BTreeMap::new();
    let mut stop: Option<&'static str> = None;
    let mut skip_to = 0usize;
    for (i, s) in stmts.iter().enumerate() {
        if i < skip_to || matches!(s, Stmt::Comment(_)) {
            continue;
        }
        if fuel.consume(stmt_cost(s)).is_err() {
            stop = Some("budget");
            break;
        }
        // `T x = e; F = x;`: the store of e into F, after which x reads as F.
        let (store_at, t, v, via) = if let Stmt::Declare {
            local: x,
            init: Some(e),
        } = s
        {
            let next = stmts
                .iter()
                .enumerate()
                .skip(i + 1)
                .find(|(_, n)| !matches!(n, Stmt::Comment(_)));
            let Some((j, (t, nv))) = next.and_then(|(j, n)| walk::as_assignment(n).map(|a| (j, a)))
            else {
                stop = Some("statement other than a store");
                break;
            };
            if walk::as_local(nv) != Some(*x) || writes.get(x) != Some(&1) {
                stop = Some("statement other than a store");
                break;
            }
            (j, t, e, Some(*x))
        } else {
            let Some((t, v)) = walk::as_assignment(s) else {
                stop = Some("statement other than a store");
                break;
            };
            (i, t, v, None)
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
        // Reads of locals that hold a field's value become reads of the field.
        let mut v = v.clone();
        if !alias.is_empty() && !util::subst_locals_expr(&mut v, &alias) {
            stop = Some("too deep");
            break;
        }
        if becomes_constant(facts, fa, &v) {
            stop = Some("would make a constant variable");
            break;
        }
        if let Err(why) = rhs_ok(
            &v,
            f,
            &|g| initialised(g) || stored.contains(&g),
            false,
            unit,
        ) {
            stop = Some(why);
            break;
        }
        if declares_raised(facts, &v, raised) {
            stop = Some("calls a method declaring an exception the static initialiser raises");
            break;
        }
        if let Some(x) = via {
            // x keeps F's value for the rest of `<clinit>` only when nothing writes F again:
            // this is the only store into it the program has (a final field too, since
            // bytecode may store one twice in `<clinit>`). Otherwise the pair folds only
            // when nothing else reads x.
            if super::iface_init::only_store(facts, f) {
                alias.insert(
                    x,
                    Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: f,
                        },
                        fa.ty.clone(),
                    ),
                );
            } else if reads.get(&x).copied().unwrap_or(0) > 1 {
                stop = Some("reads a variable");
                break;
            }
        }
        stored.insert(f);
        folds.push(Fold {
            stmts: if store_at == i {
                vec![i]
            } else {
                vec![i, store_at]
            },
            field: f,
            value: v,
        });
        skip_to = store_at + 1;
    }
    let key = MemberKey::Method(clinit.id);
    if folds.is_empty() {
        if interface && stop.is_some_and(|w| w != "budget") {
            return iface_helpers(unit, facts, ci, fuel, log);
        }
        if let Some(why) = stop {
            log.skipped(FieldInit::NAME, key, why);
        }
        return false;
    }
    if interface && stop.is_some() {
        // Not all initialisers: each field's initialiser through a helper, or the fallback
        // (not when the fuel ran out).
        if stop == Some("budget") {
            log.skipped(FieldInit::NAME, key, "budget");
            return false;
        }
        return iface_helpers(unit, facts, ci, fuel, log);
    }
    let clinit_id = clinit.id;
    apply_folds(unit, ci, clinit_id, folds, &alias);
    log.fired(FieldInit::NAME, key, "static stores became initialisers");
    true
}

/// The interface `ci`, whose `<clinit>` is not all initialisers: every field's initialiser
/// through a synthesised helper where statements run before its store
/// ([`super::iface_init`]), or the fallback. The statements it reads are charged to `fuel`.
fn iface_helpers(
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
    let key = MemberKey::Method(clinit.id);
    let src = clinit.id;
    // An annotation type declares nothing but its elements and constants: no helper.
    if c.kind != JClassKind::Interface {
        log.skipped(
            FieldInit::NAME,
            key,
            "interface static initialiser not all initialisers",
        );
        log.skipped(FieldInit::NAME, key, "an annotation type takes no helper");
        return false;
    }
    let plan = match super::iface_init::plan(unit, facts, ci, clinit, fuel) {
        Ok(p) => p,
        Err(super::iface_init::BUDGET) => {
            log.skipped(FieldInit::NAME, key, super::iface_init::BUDGET);
            return false;
        }
        Err(why) => {
            log.skipped(
                FieldInit::NAME,
                key,
                "interface static initialiser not all initialisers",
            );
            log.skipped(FieldInit::NAME, key, why);
            return false;
        }
    };
    let Some(values) = super::iface_init::apply(unit, facts, ci, src, plan) else {
        log.skipped(FieldInit::NAME, key, "helpers cannot be named");
        return false;
    };
    let folded: Vec<FieldId> = values.iter().map(|(f, _, _)| *f).collect();
    set_inits(unit, ci, values, true);
    if let Some(c) = unit.classes.get_mut(ci) {
        for field in folded {
            c.folds.push(JavaFold::FieldInit {
                field,
                into: vec![src],
            });
        }
    }
    log.fired(
        FieldInit::NAME,
        key,
        "interface static initialiser became initialisers through helpers",
    );
    true
}

/// One `<clinit>` store that becomes an initialiser: the statements it takes (the store,
/// and the declaration of the local it stores), the field and its initialiser.
struct Fold {
    stmts: Vec<usize>,
    field: FieldId,
    value: Expr,
}

/// How often each local of `stmts` is written (declared with a value, assigned, or
/// incremented) and read; `None` when the walk could not see everything.
#[allow(
    clippy::type_complexity,
    reason = "two counts per local, returned together from one walk"
)]
pub(super) fn local_counts(
    stmts: &[Stmt],
) -> Option<(BTreeMap<LocalId, usize>, BTreeMap<LocalId, usize>)> {
    let mut declared: BTreeMap<LocalId, usize> = BTreeMap::new();
    let mut writes: BTreeMap<LocalId, usize> = BTreeMap::new();
    let mut targets: BTreeMap<LocalId, usize> = BTreeMap::new();
    let mut reads: BTreeMap<LocalId, usize> = BTreeMap::new();
    let w = walk::for_each_node(
        stmts,
        &mut |s| {
            if let Stmt::Declare {
                local,
                init: Some(_),
            } = s
            {
                *declared.entry(*local).or_default() += 1;
            }
        },
        &mut |e| match &e.kind {
            ExprKind::Assign { target, .. } => {
                if let Some(l) = walk::as_local(target) {
                    *writes.entry(l).or_default() += 1;
                    // The walk visits the target as a local too: not a read.
                    *targets.entry(l).or_default() += 1;
                }
            }
            ExprKind::Unary { op, e: t } if op.is_increment() => {
                if let Some(l) = walk::as_local(t) {
                    *writes.entry(l).or_default() += 1;
                }
            }
            ExprKind::Local(l) => *reads.entry(*l).or_default() += 1,
            _ => {}
        },
    );
    for (l, n) in declared {
        *writes.entry(l).or_default() += n;
    }
    for (l, n) in targets {
        if let Some(r) = reads.get_mut(&l) {
            *r = r.saturating_sub(n);
        }
    }
    (!w.truncated).then_some((writes, reads))
}

/// The declaration a call of `m`, invoked as `kind`, resolves to in the program (`m` itself
/// when it does not): what the plan's tables know a method by, where a call may name it
/// through a subclass.
#[must_use]
pub fn declaration_of(program: &Program<'_>, m: MethodId, kind: InvokeKind) -> MethodId {
    program
        .resolve_method_def(m, kind)
        .and_then(|(c, i)| Some(program.get_class_by_id(c)?.methods.get(i)?.id))
        .unwrap_or(m)
}

/// Whether `v` calls a method or creates through a constructor that declares a checked
/// exception related to one of `raised` (equal, a subtype or a supertype, as finish tests
/// it): the `throws` the plan prints for a program method, the declaration's otherwise; for
/// an extern call (`docs/DEOBF.md` §2.2), the declaration JVM method resolution finds in the
/// class set (an extern whose declaration is not found counts as declaring one). A walk too
/// deep to finish counts as one.
fn declares_raised(facts: &UnitFacts<'_>, v: &Expr, raised: &[TypeId]) -> bool {
    if raised.is_empty() {
        return false;
    }
    let p = facts.program;
    let related = |declared: &[TypeId]| {
        declared.iter().any(|&d| {
            raised.iter().any(|&e| {
                e == d || p.is_subtype(e, d) == Subtype::Yes || p.is_subtype(d, e) == Subtype::Yes
            })
        })
    };
    let declares = |m: MethodId, kind: InvokeKind| {
        let m = declaration_of(p, m, kind);
        let declared: Vec<TypeId> = match facts.plan.throws(m) {
            Some(t) => t.printed.to_vec(),
            None => p
                .method_decl(m)
                .map(|d| d.throws.to_vec())
                .unwrap_or_default(),
        };
        related(&declared)
    };
    let mut hit = false;
    let w = walk::for_each_expr_in(v, &mut |e| match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            kind,
            ..
        } => hit |= declares(*m, *kind),
        ExprKind::New { ctor: Some(m), .. } => hit |= declares(*m, InvokeKind::Direct),
        ExprKind::ExternCall {
            class,
            name,
            descriptor,
            ..
        } => {
            hit |= dexrs_types::resolve_framework_method(p, *class, name, descriptor)
                .is_none_or(|(_, d)| related(&d.throws));
        }
        _ => {}
    });
    hit || w.truncated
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
    // A superclass constructor the program runs on the class directly runs none of its
    // stores; the constructor printed for it would run the initialisers.
    if !facts.plan.passed_ctors(c.id).is_empty() {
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
pub(super) fn becomes_constant(facts: &UnitFacts<'_>, f: &dexrs_ast::FieldAst, v: &Expr) -> bool {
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
/// allows `this.f` reads of such fields. Linear in the nodes of `v`, lambda bodies included
/// (each node is visited once), which the callers charge with the statement that holds it.
pub(super) fn rhs_ok(
    v: &Expr,
    field: FieldId,
    has_init: &dyn Fn(FieldId) -> bool,
    instance: bool,
    unit: &UnitAst,
) -> Result<(), &'static str> {
    rhs_check(v, field, has_init, instance, unit).0
}

/// [`rhs_ok`], and the number of expressions and statements it visited.
fn rhs_check(
    v: &Expr,
    field: FieldId,
    has_init: &dyn Fn(FieldId) -> bool,
    instance: bool,
    unit: &UnitAst,
) -> (Result<(), &'static str>, usize) {
    let mut c = RhsCheck {
        field,
        has_init,
        instance,
        unit,
        own: lambda_locals(v).into_iter().collect(),
        visited: 0,
    };
    let r = c.expr(v, 0);
    (r, c.visited)
}

/// The walk of [`rhs_ok`]: the value's expressions, and the statements of the block
/// lambdas inside it, each visited once.
struct RhsCheck<'u> {
    field: FieldId,
    has_init: &'u dyn Fn(FieldId) -> bool,
    instance: bool,
    unit: &'u UnitAst,
    /// The locals the value's lambdas declare.
    own: BTreeSet<LocalId>,
    /// The expressions and statements visited.
    visited: usize,
}

impl RhsCheck<'_> {
    /// Checks expression `e` and everything inside it, block lambda bodies included.
    fn expr(&mut self, e: &Expr, depth: usize) -> Result<(), &'static str> {
        if depth > WALK_DEPTH {
            return Err("too deep");
        }
        self.visited = self.visited.saturating_add(1);
        match &e.kind {
            ExprKind::Local(l) => {
                return if self.own.contains(l) {
                    Ok(())
                } else {
                    Err("reads a variable")
                };
            }
            ExprKind::Field { obj, field: f } => {
                if *f == self.field {
                    return Err("reads the field itself");
                }
                if let Some(o) = obj {
                    if matches!(o.kind, ExprKind::This) {
                        return if self.instance && (self.has_init)(*f) {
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
            ExprKind::New { body: Some(b), .. } if captures(self.unit, *b) => {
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
                walk::Part::Expr(x) => self.expr(x, depth + 1),
                // A lambda's block body: its expressions follow the same rules.
                walk::Part::Stmts(list) => self.stmts(list, depth + 1),
            };
        });
        r
    }

    /// Checks the statements of a block lambda's body: each statement's own expressions
    /// (whose block lambdas [`expr`](Self::expr) enters), then its nested statement lists,
    /// so that no statement or expression is visited twice.
    fn stmts(&mut self, list: &[Stmt], depth: usize) -> Result<(), &'static str> {
        if depth > WALK_DEPTH {
            return Err("too deep");
        }
        for s in list {
            self.visited = self.visited.saturating_add(1);
            let mut r = Ok(());
            s.for_each_expr(|x| {
                if r.is_ok() {
                    r = self.expr(x, depth + 1);
                }
            });
            r?;
            for nested in s.child_lists() {
                self.stmts(nested, depth + 1)?;
            }
        }
        Ok(())
    }
}

/// Whether the anonymous class `id` captures variables of the code creating it.
pub(super) fn captures(unit: &UnitAst, id: dexrs_model::ClassId) -> bool {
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

/// Moves `v` (code of method `origin`'s body, with table `locals`) into a field
/// initialiser: its lambda locals are copied into a fresh table and renumbered, each with
/// [`LocalDecl::origin`] set to `origin` unless it has one already (a lambda inlined into
/// `origin` brought it from its implementation method), so that finish asks the local name
/// provider about it with the IR its values index (`docs/PLUGINS.md` §4.3).
pub(super) fn detach(
    mut v: Expr,
    locals: &[LocalDecl],
    origin: MethodId,
) -> (Expr, Vec<LocalDecl>) {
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
        let mut d = d.clone();
        d.origin.get_or_insert(origin);
        table.push(d);
        map.insert(l, n);
    }
    util::renumber_expr(&mut v, &map, 0);
    (v, table)
}

/// Applies static folds of class `ci`: statement `i` of `<clinit>` (method `src`) stores
/// field `f`, for each `(i, f)` of `folds`.
fn apply_folds(
    unit: &mut UnitAst,
    ci: usize,
    src: MethodId,
    folds: Vec<Fold>,
    alias: &BTreeMap<LocalId, Expr>,
) {
    let taken: BTreeSet<usize> = folds.iter().flat_map(|f| f.stmts.iter().copied()).collect();
    let mut values: Vec<(FieldId, Expr, Vec<LocalDecl>)> = Vec::new();
    if let Some(m) = unit.classes.get_mut(ci).and_then(|c| c.method_mut(src)) {
        let locals = m.body.locals.clone();
        for f in folds {
            let (v, table) = detach(f.value, &locals, src);
            values.push((f.field, v, table));
        }
        let mut kept = Vec::new();
        for (i, s) in std::mem::take(&mut m.body.stmts).into_iter().enumerate() {
            if !taken.contains(&i) {
                kept.push(s);
            }
        }
        // The locals whose declarations left read the fields that hold their values.
        util::subst_locals(&mut kept, alias);
        m.body.stmts = kept;
        if m.body.stmts.iter().all(|s| matches!(s, Stmt::Comment(_)))
            && m.kind == MethodKind::StaticInit
        {
            m.hidden = Some(HiddenReason::new(HideKind::Pass("field initialisers")));
        }
    }
    let folded: Vec<FieldId> = values.iter().map(|(f, _, _)| *f).collect();
    set_inits(unit, ci, values, true);
    if let Some(c) = unit.classes.get_mut(ci) {
        for field in folded {
            c.folds.push(JavaFold::FieldInit {
                field,
                into: vec![src],
            });
        }
    }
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
                    let (v, table) = detach(*value, &method.body.locals, method.id);
                    values.push((*f, v, table));
                }
            }
        }
    }
    set_inits(unit, ci, values, false);
    if let Some(c) = unit.classes.get_mut(ci) {
        for &(_, field) in folds {
            c.folds.push(JavaFold::FieldInit {
                field,
                into: sources.to_vec(),
            });
        }
    }
}

/// Gives the fields their initialisers and moves them, in order, after the last field of
/// their kind that already had one; `<clinit>` follows the static ones. Linear in the
/// members (and logarithmic per field folded).
pub(super) fn set_inits(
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

#[cfg(test)]
mod tests {
    use dexrs_ast::{Expr, ExprKind, JType, LambdaBody, LocalId, Stmt, UnitAst};
    use dexrs_model::{ClassId, FieldId, TypeId};

    use super::rhs_check;

    /// `() -> { Runnable r<k> = <the lambda one level down>; r<k>; r<k>; }`, `k` levels of
    /// block lambdas, each declaring a variable it reads twice (javac and d8's shape of
    /// nested `Runnable`s), and the number of expressions and statements in it.
    fn nested(k: u32) -> (Expr, usize) {
        let runnable = JType::class(TypeId(1));
        let lambda = |stmts: Vec<Stmt>| {
            Expr::synth(
                ExprKind::Lambda {
                    params: Vec::new(),
                    typed_params: false,
                    body: LambdaBody::Block(stmts),
                    origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
                },
                runnable.clone(),
            )
        };
        let mut e = lambda(Vec::new());
        let mut nodes = 1;
        for level in 0..k {
            let l = LocalId(level);
            e = lambda(vec![
                Stmt::Declare {
                    local: l,
                    init: Some(e),
                },
                Stmt::Expr(Expr::local(l, runnable.clone())),
                Stmt::Expr(Expr::local(l, runnable.clone())),
            ]);
            nodes += 6;
        }
        (e, nodes)
    }

    #[test]
    fn nested_block_lambdas_are_checked_once_each() {
        let unit = UnitAst::new(ClassId(0), Vec::new());
        let no_init = |_: FieldId| false;
        // Each node once: the visits grow with the code, not with 2^depth (the walk used to
        // enter every nested lambda body once per enclosing level).
        for k in [1, 8, 16, 24] {
            let (v, nodes) = nested(k);
            let (r, visited) = rhs_check(&v, FieldId(0), &no_init, false, &unit);
            assert_eq!(r, Ok(()), "k={k}");
            assert_eq!(visited, nodes, "k={k}");
        }
        // Deeper than anything a body may hold still answers at once.
        let (v, nodes) = nested(60);
        let (r, visited) = rhs_check(&v, FieldId(0), &no_init, false, &unit);
        assert_eq!(r, Ok(()));
        assert_eq!(visited, nodes);
    }
}
