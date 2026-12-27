//! Expressions, with Java's precedence and the parentheses it requires.

use dexrs_ir::InvokeTarget;
use dexrs_model::{FieldId, MethodId, TypeId};

use super::Printer;
use super::types::TyMode;
use crate::expr::{Expr, ExprKind, JBinOp, JRefQualifier, JUnOp, LambdaBody, Provenance};
use crate::literal::{LitCtx, LitForm, Literal};
use crate::nav::{NavKind, NavTarget};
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

/// The precedence level of the printed form of `e`, `tidy` the printer's tidy switch (a
/// `byte` literal then always prints as a cast). A literal that a bitwise context prints in
/// hex is a primary where its plain form may be unary; every such context needs no
/// parentheses around either.
fn prec(e: &Expr, tidy: bool) -> u8 {
    match &e.kind {
        ExprKind::Lit(l) => {
            if lit_form(l, tidy).is_unary() {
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

/// The form of literal `l` outside a bitwise context, under the tidy switch `tidy`.
fn lit_form(l: &Literal, tidy: bool) -> LitForm {
    if tidy {
        l.tidy_form(LitCtx::Plain)
    } else {
        l.form()
    }
}

/// Whether the printed form of `e` starts with `-` (`minus`) or `+`.
fn starts_with_sign(e: &Expr, minus: bool, tidy: bool) -> bool {
    match &e.kind {
        ExprKind::Unary { op, .. } => match op {
            JUnOp::Neg | JUnOp::PreDec => minus,
            JUnOp::Plus | JUnOp::PreInc => !minus,
            _ => false,
        },
        ExprKind::Lit(l) => minus && lit_form(l, tidy).starts_with_minus(),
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
        self.expr_paren(e, prec(e, self.tidy) < min);
    }

    /// The precedence level of the printed form of `e`.
    fn prec_of(&self, e: &Expr) -> u8 {
        prec(e, self.tidy)
    }

    /// Writes `e`, in parentheses when `paren`, recording its span.
    fn expr_paren(&mut self, e: &'a Expr, paren: bool) {
        self.expr_paren_in(e, paren, LitCtx::Plain);
    }

    /// [`expr_paren`](Self::expr_paren) for an operand in literal context `ctx`: a literal
    /// there prints in the context's tidy form when the tidy switch is on.
    fn expr_paren_in(&mut self, e: &'a Expr, paren: bool, ctx: LitCtx) {
        if !self.enter() {
            self.out.w("/* dex-rs: nesting too deep */ dexrs$tooDeep");
            return;
        }
        if paren {
            self.out.w("(");
        }
        let start = self.out.start();
        match &e.kind {
            ExprKind::Lit(l) if ctx != LitCtx::Plain => self.literal_in(l, ctx),
            _ => self.expr_inner(e),
        }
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
        let paren = self.prec_of(e) < P_PRIMARY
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

    /// Writes the arguments of a call of constructor `ctor` on class `class`, led by a
    /// `(java.lang.Void) null` for each marker parameter the constructor `class` prints for
    /// it has ([`AliasTable::ctor_markers`](crate::AliasTable::ctor_markers)).
    pub(super) fn ctor_args(
        &mut self,
        class: Option<TypeId>,
        ctor: Option<MethodId>,
        args: &'a [Expr],
    ) {
        let n = self.ctor_markers(class, ctor);
        if n == 0 {
            self.args(args);
            return;
        }
        self.out.w("(");
        for i in 0..n {
            if i > 0 {
                self.out.w(", ");
            }
            self.out.w("(java.lang.Void) null");
        }
        for a in args {
            self.out.w(", ");
            self.expr(a, P_ASSIGN);
        }
        self.out.w(")");
    }

    /// The marker parameters of the constructor `class` prints for `ctor`.
    pub(super) fn ctor_markers(&self, class: Option<TypeId>, ctor: Option<MethodId>) -> u8 {
        match (class, ctor) {
            (Some(class), Some(ctor)) => self.aliases.ctor_markers(class, ctor),
            _ => 0,
        }
    }

    /// Writes `{a, b}`, nested initialisers bare: the initialiser of an array of type
    /// `array` (`byte[]` elements print in the tidy switch's `byte` form).
    pub(super) fn array_items(
        &mut self,
        array: &JType,
        items: &'a [Expr],
        prov: Option<Provenance>,
    ) {
        let start = self.out.start();
        self.out.w("{");
        let component = array.component();
        let ctx = if matches!(component, Some(JType::Prim(dexrs_model::Prim::Byte))) {
            LitCtx::ByteElem
        } else {
            LitCtx::Plain
        };
        for (i, x) in items.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            match &x.kind {
                ExprKind::ArrayLit(inner) if self.enter() => {
                    let inner_ty = component.unwrap_or(&x.ty);
                    self.array_items(inner_ty, inner, x.prov);
                    self.leave();
                }
                _ => self.expr_paren_in(x, self.prec_of(x) < P_ASSIGN, ctx),
            }
        }
        self.out.w("}");
        self.span(start, prov);
    }

    fn expr_inner(&mut self, e: &'a Expr) {
        match &e.kind {
            ExprKind::Lit(l) => self.literal_in(l, LitCtx::Plain),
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
            ExprKind::Field { obj, field } => {
                self.field_access(obj.as_deref(), *field, false, NavKind::FieldRead);
            }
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
            ExprKind::ExternField { class, name, .. } => {
                // A framework field: never one of the unit's classes, so always qualified.
                self.static_qualifier(*class, false);
                self.ident(name);
            }
            ExprKind::New {
                outer,
                ty,
                ctor,
                args,
                body,
            } => {
                let ctor_target = if body.is_some() { None } else { *ctor };
                if let Some(o) = outer {
                    self.receiver(o);
                    self.out.w(".new ");
                    match ty {
                        JType::Class {
                            ty: c, args: targs, ..
                        } => {
                            let simple = self.simple_name(*c);
                            let target = ctor_target.map_or(NavTarget::Type(*c), NavTarget::Method);
                            self.ident_nav(&simple, NavKind::New, target);
                            self.new_type_args(targs);
                        }
                        other => self.ty_nav(other, TyMode::Raw, NavKind::New),
                    }
                } else {
                    self.out.w("new ");
                    match ty {
                        JType::Class {
                            ty: c, args: targs, ..
                        } => {
                            let target = ctor_target.map_or(NavTarget::Type(*c), NavTarget::Method);
                            self.class_ref_target(*c, false, NavKind::New, target);
                            self.new_type_args(targs);
                        }
                        other => self.ty_nav(other, TyMode::Raw, NavKind::New),
                    }
                }
                self.ctor_args(ty.class_id(), *ctor, args);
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
                self.ty_nav(ty.element(), TyMode::Raw, NavKind::New);
                if let Some(items) = init {
                    for _ in 0..total.max(1) {
                        self.out.w("[]");
                    }
                    self.array_items(ty, items, None);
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
                    self.ty_nav(&e.ty, TyMode::Raw, NavKind::New);
                }
                self.array_items(&e.ty, items, None);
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
                            JUnOp::Neg => starts_with_sign(x, true, self.tidy),
                            JUnOp::Plus => starts_with_sign(x, false, self.tidy),
                            _ => false,
                        };
                        let ctx = if self.tidy && *op == JUnOp::BitNot {
                            LitCtx::Bits
                        } else {
                            LitCtx::Plain
                        };
                        self.expr_paren_in(x, clash || self.prec_of(x) < P_UNARY, ctx);
                    }
                }
            }
            ExprKind::Binary { op, l, r } => {
                let p = op.precedence();
                // Under the tidy switch, literal operands of `&`, `|` and `^` and the left
                // operand of a shift print in hex; a shift distance stays decimal.
                let (lc, rc) = match op {
                    _ if !self.tidy => (LitCtx::Plain, LitCtx::Plain),
                    o if o.is_bitwise() => (LitCtx::Bits, LitCtx::Bits),
                    o if o.is_shift() => (LitCtx::Bits, LitCtx::Plain),
                    _ => (LitCtx::Plain, LitCtx::Plain),
                };
                self.expr_paren_in(l, self.prec_of(l) < p || clarity(*op, l), lc);
                self.out.w(" ");
                self.out.w(op.token());
                self.out.w(" ");
                self.expr_paren_in(r, self.prec_of(r) <= p || clarity(*op, r), rc);
            }
            ExprKind::Assign { target, op, value } => {
                self.target(target, op.is_none());
                self.out.w(" ");
                if let Some(op) = op {
                    self.out.w(op.token());
                }
                self.out.w("= ");
                let ctx = match op {
                    Some(o) if self.tidy && o.is_bitwise() => LitCtx::Bits,
                    _ => LitCtx::Plain,
                };
                self.expr_paren_in(value, self.prec_of(value) < P_ASSIGN, ctx);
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
                self.ty_nav(ty, TyMode::Cast, NavKind::Cast);
                self.out.w(") ");
                let signed = !ty.is_primitive()
                    && (starts_with_sign(x, true, self.tidy)
                        || starts_with_sign(x, false, self.tidy));
                // `(byte) 1`, `(byte) -12`: under the tidy switch the byte's hex digits,
                // `(byte) 0x01`, `(byte) 0xF4`, like a `byte` literal (`docs/DECOMPILE.md`
                // §8.1: every byte value in hex).
                let ctx = if self.tidy && *ty == JType::BYTE {
                    LitCtx::ByteCast
                } else {
                    LitCtx::Plain
                };
                self.expr_paren_in(x, signed || self.prec_of(x) < P_UNARY, ctx);
            }
            ExprKind::InstanceOf { e: x, ty } if self.unreifiable(ty) => {
                self.ty_nav(ty, TyMode::Raw, NavKind::InstanceOf);
                self.out.w(".class.isInstance(");
                self.expr(x, 0);
                self.out.w(")");
            }
            ExprKind::InstanceOf { e: x, ty } => {
                self.expr(x, P_RELATIONAL);
                self.out.w(" instanceof ");
                self.ty_nav(ty, TyMode::Raw, NavKind::InstanceOf);
            }
            ExprKind::Lambda {
                params,
                typed_params,
                body,
                ..
            } => {
                if !typed_params && params.len() == 1 {
                    if let Some(p) = params.first() {
                        self.local_name_decl(*p);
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
                        self.local_name_decl(*p);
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
                            self.out.w_nav("new", NavKind::New, NavTarget::Method(*m));
                        } else {
                            self.original_name(self.aliases.external_method(*m));
                            self.ident_nav(name, NavKind::Call, NavTarget::Method(*m));
                        }
                    }
                    None => self.out.w("new"),
                }
            }
            ExprKind::ClassLit(t) => {
                self.ty_nav(t, TyMode::Raw, NavKind::ClassLit);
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
            ExprKind::SafeCall { .. }
            | ExprKind::Elvis { .. }
            | ExprKind::NotNull(_)
            | ExprKind::StringTemplate(_)
            | ExprKind::When(_)
            | ExprKind::IfExpr { .. }
            | ExprKind::TryExpr { .. }
            | ExprKind::Run(_)
            | ExprKind::Range { .. }
            | ExprKind::In { .. }
            | ExprKind::SafeCast { .. }
            | ExprKind::KCall(_)
            | ExprKind::KLambda(_)
            | ExprKind::CallableRef { .. }
            | ExprKind::PropertyRead { .. }
            | ExprKind::ObjectRef(_)
            | ExprKind::CoroutineContext
            | ExprKind::Remember { .. }
            | ExprKind::StructEq { .. }
            | ExprKind::NotNullCast { .. }
            | ExprKind::KNew(_)
            | ExprKind::BackingField
            | ExprKind::IsInitialized { .. }
            | ExprKind::LocalDelegate(_)
            | ExprKind::Spread(_)
            | ExprKind::ComposeConsume { .. } => {
                // A Kotlin expression has no Java form: a marker javac rejects.
                self.comment_inline(&format!(
                    "no Java form: {}",
                    e.kind.kotlin_name().unwrap_or("kotlin")
                ));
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
            self.ty_nav(t, TyMode::Decl, NavKind::TypeArg);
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
            self.field_access(obj.as_deref(), *field, plain, NavKind::FieldWrite);
            self.span(start, e.prov);
            self.leave();
        } else {
            self.expr(e, P_PRIMARY);
        }
    }

    fn field_access(
        &mut self,
        obj: Option<&'a Expr>,
        field: FieldId,
        plain_target: bool,
        nav_kind: NavKind,
    ) {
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
        self.original_name(self.aliases.external_field(field));
        self.ident_nav(name, nav_kind, NavTarget::Field(field));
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
        let own = (class.is_some_and(|c| self.is_current(c))
            || method.is_some_and(|m| {
                self.this_call_unqualified(recv, self.aliases.method_name(self.symbols, m))
            }))
            && type_args.is_empty()
            && !restricted;
        self.call_qualifier(recv, class, method, own);
        if !type_args.is_empty() {
            self.ty_list(type_args);
        }
        if let Some(m) = method {
            let name = self.aliases.method_name(self.symbols, m);
            self.original_name(self.aliases.external_method(m));
            self.ident_nav(name, NavKind::Call, NavTarget::Method(m));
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
        let own = (self.is_current(class) || self.this_call_unqualified(recv, name))
            && type_args.is_empty()
            && name != "yield";
        self.call_qualifier(recv, Some(class), None, own);
        if !type_args.is_empty() {
            self.ty_list(type_args);
        }
        self.ident(name);
        self.args(args);
    }

    /// Whether a call on `this` (`recv`) of the method printed `name`, declared outside the
    /// class being printed, prints unqualified under the tidy switch (`docs/DECOMPILE.md`
    /// §8.1, `this` qualifiers): `this.m()` and `m()` search the same class unless the class
    /// being printed has no member `m` while a lexically enclosing class has one (JLS
    /// §15.12.1), so the qualifier stays when a lexically enclosing class (a member class's
    /// outer classes, a local or anonymous class's enclosing ones) prints a method of that
    /// name or the name environment records one for it. When the class being printed is
    /// known to have a member of that name, because it prints a method of that name or the
    /// name environment records one as its member ([`NameEnv::add_method_member`]: declared
    /// or inherited), both forms search it whatever the enclosing classes declare, and the
    /// call prints unqualified. The answer depends only on the class and the name, so every
    /// such call of one class prints alike.
    ///
    /// [`NameEnv::add_method_member`]: crate::NameEnv::add_method_member
    fn this_call_unqualified(&mut self, recv: Option<&Expr>, name: &str) -> bool {
        if !self.tidy || !recv.is_some_and(|r| matches!(r.kind, ExprKind::This)) {
            return false;
        }
        // The class frames from the innermost out; each `&'a ClassAst` is copied out of the
        // frame, so the walk allocates nothing and `prints_method_named` may borrow the
        // printer.
        let mut innermost = true;
        for i in (0..self.frames.len()).rev() {
            let Some(&super::Frame::Class(c)) = self.frames.get(i) else {
                continue;
            };
            if std::mem::take(&mut innermost) {
                // The class `this` denotes: a member of that name there is the one both
                // forms find (JLS §15.12.1 stops at the innermost class with a member `m`).
                if self.env.is_method_member(c.ty, name) || self.prints_method_named(c, name) {
                    return true;
                }
                continue;
            }
            if self.env.has_method(c.ty, name) || self.prints_method_named(c, name) {
                return false;
            }
        }
        true
    }

    /// Whether class `c` of the unit prints a method named `name` (its printed name; a
    /// synthesised method's own name).
    fn prints_method_named(&mut self, c: &'a crate::unit::ClassAst, name: &str) -> bool {
        let (symbols, aliases) = (self.symbols, self.aliases);
        self.method_names
            .entry(c.id)
            .or_insert_with(|| {
                c.methods()
                    .filter(|m| m.hidden.is_none())
                    .map(|m| aliases.method_name(symbols, m.id).into())
                    .chain(c.synth_methods().map(|m| m.name.clone()))
                    .collect()
            })
            .contains(name)
    }

    /// What precedes a called method's name: `super.` or `Iface.super.` for a `super`
    /// receiver, nothing for a call on `this` of the class being printed (`own`), the
    /// receiver and `.` otherwise, and for a static call outside the class being printed
    /// the qualifier of class `class`. Where `Iface.super` cannot name `method`, the
    /// supertype the environment recorded for it stands there.
    fn call_qualifier(
        &mut self,
        recv: Option<&'a Expr>,
        class: Option<TypeId>,
        method: Option<dexrs_model::MethodId>,
        own: bool,
    ) {
        match recv {
            Some(r) if matches!(r.kind, ExprKind::Super) => {
                let start = self.out.start();
                let iface = class.filter(|c| {
                    self.current_class()
                        .is_some_and(|k| k.interfaces.iter().any(|i| i.class_id() == Some(*c)))
                });
                let via = self
                    .current_class()
                    .zip(method)
                    .and_then(|(k, m)| self.env.super_via(k.ty, m));
                if let Some(i) = iface.and_then(|i| via.unwrap_or(Some(i))) {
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
