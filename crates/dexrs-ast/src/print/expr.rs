//! Expressions, with Java's precedence and the parentheses it requires.

use dexrs_ir::InvokeTarget;
use dexrs_model::{FieldId, TypeId};

use super::Printer;
use super::types::TyMode;
use crate::expr::{Expr, ExprKind, JBinOp, JRefQualifier, JUnOp, LambdaBody, Provenance};
use crate::source_map::SpanId;
use crate::ty::JType;

/// Assignment and lambda: the loosest level.
pub(super) const P_ASSIGN: u8 = 1;
/// `?:`.
const P_COND: u8 = 3;
/// `||`, the loosest binary operator.
const P_COND_OR: u8 = 4;
/// `instanceof`, with the relational operators.
const P_RELATIONAL: u8 = 10;
/// Prefix operators and casts.
const P_UNARY: u8 = 14;
/// Postfix `++` and `--`.
const P_POSTFIX: u8 = 15;
/// Primaries: names, literals, calls, field and array accesses, `new`.
const P_PRIMARY: u8 = 16;

/// The precedence level of the printed form of `e`.
fn prec(e: &Expr) -> u8 {
    match &e.kind {
        ExprKind::Lit(l) => {
            if l.form().is_unary() {
                P_UNARY
            } else {
                P_PRIMARY
            }
        }
        ExprKind::Unary { op, .. } => {
            if op.is_postfix() {
                P_POSTFIX
            } else {
                P_UNARY
            }
        }
        ExprKind::Binary { op, .. } => op.precedence(),
        ExprKind::Assign { .. } | ExprKind::Lambda { .. } => P_ASSIGN,
        ExprKind::Cond { .. } => P_COND,
        ExprKind::Cast { .. } => P_UNARY,
        ExprKind::InstanceOf { .. } => P_RELATIONAL,
        _ => P_PRIMARY,
    }
}

/// Whether the printed form of `e` starts with `-` (`minus`) or `+`.
fn starts_with_sign(e: &Expr, minus: bool) -> bool {
    match &e.kind {
        ExprKind::Unary { op, .. } => match op {
            JUnOp::Neg | JUnOp::PreDec => minus,
            JUnOp::Plus | JUnOp::PreInc => !minus,
            _ => false,
        },
        ExprKind::Lit(l) => minus && l.form().starts_with_minus(),
        _ => false,
    }
}

/// Parentheses the contract asks for beyond precedence: mixed `&&` and `||`, shifts and
/// arithmetic mixed, and any operand of a bitwise operator that is itself a binary
/// operation of another kind.
fn clarity(parent: JBinOp, child: &Expr) -> bool {
    let ExprKind::Binary { op: c, .. } = &child.kind else {
        return false;
    };
    let c = *c;
    matches!(
        (parent, c),
        (JBinOp::CondOr, JBinOp::CondAnd) | (JBinOp::CondAnd, JBinOp::CondOr)
    ) || (parent.is_shift() && (c.is_arithmetic() || c.is_shift()))
        || (parent.is_arithmetic() && c.is_shift())
        || (parent.is_bitwise() && c != parent && !matches!(c, JBinOp::CondAnd | JBinOp::CondOr))
}

impl<'a> Printer<'a> {
    /// Writes `e`, in parentheses when its level is below `min`.
    pub(super) fn expr(&mut self, e: &'a Expr, min: u8) {
        self.expr_paren(e, prec(e) < min);
    }

    /// Writes `e`, in parentheses when `paren`, recording its span.
    fn expr_paren(&mut self, e: &'a Expr, paren: bool) {
        if !self.enter() {
            self.out.w("/* dex-rs: nesting too deep */ dexrs$tooDeep");
            return;
        }
        if paren {
            self.out.w("(");
        }
        let start = self.out.start();
        self.expr_inner(e);
        self.span(start, e.prov);
        if paren {
            self.out.w(")");
        }
        self.leave();
    }

    fn span(&mut self, start: u32, prov: Option<Provenance>) {
        if let Some(p) = prov {
            self.out.span(start, SpanId::Expr(p));
        }
    }

    /// Writes the receiver of a call or field access, or an array of an index: a primary,
    /// array creations in parentheses.
    pub(super) fn receiver(&mut self, e: &'a Expr) {
        let paren = prec(e) < P_PRIMARY
            || matches!(e.kind, ExprKind::NewArray { .. } | ExprKind::ArrayLit(_));
        self.expr_paren(e, paren);
    }

    /// Writes `(a, b)`.
    pub(super) fn args(&mut self, args: &'a [Expr]) {
        self.out.w("(");
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.expr(a, P_ASSIGN);
        }
        self.out.w(")");
    }

    /// Writes `{a, b}`, nested initialisers bare.
    pub(super) fn array_items(&mut self, items: &'a [Expr], prov: Option<Provenance>) {
        let start = self.out.start();
        self.out.w("{");
        for (i, x) in items.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            match &x.kind {
                ExprKind::ArrayLit(inner) if self.enter() => {
                    self.array_items(inner, x.prov);
                    self.leave();
                }
                _ => self.expr(x, P_ASSIGN),
            }
        }
        self.out.w("}");
        self.span(start, prov);
    }

    fn expr_inner(&mut self, e: &'a Expr) {
        match &e.kind {
            ExprKind::Lit(l) => self.literal(l),
            ExprKind::Local(id) => self.local_name(*id),
            ExprKind::This => self.out.w("this"),
            ExprKind::Super => self.out.w("super"),
            ExprKind::OuterThis(t) => {
                self.class_ref(*t, false);
                self.out.w(".this");
            }
            ExprKind::OuterSuper(t) => {
                self.class_ref(*t, false);
                self.out.w(".super");
            }
            ExprKind::Field { obj, field } => self.field_access(obj.as_deref(), *field, false),
            ExprKind::ArrayIndex { arr, idx } => {
                self.receiver(arr);
                self.out.w("[");
                self.expr(idx, 0);
                self.out.w("]");
            }
            ExprKind::ArrayLength(a) => {
                self.receiver(a);
                self.out.w(".length");
            }
            ExprKind::Call {
                recv,
                target,
                type_args,
                args,
                ..
            } => self.call(recv.as_deref(), *target, type_args, args),
            ExprKind::SynthCall {
                class,
                name,
                recv,
                type_args,
                args,
            } => self.synth_call(*class, name, recv.as_deref(), type_args, args),
            ExprKind::ExternCall {
                class,
                name,
                recv,
                type_args,
                args,
                ..
            } => self.extern_call(*class, name, recv.as_deref(), type_args, args),
            ExprKind::New {
                outer,
                ty,
                args,
                body,
                ..
            } => {
                if let Some(o) = outer {
                    self.receiver(o);
                    self.out.w(".new ");
                    match ty {
                        JType::Class {
                            ty: c, args: targs, ..
                        } => {
                            let simple = self.simple_name(*c);
                            self.ident(&simple);
                            self.new_type_args(targs);
                        }
                        other => self.ty(other, TyMode::Raw),
                    }
                } else {
                    self.out.w("new ");
                    match ty {
                        JType::Class { args: targs, .. } => {
                            self.ty(ty, TyMode::Raw);
                            self.new_type_args(targs);
                        }
                        other => self.ty(other, TyMode::Raw),
                    }
                }
                self.args(args);
                if let Some(anon) = body.and_then(|id| self.class_of(id)) {
                    self.out.w(" ");
                    let saved = std::mem::take(&mut self.pending_labels);
                    self.anonymous_body(anon);
                    self.pending_labels = saved;
                }
            }
            ExprKind::NewArray { ty, dims, init } => {
                let total = ty.array_dims();
                self.out.w("new ");
                self.ty(ty.element(), TyMode::Raw);
                if let Some(items) = init {
                    for _ in 0..total.max(1) {
                        self.out.w("[]");
                    }
                    self.array_items(items, None);
                } else {
                    for d in dims {
                        self.out.w("[");
                        self.expr(d, 0);
                        self.out.w("]");
                    }
                    for _ in dims.len()..total {
                        self.out.w("[]");
                    }
                }
            }
            ExprKind::ArrayLit(items) => {
                if matches!(e.ty, JType::Array(_)) {
                    self.out.w("new ");
                    self.ty(&e.ty, TyMode::Raw);
                }
                self.array_items(items, None);
            }
            ExprKind::Unary { op, e: x } => {
                if op.is_postfix() {
                    self.target(x, false);
                    self.out.w(op.token());
                } else {
                    self.out.w(op.token());
                    if op.is_increment() {
                        self.target(x, false);
                    } else {
                        let clash = match op {
                            JUnOp::Neg => starts_with_sign(x, true),
                            JUnOp::Plus => starts_with_sign(x, false),
                            _ => false,
                        };
                        self.expr_paren(x, clash || prec(x) < P_UNARY);
                    }
                }
            }
            ExprKind::Binary { op, l, r } => {
                let p = op.precedence();
                self.expr_paren(l, prec(l) < p || clarity(*op, l));
                self.out.w(" ");
                self.out.w(op.token());
                self.out.w(" ");
                self.expr_paren(r, prec(r) <= p || clarity(*op, r));
            }
            ExprKind::Assign { target, op, value } => {
                self.target(target, op.is_none());
                self.out.w(" ");
                if let Some(op) = op {
                    self.out.w(op.token());
                }
                self.out.w("= ");
                self.expr(value, P_ASSIGN);
            }
            ExprKind::Cond { c, t, e: f } => {
                self.expr(c, P_COND_OR);
                self.out.w(" ? ");
                self.expr(t, P_COND + 1);
                self.out.w(" : ");
                self.expr(f, P_COND);
            }
            ExprKind::Cast { ty, e: x } => {
                self.out.w("(");
                self.ty(ty, TyMode::Cast);
                self.out.w(") ");
                let signed =
                    !ty.is_primitive() && (starts_with_sign(x, true) || starts_with_sign(x, false));
                self.expr_paren(x, signed || prec(x) < P_UNARY);
            }
            ExprKind::InstanceOf { e: x, ty } => {
                self.expr(x, P_RELATIONAL);
                self.out.w(" instanceof ");
                self.ty(ty, TyMode::Raw);
            }
            ExprKind::Lambda {
                params,
                typed_params,
                body,
            } => {
                if !typed_params && params.len() == 1 {
                    if let Some(p) = params.first() {
                        self.local_name(*p);
                    }
                } else {
                    self.out.w("(");
                    for (i, p) in params.iter().enumerate() {
                        if i > 0 {
                            self.out.w(", ");
                        }
                        if *typed_params {
                            let ty = self.local_decl(*p).map_or(&JType::Null, |d| &d.ty);
                            self.ty(ty, TyMode::Decl);
                            self.out.w(" ");
                        }
                        self.local_name(*p);
                    }
                    self.out.w(")");
                }
                self.out.w(" -> ");
                match body {
                    LambdaBody::Expr(b) => self.expr(b, P_ASSIGN),
                    LambdaBody::Block(stmts) => {
                        let saved = std::mem::take(&mut self.pending_labels);
                        self.body_block(stmts);
                        self.pending_labels = saved;
                    }
                }
            }
            ExprKind::MethodRef {
                qualifier,
                method,
                type_args,
            } => {
                match qualifier {
                    JRefQualifier::Type(t) => {
                        // `C::new` and `T[]::new` name a type (JLS §15.13, `ClassType ::
                        // new`), which no variable obscures; `C::m` may be an expression.
                        let ctor = method
                            .is_none_or(|m| self.aliases.method_name(self.symbols, m) == "<init>");
                        self.ty(t, if ctor { TyMode::Raw } else { TyMode::Expr });
                    }
                    JRefQualifier::Expr(x) => self.receiver(x),
                    JRefQualifier::Super => self.out.w("super"),
                    JRefQualifier::IfaceSuper(t) => {
                        self.class_ref(*t, false);
                        self.out.w(".super");
                    }
                }
                self.out.w("::");
                if !type_args.is_empty() {
                    self.ty_list(type_args);
                }
                match method {
                    Some(m) => {
                        let name = self.aliases.method_name(self.symbols, *m);
                        if name == "<init>" {
                            self.out.w("new");
                        } else {
                            self.ident(name);
                        }
                    }
                    None => self.out.w("new"),
                }
            }
            ExprKind::ClassLit(t) => {
                self.ty(t, TyMode::Raw);
                self.out.w(".class");
            }
            ExprKind::CallSite { site, args } => {
                self.comment_inline(&format!("invoke-custom {site}"));
                self.out.w("dexrs$raw");
                self.args(args);
            }
            ExprKind::MethodHandleConst(h) => {
                self.comment_inline(&format!("const-method-handle {h}"));
                self.out.w("dexrs$raw()");
            }
            ExprKind::MethodTypeConst(p) => {
                self.comment_inline(&format!("const-method-type proto {}", p.0));
                self.out.w("dexrs$raw()");
            }
        }
    }

    /// Writes `<A, B>`.
    fn ty_list(&mut self, types: &[JType]) {
        self.out.w("<");
        for (i, t) in types.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.ty(t, TyMode::Decl);
        }
        self.out.w(">");
    }

    /// The type arguments after `new C`: explicit, or `<>` when one is a wildcard (which
    /// `new` cannot name).
    fn new_type_args(&mut self, args: &[crate::ty::JTypeArg]) {
        if args.is_empty() {
            return;
        }
        if args.iter().any(crate::ty::JTypeArg::is_wildcard) {
            self.out.w("<>");
        } else {
            self.type_args(args);
        }
    }

    /// Writes a variable that is assigned. The target of a plain `=` that is a static field
    /// of the class prints by its simple name even in an initialiser (JLS §16: a blank
    /// final is assigned only through its simple name, and JLS §8.3.3 allows that forward
    /// reference). A compound assignment or an increment also reads the variable, so there
    /// it prints qualified like any read (a final field is never their target).
    fn target(&mut self, e: &'a Expr, plain: bool) {
        if let ExprKind::Field { obj, field } = &e.kind {
            if !self.enter() {
                self.out.w("dexrs$tooDeep");
                return;
            }
            let start = self.out.start();
            self.field_access(obj.as_deref(), *field, plain);
            self.span(start, e.prov);
            self.leave();
        } else {
            self.expr(e, P_PRIMARY);
        }
    }

    fn field_access(&mut self, obj: Option<&'a Expr>, field: FieldId, plain_target: bool) {
        let name = self.aliases.field_name(self.symbols, field);
        if let Some(o) = obj {
            self.receiver(o);
            self.out.w(".");
        } else {
            let class = self.symbols.get_field(field).map(|f| f.class);
            let init = self.code().is_some_and(|c| c.init_ctx);
            let simple = class.is_some_and(|c| self.is_current(c)) && (plain_target || !init);
            if !simple {
                if let Some(c) = class {
                    self.static_qualifier(c, false);
                }
            }
        }
        self.ident(name);
    }

    /// A call of a synthesised method of class `class`: unqualified inside that class,
    /// `Cls.name(..)` (or through its receiver) elsewhere.
    fn synth_call(
        &mut self,
        class: TypeId,
        name: &str,
        recv: Option<&'a Expr>,
        type_args: &[JType],
        args: &'a [Expr],
    ) {
        let own = self.is_current(class) && type_args.is_empty();
        match recv {
            Some(r) if matches!(r.kind, ExprKind::This) && own => {}
            Some(r) => {
                self.receiver(r);
                self.out.w(".");
            }
            None => {
                if !own {
                    self.static_qualifier(class, true);
                }
            }
        }
        if !type_args.is_empty() {
            self.ty_list(type_args);
        }
        self.ident(name);
        self.args(args);
    }

    fn call(
        &mut self,
        recv: Option<&'a Expr>,
        target: InvokeTarget,
        type_args: &[JType],
        args: &'a [Expr],
    ) {
        let method = target.method();
        let class: Option<TypeId> = method
            .and_then(|m| self.symbols.get_method(m))
            .map(|m| m.class);
        // `yield(..)` alone is not a method call in Java 14 and later (JLS §3.9, §15.12):
        // such a call keeps its `this.` or `Cls.` qualifier.
        let restricted =
            method.is_some_and(|m| self.aliases.method_name(self.symbols, m) == "yield");
        let own = class.is_some_and(|c| self.is_current(c)) && type_args.is_empty() && !restricted;
        self.call_qualifier(recv, class, own);
        if !type_args.is_empty() {
            self.ty_list(type_args);
        }
        if let Some(m) = method {
            let name = self.aliases.method_name(self.symbols, m);
            self.ident(name);
        } else {
            if let InvokeTarget::CallSite(site) = target {
                self.comment_inline(&format!("invoke-custom {site}"));
            }
            self.out.w("dexrs$raw");
        }
        self.args(args);
    }

    /// A call of a framework method without an id ([`ExprKind::ExternCall`]): written as
    /// [`call`](Self::call) writes a call of a method the class set declares, with the
    /// entry's own name.
    fn extern_call(
        &mut self,
        class: TypeId,
        name: &str,
        recv: Option<&'a Expr>,
        type_args: &[JType],
        args: &'a [Expr],
    ) {
        let own = self.is_current(class) && type_args.is_empty() && name != "yield";
        self.call_qualifier(recv, Some(class), own);
        if !type_args.is_empty() {
            self.ty_list(type_args);
        }
        self.ident(name);
        self.args(args);
    }

    /// What precedes a called method's name: `super.` or `Iface.super.` for a `super`
    /// receiver, nothing for a call on `this` of the class being printed (`own`), the
    /// receiver and `.` otherwise, and for a static call outside the class being printed
    /// the qualifier of class `class`.
    fn call_qualifier(&mut self, recv: Option<&'a Expr>, class: Option<TypeId>, own: bool) {
        match recv {
            Some(r) if matches!(r.kind, ExprKind::Super) => {
                let start = self.out.start();
                let iface = class.filter(|c| {
                    self.current_class()
                        .is_some_and(|k| k.interfaces.iter().any(|i| i.class_id() == Some(*c)))
                });
                if let Some(i) = iface {
                    self.class_ref(i, false);
                    self.out.w(".");
                }
                self.out.w("super");
                self.span(start, r.prov);
                self.out.w(".");
            }
            Some(r) if matches!(r.kind, ExprKind::This) && own => {}
            Some(r) => {
                self.receiver(r);
                self.out.w(".");
            }
            None => {
                if !own {
                    if let Some(c) = class {
                        self.static_qualifier(c, true);
                    }
                }
            }
        }
    }
}
