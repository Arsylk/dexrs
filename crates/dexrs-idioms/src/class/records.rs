//! Records (`docs/DECOMPILE.md` §8, the `JAVA` list): a class in one of d8's three record
//! shapes becomes a `record`.
//!
//! The shapes: a `com.android.tools.r8.RecordTag` superclass (below min-api 35); a
//! `java.lang.Record` superclass with generated `equals`, `hashCode` and `toString` (from
//! min-api 35); a `java.lang.Record` superclass whose `equals`, `hashCode` and `toString`
//! are `ObjectMethods` call sites (d8's `emitRecordAnnotationsInDex`).
//!
//! **Conditions.** The class is final and its instance fields are private and final; the
//! component order is the one `toString` names (the names string of the generated helper or
//! of the `ObjectMethods` call site, else the canonical constructor's stores) and names
//! every instance field once; one constructor (the canonical one) takes the components'
//! types in that order and calls the superclass's constructor without arguments, every
//! other one calls `this(..)`; each component has a public accessor taking nothing and
//! returning its type; `equals`, `hashCode` and `toString`, when present, either have the
//! generated shape or are the class's own. When any of this fails the class is left alone
//! (finish's class-level fallback then prints it as a record).
//!
//! **Rewrite.** The class becomes a `record` with its components (their fields hidden,
//! [`HideKind::RecordSupport`], their annotations moved to the components); accessors that
//! only return their field, the generated `equals`, `hashCode` and `toString` with d8's
//! private helpers, and a canonical constructor that only stores its parameters in order
//! with the record's own access are hidden, since javac regenerates them; a canonical
//! constructor that stays names its parameters after the components (JLS §8.10.4) and keeps
//! its superclass call, marked implicit (JLS §8.10.4). A canonical constructor javac compiled
//! from a compact one (`MethodParameters` marks every parameter mandated, 0x8000) loses the
//! component stores javac appended, `this.c = c;` in component order reading the
//! parameter, and prints compact (`public Range { .. }`), when `dexrs_ast::verify_method`
//! accepts the result; otherwise it stays explicit. d8's helper classes are hidden once
//! nothing printed names them.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::BTreeSet;

use dexrs_ast::{
    ClassAst, Expr, ExprKind, HiddenReason, HideKind, JClassKind, JRecordComponent, MemberKey,
    MethodAst, Stmt, UnitAst,
};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{FieldId, MethodId, ProgramValue, TypeId};

use super::util::{self, Where};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::{hide, walk};

/// The records pass.
pub(crate) struct Records;

/// The registered value.
pub(crate) static RECORDS: Records = Records;

/// The rewrite of one record, proved.
#[derive(Debug)]
struct Plan {
    class: usize,
    components: Vec<FieldId>,
    canonical: MethodId,
    hide_canonical: bool,
    hide: Vec<MethodId>,
    helpers: Vec<TypeId>,
}

impl ClassPass for Records {
    const NAME: &'static str = "records";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let candidates: Vec<usize> = (0..unit.classes.len())
            .filter(|ci| {
                unit.classes
                    .get(*ci)
                    .is_some_and(|c| c.kind == JClassKind::Class && record_super(facts, c))
            })
            .collect();
        if candidates.is_empty() {
            return false;
        }
        let w = Where::new(unit);
        let mut scratch = log.scratch();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, fuel| {
            scratch = log.scratch();
            let bad: BTreeSet<usize> = exclude.iter().filter_map(|k| w.class_of(*k)).collect();
            let mut changed = false;
            for ci in &candidates {
                if fuel.consume(64).is_err() {
                    break;
                }
                let Some(c) = unit.classes.get(*ci) else {
                    continue;
                };
                let key = MemberKey::Class(c.id);
                if bad.contains(ci) {
                    scratch.skipped(Self::NAME, key, "record fails the type check");
                    continue;
                }
                match plan(unit, facts, *ci) {
                    Ok(p) => {
                        rewrite(unit, facts, &p);
                        changed = true;
                        scratch.fired(Self::NAME, key, "record");
                    }
                    Err(why) => scratch.skipped(Self::NAME, key, why),
                }
            }
            changed
        });
        // What a run the guard undid recorded describes code that is gone.
        if guard.gave_up {
            for k in &guard.left {
                log.skipped(Self::NAME, *k, "record fails the type check");
            }
        } else {
            log.append(scratch);
        }
        guard.changed
    }
}

/// Whether class `c` extends `java.lang.Record` or R8's `RecordTag`.
fn record_super(facts: &UnitFacts<'_>, c: &ClassAst) -> bool {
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

/// The method of `c` named `name` with descriptor `proto`, not static.
fn find_method<'a>(
    c: &'a ClassAst,
    facts: &UnitFacts<'_>,
    name: &str,
    proto: &str,
) -> Option<&'a MethodAst> {
    c.methods().find(|m| {
        !m.access.is_static()
            && util::method_name(facts, m.id) == Some(name)
            && facts
                .symbols()
                .get_method(m.id)
                .is_some_and(|s| facts.symbols().proto_descriptor(s.proto) == proto)
    })
}

/// The expression `m` returns when its body is `return e;` alone.
fn returned(m: &MethodAst) -> Option<&Expr> {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    match stmts.as_slice() {
        [Stmt::Return(Some(e))] => Some(walk::strip_casts(e)),
        _ => None,
    }
}

/// The component names an `ObjectMethods` call site of `e` gives (`"a;b"`).
fn object_methods_names(facts: &UnitFacts<'_>, e: &Expr, ty: TypeId) -> Option<String> {
    let (ExprKind::CallSite { site, .. }
    | ExprKind::Call {
        target: InvokeTarget::CallSite(site),
        ..
    }) = &e.kind
    else {
        return None;
    };
    let site = *site;
    let sym = facts.program.call_site(site).ok()?;
    let handle = facts.program.method_handle(sym.bootstrap).ok()?;
    let dexrs_model::HandleTarget::Method(b) = handle.target else {
        return None;
    };
    if util::method_class(facts, b).map(|t| util::desc(facts, t))
        != Some("Ljava/lang/runtime/ObjectMethods;")
        || util::method_name(facts, b) != Some("bootstrap")
    {
        return None;
    }
    match (sym.args.first(), sym.args.get(1)) {
        (Some(ProgramValue::Type(t)), Some(ProgramValue::String(s))) if *t == ty => {
            facts.symbols().get_string(*s).map(str::to_owned)
        }
        _ => None,
    }
}

/// Proves the record shape of the class at `ci`.
fn plan(unit: &UnitAst, facts: &UnitFacts<'_>, ci: usize) -> Result<Plan, &'static str> {
    let c = unit.classes.get(ci).ok_or("no class")?;
    let def = facts.program.class(c.ty).ok_or("not defined")?;
    if !def.access.is_final() {
        return Err("not final");
    }
    let fields: Vec<&dexrs_ast::FieldAst> = c.fields().filter(|f| !f.access.is_static()).collect();
    if fields
        .iter()
        .any(|f| !f.access.is_private() || !f.access.is_final() || f.init.is_some())
    {
        return Err("an instance field is not private and final");
    }
    let mut hide: Vec<MethodId> = Vec::new();
    let mut helpers: Vec<TypeId> = Vec::new();
    let mut names: Option<String> = None;
    // toString: d8's helper with the names, or the ObjectMethods call site.
    let to_string = find_method(c, facts, "toString", "()Ljava/lang/String;");
    if let Some(m) = to_string {
        if let Some(e) = returned(m) {
            if let Some(n) = object_methods_names(facts, e, c.ty) {
                names = Some(n);
                hide.push(m.id);
            } else if let Some((helper, n, getter)) = d8_to_string(e, c, facts) {
                names = Some(n);
                hide.push(m.id);
                helpers.push(helper);
                if let Some(g) = getter {
                    hide.push(g);
                }
            }
        }
        if names.is_none() {
            if let Some(n) = r8_to_string(facts, c, m.id) {
                names = Some(n);
                hide.push(m.id);
            }
        }
    }
    // The canonical constructor.
    let field_types: Vec<TypeId> = fields
        .iter()
        .filter_map(|f| util::field_type(facts, f.id))
        .collect();
    let ctors: Vec<&MethodAst> = util::ctors(c).collect();
    if ctors.iter().any(|m| !util::has_code(m)) {
        return Err("a constructor is not structured");
    }
    // The component order.
    let components: Vec<FieldId> = if let Some(n) = &names {
        let mut out = Vec::new();
        for name in n.split(';').filter(|s| !s.is_empty()) {
            let f = fields
                .iter()
                .find(|f| util::field_name(facts, f.id) == Some(name))
                .ok_or("toString names no field")?;
            if out.contains(&f.id) {
                return Err("toString names a field twice");
            }
            out.push(f.id);
        }
        out
    } else {
        // The stores of the one constructor calling super().
        let supers: Vec<&&MethodAst> = ctors
            .iter()
            .filter(|m| {
                matches!(
                    util::ctor_call_at(&m.body.stmts).and_then(|i| m.body.stmts.get(i)),
                    Some(Stmt::CtorCall {
                        kind: dexrs_ast::CtorKind::Super,
                        ..
                    })
                )
            })
            .collect();
        let [m] = supers.as_slice() else {
            return Err("not one constructor calls super()");
        };
        let mut out = Vec::new();
        walk::for_each_stmt(&m.body.stmts, &mut |s| {
            if let Some((t, _)) = walk::as_assignment(s) {
                if let Some(f) = util::this_field(t) {
                    if !out.contains(&f) {
                        out.push(f);
                    }
                }
            }
        });
        out
    };
    if components.len() != fields.len() {
        return Err("the components are not the instance fields");
    }
    let component_types: Vec<TypeId> = components
        .iter()
        .filter_map(|f| util::field_type(facts, *f))
        .collect();
    if component_types.len() != field_types.len() {
        return Err("component types unknown");
    }
    let canonical: Vec<&&MethodAst> = ctors
        .iter()
        .filter(|m| util::param_types(facts, m.id) == component_types.as_slice())
        .collect();
    let [canonical] = canonical.as_slice() else {
        return Err("no canonical constructor");
    };
    if canonical.params.len() != components.len() {
        return Err("canonical constructor parameters");
    }
    for m in &ctors {
        let call = util::ctor_call_at(&m.body.stmts).and_then(|i| m.body.stmts.get(i));
        let first_is_call = m
            .body
            .stmts
            .iter()
            .find(|s| !matches!(s, Stmt::Comment(_)))
            .is_some_and(|s| matches!(s, Stmt::CtorCall { .. }));
        if !first_is_call {
            return Err("a constructor does not start with its call");
        }
        match call {
            Some(Stmt::CtorCall {
                kind: dexrs_ast::CtorKind::Super,
                args,
                outer: None,
                ..
            }) if m.id == canonical.id && args.is_empty() => {}
            Some(Stmt::CtorCall {
                kind: dexrs_ast::CtorKind::This,
                ..
            }) if m.id != canonical.id => {}
            _ => return Err("constructor call of a record"),
        }
    }
    let generated_canonical = {
        let rest: Vec<&Stmt> = canonical
            .body
            .stmts
            .iter()
            .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
            .skip(1)
            .collect();
        rest.len() == components.len()
            && rest
                .iter()
                .zip(&components)
                .zip(&canonical.params)
                .all(|((s, f), p)| {
                    walk::as_assignment(s).is_some_and(|(t, v)| {
                        util::this_field(t) == Some(*f) && walk::as_local(v) == Some(p.local)
                    })
                })
    };
    let access_bits = |a: dexrs_model::AccessFlags| {
        a.bits()
            & (dexrs_model::AccessFlags::PUBLIC.bits()
                | dexrs_model::AccessFlags::PROTECTED.bits()
                | dexrs_model::AccessFlags::PRIVATE.bits())
    };
    let hide_canonical = generated_canonical
        && access_bits(canonical.access) == access_bits(c.access)
        && canonical.annotations.is_empty()
        && canonical.throws.is_empty();
    // Accessors.
    for f in &components {
        let name = util::field_name(facts, *f).ok_or("component without a name")?;
        let fty = util::field_type(facts, *f).ok_or("component without a type")?;
        let acc = c
            .methods()
            .find(|m| {
                util::method_name(facts, m.id) == Some(name)
                    && util::param_types(facts, m.id).is_empty()
                    && !m.access.is_static()
            })
            .ok_or("a component has no accessor")?;
        if !acc.access.is_public() || util::return_type(facts, acc.id) != Some(fty) {
            return Err("accessor not public or of another type");
        }
        if returned(acc).and_then(util::this_field) == Some(*f) && acc.annotations.is_empty() {
            hide.push(acc.id);
        }
    }
    // equals and hashCode.
    if let Some(m) = find_method(c, facts, "equals", "(Ljava/lang/Object;)Z") {
        if let Some(e) = returned(m) {
            if object_methods_names(facts, e, c.ty).is_some() {
                hide.push(m.id);
            } else if let Some(h) = d8_equals(e, c, facts) {
                hide.push(m.id);
                hide.push(h);
            }
        }
    }
    if let Some(m) = find_method(c, facts, "hashCode", "()I") {
        if let Some(e) = returned(m) {
            if object_methods_names(facts, e, c.ty).is_some() {
                hide.push(m.id);
            } else if let Some(used) = d8_hash_code(e, &components, facts) {
                hide.push(m.id);
                helpers.extend(used);
            }
        }
    }
    Ok(Plan {
        class: ci,
        components,
        canonical: canonical.id,
        hide_canonical,
        hide,
        helpers,
    })
}

/// d8's `toString`: `H.m($record$getFieldsAsObjects(), C.class, "a;b")` with `H` a
/// synthetic class: the helper class, the names, and the private getter method.
fn d8_to_string(
    e: &Expr,
    c: &ClassAst,
    facts: &UnitFacts<'_>,
) -> Option<(TypeId, String, Option<MethodId>)> {
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(h),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    let helper = util::method_class(facts, *h)?;
    if !facts
        .program
        .class(helper)
        .is_some_and(|d| d.access.is_synthetic())
    {
        return None;
    }
    let [fields, class, names] = args.as_slice() else {
        return None;
    };
    if !matches!(&class.kind, ExprKind::ClassLit(t) if t.class_id() == Some(c.ty)) {
        return None;
    }
    let ExprKind::Lit(dexrs_ast::Literal::Str(n)) = &names.kind else {
        return None;
    };
    let getter = match &walk::strip_casts(fields).kind {
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(g),
            args,
            ..
        } if args.is_empty()
            && matches!(r.kind, ExprKind::This)
            && c.method(*g)
                .is_some_and(|m| m.access.is_synthetic() && m.access.is_private()) =>
        {
            Some(*g)
        }
        _ => return None,
    };
    Some((helper, n.to_string_lossy(), getter))
}

/// R8's `toString`: its `ObjectMethods` desugaring inlined into the record, read on the
/// method's lifted IR (its structured form varies with what the passes made of the loop).
/// The component values, boxed, go into an `Object[]` in component order; the names string
/// (the component names joined by `;`) is split at run time; a `StringBuilder` starting
/// from the class's simple name appends `[`, then each `name=value` with `, ` between, then
/// `]`. Nothing else is called, read or stored. Gives the names string.
fn r8_to_string(facts: &UnitFacts<'_>, c: &ClassAst, m: MethodId) -> Option<String> {
    use dexrs_ir::{ConstValue, Def, ElemKind, Op};
    const SB: &str = "Ljava/lang/StringBuilder;";
    let ir = facts.ir(m)?;
    let symbols = facts.symbols();
    let known = facts.plan.known();
    let this = *ir.params.first()?;
    let fields: Vec<&dexrs_ast::FieldAst> = c.fields().filter(|f| !f.access.is_static()).collect();
    // What each instruction-defined value is.
    let inst_of = |v: dexrs_ir::ValueId| -> Option<&Op> {
        match ir.value(v)?.def {
            Def::Inst(i) => ir.inst(i).map(|x| &x.op),
            _ => None,
        }
    };
    // A pool string or a folded `Text` alike (`docs/DEOBF.md` §2.2).
    let string_of = |v: dexrs_ir::ValueId| -> Option<String> {
        match inst_of(v)? {
            Op::Const {
                value: ConstValue::String(_) | ConstValue::Text(_),
                ..
            } => ir
                .const_string(symbols, v)
                .map(|t| String::from_utf16_lossy(&t)),
            _ => None,
        }
    };
    let mut names: Option<String> = None;
    let mut split = false;
    let mut simple_name = false;
    let mut built = false;
    let mut objects: Option<dexrs_ir::ValueId> = None;
    let mut puts: Vec<(i64, FieldId)> = Vec::new();
    let mut reads: Vec<FieldId> = Vec::new();
    for b in &ir.blocks {
        for id in &b.insts {
            let inst = ir.inst(*id)?;
            match &inst.op {
                Op::Const { dst, value } => match value {
                    ConstValue::String(_) | ConstValue::Text(_) => {
                        let text = String::from_utf16_lossy(&ir.const_string(symbols, *dst)?);
                        match text.as_str() {
                            ";" | "[" | "=" | ", " | "]" => {}
                            t if t.split(';').all(|n| {
                                n.chars()
                                    .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '$')
                            }) =>
                            {
                                if names.as_deref().is_some_and(|n| n != t) {
                                    return None;
                                }
                                names = Some(t.to_owned());
                            }
                            _ => return None,
                        }
                    }
                    ConstValue::Class(t) if *t == c.ty => {}
                    ConstValue::I32(_) => {}
                    _ => return None,
                },
                Op::Phi { .. }
                | Op::ArrayLength { .. }
                | Op::ArrayGet { .. }
                | Op::Binary { .. } => {}
                Op::NewInstance { ty, .. } if symbols.type_desc(*ty) == SB => {}
                Op::NewArray { dst, ty, .. } => match symbols.type_desc(*ty) {
                    "[Ljava/lang/Object;" if objects.is_none() => objects = Some(*dst),
                    "[Ljava/lang/String;" => {}
                    _ => return None,
                },
                Op::InstanceGet { obj, field, .. } if *obj == this => {
                    if !fields.iter().any(|f| f.id == *field) {
                        return None;
                    }
                    reads.push(*field);
                }
                Op::ArrayPut {
                    kind: ElemKind::Object,
                    array,
                    index,
                    value,
                } if Some(*array) == objects => {
                    let k = match inst_of(*index)? {
                        Op::Const {
                            value: ConstValue::I32(k),
                            ..
                        } => i64::from(*k),
                        _ => return None,
                    };
                    // The value: a field of this, boxed or not.
                    let mut v = *value;
                    if let Some(Op::Invoke {
                        target: dexrs_ir::InvokeTarget::Method(b),
                        args,
                        ..
                    }) = inst_of(v)
                    {
                        let boxes = util::method_name(facts, *b) == Some("valueOf")
                            && util::method_class(facts, *b)
                                .is_some_and(|t| known.unbox(t).is_some());
                        let [a] = ir.operands_of(*args) else {
                            return None;
                        };
                        if !boxes {
                            return None;
                        }
                        v = *a;
                    }
                    let Some(Op::InstanceGet { obj, field, .. }) = inst_of(v) else {
                        return None;
                    };
                    if *obj != this {
                        return None;
                    }
                    puts.push((k, *field));
                }
                Op::Invoke {
                    target: dexrs_ir::InvokeTarget::Method(t),
                    args,
                    ..
                } => {
                    let class = util::method_class(facts, *t).map(|x| symbols.type_desc(x));
                    let name = util::method_name(facts, *t);
                    match (class, name) {
                        (Some("Ljava/lang/String;"), Some("length"))
                        | (Some(SB), Some("<init>" | "append")) => {}
                        (Some("Ljava/lang/String;"), Some("split")) => {
                            let a = ir.operands_of(*args);
                            if a.get(1).and_then(|v| string_of(*v)).as_deref() != Some(";") {
                                return None;
                            }
                            split = true;
                        }
                        (Some("Ljava/lang/Class;"), Some("getSimpleName")) => {
                            let a = ir.operands_of(*args);
                            let own = a.first().and_then(|v| inst_of(*v)).is_some_and(|op| {
                                matches!(op, Op::Const { value: ConstValue::Class(t), .. } if *t == c.ty)
                            });
                            if !own {
                                return None;
                            }
                            simple_name = true;
                        }
                        (Some(SB), Some("toString")) => built = true,
                        (Some(b), Some("valueOf"))
                            if facts
                                .symbols()
                                .lookup_type(b)
                                .is_some_and(|t| known.unbox(t).is_some()) => {}
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
    }
    let names = names?;
    let parts: Vec<&str> = names.split(';').filter(|n| !n.is_empty()).collect();
    if !simple_name || !built || (!parts.is_empty() && !split) {
        return None;
    }
    // The array holds each component in the names' order.
    puts.sort_unstable();
    if puts.len() != parts.len() || reads.len() != parts.len() {
        return None;
    }
    for (i, ((k, f), name)) in puts.iter().zip(&parts).enumerate() {
        if usize::try_from(*k).ok() != Some(i) || util::field_name(facts, *f) != Some(*name) {
            return None;
        }
    }
    Some(names)
}

/// d8's `equals`: `return $record$equals(o);` with a private synthetic method of the
/// class; that method.
fn d8_equals(e: &Expr, c: &ClassAst, _facts: &UnitFacts<'_>) -> Option<MethodId> {
    let ExprKind::Call {
        recv: Some(r),
        target: InvokeTarget::Method(h),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    let ok = matches!(r.kind, ExprKind::This)
        && args.len() == 1
        && c.method(*h)
            .is_some_and(|m| m.access.is_synthetic() && m.access.is_private());
    ok.then_some(*h)
}

/// d8's `hashCode`: `return 0;` without components, or a static call to a method of a
/// synthetic class with every component field once as arguments; the helper classes it
/// uses (none or one).
fn d8_hash_code(e: &Expr, components: &[FieldId], facts: &UnitFacts<'_>) -> Option<Vec<TypeId>> {
    if components.is_empty() {
        return matches!(e.kind, ExprKind::Lit(dexrs_ast::Literal::Int(0))).then_some(Vec::new());
    }
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(h),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    let helper = util::method_class(facts, *h)?;
    if !facts
        .program
        .class(helper)
        .is_some_and(|d| d.access.is_synthetic())
    {
        return None;
    }
    let mut seen: Vec<FieldId> = Vec::new();
    for a in args {
        let f = util::this_field(walk::strip_casts(a))?;
        if !components.contains(&f) || seen.contains(&f) {
            return None;
        }
        seen.push(f);
    }
    (seen.len() == components.len()).then(|| vec![helper])
}

/// Applies plan `p`.
fn rewrite(unit: &mut UnitAst, facts: &UnitFacts<'_>, p: &Plan) {
    let w = Where::new(unit);
    for m in &p.hide {
        hide::hide(
            unit,
            MemberKey::Method(*m),
            HiddenReason::new(HideKind::RecordSupport),
        );
    }
    if let Some(m) = w
        .method(p.canonical)
        .and_then(|pos| util::method_at_mut(unit, pos))
    {
        if let Some(Stmt::CtorCall { implicit, .. }) = m
            .body
            .stmts
            .iter_mut()
            .find(|s| matches!(s, Stmt::CtorCall { .. }))
        {
            *implicit = true;
        }
        // The parameters carry the components' names.
        for (param, f) in m.params.clone().iter().zip(&p.components) {
            let name = facts.symbols().get_field(*f).map(|s| s.name);
            if let Some(d) = m.body.local_mut(param.local) {
                d.name_hint = name.map(dexrs_ast::NameHint::Dex);
            }
        }
        if p.hide_canonical {
            m.hidden = Some(HiddenReason::new(HideKind::RecordSupport));
        }
    }
    let varargs = w
        .method(p.canonical)
        .and_then(|pos| util::method_at(unit, pos))
        .is_some_and(|m| m.access.is_varargs());
    if let Some(c) = unit.classes.get_mut(p.class) {
        c.kind = JClassKind::Record;
        let n = p.components.len();
        for (i, f) in p.components.iter().enumerate() {
            let Some(fa) = c.field_mut(*f) else {
                continue;
            };
            fa.hidden = Some(HiddenReason::new(HideKind::RecordSupport));
            let annotations = std::mem::take(&mut fa.annotations);
            let ty = fa.ty.clone();
            c.record_components.push(JRecordComponent {
                field: *f,
                ty,
                varargs: varargs && i + 1 == n,
                annotations,
            });
        }
    }
    make_compact(unit, facts, p);
    // d8's helper classes, once nothing printed names them.
    for h in &p.helpers {
        let Some(id) = facts.program.class_id(*h) else {
            continue;
        };
        if !facts.in_unit(id) || !facts.all_refs_in_unit(RefKey::Class(*h)) {
            continue;
        }
        hide::hide_if_unreferenced(
            unit,
            facts.symbols(),
            MemberKey::Class(id),
            HiddenReason::new(HideKind::RecordSupport),
        );
    }
}

/// The `MethodParameters` flag of a parameter javac added implicitly (a compact canonical
/// constructor's, JLS §8.10.4.2).
const MANDATED: u32 = 0x8000;

/// Makes the canonical constructor of the record of `p` compact (JLS §8.10.4.2) when javac
/// compiled it from one: `MethodParameters` marks every parameter mandated, and its body
/// ends with one store per component in component order, `this.c = c;`, reading the
/// parameter (which the body may have reassigned). Those stores go and the constructor is
/// marked [`compact`](MethodAst::compact), kept only when `dexrs_ast::verify_method`
/// accepts it (no other use of a component field, no `return`, the `Record` call implicit).
fn make_compact(unit: &mut UnitAst, facts: &UnitFacts<'_>, p: &Plan) {
    if p.hide_canonical {
        return;
    }
    let n = p.components.len();
    let mandated = facts
        .program
        .method_decl(p.canonical)
        .and_then(|d| d.parameters)
        .is_some_and(|ps| ps.len() == n && ps.iter().all(|x| x.access.bits() & MANDATED != 0));
    if !mandated {
        return;
    }
    let w = Where::new(unit);
    let Some(pos) = w.method(p.canonical) else {
        return;
    };
    let Some(m) = util::method_at(unit, pos) else {
        return;
    };
    let mut stmts = m.body.stmts.clone();
    while matches!(stmts.last(), Some(Stmt::Return(None))) {
        stmts.pop();
    }
    let Some(start) = stmts.len().checked_sub(n) else {
        return;
    };
    let stores = stmts
        .get(start..)
        .unwrap_or_default()
        .iter()
        .zip(&p.components)
        .zip(&m.params)
        .all(|((s, f), param)| {
            walk::as_assignment(s).is_some_and(|(t, v)| {
                util::this_field(t) == Some(*f)
                    && walk::as_local(util::strip_repairs(v)) == Some(param.local)
            })
        });
    if !stores || m.params.len() != n {
        return;
    }
    stmts.truncate(start);
    let mut compact = m.clone();
    compact.body.stmts = stmts;
    compact.compact = true;
    let Some(class) = unit.classes.get(p.class) else {
        return;
    };
    if dexrs_ast::verify_method(class, &compact).is_err() {
        return;
    }
    if let Some(m) = util::method_at_mut(unit, pos) {
        *m = compact;
    }
}
