//! Declarations: the unit, classes, fields, methods, annotations.

use dexrs_model::{AccessFlags, ClassId, MethodId};

use super::flow::ConstLocals;
use super::names::{NameInputs, name_locals};
use super::types::TyMode;
use super::{CodeFrame, Frame, Printer};
use crate::expr::{Expr, LocalId};
use crate::literal::Literal;
use crate::nav::{NavKind, NavTarget};
use crate::source_map::SpanId;
use crate::stmt::Body;
use crate::stmt::LocalDecl;
use crate::ty::JType;
use crate::unit::{
    ClassAst, FieldAst, JAnnotation, JClassKind, JElementValue, JEnumConstantRef, JParam,
    JRecordComponent, JTypeParam, MemberAst, MemberKey, MethodAst, MethodKind, SynthMethodAst,
    Tier,
};

/// Where a class declaration prints.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Placement {
    /// The unit's top-level class.
    Top,
    /// A member of a class of this kind.
    Member(JClassKind),
    /// A local class declaration statement.
    Local,
}

impl<'a> Printer<'a> {
    /// Prints the whole unit.
    pub(super) fn unit(&mut self) {
        self.header();
        if let Some(top) = self.classes.get(&self.unit.top).copied() {
            if top.hidden.is_none() {
                self.class_decl(top, Placement::Top);
            }
        }
    }

    /// Prints a class declaration with its body.
    pub(super) fn class_decl(&mut self, c: &'a ClassAst, place: Placement) {
        if !self.printing.insert(c.id) {
            self.comment_lines("dex-rs: class printed inside itself");
            return;
        }
        let Some(saved) = self.enter_class(c.id) else {
            self.printing.remove(&c.id);
            // In a class body javac reads this as a method without a return type, in a
            // block as a call it cannot resolve: rejected either way.
            self.out
                .w("/* dex-rs: class nesting too deep */ dexrs$tooDeep();");
            self.out.nl();
            return;
        };
        let start = self.out.start();
        self.emit_class_user_comment(c.id);
        for text in &c.comments {
            self.comment_lines(text);
        }
        if let Some(orig) = self
            .aliases
            .class(c.ty)
            .and_then(|a| a.renamed_from.as_deref())
        {
            self.comment_lines(&format!("renamed from: {orig}"));
        }
        if c.access.is_synthetic() {
            self.comment_lines("synthetic");
        }
        for a in &c.annotations {
            self.annotation(a);
            self.out.nl();
        }
        self.class_modifiers(c, place);
        self.out.w(match c.kind {
            JClassKind::Class => "class ",
            JClassKind::Interface => "interface ",
            JClassKind::Annotation => "@interface ",
            JClassKind::Enum => "enum ",
            JClassKind::Record => "record ",
        });
        let simple = self.simple_name(c.ty);
        self.ident_nav(&simple, NavKind::DeclClass, NavTarget::Class(c.id));
        // The header lies outside the class body, where the class's own member types are
        // not in scope (JLS §6.3): its frame is pushed for the body only, so that a member
        // type named in the header prints `Self.Inner`.
        self.type_params(&c.type_params);
        if c.kind == JClassKind::Record {
            self.record_header(c);
        }
        match c.kind {
            JClassKind::Class => {
                if let Some(s) = &c.superclass {
                    if !self.is_java_lang(Some(s), "Object") {
                        self.out.w(" extends ");
                        self.ty(s, TyMode::Decl);
                    }
                }
                self.type_list(" implements ", &c.interfaces);
            }
            JClassKind::Interface => self.type_list(" extends ", &c.interfaces),
            JClassKind::Enum | JClassKind::Record => {
                self.type_list(" implements ", &c.interfaces);
            }
            JClassKind::Annotation => {}
        }
        self.type_list(" permits ", &c.permits);
        self.out.w(" ");
        self.frames.push(Frame::Class(c));
        self.class_body(c, false);
        self.frames.pop();
        self.out.span(start, SpanId::Class(c.id));
        self.out.nl();
        self.leave_class(saved);
        self.printing.remove(&c.id);
    }

    fn type_list(&mut self, keyword: &str, types: &[JType]) {
        if types.is_empty() {
            return;
        }
        self.out.w(keyword);
        for (i, t) in types.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.ty(t, TyMode::Decl);
        }
    }

    fn record_header(&mut self, c: &'a ClassAst) {
        self.out.w("(");
        for (i, comp) in c.record_components.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            for a in &comp.annotations {
                self.annotation(a);
                self.out.w(" ");
            }
            match (&comp.ty, comp.varargs) {
                (JType::Array(elem), true) => {
                    self.ty(elem, TyMode::Decl);
                    self.out.w("...");
                }
                (t, _) => self.ty(t, TyMode::Decl),
            }
            self.out.w(" ");
            let name = self.aliases.field_name(self.symbols, comp.field);
            self.ident_nav(name, NavKind::DeclField, NavTarget::Field(comp.field));
        }
        self.out.w(")");
    }

    /// Prints `{ members }` of a class, or of an anonymous class or enum constant body
    /// (`anonymous`), which has no enum constants of its own.
    pub(super) fn class_body(&mut self, c: &'a ClassAst, anonymous: bool) {
        self.out.w("{");
        self.out.nl();
        self.out.indent += 1;
        let mut first = true;
        if c.kind == JClassKind::Enum && !anonymous {
            let n = c.enum_constant_count();
            for (i, k) in c.enum_constants_in_order().enumerate() {
                self.enum_constant(k);
                if i + 1 < n {
                    self.out.w(",");
                    self.out.nl();
                }
            }
            let has_members = c.members.iter().any(|m| self.member_visible_decl(m));
            if n > 0 {
                if has_members {
                    self.out.w(";");
                }
                self.out.nl();
                first = false;
            } else if has_members {
                self.out.w(";");
                self.out.nl();
                first = false;
            }
        }
        for m in &c.members {
            if !self.member_visible_decl(m) {
                continue;
            }
            if !first {
                self.out.nl();
            }
            first = false;
            match m {
                MemberAst::Field(f) => self.field_decl(c, f),
                MemberAst::Method(x) => self.method_decl(c, x),
                MemberAst::Synth(x) => self.synth_method_decl(c, x),
                MemberAst::Class(id) => {
                    if let Some(inner) = self.classes.get(id).copied() {
                        self.class_decl(inner, Placement::Member(c.kind));
                    }
                }
            }
        }
        self.out.indent -= 1;
        self.out.w("}");
    }

    pub(super) fn member_visible_decl(&self, m: &MemberAst) -> bool {
        match m {
            MemberAst::Field(f) => f.hidden.is_none(),
            MemberAst::Method(x) => x.hidden.is_none(),
            MemberAst::Synth(_) => true,
            MemberAst::Class(id) => self.classes.get(id).is_some_and(|c| c.hidden.is_none()),
        }
    }

    fn class_modifiers(&mut self, c: &ClassAst, place: Placement) {
        let a = c.access;
        let in_interface = matches!(place, Placement::Member(k) if k.is_interface());
        if !matches!(place, Placement::Local) && !in_interface {
            self.access_modifier(a, matches!(place, Placement::Member(_)));
        }
        let plain = c.kind == JClassKind::Class;
        if plain && a.is_abstract() {
            self.out.w("abstract ");
        }
        if plain && a.is_static() && matches!(place, Placement::Member(_)) && !in_interface {
            self.out.w("static ");
        }
        if plain && a.is_final() {
            self.out.w("final ");
        }
        if !c.permits.is_empty() && matches!(c.kind, JClassKind::Class | JClassKind::Interface) {
            self.out.w("sealed ");
        } else if c.non_sealed {
            self.out.w("non-sealed ");
        }
        if a.is_strict() {
            self.out.w("strictfp ");
        }
    }

    /// `public`, `protected` or `private` (the last two only where `member` allows).
    fn access_modifier(&mut self, a: AccessFlags, member: bool) {
        if a.is_public() {
            self.out.w("public ");
        } else if member && a.is_protected() {
            self.out.w("protected ");
        } else if member && a.is_private() {
            self.out.w("private ");
        }
    }

    fn type_params(&mut self, tps: &[JTypeParam]) {
        if tps.is_empty() {
            return;
        }
        self.out.w("<");
        for (i, tp) in tps.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.ident(&tp.name);
            for (j, b) in tp.bounds.iter().enumerate() {
                self.out.w(if j == 0 { " extends " } else { " & " });
                self.ty(b, TyMode::Decl);
            }
        }
        self.out.w(">");
    }

    /// Pushes a code frame for code with table `locals`, naming its locals.
    #[allow(
        clippy::too_many_arguments,
        reason = "the code frame's inputs, shared by methods, initialisers and enum constants"
    )]
    pub(super) fn push_code(
        &mut self,
        method: Option<MethodId>,
        locals: &'a [LocalDecl],
        params: &[LocalId],
        stmts: &'a [crate::stmt::Stmt],
        exprs: &[&Expr],
        init_ctx: bool,
        fixed: &[(LocalId, Box<str>)],
    ) {
        let class = self.current_class().map(|c| c.ty);
        let names = {
            let inputs = NameInputs {
                symbols: self.symbols,
                aliases: self.aliases,
                avoid: &self.avoid,
                class,
                enclosing: self.enclosing_names(),
                fixed,
                limit: self.remaining_depth(),
                number_duplicates: self.number_duplicates,
                kotlin: false,
                in_accessor: false,
                field_props: None,
            };
            name_locals(&inputs, locals, params, stmts, exprs)
        };
        let local_nav = if self.out.local_nav_enabled() {
            let indexed: Vec<(LocalId, u16)> = params
                .iter()
                .enumerate()
                .filter_map(|(i, &id)| u16::try_from(i).ok().map(|k| (id, k)))
                .collect();
            self.build_local_nav_meta(method, locals, &indexed, stmts, &[], exprs)
        } else {
            None
        };
        self.frames.push(Frame::Code(CodeFrame {
            is_static: self.member_is_static(),
            names,
            locals,
            init_ctx,
            consts: ConstLocals::default(),
            method,
            local_nav,
        }));
    }

    fn field_decl(&mut self, _c: &'a ClassAst, f: &'a FieldAst) {
        let outer_member = self.member.replace(MemberKey::Field(f.id));
        let start = self.out.start();
        self.emit_field_user_comment(f.id);
        for text in &f.comments {
            self.comment_lines(text);
        }
        if let Some(orig) = self
            .aliases
            .field(f.id)
            .and_then(|a| a.renamed_from.as_deref())
        {
            self.comment_lines(&format!("renamed from: {orig}"));
        }
        if f.access.is_synthetic() {
            self.comment_lines("synthetic");
        }
        for a in &f.annotations {
            self.annotation(a);
            self.out.nl();
        }
        let in_interface = self.current_class().is_some_and(|c| c.kind.is_interface());
        let a = f.access;
        if !in_interface {
            self.access_modifier(a, true);
            if a.is_static() {
                self.out.w("static ");
            }
            if a.is_final() {
                self.out.w("final ");
            }
            if a.is_transient() {
                self.out.w("transient ");
            }
            if a.is_volatile() {
                self.out.w("volatile ");
            }
        }
        self.ty(&f.ty, TyMode::Decl);
        self.out.w(" ");
        let name = self.aliases.field_name(self.symbols, f.id);
        self.ident_nav(name, NavKind::DeclField, NavTarget::Field(f.id));
        if let Some(init) = &f.init {
            self.push_code(None, &f.locals, &[], &[], &[init], true, &[]);
            self.out.w(" = ");
            self.initializer(init);
            self.frames.pop();
        }
        self.out.w(";");
        self.out.span(start, SpanId::Field(f.id));
        self.out.nl();
        self.member = outer_member;
    }

    /// Prints one enum constant. A constant named by its field prints under the field's
    /// name, its declaration spanning the field; a constant no field names prints under its
    /// own name with no declaration span (there is no id to give it), so what is printed for
    /// it outside its arguments' expressions attributes to the enum, as does a nesting
    /// marker in its arguments.
    fn enum_constant(&mut self, k: JEnumConstantRef<'a>) {
        let field = k.field();
        let outer_member = match field {
            Some(f) => self.member.replace(MemberKey::Field(f)),
            None => self.member,
        };
        let start = self.out.start();
        if let Some(f) = field {
            self.emit_field_user_comment(f);
        }
        for text in k.comments() {
            self.comment_lines(text);
        }
        for a in k.annotations() {
            self.annotation(a);
            self.out.nl();
        }
        match k {
            JEnumConstantRef::Field(x) => {
                let name = self.aliases.field_name(self.symbols, x.field);
                self.ident_nav(name, NavKind::DeclField, NavTarget::Field(x.field));
            }
            JEnumConstantRef::Named(x) => self.ident(&x.name),
        }
        let args = k.args();
        if !args.is_empty() {
            let exprs: Vec<&Expr> = args.iter().collect();
            self.push_code(None, k.locals(), &[], &[], &exprs, true, &[]);
            self.args(args);
            self.frames.pop();
        }
        if let Some(body) = k.body().and_then(|id| self.classes.get(&id).copied()) {
            self.out.w(" ");
            self.anonymous_body(body);
        }
        if let Some(f) = field {
            self.out.span(start, SpanId::Field(f));
        }
        self.member = outer_member;
    }

    /// Prints the body of an anonymous class (at a creation site or an enum constant).
    pub(super) fn anonymous_body(&mut self, c: &'a ClassAst) {
        if !self.printing.insert(c.id) {
            self.out.w("{ /* dex-rs: class printed inside itself */ }");
            return;
        }
        let Some(saved) = self.enter_class(c.id) else {
            self.printing.remove(&c.id);
            self.out
                .w("{ /* dex-rs: class nesting too deep */ dexrs$tooDeep(); }");
            return;
        };
        let start = self.out.start();
        self.frames.push(Frame::Class(c));
        self.class_body(c, true);
        self.frames.pop();
        self.out.span(start, SpanId::Class(c.id));
        self.leave_class(saved);
        self.printing.remove(&c.id);
    }

    fn method_decl(&mut self, c: &'a ClassAst, m: &'a MethodAst) {
        let outer_member = self.member.replace(MemberKey::Method(m.id));
        let start = self.out.start();
        self.emit_method_user_comment(m.id);
        self.notes(&m.notes);
        for text in &m.comments {
            self.comment_lines(text);
        }
        if m.tier != Tier::Expression && !m.hollowed {
            self.comment_lines(&format!("dex-rs: {}", m.tier));
        }
        if let Some(orig) = self
            .aliases
            .method(m.id)
            .and_then(|a| a.renamed_from.as_deref())
        {
            self.comment_lines(&format!("renamed from: {orig}"));
        }
        if m.access.is_bridge() {
            self.comment_lines("bridge");
        }
        if m.access.is_synthetic() {
            self.comment_lines("synthetic");
        }
        let params: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
        // A canonical constructor's parameters carry the components' names (JLS §8.10.4),
        // the implicit ones of a compact constructor included.
        let fixed: Vec<(LocalId, Box<str>)> = if c.is_canonical_constructor(m) {
            m.params
                .iter()
                .zip(&c.record_components)
                .map(|(p, comp)| {
                    let name = self.aliases.field_name(self.symbols, comp.field);
                    (p.local, name.into())
                })
                .collect()
        } else {
            Vec::new()
        };
        let compact = m.compact && c.can_be_compact(m);
        self.push_code(
            Some(m.id),
            &m.body.locals,
            &params,
            &m.body.stmts,
            &[],
            m.kind == MethodKind::StaticInit,
            &fixed,
        );
        if m.kind == MethodKind::StaticInit {
            self.out.w("static ");
            self.method_body_block(m.id, &m.body.stmts);
        } else {
            for a in &m.annotations {
                self.annotation(a);
                self.out.nl();
            }
            self.method_modifiers(c, m);
            if !m.type_params.is_empty() {
                self.type_params(&m.type_params);
                self.out.w(" ");
            }
            if m.kind == MethodKind::Constructor {
                let simple = self.simple_name(c.ty);
                self.ident_nav(&simple, NavKind::DeclMethod, NavTarget::Method(m.id));
            } else {
                self.ty(&m.ret, TyMode::Decl);
                self.out.w(" ");
                let name = self.aliases.method_name(self.symbols, m.id);
                self.ident_nav(name, NavKind::DeclMethod, NavTarget::Method(m.id));
            }
            // A compact constructor declares its parameters implicitly, from the record
            // header, and has no `throws` clause (`can_be_compact`).
            if !compact {
                self.params(c, m);
            }
            if !m.throws.is_empty() {
                self.out.w(" throws ");
                for (i, t) in m.throws.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    self.ty(t, TyMode::Decl);
                }
            }
            if let Some(d) = &m.default_value {
                self.out.w(" default ");
                self.element_value(d);
            }
            if m.has_no_body() {
                self.out.w(";");
            } else {
                self.out.w(" ");
                self.method_body_block(m.id, &m.body.stmts);
            }
        }
        self.frames.pop();
        self.out.span(start, SpanId::Method(m.id));
        self.out.nl();
        self.member = outer_member;
    }

    fn method_modifiers(&mut self, c: &ClassAst, m: &MethodAst) {
        let a = m.access;
        let in_interface = c.kind.is_interface();
        if in_interface {
            if a.is_private() {
                self.out.w("private ");
            }
            if a.is_static() {
                self.out.w("static ");
            } else if !a.is_abstract() && !a.is_private() && m.kind == MethodKind::Instance {
                self.out.w("default ");
            }
        } else {
            let enum_ctor = c.kind == JClassKind::Enum && m.kind == MethodKind::Constructor;
            if !enum_ctor || a.is_private() {
                self.access_modifier(a, true);
            }
            if a.is_abstract() {
                self.out.w("abstract ");
            }
            if a.is_static() && m.kind != MethodKind::Constructor {
                self.out.w("static ");
            }
            if a.is_final() && m.kind != MethodKind::Constructor {
                self.out.w("final ");
            }
        }
        if a.is_declared_synchronized() || (a.is_synchronized() && a.is_native()) {
            self.out.w("synchronized ");
        }
        if a.is_native() {
            self.out.w("native ");
        }
        if a.is_strict() {
            self.out.w("strictfp ");
        }
    }

    /// Writes the parameter list of method `m` of class `c`. A record's canonical
    /// constructor declares each parameter with its component's type, type arguments and
    /// variable arity included, as Java requires (JLS §8.10.4.1); its locals may differ in
    /// type arguments ([`ClassAst::is_canonical_constructor`] compares erasures), for
    /// instance when the constructor lost its `Signature` and the field kept its own.
    fn params(&mut self, c: &'a ClassAst, m: &'a MethodAst) {
        let components = c
            .is_canonical_constructor(m)
            .then_some(c.record_components.as_slice());
        self.param_list(&m.params, &m.body, m.access.is_varargs(), components, 0);
    }

    /// Writes `(T a, U... b)` for `params`, whose types and `final` come from `body`'s
    /// local table, or, given `components`, the types and variable arity from those.
    fn param_list(
        &mut self,
        params: &'a [JParam],
        body: &'a Body,
        varargs: bool,
        components: Option<&'a [JRecordComponent]>,
        markers: u8,
    ) {
        self.out.w("(");
        for i in 0..markers {
            if i > 0 {
                self.out.w(", ");
            }
            self.out.w(&format!("java.lang.Void dexrs$marker{i}"));
        }
        let n = params.len();
        for (i, p) in params.iter().enumerate() {
            if i > 0 || markers > 0 {
                self.out.w(", ");
            }
            for a in &p.annotations {
                self.annotation(a);
                self.out.w(" ");
            }
            let decl = body.local(p.local);
            if decl.is_some_and(|d| d.is_final) {
                self.out.w("final ");
            }
            let (ty, var) = match components.and_then(|cs| cs.get(i)) {
                Some(comp) => (&comp.ty, comp.varargs),
                None => (decl.map_or(&JType::Null, |d| &d.ty), varargs && i + 1 == n),
            };
            match ty {
                JType::Array(elem) if var => {
                    self.ty(elem, TyMode::Decl);
                    self.out.w("...");
                }
                t => self.ty(t, TyMode::Decl),
            }
            self.out.w(" ");
            self.local_name_decl(p.local);
        }
        self.out.w(")");
    }

    /// The marker parameters synthesised constructor `m` of class `c` leads with: those of the
    /// superclass constructor its `super(..)` calls
    /// ([`AliasTable::ctor_markers`](crate::AliasTable::ctor_markers)); zero for a method.
    pub(super) fn synth_ctor_markers(&self, c: &ClassAst, m: &SynthMethodAst) -> u8 {
        match m.body.stmts.first() {
            Some(crate::Stmt::CtorCall { ctor, .. }) if m.constructor => {
                self.ctor_markers(Some(c.ty), *ctor)
            }
            _ => 0,
        }
    }

    /// Prints a method a pass synthesised: like any method, under its own name, its span
    /// carrying the id of the member that caused it. A synthesised constructor prints as a
    /// constructor of `c`, its access modifier alone and the class's simple name, and its
    /// range is marked synthesised in the source map.
    fn synth_method_decl(&mut self, c: &'a ClassAst, m: &'a SynthMethodAst) {
        let outer_member = self.member.replace(m.cause);
        let start = self.out.start();
        for text in &m.comments {
            self.comment_lines(text);
        }
        let params: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
        self.push_code(
            None,
            &m.body.locals,
            &params,
            &m.body.stmts,
            &[],
            false,
            &[],
        );
        let a = m.access;
        if m.constructor {
            self.access_modifier(a, true);
        } else if c.kind.is_interface() {
            if a.is_private() {
                self.out.w("private ");
            }
            if a.is_static() {
                self.out.w("static ");
            } else if !a.is_private() {
                self.out.w("default ");
            }
        } else {
            self.access_modifier(a, true);
            if a.is_static() {
                self.out.w("static ");
            }
            if a.is_final() {
                self.out.w("final ");
            }
        }
        if !m.type_params.is_empty() {
            self.type_params(&m.type_params);
            self.out.w(" ");
        }
        if m.constructor {
            let simple = self.simple_name(c.ty);
            self.ident(&simple);
        } else {
            self.ty(&m.ret, TyMode::Decl);
            self.out.w(" ");
            self.ident(&m.name);
        }
        let markers = self.synth_ctor_markers(c, m);
        self.param_list(&m.params, &m.body, a.is_varargs(), None, markers);
        if !m.throws.is_empty() {
            self.out.w(" throws ");
            for (i, t) in m.throws.iter().enumerate() {
                if i > 0 {
                    self.out.w(", ");
                }
                self.ty(t, TyMode::Decl);
            }
        }
        self.out.w(" ");
        self.body_block(&m.body.stmts);
        self.frames.pop();
        let id = match m.cause {
            MemberKey::Class(x) => SpanId::Class(x),
            MemberKey::Field(x) => SpanId::Field(x),
            MemberKey::Method(x) => SpanId::Method(x),
        };
        self.out.span(start, id);
        if m.constructor {
            self.out.mark_synthesised(start, id);
        }
        self.out.nl();
        self.member = outer_member;
    }

    /// Writes an annotation (no line break).
    pub(super) fn annotation(&mut self, a: &JAnnotation) {
        self.out.w("@");
        self.class_ref(a.ty, false);
        match a.elements.as_slice() {
            [] => {}
            [e] if &*e.name == "value"
                && e.method.is_none_or(|m| self.aliases.method(m).is_none()) =>
            {
                self.out.w("(");
                self.element_value(&e.value);
                self.out.w(")");
            }
            elems => {
                self.out.w("(");
                for (i, e) in elems.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    let name = match e.method.and_then(|m| self.aliases.method(m)) {
                        Some(alias) => alias.name.to_string(),
                        None => e.name.to_string(),
                    };
                    if let Some(m) = e.method {
                        self.ident_nav(&name, NavKind::Call, NavTarget::Method(m));
                    } else {
                        self.ident(&name);
                    }
                    self.out.w(" = ");
                    self.element_value(&e.value);
                }
                self.out.w(")");
            }
        }
    }

    fn element_value(&mut self, v: &JElementValue) {
        if !self.enter() {
            self.out.w("/* dex-rs: nesting too deep */ dexrs$tooDeep");
            return;
        }
        match v {
            JElementValue::Lit(l) => self.literal(l),
            JElementValue::Class(t) => {
                self.ty_nav(t, TyMode::Raw, NavKind::ClassLit);
                self.out.w(".class");
            }
            JElementValue::Enum(f) => {
                if let Some(sym) = self.symbols.get_field(*f) {
                    self.class_ref(sym.class, true);
                    self.out.w(".");
                }
                let name = self.aliases.field_name(self.symbols, *f);
                self.ident_nav(name, NavKind::FieldRead, NavTarget::Field(*f));
            }
            JElementValue::Annotation(a) => self.annotation(a),
            JElementValue::Array(items) => {
                self.out.w("{");
                for (i, x) in items.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    self.element_value(x);
                }
                self.out.w("}");
            }
            JElementValue::Raw(text) => {
                self.comment_inline(text);
                self.out.w("dexrs$raw");
            }
        }
        self.leave();
    }

    /// Writes the name of local `id` at a use site in the innermost code.
    pub(super) fn local_name(&mut self, id: LocalId) {
        self.local_name_with(id, false);
    }

    /// Writes the name of local `id` at a declaration site in the innermost code.
    pub(super) fn local_name_decl(&mut self, id: LocalId) {
        self.local_name_with(id, true);
    }

    fn local_name_with(&mut self, id: LocalId, is_decl: bool) {
        let name = self.code().map_or_else(
            || "local$unknown".to_owned(),
            |c| c.names.name(id).to_owned(),
        );
        if self.out.local_nav_enabled() {
            let start = self.out.start();
            self.ident(&name);
            let end = self.out.pos();
            self.record_local_nav(id, start, end, is_decl);
        } else {
            self.ident(&name);
        }
    }

    /// The declaration of local `id` in the innermost code.
    pub(super) fn local_decl(&self, id: LocalId) -> Option<&'a LocalDecl> {
        self.code().and_then(|c| c.locals.get(id.index()))
    }

    /// Writes a literal, naming `java.lang` classes as the unit allows.
    pub(super) fn literal(&mut self, l: &Literal) {
        self.literal_in(l, crate::literal::LitCtx::Plain);
    }

    /// Writes a literal printed in context `ctx`: its tidy form there when the tidy switch
    /// is on ([`PrintOptions::tidy`](crate::PrintOptions::tidy)), else its plain form.
    pub(super) fn literal_in(&mut self, l: &Literal, ctx: crate::literal::LitCtx) {
        if let Literal::Int(v) = l {
            if !matches!(
                ctx,
                crate::literal::LitCtx::ByteElem | crate::literal::LitCtx::ByteCast
            ) {
                let id = *v as u32;
                if let Some(label) = self.resources.and_then(|r| r.get(id)) {
                    self.out.w(&format!("0x{id:08x} /* {label} */"));
                    return;
                }
            }
        }
        let form = if self.tidy {
            l.tidy_form(ctx)
        } else {
            l.form()
        };
        match form {
            crate::literal::LitForm::Text(t) => self.out.w(&t),
            crate::literal::LitForm::Cast(p, t) => {
                self.out.w("(");
                self.out.w(p);
                self.out.w(") ");
                self.out.w(&t);
            }
            crate::literal::LitForm::Named { neg, class, field } => {
                if neg {
                    self.out.w("-");
                }
                self.top_level("java.lang", class, true);
                self.out.w(".");
                self.out.w(field);
            }
        }
    }

    /// The class `id` of the unit.
    pub(super) fn class_of(&self, id: ClassId) -> Option<&'a ClassAst> {
        self.classes.get(&id).copied()
    }
}
