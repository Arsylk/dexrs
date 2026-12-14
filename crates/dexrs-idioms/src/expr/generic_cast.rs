//! The generic casts pass: a cast whose target is the erasure of the generic type
//! [`java_type`](crate::java_type) already gives its operand is the checkcast javac inserts
//! for a generic member's value, which javac inserts again (`docs/DECOMPILE.md` §8).
//!
//! The operand's type must be decided by the rules (a member's declared type from a
//! signature, seen through a receiver whose printed type carries the type arguments), and
//! the cast goes only where its absence cannot change what the code means: as a receiver
//! (the member found is the same; a call's arguments must still fit the parameters seen
//! through the new receiver), or as the value of an assignment, initialiser, `return` or
//! argument that already fits its target without it (an argument only when the method has
//! no other overload of that arity). A statement whose check
//! ([`check_expr`](crate::check_expr)) passed before and fails after keeps its casts.

use dexrs_ast::{Expr, ExprKind, JType, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Subtype};

use crate::check::check_expr_with_fuel;
use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::overload::{has_rival, searched_class};
use crate::facts::UnitFacts;
use crate::typing::same_type;
use crate::walk::{self, PartMut};

/// Erasure casts of generic values that javac inserts by itself.
pub(crate) struct GenericCasts;

/// Converts an erased reference [`JType`] to its DEX [`dexrs_model::TypeId`].
fn erased_type_id(cx: &Cx<'_>, ty: &JType) -> Option<dexrs_model::TypeId> {
    match ty {
        JType::Class { ty, .. } => Some(*ty),
        JType::Array(elem) => {
            let inner = match &**elem {
                JType::Prim(p) => cx.symbols().lookup_type(match p {
                    dexrs_model::Prim::Void => "V",
                    dexrs_model::Prim::Boolean => "Z",
                    dexrs_model::Prim::Byte => "B",
                    dexrs_model::Prim::Short => "S",
                    dexrs_model::Prim::Char => "C",
                    dexrs_model::Prim::Int => "I",
                    dexrs_model::Prim::Long => "J",
                    dexrs_model::Prim::Float => "F",
                    dexrs_model::Prim::Double => "D",
                })?,
                other => erased_type_id(cx, other)?,
            };
            cx.symbols().array_of(inner)
        }
        _ => None,
    }
}

/// Returns `true` iff `x` produces a wider erased JVM bytecode type than `cast_ty` (e.g. a
/// generic call `Map.get` returning erased `Object` for `V = Integer`, or a generic field), so
/// dropping `(cast_ty) x` removes a runtime `check-cast` unless the surrounding slot forces
/// `javac` to re-emit `checkcast erasure(cast_ty)`.
fn needs_bytecode_checkcast(cx: &Cx<'_>, x: &Expr, cast_ty: &JType) -> bool {
    let cast_erased = cx.erasure(cast_ty);
    let cast_tid = erased_type_id(cx, &cast_erased);
    let raw_tid = match &x.kind {
        ExprKind::Call { target, .. } => {
            let Some(mid) = target.method() else {
                return true;
            };
            cx.symbols()
                .get_method(mid)
                .and_then(|ms| cx.symbols().get_proto(ms.proto))
                .map(|pr| pr.ret)
        }
        ExprKind::ExternCall { .. } => return true,
        ExprKind::Field { field, .. } => cx.symbols().get_field(*field).map(|fs| fs.ty),
        ExprKind::ArrayIndex { arr, .. } => {
            let JType::Array(elem) = cx.erasure(&arr.ty) else {
                return true;
            };
            erased_type_id(cx, &elem)
        }
        _ => return false,
    };
    match (raw_tid, cast_tid) {
        (Some(raw), Some(ct)) => cx.program().is_subtype(raw, ct) != Subtype::Yes,
        _ => true,
    }
}

/// Returns `true` iff `javac` (`TransTypes.retype`) re-emits `checkcast erasure(cast_ty)` when an
/// expression of type `x` is placed in a slot of static type `target_ty` (i.e. `erasure(target_ty)`
/// is a subtype of `erasure(cast_ty)`).
fn slot_reemits_cast(cx: &Cx<'_>, cast_ty: &JType, target_ty: &JType) -> bool {
    let ct = cx.erasure(cast_ty);
    let tt = cx.erasure(target_ty);
    if same_type(&tt, &ct) {
        return true;
    }
    match (erased_type_id(cx, &tt), erased_type_id(cx, &ct)) {
        (Some(t_id), Some(c_id)) => cx.program().is_subtype(t_id, c_id) == Subtype::Yes,
        _ => false,
    }
}

/// The operand of `e` when `e` is a cast to the erasure of its operand's (decided) type.
fn erasure_cast<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<(&'e JType, &'e Expr)> {
    let ExprKind::Cast { ty, e: x } = &e.kind else {
        return None;
    };
    if !ty.is_reference() || matches!(x.kind, ExprKind::Lit(_)) {
        return None;
    }
    let g = cx.sure_type(x)?;
    if !g.is_reference() || matches!(g, JType::Null | JType::Wildcard(_)) {
        return None;
    }
    same_type(&cx.erasure(&g), ty).then_some((ty, &**x))
}

/// Drops a cast in `slot` that only restates the erasure of what its operand already is,
/// when `fits` accepts the operand.
fn drop_if(cx: &Cx<'_>, slot: &mut Expr, fits: impl Fn(&JType, &Expr) -> bool) -> bool {
    let Some((ty, x)) = erasure_cast(cx, slot) else {
        return false;
    };
    if !fits(ty, x) {
        return false;
    }
    let x = x.clone();
    walk::replace_expr(slot, x);
    true
}

/// Drops an erasure cast in `slot` for an assignment/argument/return/declaration slot of type
/// `target_ty`, preserving the cast if `x` needs a bytecode `check-cast` that `javac` would not
/// re-emit for `target_ty` (e.g. `Object` or a proper supertype of `cast_ty`).
fn drop_for_slot(cx: &Cx<'_>, slot: &mut Expr, target_ty: &JType, assign: bool) -> bool {
    drop_if(cx, slot, |cast_ty, x| {
        cx.compatible(x, target_ty, assign) == Subtype::Yes
            && (!needs_bytecode_checkcast(cx, x, cast_ty)
                || slot_reemits_cast(cx, cast_ty, target_ty))
    })
}

/// Whether the arguments of a call of `m` on receiver `recv` all fit the parameters seen
/// through that receiver.
fn args_fit(
    cx: &Cx<'_>,
    m: dexrs_model::MethodId,
    kind: InvokeKind,
    recv: &Expr,
    e: &Expr,
) -> bool {
    let ExprKind::Call {
        type_args, args, ..
    } = &e.kind
    else {
        return false;
    };
    let Some((params, varargs)) = cx.with_typer(|t| {
        let r = t.call_receiver(recv, m);
        t.params_of(m, kind, Some(&r), type_args, args)
    }) else {
        return false;
    };
    !varargs
        && params.len() == args.len()
        && params
            .iter()
            .zip(args)
            .all(|(p, a)| p.sure && cx.compatible(a, &p.ty, false) == Subtype::Yes)
}

/// Whether `e` is a cast to exactly the (decided) type its operand already has, without dropping
/// a bytecode `check-cast` on a generic call/field whose erased JVM type is wider than `ty`.
fn identity_cast(cx: &Cx<'_>, e: &Expr) -> bool {
    let ExprKind::Cast { ty, e: x } = &e.kind else {
        return false;
    };
    !matches!(
        x.kind,
        ExprKind::Lit(_) | ExprKind::Lambda { .. } | ExprKind::MethodRef { .. }
    ) && cx.sure_type(x).is_some_and(|t| same_type(&t, ty))
        && !needs_bytecode_checkcast(cx, x, ty)
}

/// Drops the casts among the operands of `e` that restate their operand's type.
fn drop_identity(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let mut changed = false;
    walk::expr_parts_mut(e, &mut |p| {
        if let PartMut::Expr(slot) = p {
            if identity_cast(cx, slot) {
                if let ExprKind::Cast { e: x, .. } = &slot.kind {
                    let x = (**x).clone();
                    walk::replace_expr(slot, x);
                    changed = true;
                }
            }
        }
    });
    changed
}

/// Rewrites the cast operands of `e`.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    if drop_identity(cx, e) {
        return true;
    }
    // A call's receiver: try the call without the cast, then keep it if its arguments
    // still fit.
    if let ExprKind::Call {
        recv: Some(r),
        target,
        kind,
        ..
    } = &e.kind
    {
        if !matches!(kind, InvokeKind::Static | InvokeKind::Super) {
            if let (Some(m), Some((cast_ty, x))) = (target.method(), erasure_cast(cx, r)) {
                let recv_cast_reemitted = !needs_bytecode_checkcast(cx, x, cast_ty)
                    || cx
                        .symbols()
                        .get_method(m)
                        .is_some_and(|ms| slot_reemits_cast(cx, cast_ty, &JType::class(ms.class)));
                if recv_cast_reemitted {
                    let kind = *kind;
                    let mut trial = e.clone();
                    if let ExprKind::Call { recv: Some(r2), .. } = &mut trial.kind {
                        **r2 = x.clone();
                    }
                    if let ExprKind::Call { recv: Some(r2), .. } = &trial.kind {
                        if args_fit(cx, m, kind, r2, &trial) {
                            *e = trial;
                            return true;
                        }
                    }
                }
            }
        }
    }
    match &mut e.kind {
        ExprKind::Field {
            obj: Some(o),
            field,
            ..
        } => {
            let field_cls = cx.symbols().get_field(*field).map(|fs| fs.class);
            drop_if(cx, o, |cast_ty, x| {
                !needs_bytecode_checkcast(cx, x, cast_ty)
                    || field_cls.is_some_and(|fc| slot_reemits_cast(cx, cast_ty, &JType::class(fc)))
            })
        }
        ExprKind::ArrayIndex { arr, .. } => drop_if(cx, arr, |cast_ty, x| {
            !needs_bytecode_checkcast(cx, x, cast_ty)
        }),
        ExprKind::ArrayLength(a) => drop_if(cx, a, |cast_ty, x| {
            !needs_bytecode_checkcast(cx, x, cast_ty)
        }),
        ExprKind::Assign {
            target,
            op: None,
            value,
        } if matches!(value.kind, ExprKind::Cast { .. }) => match cx.sure_type(target) {
            Some(t) => drop_for_slot(cx, value, &t, true),
            None => false,
        },
        _ => false,
    }
}

/// Drops casts of call arguments (the method having no rival overload).
fn rewrite_args(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Call {
        recv,
        target,
        kind,
        type_args,
        args,
    } = &e.kind
    else {
        return false;
    };
    let Some(m) = target.method() else {
        return false;
    };
    if !args.iter().any(|a| erasure_cast(cx, a).is_some()) {
        return false;
    }
    if has_rival(cx, m, searched_class(cx, e), args.len()) != Some(false) {
        return false;
    }
    let kind = *kind;
    let Some((params, varargs)) = cx.with_typer(|t| {
        let r = recv.as_deref().map(|r| t.call_receiver(r, m));
        t.params_of(m, kind, r.as_ref(), type_args, args)
    }) else {
        return false;
    };
    if varargs || params.len() != args.len() {
        return false;
    }
    let ExprKind::Call { args, .. } = &mut e.kind else {
        return false;
    };
    let mut changed = false;
    for (a, p) in args.iter_mut().zip(&params) {
        if p.sure {
            changed |= drop_for_slot(cx, a, &p.ty, false);
        }
    }
    changed
}

/// The target type of statement `s`'s own expression, when it has one (a `return` in a
/// lambda's body has its lambda's, which is not known here).
fn target_of(cx: &Cx<'_>, s: &Stmt, in_lambda: bool) -> Option<JType> {
    match s {
        Stmt::Declare { local, .. } => cx.local_type(*local).cloned(),
        Stmt::Return(Some(_)) if !in_lambda => {
            cx.method().map(|m| m.ret.clone()).filter(|t| !t.is_void())
        }
        _ => None,
    }
}

/// Whether `e` passes the check, with `target` the type it must fit.
fn passes(cx: &Cx<'_>, e: &Expr, target: Option<&JType>) -> bool {
    let scope = cx.scope();
    let nodes = walk::for_each_expr_in(e, &mut |_| {}).nodes;
    let mut fuel = Fuel::new(crate::typing::default_steps(nodes));
    check_expr_with_fuel(e, target, &scope, &mut fuel).is_ok()
}

/// Rewrites the expressions statement `s` holds directly, each on a copy that replaces it
/// unless it fails the check the original passed.
fn rewrite_stmt(cx: &Cx<'_>, s: &mut Stmt, in_lambda: bool) -> bool {
    let mut has_cast = false;
    s.for_each_expr(|e| {
        walk::for_each_expr_in(e, &mut |x| {
            has_cast |= matches!(x.kind, ExprKind::Cast { .. });
        });
    });
    if !has_cast {
        return false;
    }
    let target = target_of(cx, s, in_lambda);
    let own_target =
        matches!(s, Stmt::Declare { .. }) || (!in_lambda && matches!(s, Stmt::Return(_)));
    let mut changed = false;
    walk::stmt_parts_mut(s, &mut |p| {
        let PartMut::Expr(e) = p else {
            return;
        };
        let t = if own_target { target.as_ref() } else { None };
        let mut trial = e.clone();
        let mut any =
            walk::rewrite_expr_tree(&mut trial, |x| rewrite_expr(cx, x) | rewrite_args(cx, x))
                .changed;
        if let Some(t) = t {
            any |= drop_for_slot(cx, &mut trial, t, true);
        }
        if any && (passes(cx, &trial, t) || !passes(cx, e, t)) {
            *e = trial;
            changed = true;
        }
    });
    changed
}

impl Pass for GenericCasts {
    fn name(&self) -> &'static str {
        "generic casts"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| walk::any_expr(&m.body.stmts, |e| matches!(e.kind, ExprKind::Cast { .. })),
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                crate::expr::util::rewrite_lists_in_context(stmts, &mut |list, in_lambda| {
                    let mut changed = false;
                    for s in list.iter_mut() {
                        changed |= rewrite_stmt(cx, s, in_lambda);
                    }
                    changed
                })
                .0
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

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{
        ClassAst, JTypeArg, Literal, LocalDecl, LocalId, MemberAst, MethodAst, MethodKind,
    };
    use dexrs_ir::InvokeTarget;
    use dexrs_model::{AccessFlags, ClassSet, MethodId, Program, Role};
    use dexrs_types::UnitSignatures;

    use crate::plan::{Plan, PlanParts, UnitId};

    #[test]
    fn preserves_checkcast_on_super_receiver_field_and_erased_array() {
        let Some(cs_path) = dexrs_testkit::platform_class_set_or_skip("generic_cast unit test")
        else {
            return;
        };
        let cs_bytes = std::fs::read(cs_path).expect("read class set");
        let cs = ClassSet::from_bytes(cs_bytes).expect("parse class set");
        let fx_path = dexrs_testkit::fixtures_dir().join("java-generics.dex");
        let artifact = dexrs_container::Artifact::open(&fx_path).expect("open fixture");
        let entries = artifact.dex_entries().expect("dex entries");
        let mut program = Program::new();
        program.set_framework(&cs).expect("set framework");
        for e in &entries {
            let dex = e.open().expect("open dex");
            program
                .add_dex(&e.to_string(), dex, Role::Primary)
                .expect("add dex");
        }
        program.finish().expect("finish");
        program.build_xrefs();

        let syms = program.symbols();
        let list_ty = syms.lookup_type("Ljava/util/List;").expect("List");
        let obj_ty = program.object_type();
        let str_ty = syms.lookup_type("Ljava/lang/String;").expect("String");
        let box_ty = syms
            .lookup_type("Lfx/java/generics/Generics$Box;")
            .expect("Box");
        let pair_ty = syms
            .lookup_type("Lfx/java/generics/Generics$Pair;")
            .expect("Pair");

        let list_get = syms
            .lookup_method_desc("Ljava/util/List;->get(I)Ljava/lang/Object;")
            .expect("List.get");
        let box_get = syms
            .lookup_method_desc("Lfx/java/generics/Generics$Box;->get()Ljava/lang/Object;")
            .expect("Box.get");
        let pair_get = syms
            .lookup_method_desc("Lfx/java/generics/Generics$Pair;->get()Ljava/lang/Object;")
            .expect("Pair.get");
        let box_value = syms
            .lookup_field_desc("Lfx/java/generics/Generics$Box;->value:Ljava/lang/Object;")
            .expect("Box.value");
        let pair_second = syms
            .lookup_field_desc("Lfx/java/generics/Generics$Pair;->second:Ljava/lang/Object;")
            .expect("Pair.second");

        let host_ty = syms
            .lookup_type("Lfx/java/generics/Generics;")
            .expect("Generics");
        let host_cid = program.class_id(host_ty).expect("host ClassId");
        let host_mid = program.class_by_id(host_cid).methods[0].id;

        let list_of = |arg_ty: JType| JType::Class {
            ty: list_ty,
            args: vec![JTypeArg::Type(arg_ty)],
            outer: None,
        };
        let str_jty = JType::class(str_ty);
        let str_arr_jty = JType::Array(Box::new(str_jty.clone()));
        let pair_jty = JType::class(pair_ty);
        let pair_str_jty = JType::Class {
            ty: pair_ty,
            args: vec![
                JTypeArg::Type(str_jty.clone()),
                JTypeArg::Type(str_jty.clone()),
            ],
            outer: None,
        };

        let l_pair_list = LocalId(0);
        let l_arr_list = LocalId(1);
        let l_concrete_arr = LocalId(2);

        let make_get = |list_local: LocalId, list_jty: JType| {
            Expr::new(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::new(
                        ExprKind::Local(list_local),
                        list_jty,
                        None,
                    ))),
                    target: InvokeTarget::Method(list_get),
                    kind: InvokeKind::Interface,
                    type_args: Vec::new(),
                    args: vec![Expr::new(ExprKind::Lit(Literal::Int(0)), JType::INT, None)],
                },
                JType::class(obj_ty),
                None,
            )
        };
        let make_cast = |ty: JType, inner: Expr| {
            Expr::new(
                ExprKind::Cast {
                    ty: ty.clone(),
                    e: Box::new(inner),
                },
                ty,
                None,
            )
        };

        // 1. `((Pair) pairList.get(0)).box_get()` — `Box.get` is on `Box` (`Super`),
        //    so `(Pair)` MUST be preserved.
        let s_super_call = Stmt::Expr(Expr::new(
            ExprKind::Call {
                recv: Some(Box::new(make_cast(
                    pair_jty.clone(),
                    make_get(l_pair_list, list_of(pair_str_jty.clone())),
                ))),
                target: InvokeTarget::Method(box_get),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::class(obj_ty),
            None,
        ));

        // 2. `((Pair) pairList.get(0)).pair_get()` — `Pair.get` is on `Pair` (`Sub`),
        //    so `(Pair)` MAY be dropped (javac re-emits `checkcast Pair`).
        let s_sub_call = Stmt::Expr(Expr::new(
            ExprKind::Call {
                recv: Some(Box::new(make_cast(
                    pair_jty.clone(),
                    make_get(l_pair_list, list_of(pair_str_jty.clone())),
                ))),
                target: InvokeTarget::Method(pair_get),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::class(obj_ty),
            None,
        ));

        // 3. `((Pair) pairList.get(0)).value` — `value` is on `Box` (`Super`),
        //    so `(Pair)` MUST be preserved.
        let s_super_field = Stmt::Expr(Expr::new(
            ExprKind::Field {
                obj: Some(Box::new(make_cast(
                    pair_jty.clone(),
                    make_get(l_pair_list, list_of(pair_str_jty.clone())),
                ))),
                field: box_value,
            },
            JType::class(obj_ty),
            None,
        ));

        // 4. `((Pair) pairList.get(0)).second` — `second` is on `Pair` (`Sub`),
        //    so `(Pair)` MAY be dropped.
        let s_sub_field = Stmt::Expr(Expr::new(
            ExprKind::Field {
                obj: Some(Box::new(make_cast(
                    pair_jty,
                    make_get(l_pair_list, list_of(pair_str_jty.clone())),
                ))),
                field: pair_second,
            },
            JType::class(obj_ty),
            None,
        ));

        // 5. `((String[]) arrList.get(0))[0]` and `.length` — erased `Object`, MUST preserve `(String[])`.
        let s_erased_arr_idx = Stmt::Expr(Expr::new(
            ExprKind::ArrayIndex {
                arr: Box::new(make_cast(
                    str_arr_jty.clone(),
                    make_get(l_arr_list, list_of(str_arr_jty.clone())),
                )),
                idx: Box::new(Expr::new(ExprKind::Lit(Literal::Int(0)), JType::INT, None)),
            },
            str_jty.clone(),
            None,
        ));
        let s_erased_arr_len = Stmt::Expr(Expr::new(
            ExprKind::ArrayLength(Box::new(make_cast(
                str_arr_jty.clone(),
                make_get(l_arr_list, list_of(str_arr_jty.clone())),
            ))),
            JType::INT,
            None,
        ));

        // 6. `((String[]) concreteArr)[0]` and `.length` — already erased `String[]`, MAY drop `(String[])`.
        let s_concrete_arr_idx = Stmt::Expr(Expr::new(
            ExprKind::ArrayIndex {
                arr: Box::new(make_cast(
                    str_arr_jty.clone(),
                    Expr::new(ExprKind::Local(l_concrete_arr), str_arr_jty.clone(), None),
                )),
                idx: Box::new(Expr::new(ExprKind::Lit(Literal::Int(0)), JType::INT, None)),
            },
            str_jty,
            None,
        ));
        let s_concrete_arr_len = Stmt::Expr(Expr::new(
            ExprKind::ArrayLength(Box::new(make_cast(
                str_arr_jty.clone(),
                Expr::new(ExprKind::Local(l_concrete_arr), str_arr_jty.clone(), None),
            ))),
            JType::INT,
            None,
        ));

        let mut m = MethodAst::new(
            host_mid,
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.body.locals = vec![
            LocalDecl::var(list_of(pair_str_jty)),
            LocalDecl::var(list_of(str_arr_jty.clone())),
            LocalDecl::var(str_arr_jty),
        ];
        m.body.stmts = vec![
            s_super_call,
            s_sub_call,
            s_super_field,
            s_sub_field,
            s_erased_arr_idx,
            s_erased_arr_len,
            s_concrete_arr_idx,
            s_concrete_arr_len,
        ];
        let mut cls = ClassAst::new(host_cid, host_ty, AccessFlags::PUBLIC);
        cls.members.push(MemberAst::Method(m));
        let mut unit = UnitAst::new(host_cid, vec![cls]);

        let mut sb = UnitSignatures::builder(&program);
        for ty in [host_ty, list_ty, str_ty, box_ty, pair_ty] {
            sb.add_class(ty);
        }
        sb.add_callee(list_get, InvokeKind::Interface);
        sb.add_callee(box_get, InvokeKind::Virtual);
        sb.add_callee(pair_get, InvokeKind::Virtual);
        sb.add_field(box_value);
        sb.add_field(pair_second);
        let sigs = sb.finish();
        let plan = Plan::new(&program, PlanParts::default()).expect("plan");
        let no_lift = |_: MethodId| None;
        let facts = UnitFacts {
            program: &program,
            plan: &plan,
            sigs: &sigs,
            methods: &[],
            lift_other: &no_lift,
            unit: UnitId(0),
        };
        let mut fuel = Fuel::new(200_000);
        GenericCasts.run(&mut unit, &facts, &mut fuel);

        let stmts = &unit
            .class(host_cid)
            .expect("host class")
            .method(host_mid)
            .expect("host method")
            .body
            .stmts;

        // 1. Super method receiver cast MUST be preserved.
        assert!(
            matches!(
                &stmts[0],
                Stmt::Expr(Expr {
                    kind: ExprKind::Call { recv: Some(r), .. },
                    ..
                }) if matches!(r.kind, ExprKind::Cast { .. })
            ),
            "((Pair) list.get(0)).box_get() must preserve (Pair): {:?}",
            stmts[0]
        );
        // 2. Sub method receiver cast MAY be dropped.
        assert!(
            matches!(
                &stmts[1],
                Stmt::Expr(Expr {
                    kind: ExprKind::Call { recv: Some(r), .. },
                    ..
                }) if !matches!(r.kind, ExprKind::Cast { .. })
            ),
            "((Pair) list.get(0)).pair_get() should drop (Pair): {:?}",
            stmts[1]
        );
        // 3. Super field receiver cast MUST be preserved.
        assert!(
            matches!(
                &stmts[2],
                Stmt::Expr(Expr {
                    kind: ExprKind::Field { obj: Some(o), .. },
                    ..
                }) if matches!(o.kind, ExprKind::Cast { .. })
            ),
            "((Pair) list.get(0)).value (declared on Box) must preserve (Pair): {:?}",
            stmts[2]
        );
        // 4. Sub field receiver cast MAY be dropped.
        assert!(
            matches!(
                &stmts[3],
                Stmt::Expr(Expr {
                    kind: ExprKind::Field { obj: Some(o), .. },
                    ..
                }) if !matches!(o.kind, ExprKind::Cast { .. })
            ),
            "((Pair) list.get(0)).second (declared on Pair) should drop (Pair): {:?}",
            stmts[3]
        );
        // 5. Erased array index & length casts MUST be preserved.
        assert!(
            matches!(
                &stmts[4],
                Stmt::Expr(Expr {
                    kind: ExprKind::ArrayIndex { arr, .. },
                    ..
                }) if matches!(arr.kind, ExprKind::Cast { .. })
            ),
            "((String[]) arrList.get(0))[0] must preserve (String[]): {:?}",
            stmts[4]
        );
        assert!(
            matches!(
                &stmts[5],
                Stmt::Expr(Expr {
                    kind: ExprKind::ArrayLength(a),
                    ..
                }) if matches!(a.kind, ExprKind::Cast { .. })
            ),
            "((String[]) arrList.get(0)).length must preserve (String[]): {:?}",
            stmts[5]
        );
        // 6. Concrete array index & length casts MAY be dropped.
        assert!(
            matches!(
                &stmts[6],
                Stmt::Expr(Expr {
                    kind: ExprKind::ArrayIndex { arr, .. },
                    ..
                }) if !matches!(arr.kind, ExprKind::Cast { .. })
            ),
            "((String[]) concreteArr)[0] should drop redundant (String[]): {:?}",
            stmts[6]
        );
        assert!(
            matches!(
                &stmts[7],
                Stmt::Expr(Expr {
                    kind: ExprKind::ArrayLength(a),
                    ..
                }) if !matches!(a.kind, ExprKind::Cast { .. })
            ),
            "((String[]) concreteArr).length should drop redundant (String[]): {:?}",
            stmts[7]
        );
    }
}
