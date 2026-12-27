//! `docs/KOTLIN.md` §4.5, Default arguments:
//! - `$default function`: folds `$default` static synthetic bridges into target parameter defaults
//! - `$default call`: rewrites `f$default(args, mask, null)` and `$default` constructor calls
//! - `$default constructor`: folds synthetic `(.., int+, DefaultConstructorMarker)` constructors
//! - `marker accessor`: folds synthetic `(.., DefaultConstructorMarker)` private-ctor accessors
//! - `@JvmOverloads`: folds complete sets of forwarding overloads into `@JvmOverloads`

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, CtorKind, DefaultCall, Expr, ExprKind, HiddenReason, HideKind, JBinOp, JType, KArg,
    KBlock, KCall, KFlags, KInit, KLog, KModifiers, KNew, KParam, KType, KVisibility,
    KotlinFunDecl, KotlinHide, LambdaBody, Literal, LocalId, MemberAst, MethodAst, MethodKind,
    Modality, Stmt, UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{BinOp, ConstValue, Fuel, InvokeKind, InvokeTarget, Op, ValueId};
use dexrs_model::{ClassId, MethodId, Prim, Program, Symbols, TypeId};
use dexrs_types::Nullability;

use crate::km::{KmModality, KmVisibility};
use crate::pass::exprs::{stmt_for_each_child_list_mut, stmt_for_each_expr_mut, type_desc};
use crate::pass::metadata::km_ast::jvm_body_modifiers;
use crate::pass::{KotlinRow, RowScope};
use crate::plan::{DefaultStub, DefaultStubKind, KotlinPlanned, RuntimeRole};

struct DefaultFunctionPass;
struct DefaultCallPass;
struct DefaultConstructorPass;
struct MarkerAccessorPass;
struct JvmOverloadsPass;

static DEFAULT_FUNCTION: DefaultFunctionPass = DefaultFunctionPass;
static DEFAULT_CALL: DefaultCallPass = DefaultCallPass;
static DEFAULT_CONSTRUCTOR: DefaultConstructorPass = DefaultConstructorPass;
static MARKER_ACCESSOR: MarkerAccessorPass = MarkerAccessorPass;
static JVM_OVERLOADS: JvmOverloadsPass = JvmOverloadsPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.5's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&DEFAULT_FUNCTION, RowScope::Class, "4.5"),
    KotlinRow::late(&DEFAULT_CALL, RowScope::Body, "4.5"),
    KotlinRow::late(&DEFAULT_CONSTRUCTOR, RowScope::Class, "4.5"),
    KotlinRow::late(&MARKER_ACCESSOR, RowScope::Class, "4.5"),
    KotlinRow::late(&JVM_OVERLOADS, RowScope::Class, "4.5"),
];

const MAX_WALK: usize = walk::WALK_DEPTH;

fn kotlin_planned<'a>(facts: &'a UnitFacts<'a>) -> Option<&'a KotlinPlanned> {
    facts
        .plan
        .kotlin()?
        .as_any()
        .downcast_ref::<KotlinPlanned>()
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>, pass: &'static str) {
    log.retain(|(p, k)| !(*p == pass && matches!(k, KLog::Refused(_))));
}

fn method_name(symbols: &Symbols, m: MethodId) -> Option<&str> {
    symbols.get_string(symbols.get_method(m)?.name)
}

/// Checks whether `e` is `(mask & bit) != 0` (`nonzero == true`) or `(mask & bit) == 0`
/// (`nonzero == false`), returning `(mask_local, bit_value, nonzero)`.
fn match_mask_test(e: &Expr) -> Option<(LocalId, i32, bool)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    let nonzero = match op {
        JBinOp::Ne => true,
        JBinOp::Eq => false,
        _ => return None,
    };
    let and_expr = if matches!(r.kind, ExprKind::Lit(Literal::Int(0))) {
        l
    } else if matches!(l.kind, ExprKind::Lit(Literal::Int(0))) {
        r
    } else {
        return None;
    };
    let ExprKind::Binary {
        op: JBinOp::And,
        l: al,
        r: ar,
    } = &and_expr.kind
    else {
        return None;
    };
    match (walk::as_local(al), &ar.kind) {
        (Some(m), ExprKind::Lit(Literal::Int(bit))) => Some((m, *bit, nonzero)),
        _ => match (walk::as_local(ar), &al.kind) {
            (Some(m), ExprKind::Lit(Literal::Int(bit))) => Some((m, *bit, nonzero)),
            _ => None,
        },
    }
}

/// Returns the single bit index `0..32` if `bit` is a power of two (`1 << k`).
fn single_bit_index(bit: i32) -> Option<u32> {
    let u = bit as u32;
    if u.is_power_of_two() {
        Some(u.trailing_zeros())
    } else {
        None
    }
}

/// Checks whether `s` is kotlinc's super-call handler guard:
/// `if (handler != null) { throw UnsupportedOperationException(...) }`.
fn is_super_call_guard(symbols: &Symbols, s: &Stmt, handler_local: LocalId) -> bool {
    let Stmt::If { cond, then, else_ } = s else {
        return false;
    };
    if !else_.is_empty() {
        return false;
    }
    let is_ne_null = match &cond.kind {
        ExprKind::Binary {
            op: JBinOp::Ne,
            l,
            r,
        } => {
            (walk::as_local(l) == Some(handler_local)
                && matches!(r.kind, ExprKind::Lit(Literal::Null)))
                || (walk::as_local(r) == Some(handler_local)
                    && matches!(l.kind, ExprKind::Lit(Literal::Null)))
        }
        _ => false,
    };
    if !is_ne_null {
        return false;
    }
    let [Stmt::Throw(thrown)] = then.as_slice() else {
        return false;
    };
    let ExprKind::New { ty, .. } = &thrown.kind else {
        return false;
    };
    ty.class_id()
        .and_then(|t| type_desc(symbols, t))
        .is_some_and(|d| d == "Ljava/lang/UnsupportedOperationException;")
}

/// Unwraps a wrapper `if (handler == null) { body } else { throw UnsupportedOperationException }`
/// or `if (handler == null) { body }; throw UnsupportedOperationException` if the structurer
/// inverted the super-call guard.
fn unwrap_inverted_super_guard<'a>(
    symbols: &Symbols,
    stmts: &'a [Stmt],
    handler_local: LocalId,
) -> Option<&'a [Stmt]> {
    let (cond, then, thrown) = match stmts {
        [Stmt::If { cond, then, else_ }] => {
            let [Stmt::Throw(thrown)] = else_.as_slice() else {
                return None;
            };
            (cond, then, thrown)
        }
        [Stmt::If { cond, then, else_ }, Stmt::Throw(thrown)] if else_.is_empty() => {
            (cond, then, thrown)
        }
        _ => return None,
    };
    let is_eq_null = match &cond.kind {
        ExprKind::Binary {
            op: JBinOp::Eq,
            l,
            r,
        } => {
            (walk::as_local(l) == Some(handler_local)
                && matches!(r.kind, ExprKind::Lit(Literal::Null)))
                || (walk::as_local(r) == Some(handler_local)
                    && matches!(l.kind, ExprKind::Lit(Literal::Null)))
        }
        _ => false,
    };
    if !is_eq_null {
        return None;
    }
    let ExprKind::New { ty, .. } = &thrown.kind else {
        return None;
    };
    if ty
        .class_id()
        .and_then(|t| type_desc(symbols, t))
        .is_some_and(|d| d == "Ljava/lang/UnsupportedOperationException;")
    {
        Some(then.as_slice())
    } else {
        None
    }
}

/// Coerces an integer literal to match a narrow primitive parameter type (`Char`, `Boolean`,
/// `Byte`, `Short`), fixing d8 `const/16` values (e.g. `33` for `Char` `'!'`).
fn coerce_default_literal(expr: &mut Expr, param_ty: &JType) {
    if let ExprKind::Lit(Literal::Int(n)) = expr.kind {
        match param_ty {
            JType::Prim(Prim::Char) => {
                if let Ok(u) = u16::try_from(n) {
                    expr.kind = ExprKind::Lit(Literal::Char(u));
                    expr.ty = JType::CHAR;
                }
            }
            JType::Prim(Prim::Boolean) if n == 0 || n == 1 => {
                expr.kind = ExprKind::Lit(Literal::Bool(n != 0));
                expr.ty = JType::BOOLEAN;
            }
            JType::Prim(Prim::Byte) => {
                if let Ok(b) = i8::try_from(n) {
                    expr.kind = ExprKind::Lit(Literal::Byte(b));
                    expr.ty = JType::BYTE;
                }
            }
            JType::Prim(Prim::Short) => {
                if let Ok(s) = i16::try_from(n) {
                    expr.kind = ExprKind::Lit(Literal::Short(s));
                    expr.ty = JType::SHORT;
                }
            }
            _ => {}
        }
    }
}

/// Parsed defaults extracted from a `$default` stub or constructor body.
struct ParsedStub {
    /// Map from target JVM parameter index (`0..n`) to its default expression (still in stub's
    /// local ids).
    defaults: BTreeMap<usize, Expr>,
    /// Whether the stub contained a super-call handler guard.
    has_super_guard: bool,
}

/// Extracts coerced, remapped default parameter expressions from a `$default` stub on an
/// interface's `$DefaultImpls` class targeting abstract/default interface method `target`.
/// Returns `Some((ext_off, remapped_defaults))` when the stub matches `target` cleanly.
pub(crate) fn extract_interface_default_stub(
    program: &Program<'_>,
    planned: &crate::plan::KotlinPlanned,
    stub: &MethodAst,
    target: &MethodAst,
) -> Option<(usize, BTreeMap<usize, Expr>)> {
    let symbols = program.symbols();
    let stub_sym = symbols.method(stub.id);
    let target_sym = symbols.method(target.id);
    let stub_name = symbols.get_string(stub_sym.name)?;
    let target_name = symbols.get_string(target_sym.name)?;
    if stub_name.strip_suffix("$default") != Some(target_name) {
        return None;
    }
    let stub_proto = symbols.get_proto(stub_sym.proto)?;
    let target_proto = symbols.get_proto(target_sym.proto)?;
    if stub_proto.ret != target_proto.ret {
        return None;
    }
    // `$DefaultImpls.foo$default(I, target_params..., mask..., Object)`
    let base_len = 1 + target_proto.params.len();
    if stub_proto.params.len() < base_len + 2 {
        return None;
    }
    if stub_proto.params.first() != Some(&target_sym.class) {
        return None;
    }
    if stub_proto.params.get(1..base_len) != Some(&target_proto.params[..]) {
        return None;
    }
    let handler_ty = *stub_proto.params.last()?;
    if symbols.type_desc(handler_ty) != "Ljava/lang/Object;" {
        return None;
    }
    let mask_count = stub_proto.params.len() - base_len - 1;
    if mask_count == 0
        || !stub_proto
            .params
            .get(base_len..base_len + mask_count)
            .is_some_and(|ms| ms.iter().all(|&t| symbols.type_desc(t) == "I"))
    {
        return None;
    }
    let ds = DefaultStub {
        stub: stub.id,
        target: target.id,
        kind: DefaultStubKind::Function,
        mask_count: u32::try_from(mask_count).ok()?,
    };
    let target_has_ext = planned
        .program
        .decl_of_method(target.id)
        .and_then(|d| planned.program.index().function(d))
        .is_some_and(|f| f.receiver_parameter_type.is_some())
        || target
            .kotlin
            .as_deref()
            .is_some_and(|kf| kf.receiver_local.is_some());
    let ext_off = usize::from(target_has_ext);
    let parsed = parse_default_stub(symbols, stub, ds, false, ext_off).ok()?;
    let mask_start = stub.params.len().checked_sub(1 + mask_count)?;
    let recv_local = stub.params.first().map(|p| p.local);
    let stub_val_params: Vec<LocalId> = stub
        .params
        .get(1..mask_start)?
        .iter()
        .map(|p| p.local)
        .collect();
    let target_param_locals: Vec<LocalId> = target.params.iter().map(|p| p.local).collect();
    let target_param_tys: Vec<JType> = target
        .params
        .iter()
        .map(|p| {
            target
                .body
                .local(p.local)
                .map_or(JType::Null, |d| d.ty.clone())
        })
        .collect();
    let mut remapped: BTreeMap<usize, Expr> = BTreeMap::new();
    for (pidx, mut expr) in parsed.defaults {
        if let Some(pty) = target_param_tys.get(pidx) {
            coerce_default_literal(&mut expr, pty);
        }
        remap_default_expr(
            &mut expr,
            pidx,
            recv_local,
            true,
            &stub_val_params,
            &target_param_locals,
            0,
        )
        .ok()?;
        remapped.insert(pidx, expr);
    }
    Some((ext_off, remapped))
}

/// Parses a `$default` function stub or `$default` constructor body.
/// `ext_off` is `1` when the target has a leading JVM receiver parameter (an extension receiver
/// or a value-class unboxed `this`), which kotlinc does NOT assign a mask bit to (bit 0 is always
/// the first Kotlin value parameter).
fn parse_default_stub(
    symbols: &Symbols,
    stub_method: &MethodAst,
    stub_info: DefaultStub,
    target_is_static: bool,
    ext_off: usize,
) -> Result<ParsedStub, &'static str> {
    if stub_method.has_no_body() {
        return Err("stub has no body");
    }
    let mask_count = stub_info.mask_count as usize;
    let total_params = stub_method.params.len();
    if total_params < mask_count + 1 {
        return Err("too few stub parameters");
    }
    let Some(handler_param) = stub_method.params.last() else {
        return Err("too few stub parameters");
    };
    let handler_local = handler_param.local;
    let mask_start = total_params - 1 - mask_count;
    let mask_locals: Vec<LocalId> = stub_method
        .params
        .get(mask_start..total_params - 1)
        .unwrap_or(&[])
        .iter()
        .map(|p| p.local)
        .collect();
    let recv_offset = usize::from(stub_info.kind == DefaultStubKind::Function && !target_is_static);
    if mask_start < recv_offset {
        return Err("missing receiver parameter");
    }
    let recv_local = if recv_offset == 1 {
        stub_method.params.first().map(|p| p.local)
    } else {
        None
    };
    let value_param_locals: Vec<LocalId> = stub_method
        .params
        .get(recv_offset..mask_start)
        .unwrap_or(&[])
        .iter()
        .map(|p| p.local)
        .collect();

    // Unwrap inverted super-call guard if present.
    let mut has_super_guard = false;
    let stmts: &[Stmt] = if stub_info.kind == DefaultStubKind::Function {
        if let Some(inner) =
            unwrap_inverted_super_guard(symbols, &stub_method.body.stmts, handler_local)
        {
            has_super_guard = true;
            inner
        } else {
            &stub_method.body.stmts
        }
    } else {
        &stub_method.body.stmts
    };

    let mut idx = 0usize;
    // Skip leading comments or uninitialised declares.
    while matches!(
        stmts.get(idx),
        Some(Stmt::Comment(_) | Stmt::Declare { init: None, .. })
    ) {
        idx += 1;
    }
    // Optional super-call guard at top.
    if stub_info.kind == DefaultStubKind::Function && !has_super_guard {
        if let Some(s) = stmts.get(idx) {
            if is_super_call_guard(symbols, s, handler_local) {
                has_super_guard = true;
                idx += 1;
            }
        }
    }

    let mut defaults: BTreeMap<usize, Expr> = BTreeMap::new();
    let mut prev_param_idx: Option<usize> = None;

    // Parse zero or more `if ((mask & (1 << b)) != 0) { p_i = e_i }` blocks.
    while let Some(s) = stmts.get(idx) {
        if matches!(s, Stmt::Comment(_)) {
            idx += 1;
            continue;
        }
        let Stmt::If { cond, then, else_ } = s else {
            break;
        };
        if !else_.is_empty() {
            break;
        }
        let Some((m_local, bit, true)) = match_mask_test(cond) else {
            break;
        };
        let Some(mask_word) = mask_locals.iter().position(|&ml| ml == m_local) else {
            return Err("mask test uses non-mask local");
        };
        let Some(bit_pos) = single_bit_index(bit) else {
            return Err("non-single-bit mask test");
        };
        let param_idx = mask_word * 32 + bit_pos as usize + ext_off;
        let Some(&expected_local) = value_param_locals.get(param_idx) else {
            return Err("mask bit out of parameter range");
        };
        if prev_param_idx.is_some_and(|prev| param_idx <= prev) {
            return Err("default blocks out of parameter order");
        }
        let Some(default_expr) = extract_default_assign(then, expected_local) else {
            return Err("unsupported default block body");
        };
        defaults.insert(param_idx, default_expr);
        prev_param_idx = Some(param_idx);
        idx += 1;
    }

    // Must end with the forwarding call to `stub_info.target` (possibly followed by empty
    // `return;` for void).
    let tail = stmts.get(idx..).unwrap_or(&[]);
    let call_args = match stub_info.kind {
        DefaultStubKind::Constructor => match tail {
            [
                Stmt::CtorCall {
                    kind: CtorKind::This,
                    ctor: Some(target),
                    args,
                    ..
                },
            ]
            | [
                Stmt::CtorCall {
                    kind: CtorKind::This,
                    ctor: Some(target),
                    args,
                    ..
                },
                Stmt::Return(None),
            ] if *target == stub_info.target => args.as_slice(),
            [
                Stmt::Expr(Expr {
                    kind:
                        ExprKind::Call {
                            recv: Some(recv),
                            target: InvokeTarget::Method(target),
                            args,
                            ..
                        },
                    ..
                }),
            ]
            | [
                Stmt::Expr(Expr {
                    kind:
                        ExprKind::Call {
                            recv: Some(recv),
                            target: InvokeTarget::Method(target),
                            args,
                            ..
                        },
                    ..
                }),
                Stmt::Return(None),
            ] if matches!(recv.kind, ExprKind::This) && *target == stub_info.target => {
                args.as_slice()
            }
            _ => return Err("unexpected constructor stub tail"),
        },
        DefaultStubKind::Function => {
            let ([Stmt::Return(Some(call_expr)) | Stmt::Expr(call_expr)]
            | [Stmt::Expr(call_expr), Stmt::Return(None)]) = tail
            else {
                return Err("unexpected function stub tail");
            };
            let ExprKind::Call {
                recv,
                target: InvokeTarget::Method(m),
                args,
                ..
            } = &call_expr.kind
            else {
                return Err("stub tail is not a direct call to target");
            };
            if *m != stub_info.target {
                return Err("stub tail calls different method");
            }
            if let Some(rl) = recv_local {
                if recv.as_deref().and_then(walk::as_local) != Some(rl) {
                    return Err("receiver mismatch in stub tail");
                }
            } else if recv.is_some() {
                return Err("unexpected receiver in static stub tail");
            }
            args.as_slice()
        }
    };

    if call_args.len() != value_param_locals.len() {
        return Err("argument count mismatch in stub tail");
    }

    // Also accept inline `Cond` expressions inside `call_args`:
    // `if ((mask & bit) != 0) e_i else p_i` or `if ((mask & bit) == 0) p_i else e_i`.
    for (pidx, (arg, &param_local)) in call_args.iter().zip(&value_param_locals).enumerate() {
        if walk::as_local(arg) == Some(param_local) {
            continue;
        }
        if let ExprKind::Cond { c, t, e } = &arg.kind {
            if let Some((m_local, bit, nonzero)) = match_mask_test(c) {
                let Some(mask_word) = mask_locals.iter().position(|&ml| ml == m_local) else {
                    return Err("inline mask test uses non-mask local");
                };
                let Some(bit_pos) = single_bit_index(bit) else {
                    return Err("inline non-single-bit mask test");
                };
                if mask_word * 32 + bit_pos as usize + ext_off != pidx {
                    return Err("inline mask bit does not match parameter");
                }
                let (pass_expr, def_expr) = if nonzero { (e, t) } else { (t, e) };
                if walk::as_local(pass_expr) != Some(param_local) {
                    return Err("inline default does not forward parameter");
                }
                if defaults.contains_key(&pidx) {
                    return Err("duplicate default for parameter");
                }
                defaults.insert(pidx, (**def_expr).clone());
                continue;
            }
        }
        return Err("stub tail argument is not parameter or default conditional");
    }

    Ok(ParsedStub {
        defaults,
        has_super_guard,
    })
}

/// Extracts `e` from `[p = e]` or `[var t = e; p = t]` (single-use temp).
fn extract_default_assign(stmts: &[Stmt], target: LocalId) -> Option<Expr> {
    match stmts {
        [
            Stmt::Expr(Expr {
                kind:
                    ExprKind::Assign {
                        target: lhs,
                        op: None,
                        value,
                    },
                ..
            }),
        ] if walk::as_local(lhs) == Some(target) => Some((**value).clone()),
        [
            Stmt::Declare {
                local: tmp,
                init: Some(init),
            },
            Stmt::Expr(Expr {
                kind:
                    ExprKind::Assign {
                        target: lhs,
                        op: None,
                        value,
                    },
                ..
            }),
        ] if walk::as_local(lhs) == Some(target) && walk::as_local(value) == Some(*tmp) => {
            Some(init.clone())
        }
        _ => None,
    }
}

/// Validates and remaps a default expression `e` from `stub`'s locals into `target`'s locals:
/// - `recv_local` (for an instance function) -> `ExprKind::This` (disallowed for constructors)
/// - `stub_val_params[j]` with `j < param_idx` -> `ExprKind::Local(target_param_locals[j])`
/// - Any other local reference -> refused (`Err`)!
fn remap_default_expr(
    e: &mut Expr,
    param_idx: usize,
    recv_local: Option<LocalId>,
    allow_this: bool,
    stub_val_params: &[LocalId],
    target_param_locals: &[LocalId],
    depth: usize,
) -> Result<(), &'static str> {
    if depth >= MAX_WALK {
        return Err("default expression too deep");
    }
    match &mut e.kind {
        ExprKind::Local(l) => {
            if Some(*l) == recv_local {
                if allow_this {
                    e.kind = ExprKind::This;
                    return Ok(());
                }
                return Err("this not allowed in constructor default");
            }
            if let Some(j) = stub_val_params.iter().position(|&p| p == *l) {
                if j < param_idx {
                    if let Some(&tl) = target_param_locals.get(j) {
                        *l = tl;
                        return Ok(());
                    }
                }
                return Err("default references later or self parameter");
            }
            return Err("default references local variable");
        }
        ExprKind::This | ExprKind::Super | ExprKind::OuterThis(_) | ExprKind::OuterSuper(_)
            if !allow_this =>
        {
            return Err("this not allowed in constructor default");
        }
        ExprKind::Assign { .. } => return Err("assignment in default expression"),
        ExprKind::Lambda { .. } | ExprKind::KLambda(_) => {
            return Err("lambda in default expression");
        }
        _ => {}
    }
    let mut err: Option<&'static str> = None;
    e.for_each_child_mut(|c| {
        if err.is_none() {
            if let Err(r) = remap_default_expr(
                c,
                param_idx,
                recv_local,
                allow_this,
                stub_val_params,
                target_param_locals,
                depth + 1,
            ) {
                err = Some(r);
            }
        }
    });
    if let Some(r) = err {
        return Err(r);
    }
    // Disallow block expressions that might declare locals referencing stub's local table.
    let mut has_block = false;
    e.for_each_block(|_| has_block = true);
    if has_block {
        return Err("block expression in default");
    }
    Ok(())
}

/// Builds a `KotlinFunDecl` for `target` when K2a has not yet populated `target.kotlin`, using
/// decoded `KmFunction` metadata (or JVM declarations) so parameter defaults can print cleanly.
fn ensure_method_kotlin_decl(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    class: &ClassAst,
    target: &mut MethodAst,
) {
    if target.kotlin.is_some() {
        return;
    }
    let symbols = program.symbols();
    let jvm_name = method_name(symbols, target.id).unwrap_or("m");
    let km_fn = planned
        .program
        .decl_of_method(target.id)
        .and_then(|d| planned.program.index().function(d));
    let kdecl = planned.program.kotlin_decl(program, target.id);
    let is_instance = !target.kind.is_static();

    let (name, modifiers, has_ext_recv, param_names, vararg_flags) = if let Some(f) = km_fn {
        let vis = match f.flags.visibility() {
            Some(KmVisibility::Private) => KVisibility::Private,
            Some(KmVisibility::Protected) => KVisibility::Protected,
            Some(KmVisibility::Internal) => KVisibility::Internal,
            _ => KVisibility::Public,
        };
        let modality = match f.flags.modality() {
            KmModality::Open => Modality::Open,
            KmModality::Abstract => Modality::Abstract,
            KmModality::Sealed => Modality::Sealed,
            KmModality::Final => Modality::Final,
        };
        let mut flags = KFlags::NONE;
        if f.flags.is_inline() {
            flags = flags.with(KFlags::INLINE);
        }
        if f.flags.is_suspend() {
            flags = flags.with(KFlags::SUSPEND);
        }
        if f.flags.is_operator() {
            flags = flags.with(KFlags::OPERATOR);
        }
        if f.flags.is_infix() {
            flags = flags.with(KFlags::INFIX);
        }
        if f.flags.is_tailrec() {
            flags = flags.with(KFlags::TAILREC);
        }
        if f.flags.is_external() {
            flags = flags.with(KFlags::EXTERNAL);
        }
        let mut jvm = Vec::new();
        if target.access.is_static()
            && (planned.program.facts().objects().contains(&class.id)
                || planned.program.facts().companions().contains_key(&class.id))
        {
            jvm.push(dexrs_ast::JvmAnnotation::Static);
        }
        let names: Vec<Box<str>> = f
            .value_parameters
            .iter()
            .map(|p| p.name.clone().into_boxed_str())
            .collect();
        let varargs: Vec<bool> = f
            .value_parameters
            .iter()
            .map(|p| p.vararg_element_type.is_some())
            .collect();
        (
            f.name.clone().into_boxed_str(),
            KModifiers {
                visibility: vis,
                modality,
                flags,
                jvm,
            },
            f.receiver_parameter_type.is_some(),
            names,
            varargs,
        )
    } else {
        let vis = if target.access.is_private() {
            KVisibility::Private
        } else if target.access.is_protected() {
            KVisibility::Protected
        } else {
            KVisibility::Public
        };
        let modality = if target.access.is_abstract() {
            Modality::Abstract
        } else if !target.access.is_final()
            && !target.access.is_static()
            && !target.access.is_private()
            && !class.access.is_final()
        {
            Modality::Open
        } else {
            Modality::Final
        };
        let mut jvm = Vec::new();
        let is_companion = planned.program.facts().companions().contains_key(&class.id)
            || (planned.program.options().stripped != crate::plan::StrippedKotlinMode::Off
                && planned
                    .program
                    .facts()
                    .structural_companions()
                    .contains_key(&class.id));
        if target.access.is_static()
            && (planned.program.facts().objects().contains(&class.id) || is_companion)
        {
            jvm.push(dexrs_ast::JvmAnnotation::Static);
        }
        (
            jvm_name.into(),
            KModifiers {
                visibility: vis,
                modality,
                flags: KFlags::NONE,
                jvm,
            },
            false,
            Vec::new(),
            Vec::new(),
        )
    };

    let (modality, flags) = jvm_body_modifiers(target.access, modifiers.modality, modifiers.flags);
    let modifiers = KModifiers {
        modality,
        flags,
        ..modifiers
    };

    let slot_to_ktype = |jty: &JType, slot_idx: usize| -> KType {
        if jty.is_primitive() {
            return KType::not_null(jty.clone());
        }
        if let Some(slot) = kdecl.as_ref().and_then(|d| d.params.get(slot_idx)) {
            if slot.flexible {
                KType::platform(jty.clone())
            } else if slot.nullability == Nullability::NotNull {
                KType::not_null(jty.clone())
            } else {
                KType::nullable(jty.clone())
            }
        } else {
            KType::nullable(jty.clone())
        }
    };

    let ext_offset = usize::from(has_ext_recv && !target.params.is_empty());
    let (receiver, receiver_local) =
        if let Some(first_p) = has_ext_recv.then(|| target.params.first()).flatten() {
            let rl = first_p.local;
            let rty = target.body.local(rl).map_or(JType::Null, |d| d.ty.clone());
            (
                Some(slot_to_ktype(&rty, usize::from(is_instance))),
                Some(rl),
            )
        } else {
            (None, None)
        };

    let mut params = Vec::new();
    for (vi, p) in target.params.iter().skip(ext_offset).enumerate() {
        let jty = target
            .body
            .local(p.local)
            .map_or(JType::Null, |d| d.ty.clone());
        let slot_idx = vi + ext_offset + usize::from(is_instance);
        let pname = param_names
            .get(vi)
            .cloned()
            .unwrap_or_else(|| format!("p{vi}").into_boxed_str());
        let vararg = vararg_flags.get(vi).copied().unwrap_or(false);
        params.push(KParam {
            local: p.local,
            name: pname,
            ty: slot_to_ktype(&jty, slot_idx),
            default: None,
            vararg,
        });
    }

    let ret = if target.ret.is_void() || target.ret.is_primitive() {
        KType::not_null(target.ret.clone())
    } else if let Some(d) = &kdecl {
        if d.ret.flexible {
            KType::platform(target.ret.clone())
        } else if d.ret.nullability == Nullability::NotNull {
            KType::not_null(target.ret.clone())
        } else {
            KType::nullable(target.ret.clone())
        }
    } else {
        KType::nullable(target.ret.clone())
    };

    target.kotlin = Some(Box::new(KotlinFunDecl {
        name,
        modifiers,
        type_params: Vec::new(),
        receiver,
        receiver_local,
        params,
        ret,
    }));
}

/// Package prefix of a JVM class descriptor (e.g. `"Lkotlin/text/StringsKt;"` -> `"kotlin/text"`).
fn package_of_desc(desc: &str) -> &str {
    let inner = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    match inner.rsplit_once('/') {
        Some((pkg, _)) => pkg,
        None => "",
    }
}

/// Whether `pkg` (slash-separated) is one of Kotlin's default-imported packages (§5.1).
fn is_kotlin_default_imported_pkg(pkg: &str) -> bool {
    matches!(
        pkg,
        "kotlin"
            | "kotlin/collections"
            | "kotlin/ranges"
            | "kotlin/sequences"
            | "kotlin/text"
            | "kotlin/io"
            | "kotlin/annotation"
            | "kotlin/comparisons"
            | "kotlin/jvm"
    )
}

/// Package of the caller unit (slash-separated).
fn unit_package<'a>(symbols: &'a Symbols, unit: &UnitAst) -> &'a str {
    unit.classes
        .first()
        .map_or("", |c| package_of_desc(symbols.type_desc(c.ty)))
}

/// Information used by single-pass unit call scanning to decide whether every call to a `$default`
/// stub in this unit is rewritable by `DefaultCallPass` (using the exact same conditions).
#[derive(Clone)]
struct StubScanSpec {
    kind: DefaultStubKind,
    mask_count: usize,
    target_is_static: bool,
    target_is_extension: bool,
    ext_recv_nullable: bool,
    cross_pkg_ext: bool,
    param_name_count: usize,
}

#[derive(Default)]
struct UnitStubScan {
    /// Stubs referenced anywhere outside their own body (so they cannot be hidden yet).
    referenced: BTreeSet<MethodId>,
    /// Stubs that have at least one call/reference in this unit that `DefaultCallPass` refuses.
    unrewritable: BTreeSet<MethodId>,
    /// Whether the walk hit `MAX_WALK` or exhausted `fuel` (conservatively treat every stub as
    /// both referenced and unrewritable).
    truncated: bool,
}

impl UnitStubScan {
    fn is_referenced(&self, m: MethodId) -> bool {
        self.truncated || self.referenced.contains(&m)
    }

    fn has_unrewritable(&self, m: MethodId) -> bool {
        self.truncated || self.unrewritable.contains(&m)
    }
}

#[derive(Clone, Copy)]
struct FunCallShape {
    mask_count: usize,
    target_is_static: bool,
    target_is_extension: bool,
    ext_recv_nullable: bool,
    cross_pkg_ext: bool,
    param_name_count: usize,
}

/// Checks whether a `$default` function call with `args` is rewritable by `DefaultCallPass`.
fn check_fun_call_args_rewritable(
    args: &[Expr],
    shape: FunCallShape,
) -> Result<Vec<i32>, &'static str> {
    let Some(masks) = extract_constant_masks(args, shape.mask_count) else {
        return Err("non-constant mask or non-null handler");
    };
    let recv_off = usize::from(!shape.target_is_static);
    let ext_off = usize::from(shape.target_is_extension);
    if recv_off == 1 && ext_off == 1 {
        return Err("member extension default call");
    }
    if ext_off == 1 && shape.ext_recv_nullable {
        return Err("nullable extension receiver");
    }
    if ext_off == 1 && shape.cross_pkg_ext {
        return Err("cross-package extension default call");
    }
    let val_end = args.len() - 1 - shape.mask_count;
    if val_end < recv_off + ext_off {
        return Err("too few arguments");
    }
    let total_val_params = val_end - recv_off - ext_off;
    for vi in 0..total_val_params {
        if bit_is_set(&masks, vi)
            && !args
                .get(recv_off + ext_off + vi)
                .is_some_and(is_zero_placeholder)
        {
            return Err("placeholder argument has side effects");
        }
    }
    let mut saw_omitted = false;
    for vi in 0..total_val_params {
        if bit_is_set(&masks, vi) {
            saw_omitted = true;
        } else if saw_omitted && vi >= shape.param_name_count {
            return Err("missing parameter name for named argument");
        }
    }
    Ok(masks)
}

/// Scans every visible body, initializer, default expression, and annotation in `unit` ONCE
/// (`O(|unit|)`, fuel-bounded) to compute both `referenced` and `unrewritable` for all
/// candidate stubs in `specs`.
fn scan_unit_stub_calls(
    unit: &UnitAst,
    specs: &BTreeMap<MethodId, StubScanSpec>,
    fuel: &mut Fuel,
) -> UnitStubScan {
    fn visit_stmts(
        stmts: &[Stmt],
        owner: Option<MethodId>,
        specs: &BTreeMap<MethodId, StubScanSpec>,
        out: &mut UnitStubScan,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK {
            out.truncated = true;
            return;
        }
        for s in stmts {
            if fuel.consume(1).is_err() {
                out.truncated = true;
                return;
            }
            if let Stmt::CtorCall {
                ctor: Some(t),
                args,
                ..
            } = s
            {
                if owner != Some(*t) {
                    if let Some(spec) = specs.get(t) {
                        out.referenced.insert(*t);
                        if spec.kind != DefaultStubKind::Constructor
                            || try_positional_ctor_args_checked(args, spec.mask_count).is_err()
                        {
                            out.unrewritable.insert(*t);
                        }
                    }
                }
            }
            walk::stmt_parts(s, &mut |part| match part {
                walk::Part::Expr(e) => visit_expr(e, owner, specs, out, fuel, depth + 1),
                walk::Part::Stmts(list) => visit_stmts(list, owner, specs, out, fuel, depth + 1),
            });
        }
    }

    fn visit_expr(
        e: &Expr,
        owner: Option<MethodId>,
        specs: &BTreeMap<MethodId, StubScanSpec>,
        out: &mut UnitStubScan,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK || fuel.consume(1).is_err() {
            out.truncated = true;
            return;
        }
        match &e.kind {
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(t),
                args,
                ..
            } if owner != Some(*t) => {
                if let Some(spec) = specs.get(t) {
                    out.referenced.insert(*t);
                    let ok = spec.kind == DefaultStubKind::Function
                        && recv.is_none()
                        && check_fun_call_args_rewritable(
                            args,
                            FunCallShape {
                                mask_count: spec.mask_count,
                                target_is_static: spec.target_is_static,
                                target_is_extension: spec.target_is_extension,
                                ext_recv_nullable: spec.ext_recv_nullable,
                                cross_pkg_ext: spec.cross_pkg_ext,
                                param_name_count: spec.param_name_count,
                            },
                        )
                        .is_ok();
                    if !ok {
                        out.unrewritable.insert(*t);
                    }
                }
            }
            ExprKind::New {
                ctor: Some(t),
                args,
                body,
                ..
            } if owner != Some(*t) => {
                if let Some(spec) = specs.get(t) {
                    out.referenced.insert(*t);
                    let ok = spec.kind == DefaultStubKind::Constructor
                        && body.is_none()
                        && match try_positional_ctor_args_checked(args, spec.mask_count) {
                            Ok(_) => true,
                            Err(NAMED_CTOR_ARGS) => named_ctor_args_ok(args, spec),
                            Err(_) => false,
                        };
                    if !ok {
                        out.unrewritable.insert(*t);
                    }
                }
            }
            ExprKind::KCall(kc) => {
                if owner != Some(kc.target) && specs.contains_key(&kc.target) {
                    out.referenced.insert(kc.target);
                    out.unrewritable.insert(kc.target);
                }
            }
            ExprKind::MethodRef {
                method: Some(t), ..
            }
            | ExprKind::CallableRef {
                target: dexrs_ast::RefTarget::Method(t) | dexrs_ast::RefTarget::Ctor(t),
                ..
            } if owner != Some(*t) && specs.contains_key(t) => {
                out.referenced.insert(*t);
                out.unrewritable.insert(*t);
            }
            _ => {}
        }
        walk::expr_parts(e, &mut |part| match part {
            walk::Part::Expr(c) => visit_expr(c, owner, specs, out, fuel, depth + 1),
            walk::Part::Stmts(list) => visit_stmts(list, owner, specs, out, fuel, depth + 1),
        });
    }

    let mut out = UnitStubScan::default();
    if specs.is_empty() {
        return out;
    }
    for c in &unit.classes {
        if c.hidden.is_some() {
            continue;
        }
        for member in &c.members {
            match member {
                MemberAst::Method(m) => {
                    if m.hidden.is_some() {
                        continue;
                    }
                    visit_stmts(&m.body.stmts, Some(m.id), specs, &mut out, fuel, 0);
                    if let Some(kf) = &m.kotlin {
                        for p in &kf.params {
                            if let Some(def) = &p.default {
                                visit_expr(def, Some(m.id), specs, &mut out, fuel, 0);
                            }
                        }
                    }
                }
                MemberAst::Field(f) => {
                    if f.hidden.is_some() {
                        continue;
                    }
                    if let Some(init) = &f.init {
                        visit_expr(init, None, specs, &mut out, fuel, 0);
                    }
                }
                MemberAst::Synth(sm) => {
                    visit_stmts(&sm.body.stmts, None, specs, &mut out, fuel, 0);
                }
                MemberAst::Class(_) => {}
            }
        }
        if let Some(kd) = &c.kotlin {
            if let Some(primary) = &kd.primary {
                for p in &primary.params {
                    if let Some(def) = &p.default {
                        visit_expr(def, None, specs, &mut out, fuel, 0);
                    }
                }
                if let Some(del) = &primary.delegation {
                    for a in del {
                        visit_expr(a, None, specs, &mut out, fuel, 0);
                    }
                }
            }
            for prop in &kd.properties {
                if let Some(e) = &prop.init {
                    visit_expr(e, None, specs, &mut out, fuel, 0);
                }
                if let Some(e) = &prop.delegate {
                    visit_expr(e, None, specs, &mut out, fuel, 0);
                }
                if let Some(b) = &prop.get_body {
                    visit_stmts(&b.stmts, None, specs, &mut out, fuel, 0);
                }
                if let Some(b) = &prop.set_body {
                    visit_stmts(&b.stmts, None, specs, &mut out, fuel, 0);
                }
            }
            for init in &kd.init_order {
                if let KInit::Block(stmts) = init {
                    visit_stmts(stmts, None, specs, &mut out, fuel, 0);
                }
            }
        }
        for ec in &c.enum_constants {
            for a in &ec.args {
                visit_expr(a, None, specs, &mut out, fuel, 0);
            }
        }
        for (_, ec) in &c.named_enum_constants {
            for a in &ec.args {
                visit_expr(a, None, specs, &mut out, fuel, 0);
            }
        }
    }
    out
}

/// Extracts `(masks, handler_or_marker_is_null)` from the trailing `mask_count + 1` arguments
/// of a `$default` call.
fn extract_constant_masks(args: &[Expr], mask_count: usize) -> Option<Vec<i32>> {
    if args.len() < mask_count + 1 {
        return None;
    }
    let marker = args.last()?;
    if !matches!(marker.kind, ExprKind::Lit(Literal::Null)) {
        return None;
    }
    let mask_start = args.len() - 1 - mask_count;
    let mut masks = Vec::with_capacity(mask_count);
    for m in args.get(mask_start..args.len() - 1)? {
        let ExprKind::Lit(Literal::Int(v)) = m.kind else {
            return None;
        };
        masks.push(v);
    }
    Some(masks)
}

/// Whether `e` is a zero / false / null placeholder with no side effects (`docs/KOTLIN.md` §4.5).
fn is_zero_placeholder(mut e: &Expr) -> bool {
    for _ in 0..MAX_WALK {
        match &e.kind {
            ExprKind::Lit(
                Literal::Null
                | Literal::Bool(false)
                | Literal::Byte(0)
                | Literal::Short(0)
                | Literal::Char(0)
                | Literal::Int(0)
                | Literal::Long(0),
            ) => return true,
            ExprKind::Lit(Literal::Float(bits)) => return *bits == 0,
            ExprKind::Lit(Literal::Double(bits)) => return *bits == 0,
            ExprKind::Cast { e: inner, .. } => {
                e = inner;
            }
            _ => return false,
        }
    }
    false
}

fn bit_is_set(masks: &[i32], bit_idx: usize) -> bool {
    let word = bit_idx / 32;
    let bit = bit_idx % 32;
    masks
        .get(word)
        .is_some_and(|&m| ((m as u32) & (1u32 << bit)) != 0)
}

/// Builds a `StubScanSpec` for a same-unit `$default` function stub.
/// Number of JVM value parameters of `target` eligible for `$default` mask indexing (excluding
/// any trailing `Continuation` for suspend functions) when `KmFunction` metadata is absent.
fn jvm_default_val_param_count(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    target: MethodId,
) -> usize {
    let symbols = program.symbols();
    let Some(proto) = symbols
        .get_method(target)
        .and_then(|ms| symbols.get_proto(ms.proto))
    else {
        return 0;
    };
    let n = proto.params.len();
    let rt = planned.program.runtime();
    let cont_types = rt.types(RuntimeRole::Continuation);
    let is_suspend = proto.params.last().is_some_and(|&t| {
        cont_types.contains(&t)
            || rt.machine_bases().contains(&t)
            || cont_types
                .iter()
                .any(|&ct| program.is_subtype(t, ct) == dexrs_model::Subtype::Yes)
    });
    n.saturating_sub(usize::from(is_suspend))
}

fn fun_stub_scan_spec(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    caller_pkg: &str,
    ds: DefaultStub,
    target_is_static: bool,
    in_unit_target: Option<&MethodAst>,
) -> StubScanSpec {
    let km_fn = planned
        .program
        .decl_of_method(ds.target)
        .and_then(|d| planned.program.index().function(d));
    let (target_is_extension, ext_recv_nullable, param_name_count) = if let Some(f) = km_fn {
        (
            f.receiver_parameter_type.is_some(),
            f.receiver_parameter_type
                .as_ref()
                .is_some_and(|rt| rt.flags.is_nullable()),
            f.value_parameters.len(),
        )
    } else if let Some(kf) = in_unit_target.and_then(|t| t.kotlin.as_deref()) {
        (
            kf.receiver_local.is_some(),
            kf.receiver.as_ref().is_some_and(|r| r.nullable),
            kf.params.len(),
        )
    } else {
        (
            false,
            false,
            jvm_default_val_param_count(program, planned, ds.target),
        )
    };
    let symbols = program.symbols();
    let cross_pkg_ext = target_is_extension
        && target_is_static
        && symbols.get_method(ds.target).is_some_and(|ms| {
            let tpkg = package_of_desc(symbols.type_desc(ms.class));
            tpkg != caller_pkg && !is_kotlin_default_imported_pkg(tpkg)
        });
    StubScanSpec {
        kind: DefaultStubKind::Function,
        mask_count: ds.mask_count as usize,
        target_is_static,
        target_is_extension,
        ext_recv_nullable,
        cross_pkg_ext,
        param_name_count,
    }
}

impl Pass for DefaultFunctionPass {
    fn name(&self) -> &'static str {
        "$default function"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let symbols = facts.symbols();
        let caller_pkg = unit_package(symbols, unit).to_owned();
        let mut changed = false;

        // Collect all candidate `$default` function stubs in this unit and clear refusals once
        // per class (so multi-stub classes keep every stub's refusal log).
        let mut stubs_to_check: Vec<(usize, DefaultStub)> = Vec::new();
        let mut scan_specs: BTreeMap<MethodId, StubScanSpec> = BTreeMap::new();
        for (ci, class) in unit.classes.iter_mut().enumerate() {
            if class.hidden.is_some() {
                continue;
            }
            clear_refusals(&mut class.kotlin_log, "$default function");
            for m in class.methods() {
                if m.hidden.is_some() {
                    continue;
                }
                if let Some(ds) = planned.program.facts().default_stub(m.id) {
                    if ds.kind == DefaultStubKind::Function {
                        let target_m = class.methods().find(|t| t.id == ds.target);
                        let target_is_static = target_m.is_some_and(|t| t.kind.is_static());
                        scan_specs.insert(
                            ds.stub,
                            fun_stub_scan_spec(
                                facts.program,
                                planned,
                                &caller_pkg,
                                ds,
                                target_is_static,
                                target_m,
                            ),
                        );
                        stubs_to_check.push((ci, ds));
                    }
                }
            }
        }
        if stubs_to_check.is_empty() {
            return false;
        }

        // Single O(|unit_AST|) fuel-bounded scan over the entire unit.
        let scan = scan_unit_stub_calls(unit, &scan_specs, fuel);

        for (ci, ds) in stubs_to_check {
            if fuel.consume(1).is_err() {
                break;
            }
            if scan.has_unrewritable(ds.stub) {
                if let Some(class) = unit.classes.get_mut(ci) {
                    class.kotlin_log.push((
                        "$default function",
                        KLog::Refused("call site is not rewritable".into()),
                    ));
                }
                continue;
            }

            let still_called = scan.is_referenced(ds.stub);

            let Some(class) = unit.classes.get_mut(ci) else {
                continue;
            };

            // Find stub and target methods inside this class.
            let stub_pos = class
                .members
                .iter()
                .position(|mem| matches!(mem, MemberAst::Method(m) if m.id == ds.stub));
            let target_pos = class
                .members
                .iter()
                .position(|mem| matches!(mem, MemberAst::Method(m) if m.id == ds.target));
            let (Some(stub_pos), Some(target_pos)) = (stub_pos, target_pos) else {
                continue;
            };
            if stub_pos == target_pos {
                continue;
            }

            let (
                target_is_static,
                target_is_non_final,
                target_has_kotlin_decl,
                target_param_locals,
                target_param_tys,
            ) = {
                let Some(MemberAst::Method(t)) = class.members.get(target_pos) else {
                    continue;
                };
                if t.hidden.is_some() {
                    continue;
                }
                let is_static = t.kind.is_static();
                let is_non_final = !is_static
                    && !t.access.is_final()
                    && !t.access.is_private()
                    && (!class.access.is_final() || class.kind.is_interface());
                let plocs: Vec<LocalId> = t.params.iter().map(|p| p.local).collect();
                let ptys: Vec<JType> = t
                    .params
                    .iter()
                    .map(|p| t.body.local(p.local).map_or(JType::Null, |d| d.ty.clone()))
                    .collect();
                (is_static, is_non_final, t.kotlin.is_some(), plocs, ptys)
            };

            let target_is_value_static = target_is_static
                && planned.program.metadata(class.id).is_some_and(|m| {
                    matches!(
                        &m.metadata,
                        crate::metadata::KotlinMetadata::Class(k) if k.flags.is_value()
                    )
                });
            // For a value-class static `-impl` member, wait until K2a's `ValueClassPass` builds
            // `target.kotlin` (with `$this` stripped from `kf.params`) so indices match cleanly.
            if target_is_value_static && !target_has_kotlin_decl {
                continue;
            }
            let target_has_ext = planned
                .program
                .decl_of_method(ds.target)
                .and_then(|d| planned.program.index().function(d))
                .is_some_and(|f| f.receiver_parameter_type.is_some())
                || matches!(
                    class.members.get(target_pos),
                    Some(MemberAst::Method(t))
                        if t.kotlin.as_deref().is_some_and(|kf| kf.receiver_local.is_some())
                );
            let ext_off = usize::from(target_has_ext) + usize::from(target_is_value_static);

            let (parsed, stub_recv_local, stub_val_params) = {
                let Some(MemberAst::Method(s)) = class.members.get(stub_pos) else {
                    continue;
                };
                let parsed = parse_default_stub(symbols, s, ds, target_is_static, ext_off);
                let recv_off = usize::from(!target_is_static);
                let mask_start = s.params.len().saturating_sub(1 + ds.mask_count as usize);
                let rl = if recv_off == 1 {
                    s.params.first().map(|p| p.local)
                } else {
                    None
                };
                let vps: Vec<LocalId> = s
                    .params
                    .get(recv_off..mask_start)
                    .unwrap_or(&[])
                    .iter()
                    .map(|p| p.local)
                    .collect();
                (parsed, rl, vps)
            };

            let parsed = match parsed {
                Ok(p) => p,
                Err(why) => {
                    class
                        .kotlin_log
                        .push(("$default function", KLog::Refused(why.into())));
                    continue;
                }
            };

            // §4.5: super-call check present iff non-final member (allow missing under R8
            // when the class is final or method is final/static; refuse unexpected guard on
            // final/static target).
            if parsed.has_super_guard && !target_is_non_final {
                class.kotlin_log.push((
                    "$default function",
                    KLog::Refused("unexpected super-call guard on final/static target".into()),
                ));
                continue;
            }

            // Remap and coerce every default expression. For value-class `-impl` statics, treat
            // `stub_val_params[0]` (`$this`, unboxed) as a disallowed receiver local so we never
            // leave an undeclared `$this` local in the value class's default expression.
            let effective_recv_local = if target_is_value_static {
                stub_val_params.first().copied()
            } else {
                stub_recv_local
            };
            let mut remapped: BTreeMap<usize, Expr> = BTreeMap::new();
            let mut remap_err: Option<&'static str> = None;
            for (pidx, mut expr) in parsed.defaults {
                if let Some(pty) = target_param_tys.get(pidx) {
                    coerce_default_literal(&mut expr, pty);
                }
                if let Err(why) = remap_default_expr(
                    &mut expr,
                    pidx,
                    effective_recv_local,
                    !target_is_static,
                    &stub_val_params,
                    &target_param_locals,
                    0,
                ) {
                    remap_err = Some(why);
                    break;
                }
                remapped.insert(pidx, expr);
            }
            if let Some(why) = remap_err {
                class
                    .kotlin_log
                    .push(("$default function", KLog::Refused(why.into())));
                continue;
            }

            // Attach defaults onto `target.kotlin` (creating `KotlinFunDecl` if needed).
            // Reuse `ext_off` computed above (which accounts for both extension receivers and
            // value-class `$this`) when indexing `kf.params`.
            let mut placeholder = MemberAst::Class(ClassId(u32::MAX));
            if let Some(slot) = class.members.get_mut(target_pos) {
                std::mem::swap(slot, &mut placeholder);
            }
            let mut defaults_attached = false;
            let mut all_defaults_present = remapped.is_empty();
            if let MemberAst::Method(ref mut target) = placeholder {
                ensure_method_kotlin_decl(facts.program, planned, class, target);
                if let Some(kf) = &mut target.kotlin {
                    let suspend_extra = usize::from(kf.modifiers.flags.contains(KFlags::SUSPEND));
                    let param_len_ok = kf.params.len() + ext_off == target_param_locals.len()
                        || (suspend_extra == 1
                            && kf.params.len() + ext_off + 1 == target_param_locals.len());
                    if param_len_ok {
                        let mut matched_all = true;
                        for (jvm_idx, def_expr) in remapped {
                            if jvm_idx < ext_off {
                                continue;
                            }
                            if let Some(kp) = kf.params.get_mut(jvm_idx - ext_off) {
                                if kp.default.is_none() {
                                    kp.default = Some(def_expr);
                                    defaults_attached = true;
                                }
                            } else {
                                matched_all = false;
                            }
                        }
                        all_defaults_present = matched_all;
                    }
                }
            }
            if let Some(slot) = class.members.get_mut(target_pos) {
                std::mem::swap(slot, &mut placeholder);
            }

            if defaults_attached {
                changed = true;
            }
            // Hide the stub once no printed body in this unit still calls it (§4.5), and only
            // when every default expression is actually attached to `target.kotlin`.
            if !still_called && all_defaults_present {
                if let Some(MemberAst::Method(stub_m)) = class.members.get_mut(stub_pos) {
                    stub_m.hidden = Some(HiddenReason::new(HideKind::Kotlin(
                        KotlinHide::DefaultStub { target: ds.target },
                    )));
                    class.kotlin_log.push(("$default function", KLog::Rewrite));
                    changed = true;
                }
            }
        }
        changed
    }
}

/// Target emitted when a `$default` call stub is rewritten.
enum CallStubTarget {
    /// Target method is present in DEX `symbols` (emits `ExprKind::KCall`).
    Method(MethodId),
    /// External library top-level facade function not in DEX `symbols` (emits `ExprKind::SynthCall`).
    TopLevel { class: TypeId, fq_name: Box<str> },
    /// External library instance/interface method not in DEX `symbols` (emits `ExprKind::ExternCall`).
    Extern {
        class: TypeId,
        name: Box<str>,
        descriptor: Box<str>,
        kind: InvokeKind,
    },
}

/// Information needed to rewrite a call to a `$default` function stub (program or library).
struct CallStubInfo {
    target: CallStubTarget,
    target_is_static: bool,
    target_is_extension: bool,
    ext_recv_nullable: bool,
    cross_pkg_ext: bool,
    target_invoke_kind: InvokeKind,
    mask_count: usize,
    param_names: Vec<Box<str>>,
}

/// Validates at IR level whether a cross-unit program `$default` stub is cleanly foldable
/// (acyclic CFG, no exception handlers, calls `ds.target`, no unexpected super-call guard on
/// final/static targets, and for constructors, target is the class's primary constructor).
fn ir_default_stub_is_foldable(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    facts: &UnitFacts<'_>,
    ds: DefaultStub,
    fuel: &mut Fuel,
) -> bool {
    let Some((target_cls, target_m)) = program.method_def(ds.target) else {
        return false;
    };
    let Some(t_def) = target_cls.methods.get(target_m) else {
        return false;
    };
    let target_is_kotlin = match facts.plan.unit_of(target_cls.id) {
        Some(u) => planned.units.is_kotlin_unit(u),
        None => planned.program.is_kotlin_class(target_cls.id),
    };
    if !target_is_kotlin {
        return false;
    }
    if ds.kind == DefaultStubKind::Constructor {
        // DefaultConstructorPass exposes defaults on the class's primary constructor
        // (`dexrs-ast` `kt_constructor` does not print `KParam.default` on secondary ctors).
        let is_primary = if let Some(meta) = planned.program.metadata(target_cls.id) {
            let crate::metadata::KotlinMetadata::Class(kc) = &meta.metadata else {
                return false;
            };
            let symbols = program.symbols();
            let Some(tsym) = symbols.get_method(ds.target) else {
                return false;
            };
            let Some(tproto) = symbols.get_proto(tsym.proto) else {
                return false;
            };
            let mut desc = String::from("(");
            for &p in &tproto.params {
                desc.push_str(symbols.type_desc(p));
            }
            desc.push(')');
            desc.push_str(symbols.type_desc(tproto.ret));
            kc.constructors.iter().any(|c| {
                !c.flags.is_secondary()
                    && c.signature.as_ref().is_some_and(|s| s.descriptor == desc)
            })
        } else {
            // Metadata-less class: treat `ds.target` as primary iff it is the sole non-synthetic
            // constructor of `target_cls`.
            let symbols = program.symbols();
            target_cls
                .methods
                .iter()
                .filter(|m| {
                    !m.access.is_static()
                        && !m.access.is_synthetic()
                        && symbols.get_string(symbols.method(m.id).name) == Some("<init>")
                })
                .count()
                == 1
        };
        if !is_primary {
            return false;
        }
    }

    let Some(ir) = (facts.lift_other)(ds.stub) else {
        return false;
    };
    let cost = (ir.insts.len() as u64).max(1);
    if fuel.consume(cost).is_err() {
        return false;
    }
    if !ir.meta.tries.is_empty() || ir.blocks.is_empty() {
        return false;
    }
    // Check CFG acyclicity (3-color iterative DFS) so stubs with loops/merged handlers are refused.
    let n = ir.blocks.len();
    let mut color = vec![0u8; n]; // 0 = white, 1 = gray, 2 = black
    let mut stack: Vec<(usize, bool)> = vec![(0, false)];
    while let Some((bidx, leaving)) = stack.pop() {
        if fuel.consume(1).is_err() {
            return false;
        }
        if leaving {
            if let Some(slot) = color.get_mut(bidx) {
                *slot = 2;
            }
            continue;
        }
        match color.get(bidx).copied() {
            Some(2) => continue,
            Some(1) | None => return false,
            Some(_) => {}
        }
        if let Some(slot) = color.get_mut(bidx) {
            *slot = 1;
        }
        stack.push((bidx, true));
        if let Some(blk) = ir.blocks.get(bidx) {
            for succ in &blk.succs {
                let sidx = succ.block.index();
                match color.get(sidx).copied() {
                    Some(1) => return false,
                    Some(0) => stack.push((sidx, false)),
                    _ => {}
                }
            }
        }
    }

    let target_is_static = t_def.access.is_static();
    let target_is_non_final = !target_is_static
        && !t_def.access.is_final()
        && !t_def.access.is_private()
        && (!target_cls.access.is_final() || target_cls.access.is_interface());
    let symbols = program.symbols();
    let uoe_ty = symbols.lookup_type("Ljava/lang/UnsupportedOperationException;");

    let mut target_calls = 0usize;
    let mut target_call_args: Option<Vec<ValueId>> = None;
    for inst in &ir.insts {
        match inst.op {
            Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } if m == ds.target => {
                target_calls += 1;
                target_call_args = Some(ir.operands_of(args).to_vec());
            }
            Op::NewInstance { ty, .. }
                if ds.kind == DefaultStubKind::Function
                    && !target_is_non_final
                    && Some(ty) == uoe_ty =>
            {
                // Unexpected super-call guard on final/static target -> DefaultFunctionPass refuses.
                return false;
            }
            _ => {}
        }
    }
    if target_calls != 1 {
        return false;
    }
    // For metadata-less `$default` functions, verify mask bit indices match `ext_off = 0` so we
    // never misalign calls to metadata-stripped extension functions or value-class `-impl` statics.
    if ds.kind == DefaultStubKind::Function && planned.program.decl_of_method(ds.target).is_none() {
        let Some(call_args) = target_call_args else {
            return false;
        };
        let mask_count = ds.mask_count as usize;
        let Some(mask_start) = ir.params.len().checked_sub(1 + mask_count) else {
            return false;
        };
        let recv_off = usize::from(!target_is_static);
        let mask_params: &[ValueId] = ir
            .params
            .get(mask_start..mask_start + mask_count)
            .unwrap_or(&[]);
        let const_i32 = |v: ValueId| -> Option<i32> {
            let di = ir.value(v)?.def.inst()?;
            match ir.inst(di)?.op {
                Op::Const {
                    value: ConstValue::I32(n),
                    ..
                } => Some(n),
                _ => None,
            }
        };
        for inst in &ir.insts {
            if let Op::Binary {
                op: BinOp::And,
                lhs,
                rhs,
                ..
            } = inst.op
            {
                for (w, &mp) in mask_params.iter().enumerate() {
                    let bit = if lhs == mp {
                        const_i32(rhs)
                    } else if rhs == mp {
                        const_i32(lhs)
                    } else {
                        None
                    };
                    if let Some(bval) = bit.and_then(single_bit_index) {
                        let pidx = w * 32 + bval as usize;
                        let Some(&orig_param) = ir.params.get(recv_off + pidx) else {
                            return false;
                        };
                        let Some(&passed_arg) = call_args.get(recv_off + pidx) else {
                            return false;
                        };
                        if passed_arg == orig_param {
                            return false;
                        }
                    }
                }
            }
        }
    }
    true
}

fn resolve_fun_stub_for_call(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    facts: &UnitFacts<'_>,
    unit: &UnitAst,
    stub: MethodId,
    fuel: &mut Fuel,
) -> Option<CallStubInfo> {
    let symbols = program.symbols();
    let caller_pkg = unit_package(symbols, unit);
    // 1. Program `$default` stub from `ProgramFacts`.
    if let Some(ds) = planned.program.facts().default_stub(stub) {
        if ds.kind != DefaultStubKind::Function {
            return None;
        }
        // Cross-unit check (§1.2): target's unit must be Kotlin and stub must be foldable.
        let (target_cls, target_def) = program.method_def(ds.target)?;
        let t_def = target_cls.methods.get(target_def)?;
        let target_is_static = t_def.access.is_static();
        let target_in_unit = unit.classes.iter().any(|c| c.id == target_cls.id);
        if target_in_unit {
            // Same unit: only rewrite calls if defaults were attached to `target`.
            let target_has_defaults = unit.classes.iter().any(|c| {
                c.methods().any(|m| {
                    m.id == ds.target
                        && m.kotlin
                            .as_ref()
                            .is_some_and(|kf| kf.params.iter().any(|p| p.default.is_some()))
                })
            });
            if !target_has_defaults {
                return None;
            }
        } else if !ir_default_stub_is_foldable(program, planned, facts, ds, fuel) {
            return None;
        }
        let target_invoke_kind = if target_is_static {
            InvokeKind::Static
        } else if target_cls.access.is_interface() {
            InvokeKind::Interface
        } else if t_def.access.is_private() {
            InvokeKind::Direct
        } else {
            InvokeKind::Virtual
        };
        let km_fn = planned
            .program
            .decl_of_method(ds.target)
            .and_then(|d| planned.program.index().function(d));
        let (target_is_extension, ext_recv_nullable, param_names) = if let Some(f) = km_fn {
            (
                f.receiver_parameter_type.is_some(),
                f.receiver_parameter_type
                    .as_ref()
                    .is_some_and(|rt| rt.flags.is_nullable()),
                f.value_parameters
                    .iter()
                    .map(|p| p.name.clone().into_boxed_str())
                    .collect(),
            )
        } else if let Some(kf) = target_in_unit
            .then(|| {
                unit.classes
                    .iter()
                    .flat_map(ClassAst::methods)
                    .find(|m| m.id == ds.target)
                    .and_then(|m| m.kotlin.as_deref())
            })
            .flatten()
        {
            (
                kf.receiver_local.is_some(),
                kf.receiver.as_ref().is_some_and(|r| r.nullable),
                kf.params.iter().map(|p| p.name.clone()).collect(),
            )
        } else {
            let val_count = jvm_default_val_param_count(program, planned, ds.target);
            (
                false,
                false,
                (0..val_count)
                    .map(|vi| format!("p{vi}").into_boxed_str())
                    .collect(),
            )
        };
        let _ = (
            caller_pkg,
            package_of_desc(symbols.type_desc(target_cls.ty)),
        );
        return Some(CallStubInfo {
            target: CallStubTarget::Method(ds.target),
            target_is_static,
            target_is_extension,
            ext_recv_nullable,
            cross_pkg_ext: false,
            target_invoke_kind,
            mask_count: ds.mask_count as usize,
            param_names,
        });
    }

    // 2. Library `$default` stub (e.g. `CollectionsKt.joinToString$default`,
    // `StringsKt.contains$default`, `Pair.copy$default`, `ChannelKt.Channel$default`,
    // `SendChannel$DefaultImpls.close$default`, `BuildersKt.launch$default`).
    let sym = symbols.get_method(stub)?;
    let sname = symbols.get_string(sym.name)?;
    let base_name = sname.strip_suffix("$default")?;
    let proto = symbols.get_proto(sym.proto)?;
    let int_ty = symbols.lookup_type("I")?;
    let obj_ty = program.object_type();
    if proto.params.len() < 2 || proto.params.last() != Some(&obj_ty) {
        return None;
    }
    let trailing_ints = proto
        .params
        .get(..proto.params.len() - 1)
        .unwrap_or(&[])
        .iter()
        .rev()
        .take_while(|&&t| t == int_ty)
        .count();
    if trailing_ints == 0 {
        return None;
    }
    let class_desc = symbols.type_desc(sym.class);
    let (owner_ty, is_default_impls) = if let Some(stem) = class_desc
        .strip_prefix('L')
        .and_then(|d| d.strip_suffix("$DefaultImpls;"))
    {
        let iface_desc = format!("L{stem};");
        (symbols.lookup_type(&iface_desc)?, true)
    } else {
        (sym.class, false)
    };
    let lib = planned.program.library();
    let meta = lib.metadata(owner_ty)?;
    let target_pkg = package_of_desc(symbols.type_desc(owner_ty));

    // Helper: builds JVM method descriptor for `params` + `ret` from `symbols`.
    let build_desc = |params: &[TypeId], ret: TypeId| -> String {
        let mut d = String::from("(");
        for &p in params {
            d.push_str(symbols.type_desc(p));
        }
        d.push(')');
        d.push_str(symbols.type_desc(ret));
        d
    };

    // 2a. Direct metadata functions on `Class`, `FileFacade`, or `MultiFileClassPart`.
    let fns = crate::plan::index::functions(&meta.metadata);
    for f in fns {
        let Some(sig) = f.signature.as_ref() else {
            continue;
        };
        if sig.name != base_name {
            continue;
        }
        // Match target descriptor prefix against stub params (with or without dispatch receiver).
        let is_instance = (is_default_impls
            || matches!(meta.metadata, crate::metadata::KotlinMetadata::Class(_)))
            && proto.params.first() == Some(&owner_ty)
            && !f.flags.is_external();
        let recv_off = usize::from(is_instance);
        let ext_off = usize::from(f.receiver_parameter_type.is_some());
        let expected_val_count = f.value_parameters.len() + ext_off;
        // Kotlinc computes mask words from `value_parameters.len()` (excluding receiver(s)).
        let expected_masks = f.value_parameters.len().div_ceil(32).max(1);
        if proto.params.len() != recv_off + expected_val_count + expected_masks + 1 {
            continue;
        }
        let Some(prefix_params) = proto.params.get(recv_off..recv_off + expected_val_count) else {
            continue;
        };
        let prefix_desc = build_desc(prefix_params, proto.ret);
        if prefix_desc != sig.descriptor {
            continue;
        }
        let kind = if is_default_impls {
            InvokeKind::Interface
        } else if is_instance {
            InvokeKind::Virtual
        } else {
            InvokeKind::Static
        };
        let target = if let Some(tid) =
            find_method_in_symbols(symbols, owner_ty, base_name, &sig.descriptor)
        {
            CallStubTarget::Method(tid)
        } else if !is_instance
            && matches!(
                meta.metadata,
                crate::metadata::KotlinMetadata::FileFacade(_)
                    | crate::metadata::KotlinMetadata::MultiFileClassPart { .. }
            )
            && lib.declares_method(owner_ty, base_name, &sig.descriptor)
        {
            let pkg_dotted = target_pkg.replace('/', ".");
            let fq = if pkg_dotted.is_empty() {
                base_name.to_owned()
            } else {
                format!("{pkg_dotted}.{base_name}")
            };
            CallStubTarget::TopLevel {
                class: owner_ty,
                fq_name: fq.into_boxed_str(),
            }
        } else if is_instance && lib.declares_method(owner_ty, base_name, &sig.descriptor) {
            CallStubTarget::Extern {
                class: owner_ty,
                name: base_name.into(),
                descriptor: sig.descriptor.clone().into_boxed_str(),
                kind,
            }
        } else {
            continue;
        };
        let target_is_extension = f.receiver_parameter_type.is_some();
        let ext_recv_nullable = f
            .receiver_parameter_type
            .as_ref()
            .is_some_and(|rt| rt.flags.is_nullable());
        return Some(CallStubInfo {
            target,
            target_is_static: !is_instance,
            target_is_extension,
            ext_recv_nullable,
            cross_pkg_ext: false,
            target_invoke_kind: kind,
            mask_count: expected_masks,
            param_names: f
                .value_parameters
                .iter()
                .map(|p| p.name.clone().into_boxed_str())
                .collect(),
        });
    }

    // 2b. `MultiFileClassFacade` (e.g. `kotlinx.coroutines.BuildersKt`, `ProduceKt`, `FlowKt`)
    // whose target signature is verified present in the loaded library jar.
    if matches!(
        meta.metadata,
        crate::metadata::KotlinMetadata::MultiFileClassFacade(_)
    ) {
        let mask_count = 1usize;
        if let Some(val_params) = proto
            .params
            .len()
            .checked_sub(mask_count + 1)
            .filter(|&n| n > 0)
            .and_then(|n| proto.params.get(..n))
        {
            let target_desc = build_desc(val_params, proto.ret);
            if lib.declares_method(owner_ty, base_name, &target_desc) {
                if let Some(tid) =
                    find_method_in_symbols(symbols, owner_ty, base_name, &target_desc)
                {
                    if let Some(f) = lib.method(tid).and_then(|d| lib.function(d)) {
                        return Some(CallStubInfo {
                            target: CallStubTarget::Method(tid),
                            target_is_static: true,
                            target_is_extension: f.receiver_parameter_type.is_some(),
                            ext_recv_nullable: f
                                .receiver_parameter_type
                                .as_ref()
                                .is_some_and(|rt| rt.flags.is_nullable()),
                            cross_pkg_ext: false,
                            target_invoke_kind: InvokeKind::Static,
                            mask_count: f.value_parameters.len().div_ceil(32).max(1),
                            param_names: f
                                .value_parameters
                                .iter()
                                .map(|p| p.name.clone().into_boxed_str())
                                .collect(),
                        });
                    }
                }
                let known_coro: Option<(bool, &[&str])> = match (
                    class_desc,
                    base_name,
                    target_desc.as_str(),
                ) {
                    (
                        "Lkotlinx/coroutines/BuildersKt;",
                        "launch",
                        "(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;)Lkotlinx/coroutines/Job;",
                    )
                    | (
                        "Lkotlinx/coroutines/BuildersKt;",
                        "async",
                        "(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;)Lkotlinx/coroutines/Deferred;",
                    ) => Some((true, &["context", "start", "block"])),
                    (
                        "Lkotlinx/coroutines/BuildersKt;",
                        "runBlocking",
                        "(Lkotlin/coroutines/CoroutineContext;Lkotlin/jvm/functions/Function2;)Ljava/lang/Object;",
                    ) => Some((false, &["context", "block"])),
                    (
                        "Lkotlinx/coroutines/channels/ProduceKt;",
                        "produce",
                        "(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;ILkotlin/jvm/functions/Function2;)Lkotlinx/coroutines/channels/ReceiveChannel;",
                    ) => Some((true, &["context", "capacity", "block"])),
                    _ => None,
                };
                if let Some((is_ext, pnames)) = known_coro {
                    let pkg_dotted = target_pkg.replace('/', ".");
                    let fq = if pkg_dotted.is_empty() {
                        base_name.to_owned()
                    } else {
                        format!("{pkg_dotted}.{base_name}")
                    };
                    return Some(CallStubInfo {
                        target: CallStubTarget::TopLevel {
                            class: owner_ty,
                            fq_name: fq.into_boxed_str(),
                        },
                        target_is_static: true,
                        target_is_extension: is_ext,
                        ext_recv_nullable: false,
                        cross_pkg_ext: false,
                        target_invoke_kind: InvokeKind::Static,
                        mask_count: 1,
                        param_names: pnames.iter().map(|&n| n.into()).collect(),
                    });
                }
            }
        }
    }
    None
}

fn find_method_in_symbols(
    symbols: &Symbols,
    class: TypeId,
    name: &str,
    desc: &str,
) -> Option<MethodId> {
    let proto = symbols.lookup_proto_desc(desc)?;
    symbols.lookup_method(class, name, proto)
}

struct DefaultCallCx<'a> {
    program: &'a Program<'a>,
    planned: &'a KotlinPlanned,
    /// Pre-resolved function stubs callable in this unit.
    fun_stubs: &'a BTreeMap<MethodId, CallStubInfo>,
    /// Pre-resolved constructor stubs callable in this unit (`(stub -> (target, mask_count))`).
    ctor_stubs: &'a BTreeMap<MethodId, CtorStubInfo>,
    fuel: &'a mut Fuel,
    log: &'a mut Vec<(&'static str, KLog)>,
    changed: bool,
}

impl DefaultCallCx<'_> {
    fn rewrite_stmts(&mut self, stmts: &mut [Stmt], depth: usize) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        for s in stmts {
            if self.fuel.consume(1).is_err() {
                return;
            }
            // Also rewrite `Stmt::CtorCall` calling a `$default` constructor with trailing
            // positional defaults!
            if let Stmt::CtorCall {
                ctor: Some(target),
                args,
                ..
            } = s
            {
                for a in args.iter_mut() {
                    self.rewrite_expr(a, depth + 1);
                }
                if let Some(&CtorStubInfo {
                    target: real_target,
                    mask_count,
                    ..
                }) = self.ctor_stubs.get(target)
                {
                    if let Some(new_args) = try_positional_ctor_args(args, mask_count) {
                        *target = real_target;
                        *args = new_args;
                        self.log.push(("$default call", KLog::Rewrite));
                        self.changed = true;
                    }
                }
                continue;
            }
            stmt_for_each_expr_mut(s, |e| self.rewrite_expr(e, depth + 1));
            stmt_for_each_child_list_mut(s, &mut |list| self.rewrite_stmts(list, depth + 1));
        }
    }

    fn rewrite_block(&mut self, block: &mut KBlock, depth: usize) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        self.rewrite_stmts(&mut block.stmts, depth + 1);
        if let Some(v) = &mut block.value {
            self.rewrite_expr(v, depth + 1);
        }
    }

    fn rewrite_expr(&mut self, e: &mut Expr, depth: usize) {
        if depth >= MAX_WALK || self.fuel.consume(1).is_err() {
            return;
        }
        e.for_each_child_mut(|c| self.rewrite_expr(c, depth + 1));
        e.for_each_block_mut(|b| self.rewrite_block(b, depth + 1));
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &mut e.kind
        {
            self.rewrite_stmts(stmts, depth + 1);
        }

        // 1. `$default` function call.
        if let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(stub),
            args,
            ..
        } = &e.kind
        {
            if let Some(info) = self.fun_stubs.get(stub) {
                match self.try_rewrite_fun_call(e, *stub, info) {
                    Ok(()) => {
                        self.log.push(("$default call", KLog::Rewrite));
                        self.changed = true;
                    }
                    Err(why) => {
                        self.log.push(("$default call", KLog::Refused(why.into())));
                    }
                }
                return;
            }
            let _ = args;
        }

        // 2. `$default` constructor call (`new C(args.., mask.., null)`).
        if let ExprKind::New {
            ctor: Some(stub),
            args,
            body: None,
            ..
        } = &mut e.kind
        {
            if let Some(info) = self.ctor_stubs.get(stub) {
                let real_target = info.target;
                match try_positional_ctor_args_checked(args, info.mask_count) {
                    Ok(new_args) => {
                        *stub = real_target;
                        *args = new_args;
                        self.log.push(("$default call", KLog::Rewrite));
                        self.changed = true;
                    }
                    Err(NAMED_CTOR_ARGS) => match named_ctor_args(args, info) {
                        Ok((kargs, masks)) => {
                            let stub = *stub;
                            let prov = e.prov;
                            let ty = e.ty.clone();
                            let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
                            let ExprKind::New {
                                outer, ty: new_ty, ..
                            } = owned.kind
                            else {
                                return;
                            };
                            *e = Expr::new(
                                ExprKind::KNew(Box::new(KNew {
                                    outer: outer.map(|o| *o),
                                    ty: new_ty,
                                    ctor: real_target,
                                    args: kargs,
                                    default: Some(DefaultCall { stub, masks }),
                                })),
                                ty,
                                prov,
                            );
                            self.log.push(("$default call", KLog::Rewrite));
                            self.changed = true;
                        }
                        Err(why) => {
                            self.log.push(("$default call", KLog::Refused(why.into())));
                        }
                    },
                    Err(why) => {
                        self.log.push(("$default call", KLog::Refused(why.into())));
                    }
                }
            }
        }
    }

    fn try_rewrite_fun_call(
        &self,
        e: &mut Expr,
        stub: MethodId,
        info: &CallStubInfo,
    ) -> Result<(), &'static str> {
        let ExprKind::Call { args, .. } = &e.kind else {
            return Err("not a call");
        };
        let masks = check_fun_call_args_rewritable(
            args,
            FunCallShape {
                mask_count: info.mask_count,
                target_is_static: info.target_is_static,
                target_is_extension: info.target_is_extension,
                ext_recv_nullable: info.ext_recv_nullable,
                cross_pkg_ext: info.cross_pkg_ext,
                param_name_count: info.param_names.len(),
            },
        )?;
        let recv_off = usize::from(!info.target_is_static);
        let ext_off = usize::from(info.target_is_extension);
        let val_end = args.len() - 1 - info.mask_count;
        let total_val_params = val_end - recv_off - ext_off;
        let mut saw_omitted = false;
        let mut needs_name = vec![false; total_val_params];
        for (vi, need) in needs_name.iter_mut().enumerate() {
            if bit_is_set(&masks, vi) {
                saw_omitted = true;
            } else if saw_omitted {
                *need = true;
            }
        }

        // For `TopLevel` / `Extern` targets (which cannot carry named arguments), check before
        // taking ownership of `e` that any non-trailing kept argument is only a trailing suspend
        // lambda (for `TopLevel`).
        match &info.target {
            CallStubTarget::Method(_) => {}
            CallStubTarget::TopLevel { .. } => {
                let mut kept_indices: Vec<usize> = Vec::new();
                for vi in 0..total_val_params {
                    if !bit_is_set(&masks, vi) {
                        kept_indices.push(vi);
                    }
                }
                let ok = kept_indices.iter().enumerate().all(|(pos, &vi)| {
                    if needs_name.get(vi).copied().unwrap_or(false) {
                        pos + 1 == kept_indices.len()
                            && vi + 1 == total_val_params
                            && args.get(recv_off + ext_off + vi).is_some_and(|a| {
                                matches!(&walk::strip_casts(a).kind, ExprKind::KLambda(_))
                            })
                    } else {
                        true
                    }
                });
                if !ok {
                    return Err("named argument on external library $default call");
                }
            }
            CallStubTarget::Extern { .. } => {
                if needs_name.iter().any(|&n| n) {
                    return Err("named argument on external library $default call");
                }
            }
        }

        let prov = e.prov;
        let ty = e.ty.clone();
        let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
        let ExprKind::Call { mut args, .. } = owned.kind else {
            return Err("not a call");
        };
        args.truncate(val_end);
        let mut iter = args.into_iter();
        let recv = if recv_off == 1 || ext_off == 1 {
            iter.next()
        } else {
            None
        };
        let kind = if ext_off == 1 && recv_off == 0 {
            InvokeKind::Virtual
        } else {
            info.target_invoke_kind
        };

        let _ = (self.program, self.planned);
        match &info.target {
            CallStubTarget::Method(target_id) => {
                let mut kargs = Vec::new();
                for (vi, arg) in iter.enumerate() {
                    if bit_is_set(&masks, vi) {
                        continue;
                    }
                    let name = if needs_name.get(vi).copied().unwrap_or(false) {
                        info.param_names.get(vi).cloned()
                    } else {
                        None
                    };
                    kargs.push(KArg {
                        param: u32::try_from(vi).unwrap_or(u32::MAX),
                        name,
                        value: arg,
                    });
                }
                *e = Expr::new(
                    ExprKind::KCall(Box::new(KCall {
                        recv,
                        target: *target_id,
                        kind,
                        args: kargs,
                        suspend: false,
                        composable: false,
                        default: Some(DefaultCall { stub, masks }),
                    })),
                    ty,
                    prov,
                );
            }
            CallStubTarget::TopLevel { class, fq_name } => {
                let mut kept: Vec<Expr> = iter
                    .enumerate()
                    .filter(|(vi, _)| !bit_is_set(&masks, *vi))
                    .map(|(_, a)| a)
                    .collect();
                if let Some(last) = kept.last_mut() {
                    if matches!(&walk::strip_casts(last).kind, ExprKind::KLambda(_)) {
                        while matches!(
                            last.kind,
                            ExprKind::Cast { .. } | ExprKind::NotNullCast { .. }
                        ) {
                            let owned =
                                std::mem::replace(last, Expr::lit(Literal::Null, JType::Null));
                            match owned.kind {
                                ExprKind::Cast { e: inner, .. }
                                | ExprKind::NotNullCast { e: inner, .. } => *last = *inner,
                                _ => break,
                            }
                        }
                    }
                }
                *e = Expr::new(
                    ExprKind::SynthCall {
                        class: *class,
                        recv: recv.map(Box::new),
                        name: fq_name.clone(),
                        type_args: Vec::new(),
                        args: kept,
                    },
                    ty,
                    prov,
                );
            }
            CallStubTarget::Extern {
                class,
                name,
                descriptor,
                kind: ekind,
            } => {
                let kept: Vec<Expr> = iter
                    .enumerate()
                    .filter(|(vi, _)| !bit_is_set(&masks, *vi))
                    .map(|(_, a)| a)
                    .collect();
                *e = Expr::new(
                    ExprKind::ExternCall {
                        class: *class,
                        name: name.clone(),
                        descriptor: descriptor.clone(),
                        kind: *ekind,
                        recv: recv.map(Box::new),
                        type_args: Vec::new(),
                        args: kept,
                    },
                    ty,
                    prov,
                );
            }
        }
        Ok(())
    }
}

/// The Kotlin value-parameter names of constructor `ctor` by its metadata (`None` for a
/// `vararg` parameter), falling back to in-unit `PrimaryCtor`/`KotlinFunDecl` or synthesized
/// JVM `p0..pN` names when metadata was stripped.
fn ctor_param_names(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    unit: &UnitAst,
    ctor: MethodId,
) -> Vec<Option<Box<str>>> {
    if let Some(decl) = planned.program.decl_of_method(ctor) {
        if let crate::plan::MemberDeclKind::Constructor(i) = decl.kind {
            if let Some(meta) = planned.program.metadata(decl.class) {
                if let crate::metadata::KotlinMetadata::Class(c) = &meta.metadata {
                    if let Some(k) = c.constructors.get(i as usize) {
                        return k
                            .value_parameters
                            .iter()
                            .map(|p| {
                                p.vararg_element_type
                                    .is_none()
                                    .then(|| p.name.clone().into_boxed_str())
                            })
                            .collect();
                    }
                }
            }
        }
    }
    for c in &unit.classes {
        if let Some(primary) = c
            .kotlin
            .as_deref()
            .and_then(|kd| kd.primary.as_ref())
            .filter(|p| p.ctor == ctor)
        {
            return primary
                .params
                .iter()
                .map(|p| (!p.vararg).then(|| p.name.clone()))
                .collect();
        }
        if let Some(m) = c.methods().find(|m| m.id == ctor) {
            if let Some(kf) = m.kotlin.as_deref() {
                return kf
                    .params
                    .iter()
                    .map(|p| (!p.vararg).then(|| p.name.clone()))
                    .collect();
            }
        }
    }
    let symbols = program.symbols();
    let Some(proto) = symbols
        .get_method(ctor)
        .and_then(|ms| symbols.get_proto(ms.proto))
    else {
        return Vec::new();
    };
    let is_varargs = program
        .method_def(ctor)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| d.access.is_varargs());
    let n = proto.params.len();
    (0..n)
        .map(|vi| (!(is_varargs && vi + 1 == n)).then(|| format!("p{vi}").into_boxed_str()))
        .collect()
}

/// The refusal of [`try_positional_ctor_args_checked`] for a call whose omitted parameters
/// are not all trailing: it needs named arguments.
const NAMED_CTOR_ARGS: &str = "named constructor default arguments in a delegation call";

/// A `$default` constructor stub callable in the unit: the constructor it serves, its mask
/// count, and the Kotlin names of that constructor's value parameters.
struct CtorStubInfo {
    target: MethodId,
    mask_count: usize,
    /// The parameter names, `None` for a `vararg` parameter (never printed named).
    param_names: Vec<Option<Box<str>>>,
}

/// The Kotlin arguments of a `$default` constructor call whose omitted parameters are not
/// all trailing (`T(a, c = x)`): every argument after the first omitted one prints named.
fn named_ctor_args(
    args: &[Expr],
    info: &CtorStubInfo,
) -> Result<(Vec<KArg>, Vec<i32>), &'static str> {
    let Some(masks) = extract_constant_masks(args, info.mask_count) else {
        return Err("non-constant mask or non-null marker");
    };
    let val_end = args.len() - 1 - info.mask_count;
    if info.param_names.len() != val_end {
        return Err("constructor parameter names do not match the call");
    }
    let mut saw_omitted = false;
    let mut out = Vec::new();
    for (i, a) in args.get(..val_end).unwrap_or(&[]).iter().enumerate() {
        if bit_is_set(&masks, i) {
            if !is_zero_placeholder(a) {
                return Err("placeholder argument has side effects");
            }
            saw_omitted = true;
            continue;
        }
        let name = if saw_omitted {
            match info.param_names.get(i) {
                Some(Some(n)) if is_plain_kotlin_name(n) => Some(n.clone()),
                _ => return Err("argument after an omitted one has no printable name"),
            }
        } else {
            None
        };
        out.push(KArg {
            param: u32::try_from(i).map_err(|_| "too many parameters")?,
            name,
            value: a.clone(),
        });
    }
    Ok((out, masks))
}

/// Whether [`named_ctor_args`] rewrites a `$default` constructor call with `args` whose
/// constructor has `spec.param_name_count` printable parameter names (every parameter).
fn named_ctor_args_ok(args: &[Expr], spec: &StubScanSpec) -> bool {
    let info = CtorStubInfo {
        target: MethodId(0),
        mask_count: spec.mask_count,
        param_names: vec![Some("p".into()); spec.param_name_count],
    };
    named_ctor_args(args, &info).is_ok()
}

/// Whether `n` is a parameter name that prints as a plain Kotlin identifier.
fn is_plain_kotlin_name(n: &str) -> bool {
    const HARD_KEYWORDS: &[&str] = &[
        "as",
        "break",
        "class",
        "continue",
        "do",
        "else",
        "false",
        "for",
        "fun",
        "if",
        "in",
        "interface",
        "is",
        "null",
        "object",
        "package",
        "return",
        "super",
        "this",
        "throw",
        "true",
        "try",
        "typealias",
        "typeof",
        "val",
        "var",
        "when",
        "while",
    ];
    let mut chars = n.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !HARD_KEYWORDS.contains(&n)
}

fn try_positional_ctor_args(args: &[Expr], mask_count: usize) -> Option<Vec<Expr>> {
    try_positional_ctor_args_checked(args, mask_count).ok()
}

fn try_positional_ctor_args_checked(
    args: &[Expr],
    mask_count: usize,
) -> Result<Vec<Expr>, &'static str> {
    let Some(masks) = extract_constant_masks(args, mask_count) else {
        return Err("non-constant mask or non-null marker");
    };
    let val_end = args.len() - 1 - mask_count;
    let mut saw_omitted = false;
    let mut out = Vec::new();
    for (i, a) in args.get(..val_end).unwrap_or(&[]).iter().enumerate() {
        if bit_is_set(&masks, i) {
            if !is_zero_placeholder(a) {
                return Err("placeholder argument has side effects");
            }
            saw_omitted = true;
        } else if saw_omitted {
            // A non-trailing omitted parameter: the call prints with named arguments
            // (`ExprKind::KNew`), which `Stmt::CtorCall` (`this(..)`/`super(..)`) cannot.
            return Err(NAMED_CTOR_ARGS);
        } else {
            out.push(a.clone());
        }
    }
    Ok(out)
}

impl Pass for DefaultCallPass {
    fn name(&self) -> &'static str {
        "$default call"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        // Collect only distinct candidate `$default` stub MethodIds referenced in this unit.
        let symbols = facts.symbols();
        let pf = planned.program.facts();
        let mut called_methods: BTreeSet<MethodId> = BTreeSet::new();
        let mut maybe_record = |t: MethodId| {
            if pf.default_stub(t).is_some()
                || method_name(symbols, t).is_some_and(|n| n.ends_with("$default"))
            {
                called_methods.insert(t);
            }
        };
        for c in &unit.classes {
            if c.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for m in c.methods() {
                if m.hidden.is_some() || fuel.consume(1).is_err() {
                    continue;
                }
                walk::for_each_expr(&m.body.stmts, &mut |e| match &e.kind {
                    ExprKind::Call {
                        target: InvokeTarget::Method(t),
                        ..
                    }
                    | ExprKind::New { ctor: Some(t), .. } => {
                        maybe_record(*t);
                    }
                    _ => {}
                });
                for s in &m.body.stmts {
                    if let Stmt::CtorCall {
                        ctor: Some(target), ..
                    } = s
                    {
                        maybe_record(*target);
                    }
                }
            }
            if let Some(kd) = &c.kotlin {
                for prop in &kd.properties {
                    if let Some(e) = &prop.init {
                        walk::for_each_expr_in(e, &mut |x| match &x.kind {
                            ExprKind::Call {
                                target: InvokeTarget::Method(t),
                                ..
                            }
                            | ExprKind::New { ctor: Some(t), .. } => {
                                maybe_record(*t);
                            }
                            _ => {}
                        });
                    }
                    if let Some(e) = &prop.delegate {
                        walk::for_each_expr_in(e, &mut |x| match &x.kind {
                            ExprKind::Call {
                                target: InvokeTarget::Method(t),
                                ..
                            }
                            | ExprKind::New { ctor: Some(t), .. } => {
                                maybe_record(*t);
                            }
                            _ => {}
                        });
                    }
                    if let Some(b) = &prop.get_body {
                        walk::for_each_expr(&b.stmts, &mut |x| match &x.kind {
                            ExprKind::Call {
                                target: InvokeTarget::Method(t),
                                ..
                            }
                            | ExprKind::New { ctor: Some(t), .. } => {
                                maybe_record(*t);
                            }
                            _ => {}
                        });
                    }
                    if let Some(b) = &prop.set_body {
                        walk::for_each_expr(&b.stmts, &mut |x| match &x.kind {
                            ExprKind::Call {
                                target: InvokeTarget::Method(t),
                                ..
                            }
                            | ExprKind::New { ctor: Some(t), .. } => {
                                maybe_record(*t);
                            }
                            _ => {}
                        });
                    }
                }
                for init in &kd.init_order {
                    if let KInit::Block(stmts) = init {
                        walk::for_each_expr(stmts, &mut |x| match &x.kind {
                            ExprKind::Call {
                                target: InvokeTarget::Method(t),
                                ..
                            }
                            | ExprKind::New { ctor: Some(t), .. } => {
                                maybe_record(*t);
                            }
                            _ => {}
                        });
                    }
                }
            }
        }
        if called_methods.is_empty() {
            return false;
        }

        let mut fun_stubs: BTreeMap<MethodId, CallStubInfo> = BTreeMap::new();
        let mut ctor_stubs: BTreeMap<MethodId, CtorStubInfo> = BTreeMap::new();
        for stub in called_methods {
            if fuel.consume(1).is_err() {
                break;
            }
            if let Some(ds) = planned.program.facts().default_stub(stub) {
                if ds.kind == DefaultStubKind::Constructor {
                    // A class that prints a constructor for this one keeps its parameters
                    // (`docs/DECOMPILE.md` §9, "Constructors R8 removed").
                    if facts
                        .program
                        .symbols()
                        .get_method(stub)
                        .is_some_and(|m| facts.plan.passes_ctors_of(m.class))
                    {
                        continue;
                    }
                    // Only rewrite constructor calls when target prints defaults (primary ctor
                    // with defaults in this unit, or a foldable cross-unit Kotlin primary ctor).
                    let target_in_unit = unit
                        .classes
                        .iter()
                        .any(|c| c.methods().any(|m| m.id == ds.target));
                    let can_rewrite = if target_in_unit {
                        unit.classes.iter().any(|c| {
                            c.kotlin
                                .as_ref()
                                .and_then(|kd| kd.primary.as_ref())
                                .is_some_and(|p| {
                                    p.ctor == ds.target
                                        && p.params.iter().any(|kp| kp.default.is_some())
                                })
                                || (planned.program.metadata(c.id).is_none()
                                    && c.methods().any(|m| {
                                        m.id == ds.target
                                            && m.kotlin.as_ref().is_some_and(|kf| {
                                                kf.params.iter().any(|kp| kp.default.is_some())
                                            })
                                    }))
                        })
                    } else {
                        ir_default_stub_is_foldable(facts.program, planned, facts, ds, fuel)
                    };
                    if can_rewrite {
                        let param_names = ctor_param_names(facts.program, planned, unit, ds.target);
                        ctor_stubs.insert(
                            stub,
                            CtorStubInfo {
                                target: ds.target,
                                mask_count: ds.mask_count as usize,
                                param_names,
                            },
                        );
                    }
                    continue;
                }
            }
            if let Some(info) =
                resolve_fun_stub_for_call(facts.program, planned, facts, unit, stub, fuel)
            {
                fun_stubs.insert(stub, info);
            }
        }
        if fun_stubs.is_empty() && ctor_stubs.is_empty() {
            return false;
        }

        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            clear_refusals(&mut class.kotlin_log, "$default call");
            for member in &mut class.members {
                if let MemberAst::Method(m) = member {
                    if m.hidden.is_some() || m.has_no_body() || fuel.is_exhausted() {
                        continue;
                    }
                    clear_refusals(&mut m.kotlin_log, "$default call");
                    let mut cx = DefaultCallCx {
                        program: facts.program,
                        planned,
                        fun_stubs: &fun_stubs,
                        ctor_stubs: &ctor_stubs,
                        fuel,
                        log: &mut m.kotlin_log,
                        changed: false,
                    };
                    cx.rewrite_stmts(&mut m.body.stmts, 0);
                    changed |= cx.changed;
                }
            }
            if let Some(kd) = &mut class.kotlin {
                let mut cx = DefaultCallCx {
                    program: facts.program,
                    planned,
                    fun_stubs: &fun_stubs,
                    ctor_stubs: &ctor_stubs,
                    fuel,
                    log: &mut class.kotlin_log,
                    changed: false,
                };
                for prop in &mut kd.properties {
                    if let Some(e) = &mut prop.init {
                        cx.rewrite_expr(e, 0);
                    }
                    if let Some(e) = &mut prop.delegate {
                        cx.rewrite_expr(e, 0);
                    }
                    if let Some(b) = &mut prop.get_body {
                        cx.rewrite_stmts(&mut b.stmts, 0);
                    }
                    if let Some(b) = &mut prop.set_body {
                        cx.rewrite_stmts(&mut b.stmts, 0);
                    }
                }
                for init in &mut kd.init_order {
                    if let KInit::Block(stmts) = init {
                        cx.rewrite_stmts(stmts, 0);
                    }
                }
                changed |= cx.changed;
            }
        }
        changed
    }
}

impl Pass for DefaultConstructorPass {
    fn name(&self) -> &'static str {
        "$default constructor"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let symbols = facts.symbols();
        let mut changed = false;

        // First: sync any constructor defaults previously recorded on `target.kotlin` onto
        // `class.kotlin.primary` if K2a built `primary` in an intervening round!
        for class in &mut unit.classes {
            if class.hidden.is_some() {
                continue;
            }
            let primary_ctor_id = class
                .kotlin
                .as_ref()
                .and_then(|kd| kd.primary.as_ref())
                .map(|p| p.ctor);
            let Some(pctor) = primary_ctor_id else {
                continue;
            };
            let saved_defaults: Option<(Vec<LocalId>, Vec<Option<Expr>>)> =
                class.methods().find(|m| m.id == pctor).and_then(|m| {
                    let kf = m.kotlin.as_ref()?;
                    let defs: Vec<Option<Expr>> =
                        kf.params.iter().map(|p| p.default.clone()).collect();
                    if defs.iter().any(Option::is_some) {
                        Some((kf.params.iter().map(|p| p.local).collect(), defs))
                    } else {
                        None
                    }
                });
            if let (Some((src_locals, defs)), Some(kd)) = (saved_defaults, &mut class.kotlin) {
                if let Some(primary) = &mut kd.primary {
                    let dst_locals: Vec<LocalId> = primary.params.iter().map(|p| p.local).collect();
                    for (i, maybe_def) in defs.into_iter().enumerate() {
                        if let (Some(mut expr), Some(kp)) = (maybe_def, primary.params.get_mut(i)) {
                            if kp.default.is_none()
                                && remap_default_expr(
                                    &mut expr,
                                    i,
                                    None,
                                    false,
                                    &src_locals,
                                    &dst_locals,
                                    0,
                                )
                                .is_ok()
                            {
                                kp.default = Some(expr);
                                changed = true;
                            }
                        }
                    }
                }
            }
        }

        let mut ctors_to_check: Vec<(usize, DefaultStub)> = Vec::new();
        let mut scan_specs: BTreeMap<MethodId, StubScanSpec> = BTreeMap::new();
        for class in &mut unit.classes {
            if class.hidden.is_none() {
                clear_refusals(&mut class.kotlin_log, "$default constructor");
            }
        }
        for (ci, class) in unit.classes.iter().enumerate() {
            if class.hidden.is_some() {
                continue;
            }
            for m in class.methods() {
                if m.hidden.is_some() {
                    continue;
                }
                if let Some(ds) = planned.program.facts().default_stub(m.id) {
                    if ds.kind == DefaultStubKind::Constructor {
                        let names = ctor_param_names(facts.program, planned, unit, ds.target);
                        let param_name_count = if names
                            .iter()
                            .all(|n| n.as_deref().is_some_and(is_plain_kotlin_name))
                        {
                            names.len()
                        } else {
                            0
                        };
                        scan_specs.insert(
                            ds.stub,
                            StubScanSpec {
                                kind: DefaultStubKind::Constructor,
                                mask_count: ds.mask_count as usize,
                                target_is_static: false,
                                target_is_extension: false,
                                ext_recv_nullable: false,
                                cross_pkg_ext: false,
                                param_name_count,
                            },
                        );
                        ctors_to_check.push((ci, ds));
                    }
                }
            }
        }
        if ctors_to_check.is_empty() {
            return changed;
        }

        // Single O(|unit_AST|) fuel-bounded scan over the entire unit.
        let scan = scan_unit_stub_calls(unit, &scan_specs, fuel);

        for (ci, ds) in ctors_to_check {
            if fuel.consume(1).is_err() {
                break;
            }
            if scan.has_unrewritable(ds.stub) {
                if let Some(class) = unit.classes.get_mut(ci) {
                    class.kotlin_log.push((
                        "$default constructor",
                        KLog::Refused("call site is not rewritable".into()),
                    ));
                }
                continue;
            }
            let still_called = scan.is_referenced(ds.stub);

            let Some(class) = unit.classes.get_mut(ci) else {
                continue;
            };

            let stub_pos = class
                .members
                .iter()
                .position(|mem| matches!(mem, MemberAst::Method(m) if m.id == ds.stub));
            let target_pos = class
                .members
                .iter()
                .position(|mem| matches!(mem, MemberAst::Method(m) if m.id == ds.target));
            let (Some(stub_pos), Some(target_pos)) = (stub_pos, target_pos) else {
                continue;
            };

            let (target_param_locals, target_param_tys) = {
                let Some(MemberAst::Method(t)) = class.members.get(target_pos) else {
                    continue;
                };
                let plocs: Vec<LocalId> = t.params.iter().map(|p| p.local).collect();
                let ptys: Vec<JType> = t
                    .params
                    .iter()
                    .map(|p| t.body.local(p.local).map_or(JType::Null, |d| d.ty.clone()))
                    .collect();
                (plocs, ptys)
            };

            let (parsed, stub_val_params) = {
                let Some(MemberAst::Method(s)) = class.members.get(stub_pos) else {
                    continue;
                };
                let parsed = parse_default_stub(symbols, s, ds, false, 0);
                let mask_start = s.params.len().saturating_sub(1 + ds.mask_count as usize);
                let vps: Vec<LocalId> = s
                    .params
                    .get(..mask_start)
                    .unwrap_or(&[])
                    .iter()
                    .map(|p| p.local)
                    .collect();
                (parsed, vps)
            };

            let parsed = match parsed {
                Ok(p) => p,
                Err(why) => {
                    class
                        .kotlin_log
                        .push(("$default constructor", KLog::Refused(why.into())));
                    continue;
                }
            };

            // Determine whether we can attach defaults directly to `class.kotlin.primary`.
            let primary_locals: Option<Vec<LocalId>> = class
                .kotlin
                .as_ref()
                .and_then(|kd| kd.primary.as_ref())
                .filter(|p| p.ctor == ds.target)
                .map(|p| p.params.iter().map(|kp| kp.local).collect());

            let mut remapped_for_method: BTreeMap<usize, Expr> = BTreeMap::new();
            let mut remapped_for_primary: BTreeMap<usize, Expr> = BTreeMap::new();
            let mut remap_err: Option<&'static str> = None;
            for (pidx, mut expr) in parsed.defaults {
                if let Some(pty) = target_param_tys.get(pidx) {
                    coerce_default_literal(&mut expr, pty);
                }
                if let Some(plocs) = &primary_locals {
                    let mut pexpr = expr.clone();
                    if let Err(why) = remap_default_expr(
                        &mut pexpr,
                        pidx,
                        None,
                        false,
                        &stub_val_params,
                        plocs,
                        0,
                    ) {
                        remap_err = Some(why);
                        break;
                    }
                    remapped_for_primary.insert(pidx, pexpr);
                }
                if let Err(why) = remap_default_expr(
                    &mut expr,
                    pidx,
                    None,
                    false,
                    &stub_val_params,
                    &target_param_locals,
                    0,
                ) {
                    remap_err = Some(why);
                    break;
                }
                remapped_for_method.insert(pidx, expr);
            }
            if let Some(why) = remap_err {
                class
                    .kotlin_log
                    .push(("$default constructor", KLog::Refused(why.into())));
                continue;
            }

            // Attach onto `primary` if present.
            if let Some(kd) = &mut class.kotlin {
                if let Some(primary) = &mut kd.primary {
                    if primary.ctor == ds.target {
                        for (pidx, def_expr) in remapped_for_primary {
                            if let Some(kp) = primary.params.get_mut(pidx) {
                                if kp.default.is_none() {
                                    kp.default = Some(def_expr);
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
            // Also attach onto `target.kotlin` so defaults survive until K2a creates `primary`.
            let mut placeholder = MemberAst::Class(ClassId(u32::MAX));
            if let Some(slot) = class.members.get_mut(target_pos) {
                std::mem::swap(slot, &mut placeholder);
            }
            if let MemberAst::Method(ref mut target) = placeholder {
                ensure_method_kotlin_decl(facts.program, planned, class, target);
                if let Some(kf) = &mut target.kotlin {
                    for (pidx, def_expr) in remapped_for_method {
                        if let Some(kp) = kf.params.get_mut(pidx) {
                            if kp.default.is_none() {
                                kp.default = Some(def_expr);
                                changed = true;
                            }
                        }
                    }
                }
            }
            if let Some(slot) = class.members.get_mut(target_pos) {
                std::mem::swap(slot, &mut placeholder);
            }

            if !still_called {
                if let Some(MemberAst::Method(stub_m)) = class.members.get_mut(stub_pos) {
                    stub_m.hidden = Some(HiddenReason::new(HideKind::Kotlin(
                        KotlinHide::DefaultStub { target: ds.target },
                    )));
                    class
                        .kotlin_log
                        .push(("$default constructor", KLog::Rewrite));
                    changed = true;
                }
            }
        }
        changed
    }
}

impl Pass for MarkerAccessorPass {
    fn name(&self) -> &'static str {
        "marker accessor"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let markers: BTreeSet<TypeId> = planned
            .program
            .runtime()
            .types(RuntimeRole::DefaultConstructorMarker)
            .into_iter()
            .collect();
        if markers.is_empty() {
            return false;
        }

        // 1. Identify marker accessor constructors in this unit:
        // synthetic `<init>(params.., DefaultConstructorMarker)` not in `default_stubs`, whose
        // body is solely `this(params in order)`.
        let mut accessors: BTreeMap<MethodId, MethodId> = BTreeMap::new();
        for class in &unit.classes {
            // A class that prints a constructor for one of these keeps its parameters
            // (`docs/DECOMPILE.md` §9, "Constructors R8 removed").
            if class.hidden.is_some() || facts.plan.passes_ctors_of(class.ty) {
                continue;
            }
            for m in class.methods() {
                if m.hidden.is_some()
                    || m.kind != MethodKind::Constructor
                    || !m.access.is_synthetic()
                    || planned.program.facts().default_stub(m.id).is_some()
                {
                    continue;
                }
                let Some(last_param) = m.params.last() else {
                    continue;
                };
                let last_ty = m.body.local(last_param.local).and_then(|d| d.ty.class_id());
                if !last_ty.is_some_and(|t| markers.contains(&t)) {
                    continue;
                }
                // Body must be solely `this(p0, ..., p_{k-1})` (ignoring comments / void return).
                let non_trivial: Vec<&Stmt> = m
                    .body
                    .stmts
                    .iter()
                    .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
                    .collect();
                let (target, args) = match non_trivial.as_slice() {
                    [
                        Stmt::CtorCall {
                            kind: CtorKind::This,
                            ctor: Some(target),
                            args,
                            ..
                        },
                    ] => (*target, args.as_slice()),
                    [
                        Stmt::Expr(Expr {
                            kind:
                                ExprKind::Call {
                                    recv: Some(recv),
                                    target: InvokeTarget::Method(target),
                                    args,
                                    ..
                                },
                            ..
                        }),
                    ] if matches!(recv.kind, ExprKind::This) => (*target, args.as_slice()),
                    _ => continue,
                };
                let prefix_len = m.params.len() - 1;
                if args.len() != prefix_len {
                    continue;
                }
                let forwards_in_order = args
                    .iter()
                    .zip(m.params.get(..prefix_len).unwrap_or(&[]))
                    .all(|(a, p)| walk::as_local(a) == Some(p.local));
                if forwards_in_order {
                    accessors.insert(m.id, target);
                }
            }
        }
        if accessors.is_empty() {
            return false;
        }

        // 2. Rewrite every creation/ctor-call in this unit that passes `null` for the marker.
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || fuel.consume(1).is_err() {
                    continue;
                }
                walk::rewrite_exprs(&mut m.body.stmts, |e: &mut Expr| {
                    if let ExprKind::New {
                        ctor: Some(c),
                        args,
                        ..
                    } = &mut e.kind
                    {
                        if let Some(&target) = accessors.get(c) {
                            if args
                                .last()
                                .is_some_and(|a| matches!(a.kind, ExprKind::Lit(Literal::Null)))
                            {
                                args.pop();
                                *c = target;
                                changed = true;
                                return true;
                            }
                        }
                    }
                    false
                });
                for s in &mut m.body.stmts {
                    if let Stmt::CtorCall {
                        ctor: Some(target),
                        args,
                        ..
                    } = s
                    {
                        if let Some(&real) = accessors.get(target) {
                            if args
                                .last()
                                .is_some_and(|a| matches!(a.kind, ExprKind::Lit(Literal::Null)))
                            {
                                args.pop();
                                *target = real;
                                changed = true;
                            }
                        }
                    }
                }
            }
        }

        // 3. Hide each accessor once no printed body in this unit references it (single
        // O(|unit_AST|) fuel-bounded scan, respecting truncation).
        let acc_specs: BTreeMap<MethodId, StubScanSpec> = accessors
            .keys()
            .map(|&acc| {
                (
                    acc,
                    StubScanSpec {
                        kind: DefaultStubKind::Constructor,
                        mask_count: 0,
                        target_is_static: false,
                        target_is_extension: false,
                        ext_recv_nullable: false,
                        cross_pkg_ext: false,
                        param_name_count: 0,
                    },
                )
            })
            .collect();
        let scan = scan_unit_stub_calls(unit, &acc_specs, fuel);
        for (acc, target) in accessors {
            if !scan.is_referenced(acc) {
                for class in &mut unit.classes {
                    for member in &mut class.members {
                        if let MemberAst::Method(m) = member {
                            if m.id == acc && m.hidden.is_none() {
                                m.hidden = Some(HiddenReason::new(HideKind::Kotlin(
                                    KotlinHide::MarkerAccessor { target },
                                )));
                                class.kotlin_log.push(("marker accessor", KLog::Rewrite));
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        changed
    }
}

/// Checks whether `s` is a leading `checkNotNullParameter(p, ...)` / `checkParameterIsNotNull(p, ...)`
/// (or R8 `p.getClass()`) statement on one of `m`'s own parameters, returning that parameter's `LocalId`.
fn match_leading_overload_param_check(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    s: &Stmt,
) -> Option<LocalId> {
    let Stmt::Expr(Expr {
        kind:
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(callee),
                args,
                ..
            },
        ..
    }) = s
    else {
        return None;
    };
    let rt = planned.program.runtime();
    if recv.is_none()
        && args.len() == 2
        && matches!(
            rt.role_of_method(*callee),
            Some(RuntimeRole::CheckNotNullParameter | RuntimeRole::CheckParameterIsNotNull)
        )
    {
        return args.first().and_then(walk::as_local);
    }
    // R8 parameter null check (`p.getClass()` when standard parameter check role is absent).
    if let Some(r) = recv.as_deref() {
        if args.is_empty()
            && rt.methods(RuntimeRole::CheckNotNullParameter).is_empty()
            && rt.methods(RuntimeRole::CheckParameterIsNotNull).is_empty()
            && method_name(symbols, *callee) == Some("getClass")
            && symbols
                .get_method(*callee)
                .and_then(|ms| type_desc(symbols, ms.class))
                == Some("Ljava/lang/Object;")
        {
            return walk::as_local(r);
        }
    }
    None
}

struct OverloadTargetSpec {
    target_id: MethodId,
    name: String,
    is_ctor: bool,
    is_static: bool,
    access: dexrs_model::AccessFlags,
    param_count: usize,
    param_tys: Vec<TypeId>,
    param_non_null: Vec<bool>,
    ret_ty: TypeId,
    defaulted: Vec<usize>,
    stub: Option<(MethodId, usize)>,
}

/// Inspects a method or constructor body to see if it is a `@JvmOverloads` forwarding overload of
/// `spec`: identical JVM visibility, matching return type and kept parameter types, optional
/// leading `checkNotNullParameter` checks on non-null kept parameters, and a single forwarding
/// call to `spec.target_id` (via `KCall { default: Some(..), .. }`, `$default` stub call, or
/// constructor `Stmt::CtorCall`). Returns the omitted parameter indices on `spec.target_id`.
fn match_jvm_overload_body(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    m: &MethodAst,
    spec: &OverloadTargetSpec,
) -> Option<Vec<usize>> {
    // Visibility must match `target` identically (`public`/`protected`/`private`/package-private).
    if (
        m.access.is_public(),
        m.access.is_protected(),
        m.access.is_private(),
    ) != (
        spec.access.is_public(),
        spec.access.is_protected(),
        spec.access.is_private(),
    ) {
        return None;
    }
    let m_sym = symbols.get_method(m.id)?;
    let m_proto = symbols.get_proto(m_sym.proto)?;
    if m_proto.ret != spec.ret_ty {
        return None;
    }

    let my_params: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
    let non_trivial: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();

    // Skip leading `checkNotNullParameter(p, ...)` statements on `m`'s own parameters.
    let mut start = 0usize;
    let mut checked_my_indices: Vec<usize> = Vec::new();
    while let Some(&stmt) = non_trivial.get(start) {
        if let Some(lid) = match_leading_overload_param_check(symbols, planned, stmt) {
            let my_idx = my_params.iter().position(|&p| p == lid)?;
            checked_my_indices.push(my_idx);
            start += 1;
        } else {
            break;
        }
    }
    let tail = non_trivial.get(start..).unwrap_or(&[]);

    // Match the single forwarding call and compute `(kept_target_indices, omitted)`.
    let (kept_target_indices, omitted): (Vec<usize>, Vec<usize>) = if spec.is_ctor {
        let ([
            Stmt::CtorCall {
                ctor: Some(callee),
                args,
                ..
            },
        ]
        | [
            Stmt::CtorCall {
                ctor: Some(callee),
                args,
                ..
            },
            Stmt::Return(None),
        ]) = tail
        else {
            return None;
        };
        if let Some((stub_m, mask_count)) = spec.stub {
            if *callee == stub_m {
                let masks = extract_constant_masks(args, mask_count)?;
                let val_end = args.len() - 1 - mask_count;
                if val_end != spec.param_count {
                    return None;
                }
                let mut my_idx = 0usize;
                let mut kept = Vec::new();
                let mut omit = Vec::new();
                for i in 0..spec.param_count {
                    let arg = args.get(i)?;
                    if bit_is_set(&masks, i) {
                        if !is_zero_placeholder(arg) {
                            return None;
                        }
                        omit.push(i);
                    } else {
                        if my_params.get(my_idx).copied() != walk::as_local(arg) {
                            return None;
                        }
                        kept.push(i);
                        my_idx += 1;
                    }
                }
                if my_idx != my_params.len() {
                    return None;
                }
                (kept, omit)
            } else if *callee == spec.target_id && args.len() == my_params.len() {
                // Already rewritten by `DefaultCallPass` to trailing positional `this(p0, ...)`.
                if !args
                    .iter()
                    .zip(&my_params)
                    .all(|(a, &pl)| walk::as_local(a) == Some(pl))
                {
                    return None;
                }
                let kept: Vec<usize> = (0..my_params.len()).collect();
                let omit: Vec<usize> = (my_params.len()..spec.param_count).collect();
                (kept, omit)
            } else {
                return None;
            }
        } else {
            return None;
        }
    } else {
        let ([Stmt::Return(Some(call_expr)) | Stmt::Expr(call_expr)]
        | [Stmt::Expr(call_expr), Stmt::Return(None)]) = tail
        else {
            return None;
        };
        match &call_expr.kind {
            ExprKind::KCall(kc) if kc.target == spec.target_id && kc.default.is_some() => {
                if !spec.is_static
                    && !matches!(kc.recv.as_ref().map(|r| &r.kind), Some(ExprKind::This))
                {
                    return None;
                }
                if kc.args.len() != my_params.len() {
                    return None;
                }
                let mut kept = Vec::with_capacity(kc.args.len());
                let mut passed = BTreeSet::new();
                for (ka, &pl) in kc.args.iter().zip(&my_params) {
                    if walk::as_local(&ka.value) != Some(pl) {
                        return None;
                    }
                    let tidx = ka.param as usize;
                    kept.push(tidx);
                    passed.insert(tidx);
                }
                let omit: Vec<usize> = (0..spec.param_count)
                    .filter(|i| !passed.contains(i))
                    .collect();
                (kept, omit)
            }
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(callee),
                args,
                ..
            } if spec.stub.is_some_and(|(s, _)| s == *callee) => {
                let (_, mask_count) = spec.stub?;
                let masks = extract_constant_masks(args, mask_count)?;
                let recv_off = usize::from(!spec.is_static);
                if recv_off == 1 && !matches!(args.first().map(|a| &a.kind), Some(ExprKind::This)) {
                    return None;
                }
                let val_end = args.len() - 1 - mask_count;
                if val_end != recv_off + spec.param_count {
                    return None;
                }
                let mut my_idx = 0usize;
                let mut kept = Vec::new();
                let mut omit = Vec::new();
                for i in 0..spec.param_count {
                    let arg = args.get(recv_off + i)?;
                    if bit_is_set(&masks, i) {
                        if !is_zero_placeholder(arg) {
                            return None;
                        }
                        omit.push(i);
                    } else {
                        if my_params.get(my_idx).copied() != walk::as_local(arg) {
                            return None;
                        }
                        kept.push(i);
                        my_idx += 1;
                    }
                }
                if my_idx != my_params.len() {
                    return None;
                }
                (kept, omit)
            }
            _ => return None,
        }
    };

    // Verify every kept parameter's JVM descriptor matches `target`'s corresponding parameter!
    if m_proto.params.len() != kept_target_indices.len() {
        return None;
    }
    for (my_idx, &target_idx) in kept_target_indices.iter().enumerate() {
        if m_proto.params.get(my_idx) != spec.param_tys.get(target_idx) {
            return None;
        }
    }
    // Verify every skipped `checkNotNullParameter` belonged to a non-null parameter of `target`.
    for my_idx in checked_my_indices {
        let target_idx = *kept_target_indices.get(my_idx)?;
        if !spec
            .param_non_null
            .get(target_idx)
            .copied()
            .unwrap_or(false)
        {
            return None;
        }
    }
    Some(omitted)
}

impl Pass for JvmOverloadsPass {
    fn name(&self) -> &'static str {
        "@JvmOverloads"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let symbols = facts.symbols();
        let mut changed = false;

        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            clear_refusals(&mut class.kotlin_log, "@JvmOverloads");

            // Build per-class `target -> (stub, mask_count)` map in O(|class.methods|) instead of
            // scanning the program-wide `default_stubs()` table.
            let mut class_stubs: BTreeMap<MethodId, (DefaultStubKind, MethodId, usize)> =
                BTreeMap::new();
            for m in class.methods() {
                if let Some(ds) = planned.program.facts().default_stub(m.id) {
                    class_stubs.insert(ds.target, (ds.kind, ds.stub, ds.mask_count as usize));
                }
            }

            let mut candidates: Vec<OverloadTargetSpec> = Vec::new();
            // 1. Method candidates (excluding constructors).
            for m in class.methods() {
                if m.hidden.is_some() || m.kind == MethodKind::Constructor {
                    continue;
                }
                let Some(kf) = m.kotlin.as_ref() else {
                    continue;
                };
                if kf
                    .modifiers
                    .jvm
                    .contains(&dexrs_ast::JvmAnnotation::Overloads)
                {
                    continue;
                }
                let defaulted: Vec<usize> = kf
                    .params
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.default.is_some().then_some(i))
                    .collect();
                if defaulted.is_empty() {
                    continue;
                }
                let Some(name) = method_name(symbols, m.id).map(str::to_owned) else {
                    continue;
                };
                let Some(msym) = symbols.get_method(m.id) else {
                    continue;
                };
                let Some(mproto) = symbols.get_proto(msym.proto) else {
                    continue;
                };
                let ext_off = usize::from(kf.receiver_local.is_some());
                if mproto.params.len() != ext_off + kf.params.len() {
                    continue;
                }
                let param_tys = mproto.params.get(ext_off..).unwrap_or(&[]).to_vec();
                let param_non_null: Vec<bool> = kf
                    .params
                    .iter()
                    .map(|p| !p.ty.nullable && !p.ty.flexible)
                    .collect();
                let stub = class_stubs
                    .get(&m.id)
                    .filter(|(k, _, _)| *k == DefaultStubKind::Function)
                    .map(|&(_, s, mc)| (s, mc));
                candidates.push(OverloadTargetSpec {
                    target_id: m.id,
                    name,
                    is_ctor: false,
                    is_static: m.kind.is_static(),
                    access: m.access,
                    param_count: kf.params.len(),
                    param_tys,
                    param_non_null,
                    ret_ty: mproto.ret,
                    defaulted,
                    stub,
                });
            }

            // 2. Primary constructor candidate (for §4.5 `@JvmOverloads` constructor detection).
            if let Some(primary) = class.kotlin.as_ref().and_then(|kd| kd.primary.as_ref()) {
                let defaulted: Vec<usize> = primary
                    .params
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.default.is_some().then_some(i))
                    .collect();
                if !defaulted.is_empty() {
                    if let (Some(ctor_m), Some(msym)) = (
                        class.methods().find(|m| m.id == primary.ctor),
                        symbols.get_method(primary.ctor),
                    ) {
                        if let Some(mproto) = symbols.get_proto(msym.proto) {
                            if mproto.params.len() == primary.params.len() {
                                let stub = class_stubs
                                    .get(&primary.ctor)
                                    .filter(|(k, _, _)| *k == DefaultStubKind::Constructor)
                                    .map(|&(_, s, mc)| (s, mc));
                                candidates.push(OverloadTargetSpec {
                                    target_id: primary.ctor,
                                    name: "<init>".to_owned(),
                                    is_ctor: true,
                                    is_static: false,
                                    access: ctor_m.access,
                                    param_count: primary.params.len(),
                                    param_tys: mproto.params.to_vec(),
                                    param_non_null: primary
                                        .params
                                        .iter()
                                        .map(|p| !p.ty.nullable && !p.ty.flexible)
                                        .collect(),
                                    ret_ty: mproto.ret,
                                    defaulted,
                                    stub,
                                });
                            }
                        }
                    }
                }
            }

            for spec in candidates {
                if fuel.consume(1).is_err() {
                    break;
                }
                let d = spec.defaulted.len();
                // Expected omitted sets for j = 1..=d: the last j defaulted parameters (§4.5).
                let expected: Vec<Vec<usize>> = (1..=d)
                    .map(|j| spec.defaulted.get(d - j..).unwrap_or(&[]).to_vec())
                    .collect();

                let mut matched_overloads: Vec<(Vec<usize>, MethodId)> = Vec::new();
                for m in class.methods() {
                    if m.hidden.is_some()
                        || m.id == spec.target_id
                        || m.access.is_synthetic()
                        || m.access.is_bridge()
                        || (m.kind == MethodKind::Constructor) != spec.is_ctor
                        || m.kind.is_static() != spec.is_static
                    {
                        continue;
                    }
                    if !spec.is_ctor && method_name(symbols, m.id) != Some(spec.name.as_str()) {
                        continue;
                    }
                    if let Some(omitted) = match_jvm_overload_body(symbols, planned, m, &spec) {
                        matched_overloads.push((omitted, m.id));
                    }
                }
                if matched_overloads.is_empty() {
                    continue;
                }
                // Check exact 1-to-1 match with `expected` (no missing or extra overloads).
                let mut exact = matched_overloads.len() == expected.len();
                if exact {
                    for exp in &expected {
                        if matched_overloads.iter().filter(|(o, _)| o == exp).count() != 1 {
                            exact = false;
                            break;
                        }
                    }
                }
                if !exact {
                    class.kotlin_log.push((
                        "@JvmOverloads",
                        KLog::Refused("overload set incomplete or has extra overload".into()),
                    ));
                    continue;
                }
                if spec.is_ctor {
                    // `class X @JvmOverloads constructor(..)` (`PrimaryCtor::jvm`): the primary
                    // constructor is `spec.target_id` by construction of the candidate.
                    let Some(primary) = class
                        .kotlin
                        .as_deref_mut()
                        .and_then(|k| k.primary.as_mut())
                        .filter(|p| p.ctor == spec.target_id)
                    else {
                        continue;
                    };
                    if !primary.jvm.contains(&dexrs_ast::JvmAnnotation::Overloads) {
                        primary.jvm.push(dexrs_ast::JvmAnnotation::Overloads);
                    }
                }
                let hide_ids: BTreeSet<MethodId> =
                    matched_overloads.iter().map(|&(_, id)| id).collect();
                for member in &mut class.members {
                    if let MemberAst::Method(m) = member {
                        if m.id == spec.target_id {
                            if let Some(kf) = &mut m.kotlin {
                                kf.modifiers.jvm.push(dexrs_ast::JvmAnnotation::Overloads);
                            }
                        } else if hide_ids.contains(&m.id) {
                            m.hidden = Some(HiddenReason::new(HideKind::Kotlin(
                                KotlinHide::JvmOverload {
                                    target: spec.target_id,
                                },
                            )));
                        }
                    }
                }
                class.kotlin_log.push(("@JvmOverloads", KLog::Rewrite));
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_bit_helpers_and_placeholders() {
        assert_eq!(single_bit_index(1), Some(0));
        assert_eq!(single_bit_index(8), Some(3));
        assert_eq!(single_bit_index(0), None);
        assert_eq!(single_bit_index(3), None);
        assert!(bit_is_set(&[0b101], 0));
        assert!(!bit_is_set(&[0b101], 1));
        assert!(bit_is_set(&[0b101], 2));
        assert!(is_zero_placeholder(&Expr::lit(Literal::Int(0), JType::INT)));
        assert!(is_zero_placeholder(&Expr::lit(Literal::Null, JType::Null)));
        assert!(!is_zero_placeholder(&Expr::lit(
            Literal::Int(1),
            JType::INT
        )));
    }

    #[test]
    fn coerce_default_literal_converts_char_and_bool() {
        let mut c = Expr::lit(Literal::Int(33), JType::INT);
        coerce_default_literal(&mut c, &JType::CHAR);
        assert_eq!(c.kind, ExprKind::Lit(Literal::Char(33)));
        assert_eq!(c.ty, JType::CHAR);

        let mut b = Expr::lit(Literal::Int(1), JType::INT);
        coerce_default_literal(&mut b, &JType::BOOLEAN);
        assert_eq!(b.kind, ExprKind::Lit(Literal::Bool(true)));
    }
}
