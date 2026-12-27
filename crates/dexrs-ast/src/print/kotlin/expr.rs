//! Kotlin expressions, operator precedence, literals and binding rules (`docs/KOTLIN.md`
//! §5.3, §5.4, §5.5, §5.6).

use std::fmt::Write as _;

use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{FieldId, MethodId, Prim, TypeId};

use super::names::{self, is_kotlin_identifier, java_property_name};
use super::stmt::{java_lambda_has_return, lambda_has_return};
use super::types::{KtNull, prim_array, prim_array_of};
use super::{BuiltinForm, mapped_builtin};
use crate::expr::{Expr, ExprKind, JBinOp, JRefQualifier, JUnOp, LambdaBody, LocalId};
use crate::kotlin::{
    ElvisDefault, KCall, KLambda, PropRef, PropertyId, RangeKind, RefTarget, TemplatePart,
    WhenCond, WhenExpr,
};
use crate::literal::Literal;
use crate::nav::{NavKind, NavTarget};
use crate::print::{Frame, Printer};
use crate::source_map::SpanId;
use crate::ty::{JType, JTypeArg};

// Kotlin operator precedence, lowest to highest (`docs/KOTLIN.md` §5.5).
pub(super) const P_NONE: u8 = 0;
pub(super) const P_ASSIGN: u8 = 1;
pub(super) const P_CONTROL: u8 = 2;
pub(super) const P_OR: u8 = 3;
pub(super) const P_AND: u8 = 4;
pub(super) const P_EQ: u8 = 5;
pub(super) const P_CMP: u8 = 6;
pub(super) const P_NAMED: u8 = 7;
pub(super) const P_ELVIS: u8 = 8;
pub(super) const P_INFIX: u8 = 9;
pub(super) const P_RANGE: u8 = 10;
pub(super) const P_ADD: u8 = 11;
pub(super) const P_MUL: u8 = 12;
pub(super) const P_AS: u8 = 13;
pub(super) const P_PREFIX: u8 = 14;
pub(super) const P_POSTFIX: u8 = 15;
pub(super) const P_PRIMARY: u8 = 16;

/// Whether a reference cast of `e` prints `e as T` rather than `e as T?` (`docs/KOTLIN.md`
/// §3.3, §5.3): the operand is one the printer knows is non-null without typing it (`this`,
/// a creation, a string or class literal, a lambda or method/callable reference, `e!!`, a
/// string template, an object ref, a range/in test, `coroutineContext`, or a non-null
/// reference cast of one). Every other operand prints `as T?`, matching
/// `dexrs_kotlin::cast_prints_non_null`.
#[must_use]
pub fn kotlin_cast_prints_non_null(mut e: &Expr) -> bool {
    loop {
        match &e.kind {
            ExprKind::This
            | ExprKind::OuterThis(_)
            | ExprKind::New { .. }
            | ExprKind::NewArray { .. }
            | ExprKind::ArrayLit(_)
            | ExprKind::ClassLit(_)
            | ExprKind::Lambda { .. }
            | ExprKind::MethodRef { .. }
            | ExprKind::Lit(Literal::Str(_))
            | ExprKind::NotNull(_)
            | ExprKind::StringTemplate(_)
            | ExprKind::KLambda(_)
            | ExprKind::CallableRef { .. }
            | ExprKind::ObjectRef(_)
            | ExprKind::Range { .. }
            | ExprKind::In { .. }
            | ExprKind::CoroutineContext
            | ExprKind::KNew(_)
            | ExprKind::NotNullCast { .. }
            | ExprKind::StructEq { .. }
            | ExprKind::IsInitialized { .. } => return true,
            ExprKind::Cast { ty, e: inner } => {
                if ty.is_primitive() {
                    return false;
                }
                e = inner;
            }
            _ => return false,
        }
    }
}

/// The Kotlin precedence of binary operator `op`.
pub(super) const fn kt_bin_prec(op: JBinOp) -> u8 {
    match op {
        JBinOp::CondOr => P_OR,
        JBinOp::CondAnd => P_AND,
        JBinOp::Eq | JBinOp::Ne => P_EQ,
        JBinOp::Lt | JBinOp::Le | JBinOp::Gt | JBinOp::Ge => P_CMP,
        JBinOp::And | JBinOp::Or | JBinOp::Xor | JBinOp::Shl | JBinOp::Shr | JBinOp::Ushr => {
            P_INFIX
        }
        JBinOp::Add | JBinOp::Sub => P_ADD,
        JBinOp::Mul | JBinOp::Div | JBinOp::Rem => P_MUL,
    }
}

/// The Kotlin precedence of expression `e`.
pub(super) fn kt_prec(e: &Expr) -> u8 {
    match &e.kind {
        ExprKind::Lit(l) => lit_prec(l),
        ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::OuterThis(_)
        | ExprKind::OuterSuper(_)
        | ExprKind::New { .. }
        | ExprKind::NewArray { .. }
        | ExprKind::ArrayLit(_)
        | ExprKind::ClassLit(_)
        | ExprKind::StringTemplate(_)
        | ExprKind::Run(_)
        | ExprKind::ObjectRef(_)
        | ExprKind::CoroutineContext
        | ExprKind::Remember { .. }
        | ExprKind::BackingField
        | ExprKind::LocalDelegate(_)
        | ExprKind::Lambda { .. }
        | ExprKind::KLambda(_)
        | ExprKind::MethodRef { .. }
        | ExprKind::CallableRef { .. }
        | ExprKind::CallSite { .. }
        | ExprKind::MethodHandleConst(_)
        | ExprKind::MethodTypeConst(_) => P_PRIMARY,
        ExprKind::Field { .. }
        | ExprKind::ExternField { .. }
        | ExprKind::ArrayIndex { .. }
        | ExprKind::ArrayLength(_)
        | ExprKind::Call { .. }
        | ExprKind::ExternCall { .. }
        | ExprKind::SynthCall { .. }
        | ExprKind::KCall(_)
        | ExprKind::SafeCall { .. }
        | ExprKind::NotNull(_)
        | ExprKind::PropertyRead { .. }
        | ExprKind::KNew(_)
        | ExprKind::IsInitialized { .. }
        | ExprKind::ComposeConsume { .. } => P_POSTFIX,
        ExprKind::Spread(_) => P_PREFIX,
        ExprKind::StructEq { .. } => P_EQ,
        ExprKind::Unary { op, e: inner } => match op {
            JUnOp::Not if matches!(inner.kind, ExprKind::InstanceOf { .. }) => P_NAMED,
            JUnOp::Not if matches!(inner.kind, ExprKind::StructEq { .. }) => P_EQ,
            JUnOp::BitNot | JUnOp::PostInc | JUnOp::PostDec => P_POSTFIX,
            JUnOp::Neg | JUnOp::Plus | JUnOp::Not | JUnOp::PreInc | JUnOp::PreDec => P_PREFIX,
        },
        ExprKind::Cast { ty, .. } => {
            if ty.is_primitive() {
                P_POSTFIX
            } else {
                P_AS
            }
        }
        ExprKind::SafeCast { .. } | ExprKind::NotNullCast { .. } => P_AS,
        ExprKind::Binary { op, .. } => kt_bin_prec(*op),
        ExprKind::Range { kind, step, .. } => {
            if *kind == RangeKind::DownTo || step.is_some() {
                P_INFIX
            } else {
                P_RANGE
            }
        }
        ExprKind::Elvis { default, .. } => match &**default {
            ElvisDefault::Expr(_) => P_ELVIS,
            ElvisDefault::Return(_)
            | ElvisDefault::Throw(_)
            | ElvisDefault::Break(_)
            | ElvisDefault::Continue(_) => P_CONTROL,
        },
        ExprKind::InstanceOf { .. } | ExprKind::In { .. } => P_NAMED,
        ExprKind::Cond { .. }
        | ExprKind::IfExpr { .. }
        | ExprKind::When(_)
        | ExprKind::TryExpr { .. } => P_CONTROL,
        ExprKind::Assign { .. } => P_ASSIGN,
    }
}

fn lit_prec(l: &Literal) -> u8 {
    match l {
        Literal::Int(n) if *n < 0 && *n != i32::MIN => P_PREFIX,
        Literal::Long(n) if *n < 0 && *n != i64::MIN => P_PREFIX,
        Literal::Float(bits) => {
            let v = f32::from_bits(*bits);
            if v.is_sign_negative() && !v.is_nan() && !v.is_infinite() {
                P_PREFIX
            } else {
                P_PRIMARY
            }
        }
        Literal::Double(bits) => {
            let v = f64::from_bits(*bits);
            if v.is_sign_negative() && !v.is_nan() && !v.is_infinite() {
                P_PREFIX
            } else {
                P_PRIMARY
            }
        }
        Literal::Byte(_) | Literal::Short(_) => P_POSTFIX,
        _ => P_PRIMARY,
    }
}

impl<'a> Printer<'a> {
    /// Writes the name of local `id` at a use site using Kotlin identifier escaping.
    pub(in crate::print) fn kt_local_name(&mut self, id: LocalId) {
        self.kt_local_name_with(id, false);
    }

    /// Writes the name of local `id` at a declaration site using Kotlin identifier escaping.
    pub(in crate::print) fn kt_local_name_decl(&mut self, id: LocalId) {
        self.kt_local_name_with(id, true);
    }

    fn kt_local_name_with(&mut self, id: LocalId, is_decl: bool) {
        let name = self.code().map_or_else(
            || "local$unknown".to_owned(),
            |c| c.names.name(id).to_owned(),
        );
        if self.out.local_nav_enabled() {
            let start = self.out.start();
            self.kt_ident(&name);
            let end = self.out.pos();
            self.record_local_nav(id, start, end, is_decl);
        } else {
            self.kt_ident(&name);
        }
    }

    /// Writes `(a, b, ..)`.
    pub(in crate::print) fn kt_args(&mut self, args: &'a [Expr]) {
        self.out.w("(");
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.kt_expr(a, P_NONE);
        }
        self.out.w(")");
    }

    /// Writes the arguments of a call of constructor `ctor` on class `class`, led by a
    /// `null as java.lang.Void?` for each of its marker parameters
    /// ([`AliasTable::ctor_markers`](crate::AliasTable::ctor_markers)).
    pub(in crate::print) fn kt_ctor_args(
        &mut self,
        class: Option<TypeId>,
        ctor: Option<MethodId>,
        args: &'a [Expr],
    ) {
        let n = self.ctor_markers(class, ctor);
        if n == 0 {
            self.kt_args(args);
            return;
        }
        self.out.w("(");
        for i in 0..n {
            if i > 0 {
                self.out.w(", ");
            }
            self.out.w("null as java.lang.Void?");
        }
        for a in args {
            self.out.w(", ");
            self.kt_expr(a, P_NONE);
        }
        self.out.w(")");
    }

    /// Writes expression `e`, parenthesised when its Kotlin precedence is below `min_prec`.
    pub(in crate::print) fn kt_expr(&mut self, e: &'a Expr, min_prec: u8) {
        self.kt_expr_hex(e, min_prec, false);
    }

    fn kt_expr_hex(&mut self, e: &'a Expr, min_prec: u8, hex: bool) {
        if !self.enter() {
            self.out.w("/* dex-rs: nesting too deep */ `dexrs$tooDeep`");
            return;
        }
        let prec = kt_prec(e);
        let paren = prec < min_prec;
        if paren {
            self.out.w("(");
        }
        let start = self.out.start();
        self.kt_expr_inner(e, hex);
        if let Some(prov) = e.prov {
            self.out.span(start, SpanId::Expr(prov));
        }
        if paren {
            self.out.w(")");
        }
        self.leave();
    }

    /// Whether local `id` prints as `this`: the extension receiver's parameter, read in the
    /// frame of the extension function's own body (not in a member printed in place there,
    /// whose locals are another method's).
    fn kt_is_this_local(&self, id: LocalId) -> bool {
        self.ktp
            .this_local
            .as_ref()
            .is_some_and(|(l, depth, _)| *l == id && *depth == self.frames.len())
    }

    /// The label of the extension function whose receiver local `id` captures, through
    /// one or more members printed in place (an anonymous object's) inside its body: there
    /// plain `this` is the object, so the receiver prints as `this@label`.
    fn kt_captured_receiver_label(&self, id: LocalId) -> Option<&str> {
        let (recv, depth, label) = self.ktp.this_local.as_ref()?;
        let label = label.as_deref()?;
        let mut idx = self.frames.len().checked_sub(1)?;
        let mut cur = id;
        // Each in-place member sits as `[.., Code(enclosing), Class(object), Code(member)]`.
        while idx + 1 > *depth {
            let Some(Frame::Code(c)) = self.frames.get(idx) else {
                return None;
            };
            let crate::stmt::LocalRole::Captured(outer) = c.locals.get(cur.index())?.role else {
                return None;
            };
            if idx < 2 || !matches!(self.frames.get(idx - 1), Some(Frame::Class(_))) {
                return None;
            }
            idx -= 2;
            cur = outer;
        }
        (idx + 1 == *depth && cur == *recv).then_some(label)
    }

    fn kt_expr_inner(&mut self, e: &'a Expr, hex: bool) {
        match &e.kind {
            ExprKind::Lit(l) => self.kt_literal_in(l, hex),
            ExprKind::Local(id) => {
                if self.kt_is_this_local(*id) {
                    self.out.w("this");
                } else if let Some(label) = self.kt_captured_receiver_label(*id) {
                    let label = label.to_owned();
                    self.out.w("this@");
                    self.out.w(&label);
                } else {
                    self.kt_local_name(*id);
                }
            }
            ExprKind::This => self.out.w("this"),
            ExprKind::Super => self.out.w("super"),
            ExprKind::OuterThis(ty) => {
                self.out.w("this@");
                let simple = self.simple_name(*ty);
                self.kt_ident_nav(&simple, NavKind::Type, NavTarget::Type(*ty));
            }
            ExprKind::OuterSuper(ty) => {
                if self.env.is_interface(*ty) {
                    self.out.w("super<");
                    self.kt_class_ref(*ty);
                    self.out.w(">");
                } else {
                    self.out.w("super@");
                    let simple = self.simple_name(*ty);
                    self.kt_ident_nav(&simple, NavKind::Type, NavTarget::Type(*ty));
                }
            }
            ExprKind::Unary { op, e: inner } => self.kt_unary(*op, inner),
            ExprKind::Binary { op, l, r } => self.kt_binary(&e.ty, *op, l, r),
            ExprKind::Cond {
                c: cond,
                t: then,
                e: else_,
            } => {
                self.out.w("if (");
                self.kt_expr(cond, P_NONE);
                self.out.w(") ");
                self.kt_expr(then, P_NONE);
                self.out.w(" else ");
                self.kt_expr(else_, P_NONE);
            }
            ExprKind::Cast { ty, e: inner } => {
                if let JType::Prim(dst) = ty {
                    self.kt_prim_cast(inner, *dst);
                } else {
                    self.kt_expr(inner, P_AS);
                    self.out.w(" as ");
                    let null = if kotlin_cast_prints_non_null(inner) {
                        KtNull::NotNull
                    } else {
                        KtNull::Nullable
                    };
                    self.kt_ty_nav(ty, null, NavKind::Cast);
                }
            }
            ExprKind::InstanceOf { e: inner, ty } => {
                self.kt_expr(inner, P_NAMED);
                self.out.w(" is ");
                self.kt_ty_nav(ty, KtNull::NotNull, NavKind::InstanceOf);
            }
            ExprKind::Field { obj, field } => {
                self.kt_field_access(obj.as_deref(), *field, false, NavKind::FieldRead);
            }
            ExprKind::ExternField { class, name, .. } if self.env.is_kotlin_facade(*class) => {
                // A property of a Kotlin file facade is a top-level property (facades have no
                // Kotlin name): `COROUTINE_SUSPENDED`, imported.
                let pkg = self
                    .aliases
                    .class_name(self.symbols, *class)
                    .package
                    .into_owned();
                self.kt_top_level(&pkg, name);
            }
            ExprKind::ExternField { class, name, .. } => {
                self.kt_class_ref(*class);
                self.out.w(".");
                self.kt_ident(name);
            }
            ExprKind::ArrayIndex { arr, idx } => {
                self.kt_expr(arr, P_POSTFIX);
                self.out.w("[");
                self.kt_expr(idx, P_NONE);
                self.out.w("]");
            }
            ExprKind::ArrayLength(arr) => {
                self.kt_expr(arr, P_POSTFIX);
                self.out.w(".size");
            }
            ExprKind::Assign { target, op, value } => {
                self.kt_assign(target, *op, value);
            }
            ExprKind::Call {
                recv,
                target,
                kind,
                type_args,
                args,
            } => {
                self.kt_call(recv.as_deref(), *target, *kind, type_args, args, false);
            }
            ExprKind::ExternCall {
                class,
                recv,
                kind,
                name,
                args,
                type_args,
                ..
            } => {
                if *kind == InvokeKind::Super {
                    if let Some(r) = recv {
                        match &r.kind {
                            ExprKind::OuterSuper(outer) => {
                                if self.env.is_interface(*outer) {
                                    self.out.w("super<");
                                    self.kt_class_ref(*outer);
                                    self.out.w(">.");
                                } else {
                                    self.out.w("super@");
                                    let simple = self.simple_name(*outer);
                                    self.kt_ident_nav(
                                        &simple,
                                        NavKind::Type,
                                        NavTarget::Type(*outer),
                                    );
                                    self.out.w(".");
                                }
                            }
                            _ => {
                                if self.env.is_interface(*class) {
                                    self.out.w("super<");
                                    self.kt_class_ref(*class);
                                    self.out.w(">.");
                                } else {
                                    self.out.w("super.");
                                }
                            }
                        }
                    } else {
                        self.out.w("super.");
                    }
                } else if let Some(r) = recv {
                    self.kt_expr(r, P_POSTFIX);
                    self.out.w(".");
                } else {
                    self.kt_class_ref(*class);
                    self.out.w(".");
                }
                self.kt_ident(name);
                self.kt_jtype_arg_list(type_args);
                self.kt_synth_args(args);
            }
            ExprKind::SynthCall {
                class,
                recv,
                name,
                type_args,
                args,
            } if name.contains('.') => {
                // A qualified top-level function (`kotlinx.coroutines.suspendCancellableCoroutine`,
                // `kotlinx.coroutines.launch`, which the program does not reference): imported,
                // printed by its simple name (with receiver when an extension call).
                let (pkg, simple) = name.rsplit_once('.').unwrap_or(("", name));
                if let Some(r) = recv {
                    self.kt_record_top_level_import(pkg, simple, NavTarget::Type(*class));
                    if !matches!(r.kind, ExprKind::This) {
                        self.kt_expr(r, P_POSTFIX);
                        self.out.w(".");
                    }
                    self.kt_ident(simple);
                } else {
                    self.kt_top_level(pkg, simple);
                }
                self.kt_jtype_arg_list(type_args);
                self.kt_synth_args(args);
            }
            ExprKind::SynthCall {
                class,
                recv,
                name,
                type_args,
                args,
            } => {
                // Coroutine passes emit `SynthCall { class: current_class, name: "launch" |
                // "async" | "produce" | "toList" }` for kotlinx builder/flow `$default`
                // extensions whose target method is not in DEX symbols; record their top-level
                // import when the corresponding kotlinx facade is referenced in symbols.
                let coro_pkg = match (&**name, recv.is_some()) {
                    ("launch" | "async", _)
                        if self
                            .symbols
                            .lookup_type("Lkotlinx/coroutines/BuildersKt;")
                            .is_some() =>
                    {
                        Some("kotlinx.coroutines")
                    }
                    ("produce", _)
                        if self
                            .symbols
                            .lookup_type("Lkotlinx/coroutines/channels/ProduceKt;")
                            .is_some() =>
                    {
                        Some("kotlinx.coroutines.channels")
                    }
                    ("toList", true)
                        if self
                            .symbols
                            .lookup_type("Lkotlinx/coroutines/flow/FlowKt;")
                            .is_some()
                            && recv
                                .as_ref()
                                .and_then(|r| r.ty.class_id())
                                .is_some_and(|rt| {
                                    self.env.any_in_walk(rt, |t| {
                                        self.kt_desc(t) == "Lkotlinx/coroutines/flow/Flow;"
                                    })
                                }) =>
                    {
                        Some("kotlinx.coroutines.flow")
                    }
                    _ => None,
                };
                if let Some(pkg) = coro_pkg {
                    self.kt_record_top_level_import(pkg, name, NavTarget::Type(*class));
                }
                if let Some(r) = recv {
                    self.kt_expr(r, P_POSTFIX);
                    self.out.w(".");
                } else if !self.is_current(*class) {
                    self.kt_class_ref(*class);
                    self.out.w(".");
                }
                self.kt_ident(name);
                self.kt_jtype_arg_list(type_args);
                self.kt_synth_args(args);
            }
            ExprKind::New {
                ty,
                outer,
                ctor,
                args,
                body,
            } => self.kt_new(ty, outer.as_deref(), *ctor, args, *body),
            ExprKind::NewArray { ty, dims, init } => {
                self.kt_new_array(ty, dims, init.as_deref());
            }
            ExprKind::ArrayLit(items) => self.kt_array_lit(&e.ty, items),
            ExprKind::Lambda {
                params,
                typed_params,
                body,
                ..
            } => self.kt_java_lambda(params, *typed_params, body),
            ExprKind::MethodRef {
                qualifier, method, ..
            } => self.kt_method_ref(qualifier, *method),
            ExprKind::ClassLit(t) => self.kt_class_lit(t),
            ExprKind::CallSite { .. }
            | ExprKind::MethodHandleConst(_)
            | ExprKind::MethodTypeConst(_) => {
                self.kt_marker(e.kind.kotlin_raw_name().unwrap_or("raw expression"));
            }
            // Kotlin expressions (§8)
            ExprKind::SafeCall { recv, call } => self.kt_safe_call(recv, call),
            ExprKind::Elvis { value, default } => self.kt_elvis(value, default),
            ExprKind::NotNull(inner) => {
                self.kt_expr(inner, P_POSTFIX);
                self.out.w("!!");
            }
            ExprKind::StringTemplate(parts) => self.kt_string_template(parts),
            ExprKind::When(w) => self.kt_when_expr(w),
            ExprKind::IfExpr { cond, then, else_ } => {
                self.out.w("if (");
                self.kt_expr(cond, P_NONE);
                self.out.w(") ");
                self.kt_kblock_arm(then);
                self.out.w(" else ");
                self.kt_kblock_arm(else_);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                self.out.w("try ");
                self.kt_kblock_braced(body);
                for c in catches {
                    self.out.w(" catch (");
                    self.kt_local_name_decl(c.param);
                    self.out.w(": ");
                    self.kt_ty_nav(&c.ty, KtNull::NotNull, NavKind::Catch);
                    self.out.w(") ");
                    self.kt_kblock_braced(&c.body);
                }
                if let Some(f) = finally {
                    self.out.w(" finally ");
                    self.kt_body_block(f);
                }
            }
            ExprKind::Run(b) => {
                self.out.w("run ");
                self.kt_kblock_braced(b);
            }
            ExprKind::Range {
                from,
                to,
                kind,
                step,
            } => {
                match kind {
                    RangeKind::Closed => {
                        self.kt_expr(from, P_RANGE);
                        self.out.w("..");
                        self.kt_expr(to, P_RANGE + 1);
                    }
                    RangeKind::Until => {
                        self.kt_expr(from, P_RANGE);
                        self.out.w("..<");
                        self.kt_expr(to, P_RANGE + 1);
                    }
                    RangeKind::DownTo => {
                        self.kt_expr(from, P_INFIX + 1);
                        self.out.w(" downTo ");
                        self.kt_expr(to, P_INFIX + 1);
                    }
                }
                if let Some(s) = step {
                    self.out.w(" step ");
                    self.kt_expr(s, P_INFIX + 1);
                }
            }
            ExprKind::In {
                e: inner,
                range,
                negated,
            } => {
                self.kt_expr(inner, P_NAMED);
                self.out.w(if *negated { " !in " } else { " in " });
                self.kt_expr(range, P_NAMED + 1);
            }
            ExprKind::SafeCast { e: inner, ty } => {
                self.kt_expr(inner, P_AS);
                self.out.w(" as? ");
                self.kt_ktype_nav(ty, NavKind::Cast);
            }
            ExprKind::KCall(k) => self.kt_kcall(k, false),
            ExprKind::KLambda(l) => self.kt_klambda(l),
            ExprKind::CallableRef { recv, target, .. } => {
                self.kt_callable_ref(recv.as_deref(), target);
            }
            ExprKind::PropertyRead { recv, prop } => {
                self.kt_property_access(recv.as_deref(), prop, None, false, false);
            }
            ExprKind::ObjectRef(ty) => self.kt_class_ref(*ty),
            ExprKind::CoroutineContext => {
                self.kt_top_level("kotlin.coroutines", "coroutineContext");
            }
            ExprKind::Remember { keys, calc } => {
                self.kt_compose_runtime("remember");
                if !keys.is_empty() {
                    self.kt_args(keys);
                }
                self.out.w(" ");
                // `remember`'s calculation parameter is `crossinline`: any `return` inside
                // `calc` must target `@remember`, never the enclosing function or lambda.
                self.ktp.lambdas.push("remember".to_owned());
                self.kt_kblock_braced(calc);
                self.ktp.lambdas.pop();
            }
            ExprKind::StructEq { l, r, negated } => {
                self.kt_expr(l, P_EQ);
                self.out.w(if *negated { " != " } else { " == " });
                self.kt_expr(r, P_EQ + 1);
            }
            ExprKind::NotNullCast { ty, e: inner } => {
                self.kt_expr(inner, P_AS);
                self.out.w(" as ");
                self.kt_ty_nav(ty, KtNull::NotNull, NavKind::Cast);
            }
            ExprKind::KNew(n) => self.kt_knew(n),
            ExprKind::BackingField => self.out.w("field"),
            ExprKind::IsInitialized { recv, prop } => self.kt_is_initialized(recv.as_deref(), prop),
            ExprKind::LocalDelegate(inner) => self.kt_expr(inner, P_NONE),
            ExprKind::Spread(inner) => {
                self.out.w("*");
                self.kt_expr(inner, P_PREFIX);
            }
            ExprKind::ComposeConsume { local, .. } => {
                self.kt_expr(local, P_POSTFIX);
                self.out.w(".current");
            }
        }
    }

    /// Writes a Kotlin constructor call `[outer.]T(a, name = b)` (`docs/KOTLIN.md` §4.5).
    fn kt_knew(&mut self, n: &'a crate::kotlin::KNew) {
        if let Some(o) = &n.outer {
            self.kt_expr(o, P_POSTFIX);
            self.out.w(".");
            if let JType::Class {
                ty: id, args: ta, ..
            } = &n.ty
            {
                let simple = self.simple_name(*id);
                self.kt_ident_nav(&simple, NavKind::New, NavTarget::Method(n.ctor));
                self.kt_new_type_args(*id, ta);
            } else {
                self.kt_ty_nav(&n.ty, KtNull::NotNull, NavKind::New);
            }
        } else {
            self.kt_new_type(&n.ty, Some(n.ctor));
        }
        self.kt_kargs(&n.args);
    }

    /// Writes `recv::p.isInitialized`, or `::p.isInitialized` with no receiver.
    fn kt_is_initialized(&mut self, recv: Option<&'a Expr>, prop: &PropRef) {
        let PropRef::Kotlin(pid) = prop else {
            self.kt_marker("isInitialized of a Java property");
            return;
        };
        if let Some(r) = recv {
            self.kt_expr(r, P_POSTFIX);
        }
        self.out.w("::");
        let name = self.kt_property_name(*pid);
        let nav = self.kt_property_nav(*pid, false);
        self.kt_ident_opt_nav(&name, nav);
        self.out.w(".isInitialized");
    }

    fn kt_unary(&mut self, op: JUnOp, inner: &'a Expr) {
        match op {
            JUnOp::Not => {
                // `!is` is `Unary { Not, InstanceOf }` (`docs/KOTLIN.md` §8).
                if let ExprKind::InstanceOf { e: x, ty } = &inner.kind {
                    self.kt_expr(x, P_NAMED);
                    self.out.w(" !is ");
                    self.kt_ty_nav(ty, KtNull::NotNull, NavKind::InstanceOf);
                    return;
                }
                // `!(a == b)` prints `a != b`.
                if let ExprKind::StructEq { l, r, negated } = &inner.kind {
                    self.kt_expr(l, P_EQ);
                    self.out.w(if *negated { " == " } else { " != " });
                    self.kt_expr(r, P_EQ + 1);
                    return;
                }
                self.out.w("!");
                self.kt_expr(inner, P_PREFIX);
            }
            JUnOp::Neg => {
                let avoid_merge = matches!(
                    inner.kind,
                    ExprKind::Unary {
                        op: JUnOp::Neg | JUnOp::PreDec,
                        ..
                    }
                ) || lit_prec_is_negative(&inner.kind);
                self.out.w("-");
                if avoid_merge {
                    self.out.w("(");
                    self.kt_expr(inner, P_NONE);
                    self.out.w(")");
                } else {
                    self.kt_expr(inner, P_PREFIX);
                }
            }
            JUnOp::Plus => {
                let avoid_merge = matches!(
                    inner.kind,
                    ExprKind::Unary {
                        op: JUnOp::Plus | JUnOp::PreInc,
                        ..
                    }
                );
                self.out.w("+");
                if avoid_merge {
                    self.out.w("(");
                    self.kt_expr(inner, P_NONE);
                    self.out.w(")");
                } else {
                    self.kt_expr(inner, P_PREFIX);
                }
            }
            JUnOp::BitNot => {
                self.kt_expr_hex(inner, P_POSTFIX, true);
                self.out.w(".inv()");
            }
            JUnOp::PreInc => {
                self.out.w("++");
                self.kt_write_target(inner, P_PREFIX);
            }
            JUnOp::PreDec => {
                self.out.w("--");
                self.kt_write_target(inner, P_PREFIX);
            }
            JUnOp::PostInc => {
                self.kt_write_target(inner, P_POSTFIX);
                self.out.w("++");
            }
            JUnOp::PostDec => {
                self.kt_write_target(inner, P_POSTFIX);
                self.out.w("--");
            }
        }
    }

    fn kt_binary(&mut self, result_ty: &JType, op: JBinOp, lhs: &'a Expr, rhs: &'a Expr) {
        let p = kt_bin_prec(op);
        let is_infix = p == P_INFIX;
        let hex_lhs = matches!(
            op,
            JBinOp::And | JBinOp::Or | JBinOp::Xor | JBinOp::Shl | JBinOp::Shr | JBinOp::Ushr
        );
        let hex_rhs = matches!(op, JBinOp::And | JBinOp::Or | JBinOp::Xor);

        // String concatenation with a non-String LHS: Kotlin only defines `String.plus`,
        // not `Int.plus(String)`.
        let stringify_lhs = op == JBinOp::Add
            && self.is_java_lang(Some(result_ty), "String")
            && !self.is_java_lang(Some(&lhs.ty), "String");

        // All Kotlin infix calls share one precedence and associate left-to-right, so
        // parenthesise LHS when it is a different infix operator.
        let lhs_prec = if is_infix
            && matches!(&lhs.kind, ExprKind::Binary { op: lop, .. } if kt_bin_prec(*lop) == P_INFIX && *lop != op)
        {
            P_INFIX + 1
        } else {
            p
        };

        if stringify_lhs {
            self.kt_expr(lhs, P_POSTFIX);
            self.out.w(".toString()");
        } else {
            self.kt_expr_hex(lhs, lhs_prec, hex_lhs);
        }

        let tok = match op {
            JBinOp::Mul => " * ",
            JBinOp::Div => " / ",
            JBinOp::Rem => " % ",
            JBinOp::Add => " + ",
            JBinOp::Sub => " - ",
            JBinOp::Shl => " shl ",
            JBinOp::Shr => " shr ",
            JBinOp::Ushr => " ushr ",
            JBinOp::Lt => " < ",
            JBinOp::Le => " <= ",
            JBinOp::Gt => " > ",
            JBinOp::Ge => " >= ",
            JBinOp::Eq => {
                if lhs.ty.is_primitive() && rhs.ty.is_primitive() {
                    " == "
                } else {
                    " === "
                }
            }
            JBinOp::Ne => {
                if lhs.ty.is_primitive() && rhs.ty.is_primitive() {
                    " != "
                } else {
                    " !== "
                }
            }
            JBinOp::And => " and ",
            JBinOp::Xor => " xor ",
            JBinOp::Or => " or ",
            JBinOp::CondAnd => " && ",
            JBinOp::CondOr => " || ",
        };
        self.out.w(tok);
        self.kt_expr_hex(rhs, p + 1, hex_rhs);
    }

    /// Writes the target of an assignment or increment/decrement, tagging a field or
    /// property target as a write when navigation collection is enabled.
    fn kt_write_target(&mut self, e: &'a Expr, min_prec: u8) {
        match &e.kind {
            ExprKind::Field { obj, field } => {
                if !self.enter() {
                    self.out.w("/* dex-rs: nesting too deep */ `dexrs$tooDeep`");
                    return;
                }
                let paren = kt_prec(e) < min_prec;
                if paren {
                    self.out.w("(");
                }
                let start = self.out.start();
                self.kt_field_access(obj.as_deref(), *field, false, NavKind::FieldWrite);
                if let Some(prov) = e.prov {
                    self.out.span(start, SpanId::Expr(prov));
                }
                if paren {
                    self.out.w(")");
                }
                self.leave();
            }
            ExprKind::PropertyRead { recv, prop } => {
                if !self.enter() {
                    self.out.w("/* dex-rs: nesting too deep */ `dexrs$tooDeep`");
                    return;
                }
                let paren = kt_prec(e) < min_prec;
                if paren {
                    self.out.w("(");
                }
                let start = self.out.start();
                self.kt_property_access(recv.as_deref(), prop, None, false, true);
                if let Some(prov) = e.prov {
                    self.out.span(start, SpanId::Expr(prov));
                }
                if paren {
                    self.out.w(")");
                }
                self.leave();
            }
            _ => self.kt_expr(e, min_prec),
        }
    }

    fn kt_assign(&mut self, target: &'a Expr, op: Option<JBinOp>, value: &'a Expr) {
        if op.is_none() {
            if let ExprKind::PropertyRead { recv, prop } = &target.kind {
                self.kt_property_access(recv.as_deref(), prop, Some(value), false, true);
                return;
            }
        }
        match op {
            None => {
                self.kt_write_target(target, P_POSTFIX);
                self.out.w(" = ");
                self.kt_expr(value, P_NONE);
            }
            Some(JBinOp::Add | JBinOp::Sub | JBinOp::Mul | JBinOp::Div | JBinOp::Rem) => {
                self.kt_write_target(target, P_POSTFIX);
                let tok = match op {
                    Some(JBinOp::Add) => " += ",
                    Some(JBinOp::Sub) => " -= ",
                    Some(JBinOp::Mul) => " *= ",
                    Some(JBinOp::Div) => " /= ",
                    _ => " %= ",
                };
                self.out.w(tok);
                self.kt_expr(value, P_NONE);
            }
            Some(bit_op) => {
                // Kotlin has no bitwise/shift compound assignment (`&=`, `<<=`, ...).
                // Only expand `target = target <op> value` when `target` is a pure simple
                // target with no sub-expressions, avoiding both side-effect duplication
                // (JLS §15.26.2) and exponential blowup on nested compound assignments.
                if !kt_simple_assign_target(target) {
                    self.kt_marker("compound bitwise assignment");
                    return;
                }
                let hex = matches!(bit_op, JBinOp::And | JBinOp::Or | JBinOp::Xor);
                self.kt_write_target(target, P_POSTFIX);
                self.out.w(" = ");
                self.kt_expr(target, P_INFIX + 1);
                self.out.w(match bit_op {
                    JBinOp::And => " and ",
                    JBinOp::Or => " or ",
                    JBinOp::Xor => " xor ",
                    JBinOp::Shl => " shl ",
                    JBinOp::Shr => " shr ",
                    _ => " ushr ",
                });
                self.kt_expr_hex(value, P_INFIX + 1, hex);
            }
        }
    }

    /// Primitive-to-primitive conversion (`docs/KOTLIN.md` §3.3, §5.3).
    fn kt_prim_cast(&mut self, inner: &'a Expr, dst: Prim) {
        if inner.ty == JType::Prim(dst) {
            self.kt_expr(inner, P_POSTFIX);
            return;
        }
        let hex = matches!(dst, Prim::Byte) && self.tidy;
        self.kt_expr_hex(inner, P_POSTFIX, hex);
        match (inner.ty.prim(), dst) {
            (Some(Prim::Char), Prim::Int) => self.out.w(".code"),
            (Some(Prim::Char), Prim::Byte) => self.out.w(".code.toByte()"),
            (Some(Prim::Char), Prim::Short) => self.out.w(".code.toShort()"),
            (Some(Prim::Char), Prim::Long) => self.out.w(".code.toLong()"),
            (Some(Prim::Char), Prim::Float) => self.out.w(".code.toFloat()"),
            (Some(Prim::Char), Prim::Double) => self.out.w(".code.toDouble()"),
            (Some(Prim::Int), Prim::Char) => self.out.w(".toChar()"),
            (_, Prim::Char) => self.out.w(".toInt().toChar()"),
            (Some(Prim::Float | Prim::Double), Prim::Byte) => self.out.w(".toInt().toByte()"),
            (Some(Prim::Float | Prim::Double), Prim::Short) => self.out.w(".toInt().toShort()"),
            (_, Prim::Byte) => self.out.w(".toByte()"),
            (_, Prim::Short) => self.out.w(".toShort()"),
            (_, Prim::Int) => self.out.w(".toInt()"),
            (_, Prim::Long) => self.out.w(".toLong()"),
            (_, Prim::Float) => self.out.w(".toFloat()"),
            (_, Prim::Double) => self.out.w(".toDouble()"),
            (_, Prim::Boolean | Prim::Void) => {}
        }
    }

    /// The name an access to `field` prints: that of the property the field backs, so that the
    /// access and the declaration agree (metadata keeps the source name where the obfuscator
    /// renamed the field), else the field's own.
    fn kt_field_name(&self, field: FieldId, write: bool) -> &'a str {
        if let Some(p) = self.ktp.field_props.get(&field) {
            let same = if write { p.write } else { p.read };
            if same {
                return p.name;
            }
        } else if let Some(name) = self.env.kotlin_field_property(field) {
            return name;
        }
        self.aliases.field_name(self.symbols, field)
    }

    fn kt_field_access(
        &mut self,
        obj: Option<&'a Expr>,
        field: FieldId,
        no_recv: bool,
        nav_kind: NavKind,
    ) {
        let name = self.kt_field_name(field, nav_kind == NavKind::FieldWrite);
        let nav_target = NavTarget::Field(field);
        if no_recv {
            self.kt_ident_nav(name, nav_kind, nav_target);
            return;
        }
        if let Some(o) = obj {
            self.kt_expr(o, P_POSTFIX);
            self.out.w(".");
            self.kt_ident_nav(name, nav_kind, nav_target);
            return;
        }
        if let Some(c) = self.symbols.get_field(field).map(|f| f.class) {
            if self.env.is_kotlin_facade(c) {
                let pkg = self
                    .aliases
                    .class_name(self.symbols, c)
                    .package
                    .into_owned();
                self.kt_top_level_nav(&pkg, name, Some((nav_kind, nav_target, nav_target)));
                return;
            }
            if self.kt_static_qualified(c) {
                if nav_kind == NavKind::FieldWrite && self.kt_initialises_static(c) {
                    self.out.w("this.");
                } else {
                    self.kt_class_ref(c);
                    self.out.w(".");
                }
            }
        }
        self.kt_ident_nav(name, nav_kind, nav_target);
    }

    /// Writes `super.`, `super<I>.`, or `super@Outer.` for an `InvokeKind::Super` call.
    /// Returns `false` after writing a marker when `recv` is not a `super` receiver.
    fn kt_super_prefix(&mut self, recv: Option<&'a Expr>, target: MethodId) -> bool {
        if let Some(r) = recv {
            match &r.kind {
                ExprKind::OuterSuper(outer) => {
                    if self.env.is_interface(*outer) {
                        self.out.w("super<");
                        self.kt_class_ref(*outer);
                        self.out.w(">.");
                    } else {
                        self.out.w("super@");
                        let simple = self.simple_name(*outer);
                        self.kt_ident_nav(&simple, NavKind::Type, NavTarget::Type(*outer));
                        self.out.w(".");
                    }
                }
                ExprKind::Super => {
                    let class = self.symbols.get_method(target).map(|m| m.class);
                    if let Some(c) = class.filter(|c| self.env.is_interface(*c)) {
                        self.out.w("super<");
                        self.kt_class_ref(c);
                        self.out.w(">.");
                    } else {
                        self.out.w("super.");
                    }
                }
                _ => {
                    self.kt_marker("invoke-super on non-this receiver");
                    return false;
                }
            }
        } else {
            let class = self.symbols.get_method(target).map(|m| m.class);
            if let Some(c) = class.filter(|c| self.env.is_interface(*c)) {
                self.out.w("super<");
                self.kt_class_ref(c);
                self.out.w(">.");
            } else {
                self.out.w("super.");
            }
        }
        true
    }

    /// `uppercase` / `lowercase` when `target(args)` is `String.toUpperCase(Locale.ROOT)` /
    /// `String.toLowerCase(Locale.ROOT)`, the inline bodies of Kotlin's `uppercase()` and
    /// `lowercase()`.
    fn root_locale_case(
        &self,
        target: MethodId,
        kind: InvokeKind,
        args: &[Expr],
    ) -> Option<&'static str> {
        if kind != InvokeKind::Virtual {
            return None;
        }
        let sym = self.symbols.get_method(target)?;
        if names::type_descriptor(self.symbols, sym.class)? != "Ljava/lang/String;"
            || !names::proto_matches(
                self.symbols,
                sym.proto,
                "(Ljava/util/Locale;)Ljava/lang/String;",
            )
        {
            return None;
        }
        let case = match self.symbols.get_string(sym.name)? {
            "toUpperCase" => "uppercase",
            "toLowerCase" => "lowercase",
            _ => return None,
        };
        let [
            Expr {
                kind: ExprKind::Field { obj: None, field },
                ..
            },
        ] = args
        else {
            return None;
        };
        let f = self.symbols.get_field(*field)?;
        (names::type_descriptor(self.symbols, f.class)? == "Ljava/util/Locale;"
            && self.symbols.get_string(f.name)? == "ROOT")
            .then_some(case)
    }

    fn kt_call(
        &mut self,
        recv: Option<&'a Expr>,
        target: InvokeTarget,
        kind: InvokeKind,
        type_args: &[JType],
        args: &'a [Expr],
        no_recv: bool,
    ) {
        let InvokeTarget::Method(target) = target else {
            self.kt_marker("non-method call target");
            return;
        };
        let nav_target = NavTarget::Method(target);
        if let (Some(case), false, Some(r)) =
            (self.root_locale_case(target, kind, args), no_recv, recv)
        {
            // `s.uppercase()` / `s.lowercase()` are inline `toUpperCase(Locale.ROOT)` /
            // `toLowerCase(Locale.ROOT)` calls; kotlinc rejects the deprecated JVM forms.
            self.kt_expr(r, P_POSTFIX);
            self.out.w(".");
            self.out.w_nav(case, NavKind::Call, nav_target);
            self.out.w("()");
            return;
        }
        if kind != InvokeKind::Static {
            if let Some(b) = mapped_builtin(self.symbols, self.env, target) {
                match b.form {
                    BuiltinForm::Property => {
                        if !no_recv {
                            if kind == InvokeKind::Super {
                                if !self.kt_super_prefix(recv, target) {
                                    return;
                                }
                            } else if let Some(r) = recv {
                                self.kt_expr(r, P_POSTFIX);
                                self.out.w(".");
                            }
                        }
                        self.out.w_nav(b.name, NavKind::Call, nav_target);
                        return;
                    }
                    BuiltinForm::Call => {
                        if !no_recv {
                            if kind == InvokeKind::Super {
                                if !self.kt_super_prefix(recv, target) {
                                    return;
                                }
                            } else if let Some(r) = recv {
                                self.kt_expr(r, P_POSTFIX);
                                self.out.w(".");
                            }
                        }
                        self.out.w_nav(b.name, NavKind::Call, nav_target);
                        self.kt_args(args);
                        return;
                    }
                    BuiltinForm::JavaReceiver(java_cls) => {
                        if !no_recv {
                            self.out.w("(");
                            if kind == InvokeKind::Super {
                                match recv.map(|r| &r.kind) {
                                    Some(ExprKind::OuterSuper(outer)) => {
                                        self.out.w("this@");
                                        let simple = self.simple_name(*outer);
                                        self.kt_ident_nav(
                                            &simple,
                                            NavKind::Type,
                                            NavTarget::Type(*outer),
                                        );
                                    }
                                    Some(ExprKind::Super) | None => self.out.w("this"),
                                    _ => {
                                        self.kt_marker("invoke-super on non-this receiver");
                                        return;
                                    }
                                }
                            } else {
                                match recv {
                                    Some(r) => self.kt_expr(r, P_AS),
                                    None => self.out.w("this"),
                                }
                            }
                            self.out.w(" as ");
                            self.out.w(java_cls);
                            self.out.w(").");
                        }
                        self.out.w_nav(b.name, NavKind::Call, nav_target);
                        self.kt_args(args);
                        return;
                    }
                }
            }
        }
        let name = self
            .env
            .kotlin_method_rename(target)
            .unwrap_or_else(|| self.aliases.method_name(self.symbols, target));
        if no_recv {
            if let Some(c) = self.symbols.get_method(target).map(|m| m.class) {
                if self.env.is_kotlin_facade(c) {
                    let pkg = self
                        .aliases
                        .class_name(self.symbols, c)
                        .package
                        .into_owned();
                    self.kt_record_top_level_import(&pkg, name, nav_target);
                }
            }
            self.kt_ident_nav(name, NavKind::Call, nav_target);
            self.kt_jtype_arg_list(type_args);
            self.kt_args(args);
            return;
        }
        match kind {
            InvokeKind::Super => {
                if !self.kt_super_prefix(recv, target) {
                    return;
                }
                self.kt_ident_nav(name, NavKind::Call, nav_target);
            }
            InvokeKind::Static => {
                if let Some(c) = self.symbols.get_method(target).map(|m| m.class) {
                    if self.env.is_kotlin_facade(c) {
                        let pkg = self
                            .aliases
                            .class_name(self.symbols, c)
                            .package
                            .into_owned();
                        self.kt_top_level_nav(
                            &pkg,
                            name,
                            Some((NavKind::Call, nav_target, nav_target)),
                        );
                        self.kt_jtype_arg_list(type_args);
                        self.kt_args(args);
                        return;
                    }
                    if self.kt_static_qualified(c) {
                        self.kt_class_ref(c);
                        self.out.w(".");
                    }
                }
                self.kt_ident_nav(name, NavKind::Call, nav_target);
            }
            _ => {
                if let Some(c) = self.symbols.get_method(target).map(|m| m.class) {
                    if self.env.is_kotlin_facade(c) {
                        let pkg = self
                            .aliases
                            .class_name(self.symbols, c)
                            .package
                            .into_owned();
                        self.kt_record_top_level_import(&pkg, name, nav_target);
                    }
                }
                if let Some(r) = recv {
                    let omit_this = matches!(r.kind, ExprKind::This)
                        && self
                            .symbols
                            .get_method(target)
                            .is_some_and(|m| self.is_current(m.class))
                        && type_args.is_empty();
                    if !omit_this {
                        self.kt_expr(r, P_POSTFIX);
                        self.out.w(".");
                    }
                }
                self.kt_ident_nav(name, NavKind::Call, nav_target);
            }
        }
        self.kt_jtype_arg_list(type_args);
        self.kt_args(args);
    }

    fn kt_kcall(&mut self, k: &'a KCall, no_recv: bool) {
        let nav_target = NavTarget::Method(k.target);
        let plain_args = k.args.iter().all(|a| a.name.is_none())
            && k.default.is_none()
            && !k.suspend
            && !k.composable;
        if plain_args && k.kind != InvokeKind::Static {
            if let Some(b) = mapped_builtin(self.symbols, self.env, k.target) {
                match b.form {
                    BuiltinForm::Property => {
                        if !no_recv {
                            if k.kind == InvokeKind::Super {
                                if !self.kt_super_prefix(k.recv.as_ref(), k.target) {
                                    return;
                                }
                            } else if let Some(r) = &k.recv {
                                self.kt_expr(r, P_POSTFIX);
                                self.out.w(".");
                            }
                        }
                        self.out.w_nav(b.name, NavKind::Call, nav_target);
                        return;
                    }
                    BuiltinForm::Call => {
                        if !no_recv {
                            if k.kind == InvokeKind::Super {
                                if !self.kt_super_prefix(k.recv.as_ref(), k.target) {
                                    return;
                                }
                            } else if let Some(r) = &k.recv {
                                self.kt_expr(r, P_POSTFIX);
                                self.out.w(".");
                            }
                        }
                        self.out.w_nav(b.name, NavKind::Call, nav_target);
                        self.kt_kargs(&k.args);
                        return;
                    }
                    BuiltinForm::JavaReceiver(java_cls) => {
                        if !no_recv {
                            self.out.w("(");
                            if k.kind == InvokeKind::Super {
                                match k.recv.as_ref().map(|r| &r.kind) {
                                    Some(ExprKind::OuterSuper(outer)) => {
                                        self.out.w("this@");
                                        let simple = self.simple_name(*outer);
                                        self.kt_ident_nav(
                                            &simple,
                                            NavKind::Type,
                                            NavTarget::Type(*outer),
                                        );
                                    }
                                    Some(ExprKind::Super) | None => self.out.w("this"),
                                    _ => {
                                        self.kt_marker("invoke-super on non-this receiver");
                                        return;
                                    }
                                }
                            } else {
                                match &k.recv {
                                    Some(r) => self.kt_expr(r, P_AS),
                                    None => self.out.w("this"),
                                }
                            }
                            self.out.w(" as ");
                            self.out.w(java_cls);
                            self.out.w(").");
                        }
                        self.out.w_nav(b.name, NavKind::Call, nav_target);
                        self.kt_kargs(&k.args);
                        return;
                    }
                }
            }
        }
        let name = self
            .env
            .kotlin_method_rename(k.target)
            .unwrap_or_else(|| self.aliases.method_name(self.symbols, k.target));
        if no_recv {
            if let Some(c) = self.symbols.get_method(k.target).map(|m| m.class) {
                if self.env.is_kotlin_facade(c) {
                    let pkg = self
                        .aliases
                        .class_name(self.symbols, c)
                        .package
                        .into_owned();
                    self.kt_record_top_level_import(&pkg, name, nav_target);
                }
            }
            self.kt_ident_nav(name, NavKind::Call, nav_target);
            self.kt_kargs(&k.args);
            return;
        }
        match k.kind {
            InvokeKind::Super => {
                if !self.kt_super_prefix(k.recv.as_ref(), k.target) {
                    return;
                }
                self.kt_ident_nav(name, NavKind::Call, nav_target);
            }
            InvokeKind::Static => {
                if let Some(c) = self.symbols.get_method(k.target).map(|m| m.class) {
                    if self.env.is_kotlin_facade(c) {
                        let pkg = self
                            .aliases
                            .class_name(self.symbols, c)
                            .package
                            .into_owned();
                        self.kt_top_level_nav(
                            &pkg,
                            name,
                            Some((NavKind::Call, nav_target, nav_target)),
                        );
                        self.kt_kargs_call(k);
                        return;
                    }
                    if self.kt_static_qualified(c) {
                        self.kt_class_ref(c);
                        self.out.w(".");
                    }
                }
                self.kt_ident_nav(name, NavKind::Call, nav_target);
            }
            _ => {
                if let Some(c) = self.symbols.get_method(k.target).map(|m| m.class) {
                    if self.env.is_kotlin_facade(c) {
                        let pkg = self
                            .aliases
                            .class_name(self.symbols, c)
                            .package
                            .into_owned();
                        self.kt_record_top_level_import(&pkg, name, nav_target);
                    }
                }
                if let Some(r) = &k.recv {
                    let omit_this = matches!(r.kind, ExprKind::This)
                        && self
                            .symbols
                            .get_method(k.target)
                            .is_some_and(|m| self.is_current(m.class));
                    if !omit_this {
                        self.kt_expr(r, P_POSTFIX);
                        self.out.w(".");
                    }
                }
                self.kt_ident_nav(name, NavKind::Call, nav_target);
            }
        }
        self.kt_kargs_call(k);
    }

    fn kt_kargs_call(&mut self, k: &'a KCall) {
        let trailing = matches!(
            k.args.last(),
            Some(crate::kotlin::KArg {
                name: None,
                value: Expr {
                    kind: ExprKind::KLambda(lam),
                    ..
                },
                ..
            }) if k.default.is_some() || lam.suspend
        );
        if trailing {
            if let Some((last, init)) = k.args.split_last() {
                if !init.is_empty() {
                    self.kt_kargs(init);
                }
                self.out.w(" ");
                self.kt_expr(&last.value, P_NONE);
                return;
            }
        }
        self.kt_kargs(&k.args);
    }

    fn kt_synth_args(&mut self, args: &'a [Expr]) {
        let trailing = matches!(
            args.last(),
            Some(Expr {
                kind: ExprKind::KLambda(_),
                ..
            })
        );
        if trailing {
            if let Some((last, init)) = args.split_last() {
                if !init.is_empty() {
                    self.kt_args(init);
                }
                self.out.w(" ");
                self.kt_expr(last, P_NONE);
                return;
            }
        }
        self.kt_args(args);
    }

    fn kt_kargs(&mut self, args: &'a [crate::kotlin::KArg]) {
        self.out.w("(");
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            if let Some(n) = &a.name {
                self.kt_ident(n);
                self.out.w(" = ");
            }
            self.kt_expr(&a.value, P_NONE);
        }
        self.out.w(")");
    }

    fn kt_jtype_arg_list(&mut self, types: &[JType]) {
        if types.is_empty() {
            return;
        }
        self.out.w("<");
        for (i, t) in types.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.kt_ty_nav(t, KtNull::NotNull, NavKind::TypeArg);
        }
        self.out.w(">");
    }

    fn kt_safe_call(&mut self, recv: &'a Expr, call: &'a Expr) {
        // A safe call to a Java-only member (`Object.wait`) cannot print `recv?.wait()`.
        if let ExprKind::Call {
            target: InvokeTarget::Method(target),
            kind,
            args,
            ..
        } = &call.kind
        {
            if !matches!(kind, InvokeKind::Static | InvokeKind::Super) {
                if let Some(b) = mapped_builtin(self.symbols, self.env, *target) {
                    if let BuiltinForm::JavaReceiver(java_cls) = b.form {
                        self.kt_expr(recv, P_POSTFIX);
                        self.out.w("?.let { (it as ");
                        self.out.w(java_cls);
                        self.out.w(").");
                        self.out
                            .w_nav(b.name, NavKind::Call, NavTarget::Method(*target));
                        self.kt_args(args);
                        self.out.w(" }");
                        return;
                    }
                }
            }
        }
        self.kt_expr(recv, P_POSTFIX);
        self.out.w("?.");
        match &call.kind {
            ExprKind::Call {
                target,
                kind,
                type_args,
                args,
                ..
            } => self.kt_call(None, *target, *kind, type_args, args, true),
            ExprKind::KCall(k) => self.kt_kcall(k, true),
            ExprKind::ExternCall { name, args, .. } | ExprKind::SynthCall { name, args, .. } => {
                self.kt_ident(name);
                self.kt_args(args);
            }
            ExprKind::Field { field, .. } => {
                self.kt_field_access(None, *field, true, NavKind::FieldRead);
            }
            ExprKind::PropertyRead { prop, .. } => {
                self.kt_property_access(Some(recv), prop, None, true, false);
            }
            _ => self.kt_expr(call, P_POSTFIX),
        }
    }

    fn kt_elvis(&mut self, value: &'a Expr, default: &'a ElvisDefault) {
        self.kt_expr(value, P_ELVIS + 1);
        self.out.w(" ?: ");
        match default {
            ElvisDefault::Expr(e) => self.kt_expr(e, P_ELVIS),
            ElvisDefault::Return(e) => self.kt_return(e.as_ref()),
            ElvisDefault::Throw(e) => {
                self.out.w("throw ");
                self.kt_expr(e, P_NONE);
            }
            ElvisDefault::Break(l) => self.kt_elvis_break(*l),
            ElvisDefault::Continue(l) => self.kt_elvis_continue(*l),
        }
    }

    fn kt_new(
        &mut self,
        ty: &JType,
        outer: Option<&'a Expr>,
        ctor: Option<MethodId>,
        args: &'a [Expr],
        body: Option<dexrs_model::ClassId>,
    ) {
        if let Some(anon_id) = body {
            self.out.w("object : ");
            self.kt_new_type(ty, None);
            let is_iface = ty.class_id().is_some_and(|t| {
                self.env.is_interface(t) || super::types::function_arity(self.kt_desc(t)).is_some()
            });
            if !is_iface || !args.is_empty() {
                self.kt_ctor_args(ty.class_id(), ctor, args);
            }
            if let Some(c) = self.classes.get(&anon_id).copied() {
                self.out.w(" ");
                self.kt_anonymous_body(c);
            }
            return;
        }
        if let Some(o) = outer {
            self.kt_expr(o, P_POSTFIX);
            self.out.w(".");
            if let JType::Class {
                ty: id, args: ta, ..
            } = ty
            {
                let simple = self.simple_name(*id);
                let target = ctor.map_or(NavTarget::Type(*id), NavTarget::Method);
                self.kt_ident_nav(&simple, NavKind::New, target);
                self.kt_new_type_args(*id, ta);
            } else {
                self.kt_ty_nav(ty, KtNull::NotNull, NavKind::New);
            }
            self.kt_ctor_args(ty.class_id(), ctor, args);
            return;
        }
        self.kt_new_type(ty, ctor);
        self.kt_ctor_args(ty.class_id(), ctor, args);
    }

    /// Writes the type in a construction `C<A>(..)` (using `<Any?>` for a raw generic type).
    fn kt_new_type(&mut self, ty: &JType, ctor: Option<MethodId>) {
        if let JType::Class {
            ty: id,
            args,
            outer,
        } = ty
        {
            let target = ctor.map_or(NavTarget::Type(*id), NavTarget::Method);
            if args.is_empty() {
                if let Some(o) = outer {
                    self.kt_ty_nav(o, KtNull::NotNull, NavKind::Type);
                    self.out.w(".");
                    let simple = self.simple_name(*id);
                    self.kt_ident_nav(&simple, NavKind::New, target);
                } else {
                    self.kt_class_ref_target(*id, NavKind::New, target);
                }
                self.kt_any_args(*id);
                return;
            }
            let fun =
                super::types::function_arity(self.kt_desc(*id)).filter(|n| args.len() == n + 1);
            if fun.is_none() {
                if self.ty_depth >= crate::MAX_TYPE_DEPTH {
                    self.mark_too_deep(None);
                    self.out
                        .w("/* dex-rs: type nesting too deep */ `dexrs$tooDeep`");
                    return;
                }
                self.ty_depth += 1;
                if let Some(m) = self.kt_mapped(*id) {
                    let name = m.mutable.unwrap_or(m.kotlin);
                    self.kt_builtin_nav(name, Some((NavKind::New, target)));
                } else if let Some(o) = outer {
                    self.kt_ty_nav(o, KtNull::NotNull, NavKind::Type);
                    self.out.w(".");
                    let simple = self.simple_name(*id);
                    self.kt_ident_nav(&simple, NavKind::New, target);
                } else {
                    self.kt_class_ref_target(*id, NavKind::New, target);
                }
                self.kt_new_type_args(*id, args);
                self.ty_depth = self.ty_depth.saturating_sub(1);
                return;
            }
        }
        self.kt_ty_nav(ty, KtNull::NotNull, NavKind::New);
    }

    fn kt_new_type_args(&mut self, id: TypeId, args: &[JTypeArg]) {
        if args.is_empty() {
            self.kt_any_args(id);
            return;
        }
        self.out.w("<");
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            match a {
                JTypeArg::Type(t) | JTypeArg::Extends(t) | JTypeArg::Super(t) => {
                    self.kt_ty_nav(t, KtNull::NotNull, NavKind::TypeArg);
                }
                JTypeArg::Any => {
                    self.kt_builtin("kotlin.Any");
                    self.out.w("?");
                }
            }
        }
        self.out.w(">");
    }

    /// `IntArray(n)`, `arrayOfNulls<T>(n)`, `intArrayOf(..)`, `Array(a) { IntArray(b) }`
    /// (`docs/KOTLIN.md` §5.5).
    fn kt_new_array(&mut self, ty: &JType, dims: &'a [Expr], init: Option<&'a [Expr]>) {
        if let Some(items) = init {
            self.kt_array_lit(ty, items);
            return;
        }
        if !matches!(ty, JType::Array(_)) {
            self.kt_marker("non-array NewArray type");
            return;
        }
        if dims.is_empty() {
            self.kt_marker("empty array dimensions");
            return;
        }
        // Multi-dimensional creation is valid only when every inner dimension is a
        // constant (`docs/KOTLIN.md` §5.5); check once up front (O(d), not O(d^2)).
        if dims.len() > 1
            && !dims
                .iter()
                .skip(1)
                .all(|d| matches!(d.kind, ExprKind::Lit(Literal::Int(_))))
        {
            self.kt_marker("multi-dimensional array");
            return;
        }
        self.kt_new_array_dims(ty, dims);
    }

    fn kt_new_array_dims(&mut self, ty: &JType, dims: &'a [Expr]) {
        let JType::Array(elem) = ty else {
            self.kt_marker("non-array NewArray type");
            return;
        };
        match dims {
            [] => {
                self.kt_marker("empty array dimensions");
            }
            [only] => match &**elem {
                JType::Prim(p) => {
                    self.out.w(prim_array(*p));
                    self.out.w("(");
                    self.kt_expr(only, P_NONE);
                    self.out.w(")");
                }
                t => {
                    self.out.w("arrayOfNulls<");
                    self.kt_ty_nav(t, KtNull::NotNull, NavKind::TypeArg);
                    self.out.w(">(");
                    self.kt_expr(only, P_NONE);
                    self.out.w(")");
                }
            },
            [first, rest @ ..] => {
                if !self.enter() {
                    self.out.w("/* dex-rs: nesting too deep */ `dexrs$tooDeep`");
                    return;
                }
                self.kt_builtin("kotlin.Array");
                self.out.w("(");
                self.kt_expr(first, P_NONE);
                self.out.w(") { ");
                self.kt_new_array_dims(elem, rest);
                self.out.w(" }");
                self.leave();
            }
        }
    }

    fn kt_array_lit(&mut self, array_ty: &JType, items: &'a [Expr]) {
        if let JType::Array(elem) = array_ty {
            if let JType::Prim(p) = &**elem {
                self.out.w(prim_array_of(*p));
                self.kt_args(items);
                return;
            }
            self.out.w("arrayOf<");
            self.kt_ty_nav(elem, KtNull::Nullable, NavKind::TypeArg);
            self.out.w(">");
            self.kt_args(items);
            return;
        }
        self.out.w("arrayOf");
        self.kt_args(items);
    }

    /// Class literal (`docs/KOTLIN.md` §5.5, §5.6):
    /// - primitive `int.class` -> `java.lang.Integer.TYPE`
    /// - box `Integer.class` -> `Int::class.javaObjectType`
    /// - `Object.class` -> `Any::class.java`
    /// - other `X.class` -> `X::class.java` (no type arguments on generic classes).
    fn kt_class_lit(&mut self, t: &JType) {
        match t {
            JType::Prim(p) => {
                self.out.w(match p {
                    Prim::Void => "java.lang.Void.TYPE",
                    Prim::Boolean => "java.lang.Boolean.TYPE",
                    Prim::Byte => "java.lang.Byte.TYPE",
                    Prim::Short => "java.lang.Short.TYPE",
                    Prim::Char => "java.lang.Character.TYPE",
                    Prim::Int => "java.lang.Integer.TYPE",
                    Prim::Long => "java.lang.Long.TYPE",
                    Prim::Float => "java.lang.Float.TYPE",
                    Prim::Double => "java.lang.Double.TYPE",
                });
            }
            JType::Class { ty, .. } => {
                if let Some(box_kt) = box_kotlin_name(self.kt_desc(*ty)) {
                    self.kt_builtin_nav(box_kt, Some((NavKind::ClassLit, NavTarget::Type(*ty))));
                    self.out.w("::class.javaObjectType");
                    return;
                }
                self.kt_class_literal_ty(t);
                self.out.w("::class.java");
            }
            JType::Array(_) => {
                self.kt_class_literal_ty(t);
                self.out.w("::class.java");
            }
            other => {
                self.kt_ty_nav(other, KtNull::NotNull, NavKind::ClassLit);
                self.out.w("::class.java");
            }
        }
    }

    fn kt_java_lambda(&mut self, params: &[LocalId], typed_params: bool, body: &'a LambdaBody) {
        let has_ret = java_lambda_has_return(body);
        let lbl = has_ret.then(|| self.fresh_kt_label("lam"));
        if let Some(l) = &lbl {
            self.out.w(l);
            self.out.w("@ ");
            self.ktp.lambdas.push(l.clone());
        }
        self.out.w("{");
        if !params.is_empty() {
            self.out.w(" ");
            for (i, p) in params.iter().enumerate() {
                if i > 0 {
                    self.out.w(", ");
                }
                self.kt_local_name_decl(*p);
                if typed_params {
                    if let Some(d) = self.local_decl(*p) {
                        self.out.w(": ");
                        match &d.kotlin {
                            Some(k) => self.kt_ktype(&k.ty),
                            None => self.kt_ty(&d.ty, KtNull::Nullable),
                        }
                    }
                }
            }
            self.out.w(" ->");
        }
        match body {
            LambdaBody::Expr(e) => {
                self.out.w(" ");
                self.kt_expr(e, P_NONE);
                self.out.w(" ");
            }
            LambdaBody::Block(stmts) => {
                if !stmts.is_empty() {
                    self.out.nl();
                    self.out.indent += 1;
                    self.kt_stmts(stmts);
                    self.out.indent -= 1;
                }
            }
        }
        self.out.w("}");
        if lbl.is_some() {
            self.ktp.lambdas.pop();
        }
    }

    fn kt_klambda(&mut self, l: &'a KLambda) {
        if let Some(sam) = l.sam_ctor {
            self.kt_class_ref(sam);
            self.out.w(" ");
        }
        if l.composable {
            self.out.w("@");
            self.kt_compose_runtime("Composable");
            self.out.w(" ");
        }
        let has_ret = lambda_has_return(&l.body.stmts, l.body.value.as_deref());
        let lbl = has_ret.then(|| self.fresh_kt_label("lam"));
        if let Some(l_name) = &lbl {
            self.out.w(l_name);
            self.out.w("@ ");
            self.ktp.lambdas.push(l_name.clone());
        }
        self.out.w("{");
        let implicit_it = matches!(l.params.as_slice(), [p] if p.it);
        if !l.params.is_empty() && !implicit_it {
            self.out.w(" ");
            for (i, p) in l.params.iter().enumerate() {
                if i > 0 {
                    self.out.w(", ");
                }
                self.kt_local_name_decl(p.local);
                if p.typed {
                    if let Some(d) = self.local_decl(p.local) {
                        self.out.w(": ");
                        match &d.kotlin {
                            Some(k) => self.kt_ktype(&k.ty),
                            None => self.kt_ty(&d.ty, KtNull::Nullable),
                        }
                    }
                }
            }
            self.out.w(" ->");
        }
        if l.body.stmts.is_empty() {
            if let Some(v) = &l.body.value {
                self.out.w(" ");
                self.kt_expr(v, P_NONE);
                self.out.w(" ");
            }
        } else {
            self.out.nl();
            self.out.indent += 1;
            self.kt_kblock_inner(&l.body);
            self.out.indent -= 1;
        }
        self.out.w("}");
        if lbl.is_some() {
            self.ktp.lambdas.pop();
        }
    }

    /// Emits a lambda wrapper for a callable/method reference to a Java-only member
    /// (`Object.wait`, `notify`, `notifyAll`, `Character.charValue`, `Boolean.booleanValue`)
    /// that Kotlin does not expose on the mapped type.
    fn kt_java_receiver_ref(
        &mut self,
        bound_recv: Option<&'a Expr>,
        java_cls: &str,
        member_name: &str,
        m: MethodId,
    ) {
        let param_count = self
            .symbols
            .get_method(m)
            .and_then(|s| self.symbols.get_proto(s.proto))
            .map_or(0, |p| p.params.len());
        if let Some(r) = bound_recv {
            // Only wrap a bound receiver in a lambda if evaluating it is pure; otherwise
            // a lambda would defer/repeat the receiver's side effects.
            if !matches!(
                r.kind,
                ExprKind::Local(_) | ExprKind::This | ExprKind::OuterThis(_)
            ) {
                self.kt_marker("callable reference to Java-only method");
                return;
            }
            self.out.w("{ ");
            if param_count > 0 {
                for i in 0..param_count {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    self.out.w(&format!("p{i}"));
                }
                self.out.w(" -> ");
            }
            self.out.w("(");
            self.kt_expr(r, P_AS);
            self.out.w(" as ");
            self.out.w(java_cls);
            self.out.w(").");
            self.out
                .w_nav(member_name, NavKind::Call, NavTarget::Method(m));
            self.out.w("(");
            for i in 0..param_count {
                if i > 0 {
                    self.out.w(", ");
                }
                self.out.w(&format!("p{i}"));
            }
            self.out.w(") }");
            return;
        }
        self.out.w("{ ");
        if param_count == 0 {
            self.out.w("(it as ");
            self.out.w(java_cls);
            self.out.w(").");
            self.out
                .w_nav(member_name, NavKind::Call, NavTarget::Method(m));
            self.out.w("() }");
        } else {
            self.out.w("r");
            for i in 0..param_count {
                self.out.w(&format!(", p{i}"));
            }
            self.out.w(" -> (r as ");
            self.out.w(java_cls);
            self.out.w(").");
            self.out
                .w_nav(member_name, NavKind::Call, NavTarget::Method(m));
            self.out.w("(");
            for i in 0..param_count {
                if i > 0 {
                    self.out.w(", ");
                }
                self.out.w(&format!("p{i}"));
            }
            self.out.w(") }");
        }
    }

    fn kt_method_ref(&mut self, qualifier: &'a JRefQualifier, method: Option<MethodId>) {
        let is_ctor = method.is_none_or(|m| self.aliases.method_name(self.symbols, m) == "<init>");
        if is_ctor {
            if let JRefQualifier::Type(t) = qualifier {
                if let JType::Array(elem) = t {
                    match &**elem {
                        JType::Prim(p) => {
                            self.out.w("{ ");
                            self.out.w(prim_array(*p));
                            self.out.w("(it) }");
                        }
                        e => {
                            self.out.w("{ arrayOfNulls<");
                            self.kt_ty_nav(e, KtNull::NotNull, NavKind::TypeArg);
                            self.out.w(">(it) }");
                        }
                    }
                    return;
                }
                self.out.w("::");
                self.kt_class_literal_ty_nav(t, NavKind::New, method.map(NavTarget::Method));
                return;
            }
        }
        let builtin = method.and_then(|m| mapped_builtin(self.symbols, self.env, m));
        if let (Some(m), Some(b)) = (method, builtin) {
            if let BuiltinForm::JavaReceiver(java_cls) = b.form {
                let bound = match qualifier {
                    JRefQualifier::Expr(e) => Some(&**e),
                    JRefQualifier::Type(_) => None,
                    JRefQualifier::Super | JRefQualifier::IfaceSuper(_) => {
                        self.kt_marker("super method reference to Java-only method");
                        return;
                    }
                };
                self.kt_java_receiver_ref(bound, java_cls, b.name, m);
                return;
            }
        }
        match qualifier {
            JRefQualifier::Type(_) if method.is_some_and(|m| self.kt_static_ref_owner(m)) => {}
            JRefQualifier::Type(t) => self.kt_ty(t, KtNull::NotNull),
            JRefQualifier::Expr(e) => self.kt_expr(e, P_POSTFIX),
            JRefQualifier::Super => self.out.w("super"),
            JRefQualifier::IfaceSuper(t) => {
                self.out.w("super<");
                self.kt_class_ref(*t);
                self.out.w(">");
            }
        }
        self.out.w("::");
        if let Some(b) = builtin {
            if let Some(m) = method {
                self.out.w_nav(b.name, NavKind::Call, NavTarget::Method(m));
            } else {
                self.out.w(b.name);
            }
        } else if let Some(m) = method {
            let name = self
                .env
                .kotlin_method_rename(m)
                .unwrap_or_else(|| self.aliases.method_name(self.symbols, m));
            self.kt_ident_nav(name, NavKind::Call, NavTarget::Method(m));
        }
    }

    fn kt_callable_ref(&mut self, recv: Option<&'a Expr>, target: &RefTarget) {
        match target {
            RefTarget::Ctor(m) => {
                if let Some(sym) = self.symbols.get_method(*m) {
                    let cname = self.aliases.class_name(self.symbols, sym.class);
                    let simple = cname.simple.into_owned();
                    let nav_target = NavTarget::Method(*m);
                    if let Some(r) = recv {
                        self.kt_expr(r, P_POSTFIX);
                        self.out.w("::");
                        self.kt_ident_nav(&simple, NavKind::New, nav_target);
                    } else if let (crate::alias::ClassNesting::Member, Some(outer)) =
                        (cname.nesting, cname.outer)
                    {
                        self.kt_class_ref(outer);
                        self.out.w("::");
                        self.kt_ident_nav(&simple, NavKind::New, nav_target);
                    } else {
                        self.out.w("::");
                        self.kt_class_literal_ty_nav(
                            &JType::class(sym.class),
                            NavKind::New,
                            Some(nav_target),
                        );
                    }
                } else {
                    self.out.w("::`dexrs$unknown`");
                }
            }
            RefTarget::Method(m) => {
                let nav_target = NavTarget::Method(*m);
                let builtin = mapped_builtin(self.symbols, self.env, *m);
                if let Some(b) = builtin {
                    if let BuiltinForm::JavaReceiver(java_cls) = b.form {
                        self.kt_java_receiver_ref(recv, java_cls, b.name, *m);
                        return;
                    }
                }
                let name = self
                    .env
                    .kotlin_method_rename(*m)
                    .unwrap_or_else(|| self.aliases.method_name(self.symbols, *m));
                if recv.is_none() {
                    if let Some(sym) = self.symbols.get_method(*m) {
                        if self.env.is_kotlin_facade(sym.class) {
                            let pkg = self
                                .aliases
                                .class_name(self.symbols, sym.class)
                                .package
                                .into_owned();
                            self.out.w("::");
                            self.kt_top_level_nav(
                                &pkg,
                                name,
                                Some((NavKind::Call, nav_target, nav_target)),
                            );
                            return;
                        }
                    }
                }
                if let Some(r) = recv {
                    self.kt_expr(r, P_POSTFIX);
                } else if self.kt_static_ref_owner(*m) {
                } else if let Some(sym) = self.symbols.get_method(*m) {
                    self.kt_ty(&JType::class(sym.class), KtNull::NotNull);
                }
                self.out.w("::");
                if let Some(b) = builtin {
                    self.out.w_nav(b.name, NavKind::Call, nav_target);
                } else {
                    self.kt_ident_nav(name, NavKind::Call, nav_target);
                }
            }
            RefTarget::Property(prop) => match prop {
                PropRef::Kotlin(pid) => {
                    let name = self.kt_property_name(*pid);
                    let prop_nav = self.kt_property_nav(*pid, false);
                    if let Some(r) = recv {
                        self.kt_expr(r, P_POSTFIX);
                        self.out.w("::");
                        self.kt_ident_opt_nav(&name, prop_nav);
                        return;
                    }
                    let owner_ty = self
                        .classes
                        .get(&pid.class)
                        .map(|c| c.ty)
                        .or_else(|| self.env.kotlin_property_owner(*pid));
                    if let Some(ty) = owner_ty {
                        if self.env.is_kotlin_facade(ty) {
                            let pkg = self
                                .aliases
                                .class_name(self.symbols, ty)
                                .package
                                .into_owned();
                            self.out.w("::");
                            let top_nav = prop_nav.map(|(k, t)| (k, t, t));
                            self.kt_top_level_nav(&pkg, &name, top_nav);
                            return;
                        }
                        self.kt_ty(&JType::class(ty), KtNull::NotNull);
                    }
                    self.out.w("::");
                    self.kt_ident_opt_nav(&name, prop_nav);
                }
                PropRef::JavaGetter { get, .. } => {
                    if let Some(r) = recv {
                        self.kt_expr(r, P_POSTFIX);
                    } else if let Some(sym) = self.symbols.get_method(*get) {
                        self.kt_ty(&JType::class(sym.class), KtNull::NotNull);
                    }
                    self.out.w("::");
                    let gname = self.aliases.method_name(self.symbols, *get);
                    let is_bool = self.method_returns_boolean(*get);
                    let pname =
                        java_property_name(gname, is_bool).unwrap_or_else(|| gname.to_owned());
                    self.kt_ident_nav(&pname, NavKind::Call, NavTarget::Method(*get));
                }
            },
        }
    }

    /// Writes `name` via `kt_ident_nav` when `nav` is `Some`, else `kt_ident`.
    fn kt_ident_opt_nav(&mut self, name: &str, nav: Option<(NavKind, NavTarget)>) {
        match nav {
            Some((kind, target)) => self.kt_ident_nav(name, kind, target),
            None => self.kt_ident(name),
        }
    }

    /// Resolves the navigation `(kind, target)` for a Kotlin property access (`is_write`
    /// selects `FieldWrite` / setter over `FieldRead` / getter).
    fn kt_property_nav(&self, pid: PropertyId, is_write: bool) -> Option<(NavKind, NavTarget)> {
        if !self.nav_enabled {
            return None;
        }
        let (field, getter, setter) = if let Some(c) = self.classes.get(&pid.class) {
            c.kotlin
                .as_deref()
                .and_then(|decl| {
                    usize::try_from(pid.index)
                        .ok()
                        .and_then(|i| decl.properties.get(i))
                })
                .map(|p| (p.field, p.getter, p.setter))?
        } else {
            self.env.kotlin_property_members(pid)?
        };
        if let Some(f) = field {
            let kind = if is_write {
                NavKind::FieldWrite
            } else {
                NavKind::FieldRead
            };
            Some((kind, NavTarget::Field(f)))
        } else if is_write {
            setter
                .or(getter)
                .map(|m| (NavKind::Call, NavTarget::Method(m)))
        } else {
            getter.map(|m| (NavKind::Call, NavTarget::Method(m)))
        }
    }

    /// Prints a property read or write (`docs/KOTLIN.md` §5.6 Java property syntax rule).
    fn kt_property_access(
        &mut self,
        recv: Option<&'a Expr>,
        prop: &PropRef,
        assign_rhs: Option<&'a Expr>,
        no_recv: bool,
        is_write: bool,
    ) {
        let writing = is_write || assign_rhs.is_some();
        match prop {
            PropRef::Kotlin(pid) => {
                let name = self.kt_property_name(*pid);
                let prop_nav = self.kt_property_nav(*pid, writing);
                if no_recv {
                    let owner_ty = self
                        .classes
                        .get(&pid.class)
                        .map(|c| c.ty)
                        .or_else(|| self.env.kotlin_property_owner(*pid));
                    if let Some(ty) = owner_ty {
                        if self.env.is_kotlin_facade(ty) {
                            let pkg = self
                                .aliases
                                .class_name(self.symbols, ty)
                                .package
                                .into_owned();
                            let nav_t = prop_nav.map_or(NavTarget::Type(ty), |(_, t)| t);
                            self.kt_record_top_level_import(&pkg, &name, nav_t);
                        }
                    }
                    self.kt_ident_opt_nav(&name, prop_nav);
                } else if let Some(r) = recv {
                    let owner_ty = self
                        .classes
                        .get(&pid.class)
                        .map(|c| c.ty)
                        .or_else(|| self.env.kotlin_property_owner(*pid));
                    if let Some(ty) = owner_ty {
                        if self.env.is_kotlin_facade(ty) {
                            let pkg = self
                                .aliases
                                .class_name(self.symbols, ty)
                                .package
                                .into_owned();
                            let nav_t = prop_nav.map_or(NavTarget::Type(ty), |(_, t)| t);
                            self.kt_record_top_level_import(&pkg, &name, nav_t);
                        }
                    }
                    self.kt_expr(r, P_POSTFIX);
                    self.out.w(".");
                    self.kt_ident_opt_nav(&name, prop_nav);
                } else {
                    let owner_ty = self
                        .classes
                        .get(&pid.class)
                        .map(|c| c.ty)
                        .or_else(|| self.env.kotlin_property_owner(*pid));
                    if let Some(ty) = owner_ty {
                        if self.env.is_kotlin_facade(ty) {
                            let pkg = self
                                .aliases
                                .class_name(self.symbols, ty)
                                .package
                                .into_owned();
                            let top_nav = prop_nav.map(|(k, t)| (k, t, t));
                            self.kt_top_level_nav(&pkg, &name, top_nav);
                        } else if !self.is_current(ty) {
                            self.kt_class_ref(ty);
                            self.out.w(".");
                            self.kt_ident_opt_nav(&name, prop_nav);
                        } else {
                            self.kt_ident_opt_nav(&name, prop_nav);
                        }
                    } else {
                        self.kt_ident_opt_nav(&name, prop_nav);
                    }
                }
                if let Some(rhs) = assign_rhs {
                    self.out.w(" = ");
                    self.kt_expr(rhs, P_NONE);
                }
            }
            PropRef::JavaGetter { get, set } => {
                let gname = self.aliases.method_name(self.symbols, *get);
                let is_bool = self.method_returns_boolean(*get);
                let prop_name = java_property_name(gname, is_bool);
                let recv_ty = recv
                    .and_then(|r| r.ty.class_id())
                    .or_else(|| self.symbols.get_method(*get).map(|m| m.class));
                let field_hides = prop_name
                    .as_deref()
                    .is_some_and(|x| recv_ty.is_some_and(|t| self.kt_class_has_field(t, x)));
                if let Some(pname) = prop_name.filter(|_| !field_hides) {
                    if !no_recv {
                        if let Some(r) = recv {
                            self.kt_expr(r, P_POSTFIX);
                            self.out.w(".");
                        }
                    }
                    let target_m = if writing { set.unwrap_or(*get) } else { *get };
                    self.kt_ident_nav(&pname, NavKind::Call, NavTarget::Method(target_m));
                    if let Some(rhs) = assign_rhs {
                        self.out.w(" = ");
                        self.kt_expr(rhs, P_NONE);
                    }
                } else {
                    // Fallback to the Java getter/setter call (§5.6).
                    if !no_recv {
                        if let Some(r) = recv {
                            self.kt_expr(r, P_POSTFIX);
                            self.out.w(".");
                        }
                    }
                    if let (Some(rhs), Some(setter)) = (assign_rhs, set) {
                        let sname = self.aliases.method_name(self.symbols, *setter);
                        self.kt_ident_nav(sname, NavKind::Call, NavTarget::Method(*setter));
                        self.out.w("(");
                        self.kt_expr(rhs, P_NONE);
                        self.out.w(")");
                    } else {
                        self.kt_ident_nav(gname, NavKind::Call, NavTarget::Method(*get));
                        self.out.w("()");
                    }
                }
            }
        }
    }

    fn kt_property_name(&self, pid: PropertyId) -> String {
        if let Some(c) = self.classes.get(&pid.class) {
            if let Some(decl) = c.kotlin.as_deref() {
                if let Some(p) = usize::try_from(pid.index)
                    .ok()
                    .and_then(|i| decl.properties.get(i))
                {
                    return p.name.to_string();
                }
            }
        }
        if let Some(n) = self.env.kotlin_property(pid) {
            return n.to_owned();
        }
        format!("prop${}", pid.index)
    }

    fn kt_class_has_field(&self, ty: TypeId, name: &str) -> bool {
        if self.env.has_field(ty, name) {
            return true;
        }
        if let Some(c) = self.by_type.get(&ty) {
            if c.fields()
                .any(|f| self.aliases.field_name(self.symbols, f.id) == name)
            {
                return true;
            }
        }
        false
    }

    fn method_returns_boolean(&self, m: MethodId) -> bool {
        self.symbols
            .get_method(m)
            .and_then(|s| self.symbols.get_proto(s.proto))
            .is_some_and(|p| self.kt_desc(p.ret) == "Z")
    }

    fn kt_string_template(&mut self, parts: &'a [TemplatePart]) {
        self.out.w("\"");
        for (i, part) in parts.iter().enumerate() {
            match part {
                TemplatePart::Text(s) => {
                    let mut buf = String::new();
                    push_kt_string_units(&mut buf, s.units());
                    self.out.w(&buf);
                }
                TemplatePart::Expr(e) => {
                    let simple_var = match &e.kind {
                        ExprKind::Local(id)
                            if !self.kt_is_this_local(*id)
                                && self.kt_captured_receiver_label(*id).is_none() =>
                        {
                            let name = self
                                .code()
                                .map(|c| c.names.name(*id).to_owned())
                                .unwrap_or_default();
                            is_kotlin_identifier(&name).then_some((*id, name))
                        }
                        _ => None,
                    };
                    let followed_by_ident = parts.get(i + 1).is_some_and(|next| match next {
                        TemplatePart::Text(s) => s
                            .units()
                            .first()
                            .and_then(|&u| char::from_u32(u32::from(u)))
                            .is_some_and(|c| c == '_' || c.is_alphanumeric()),
                        TemplatePart::Expr(_) => false,
                    });
                    if let Some((id, name)) = simple_var.filter(|_| !followed_by_ident) {
                        self.out.w("$");
                        if self.out.local_nav_enabled() {
                            let start = self.out.start();
                            self.out.w(&name);
                            let end = self.out.pos();
                            self.record_local_nav(id, start, end, false);
                        } else {
                            self.out.w(&name);
                        }
                    } else {
                        self.out.w("${");
                        self.kt_expr(e, P_NONE);
                        self.out.w("}");
                    }
                }
            }
        }
        self.out.w("\"");
    }

    fn kt_when_expr(&mut self, w: &'a WhenExpr) {
        self.out.w("when");
        if let Some(s) = &w.subject {
            self.out.w(" (");
            if let Some(b) = s.binding {
                self.out.w("val ");
                self.kt_local_name_decl(b);
                self.out.w(" = ");
            }
            self.kt_expr(&s.e, P_NONE);
            self.out.w(")");
        }
        self.out.w(" {");
        self.out.nl();
        self.out.indent += 1;
        for arm in &w.arms {
            for (i, c) in arm.conds.iter().enumerate() {
                if i > 0 {
                    self.out.w(", ");
                }
                match c {
                    WhenCond::Value(e) => self.kt_expr(e, P_NONE),
                    WhenCond::Null => self.out.w("null"),
                    WhenCond::In { range, negated } => {
                        self.out.w(if *negated { "!in " } else { "in " });
                        self.kt_expr(range, P_NONE);
                    }
                    WhenCond::Is { ty, negated } => {
                        self.out.w(if *negated { "!is " } else { "is " });
                        self.kt_ktype_nav(ty, NavKind::InstanceOf);
                    }
                }
            }
            self.out.w(" -> ");
            self.kt_kblock_arm(&arm.body);
            self.out.nl();
        }
        if let Some(e) = &w.else_ {
            self.out.w("else -> ");
            self.kt_kblock_arm(e);
            self.out.nl();
        }
        self.out.indent -= 1;
        self.out.w("}");
    }

    /// Writes Kotlin literal `l` (`docs/KOTLIN.md` §5.4, §5.6).
    pub(in crate::print) fn kt_literal(&mut self, l: &Literal) {
        self.kt_literal_in(l, false);
    }

    /// Writes Kotlin literal `l`, using hex under `tidy` when `hex` is set and §5.6's
    /// condition holds (`0..=0x7FFFFFFF`, or negative `-0x..`, never `0x80000000` which
    /// Kotlin parses as `Long`).
    pub(in crate::print) fn kt_literal_in(&mut self, l: &Literal, hex: bool) {
        match l {
            Literal::Null => self.out.w("null"),
            Literal::Bool(b) => self.out.w(if *b { "true" } else { "false" }),
            Literal::Byte(b) => {
                if self.tidy {
                    if *b >= 0 {
                        self.out.w(&format!("0x{b:02X}.toByte()"));
                    } else {
                        self.out
                            .w(&format!("(-0x{:02X}).toByte()", -(i32::from(*b))));
                    }
                } else if *b < 0 {
                    self.out.w(&format!("({b}).toByte()"));
                } else {
                    self.out.w(&format!("{b}.toByte()"));
                }
            }
            Literal::Short(s) => {
                if *s < 0 {
                    self.out.w(&format!("({s}).toShort()"));
                } else {
                    self.out.w(&format!("{s}.toShort()"));
                }
            }
            Literal::Char(c) => {
                let mut buf = String::with_capacity(8);
                buf.push('\'');
                push_kt_escaped_unit(&mut buf, *c, true);
                buf.push('\'');
                self.out.w(&buf);
            }
            Literal::Int(n) => {
                if let Some((id, label)) = u32::try_from(*n)
                    .ok()
                    .and_then(|id| self.resources.and_then(|r| r.get(id)).map(|l| (id, l)))
                {
                    self.out.w(&format!("0x{id:08x} /* {label} */"));
                } else if *n == i32::MIN {
                    self.kt_builtin("kotlin.Int");
                    self.out.w(".MIN_VALUE");
                } else if hex && self.tidy && !(-9..=9).contains(n) {
                    if *n >= 0 {
                        self.out.w(&format!("0x{n:X}"));
                    } else {
                        self.out.w(&format!("-0x{:X}", n.unsigned_abs()));
                    }
                } else {
                    self.out.w(&n.to_string());
                }
            }
            Literal::Long(n) => {
                if *n == i64::MIN {
                    self.kt_builtin("kotlin.Long");
                    self.out.w(".MIN_VALUE");
                } else if hex && self.tidy && !(-9..=9).contains(n) {
                    if *n >= 0 {
                        self.out.w(&format!("0x{n:X}L"));
                    } else {
                        self.out.w(&format!("-0x{:X}L", n.unsigned_abs()));
                    }
                } else {
                    self.out.w(&format!("{n}L"));
                }
            }
            Literal::Float(bits) => {
                let v = f32::from_bits(*bits);
                if v.is_nan() {
                    self.kt_builtin("kotlin.Float");
                    self.out.w(".NaN");
                } else if v.is_infinite() {
                    self.kt_builtin("kotlin.Float");
                    self.out.w(if v.is_sign_positive() {
                        ".POSITIVE_INFINITY"
                    } else {
                        ".NEGATIVE_INFINITY"
                    });
                } else if *bits == 0x8000_0000 {
                    self.out.w("-0.0f");
                } else {
                    let s = v.to_string();
                    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                        self.out.w(&format!("{s}.0f"));
                    } else {
                        self.out.w(&format!("{s}f"));
                    }
                }
            }
            Literal::Double(bits) => {
                let v = f64::from_bits(*bits);
                if v.is_nan() {
                    self.kt_builtin("kotlin.Double");
                    self.out.w(".NaN");
                } else if v.is_infinite() {
                    self.kt_builtin("kotlin.Double");
                    self.out.w(if v.is_sign_positive() {
                        ".POSITIVE_INFINITY"
                    } else {
                        ".NEGATIVE_INFINITY"
                    });
                } else if *bits == 0x8000_0000_0000_0000 {
                    self.out.w("-0.0");
                } else {
                    let s = v.to_string();
                    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                        self.out.w(&format!("{s}.0"));
                    } else {
                        self.out.w(&s);
                    }
                }
            }
            Literal::Str(s) => {
                let mut buf = String::with_capacity(s.len() + 2);
                buf.push('"');
                push_kt_string_units(&mut buf, s.units());
                buf.push('"');
                self.out.w(&buf);
            }
        }
    }
}

/// Quotes `s` as a Kotlin string literal (`$`, `"`, `\` and control characters escaped).
pub(super) fn kt_quote_str(s: &str) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    push_kt_string_units(&mut out, &units);
    out.push('"');
    out
}

fn push_kt_string_units(out: &mut String, units: &[u16]) {
    let mut i = 0;
    while let Some(&u) = units.get(i) {
        if (0xD800..=0xDBFF).contains(&u) {
            if let Some(&low) = units
                .get(i + 1)
                .filter(|&&l| (0xDC00..=0xDFFF).contains(&l))
            {
                let cp = 0x10000 + ((u32::from(u - 0xD800)) << 10) + u32::from(low - 0xDC00);
                if let Some(c) = char::from_u32(cp) {
                    if crate::literal::is_printable(c) {
                        out.push(c);
                    } else {
                        let _ = write!(out, "\\u{u:04x}\\u{low:04x}");
                    }
                    i += 2;
                    continue;
                }
            }
        }
        push_kt_escaped_unit(out, u, false);
        i += 1;
    }
}

fn push_kt_escaped_unit(out: &mut String, u: u16, single_quote: bool) {
    match u {
        0x0008 => out.push_str("\\b"),
        0x0009 => out.push_str("\\t"),
        0x000A => out.push_str("\\n"),
        0x000D => out.push_str("\\r"),
        0x0022 if !single_quote => out.push_str("\\\""),
        0x0024 => out.push_str("\\$"),
        0x0027 if single_quote => out.push_str("\\'"),
        0x005C => out.push_str("\\\\"),
        _ => {
            if let Some(c) = char::from_u32(u32::from(u)) {
                if crate::literal::is_printable(c) {
                    out.push(c);
                    return;
                }
            }
            let _ = write!(out, "\\u{u:04x}");
        }
    }
}

fn box_kotlin_name(desc: &str) -> Option<&'static str> {
    Some(match desc {
        "Ljava/lang/Integer;" => "kotlin.Int",
        "Ljava/lang/Long;" => "kotlin.Long",
        "Ljava/lang/Short;" => "kotlin.Short",
        "Ljava/lang/Byte;" => "kotlin.Byte",
        "Ljava/lang/Character;" => "kotlin.Char",
        "Ljava/lang/Boolean;" => "kotlin.Boolean",
        "Ljava/lang/Float;" => "kotlin.Float",
        "Ljava/lang/Double;" => "kotlin.Double",
        _ => return None,
    })
}

fn lit_prec_is_negative(kind: &ExprKind) -> bool {
    matches!(kind, ExprKind::Lit(l) if lit_prec(l) == P_PREFIX)
}

/// Whether `target` is a simple, side-effect-free assignment target with no nested
/// sub-expressions, safe to print on both sides of `target = target <op> value`.
fn kt_simple_assign_target(target: &Expr) -> bool {
    match &target.kind {
        ExprKind::Local(_) | ExprKind::ExternField { .. } => true,
        ExprKind::Field { obj, .. } => obj
            .as_deref()
            .is_none_or(|o| matches!(o.kind, ExprKind::This | ExprKind::OuterThis(_))),
        ExprKind::PropertyRead {
            recv,
            prop: PropRef::Kotlin(_),
        } => recv
            .as_deref()
            .is_none_or(|r| matches!(r.kind, ExprKind::This | ExprKind::OuterThis(_))),
        _ => false,
    }
}
