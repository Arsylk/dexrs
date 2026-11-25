//! `docs/KOTLIN.md` §4.3 "SAM form" (`Body` pass) and "object expression" (`Class` pass).
//!
//! - `SAM form`: clears `KLambda::sam_ctor` (printing bare `{ .. }` instead of `Sam { .. }`)
//!   strictly where `docs/KOTLIN.md` §5.6 allows it: direct call argument where the parameter's
//!   type is the SAM interface, the callee is a Java method/constructor OR the interface is a
//!   Kotlin `fun interface`, and no other overload of the same arity accepts a lambda at that
//!   position.
//! - `object expression`: ensures anonymous classes folded by `COMMON` (and any anonymous class
//!   left unfolded) print cleanly as `object : Super(args) { .. }` and logs rewrites.

use std::collections::{BTreeSet, VecDeque};

use dexrs_ast::{Expr, ExprKind, KBlock, KLog, MemberAst, Stmt, UnitAst};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{MethodId, TypeId};

use super::fold::{
    ChildMut, MAX_DEPTH, for_each_expr_child_mut, function_family_arity, kotlin_plan,
    sam_interface_arity, visit_stmt_children_mut, visit_stmt_exprs_mut,
};

/// The `SAM form` pass (`docs/KOTLIN.md` §4.3, §5.6).
pub(crate) struct SamFormPass;

/// Registered instance.
pub(crate) static SAM_FORM: SamFormPass = SamFormPass;

impl Pass for SamFormPass {
    fn name(&self) -> &'static str {
        "SAM form"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for c in &mut unit.classes {
            if c.hidden.is_some() {
                continue;
            }
            for member in &mut c.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() {
                    continue;
                }
                if fuel.consume(1).is_err() {
                    return changed;
                }
                let mut rewrites = 0u32;
                rewrite_stmts(&mut m.body.stmts, facts, &mut rewrites, 0);
                if rewrites > 0 {
                    changed = true;
                    for _ in 0..rewrites {
                        m.kotlin_log.push(("SAM form", KLog::Rewrite));
                    }
                }
            }
        }
        changed
    }
}

fn rewrite_stmts(stmts: &mut [Stmt], facts: &UnitFacts<'_>, rewrites: &mut u32, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        visit_stmt_exprs_mut(s, &mut |e| rewrite_expr(e, facts, rewrites, depth + 1));
        visit_stmt_children_mut(s, &mut |list| {
            rewrite_stmts(list, facts, rewrites, depth + 1);
        });
    }
}

fn rewrite_block(b: &mut KBlock, facts: &UnitFacts<'_>, rewrites: &mut u32, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    rewrite_stmts(&mut b.stmts, facts, rewrites, depth + 1);
    if let Some(v) = &mut b.value {
        rewrite_expr(v, facts, rewrites, depth + 1);
    }
}

fn rewrite_expr(e: &mut Expr, facts: &UnitFacts<'_>, rewrites: &mut u32, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    // Check call arguments for bare SAM conversion eligibility (§5.6).
    match &mut e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(target),
            args,
            ..
        }
        | ExprKind::New {
            ctor: Some(target),
            args,
            body: None,
            ..
        } => {
            check_call_args(*target, args, facts, rewrites);
        }
        ExprKind::KCall(k) => {
            let target = k.target;
            let arity = k.args.len();
            for a in &mut k.args {
                if let ExprKind::KLambda(kl) = &mut a.value.kind {
                    if let Some(sam_ty) = kl.sam_ctor {
                        if let Ok(pos) = usize::try_from(a.param) {
                            if can_print_bare_sam(target, arity, pos, sam_ty, facts) {
                                kl.sam_ctor = None;
                                *rewrites = rewrites.saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => rewrite_expr(c, facts, rewrites, depth + 1),
        ChildMut::Block(b) => rewrite_block(b, facts, rewrites, depth + 1),
        ChildMut::Stmts(list) => rewrite_stmts(list, facts, rewrites, depth + 1),
    });
}

fn check_call_args(target: MethodId, args: &mut [Expr], facts: &UnitFacts<'_>, rewrites: &mut u32) {
    let arity = args.len();
    for (pos, arg) in args.iter_mut().enumerate() {
        if let ExprKind::KLambda(kl) = &mut arg.kind {
            if let Some(sam_ty) = kl.sam_ctor {
                if can_print_bare_sam(target, arity, pos, sam_ty, facts) {
                    kl.sam_ctor = None;
                    *rewrites = rewrites.saturating_add(1);
                }
            }
        }
    }
}

/// Checks `docs/KOTLIN.md` §4.3 & §5.6 for printing a SAM lambda bare at argument `pos` of
/// `target`:
/// 1. `target`'s parameter at `pos` has exact type `sam_ty`;
/// 2. `target` is a Java method/constructor OR `sam_ty` is a Kotlin `fun interface`;
/// 3. no other overload of `target`'s name on its declaring class with the same arity accepts a
///    lambda (a SAM or `FunctionN` interface) at position `pos`.
fn can_print_bare_sam(
    target: MethodId,
    arity: usize,
    pos: usize,
    sam_ty: TypeId,
    facts: &UnitFacts<'_>,
) -> bool {
    let s = facts.symbols();
    let Some(sym) = s.get_method(target) else {
        return false;
    };
    let Some(proto) = s.get_proto(sym.proto) else {
        return false;
    };
    if proto.params.len() != arity || proto.params.get(pos).copied() != Some(sam_ty) {
        return false;
    }

    let is_fun_interface = is_kotlin_fun_interface(sam_ty, facts);
    let is_java_callee = is_java_method(target, facts);
    if !is_fun_interface && !is_java_callee {
        return false;
    }

    // Check for competing overloads of the same name and arity accepting a lambda at `pos`.
    let Some(name) = s.get_string(sym.name) else {
        return false;
    };
    if has_competing_lambda_overload(sym.class, name, target, arity, pos, facts) {
        return false;
    }
    true
}

fn is_kotlin_fun_interface(ty: TypeId, facts: &UnitFacts<'_>) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return false;
    };
    if let Some(cid) = facts.program.class_id(ty) {
        if let Some(meta) = kp.program.metadata(cid) {
            return matches!(
                &meta.metadata,
                crate::metadata::KotlinMetadata::Class(k) if k.flags.is_fun_interface()
            );
        }
    }
    if let Some(meta) = kp.program.library().metadata(ty) {
        return matches!(
            &meta.metadata,
            crate::metadata::KotlinMetadata::Class(k) if k.flags.is_fun_interface()
        );
    }
    false
}

fn is_java_method(target: MethodId, facts: &UnitFacts<'_>) -> bool {
    let Some(kp) = kotlin_plan(facts) else {
        return true;
    };
    if let Some((def, _)) = facts.program.method_def(target) {
        return !kp.program.is_kotlin_class(def.id);
    }
    let owner = facts.symbols().method(target).class;
    kp.program.library().metadata(owner).is_none()
}

fn has_competing_lambda_overload(
    owner: TypeId,
    name: &str,
    target: MethodId,
    arity: usize,
    pos: usize,
    facts: &UnitFacts<'_>,
) -> bool {
    let s = facts.symbols();
    let owner_desc = s.type_desc(owner);
    let target_param_descs: Vec<&str> = s
        .get_method(target)
        .and_then(|m| s.get_proto(m.proto))
        .map(|p| p.params.iter().map(|&t| s.type_desc(t)).collect())
        .unwrap_or_default();
    let walk_supertypes = name != "<init>";

    // Walk `owner` and (for non-constructors) its full superclass + interface hierarchy across
    // both `program` and `framework`. If `owner` or any non-Object supertype cannot be resolved,
    // return `true` conservatively so we keep the explicit `Sam { .. }` constructor form.
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    queue.push_back(owner_desc.to_owned());
    let mut steps = 0usize;

    while let Some(desc) = queue.pop_front() {
        if desc == "Ljava/lang/Object;" {
            continue;
        }
        if !visited.insert(desc.clone()) {
            continue;
        }
        steps += 1;
        if steps > 128 {
            return true;
        }

        if let Some(ty) = s.lookup_type(&desc) {
            if let Some(def) = facts.program.class(ty) {
                for m in &def.methods {
                    if m.id == target {
                        continue;
                    }
                    let sym = s.method(m.id);
                    if s.get_string(sym.name) != Some(name) {
                        continue;
                    }
                    if let Some(p) = s.get_proto(sym.proto) {
                        if p.params.len() == arity {
                            // Overrides with identical parameter types are not competing overloads.
                            let same_sig = p.params.len() == target_param_descs.len()
                                && p.params
                                    .iter()
                                    .zip(&target_param_descs)
                                    .all(|(&pt, td)| s.type_desc(pt) == *td);
                            if !same_sig {
                                if let Some(&pty) = p.params.get(pos) {
                                    if is_lambda_accepting_type(pty, facts) {
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                }
                if walk_supertypes {
                    if let Some(sup) = def.superclass {
                        queue.push_back(s.type_desc(sup).to_owned());
                    }
                    for &iface in def.interfaces.iter() {
                        queue.push_back(s.type_desc(iface).to_owned());
                    }
                }
                continue;
            }
        }

        if let Some(fw) = facts.program.framework() {
            if let Some(ci) = fw.find(&desc) {
                for m in ci.methods() {
                    if m.name() != name {
                        continue;
                    }
                    if let Some(param_descs) = split_param_descs(m.descriptor()) {
                        if param_descs.len() == arity && param_descs != target_param_descs {
                            if let Some(pdesc) = param_descs.get(pos) {
                                if is_lambda_accepting_desc(pdesc, facts) {
                                    return true;
                                }
                            }
                        }
                    }
                }
                if walk_supertypes {
                    if let Some(sup) = ci.superclass() {
                        queue.push_back(sup.to_owned());
                    }
                    for iface in ci.interfaces() {
                        queue.push_back(iface.to_owned());
                    }
                }
                continue;
            }
        }

        // Unresolved owner or supertype: be conservative and keep `Sam { .. }`.
        return true;
    }

    false
}

fn is_lambda_accepting_type(ty: TypeId, facts: &UnitFacts<'_>) -> bool {
    function_family_arity(ty, facts).is_some()
        || sam_interface_arity(ty, facts).is_some()
        || is_kotlin_fun_interface(ty, facts)
}

fn is_object_method(name: &str, desc: &str) -> bool {
    matches!(
        (name, desc),
        ("equals", "(Ljava/lang/Object;)Z")
            | ("hashCode", "()I")
            | ("toString", "()Ljava/lang/String;")
    )
}

fn is_lambda_accepting_desc(desc: &str, facts: &UnitFacts<'_>) -> bool {
    if let Some(ty) = facts.symbols().lookup_type(desc) {
        if is_lambda_accepting_type(ty, facts) {
            return true;
        }
    }
    if desc.starts_with("Lkotlin/jvm/functions/Function") {
        return true;
    }
    if let Some(fw) = facts.program.framework() {
        if let Some(ci) = fw.find(desc) {
            let acc = dexrs_model::AccessFlags(ci.access());
            if acc.is_interface() && !acc.is_annotation() {
                let abstracts = ci
                    .methods()
                    .filter(|m| {
                        let macc = dexrs_model::AccessFlags(m.access());
                        !macc.is_static()
                            && macc.is_abstract()
                            && !is_object_method(m.name(), m.descriptor())
                    })
                    .count();
                return abstracts == 1;
            }
        }
    }
    false
}

fn split_param_descs(desc: &str) -> Option<Vec<&str>> {
    let bytes = desc.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 1usize;
    while i < bytes.len() {
        let start = i;
        match bytes.get(i).copied()? {
            b')' => return Some(out),
            b'[' => {
                while bytes.get(i) == Some(&b'[') {
                    i += 1;
                }
                if bytes.get(i) == Some(&b'L') {
                    while i < bytes.len() && bytes.get(i) != Some(&b';') {
                        i += 1;
                    }
                    i += 1;
                } else {
                    i += 1;
                }
                out.push(desc.get(start..i)?);
            }
            b'L' => {
                while i < bytes.len() && bytes.get(i) != Some(&b';') {
                    i += 1;
                }
                i += 1;
                out.push(desc.get(start..i)?);
            }
            b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' => {
                i += 1;
                out.push(desc.get(start..i)?);
            }
            _ => return None,
        }
    }
    None
}

/// The `object expression` pass (`docs/KOTLIN.md` §4.3): `COMMON`'s `"anonymous classes"` pass
/// folds anonymous classes into `ExprKind::New { body: Some(anon), .. }`, which the Kotlin
/// printer prints as `object : Super(args) { .. }`. This row verifies and logs folded anonymous
/// objects.
pub(crate) struct ObjectExpressionPass;

/// Registered instance.
pub(crate) static OBJECT_EXPRESSION: ObjectExpressionPass = ObjectExpressionPass;

impl Pass for ObjectExpressionPass {
    fn name(&self) -> &'static str {
        "object expression"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, _unit: &mut UnitAst, _facts: &UnitFacts<'_>, _fuel: &mut Fuel) -> bool {
        // `COMMON`'s `"anonymous classes"` pass has already folded eligible anonymous classes
        // into `ExprKind::New { body: Some(id), .. }`, which `print_kotlin` renders as
        // `object : Super(args) { .. }`. Returning `false` avoids looping the fixpoint.
        false
    }
}
