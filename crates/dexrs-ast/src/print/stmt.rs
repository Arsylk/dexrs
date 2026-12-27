//! Statements.

use dexrs_model::MethodId;

use super::Printer;
use super::decl::Placement;
use super::flow::Flow;
use super::names::{addr, init_is_inline};
use super::types::TyMode;
use crate::expr::{Expr, ExprKind};
use crate::literal::Literal;
use crate::nav::{NavKind, NavTarget};
use crate::stmt::{Case, CaseLabel, CtorKind, LabelId, Stmt};
use crate::ty::JType;

impl<'a> Printer<'a> {
    /// Prints a method's top-level `{ .. }` body block, emitting any user offset comments
    /// attached to `method` before their matching statements and emitting unmatched or
    /// unconsumed offset comments at the top of the method body.
    pub(super) fn method_body_block(&mut self, method: MethodId, stmts: &'a [Stmt]) -> Flow {
        let Some(comments) = self.prepare_body_comments(method, stmts) else {
            return self.body_block(stmts);
        };
        let saved = self.stmt_comments.replace(comments.by_stmt);
        self.out.w("{");
        self.out.nl();
        self.out.indent += 1;
        for text in comments.unmatched {
            self.user_comment_lines(text);
        }
        let cp = self.out.checkpoint();
        let indent = self.out.indent;
        let f = self.stmts(stmts);
        self.flush_unconsumed_stmt_comments(cp, indent);
        self.out.indent -= 1;
        self.out.w("}");
        self.stmt_comments = saved;
        f
    }

    /// Prints `{`, the statements, `}` (no line break after it) and returns their flow.
    pub(super) fn body_block(&mut self, stmts: &'a [Stmt]) -> Flow {
        self.out.w("{");
        self.out.nl();
        self.out.indent += 1;
        let f = self.stmts(stmts);
        self.out.indent -= 1;
        self.out.w("}");
        f
    }

    /// Prints a statement list, one statement per line, dropping what follows a statement
    /// that cannot complete normally.
    pub(super) fn stmts(&mut self, stmts: &'a [Stmt]) -> Flow {
        let mut flow = Flow::normal();
        for s in stmts {
            if !flow.completes && !matches!(s, Stmt::Comment(_)) {
                continue;
            }
            let f = self.stmt(s);
            if !matches!(s, Stmt::Comment(_)) {
                flow = flow.then(f);
            }
        }
        flow
    }

    fn labels_prefix(&mut self) -> Vec<LabelId> {
        let labels = std::mem::take(&mut self.pending_labels);
        for l in &labels {
            self.out.w(&l.to_string());
            self.out.w(": ");
        }
        labels
    }

    /// Prints one statement on its own line(s).
    fn stmt(&mut self, s: &'a Stmt) -> Flow {
        if !self.enter() {
            self.too_deep_stmt();
            self.out.end_line();
            return Flow::normal();
        }
        self.emit_stmt_user_comments(s);
        let f = self.stmt_inner(s);
        self.out.end_line();
        self.leave();
        f
    }

    fn stmt_inner(&mut self, s: &'a Stmt) -> Flow {
        match s {
            Stmt::Expr(e) => {
                let unused = self
                    .code()
                    .and_then(|c| c.names.unused.get(&addr(s)).cloned());
                match unused {
                    Some(name) if !e.ty.is_void() => {
                        self.labels_prefix();
                        self.decl_type(&e.ty);
                        self.out.w(" ");
                        self.ident(&name);
                        self.out.w(" = ");
                        self.initializer(e);
                    }
                    _ => {
                        self.labels_prefix();
                        self.expr(e, 0);
                    }
                }
                self.out.w(";");
                Flow::normal()
            }
            Stmt::Declare { local, init } => {
                self.labels_prefix();
                self.declaration(*local, init.as_ref());
                self.out.w(";");
                Flow::normal()
            }
            Stmt::If { cond, then, else_ } => {
                self.labels_prefix();
                self.if_chain(cond, then, else_)
            }
            Stmt::While { cond, body, label } => {
                let mut labels = self.labels_prefix();
                if let Some(l) = label {
                    self.out.w(&l.to_string());
                    self.out.w(": ");
                    labels.push(*l);
                }
                self.out.w("while (");
                self.expr(cond, 0);
                self.out.w(") ");
                let infinite = self.is_const_true(cond);
                let b = self.body_block(body);
                Flow::while_loop(b, &labels, infinite)
            }
            Stmt::DoWhile { body, cond, label } => {
                let mut labels = self.labels_prefix();
                if let Some(l) = label {
                    self.out.w(&l.to_string());
                    self.out.w(": ");
                    labels.push(*l);
                }
                self.out.w("do ");
                let b = self.body_block(body);
                self.out.w(" while (");
                self.expr(cond, 0);
                self.out.w(");");
                let infinite = self.is_const_true(cond);
                Flow::do_loop(b, &labels, infinite)
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                label,
            } => self.for_stmt(s, init, cond.as_ref(), update, body, *label),
            Stmt::ForEach {
                var,
                iter,
                body,
                label,
            } => {
                let mut labels = self.labels_prefix();
                if let Some(l) = label {
                    self.out.w(&l.to_string());
                    self.out.w(": ");
                    labels.push(*l);
                }
                self.out.w("for (");
                self.local_type_and_name(*var);
                self.out.w(" : ");
                self.expr(iter, 0);
                self.out.w(") ");
                let b = self.body_block(body);
                Flow::for_each(b, &labels)
            }
            Stmt::Switch { subject, cases } => {
                let labels = self.labels_prefix();
                self.switch(subject, cases, &labels)
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                self.labels_prefix();
                self.out.w("try ");
                if !resources.is_empty() {
                    self.out.w("(");
                    for (i, r) in resources.iter().enumerate() {
                        if i > 0 {
                            self.out.w("; ");
                        }
                        match &r.init {
                            Some(e) => self.declaration(r.local, Some(e)),
                            None => self.local_name(r.local),
                        }
                    }
                    self.out.w(") ");
                }
                let b = self.body_block(body);
                let mut cf = Vec::with_capacity(catches.len());
                for c in catches {
                    self.out.w(" catch (");
                    if let Some(d) = self.local_decl(c.param) {
                        if d.is_final {
                            self.out.w("final ");
                        }
                    }
                    for (i, t) in c.types.iter().enumerate() {
                        if i > 0 {
                            self.out.w(" | ");
                        }
                        self.ty_nav(t, TyMode::Decl, NavKind::Catch);
                    }
                    if c.types.is_empty() {
                        self.top_level("java.lang", "Throwable", false);
                    }
                    self.out.w(" ");
                    self.local_name_decl(c.param);
                    self.out.w(") ");
                    cf.push(self.body_block(&c.body));
                }
                let ff = finally.as_ref().map(|f| {
                    self.out.w(" finally ");
                    self.body_block(f)
                });
                Flow::try_stmt(b, cf, ff)
            }
            Stmt::Synchronized { lock, body } => {
                self.labels_prefix();
                self.out.w("synchronized (");
                self.expr(lock, 0);
                self.out.w(") ");
                self.body_block(body)
            }
            Stmt::CtorCall {
                kind,
                outer,
                ctor,
                args,
                implicit,
            } => {
                let callee = match kind {
                    CtorKind::Super => self
                        .current_class()
                        .and_then(|c| c.superclass.as_ref())
                        .and_then(crate::JType::class_id),
                    CtorKind::This => None,
                };
                if *implicit && self.ctor_markers(callee, *ctor) == 0 {
                    self.pending_labels.clear();
                    return Flow::normal();
                }
                self.labels_prefix();
                if let Some(o) = outer {
                    self.receiver(o);
                    self.out.w(".");
                }
                let kw = match kind {
                    CtorKind::Super => "super",
                    CtorKind::This => "this",
                };
                if let Some(m) = *ctor {
                    self.out.w_nav(kw, NavKind::Call, NavTarget::Method(m));
                } else {
                    self.out.w(kw);
                }
                self.ctor_args(callee, *ctor, args);
                self.out.w(";");
                Flow::normal()
            }
            Stmt::LocalClass(id) => {
                self.pending_labels.clear();
                if let Some(c) = self.class_of(*id) {
                    self.class_decl(c, Placement::Local);
                }
                Flow::normal()
            }
            Stmt::Return(e) => {
                self.labels_prefix();
                self.out.w("return");
                if let Some(e) = e {
                    self.out.w(" ");
                    self.expr(e, 0);
                }
                self.out.w(";");
                Flow::abrupt()
            }
            Stmt::Throw(e) => {
                self.labels_prefix();
                self.out.w("throw ");
                self.expr(e, 0);
                self.out.w(";");
                Flow::abrupt()
            }
            Stmt::Assert { cond, message } => {
                self.labels_prefix();
                self.out.w("assert ");
                self.expr(cond, 0);
                if let Some(m) = message {
                    self.out.w(" : ");
                    self.expr(m, 0);
                }
                self.out.w(";");
                Flow::normal()
            }
            Stmt::Break(l) => {
                self.labels_prefix();
                self.out.w("break");
                if let Some(l) = l {
                    self.out.w(" ");
                    self.out.w(&l.to_string());
                }
                self.out.w(";");
                Flow::brk(*l)
            }
            Stmt::Continue(l) => {
                self.labels_prefix();
                self.out.w("continue");
                if let Some(l) = l {
                    self.out.w(" ");
                    self.out.w(&l.to_string());
                }
                self.out.w(";");
                Flow::cont(*l)
            }
            Stmt::Labeled { label, stmt } => {
                let is_loop = matches!(
                    **stmt,
                    Stmt::While { .. }
                        | Stmt::DoWhile { .. }
                        | Stmt::For { .. }
                        | Stmt::ForEach { .. }
                );
                if !self.enter() {
                    self.too_deep_stmt();
                    return Flow::normal();
                }
                self.pending_labels.push(*label);
                self.emit_stmt_user_comments(stmt);
                let inner = self.stmt_inner(stmt);
                self.leave();
                if is_loop {
                    inner
                } else {
                    Flow::labeled(inner, *label)
                }
            }
            Stmt::Nested(stmts) => {
                self.labels_prefix();
                self.body_block(stmts)
            }
            Stmt::Comment(text) => {
                self.pending_labels.clear();
                let text = text.clone();
                self.out.end_line();
                self.comment_lines(&text);
                Flow::normal()
            }
            Stmt::Monitor { enter, obj } => {
                self.labels_prefix();
                self.comment_inline(if *enter {
                    "monitor-enter"
                } else {
                    "monitor-exit"
                });
                self.out.w("dexrs$raw(");
                self.expr(obj, 0);
                self.out.w(");");
                Flow::normal()
            }
            Stmt::ForIn { .. } | Stmt::ComposeKey { .. } => {
                // A Kotlin statement has no Java form: a marker javac rejects (verify rejects
                // it before it gets here).
                self.labels_prefix();
                self.comment_inline(&format!(
                    "no Java form: {}",
                    s.raw_name().unwrap_or("kotlin")
                ));
                self.out.w("dexrs$raw();");
                Flow::normal()
            }
        }
    }

    fn is_const_true(&self, e: &Expr) -> bool {
        self.code().is_some_and(|c| c.consts.is_true(e))
    }

    /// `if (c) { .. } else if (..) { .. } else { .. }`.
    fn if_chain(&mut self, cond: &'a Expr, then: &'a [Stmt], else_: &'a [Stmt]) -> Flow {
        self.out.w("if (");
        self.expr(cond, 0);
        self.out.w(") ");
        let t = self.body_block(then);
        if else_.is_empty() {
            return Flow::if_else(t, Flow::normal());
        }
        self.out.w(" else ");
        let e = match else_ {
            [inner @ Stmt::If { cond, then, else_ }] if !self.has_stmt_user_comments(inner) => {
                if self.enter() {
                    let f = self.if_chain(cond, then, else_);
                    self.leave();
                    f
                } else {
                    self.body_block(else_)
                }
            }
            _ => self.body_block(else_),
        };
        Flow::if_else(t, e)
    }

    /// Writes `[final ]T name[ = init]` for a local of the innermost code.
    fn declaration(&mut self, local: crate::expr::LocalId, init: Option<&'a Expr>) {
        self.local_type_and_name(local);
        if let Some(e) = init {
            self.out.w(" = ");
            self.initializer(e);
            if let Some(d) = self.local_decl(local) {
                if let Some(c) = self.code_mut() {
                    c.consts.declare(local, &d.ty, d.is_final, e);
                }
            }
        }
    }

    fn local_type_and_name(&mut self, local: crate::expr::LocalId) {
        let decl = self.local_decl(local);
        if decl.is_some_and(|d| d.is_final) {
            self.out.w("final ");
        }
        let ty = decl.map_or(&JType::Null, |d| &d.ty);
        self.decl_type(ty);
        self.out.w(" ");
        self.local_name_decl(local);
    }

    /// Writes the type of a variable declaration (`Object` for a type Java cannot write).
    fn decl_type(&mut self, ty: &JType) {
        match ty {
            JType::Prim(dexrs_model::Prim::Void) | JType::Null => {
                self.top_level("java.lang", "Object", false);
            }
            JType::Wildcard(a) => match a.ty() {
                Some(t) if !matches!(**a, crate::ty::JTypeArg::Super(_)) => {
                    self.ty(t, TyMode::Decl);
                }
                _ => self.top_level("java.lang", "Object", false),
            },
            t => self.ty(t, TyMode::Decl),
        }
    }

    fn for_stmt(
        &mut self,
        s: &'a Stmt,
        init: &'a [Stmt],
        cond: Option<&'a Expr>,
        update: &'a [Expr],
        body: &'a [Stmt],
        label: Option<LabelId>,
    ) -> Flow {
        let hoisted = self
            .code()
            .is_some_and(|c| c.names.hoisted.contains(&addr(s)));
        let mut labels = std::mem::take(&mut self.pending_labels);
        if hoisted {
            for x in init {
                self.stmt(x);
            }
        }
        for l in &labels {
            self.out.w(&l.to_string());
            self.out.w(": ");
        }
        if let Some(l) = label {
            self.out.w(&l.to_string());
            self.out.w(": ");
            labels.push(l);
        }
        self.out.w("for (");
        if !hoisted {
            let locals = self.code().map_or(&[][..], |c| c.locals);
            let all_decls = !init.is_empty()
                && init_is_inline(init, locals)
                && init.iter().all(|x| matches!(x, Stmt::Declare { .. }));
            for (i, x) in init.iter().enumerate() {
                match x {
                    Stmt::Declare { local, init: e } => {
                        if i == 0 || !all_decls {
                            self.local_type_and_name(*local);
                        } else {
                            self.out.w(", ");
                            self.local_name_decl(*local);
                        }
                        if let Some(e) = e {
                            self.out.w(" = ");
                            self.initializer(e);
                        }
                    }
                    Stmt::Expr(e) => {
                        if i > 0 {
                            self.out.w(", ");
                        }
                        self.expr(e, 0);
                    }
                    _ => {}
                }
            }
        }
        self.out.w(";");
        if let Some(c) = cond {
            self.out.w(" ");
            self.expr(c, 0);
        }
        self.out.w(";");
        for (i, u) in update.iter().enumerate() {
            self.out.w(if i == 0 { " " } else { ", " });
            self.expr(u, 0);
        }
        self.out.w(") ");
        let infinite = cond.is_none_or(|c| self.is_const_true(c));
        let b = self.body_block(body);
        Flow::while_loop(b, &labels, infinite)
    }

    fn switch(&mut self, subject: &'a Expr, cases: &'a [Case], labels: &[LabelId]) -> Flow {
        self.out.w("switch (");
        self.expr(subject, 0);
        self.out.w(") {");
        self.out.nl();
        self.out.indent += 1;
        let char_subject = matches!(subject.ty, JType::Prim(dexrs_model::Prim::Char));
        let mut groups = Vec::with_capacity(cases.len());
        for case in cases {
            for l in &case.labels {
                self.out.w("case ");
                match l {
                    CaseLabel::Lit(Literal::Int(v)) if char_subject => match u16::try_from(*v) {
                        Ok(c) => self.literal(&Literal::Char(c)),
                        Err(_) => self.literal(&Literal::Int(*v)),
                    },
                    CaseLabel::Lit(lit) => self.literal(lit),
                    CaseLabel::Enum(f) => {
                        let name = self.aliases.field_name(self.symbols, *f);
                        self.ident_nav(name, NavKind::FieldRead, NavTarget::Field(*f));
                    }
                }
                self.out.w(":");
                self.out.nl();
            }
            if case.is_default {
                self.out.w("default:");
                self.out.nl();
            }
            let f = if self.declares_at_top(&case.body) {
                // The brace goes on the label's line: `case 1: {`.
                self.reopen_label_line();
                let f = self.body_block(&case.body);
                self.out.nl();
                f
            } else {
                self.out.indent += 1;
                let f = self.stmts(&case.body);
                self.out.indent -= 1;
                f
            };
            groups.push(f);
        }
        self.out.indent -= 1;
        self.out.w("}");
        Flow::switch(groups, cases, labels)
    }

    /// Moves back onto the line of the last case label so that a brace follows it.
    fn reopen_label_line(&mut self) {
        self.out.reopen_line();
        self.out.w(" ");
    }

    /// Whether a case group declares something in the switch block's scope.
    fn declares_at_top(&self, body: &[Stmt]) -> bool {
        body.iter().any(|s| match s {
            Stmt::Declare { .. } | Stmt::LocalClass(_) => true,
            Stmt::Expr(_) => self
                .code()
                .is_some_and(|c| c.names.unused.contains_key(&addr(s))),
            Stmt::For { .. } => self
                .code()
                .is_some_and(|c| c.names.hoisted.contains(&addr(s))),
            Stmt::Labeled { stmt, .. } => self.declares_at_top(std::slice::from_ref(stmt)),
            _ => false,
        })
    }

    /// An initialiser of a declaration or field: an array literal prints bare.
    pub(super) fn initializer(&mut self, e: &'a Expr) {
        match &e.kind {
            ExprKind::ArrayLit(items) if matches!(e.ty, JType::Array(_)) => {
                self.array_items(&e.ty, items, e.prov);
            }
            _ => self.expr(e, 0),
        }
    }
}
