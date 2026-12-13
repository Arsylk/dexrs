//! Kotlin statements (`docs/KOTLIN.md` §5.3, §5.5), `for` and `switch` lowering, labeled
//! blocks and `key(..) { }`.

use dexrs_model::{MethodId, Prim};

use super::types::KtNull;
use crate::expr::{Expr, ExprKind, JUnOp, LambdaBody};
use crate::kotlin::{ElvisDefault, KBlock};
use crate::literal::Literal;
use crate::nav::{NavKind, NavTarget};
use crate::print::Printer;
use crate::stmt::{Case, CaseLabel, LabelId, Stmt};
use crate::ty::JType;

/// Fallthrough duplication limits for `Stmt::Switch` (`docs/KOTLIN.md` §5.5,
/// `docs/DECOMPILE.md` §8.1 (c)): at most two statements, 48 AST nodes, 8 copies.
const FALLTHROUGH_MAX_STMTS: usize = 2;
const FALLTHROUGH_MAX_NODES: usize = 48;
const FALLTHROUGH_MAX_COPIES: usize = 8;

/// One enclosing jump target in Kotlin code ([`super::KtPrint::jumps`]).
pub(super) enum Jump<'a> {
    /// A loop (`while`, `do`, `for`).
    Loop {
        /// The AST label on the loop, if any.
        label: Option<LabelId>,
        /// The printed Kotlin label (either `L{n}` or a synthesised `loop${n}` when an
        /// inner `do`-wrapper hides the loop from unlabeled jumps).
        kt_label: Option<String>,
        /// For a `Stmt::For` lowered to `while` with a single-statement update, the update
        /// expression to emit before every `continue` targeting this loop.
        for_update: Option<&'a Expr>,
    },
    /// A `L@ do { .. } while (false)` wrapper around a labeled block or a `when` that has
    /// a non-trailing `break`. Any unlabeled `break` or `continue` targeting an enclosing
    /// loop must print with that loop's label so it does not bind to this `do`.
    DoWrap { kt_label: String, is_switch: bool },
    /// An unwrapped `when` lowered from `Stmt::Switch`: a trailing `break` is dropped.
    Switch,
}

impl<'a> Printer<'a> {
    /// Prints a method's top-level `{ .. }` body block, emitting any user offset comments
    /// attached to `method` before their matching statements and emitting unmatched or
    /// unconsumed offset comments at the top of the method body.
    pub(in crate::print) fn kt_method_body_block(&mut self, method: MethodId, stmts: &'a [Stmt]) {
        let Some(comments) = self.prepare_body_comments(method, stmts) else {
            self.kt_body_block(stmts);
            return;
        };
        if stmts.is_empty() && comments.unmatched.is_empty() && comments.by_stmt.is_empty() {
            self.out.w("{}");
            return;
        }
        let saved = self.stmt_comments.replace(comments.by_stmt);
        self.out.w("{");
        self.out.nl();
        self.out.indent += 1;
        for text in comments.unmatched {
            self.user_comment_lines(text);
        }
        let cp = self.out.checkpoint();
        let indent = self.out.indent;
        self.kt_stmts(stmts);
        self.flush_unconsumed_stmt_comments(cp, indent);
        self.out.indent -= 1;
        self.out.w("}");
        self.stmt_comments = saved;
    }

    /// Prints a `{ .. }` block of statements.
    pub(in crate::print) fn kt_body_block(&mut self, stmts: &'a [Stmt]) {
        if stmts.is_empty() {
            self.out.w("{}");
            return;
        }
        self.out.w("{");
        self.out.nl();
        self.out.indent += 1;
        self.kt_stmts(stmts);
        self.out.indent -= 1;
        self.out.w("}");
    }

    /// Prints a [`KBlock`] in braces `{ stmts; value }`.
    pub(in crate::print) fn kt_kblock_braced(&mut self, b: &'a KBlock) {
        if b.stmts.is_empty() && b.value.is_none() {
            self.out.w("{}");
            return;
        }
        self.out.w("{");
        self.out.nl();
        self.out.indent += 1;
        self.kt_kblock_inner(b);
        self.out.indent -= 1;
        self.out.w("}");
    }

    /// Prints a [`KBlock`] inline when it is a single expression with no statements, else
    /// in braces `{ .. }`.
    pub(in crate::print) fn kt_kblock_arm(&mut self, b: &'a KBlock) {
        if b.stmts.is_empty() {
            if let Some(v) = &b.value {
                self.kt_expr(v, 0);
                return;
            }
        }
        self.kt_kblock_braced(b);
    }

    /// Prints the statements and trailing value of a [`KBlock`] inside an already-opened
    /// indented block.
    pub(in crate::print) fn kt_kblock_inner(&mut self, b: &'a KBlock) {
        let len = b.stmts.len();
        for (i, s) in b.stmts.iter().enumerate() {
            self.kt_stmt(s, None);
            if i + 1 < len {
                if let Some(next) = b.stmts.get(i + 1) {
                    if !matches!(s, Stmt::Comment(_)) && stmt_starts_continuation(next, self) {
                        self.out.w(";");
                    }
                }
            } else if let Some(v) = &b.value {
                if !matches!(s, Stmt::Comment(_)) && expr_starts_continuation(v, self) {
                    self.out.w(";");
                }
            }
            self.out.nl();
        }
        if let Some(v) = &b.value {
            self.kt_expr(v, 0);
            self.out.nl();
        }
    }

    /// Prints a sequence of statements, one per line, adding `;` before a statement whose
    /// leading token Kotlin would otherwise attach to the previous line.
    pub(in crate::print) fn kt_stmts(&mut self, stmts: &'a [Stmt]) {
        self.kt_stmts_inner(stmts, false);
    }

    /// Prints statements; when `drop_trailing_switch_break` is set, a trailing
    /// `Stmt::Break(None)` is omitted (Kotlin's `when` does not fall through).
    fn kt_stmts_inner(&mut self, stmts: &'a [Stmt], drop_trailing_switch_break: bool) {
        // Like the Java printer (`print::flow`), nothing after a statement that cannot
        // complete normally is printed: it cannot run, and kotlinc still checks definite
        // assignment in it (`variable 'x' must be initialized` on a read of a local only
        // assigned on the paths that reach it). The labeled-blocks tidy pass leaves such
        // statements when it copies a continuation before a `break` that follows a jump.
        let reach = stmts
            .iter()
            .position(|s| kt_cannot_complete(s, 0))
            .map_or(stmts.len(), |i| i + 1);
        let stmts = stmts.get(..reach).unwrap_or(stmts);
        let end = if drop_trailing_switch_break {
            match stmts.last() {
                Some(Stmt::Break(None)) => stmts.len().saturating_sub(1),
                _ => stmts.len(),
            }
        } else {
            stmts.len()
        };
        let slice = stmts.get(..end).unwrap_or(stmts);
        for (i, s) in slice.iter().enumerate() {
            self.kt_stmt(s, None);
            if let Some(next) = slice.get(i + 1) {
                if !matches!(s, Stmt::Comment(_)) && stmt_starts_continuation(next, self) {
                    self.out.w(";");
                }
            }
            self.out.nl();
        }
    }

    /// Prints a single statement without its trailing newline.
    pub(in crate::print) fn kt_stmt(&mut self, s: &'a Stmt, pending_label: Option<LabelId>) {
        if !self.enter() {
            self.out
                .w("/* dex-rs: nesting too deep */ `dexrs$tooDeep`()");
            return;
        }
        self.emit_stmt_user_comments(s);
        let start = self.out.start();
        match s {
            Stmt::Expr(e) => {
                self.kt_expr(e, 0);
            }
            Stmt::Declare { local, init } => {
                let decl = self.local_decl(*local);
                let is_final = decl.is_some_and(|d| d.is_final);
                self.out.w(if is_final { "val " } else { "var " });
                self.kt_local_name_decl(*local);
                let init_is_null =
                    matches!(init, Some(e) if matches!(e.kind, ExprKind::Lit(Literal::Null)));
                let delegate = match init {
                    Some(Expr {
                        kind: ExprKind::LocalDelegate(d),
                        ..
                    }) => Some(&**d),
                    _ => None,
                };
                match (decl.and_then(|d| d.kotlin.as_ref()), decl) {
                    (Some(kl), _) => {
                        if init.is_none() || kl.explicit_type || init_is_null || delegate.is_some()
                        {
                            self.out.w(": ");
                            self.kt_ktype(&kl.ty);
                        }
                    }
                    (None, Some(d)) => {
                        // Without Kotlin legalise facts, print the declared type so
                        // subsequent assignments of another subtype stay valid.
                        self.out.w(": ");
                        self.kt_ty(&d.ty, KtNull::Nullable);
                    }
                    (None, None) => {}
                }
                if let Some(d) = delegate {
                    self.out.w(" by ");
                    self.kt_expr(d, 0);
                } else if let Some(e) = init {
                    self.out.w(" = ");
                    self.kt_expr(e, 0);
                }
            }
            Stmt::If { cond, then, else_ } => {
                self.kt_if_stmt(cond, then, else_);
            }
            Stmt::While { cond, body, label } => {
                let lbl = label.or(pending_label);
                let kt_lbl = self.kt_loop_label(lbl, body, false);
                self.kt_write_label_prefix(kt_lbl.as_deref());
                self.out.w("while (");
                self.kt_expr(cond, 0);
                self.out.w(") ");
                self.ktp.jumps.push(Jump::Loop {
                    label: lbl,
                    kt_label: kt_lbl,
                    for_update: None,
                });
                self.kt_body_block(body);
                self.ktp.jumps.pop();
            }
            Stmt::DoWhile { body, cond, label } => {
                let lbl = label.or(pending_label);
                let kt_lbl = self.kt_loop_label(lbl, body, false);
                self.kt_write_label_prefix(kt_lbl.as_deref());
                self.out.w("do ");
                self.ktp.jumps.push(Jump::Loop {
                    label: lbl,
                    kt_label: kt_lbl,
                    for_update: None,
                });
                self.kt_body_block(body);
                self.ktp.jumps.pop();
                self.out.w(" while (");
                self.kt_expr(cond, 0);
                self.out.w(")");
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                label,
            } => {
                self.kt_for_stmt(init, cond.as_ref(), update, body, label.or(pending_label));
            }
            Stmt::ForEach {
                var,
                iter,
                body,
                label,
            } => {
                let lbl = label.or(pending_label);
                let kt_lbl = self.kt_loop_label(lbl, body, false);
                self.kt_write_label_prefix(kt_lbl.as_deref());
                self.out.w("for (");
                self.kt_local_name_decl(*var);
                self.out.w(" in ");
                self.kt_expr(iter, 0);
                self.out.w(") ");
                self.ktp.jumps.push(Jump::Loop {
                    label: lbl,
                    kt_label: kt_lbl,
                    for_update: None,
                });
                self.kt_body_block(body);
                self.ktp.jumps.pop();
            }
            Stmt::ForIn {
                var,
                range,
                body,
                label,
            } => {
                let lbl = label.or(pending_label);
                let kt_lbl = self.kt_loop_label(lbl, body, false);
                self.kt_write_label_prefix(kt_lbl.as_deref());
                self.out.w("for (");
                self.kt_local_name_decl(*var);
                self.out.w(" in ");
                self.kt_expr(range, 0);
                self.out.w(") ");
                self.ktp.jumps.push(Jump::Loop {
                    label: lbl,
                    kt_label: kt_lbl,
                    for_update: None,
                });
                self.kt_body_block(body);
                self.ktp.jumps.pop();
            }
            Stmt::Switch { subject, cases } => {
                self.kt_switch_stmt(subject, cases, pending_label);
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                self.kt_try_stmt(resources, body, catches, finally.as_deref());
            }
            Stmt::Synchronized { lock, body } => {
                self.out.w("synchronized(");
                self.kt_expr(lock, 0);
                self.out.w(") ");
                self.kt_body_block(body);
            }
            Stmt::Return(e) => {
                self.kt_return(e.as_ref());
            }
            Stmt::Throw(e) => {
                self.out.w("throw ");
                self.kt_expr(e, 0);
            }
            Stmt::Break(l) => {
                self.kt_break(*l);
            }
            Stmt::Continue(l) => {
                self.kt_continue(*l);
            }
            Stmt::CtorCall { .. } => {
                self.kt_marker("constructor call outside header");
            }
            Stmt::Labeled { label, stmt } => {
                self.kt_labeled_stmt(*label, stmt);
            }
            Stmt::Nested(stmts) => {
                // A bare `{ .. }` in Kotlin is a lambda literal that is never called;
                // `run { .. }` executes immediately in its own scope.
                self.out.w("run ");
                self.kt_body_block(stmts);
            }
            Stmt::LocalClass(id) => {
                if let Some(c) = self.classes.get(id).copied() {
                    self.kt_class_decl(c, super::decl::KtPlace::Local);
                    // `kt_class_decl` ends with a newline; trim nothing, leave layout clean.
                }
            }
            Stmt::Comment(text) => {
                self.out.w("/* ");
                self.out.w(&super::names::escape_kotlin_comment(
                    &text.replace('\n', " "),
                ));
                self.out.w(" */");
            }
            Stmt::Assert { cond, message } => {
                self.out.w("assert(");
                self.kt_expr(cond, 0);
                self.out.w(")");
                if let Some(m) = message {
                    self.out.w(" { ");
                    self.kt_expr(m, 0);
                    self.out.w(" }");
                }
            }
            Stmt::Monitor { .. } => {
                self.kt_marker(s.raw_name().unwrap_or("monitor"));
            }
            Stmt::ComposeKey { keys, body } => {
                self.kt_compose_runtime("key");
                self.out.w("(");
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    self.kt_expr(k, 0);
                }
                self.out.w(") ");
                self.kt_body_block(body);
            }
        }
        let _ = start;
        self.leave();
    }

    fn kt_if_stmt(&mut self, cond: &'a Expr, then: &'a [Stmt], else_: &'a [Stmt]) {
        self.out.w("if (");
        self.kt_expr(cond, 0);
        self.out.w(") ");
        self.kt_body_block(then);
        if else_.is_empty() {
            return;
        }
        self.out.w(" else ");
        if let [
            inner @ Stmt::If {
                cond: c2,
                then: t2,
                else_: e2,
            },
        ] = else_
        {
            if self.has_stmt_user_comments(inner) {
                self.kt_body_block(else_);
            } else if self.enter() {
                self.kt_if_stmt(c2, t2, e2);
                self.leave();
            } else {
                self.out
                    .w("{ /* dex-rs: nesting too deep */ `dexrs$tooDeep`() }");
            }
        } else {
            self.kt_body_block(else_);
        }
    }

    /// Lowers Java `for (init; cond; update) { body }` (`docs/KOTLIN.md` §5.5):
    /// `init; while (cond) { body; update }` when no `continue` targets this loop or
    /// `update` is empty; when a `continue` targets it and `update` has one statement, the
    /// update is duplicated before each targeting `continue`; otherwise a tier drop.
    fn kt_for_stmt(
        &mut self,
        init: &'a [Stmt],
        cond: Option<&'a Expr>,
        update: &'a [Expr],
        body: &'a [Stmt],
        lbl: Option<LabelId>,
    ) {
        for s in init {
            self.kt_stmt(s, None);
            self.out.nl();
        }
        let has_cont = !update.is_empty() && body_continues_this_loop(body, lbl);
        if has_cont && update.len() > 1 {
            self.kt_marker("for loop update with continue");
            return;
        }
        let for_update = if has_cont { update.first() } else { None };
        let kt_lbl = self.kt_loop_label(lbl, body, false);
        self.kt_write_label_prefix(kt_lbl.as_deref());
        self.out.w("while (");
        match cond {
            Some(c) => self.kt_expr(c, 0),
            None => self.out.w("true"),
        }
        self.out.w(") {");
        self.out.nl();
        self.out.indent += 1;
        self.ktp.jumps.push(Jump::Loop {
            label: lbl,
            kt_label: kt_lbl,
            for_update,
        });
        self.kt_stmts(body);
        self.ktp.jumps.pop();
        for u in update {
            self.kt_expr(u, 0);
            self.out.nl();
        }
        self.out.indent -= 1;
        self.out.w("}");
    }

    /// Lowers Java `switch` to Kotlin `when` (`docs/KOTLIN.md` §5.5).
    fn kt_switch_stmt(
        &mut self,
        subject: &'a Expr,
        cases: &'a [Case],
        pending_label: Option<LabelId>,
    ) {
        let need_wrap = pending_label.is_some() || switch_needs_do_wrap(cases, pending_label);
        if need_wrap {
            let kt_lbl = match pending_label {
                Some(l) => format!("L{}", l.0),
                None => self.fresh_kt_label("switch"),
            };
            self.out.w(&kt_lbl);
            self.out.w("@ do {");
            self.out.nl();
            self.out.indent += 1;
            self.ktp.jumps.push(Jump::DoWrap {
                kt_label: kt_lbl,
                is_switch: true,
            });
            self.kt_when_of_switch(subject, cases, true);
            self.ktp.jumps.pop();
            self.out.nl();
            self.out.indent -= 1;
            self.out.w("} while (false)");
        } else {
            self.ktp.jumps.push(Jump::Switch);
            self.kt_when_of_switch(subject, cases, true);
            self.ktp.jumps.pop();
        }
    }

    fn kt_when_of_switch(&mut self, subject: &'a Expr, cases: &'a [Case], drop_break: bool) {
        enum ArmBody<'a> {
            Normal(&'a [Stmt]),
            Fallthrough(&'a [Stmt], Vec<&'a [Stmt]>),
            FallthroughTooBig,
        }
        struct ArmPlan<'a> {
            labels: Vec<&'a CaseLabel>,
            has_default: bool,
            body: ArmBody<'a>,
        }

        let widen_to_int = matches!(
            subject.ty,
            JType::Prim(Prim::Byte | Prim::Short | Prim::Char)
        ) && cases.iter().any(|c| {
            c.labels
                .iter()
                .any(|l| matches!(l, CaseLabel::Lit(Literal::Int(_))))
        });
        self.out.w("when (");
        if widen_to_int {
            self.kt_expr(subject, super::expr::P_POSTFIX);
            if subject.ty == JType::Prim(Prim::Char) {
                self.out.w(".code");
            } else {
                self.out.w(".toInt()");
            }
        } else {
            self.kt_expr(subject, 0);
        }
        self.out.w(") {");
        self.out.nl();
        self.out.indent += 1;

        // Compute merged groups and fallthrough in original Java case order first, then
        // emit non-default arms before `else ->` (Kotlin requires `else` to be last).
        let mut arms: Vec<ArmPlan<'a>> = Vec::new();
        let mut copies_used: usize = 0;
        let mut i = 0;
        while i < cases.len() {
            let mut labels: Vec<&'a CaseLabel> = Vec::new();
            let mut has_default = false;
            let mut j = i;
            while let Some(c) = cases.get(j) {
                if c.is_default {
                    has_default = true;
                }
                for l in &c.labels {
                    labels.push(l);
                }
                if !c.body.is_empty() || j + 1 >= cases.len() {
                    break;
                }
                j += 1;
            }
            let Some(group) = cases.get(j) else { break };
            let body = if j + 1 < cases.len() && case_body_falls_through(&group.body) {
                match collect_fallthrough(cases, j + 1, &mut copies_used) {
                    Some(extra) => ArmBody::Fallthrough(&group.body, extra),
                    None => ArmBody::FallthroughTooBig,
                }
            } else {
                ArmBody::Normal(&group.body)
            };
            arms.push(ArmPlan {
                labels,
                has_default,
                body,
            });
            i = j + 1;
        }

        let ordered = arms
            .iter()
            .filter(|a| !a.has_default)
            .chain(arms.iter().filter(|a| a.has_default));
        for arm in ordered {
            if arm.has_default {
                self.out.w("else -> ");
            } else {
                for (k, l) in arm.labels.iter().enumerate() {
                    if k > 0 {
                        self.out.w(", ");
                    }
                    self.kt_case_label(l, widen_to_int);
                }
                self.out.w(" -> ");
            }
            match &arm.body {
                ArmBody::Fallthrough(head, extra) => {
                    self.out.w("{");
                    self.out.nl();
                    self.out.indent += 1;
                    self.kt_stmts(head);
                    for slice in extra {
                        self.kt_stmts_inner(slice, true);
                    }
                    self.out.indent -= 1;
                    self.out.w("}");
                }
                ArmBody::FallthroughTooBig => {
                    self.out.w("{ ");
                    self.kt_marker("switch fallthrough");
                    self.out.w(" }");
                }
                ArmBody::Normal(body) => {
                    self.out.w("{");
                    let effective_len =
                        if drop_break && matches!(body.last(), Some(Stmt::Break(None))) {
                            body.len().saturating_sub(1)
                        } else {
                            body.len()
                        };
                    if effective_len == 0 {
                        self.out.w("}");
                    } else {
                        self.out.nl();
                        self.out.indent += 1;
                        self.kt_stmts_inner(body, drop_break);
                        self.out.indent -= 1;
                        self.out.w("}");
                    }
                }
            }
            self.out.nl();
        }

        self.out.indent -= 1;
        self.out.w("}");
    }

    fn kt_case_label(&mut self, l: &CaseLabel, widen_to_int: bool) {
        match l {
            CaseLabel::Lit(lit) => {
                if widen_to_int {
                    match lit {
                        // Widened narrow literals are printed directly as decimal ints without
                        // resource annotation lookup (Byte/Short/Char values are never R.* IDs).
                        Literal::Byte(v) => self.out.w(&i32::from(*v).to_string()),
                        Literal::Short(v) => self.out.w(&i32::from(*v).to_string()),
                        Literal::Char(v) => self.out.w(&i32::from(*v).to_string()),
                        other => self.kt_literal(other),
                    }
                } else {
                    self.kt_literal(lit);
                }
            }
            CaseLabel::Enum(f) => {
                if let Some(sym) = self.symbols.get_field(*f) {
                    self.kt_class_ref(sym.class);
                    self.out.w(".");
                }
                let name = self.aliases.field_name(self.symbols, *f);
                self.kt_ident_nav(name, NavKind::FieldRead, NavTarget::Field(*f));
            }
        }
    }

    fn kt_labeled_stmt(&mut self, label: LabelId, stmt: &'a Stmt) {
        match stmt {
            Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::ForIn { .. }
            | Stmt::Switch { .. } => {
                self.kt_stmt(stmt, Some(label));
            }
            Stmt::Nested(stmts) => {
                let kt_lbl = format!("L{}", label.0);
                self.out.w(&kt_lbl);
                self.out.w("@ do ");
                self.ktp.jumps.push(Jump::DoWrap {
                    kt_label: kt_lbl,
                    is_switch: false,
                });
                self.kt_body_block(stmts);
                self.ktp.jumps.pop();
                self.out.w(" while (false)");
            }
            other => {
                let kt_lbl = format!("L{}", label.0);
                self.out.w(&kt_lbl);
                self.out.w("@ do {");
                self.out.nl();
                self.out.indent += 1;
                self.ktp.jumps.push(Jump::DoWrap {
                    kt_label: kt_lbl,
                    is_switch: false,
                });
                self.kt_stmt(other, None);
                self.ktp.jumps.pop();
                self.out.nl();
                self.out.indent -= 1;
                self.out.w("} while (false)");
            }
        }
    }

    fn kt_try_stmt(
        &mut self,
        resources: &'a [crate::stmt::TryResource],
        body: &'a [Stmt],
        catches: &'a [crate::stmt::CatchClause],
        finally: Option<&'a [Stmt]>,
    ) {
        // Try-with-resources: explicit JLS §14.20.3 expansion (§5.5: Kotlin's `use { }` has
        // another shape), scoped so resource declarations never leak into the enclosing block,
        // closing in reverse order with `addSuppressed`, and running resource init/close
        // inside any outer `catch`/`finally`.
        if !resources.is_empty() {
            let extended = !catches.is_empty() || finally.is_some();
            if extended {
                self.out.w("try {");
                self.out.nl();
                self.out.indent += 1;
                self.kt_try_resources(resources, body);
                self.out.indent -= 1;
                self.out.w("}");
                self.kt_try_tail(catches, finally);
            } else {
                // `if (true) { .. }` introduces a lexical block scope without changing
                // `return`, `break`, or `continue` targets.
                self.out.w("if (true) {");
                self.out.nl();
                self.out.indent += 1;
                self.kt_try_resources(resources, body);
                self.out.indent -= 1;
                self.out.w("}");
            }
            return;
        }
        self.out.w("try ");
        self.kt_body_block(body);
        self.kt_try_tail(catches, finally);
    }

    /// Emits JLS §14.20.3.1 nested try-with-resources for `resources` around `body`.
    fn kt_try_resources(&mut self, resources: &'a [crate::stmt::TryResource], body: &'a [Stmt]) {
        let Some((first, rest)) = resources.split_first() else {
            self.kt_stmts(body);
            return;
        };
        if !self.enter() {
            self.out
                .w("/* dex-rs: nesting too deep */ `dexrs$tooDeep`()");
            self.out.nl();
            return;
        }
        if let Some(init) = &first.init {
            let decl = self.local_decl(first.local);
            self.out.w("val ");
            self.kt_local_name_decl(first.local);
            if let Some(d) = decl {
                self.out.w(": ");
                match &d.kotlin {
                    Some(kl) => self.kt_ktype(&kl.ty),
                    None => self.kt_ty(&d.ty, KtNull::Nullable),
                }
            }
            self.out.w(" = ");
            self.kt_expr(init, 0);
            self.out.nl();
        }
        let id = self.ktp.next_label;
        self.ktp.next_label = id.saturating_add(1);
        let t_var = format!("`$dexrs$t{id}`");
        let e_var = format!("`$dexrs$e{id}`");
        let p_var = format!("`$dexrs$p{id}`");
        let s_var = format!("`$dexrs$s{id}`");

        self.out.w("var ");
        self.out.w(&t_var);
        self.out.w(": ");
        self.kt_builtin("kotlin.Throwable");
        self.out.w("? = null");
        self.out.nl();

        self.out.w("try {");
        self.out.nl();
        self.out.indent += 1;
        self.kt_try_resources(rest, body);
        self.out.indent -= 1;
        self.out.w("} catch (");
        self.out.w(&e_var);
        self.out.w(": ");
        self.kt_builtin("kotlin.Throwable");
        self.out.w(") {");
        self.out.nl();
        self.out.indent += 1;
        self.out.w(&t_var);
        self.out.w(" = ");
        self.out.w(&e_var);
        self.out.nl();
        self.out.w("throw ");
        self.out.w(&e_var);
        self.out.nl();
        self.out.indent -= 1;
        self.out.w("} finally {");
        self.out.nl();
        self.out.indent += 1;
        self.out.w("val ");
        self.out.w(&p_var);
        self.out.w(" = ");
        self.out.w(&t_var);
        self.out.nl();
        self.out.w("if (");
        self.out.w(&p_var);
        self.out.w(" != null) {");
        self.out.nl();
        self.out.indent += 1;
        self.out.w("try {");
        self.out.nl();
        self.out.indent += 1;
        self.kt_local_name(first.local);
        self.out.w("?.close()");
        self.out.nl();
        self.out.indent -= 1;
        self.out.w("} catch (");
        self.out.w(&s_var);
        self.out.w(": ");
        self.kt_builtin("kotlin.Throwable");
        self.out.w(") {");
        self.out.nl();
        self.out.indent += 1;
        self.out.w(&p_var);
        self.out.w(".addSuppressed(");
        self.out.w(&s_var);
        self.out.w(")");
        self.out.nl();
        self.out.indent -= 1;
        self.out.w("}");
        self.out.nl();
        self.out.indent -= 1;
        self.out.w("} else {");
        self.out.nl();
        self.out.indent += 1;
        self.kt_local_name(first.local);
        self.out.w("?.close()");
        self.out.nl();
        self.out.indent -= 1;
        self.out.w("}");
        self.out.nl();
        self.out.indent -= 1;
        self.out.w("}");
        self.out.nl();
        self.leave();
    }

    fn kt_try_tail(
        &mut self,
        catches: &'a [crate::stmt::CatchClause],
        finally: Option<&'a [Stmt]>,
    ) {
        for c in catches {
            // Multi-catch `catch (A | B e)` prints as one clause per type (§5.5).
            let types: &[JType] = if c.types.is_empty() { &[] } else { &c.types };
            if types.is_empty() {
                self.out.w(" catch (");
                self.kt_local_name_decl(c.param);
                self.out.w(": ");
                self.kt_builtin("kotlin.Throwable");
                self.out.w(") ");
                self.kt_body_block(&c.body);
            } else {
                for ty in types {
                    self.out.w(" catch (");
                    self.kt_local_name_decl(c.param);
                    self.out.w(": ");
                    self.kt_ty_nav(ty, KtNull::NotNull, NavKind::Catch);
                    self.out.w(") ");
                    self.kt_body_block(&c.body);
                }
            }
        }
        if let Some(f) = finally {
            self.out.w(" finally ");
            self.kt_body_block(f);
        }
    }

    /// Prints `return` or `return <e>`, labeled with the enclosing lambda's label when
    /// inside a lambda.
    pub(in crate::print) fn kt_return(&mut self, e: Option<&'a Expr>) {
        self.out.w("return");
        if let Some(lam) = self.ktp.lambdas.last().cloned() {
            self.out.w("@");
            self.out.w(&lam);
        }
        if let Some(e) = e {
            self.out.w(" ");
            self.kt_expr(e, 0);
        }
    }

    /// Prints `break` or `break@label`, adding the enclosing loop's label whenever a
    /// `do`-wrapper lies between here and that loop (`docs/KOTLIN.md` §5.5).
    pub(in crate::print) fn kt_break(&mut self, label: Option<LabelId>) {
        if let Some(l) = label {
            self.out.w("break@L");
            self.out.w(&l.0.to_string());
            return;
        }
        let mut crossed_wrap = false;
        let mut target_lbl: Option<String> = None;
        for j in self.ktp.jumps.iter().rev() {
            match j {
                Jump::DoWrap {
                    kt_label,
                    is_switch: true,
                    ..
                } => {
                    target_lbl = Some(kt_label.clone());
                    break;
                }
                Jump::DoWrap {
                    is_switch: false, ..
                } => {
                    crossed_wrap = true;
                }
                Jump::Loop { kt_label, .. } => {
                    if crossed_wrap {
                        target_lbl.clone_from(kt_label);
                    }
                    break;
                }
                Jump::Switch => {
                    // A non-trailing break inside a switch should have caused a DoWrap;
                    // fallback safely.
                    break;
                }
            }
        }
        self.out.w("break");
        if let Some(lbl) = target_lbl {
            self.out.w("@");
            self.out.w(&lbl);
        }
    }

    /// Prints `break` or `break@label` inside an Elvis default (`x ?: break`): unlike a
    /// Java `Stmt::Break(None)`, an unlabeled Elvis break targets the innermost enclosing
    /// loop (skipping `when`/`switch` wrappers), adding that loop's label whenever a
    /// `do`-wrapper lies in between.
    pub(in crate::print) fn kt_elvis_break(&mut self, label: Option<LabelId>) {
        if let Some(l) = label {
            self.out.w("break@L");
            self.out.w(&l.0.to_string());
            return;
        }
        let mut crossed_wrap = false;
        let mut target_lbl: Option<String> = None;
        for j in self.ktp.jumps.iter().rev() {
            match j {
                Jump::DoWrap { .. } => {
                    crossed_wrap = true;
                }
                Jump::Loop { kt_label, .. } => {
                    if crossed_wrap {
                        target_lbl.clone_from(kt_label);
                    }
                    break;
                }
                Jump::Switch => {}
            }
        }
        self.out.w("break");
        if let Some(lbl) = target_lbl {
            self.out.w("@");
            self.out.w(&lbl);
        }
    }

    /// Prints `continue` or `continue@label`, emitting any `for` loop update before it and
    /// adding the enclosing loop's label whenever a `do`-wrapper lies between here and that
    /// loop (`docs/KOTLIN.md` §5.5).
    pub(in crate::print) fn kt_continue(&mut self, label: Option<LabelId>) {
        let (update, target_lbl) = self.resolve_continue(label);
        if let Some(u) = update {
            self.kt_expr(u, 0);
            self.out.nl();
        }
        self.out.w("continue");
        if let Some(lbl) = target_lbl {
            self.out.w("@");
            self.out.w(&lbl);
        }
    }

    /// Prints `continue` inside an Elvis default (`x ?: continue`), using `run { u; continue }`
    /// when a `for` update must run first.
    pub(in crate::print) fn kt_elvis_continue(&mut self, label: Option<LabelId>) {
        let (update, target_lbl) = self.resolve_continue(label);
        if let Some(u) = update {
            self.out.w("run { ");
            self.kt_expr(u, 0);
            self.out.w("; continue");
            if let Some(lbl) = target_lbl {
                self.out.w("@");
                self.out.w(&lbl);
            }
            self.out.w(" }");
        } else {
            self.out.w("continue");
            if let Some(lbl) = target_lbl {
                self.out.w("@");
                self.out.w(&lbl);
            }
        }
    }

    fn resolve_continue(&self, label: Option<LabelId>) -> (Option<&'a Expr>, Option<String>) {
        if let Some(l) = label {
            let upd = self.ktp.jumps.iter().rev().find_map(|j| match j {
                Jump::Loop {
                    label: Some(x),
                    for_update,
                    ..
                } if *x == l => *for_update,
                _ => None,
            });
            return (upd, Some(format!("L{}", l.0)));
        }
        let mut crossed_wrap = false;
        for j in self.ktp.jumps.iter().rev() {
            match j {
                Jump::DoWrap { .. } => crossed_wrap = true,
                Jump::Loop {
                    kt_label,
                    for_update,
                    ..
                } => {
                    let lbl = if crossed_wrap { kt_label.clone() } else { None };
                    return (*for_update, lbl);
                }
                Jump::Switch => {}
            }
        }
        (None, None)
    }

    /// Computes the Kotlin label of a loop: `L{n}` when labeled, or a synthesised label
    /// when an inner `do`-wrapper encloses an unlabeled `break` or `continue` targeting
    /// this loop (`docs/KOTLIN.md` §5.5).
    fn kt_loop_label(
        &mut self,
        label: Option<LabelId>,
        body: &[Stmt],
        force: bool,
    ) -> Option<String> {
        if let Some(l) = label {
            return Some(format!("L{}", l.0));
        }
        if force || loop_needs_synth_label(body) {
            return Some(self.fresh_kt_label("loop"));
        }
        None
    }

    pub(in crate::print) fn fresh_kt_label(&mut self, prefix: &str) -> String {
        let n = self.ktp.next_label;
        self.ktp.next_label = n.saturating_add(1);
        format!("{prefix}{n}")
    }

    fn kt_write_label_prefix(&mut self, lbl: Option<&str>) {
        if let Some(l) = lbl {
            self.out.w(l);
            self.out.w("@ ");
        }
    }
}

/// Whether `body` contains a `continue` targeting the immediately enclosing loop (with
/// optional label `lbl`), without crossing a nested loop or lambda.
fn body_continues_this_loop(stmts: &[Stmt], lbl: Option<LabelId>) -> bool {
    fn walk_stmts(stmts: &[Stmt], lbl: Option<LabelId>, in_inner_loop: bool, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return true;
        }
        for s in stmts {
            if walk_stmt(s, lbl, in_inner_loop, depth + 1) {
                return true;
            }
        }
        false
    }

    fn walk_stmt(s: &Stmt, lbl: Option<LabelId>, in_inner_loop: bool, depth: usize) -> bool {
        match s {
            Stmt::Continue(None) => !in_inner_loop,
            Stmt::Continue(Some(l)) => lbl == Some(*l),
            Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
                walk_expr(cond, lbl, in_inner_loop, depth + 1)
                    || (lbl.is_some() && walk_stmts(body, lbl, true, depth + 1))
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                walk_stmts(init, lbl, in_inner_loop, depth + 1)
                    || cond
                        .as_ref()
                        .is_some_and(|c| walk_expr(c, lbl, in_inner_loop, depth + 1))
                    || update.iter().any(|u| walk_expr(u, lbl, true, depth + 1))
                    || (lbl.is_some() && walk_stmts(body, lbl, true, depth + 1))
            }
            Stmt::ForEach { iter, body, .. }
            | Stmt::ForIn {
                range: iter, body, ..
            } => {
                walk_expr(iter, lbl, in_inner_loop, depth + 1)
                    || (lbl.is_some() && walk_stmts(body, lbl, true, depth + 1))
            }
            Stmt::Labeled { stmt, .. } => walk_stmt(stmt, lbl, in_inner_loop, depth + 1),
            other => {
                let mut hit = false;
                other.for_each_expr(|e| {
                    if !hit && walk_expr(e, lbl, in_inner_loop, depth + 1) {
                        hit = true;
                    }
                });
                if hit {
                    return true;
                }
                other
                    .child_lists()
                    .into_iter()
                    .any(|list| walk_stmts(list, lbl, in_inner_loop, depth + 1))
            }
        }
    }

    fn walk_expr(e: &Expr, lbl: Option<LabelId>, in_inner_loop: bool, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return true;
        }
        match &e.kind {
            ExprKind::Lambda { .. } | ExprKind::KLambda(_) => return false,
            ExprKind::Remember { keys, .. } => {
                return keys
                    .iter()
                    .any(|k| walk_expr(k, lbl, in_inner_loop, depth + 1));
            }
            ExprKind::Elvis { value, default } => {
                if walk_expr(value, lbl, in_inner_loop, depth + 1) {
                    return true;
                }
                return match &**default {
                    ElvisDefault::Continue(None) => !in_inner_loop,
                    ElvisDefault::Continue(Some(l)) => lbl == Some(*l),
                    ElvisDefault::Expr(x)
                    | ElvisDefault::Throw(x)
                    | ElvisDefault::Return(Some(x)) => walk_expr(x, lbl, in_inner_loop, depth + 1),
                    _ => false,
                };
            }
            _ => {}
        }
        let mut hit = false;
        e.for_each_child(|c| {
            if !hit && walk_expr(c, lbl, in_inner_loop, depth + 1) {
                hit = true;
            }
        });
        if !hit {
            e.for_each_block(|b| {
                if !hit
                    && (walk_stmts(&b.stmts, lbl, in_inner_loop, depth + 1)
                        || b.value
                            .as_deref()
                            .is_some_and(|v| walk_expr(v, lbl, in_inner_loop, depth + 1)))
                {
                    hit = true;
                }
            });
        }
        if !hit {
            for list in e.kind.stmt_lists() {
                if walk_stmts(list, lbl, in_inner_loop, depth + 1) {
                    return true;
                }
            }
        }
        hit
    }

    walk_stmts(stmts, lbl, false, 0)
}

/// Whether a loop body contains a `do`-wrapper (`Labeled` non-loop or wrapped `Switch`)
/// that contains an unlabeled `break` or `continue` targeting this loop.
fn loop_needs_synth_label(stmts: &[Stmt]) -> bool {
    fn walk_stmts(stmts: &[Stmt], in_wrap: bool, in_switch: bool, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return false;
        }
        stmts
            .iter()
            .any(|s| walk_stmt(s, in_wrap, in_switch, depth + 1))
    }

    fn walk_stmt(s: &Stmt, in_wrap: bool, in_switch: bool, depth: usize) -> bool {
        match s {
            Stmt::Break(None) => in_wrap && !in_switch,
            Stmt::Continue(None) => in_wrap,
            Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::ForIn { .. } => false,
            Stmt::Labeled { label, stmt } => {
                let is_loop = matches!(
                    &**stmt,
                    Stmt::While { .. }
                        | Stmt::DoWhile { .. }
                        | Stmt::For { .. }
                        | Stmt::ForEach { .. }
                        | Stmt::ForIn { .. }
                );
                if is_loop {
                    false
                } else if let Stmt::Switch { cases, .. } = &**stmt {
                    let _ = label;
                    cases
                        .iter()
                        .any(|c| walk_stmts(&c.body, true, true, depth + 1))
                } else {
                    walk_stmt(stmt, true, in_switch, depth + 1)
                }
            }
            Stmt::Switch { cases, .. } => {
                let wrap = in_wrap || switch_needs_do_wrap(cases, None);
                cases
                    .iter()
                    .any(|c| walk_stmts(&c.body, wrap, true, depth + 1))
            }
            other => {
                let mut hit = false;
                other.for_each_expr(|e| {
                    if !hit && walk_expr(e, in_wrap, in_switch, depth + 1) {
                        hit = true;
                    }
                });
                hit || other
                    .child_lists()
                    .into_iter()
                    .any(|list| walk_stmts(list, in_wrap, in_switch, depth + 1))
            }
        }
    }

    fn walk_expr(e: &Expr, in_wrap: bool, in_switch: bool, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return false;
        }
        match &e.kind {
            ExprKind::Lambda { .. } | ExprKind::KLambda(_) => return false,
            ExprKind::Remember { keys, .. } => {
                return keys
                    .iter()
                    .any(|k| walk_expr(k, in_wrap, in_switch, depth + 1));
            }
            ExprKind::Elvis { value, default } => {
                if walk_expr(value, in_wrap, in_switch, depth + 1) {
                    return true;
                }
                return match &**default {
                    // An unlabeled Elvis break skips `when` and targets the enclosing loop,
                    // so any enclosing `do`-wrapper (even a switch's) requires a loop label.
                    ElvisDefault::Break(None) | ElvisDefault::Continue(None) => in_wrap,
                    ElvisDefault::Expr(x)
                    | ElvisDefault::Throw(x)
                    | ElvisDefault::Return(Some(x)) => walk_expr(x, in_wrap, in_switch, depth + 1),
                    _ => false,
                };
            }
            _ => {}
        }
        let mut hit = false;
        e.for_each_child(|c| {
            if !hit && walk_expr(c, in_wrap, in_switch, depth + 1) {
                hit = true;
            }
        });
        if !hit {
            e.for_each_block(|b| {
                if !hit
                    && (walk_stmts(&b.stmts, in_wrap, in_switch, depth + 1)
                        || b.value
                            .as_deref()
                            .is_some_and(|v| walk_expr(v, in_wrap, in_switch, depth + 1)))
                {
                    hit = true;
                }
            });
        }
        if !hit {
            for list in e.kind.stmt_lists() {
                if walk_stmts(list, in_wrap, in_switch, depth + 1) {
                    return true;
                }
            }
        }
        hit
    }

    walk_stmts(stmts, false, false, 0)
}

/// Whether any arm of a `Stmt::Switch` has a `break` targeting this switch outside the
/// arm's trailing position.
fn switch_needs_do_wrap(cases: &[Case], label: Option<LabelId>) -> bool {
    fn has_break_stmts(stmts: &[Stmt], label: Option<LabelId>, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return true;
        }
        stmts.iter().any(|s| has_break_stmt(s, label, depth + 1))
    }

    fn has_break_stmt(s: &Stmt, label: Option<LabelId>, depth: usize) -> bool {
        match s {
            Stmt::Break(None) => true,
            Stmt::Break(Some(l)) => label == Some(*l),
            Stmt::While { .. }
            | Stmt::DoWhile { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::ForIn { .. }
            | Stmt::Switch { .. } => {
                // Unlabeled break inside binds to the inner loop/switch, not this switch.
                label.is_some()
                    && (stmt_expr_has_break(s, label, true, depth + 1)
                        || s.child_lists()
                            .into_iter()
                            .any(|l| has_break_labeled(l, label, depth + 1)))
            }
            Stmt::Labeled { stmt, .. } => has_break_stmt(stmt, label, depth + 1),
            other => {
                stmt_expr_has_break(other, label, false, depth + 1)
                    || other
                        .child_lists()
                        .into_iter()
                        .any(|l| has_break_stmts(l, label, depth + 1))
            }
        }
    }

    fn has_break_labeled(stmts: &[Stmt], label: Option<LabelId>, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return true;
        }
        for s in stmts {
            match s {
                Stmt::Break(Some(l)) if label == Some(*l) => return true,
                Stmt::Labeled { stmt, .. } => {
                    if has_break_labeled(std::slice::from_ref(stmt), label, depth + 1) {
                        return true;
                    }
                }
                other => {
                    if stmt_expr_has_break(other, label, true, depth + 1)
                        || other
                            .child_lists()
                            .into_iter()
                            .any(|l| has_break_labeled(l, label, depth + 1))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn stmt_expr_has_break(
        s: &Stmt,
        label: Option<LabelId>,
        labeled_only: bool,
        depth: usize,
    ) -> bool {
        let mut hit = false;
        s.for_each_expr(|e| {
            if !hit && has_break_expr(e, label, labeled_only, depth + 1) {
                hit = true;
            }
        });
        hit
    }

    fn has_break_expr(e: &Expr, label: Option<LabelId>, labeled_only: bool, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return true;
        }
        match &e.kind {
            ExprKind::Lambda { .. } | ExprKind::KLambda(_) => return false,
            ExprKind::Remember { keys, .. } => {
                return keys
                    .iter()
                    .any(|k| has_break_expr(k, label, labeled_only, depth + 1));
            }
            ExprKind::Elvis { value, default } => {
                if has_break_expr(value, label, labeled_only, depth + 1) {
                    return true;
                }
                return match &**default {
                    ElvisDefault::Break(Some(l)) => label == Some(*l),
                    ElvisDefault::Expr(x)
                    | ElvisDefault::Throw(x)
                    | ElvisDefault::Return(Some(x)) => {
                        has_break_expr(x, label, labeled_only, depth + 1)
                    }
                    _ => false,
                };
            }
            _ => {}
        }
        let mut hit = false;
        e.for_each_child(|c| {
            if !hit && has_break_expr(c, label, labeled_only, depth + 1) {
                hit = true;
            }
        });
        if !hit {
            e.for_each_block(|b| {
                if !hit {
                    let stmts_hit = if labeled_only {
                        has_break_labeled(&b.stmts, label, depth + 1)
                    } else {
                        has_break_stmts(&b.stmts, label, depth + 1)
                    };
                    let val_hit = b
                        .value
                        .as_deref()
                        .is_some_and(|v| has_break_expr(v, label, labeled_only, depth + 1));
                    if stmts_hit || val_hit {
                        hit = true;
                    }
                }
            });
        }
        if !hit {
            for list in e.kind.stmt_lists() {
                let stmts_hit = if labeled_only {
                    has_break_labeled(list, label, depth + 1)
                } else {
                    has_break_stmts(list, label, depth + 1)
                };
                if stmts_hit {
                    return true;
                }
            }
        }
        hit
    }

    for c in cases {
        let slice = match c.body.last() {
            Some(Stmt::Break(None)) => c
                .body
                .get(..c.body.len().saturating_sub(1))
                .unwrap_or(&c.body),
            _ => &c.body,
        };
        if has_break_stmts(slice, label, 0) {
            return true;
        }
    }
    false
}

/// Whether `s` certainly cannot complete normally, by rules kotlinc's control-flow graph
/// agrees with: a jump, an `if` whose two arms cannot, a block that cannot, and a `try`
/// whose `finally` cannot or whose body and every `catch` cannot. Loops, `switch`,
/// labeled statements and constant conditions are never claimed (Kotlin and JLS §14.22
/// differ on constant expressions), so a statement after one of them is always printed.
pub(in crate::print) fn kt_cannot_complete(s: &Stmt, depth: usize) -> bool {
    if depth > crate::MAX_DEPTH {
        return false;
    }
    let list = |l: &[Stmt]| l.iter().any(|s| kt_cannot_complete(s, depth + 1));
    match s {
        Stmt::Return(_) | Stmt::Throw(_) | Stmt::Break(_) | Stmt::Continue(_) => true,
        Stmt::If { then, else_, .. } => !else_.is_empty() && list(then) && list(else_),
        Stmt::Nested(body) => list(body),
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            finally.as_deref().is_some_and(list)
                || (resources.is_empty() && list(body) && catches.iter().all(|c| list(&c.body)))
        }
        _ => false,
    }
}

/// Whether a switch case's body can fall through to the next case.
fn case_body_falls_through(body: &[Stmt]) -> bool {
    !matches!(
        body.last(),
        Some(Stmt::Break(_) | Stmt::Continue(_) | Stmt::Return(_) | Stmt::Throw(_))
    )
}

/// Collects the statement slices of the case groups that `cases[start..]` falls through
/// into, enforcing `docs/KOTLIN.md` §5.5's duplication limits (two statements, 48 nodes,
/// 8 copies). `None` when a limit is exceeded.
fn collect_fallthrough<'a>(
    cases: &'a [Case],
    start: usize,
    copies_used: &mut usize,
) -> Option<Vec<&'a [Stmt]>> {
    let mut slices: Vec<&'a [Stmt]> = Vec::new();
    let mut total_stmts: usize = 0;
    let mut total_nodes: usize = 0;
    for c in cases.get(start..)? {
        if !c.body.is_empty() {
            let trimmed = match c.body.last() {
                Some(Stmt::Break(None)) => c
                    .body
                    .get(..c.body.len().saturating_sub(1))
                    .unwrap_or(&c.body),
                _ => &c.body,
            };
            total_stmts = total_stmts.saturating_add(trimmed.len());
            for s in trimmed {
                total_nodes = total_nodes.saturating_add(count_stmt_nodes(s, 0));
            }
            if total_stmts > FALLTHROUGH_MAX_STMTS || total_nodes > FALLTHROUGH_MAX_NODES {
                return None;
            }
            slices.push(&c.body);
            if !case_body_falls_through(&c.body) {
                break;
            }
        }
    }
    *copies_used = copies_used.saturating_add(1);
    if *copies_used > FALLTHROUGH_MAX_COPIES {
        return None;
    }
    Some(slices)
}

fn count_stmt_nodes(s: &Stmt, depth: usize) -> usize {
    if depth > crate::MAX_DEPTH {
        return FALLTHROUGH_MAX_NODES + 1;
    }
    let mut n: usize = 1;
    s.for_each_expr(|e| n = n.saturating_add(count_expr_nodes(e, depth + 1)));
    for list in s.child_lists() {
        for x in list {
            n = n.saturating_add(count_stmt_nodes(x, depth + 1));
        }
    }
    n
}

fn count_expr_nodes(e: &Expr, depth: usize) -> usize {
    if depth > crate::MAX_DEPTH {
        return FALLTHROUGH_MAX_NODES + 1;
    }
    let mut n: usize = 1;
    e.for_each_child(|c| n = n.saturating_add(count_expr_nodes(c, depth + 1)));
    e.for_each_block(|b| {
        for s in &b.stmts {
            n = n.saturating_add(count_stmt_nodes(s, depth + 1));
        }
        if let Some(v) = &b.value {
            n = n.saturating_add(count_expr_nodes(v, depth + 1));
        }
    });
    for list in e.kind.stmt_lists() {
        for s in list {
            n = n.saturating_add(count_stmt_nodes(s, depth + 1));
        }
    }
    n
}

/// Whether `s` begins with a token (`(`, `[`, `{`, `+`, `-`) that Kotlin could parse as
/// continuing the previous statement's expression across a newline.
fn stmt_starts_continuation(s: &Stmt, p: &Printer<'_>) -> bool {
    match s {
        Stmt::Expr(e) => expr_starts_continuation(e, p),
        _ => false,
    }
}

fn expr_starts_continuation(mut e: &Expr, p: &Printer<'_>) -> bool {
    for _ in 0..crate::MAX_DEPTH {
        match &e.kind {
            ExprKind::Unary {
                op: JUnOp::Neg | JUnOp::Plus | JUnOp::PreInc | JUnOp::PreDec,
                ..
            }
            | ExprKind::Lambda { .. } => return true,
            ExprKind::Unary {
                op: JUnOp::BitNot | JUnOp::PostInc | JUnOp::PostDec,
                e: x,
            } => {
                if super::expr::kt_prec(x) < super::expr::P_POSTFIX {
                    return true;
                }
                e = x;
            }
            ExprKind::Lit(Literal::Byte(b)) => return *b < 0,
            ExprKind::Lit(Literal::Short(s)) => return *s < 0,
            ExprKind::Lit(Literal::Int(n)) => return *n < 0 && *n != i32::MIN,
            ExprKind::Lit(Literal::Long(n)) => return *n < 0 && *n != i64::MIN,
            ExprKind::Lit(Literal::Float(bits)) => {
                let v = f32::from_bits(*bits);
                return v.is_sign_negative() && !v.is_nan() && !v.is_infinite();
            }
            ExprKind::Lit(Literal::Double(bits)) => {
                let v = f64::from_bits(*bits);
                return v.is_sign_negative() && !v.is_nan() && !v.is_infinite();
            }
            ExprKind::KLambda(l) => return l.sam_ctor.is_none() && !l.composable,
            ExprKind::Binary { op, l: lhs, .. } => {
                if super::expr::kt_prec(lhs) < super::expr::kt_bin_prec(*op) {
                    return true;
                }
                e = lhs;
            }
            ExprKind::Assign { target, .. } => {
                e = target;
            }
            ExprKind::Call {
                recv, target, kind, ..
            } => {
                if *kind != dexrs_ir::InvokeKind::Static {
                    if let dexrs_ir::InvokeTarget::Method(m) = target {
                        if super::mapped_builtin(p.symbols, p.env, *m)
                            .is_some_and(|b| matches!(b.form, super::BuiltinForm::JavaReceiver(_)))
                        {
                            return true;
                        }
                    }
                }
                let Some(r) = recv.as_deref() else {
                    return false;
                };
                if super::expr::kt_prec(r) < super::expr::P_POSTFIX {
                    return true;
                }
                e = r;
            }
            ExprKind::KCall(k) => {
                if k.kind != dexrs_ir::InvokeKind::Static
                    && super::mapped_builtin(p.symbols, p.env, k.target)
                        .is_some_and(|b| matches!(b.form, super::BuiltinForm::JavaReceiver(_)))
                {
                    return true;
                }
                let Some(r) = k.recv.as_ref() else {
                    return false;
                };
                if super::expr::kt_prec(r) < super::expr::P_POSTFIX {
                    return true;
                }
                e = r;
            }
            ExprKind::ExternCall { recv: Some(r), .. }
            | ExprKind::SynthCall { recv: Some(r), .. }
            | ExprKind::Field { obj: Some(r), .. }
            | ExprKind::PropertyRead { recv: Some(r), .. }
            | ExprKind::New { outer: Some(r), .. }
            | ExprKind::SafeCall { recv: r, .. }
            | ExprKind::ArrayIndex { arr: r, .. }
            | ExprKind::ArrayLength(r)
            | ExprKind::NotNull(r) => {
                if super::expr::kt_prec(r) < super::expr::P_POSTFIX {
                    return true;
                }
                e = r;
            }
            ExprKind::Cast { ty, e: inner } => {
                let need = if ty.is_primitive() {
                    super::expr::kt_prec(inner) < super::expr::P_POSTFIX
                } else {
                    super::expr::kt_prec(inner) < super::expr::P_AS
                };
                if need {
                    return true;
                }
                e = inner;
            }
            ExprKind::SafeCast { e: inner, .. } => {
                if super::expr::kt_prec(inner) < super::expr::P_AS {
                    return true;
                }
                e = inner;
            }
            ExprKind::InstanceOf { e: inner, .. } | ExprKind::In { e: inner, .. } => {
                if super::expr::kt_prec(inner) < super::expr::P_NAMED {
                    return true;
                }
                e = inner;
            }
            ExprKind::Elvis { value, .. } => {
                if super::expr::kt_prec(value) < super::expr::P_ELVIS + 1 {
                    return true;
                }
                e = value;
            }
            ExprKind::Range { from, kind, .. } => {
                let min_p = if *kind == crate::kotlin::RangeKind::DownTo {
                    super::expr::P_INFIX + 1
                } else {
                    super::expr::P_RANGE
                };
                if super::expr::kt_prec(from) < min_p {
                    return true;
                }
                e = from;
            }
            _ => return false,
        }
    }
    true
}

/// Whether `stmts` (a lambda body) contains a `Return` statement or `ElvisDefault::Return`
/// belonging to this lambda (not inside a nested lambda).
pub(super) fn lambda_has_return(stmts: &[Stmt], value: Option<&Expr>) -> bool {
    fn walk_stmts(stmts: &[Stmt], depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return false;
        }
        stmts.iter().any(|s| walk_stmt(s, depth + 1))
    }

    fn walk_stmt(s: &Stmt, depth: usize) -> bool {
        if matches!(s, Stmt::Return(_)) {
            return true;
        }
        let mut hit = false;
        s.for_each_expr(|e| {
            if !hit && walk_expr(e, depth + 1) {
                hit = true;
            }
        });
        hit || s
            .child_lists()
            .into_iter()
            .any(|l| walk_stmts(l, depth + 1))
    }

    fn walk_expr(e: &Expr, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return false;
        }
        match &e.kind {
            ExprKind::Lambda { .. } | ExprKind::KLambda(_) => return false,
            ExprKind::Remember { keys, .. } => {
                return keys.iter().any(|k| walk_expr(k, depth + 1));
            }
            ExprKind::Elvis { value, default } => {
                if walk_expr(value, depth + 1) {
                    return true;
                }
                return match &**default {
                    ElvisDefault::Return(_) => true,
                    ElvisDefault::Expr(x) | ElvisDefault::Throw(x) => walk_expr(x, depth + 1),
                    _ => false,
                };
            }
            _ => {}
        }
        let mut hit = false;
        e.for_each_child(|c| {
            if !hit && walk_expr(c, depth + 1) {
                hit = true;
            }
        });
        if !hit {
            e.for_each_block(|b| {
                if !hit
                    && (walk_stmts(&b.stmts, depth + 1)
                        || b.value.as_deref().is_some_and(|v| walk_expr(v, depth + 1)))
                {
                    hit = true;
                }
            });
        }
        if !hit {
            for list in e.kind.stmt_lists() {
                if walk_stmts(list, depth + 1) {
                    return true;
                }
            }
        }
        hit
    }

    walk_stmts(stmts, 0) || value.is_some_and(|v| walk_expr(v, 0))
}

/// Helper for `LambdaBody` return check.
pub(super) fn java_lambda_has_return(body: &LambdaBody) -> bool {
    match body {
        LambdaBody::Expr(e) => lambda_has_return(&[], Some(e)),
        LambdaBody::Block(stmts) => lambda_has_return(stmts, None),
    }
}
