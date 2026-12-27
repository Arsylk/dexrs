//! Kotlin declarations (`docs/KOTLIN.md` §5.2): the unit, classes from their metadata
//! declaration or in their JVM-faithful form, properties, functions, constructors and
//! annotations.

use dexrs_model::{AccessFlags, MethodId};

use super::statics::{LateInit, StaticHome, has_return, is_leftover_static};
use super::types::KtNull;
use crate::expr::{Expr, LocalId};
use crate::kotlin::{
    FacadeKind, JvmAnnotation, KClassKind, KFlags, KInit, KModifiers, KParam, KTypeParam,
    KVariance, KVisibility, KotlinClassDecl, KotlinFunDecl, Modality, PropertyAst,
};
use crate::nav::{NavKind, NavTarget};
use crate::print::flow::ConstLocals;
use crate::print::names::{NameInputs, name_locals, name_locals_with_blocks};
use crate::print::out::OutCheckpoint;
use crate::print::{CodeFrame, Frame, PrimaryCtorComments, Printer};
use crate::source_map::SpanId;
use crate::stmt::{CtorKind, LocalDecl, Stmt};
use crate::ty::JType;
use crate::unit::{
    ClassAst, FieldAst, JAnnotation, JClassKind, JElementValue, JEnumConstantRef, JParam,
    JTypeParam, MemberAst, MemberKey, MethodAst, MethodKind, SynthMethodAst, Tier,
};

/// The descriptor of `kotlin.Metadata`, which kotlinc writes itself: never printed.
const METADATA: &str = "Lkotlin/Metadata;";

/// Where a Kotlin class declaration prints.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::print) enum KtPlace {
    /// The unit's top-level class.
    Top,
    /// A member of a class.
    Member,
    /// A local class declaration statement.
    Local,
}

/// What kind of container a member prints in, for the JVM-faithful rules.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Container {
    /// A class or interface: its static members print in its companion ([`super::statics`]),
    /// and one that cannot has no Kotlin form.
    Class,
    /// The companion object holding a class's leftover static members.
    Statics,
    /// An `object` or `companion object`: static members are its own.
    Object,
    /// A file facade: static members are top-level declarations.
    Facade,
}

impl<'a> Printer<'a> {
    /// Prints the whole unit (the header is [`KotlinOutput`](super::KotlinOutput)'s).
    pub(in crate::print) fn kt_unit(&mut self) {
        let Some(top) = self.classes.get(&self.unit.top).copied() else {
            return;
        };
        if top.hidden.is_some() {
            return;
        }
        self.kt_collect_static_owners();
        if self.kt_unit_facts().is_some_and(|k| k.facade.is_some()) {
            self.kt_facade(top);
        } else {
            self.kt_class_decl(top, KtPlace::Top);
        }
    }

    /// The `@file:` annotations of the unit (`docs/KOTLIN.md` §1.3).
    pub(in crate::print) fn kt_file_annotations(&self) -> Vec<String> {
        let Some(f) = self.kt_unit_facts().and_then(|k| k.facade.as_ref()) else {
            return Vec::new();
        };
        let quote = super::expr::kt_quote_str;
        match &f.kind {
            FacadeKind::File => f
                .jvm_name
                .as_deref()
                .map(|n| vec![format!("@file:JvmName({})", quote(n))])
                .unwrap_or_default(),
            FacadeKind::MultifilePart { facade } => vec![
                format!("@file:JvmName({})", quote(facade)),
                "@file:JvmMultifileClass".to_owned(),
            ],
        }
    }

    /// The path of the unit's own `.kt` file.
    pub(in crate::print) fn kt_path(&self) -> String {
        let simple = self.classes.get(&self.unit.top).map_or_else(
            || "Unit".to_owned(),
            |c| {
                self.aliases
                    .class_name(self.symbols, c.ty)
                    .simple
                    .into_owned()
            },
        );
        let facade = self.kt_unit_facts().is_some_and(|k| k.facade.is_some());
        let stem = if facade {
            simple
                .strip_suffix("Kt")
                .filter(|s| !s.is_empty())
                .unwrap_or(&simple)
                .to_owned()
        } else {
            simple
        };
        let stem = super::super::sanitize_ident(&stem);
        if self.pkg.is_empty() {
            format!("{stem}.kt")
        } else {
            let dirs: Vec<String> = self
                .pkg
                .split('.')
                .map(super::super::sanitize_ident)
                .collect();
            format!("{}/{stem}.kt", dirs.join("/"))
        }
    }

    /// Prints a facade's members as top-level declarations.
    fn kt_facade(&mut self, c: &'a ClassAst) {
        if !self.printing.insert(c.id) {
            return;
        }
        let Some(saved) = self.enter_class(c.id) else {
            self.printing.remove(&c.id);
            return;
        };
        let start = self.out.start();
        self.emit_class_user_comment(c.id);
        self.frames.push(Frame::Class(c));
        if let Some(decl) = c.kotlin.as_deref() {
            self.kt_class_code(c, decl, Container::Facade, true, None, None);
        }
        let mut first = true;
        self.kt_members(c, Container::Facade, None, &mut first);
        self.frames.pop();
        self.out.span(start, SpanId::Class(c.id));
        self.leave_class(saved);
        self.printing.remove(&c.id);
    }

    /// Prints a class declaration with its body.
    pub(in crate::print) fn kt_class_decl(&mut self, c: &'a ClassAst, place: KtPlace) {
        if !self.printing.insert(c.id) {
            self.kt_comment_lines("dex-rs: class printed inside itself");
            return;
        }
        let Some(saved) = self.enter_class(c.id) else {
            self.printing.remove(&c.id);
            self.out
                .w("/* dex-rs: class nesting too deep */ `dexrs$tooDeep`()");
            self.out.nl();
            return;
        };
        let start = self.out.start();
        self.emit_class_user_comment(c.id);
        let mut primary_comments = None;
        let mut header_cp = None;
        if self.user_comments.is_some() {
            if let Some(decl) = c.kotlin.as_deref() {
                if let Some(p) = &decl.primary {
                    self.emit_method_user_comment(p.ctor);
                    for &pi in p.property.iter().flatten() {
                        if let Some(prop) = usize::try_from(pi)
                            .ok()
                            .and_then(|x| decl.properties.get(x))
                        {
                            self.emit_property_user_comment(prop);
                        }
                    }
                    if let Some(mut pc) = self.prepare_primary_ctor_comments(p.ctor, decl) {
                        let has_init_block =
                            decl.init_order.iter().any(|i| matches!(i, KInit::Block(_)));
                        if !has_init_block {
                            for text in pc.unmatched.drain(..) {
                                self.user_comment_lines(text);
                            }
                        }
                        header_cp = Some((self.out.checkpoint(), self.out.indent));
                        primary_comments = Some(pc);
                    }
                }
            }
        }
        for text in &c.comments {
            self.kt_comment_lines(text);
        }
        if let Some(orig) = self
            .aliases
            .class(c.ty)
            .and_then(|a| a.renamed_from.as_deref())
        {
            self.kt_comment_lines(&format!("renamed from: {orig}"));
        }
        if c.access.is_synthetic() {
            self.kt_comment_lines("synthetic");
        }
        for a in &c.annotations {
            if self.kt_desc(a.ty) == METADATA {
                continue;
            }
            self.kt_annotation(a, None);
            self.out.nl();
        }
        self.frames.push(Frame::Class(c));
        let container = if let Some(decl) = c.kotlin.as_deref() {
            self.kt_meta_class_header(c, decl, place);
            if matches!(
                decl.kind,
                KClassKind::Object | KClassKind::Companion(_) | KClassKind::DataObject
            ) {
                Container::Object
            } else {
                Container::Class
            }
        } else if self.kt_is_static_holder(c, place) {
            self.kt_static_holder_header(c, place);
            Container::Object
        } else {
            self.kt_jvm_class_header(c, place);
            Container::Class
        };
        self.out.w(" ");
        self.kt_class_body(c, container, Some(place), primary_comments, header_cp);
        self.frames.pop();
        self.out.span(start, SpanId::Class(c.id));
        self.out.nl();
        self.leave_class(saved);
        self.printing.remove(&c.id);
    }

    /// The header of a class printed from its JVM declarations (`docs/KOTLIN.md` §5.2, the
    /// JVM-faithful form): modifiers, kind, name, type parameters, supertypes.
    fn kt_jvm_class_header(&mut self, c: &'a ClassAst, place: KtPlace) {
        let a = c.access;
        if place != KtPlace::Local {
            if a.is_private() && place == KtPlace::Member {
                self.out.w("private ");
            } else if a.is_protected() && place == KtPlace::Member {
                self.out.w("protected ");
            } else if !a.is_public() && !c.access.is_synthetic() {
                self.kt_no_form(Some(MemberKey::Class(c.id)), "package-private class");
                self.out.w("internal ");
            }
        }
        let member = place == KtPlace::Member;
        match c.kind {
            JClassKind::Class => {
                if a.is_abstract() {
                    self.out.w("abstract ");
                } else if !a.is_final() {
                    self.out.w("open ");
                }
                if member && !a.is_static() {
                    self.out.w("inner ");
                }
                self.out.w("class ");
            }
            JClassKind::Interface => self.out.w("interface "),
            JClassKind::Annotation => self.out.w("annotation class "),
            JClassKind::Enum => self.out.w("enum class "),
            JClassKind::Record => {
                self.kt_no_form(Some(MemberKey::Class(c.id)), "record");
                self.out.w("class ");
            }
        }
        if a.is_strict() {
            // `ACC_STRICT` has no meaning on a class file the JVM reads since Java 17.
        }
        let simple = self.simple_name(c.ty);
        self.kt_ident_nav(&simple, NavKind::DeclClass, NavTarget::Class(c.id));
        self.kt_jtype_params(&c.type_params);
        if c.kind == JClassKind::Annotation {
            self.kt_annotation_params(c);
        }
        let mut supers: Vec<(&'a JType, bool)> = Vec::new();
        if c.kind == JClassKind::Class {
            if let Some(s) = &c.superclass {
                if !self.is_java_lang(Some(s), "Object") {
                    // Without a visible constructor the class gets Kotlin's default one,
                    // which calls the superclass's no-argument constructor in the header.
                    let ctors = c
                        .methods()
                        .any(|m| m.kind == MethodKind::Constructor && m.hidden.is_none())
                        || c.synth_methods().any(|m| m.constructor);
                    supers.push((s, !ctors));
                }
            }
        }
        if c.kind != JClassKind::Annotation {
            for i in &c.interfaces {
                supers.push((i, false));
            }
        }
        for (i, (t, call)) in supers.iter().enumerate() {
            self.out.w(if i == 0 { " : " } else { ", " });
            self.kt_supertype_ty(t);
            if *call {
                self.out.w("()");
            }
        }
        self.kt_where(&c.type_params);
    }

    /// The header of a class that only holds statics: `object Name`
    /// ([`kt_is_static_holder`](Self::kt_is_static_holder)).
    fn kt_static_holder_header(&mut self, c: &'a ClassAst, place: KtPlace) {
        let a = c.access;
        if place == KtPlace::Member && (a.is_private() || a.is_protected()) {
            self.access_kt(a);
        } else if !a.is_public() && !a.is_synthetic() {
            self.kt_no_form(Some(MemberKey::Class(c.id)), "package-private class");
            self.out.w("internal ");
        }
        self.out.w("object ");
        let simple = self.simple_name(c.ty);
        self.kt_ident_nav(&simple, NavKind::DeclClass, NavTarget::Class(c.id));
    }

    /// Whether `m` is an element of annotation class `c` that its header printed as a `val`
    /// parameter ([`kt_annotation_params`](Self::kt_annotation_params)), so it prints no
    /// member (Kotlin forbids members in an annotation class).
    fn is_annotation_element(c: &ClassAst, m: &MethodAst) -> bool {
        c.kind == JClassKind::Annotation
            && m.kind == MethodKind::Instance
            && m.hidden.is_none()
            && c.kotlin
                .as_deref()
                .is_none_or(|d| d.kind == KClassKind::Annotation && d.primary.is_none())
    }

    /// `(val x: Int = 1, ..)`: an annotation class's elements, from its methods.
    fn kt_annotation_params(&mut self, c: &'a ClassAst) {
        let elems: Vec<&MethodAst> = c
            .methods()
            .filter(|m| m.kind == MethodKind::Instance && m.hidden.is_none())
            .collect();
        if elems.is_empty() {
            return;
        }
        self.out.w("(");
        for (i, m) in elems.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.out.w("val ");
            let name = self.aliases.method_name(self.symbols, m.id);
            self.kt_ident_nav(name, NavKind::DeclMethod, NavTarget::Method(m.id));
            self.out.w(": ");
            self.kt_annotation_type(&m.ret);
            if let Some(d) = &m.default_value {
                self.out.w(" = ");
                self.kt_element_value(d, &m.ret);
            }
        }
        self.out.w(")");
    }

    /// The type of an annotation element: `KClass<*>` for `Class`, an array as Kotlin's.
    fn kt_annotation_type(&mut self, t: &JType) {
        match t {
            JType::Class { ty, .. } if self.kt_desc(*ty) == "Ljava/lang/Class;" => {
                self.kt_top_level("kotlin.reflect", "KClass");
                self.out.w("<*>");
            }
            JType::Array(e) if !matches!(**e, JType::Prim(_)) => {
                if self.ty_depth >= crate::MAX_TYPE_DEPTH {
                    self.mark_too_deep(None);
                    self.out
                        .w("/* dex-rs: type nesting too deep */ `dexrs$tooDeep`");
                    return;
                }
                self.ty_depth += 1;
                self.kt_builtin("kotlin.Array");
                self.out.w("<");
                self.kt_annotation_type(e);
                self.out.w(">");
                self.ty_depth = self.ty_depth.saturating_sub(1);
            }
            t => self.kt_ty(t, KtNull::NotNull),
        }
    }

    /// The header of a class printed from its metadata declaration.
    fn kt_meta_class_header(&mut self, c: &'a ClassAst, decl: &'a KotlinClassDecl, place: KtPlace) {
        let is_iface = matches!(decl.kind, KClassKind::Interface | KClassKind::FunInterface);
        let is_data_obj = matches!(decl.kind, KClassKind::DataObject);
        let is_local = place == KtPlace::Local;
        self.kt_modifiers(
            &decl.modifiers,
            ModCtx::Class {
                is_iface,
                is_data_obj,
                is_local,
            },
        );
        match &decl.kind {
            KClassKind::Class => self.out.w("class "),
            KClassKind::Interface => self.out.w("interface "),
            KClassKind::FunInterface => self.out.w("fun interface "),
            KClassKind::Enum => self.out.w("enum class "),
            KClassKind::Annotation => self.out.w("annotation class "),
            KClassKind::Object => self.out.w("object "),
            KClassKind::DataObject => self.out.w("data object "),
            KClassKind::Companion(_) => self.out.w("companion object"),
        }
        match &decl.kind {
            KClassKind::Companion(None) => {}
            KClassKind::Companion(Some(n)) => {
                self.out.w(" ");
                self.kt_ident_nav(n, NavKind::DeclClass, NavTarget::Class(c.id));
            }
            _ => {
                let simple = self.simple_name(c.ty);
                self.kt_ident_nav(&simple, NavKind::DeclClass, NavTarget::Class(c.id));
            }
        }
        self.kt_ktype_params(&decl.type_params);
        if decl.kind == KClassKind::Annotation && decl.primary.is_none() {
            // An annotation class's elements print as its header's `val` parameters, from
            // its element methods, which then print no body (`kt_members`).
            self.kt_annotation_params(c);
        }
        // The class-level code (primary constructor, initialisers) shares one frame,
        // pushed here and popped after the body.
        let is_object = matches!(
            decl.kind,
            KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
        );
        if let (Some(_), true) = (&decl.primary, is_object) {
            // An object has no constructor header: only the delegation arguments print.
            self.kt_class_frame(c, decl);
        } else if let Some(p) = &decl.primary {
            let start = self.out.start();
            if p.visibility != KVisibility::Public || !p.jvm.is_empty() {
                self.out.w(" ");
                self.kt_jvm_annotations(&p.jvm, false, ModCtx::Member);
                self.kt_visibility(p.visibility);
                self.out.w_nav(
                    "constructor",
                    NavKind::DeclMethod,
                    NavTarget::Method(p.ctor),
                );
            }
            self.kt_class_frame(c, decl);
            self.out.w("(");
            for (i, param) in p.params.iter().enumerate() {
                if i > 0 {
                    self.out.w(", ");
                }
                let mut prop_nav = None;
                if let Some(Some(pi)) = p.property.get(i) {
                    if let Some(prop) = usize::try_from(*pi)
                        .ok()
                        .and_then(|x| decl.properties.get(x))
                    {
                        self.kt_prop_modifiers(prop);
                        self.out.w(if prop.mutable { "var " } else { "val " });
                        prop_nav = prop_decl_nav(prop);
                    }
                }
                self.kt_param_nav(param, prop_nav);
            }
            self.out.w(")");
            self.out.span(start, SpanId::Method(p.ctor));
        } else {
            self.kt_class_frame(c, decl);
        }
        let super_class = c.superclass.as_ref().and_then(JType::class_id);
        let has_secondary_ctors = decl.primary.is_none()
            && !is_object
            && (c
                .methods()
                .any(|m| m.kind == MethodKind::Constructor && m.hidden.is_none())
                || c.synth_methods().any(|m| m.constructor));
        for (i, t) in decl.supertypes.iter().enumerate() {
            self.out.w(if i == 0 { " : " } else { ", " });
            self.kt_supertype_ktype(t);
            let is_super = t.ty.class_id().is_some_and(|x| Some(x) == super_class)
                && !matches!(
                    decl.kind,
                    KClassKind::Interface
                        | KClassKind::FunInterface
                        | KClassKind::Enum
                        | KClassKind::Annotation
                );
            if is_super {
                if let Some(args) = decl.primary.as_ref().and_then(|p| p.delegation.as_ref()) {
                    self.kt_args(args);
                } else if is_object || decl.primary.is_some() || !has_secondary_ctors {
                    self.out.w("()");
                }
            }
        }
        self.kt_ktype_where(&decl.type_params);
    }

    /// Pushes the frame of the class-level code of `decl`, naming its locals.
    fn kt_class_frame(&mut self, c: &'a ClassAst, decl: &'a KotlinClassDecl) {
        let _ = c;
        let params: Vec<LocalId> = decl
            .primary
            .iter()
            .flat_map(|p| p.params.iter().map(|x| x.local))
            .collect();
        let blocks: Vec<&[Stmt]> = decl
            .init_order
            .iter()
            .filter_map(|i| match i {
                KInit::Block(b) => Some(b.as_slice()),
                KInit::Property(_) => None,
            })
            .collect();
        let mut exprs: Vec<&Expr> = Vec::new();
        if let Some(p) = &decl.primary {
            exprs.extend(p.params.iter().filter_map(|x| x.default.as_ref()));
            if let Some(d) = &p.delegation {
                exprs.extend(d.iter());
            }
        }
        for p in &decl.properties {
            exprs.extend(p.init.iter());
            exprs.extend(p.delegate.iter());
        }
        let fixed: Vec<(LocalId, Box<str>)> = decl
            .primary
            .iter()
            .flat_map(|p| {
                p.params.iter().map(|x| {
                    let name = decl
                        .locals
                        .get(x.local.index())
                        .and_then(|d| match &d.name_hint {
                            Some(crate::stmt::NameHint::User(u))
                                if super::is_kotlin_identifier(u) =>
                            {
                                Some(u.clone())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| x.name.clone());
                    (x.local, name)
                })
            })
            .collect();
        let method = decl.primary.as_ref().map(|p| p.ctor);
        let param_indices: Vec<(LocalId, u16)> = if self.out.local_nav_enabled() {
            params
                .iter()
                .enumerate()
                .filter_map(|(i, &id)| u16::try_from(i).ok().map(|k| (id, k)))
                .collect()
        } else {
            Vec::new()
        };
        self.kt_push_code_blocks(
            method,
            &decl.locals,
            &params,
            &param_indices,
            &blocks,
            &exprs,
            &fixed,
        );
    }

    /// Like [`kt_push_code`], taking scoped statement slices without cloning.
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors kt_push_code with multiple scoped init blocks"
    )]
    fn kt_push_code_blocks(
        &mut self,
        method: Option<MethodId>,
        locals: &'a [LocalDecl],
        params: &[LocalId],
        param_indices_in: &[(LocalId, u16)],
        blocks: &[&[Stmt]],
        exprs: &[&Expr],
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
                kotlin: true,
                in_accessor: self.ktp.in_accessor,
                field_props: Some(&self.ktp.field_props),
            };
            name_locals_with_blocks(&inputs, locals, params, &[], blocks, exprs)
        };
        let local_nav =
            self.build_local_nav_meta(method, locals, param_indices_in, &[], blocks, exprs);
        self.frames.push(Frame::Code(CodeFrame {
            is_static: self.member_is_static(),
            names,
            locals,
            init_ctx: false,
            consts: ConstLocals::default(),
            method,
            local_nav,
        }));
    }

    /// Pushes a code frame over `locals`, naming them with Kotlin's rules; `fixed` gives
    /// parameters their Kotlin names (a Kotlin parameter's name is part of its
    /// declaration: named arguments bind to it).
    #[allow(
        clippy::too_many_arguments,
        reason = "shared frame setup for Kotlin functions, constructors, accessors and initialisers"
    )]
    pub(in crate::print) fn kt_push_code(
        &mut self,
        method: Option<MethodId>,
        locals: &'a [LocalDecl],
        params: &[LocalId],
        param_indices_in: &[(LocalId, u16)],
        stmts: &[Stmt],
        exprs: &[&Expr],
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
                kotlin: true,
                in_accessor: self.ktp.in_accessor,
                field_props: Some(&self.ktp.field_props),
            };
            name_locals(&inputs, locals, params, stmts, exprs)
        };
        let local_nav =
            self.build_local_nav_meta(method, locals, param_indices_in, stmts, &[], exprs);
        self.frames.push(Frame::Code(CodeFrame {
            is_static: self.member_is_static(),
            names,
            locals,
            init_ctx: false,
            consts: ConstLocals::default(),
            method,
            local_nav,
        }));
    }

    /// Prints `{ members }` of a class or an object printed at `place`, or of an anonymous
    /// object's body (no `place`).
    fn kt_class_body(
        &mut self,
        c: &'a ClassAst,
        container: Container,
        place: Option<KtPlace>,
        primary_comments: Option<PrimaryCtorComments<'a>>,
        header_cp: Option<(OutCheckpoint, usize)>,
    ) {
        let anonymous = place.is_none();
        self.out.w("{");
        self.out.nl();
        self.out.indent += 1;
        let mut first = true;
        if c.kind == JClassKind::Enum && !anonymous {
            let n = c.enum_constant_count();
            for (i, k) in c.enum_constants_in_order().enumerate() {
                self.kt_enum_constant(k);
                if i + 1 < n {
                    self.out.w(",");
                }
                self.out.nl();
            }
            let has_kt_body = c.kotlin.as_deref().is_some_and(|d| {
                let primary_props = d
                    .primary
                    .as_ref()
                    .map_or(0, |p| p.property.iter().flatten().count());
                !d.init_order.is_empty() || d.properties.len() > primary_props
            });
            if n > 0 || has_kt_body || c.members.iter().any(|m| self.member_visible_decl(m)) {
                self.out.w(";");
                self.out.nl();
            }
            first = n == 0;
        }
        let statics = self.kt_statics_owner(c);
        if let Some(outer) = statics {
            self.frames.push(Frame::Class(outer));
            self.kt_static_fields(outer, &mut first);
            self.frames.pop();
        }
        if let Some(decl) = c.kotlin.as_deref() {
            if !anonymous {
                self.kt_class_code(c, decl, container, first, primary_comments, header_cp);
                first = false;
                // The class-level frame pushed by the header.
                self.frames.pop();
            }
        }
        let home = (container == Container::Class)
            .then(|| self.kt_static_home(c, place))
            .flatten();
        self.kt_members(c, container, home, &mut first);
        if let Some(outer) = statics {
            self.frames.push(Frame::Class(outer));
            self.kt_static_code(outer, &mut first);
            self.frames.pop();
        }
        self.out.indent -= 1;
        self.out.w("}");
    }

    /// The properties and `init` blocks of a metadata declaration, in source order, then
    /// the properties without an initialiser that the primary constructor does not
    /// declare. For a facade, `own_frame` pushes and pops the class-level frame here.
    fn kt_class_code(
        &mut self,
        c: &'a ClassAst,
        decl: &'a KotlinClassDecl,
        container: Container,
        own_frame: bool,
        mut primary_comments: Option<PrimaryCtorComments<'a>>,
        header_cp: Option<(OutCheckpoint, usize)>,
    ) {
        let _ = container;
        if own_frame && container == Container::Facade {
            self.kt_class_frame(c, decl);
        }
        let saved_stmt_comments = primary_comments
            .as_mut()
            .map(|pc| self.stmt_comments.replace(std::mem::take(&mut pc.by_stmt)));
        let statics_owner = self.kt_statics_owner(c).map(|o| o.ty);
        let mut fallback_cp = header_cp;
        let mut has_init_cp = false;
        let mut printed = vec![false; decl.properties.len()];
        if let Some(p) = &decl.primary {
            for &pi in p.property.iter().flatten() {
                if let Some(slot) = usize::try_from(pi).ok().and_then(|x| printed.get_mut(x)) {
                    *slot = true;
                }
            }
        }
        for init in &decl.init_order {
            match init {
                KInit::Property(i) => {
                    let Some(idx) = usize::try_from(*i).ok() else {
                        continue;
                    };
                    let Some(slot) = printed.get_mut(idx) else {
                        continue;
                    };
                    if *slot {
                        continue;
                    }
                    *slot = true;
                    if let Some(p) = decl.properties.get(idx) {
                        if let Some(lines) = primary_comments
                            .as_mut()
                            .and_then(|pc| pc.by_prop.remove(&idx))
                        {
                            for text in lines {
                                self.user_comment_lines(text);
                            }
                        }
                        self.kt_property(c, p);
                    }
                }
                KInit::Block(stmts) => {
                    let outer_init = self.ktp.static_init;
                    if let Some(outer) = statics_owner {
                        let _ = self.kt_enter_static_init(outer);
                    }
                    let leading: Vec<&'a str> = primary_comments
                        .as_mut()
                        .map(|pc| std::mem::take(&mut pc.unmatched))
                        .unwrap_or_default();
                    self.out.w("init ");
                    if !leading.is_empty() || (!stmts.is_empty() && primary_comments.is_some()) {
                        self.out.w("{");
                        self.out.nl();
                        self.out.indent += 1;
                        for text in leading {
                            self.user_comment_lines(text);
                        }
                        if !has_init_cp {
                            fallback_cp = Some((self.out.checkpoint(), self.out.indent));
                            has_init_cp = true;
                        }
                        self.kt_stmts(stmts);
                        self.out.indent -= 1;
                        self.out.w("}");
                    } else {
                        self.kt_body_block(stmts);
                    }
                    self.ktp.static_init = outer_init;
                    self.out.nl();
                }
            }
        }
        for (i, p) in decl.properties.iter().enumerate() {
            if !printed.get(i).copied().unwrap_or(false) {
                if let Some(lines) = primary_comments
                    .as_mut()
                    .and_then(|pc| pc.by_prop.remove(&i))
                {
                    for text in lines {
                        self.user_comment_lines(text);
                    }
                }
                self.kt_property(c, p);
            }
        }
        if let Some(saved) = saved_stmt_comments {
            if let Some((cp, indent)) = fallback_cp {
                self.flush_unconsumed_stmt_comments(cp, indent);
            }
            self.stmt_comments = saved;
        }
        if own_frame && container == Container::Facade {
            self.frames.pop();
        }
    }

    /// Prints the members of `c` that print, separated by blank lines; its leftover static
    /// members print in the companion `home` names.
    fn kt_members(
        &mut self,
        c: &'a ClassAst,
        container: Container,
        home: Option<StaticHome>,
        first: &mut bool,
    ) {
        let moved = matches!(home, Some(StaticHome::New | StaticHome::Companion(_)));
        let primary = c
            .kotlin
            .as_deref()
            .and_then(|d| d.primary.as_ref())
            .map(|p| p.ctor);
        let companion = c.kotlin.as_deref().and_then(|d| d.companion);
        for m in &c.members {
            if !self.member_visible_decl(m) || (moved && is_leftover_static(c, m)) {
                continue;
            }
            if let MemberAst::Method(x) = m {
                if Some(x.id) == primary || Self::is_annotation_element(c, x) {
                    continue;
                }
            }
            if !*first {
                self.out.nl();
            }
            *first = false;
            match m {
                MemberAst::Field(f) => self.kt_field_decl(c, f, container),
                MemberAst::Method(x) => self.kt_method_decl(c, x, container),
                MemberAst::Synth(x) => self.kt_synth_method_decl(c, x, container),
                MemberAst::Class(id) => {
                    if let Some(inner) = self.classes.get(id).copied() {
                        let _ = companion;
                        self.kt_class_decl(inner, KtPlace::Member);
                    }
                }
            }
        }
        if home == Some(StaticHome::New) {
            self.kt_static_companion(c, first);
        }
    }

    /// Emits any user comments attached to a Kotlin property's backing field, getter, or
    /// setter (in that order).
    fn emit_property_user_comment(&mut self, p: &PropertyAst) {
        let Some(uc) = self.user_comments else {
            return;
        };
        if let Some(f) = p.field {
            if let Some(text) = uc.field(f) {
                self.user_comment_lines(text);
            }
        }
        if let Some(g) = p.getter {
            if let Some(text) = uc.method(g) {
                self.user_comment_lines(text);
            }
        }
        if let Some(s) = p.setter {
            if Some(s) != p.getter {
                if let Some(text) = uc.method(s) {
                    self.user_comment_lines(text);
                }
            }
        }
    }

    /// Prints a property of a metadata declaration (`docs/KOTLIN.md` §4.9).
    fn kt_property(&mut self, c: &'a ClassAst, p: &'a PropertyAst) {
        let _ = c;
        let start = self.out.start();
        self.emit_property_user_comment(p);
        for a in &p.annotations {
            self.kt_annotation(a, None);
            self.out.nl();
        }
        self.kt_prop_modifiers(p);
        self.out.w(if p.mutable { "var " } else { "val " });
        if let Some((kind, target)) = prop_decl_nav(p) {
            self.kt_ident_nav(&p.name, kind, target);
        } else {
            self.kt_ident(&p.name);
        }
        self.out.w(": ");
        self.kt_ktype(&p.ty);
        if let Some(d) = &p.delegate {
            self.out.w(" by ");
            self.kt_expr(d, 0);
        } else if let Some(i) = &p.init {
            self.out.w(" = ");
            self.kt_expr(i, 0);
        } else if p.get_body.is_none()
            && !p.modifiers.flags.contains(KFlags::LATEINIT)
            && p.modifiers.modality != Modality::Abstract
            && !matches!(c.kind, JClassKind::Interface | JClassKind::Annotation)
            && c.kotlin.as_deref().is_none_or(|k| {
                !matches!(
                    k.kind,
                    KClassKind::Interface | KClassKind::FunInterface | KClassKind::Annotation
                )
            })
        {
            let has_structured_init = c.kotlin.as_deref().is_some_and(|k| {
                k.primary.is_some()
                    || k.init_order
                        .iter()
                        .any(|i| matches!(i, KInit::Block(b) if !b.is_empty()))
            }) || c.methods().any(|m| {
                matches!(m.kind, MethodKind::Constructor | MethodKind::StaticInit)
                    && m.hidden.is_none()
                    && m.tier < Tier::Listing
            }) || c.synth_methods().any(|m| m.constructor);
            if !has_structured_init {
                self.out
                    .w(" = throw UnsupportedOperationException(\"dex-rs: fallback\")");
            }
        }
        self.out.indent += 1;
        if let Some(b) = &p.get_body {
            self.out.nl();
            if let Some(g) = p.getter {
                self.out
                    .w_nav("get", NavKind::DeclMethod, NavTarget::Method(g));
            } else {
                self.out.w("get");
            }
            self.out.w("() ");
            self.kt_accessor_body(p.getter, b, &[]);
        }
        if let Some(b) = &p.set_body {
            self.out.nl();
            if let Some(v) = p.setter_access {
                self.kt_visibility(v);
            }
            if let Some(s) = p.setter {
                self.out
                    .w_nav("set", NavKind::DeclMethod, NavTarget::Method(s));
            } else {
                self.out.w("set");
            }
            self.out.w("(");
            let value = b
                .locals
                .iter()
                .position(|d| d.role == crate::stmt::LocalRole::Param)
                .and_then(LocalId::from_index);
            self.kt_accessor_body_with_param(p.setter, b, value);
        } else if let Some(v) = p.setter_access {
            self.out.nl();
            self.kt_visibility(v);
            if let Some(s) = p.setter {
                self.out
                    .w_nav("set", NavKind::DeclMethod, NavTarget::Method(s));
            } else {
                self.out.w("set");
            }
        }
        self.out.indent -= 1;
        let id = p
            .field
            .map(SpanId::Field)
            .or_else(|| p.getter.map(SpanId::Method));
        if let Some(id) = id {
            self.out.span(start, id);
        }
        self.out.nl();
    }

    /// A getter body: `{ .. }` over its own table.
    fn kt_accessor_body(
        &mut self,
        method: Option<MethodId>,
        b: &'a crate::stmt::Body,
        params: &[LocalId],
    ) {
        let saved = std::mem::replace(&mut self.ktp.in_accessor, true);
        self.kt_push_code(method, &b.locals, params, &[], &b.stmts, &[], &[]);
        if let Some(m) = method {
            self.kt_method_body_block(m, &b.stmts);
        } else {
            self.kt_body_block(&b.stmts);
        }
        self.frames.pop();
        self.ktp.in_accessor = saved;
    }

    /// A setter: `value) { .. }`, its first parameter named `value`.
    fn kt_accessor_body_with_param(
        &mut self,
        method: Option<MethodId>,
        b: &'a crate::stmt::Body,
        value: Option<LocalId>,
    ) {
        let saved = std::mem::replace(&mut self.ktp.in_accessor, true);
        let params: &[LocalId] = value.as_slice();
        let param_indices_opt = if self.out.local_nav_enabled() {
            value.map(|v| (v, 0u16))
        } else {
            None
        };
        let param_indices: &[(LocalId, u16)] = param_indices_opt.as_slice();
        let fixed: Vec<(LocalId, Box<str>)> = value
            .map(|v| {
                let name = b
                    .locals
                    .get(v.index())
                    .and_then(|d| match &d.name_hint {
                        Some(crate::stmt::NameHint::User(u)) if super::is_kotlin_identifier(u) => {
                            Some(u.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| "value".into());
                (v, name)
            })
            .into_iter()
            .collect();
        self.kt_push_code(
            method,
            &b.locals,
            params,
            param_indices,
            &b.stmts,
            &[],
            &fixed,
        );
        if let Some(v) = value {
            self.kt_local_name_decl(v);
        } else {
            self.out.w("value");
        }
        self.out.w(") ");
        if let Some(m) = method {
            self.kt_method_body_block(m, &b.stmts);
        } else {
            self.kt_body_block(&b.stmts);
        }
        self.frames.pop();
        self.ktp.in_accessor = saved;
    }

    fn kt_prop_modifiers(&mut self, p: &PropertyAst) {
        let can_jvm_name = !matches!(p.modifiers.modality, Modality::Open | Modality::Abstract)
            && !p.modifiers.flags.contains(KFlags::OVERRIDE);
        let is_internal = p.modifiers.visibility == KVisibility::Internal;
        if let Some(getter) = p.getter {
            let jvm_name = self.aliases.method_name(self.symbols, getter);
            let default_name = default_getter_name(&p.name);
            if jvm_name != default_name
                && !is_auto_mangled_jvm_name(&default_name, jvm_name, is_internal)
            {
                if can_jvm_name {
                    self.out.w("@get:JvmName(");
                    self.out.w(&super::expr::kt_quote_str(jvm_name));
                    self.out.w(") ");
                } else {
                    self.kt_no_form(
                        Some(MemberKey::Method(getter)),
                        "JVM name on open/override property getter",
                    );
                }
            }
        }
        if let Some(setter) = p.setter {
            let jvm_name = self.aliases.method_name(self.symbols, setter);
            let default_name = default_setter_name(&p.name);
            let setter_internal = p.setter_access == Some(KVisibility::Internal)
                || (p.setter_access.is_none() && is_internal);
            if jvm_name != default_name
                && !is_auto_mangled_jvm_name(&default_name, jvm_name, setter_internal)
            {
                if can_jvm_name {
                    self.out.w("@set:JvmName(");
                    self.out.w(&super::expr::kt_quote_str(jvm_name));
                    self.out.w(") ");
                } else {
                    self.kt_no_form(
                        Some(MemberKey::Method(setter)),
                        "JVM name on open/override property setter",
                    );
                }
            }
        }
        self.kt_modifiers(&p.modifiers, ModCtx::Member);
        if p.jvm_field && !p.modifiers.jvm.contains(&JvmAnnotation::Field) {
            self.out.w("@JvmField ");
        }
        if p.constant || p.modifiers.flags.contains(KFlags::CONST) {
            self.out.w("const ");
        }
        if p.lateinit || p.modifiers.flags.contains(KFlags::LATEINIT) {
            self.out.w("lateinit ");
        }
    }

    /// A field printed in its JVM-faithful form: `@JvmField val/var x: T? = ..` when public,
    /// `private val/var x: T? = ..` when private; a static field that can join no companion
    /// has no Kotlin form (`docs/KOTLIN.md` §5.2).
    pub(super) fn kt_field_decl(&mut self, c: &'a ClassAst, f: &'a FieldAst, container: Container) {
        let outer_member = self.member.replace(MemberKey::Field(f.id));
        let start = self.out.start();
        self.emit_field_user_comment(f.id);
        for text in &f.comments {
            self.kt_comment_lines(text);
        }
        if let Some(orig) = self
            .aliases
            .field(f.id)
            .and_then(|a| a.renamed_from.as_deref())
        {
            self.kt_comment_lines(&format!("renamed from: {orig}"));
        }
        for a in &f.annotations {
            self.kt_annotation(a, Some("field"));
            self.out.nl();
        }
        let a = f.access;
        if a.is_static() && container == Container::Class {
            self.kt_decl_no_form("static field outside an object");
            self.out.nl();
        }
        let late = if container == Container::Statics {
            if let Some(why) = self.kt_static_field_refusal(c, f) {
                self.kt_decl_no_form(why);
                self.out.nl();
            }
            let late = self.kt_static_late_init(c, f.id);
            if a.is_final() && f.init.is_none() && late == LateInit::Unclear {
                self.kt_decl_no_form("static field not definitely assigned");
                self.out.nl();
            }
            late
        } else {
            LateInit::Never
        };
        if a.is_volatile() {
            self.out.w("@Volatile ");
        }
        if a.is_transient() {
            self.out.w("@Transient ");
        }
        let constant = match container {
            Container::Class => false,
            Container::Statics => self.kt_static_is_const(c, f),
            Container::Object | Container::Facade => a.is_public() && self.kt_is_const_field(f),
        };
        if a.is_private() {
            self.out.w(if constant {
                "private const "
            } else {
                "private "
            });
        } else if constant && (a.is_public() || a.is_protected()) {
            self.access_kt(a);
            self.out.w("const ");
        } else if a.is_public() || a.is_protected() {
            self.out.w("@JvmField ");
            if a.is_protected() {
                self.out.w("protected ");
            }
        } else if !a.is_synthetic() {
            self.kt_no_form(None, "package-private field");
            self.out.w("internal ");
        } else if container == Container::Statics {
            // Without it the field would sit behind an accessor of the companion.
            self.out.w("@JvmField ");
        }
        let is_val = a.is_final();
        self.out.w(if is_val { "val " } else { "var " });
        let name = self.aliases.field_name(self.symbols, f.id);
        self.kt_ident_nav(name, NavKind::DeclField, NavTarget::Field(f.id));
        self.out.w(": ");
        let leftover = container == Container::Statics
            || (container == Container::Object && c.kotlin.is_none());
        // Whether a constructor or `init {}` that prints assigns a `final` field.
        let initialized_elsewhere = if a.is_static() {
            match container {
                Container::Object => {
                    c.methods().any(|m| {
                        m.kind == MethodKind::StaticInit
                            && m.hidden.is_none()
                            && m.tier < Tier::Listing
                    }) || c.kotlin.as_deref().is_some_and(|d| {
                        d.init_order
                            .iter()
                            .any(|i| matches!(i, KInit::Block(b) if !b.is_empty()))
                    })
                }
                Container::Statics => late != LateInit::Never,
                Container::Facade | Container::Class => false,
            }
        } else {
            c.methods().any(|m| {
                m.kind == MethodKind::Constructor && m.hidden.is_none() && m.tier < Tier::Listing
            }) || c.synth_methods().any(|m| m.constructor)
        };
        // `val f: T` needs a store that prints (`FieldAst::kotlin_non_null`).
        let assigned = f.kotlin_non_null && is_val && (f.init.is_some() || initialized_elsewhere);
        let nullable = if constant || assigned || (leftover && self.kt_static_is_fresh(c, f)) {
            KtNull::NotNull
        } else {
            KtNull::Nullable
        };
        self.kt_ty(&f.ty, nullable);
        if let Some(init) = &f.init {
            self.out.w(" = ");
            self.kt_push_code(None, &f.locals, &[], &[], &[], &[init], &[]);
            self.kt_expr(init, 0);
            self.frames.pop();
        } else if is_val {
            // A `final` field initialised in a constructor or `init {}` prints without `= default`
            // so `ACC_FINAL` is preserved and no extra store is emitted.
            if container == Container::Facade
                && a.is_static()
                && c.methods().any(|m| {
                    m.kind == MethodKind::StaticInit && m.hidden.is_none() && m.tier < Tier::Listing
                })
            {
                self.kt_no_form(None, "uninitialised final top-level field");
            }
            if !initialized_elsewhere {
                self.out.w(" = ");
                self.kt_default_value(&f.ty);
            }
        } else {
            self.out.w(" = ");
            self.kt_default_value(&f.ty);
        }
        self.out.span(start, SpanId::Field(f.id));
        self.out.nl();
        self.member = outer_member;
    }

    /// `public` prints nothing; the others their keyword.
    fn access_kt(&mut self, a: AccessFlags) {
        if a.is_private() {
            self.out.w("private ");
        } else if a.is_protected() {
            self.out.w("protected ");
        }
    }

    /// The JVM default value of type `t` as a Kotlin literal.
    fn kt_default_value(&mut self, t: &JType) {
        use dexrs_model::Prim;
        self.out.w(match t {
            JType::Prim(Prim::Boolean) => "false",
            JType::Prim(Prim::Char) => "'\\u0000'",
            JType::Prim(Prim::Long) => "0L",
            JType::Prim(Prim::Float) => "0.0f",
            JType::Prim(Prim::Double) => "0.0",
            JType::Prim(Prim::Byte) => "0.toByte()",
            JType::Prim(Prim::Short) => "0.toShort()",
            JType::Prim(_) => "0",
            _ => "null",
        });
    }

    /// Prints one enum entry: `NAME(args) { body }`.
    fn kt_enum_constant(&mut self, k: JEnumConstantRef<'a>) {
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
            self.kt_comment_lines(text);
        }
        for a in k.annotations() {
            self.kt_annotation(a, None);
            self.out.nl();
        }
        match k {
            JEnumConstantRef::Field(x) => {
                let name = self.aliases.field_name(self.symbols, x.field);
                self.kt_ident_nav(name, NavKind::DeclField, NavTarget::Field(x.field));
            }
            JEnumConstantRef::Named(x) => self.kt_ident(&x.name),
        }
        let args = k.args();
        if !args.is_empty() {
            let exprs: Vec<&Expr> = args.iter().collect();
            self.kt_push_code(None, k.locals(), &[], &[], &[], &exprs, &[]);
            self.kt_args(args);
            self.frames.pop();
        }
        if let Some(body) = k.body().and_then(|id| self.classes.get(&id).copied()) {
            self.out.w(" ");
            self.kt_anonymous_body(body);
        }
        if let Some(f) = field {
            self.out.span(start, SpanId::Field(f));
        }
        self.member = outer_member;
    }

    /// Prints the body of an anonymous object (at a creation site or an enum entry).
    pub(in crate::print) fn kt_anonymous_body(&mut self, c: &'a ClassAst) {
        if !self.printing.insert(c.id) {
            self.out.w("{ /* dex-rs: class printed inside itself */ }");
            return;
        }
        let Some(saved) = self.enter_class(c.id) else {
            self.printing.remove(&c.id);
            self.out
                .w("{ /* dex-rs: class nesting too deep */ `dexrs$tooDeep`() }");
            return;
        };
        let start = self.out.start();
        self.frames.push(Frame::Class(c));
        self.kt_class_body(c, Container::Class, None, None, None);
        self.frames.pop();
        self.out.span(start, SpanId::Class(c.id));
        self.leave_class(saved);
        self.printing.remove(&c.id);
    }

    /// Prints a method: from its Kotlin declaration when it has one, else in its
    /// JVM-faithful form.
    pub(super) fn kt_method_decl(
        &mut self,
        c: &'a ClassAst,
        m: &'a MethodAst,
        container: Container,
    ) {
        let outer_member = self.member.replace(MemberKey::Method(m.id));
        let start = self.out.start();
        self.emit_method_user_comment(m.id);
        self.kt_notes(&m.notes);
        for text in &m.comments {
            self.kt_comment_lines(text);
        }
        if m.tier != Tier::Expression && !m.hollowed {
            self.kt_comment_lines(&format!("dex-rs: {}", m.tier));
        }
        if m.compose.is_some() {
            self.kt_comment_lines("dex-rs: Compose boilerplate elided");
        }
        if let Some(orig) = self
            .aliases
            .method(m.id)
            .and_then(|a| a.renamed_from.as_deref())
        {
            self.kt_comment_lines(&format!("renamed from: {orig}"));
        }
        if m.access.is_bridge() {
            self.kt_comment_lines("bridge");
        }
        if m.access.is_synthetic() {
            self.kt_comment_lines("synthetic");
        }
        match (&m.kotlin, m.kind) {
            (_, MethodKind::StaticInit) => {
                if container == Container::Class
                    || (container == Container::Statics && has_return(&m.body.stmts))
                {
                    self.kt_decl_no_form("static initialiser outside an object");
                    self.out.nl();
                }
                self.kt_push_code(
                    Some(m.id),
                    &m.body.locals,
                    &[],
                    &[],
                    &m.body.stmts,
                    &[],
                    &[],
                );
                self.out.w("init ");
                let outer_init = self.kt_enter_static_init(c.ty);
                self.kt_method_body_block(m.id, &m.body.stmts);
                self.ktp.static_init = outer_init;
                self.frames.pop();
            }
            (_, MethodKind::Constructor) => self.kt_constructor(c, m),
            (Some(k), _) => self.kt_fun_from_meta(c, m, k, container),
            (None, _) => self.kt_fun_from_jvm(c, m, container),
        }
        self.out.span(start, SpanId::Method(m.id));
        self.out.nl();
        self.member = outer_member;
    }

    /// `constructor(params) : super(args) { rest }`.
    fn kt_constructor(&mut self, c: &'a ClassAst, m: &'a MethodAst) {
        for a in &m.annotations {
            self.kt_annotation(a, None);
            self.out.nl();
        }
        let params: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
        let param_indices: Vec<(LocalId, u16)> = if self.out.local_nav_enabled() {
            params
                .iter()
                .enumerate()
                .filter_map(|(i, &id)| u16::try_from(i).ok().map(|k| (id, k)))
                .collect()
        } else {
            Vec::new()
        };
        self.kt_push_code(
            Some(m.id),
            &m.body.locals,
            &params,
            &param_indices,
            &m.body.stmts,
            &[],
            &[],
        );
        let enum_ctor = c.kind == JClassKind::Enum;
        let is_local_class = matches!(
            self.aliases.class_name(self.symbols, c.ty).nesting,
            crate::ClassNesting::Local | crate::ClassNesting::Anonymous
        );
        if m.access.is_private() && !enum_ctor {
            self.out.w("private ");
        } else if m.access.is_protected() {
            self.out.w("protected ");
        } else if !m.access.is_public() && !enum_ctor && !m.access.is_synthetic() && !is_local_class
        {
            self.kt_no_form(None, "package-private constructor");
            self.out.w("internal ");
        }
        self.kt_throws(&m.throws);
        self.out
            .w_nav("constructor", NavKind::DeclMethod, NavTarget::Method(m.id));
        self.kt_jparams(&m.params, &m.body, m.access.is_varargs());
        let first = m
            .body
            .stmts
            .iter()
            .position(|s| !matches!(s, Stmt::Comment(_)));
        let mut rest: &'a [Stmt] = &m.body.stmts;
        if let Some(i) = first {
            if let Some(Stmt::CtorCall {
                kind,
                outer,
                ctor,
                args,
                implicit,
            }) = m.body.stmts.get(i)
            {
                rest = m.body.stmts.get(i + 1..).unwrap_or(&[]);
                let to_object = c
                    .superclass
                    .as_ref()
                    .is_none_or(|s| self.is_java_lang(Some(s), "Object"));
                let skip = *kind == CtorKind::Super && (enum_ctor || (*implicit && to_object));
                if !skip {
                    self.out.w(" : ");
                    if let Some(o) = outer {
                        // `outer.super(..)`: Kotlin has no form for an explicit enclosing
                        // instance of an inner superclass.
                        let _ = o;
                        self.kt_decl_no_form("qualified superclass constructor call");
                    }
                    let kw = match kind {
                        CtorKind::Super => "super",
                        CtorKind::This => "this",
                    };
                    if let Some(target_m) = *ctor {
                        self.out
                            .w_nav(kw, NavKind::Call, NavTarget::Method(target_m));
                    } else {
                        self.out.w(kw);
                    }
                    let callee = match kind {
                        CtorKind::Super => c.superclass.as_ref().and_then(JType::class_id),
                        CtorKind::This => None,
                    };
                    self.kt_ctor_args(callee, *ctor, args);
                }
            }
        }
        if !rest.is_empty()
            || self
                .user_comments
                .is_some_and(|uc| uc.has_method_offsets(m.id))
        {
            let body_stmts = if m.tier >= Tier::Listing {
                unwrap_stub_guarded_throw(rest)
            } else {
                rest
            };
            self.out.w(" ");
            self.kt_method_body_block(m.id, body_stmts);
        }
        self.frames.pop();
    }

    /// `@Throws(A::class, B::class) `.
    fn kt_throws(&mut self, throws: &[JType]) {
        if throws.is_empty() {
            return;
        }
        self.out.w("@Throws(");
        for (i, t) in throws.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.kt_class_literal_ty(t);
            self.out.w("::class");
        }
        self.out.w(") ");
    }

    /// Writes the type of a class literal `T::class` (raw, a mapped type by its Kotlin
    /// name without type arguments).
    pub(in crate::print) fn kt_class_literal_ty(&mut self, t: &JType) {
        self.kt_class_literal_ty_nav(t, NavKind::ClassLit, None);
    }

    /// Like [`kt_class_literal_ty`](Self::kt_class_literal_ty), tagging its primary class
    /// identifier with `kind` (and optional override `target`, e.g., a constructor `MethodId`
    /// for `::Foo`).
    pub(in crate::print) fn kt_class_literal_ty_nav(
        &mut self,
        t: &JType,
        kind: NavKind,
        target_override: Option<NavTarget>,
    ) {
        match t {
            JType::Class { ty, .. } => {
                let target = target_override.unwrap_or(NavTarget::Type(*ty));
                if let Some(m) = self.kt_mapped(*ty) {
                    self.kt_builtin_nav(m.kotlin, Some((kind, target)));
                } else {
                    self.kt_class_ref_target(*ty, kind, target);
                }
            }
            JType::Array(elem) => match &**elem {
                JType::Prim(p) => self.out.w(super::types::prim_array(*p)),
                e => {
                    if self.ty_depth >= crate::MAX_TYPE_DEPTH {
                        self.mark_too_deep(None);
                        self.out
                            .w("/* dex-rs: type nesting too deep */ `dexrs$tooDeep`");
                        return;
                    }
                    self.ty_depth += 1;
                    self.kt_builtin("kotlin.Array");
                    self.out.w("<");
                    self.kt_class_literal_ty_nav(e, NavKind::TypeArg, None);
                    self.out.w(">");
                    self.ty_depth = self.ty_depth.saturating_sub(1);
                }
            },
            t => self.kt_ty_nav(t, KtNull::NotNull, kind),
        }
    }

    /// A function printed from its Kotlin declaration.
    fn kt_fun_from_meta(
        &mut self,
        c: &'a ClassAst,
        m: &'a MethodAst,
        k: &'a KotlinFunDecl,
        container: Container,
    ) {
        for a in &m.annotations {
            self.kt_annotation(a, None);
            self.out.nl();
        }
        let params: Vec<LocalId> = k
            .receiver_local
            .iter()
            .copied()
            .chain(k.params.iter().map(|p| p.local))
            .collect();
        let fixed: Vec<(LocalId, Box<str>)> = k
            .params
            .iter()
            .map(|p| {
                let name = m
                    .body
                    .locals
                    .get(p.local.index())
                    .and_then(|d| match &d.name_hint {
                        Some(crate::stmt::NameHint::User(u)) if super::is_kotlin_identifier(u) => {
                            Some(u.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| p.name.clone());
                (p.local, name)
            })
            .chain(k.receiver_local.map(|r| (r, "this".into())))
            .collect();
        let param_indices: Vec<(LocalId, u16)> = if self.out.local_nav_enabled() {
            let off = usize::from(k.receiver.is_some());
            k.params
                .iter()
                .enumerate()
                .filter_map(|(i, p)| u16::try_from(i + off).ok().map(|idx| (p.local, idx)))
                .collect()
        } else {
            Vec::new()
        };
        let defaults: Vec<&Expr> = k.params.iter().filter_map(|p| p.default.as_ref()).collect();
        self.kt_push_code(
            Some(m.id),
            &m.body.locals,
            &params,
            &param_indices,
            &m.body.stmts,
            &defaults,
            &fixed,
        );
        let can_jvm_name = !matches!(k.modifiers.modality, Modality::Open | Modality::Abstract)
            && !k.modifiers.flags.contains(KFlags::OVERRIDE);
        let is_internal = k.modifiers.visibility == KVisibility::Internal;
        let jvm_name = self.aliases.method_name(self.symbols, m.id);
        let has_explicit_jvm_name = k
            .modifiers
            .jvm
            .iter()
            .any(|j| matches!(j, JvmAnnotation::Name(_)));
        if &*k.name != jvm_name
            && !has_explicit_jvm_name
            && !is_auto_mangled_jvm_name(&k.name, jvm_name, is_internal)
        {
            // The JVM name the alias table renamed (`docs/KOTLIN.md` §5.1): an open or
            // override function whose own JVM name kotlinc mangles from the printed name
            // (§4.11) gets that name without `@JvmName`.
            let own = self.symbols.get_string(self.symbols.method(m.id).name);
            if can_jvm_name {
                self.out.w("@JvmName(");
                self.out.w(&super::expr::kt_quote_str(jvm_name));
                self.out.w(") ");
            } else if !own.is_some_and(|o| is_auto_mangled_jvm_name(&k.name, o, is_internal)) {
                self.kt_no_form(None, "JVM name on open/override function");
            }
        }
        let mut all_throws: Vec<JType> = Vec::new();
        for t in &m.throws {
            if !all_throws.contains(t) {
                all_throws.push(t.clone());
            }
        }
        for j in &k.modifiers.jvm {
            if let JvmAnnotation::Throws(ts) = j {
                for t in ts {
                    let jt = JType::class(*t);
                    if !all_throws.contains(&jt) {
                        all_throws.push(jt);
                    }
                }
            }
        }
        if container == Container::Statics && !k.modifiers.jvm.contains(&JvmAnnotation::Static) {
            let public = k.modifiers.visibility == KVisibility::Public;
            self.kt_jvm_static(
                c,
                &k.name,
                (&m.params, &m.body),
                public,
                m.access.is_native(),
            );
        }
        self.kt_throws(&all_throws);
        self.kt_modifiers(
            &k.modifiers,
            ModCtx::MemberNoThrows {
                has_body: !m.has_no_body(),
            },
        );
        self.out.w("fun ");
        if !k.type_params.is_empty() {
            self.kt_ktype_params(&k.type_params);
            self.out.w(" ");
        }
        if let Some(r) = &k.receiver {
            let paren = r.fun_type.is_some() && !(r.nullable || r.flexible);
            if paren {
                self.out.w("(");
            }
            self.kt_ktype(r);
            if paren {
                self.out.w(")");
            }
            self.out.w(".");
        }
        self.kt_ident_nav(&k.name, NavKind::DeclMethod, NavTarget::Method(m.id));
        self.out.w("(");
        for (i, p) in k.params.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            let pflags = self.env.kotlin_param_flags(m.id, i);
            if pflags.contains(KFlags::CROSSINLINE) {
                self.out.w("crossinline ");
            }
            if pflags.contains(KFlags::NOINLINE) {
                self.out.w("noinline ");
            }
            let unsafe_var = self.env.is_kotlin_param_unsafe_variance(m.id, i);
            self.kt_param_nav_opts(p, None, unsafe_var);
        }
        self.out.w(")");
        if !(k.ret.ty.is_void() && k.ret.fun_type.is_none()) {
            self.out.w(": ");
            self.kt_ktype(&k.ret);
        }
        self.kt_ktype_where(&k.type_params);
        let depth = self.frames.len();
        let label = super::names::is_kotlin_identifier(&k.name).then(|| k.name.clone());
        // A member without a receiver of its own (one printed in place inside an extension
        // function) keeps the enclosing receiver: its depth stops the member's own locals
        // printing as `this`, and a capture of it prints as `this@label`.
        let ret_local = match k.receiver_local {
            Some(l) => Some((l, depth, label)),
            None => self.ktp.this_local.clone(),
        };
        let saved = std::mem::replace(&mut self.ktp.this_local, ret_local);
        if !m.has_no_body() {
            self.out.w(" ");
            self.kt_method_body_block(m.id, &m.body.stmts);
        }
        self.ktp.this_local = saved;
        self.frames.pop();
    }

    /// `name: Type = default`, `vararg name: Type`.
    fn kt_param_nav(&mut self, p: &'a KParam, prop_nav: Option<(NavKind, NavTarget)>) {
        self.kt_param_nav_opts(p, prop_nav, false);
    }

    /// `name: [@UnsafeVariance ]Type = default`, `vararg name: Type`.
    fn kt_param_nav_opts(
        &mut self,
        p: &'a KParam,
        prop_nav: Option<(NavKind, NavTarget)>,
        unsafe_variance: bool,
    ) {
        if p.vararg {
            self.out.w("vararg ");
        }
        if let Some((kind, target)) = prop_nav.filter(|_| self.out.nav_enabled()) {
            let start = self.out.start();
            self.kt_local_name_decl(p.local);
            self.out.nav_span(start, kind, target);
        } else {
            self.kt_local_name_decl(p.local);
        }
        self.out.w(": ");
        if unsafe_variance {
            self.out.w("@UnsafeVariance ");
        }
        self.kt_ktype(&p.ty);
        if let Some(d) = &p.default {
            self.out.w(" = ");
            self.kt_expr(d, 0);
        }
    }

    /// A method printed in its JVM-faithful form (`docs/KOTLIN.md` §5.2).
    fn kt_fun_from_jvm(&mut self, c: &'a ClassAst, m: &'a MethodAst, container: Container) {
        for a in &m.annotations {
            self.kt_annotation(a, None);
            self.out.nl();
        }
        let params: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
        let param_indices: Vec<(LocalId, u16)> = if self.out.local_nav_enabled() {
            params
                .iter()
                .enumerate()
                .filter_map(|(i, &id)| u16::try_from(i).ok().map(|k| (id, k)))
                .collect()
        } else {
            Vec::new()
        };
        self.kt_push_code(
            Some(m.id),
            &m.body.locals,
            &params,
            &param_indices,
            &m.body.stmts,
            &[],
            &[],
        );
        let a = m.access;
        if a.is_static() {
            match container {
                Container::Class => self.kt_decl_no_form("static method outside an object"),
                Container::Statics => {
                    let name = self.aliases.method_name(self.symbols, m.id);
                    self.kt_jvm_static(c, name, (&m.params, &m.body), a.is_public(), a.is_native());
                }
                Container::Object => self.out.w("@JvmStatic "),
                Container::Facade => {}
            }
        }
        if a.is_declared_synchronized() || (a.is_synchronized() && a.is_native()) {
            self.out.w("@Synchronized ");
        }
        if a.is_strict() {
            self.out.w("@Strictfp ");
        }
        self.kt_throws(&m.throws);
        let interface = c.kind.is_interface();
        if a.is_private() {
            self.out.w("private ");
        } else if a.is_protected() {
            self.out.w("protected ");
        } else if !a.is_public() && !a.is_synthetic() && !interface {
            self.kt_no_form(None, "package-private method");
            self.out.w("internal ");
        }
        let overrides = self.env.is_override(m.id);
        let class_open = (c.kind == JClassKind::Class && !c.access.is_final())
            || (c.kind == JClassKind::Enum
                && (!c.access.is_final()
                    || c.enum_constants_in_order().any(|k| k.body().is_some())));
        if a.is_native() {
            self.out.w("external ");
        }
        if a.is_abstract() {
            if !interface {
                self.out.w("abstract ");
            }
        } else if overrides {
            if a.is_final() && class_open {
                self.out.w("final ");
            }
        } else if class_open && !a.is_final() && !a.is_private() && !a.is_static() {
            self.out.w("open ");
        }
        if overrides {
            self.out.w("override ");
        }
        self.out.w("fun ");
        if !m.type_params.is_empty() {
            self.kt_jtype_params(&m.type_params);
            self.out.w(" ");
        }
        let name = self
            .env
            .kotlin_method_rename(m.id)
            .unwrap_or_else(|| self.aliases.method_name(self.symbols, m.id));
        self.kt_ident_nav(name, NavKind::DeclMethod, NavTarget::Method(m.id));
        self.kt_jparams(&m.params, &m.body, a.is_varargs());
        if !m.ret.is_void() {
            self.out.w(": ");
            if let Some(kty) = self.env.override_ret(m.id) {
                self.kt_ktype(kty);
            } else if m.kotlin_ret_non_null
                || overrides
                    && name == "toString"
                    && m.params.is_empty()
                    && self.is_java_lang(Some(&m.ret), "String")
            {
                self.kt_ty(&m.ret, KtNull::NotNull);
            } else {
                self.kt_ty(&m.ret, KtNull::Nullable);
            }
        }
        self.kt_where(&m.type_params);
        if !m.has_no_body() {
            self.out.w(" ");
            self.kt_method_body_block(m.id, &m.body.stmts);
        }
        self.frames.pop();
    }

    /// `(a: T?, vararg b: U?)` for JVM parameters.
    fn kt_jparams(&mut self, params: &'a [JParam], body: &'a crate::stmt::Body, varargs: bool) {
        self.kt_marked_jparams(params, body, varargs, 0);
    }

    /// [`kt_jparams`](Self::kt_jparams) led by `markers` marker parameters
    /// ([`AliasTable::ctor_markers`](crate::AliasTable::ctor_markers)).
    fn kt_marked_jparams(
        &mut self,
        params: &'a [JParam],
        body: &'a crate::stmt::Body,
        varargs: bool,
        markers: u8,
    ) {
        self.out.w("(");
        for i in 0..markers {
            if i > 0 {
                self.out.w(", ");
            }
            self.out.w(&format!("`dexrs$marker{i}`: java.lang.Void?"));
        }
        let n = params.len();
        for (i, p) in params.iter().enumerate() {
            if i > 0 || markers > 0 {
                self.out.w(", ");
            }
            for a in &p.annotations {
                self.kt_annotation(a, None);
                self.out.w(" ");
            }
            let decl = body.local(p.local);
            let ty = decl.map_or(&JType::Null, |d| &d.ty);
            let var = varargs && i + 1 == n;
            if var {
                self.out.w("vararg ");
            }
            self.kt_local_name_decl(p.local);
            self.out.w(": ");
            match (decl.and_then(|d| d.kotlin.as_ref()), ty) {
                (Some(k), _) if !var => self.kt_ktype(&k.ty),
                (_, JType::Array(elem)) if var => match &**elem {
                    JType::Prim(_) => self.kt_ty(elem, KtNull::NotNull),
                    e => self.kt_ty(e, KtNull::Nullable),
                },
                (_, t) => self.kt_ty(t, KtNull::Nullable),
            }
        }
        self.out.w(")");
    }

    /// A method a pass synthesised, as a function (or a secondary constructor).
    pub(super) fn kt_synth_method_decl(
        &mut self,
        c: &'a ClassAst,
        m: &'a SynthMethodAst,
        container: Container,
    ) {
        let outer_member = self.member.replace(m.cause);
        let start = self.out.start();
        for text in &m.comments {
            self.kt_comment_lines(text);
        }
        let params: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
        self.kt_push_code(None, &m.body.locals, &params, &[], &m.body.stmts, &[], &[]);
        let a = m.access;
        if a.is_static() && !m.constructor {
            match container {
                Container::Class => self.kt_decl_no_form("static method outside an object"),
                Container::Statics => {
                    self.kt_jvm_static(c, &m.name, (&m.params, &m.body), a.is_public(), false);
                }
                Container::Object => self.out.w("@JvmStatic "),
                Container::Facade => {}
            }
        }
        self.access_kt(a);
        self.kt_throws(&m.throws);
        if m.constructor {
            self.out.w("constructor");
            let markers = self.synth_ctor_markers(c, m);
            self.kt_marked_jparams(&m.params, &m.body, a.is_varargs(), markers);
            let to_object = c
                .superclass
                .as_ref()
                .is_none_or(|s| self.is_java_lang(Some(s), "Object"));
            let mut rest: &'a [Stmt] = &m.body.stmts;
            if let Some(Stmt::CtorCall {
                kind,
                ctor,
                args,
                implicit,
                ..
            }) = m.body.stmts.first()
            {
                rest = m.body.stmts.get(1..).unwrap_or(&[]);
                if !(*implicit && to_object) {
                    self.out.w(" : ");
                    let kw = match kind {
                        CtorKind::Super => "super",
                        CtorKind::This => "this",
                    };
                    if let Some(target_m) = *ctor {
                        self.out
                            .w_nav(kw, NavKind::Call, NavTarget::Method(target_m));
                    } else {
                        self.out.w(kw);
                    }
                    let callee = match kind {
                        CtorKind::Super => c.superclass.as_ref().and_then(JType::class_id),
                        CtorKind::This => None,
                    };
                    self.kt_ctor_args(callee, *ctor, args);
                }
            }
            self.out.w(" ");
            self.kt_body_block(rest);
        } else {
            self.out.w("fun ");
            if !m.type_params.is_empty() {
                self.kt_jtype_params(&m.type_params);
                self.out.w(" ");
            }
            self.kt_ident(&m.name);
            self.kt_jparams(&m.params, &m.body, a.is_varargs());
            if !m.ret.is_void() {
                self.out.w(": ");
                self.kt_ty(&m.ret, KtNull::Nullable);
            }
            self.out.w(" ");
            self.kt_body_block(&m.body.stmts);
        }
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

    /// `<T : A, U>` from JVM type parameters (a second bound goes to `where`).
    fn kt_jtype_params(&mut self, tps: &[JTypeParam]) {
        if tps.is_empty() {
            return;
        }
        self.out.w("<");
        for (i, tp) in tps.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            self.kt_ident(&tp.name);
            if let [b] = tp.bounds.as_slice() {
                if !self.is_java_lang(Some(b), "Object") {
                    self.out.w(" : ");
                    self.kt_ty(b, KtNull::NotNull);
                }
            }
        }
        self.out.w(">");
    }

    /// ` where T : A, T : B` for JVM type parameters with several bounds.
    fn kt_where(&mut self, tps: &[JTypeParam]) {
        let mut first = true;
        for tp in tps {
            if tp.bounds.len() < 2 {
                continue;
            }
            for b in &tp.bounds {
                self.out.w(if first { " where " } else { ", " });
                first = false;
                self.kt_ident(&tp.name);
                self.out.w(" : ");
                self.kt_ty(b, KtNull::NotNull);
            }
        }
    }

    /// `<in T : A, reified U>` from Kotlin type parameters.
    fn kt_ktype_params(&mut self, tps: &[KTypeParam]) {
        if tps.is_empty() {
            return;
        }
        self.out.w("<");
        for (i, tp) in tps.iter().enumerate() {
            if i > 0 {
                self.out.w(", ");
            }
            if tp.reified {
                self.out.w("reified ");
            }
            match tp.variance {
                KVariance::Invariant => {}
                KVariance::In => self.out.w("in "),
                KVariance::Out => self.out.w("out "),
            }
            self.kt_ident(&tp.name);
            if let [b] = tp.bounds.as_slice() {
                self.out.w(" : ");
                self.kt_ktype(b);
            }
        }
        self.out.w(">");
    }

    fn kt_ktype_where(&mut self, tps: &[KTypeParam]) {
        let mut first = true;
        for tp in tps {
            if tp.bounds.len() < 2 {
                continue;
            }
            for b in &tp.bounds {
                self.out.w(if first { " where " } else { ", " });
                first = false;
                self.kt_ident(&tp.name);
                self.out.w(" : ");
                self.kt_ktype(b);
            }
        }
    }

    pub(in crate::print) fn kt_visibility(&mut self, v: KVisibility) {
        self.out.w(match v {
            KVisibility::Public => "",
            KVisibility::Internal => "internal ",
            KVisibility::Protected => "protected ",
            KVisibility::Private => "private ",
        });
    }

    /// The JVM annotations, visibility, modality and flags of a declaration.
    fn kt_modifiers(&mut self, m: &KModifiers, ctx: ModCtx) {
        let can_jvm_name = !matches!(m.modality, Modality::Open | Modality::Abstract)
            && !m.flags.contains(KFlags::OVERRIDE);
        self.kt_jvm_annotations(&m.jvm, can_jvm_name, ctx);
        self.kt_modifier_flags(m, ctx);
    }

    /// The JVM annotations of a declaration, `@JvmName` only when `can_jvm_name`.
    fn kt_jvm_annotations(&mut self, jvm: &[JvmAnnotation], can_jvm_name: bool, ctx: ModCtx) {
        for j in jvm {
            match j {
                JvmAnnotation::Static => self.out.w("@JvmStatic "),
                JvmAnnotation::Field => self.out.w("@JvmField "),
                JvmAnnotation::Overloads => self.out.w("@JvmOverloads "),
                JvmAnnotation::Inline => self.out.w("@JvmInline "),
                JvmAnnotation::Name(n) => {
                    if can_jvm_name {
                        self.out.w("@JvmName(");
                        self.out.w(&super::expr::kt_quote_str(n));
                        self.out.w(") ");
                    } else {
                        self.kt_no_form(None, "JVM name on open/override declaration");
                    }
                }
                JvmAnnotation::Synchronized => self.out.w("@Synchronized "),
                JvmAnnotation::Volatile => self.out.w("@Volatile "),
                JvmAnnotation::Transient => self.out.w("@Transient "),
                JvmAnnotation::Strictfp => self.out.w("@Strictfp "),
                JvmAnnotation::Throws(ts) => {
                    if !matches!(ctx, ModCtx::MemberNoThrows { .. }) && !ts.is_empty() {
                        self.out.w("@Throws(");
                        for (i, t) in ts.iter().enumerate() {
                            if i > 0 {
                                self.out.w(", ");
                            }
                            self.kt_class_literal_ty(&JType::class(*t));
                            self.out.w("::class");
                        }
                        self.out.w(") ");
                    }
                }
            }
        }
    }

    /// The visibility, modality and flags of a declaration.
    fn kt_modifier_flags(&mut self, m: &KModifiers, ctx: ModCtx) {
        let f = m.flags;
        if f.contains(KFlags::COMPOSABLE) {
            self.out.w("@");
            self.kt_compose_runtime("Composable");
            self.out.w(" ");
        }
        if !matches!(ctx, ModCtx::Class { is_local: true, .. }) {
            self.kt_visibility(m.visibility);
        }
        if f.contains(KFlags::EXTERNAL) {
            self.out.w("external ");
        }
        match m.modality {
            Modality::Final => {
                if f.contains(KFlags::OVERRIDE)
                    && matches!(ctx, ModCtx::Member | ModCtx::MemberNoThrows { .. })
                {
                    self.out.w("final ");
                }
            }
            Modality::Open => {
                if !f.contains(KFlags::OVERRIDE) {
                    self.out.w("open ");
                }
            }
            Modality::Abstract => {
                if !matches!(
                    ctx,
                    ModCtx::Class { is_iface: true, .. }
                        | ModCtx::MemberNoThrows { has_body: true }
                ) {
                    self.out.w("abstract ");
                }
            }
            Modality::Sealed => self.out.w("sealed "),
        }
        for (flag, word) in [
            (KFlags::OVERRIDE, "override "),
            (KFlags::LATEINIT, ""),
            (KFlags::TAILREC, "tailrec "),
            (KFlags::SUSPEND, "suspend "),
            (KFlags::INLINE, "inline "),
            (KFlags::INFIX, "infix "),
            (KFlags::OPERATOR, "operator "),
            (KFlags::INNER, "inner "),
            (KFlags::DATA, "data "),
            (KFlags::VALUE, "value "),
            (KFlags::CROSSINLINE, "crossinline "),
            (KFlags::NOINLINE, "noinline "),
        ] {
            if f.contains(flag) && !word.is_empty() {
                // `data object` prints `data` with its kind.
                if flag == KFlags::DATA
                    && matches!(
                        ctx,
                        ModCtx::Class {
                            is_data_obj: true,
                            ..
                        }
                    )
                {
                    continue;
                }
                self.out.w(word);
            }
        }
    }

    /// Writes an annotation (no line break), with use-site target `target` when given
    /// (`@field:A`).
    pub(in crate::print) fn kt_annotation(&mut self, a: &JAnnotation, target: Option<&str>) {
        self.out.w("@");
        if let Some(t) = target {
            self.out.w(t);
            self.out.w(":");
        }
        self.kt_annotation_body(a);
    }

    /// `Type(args)` of an annotation, without `@` (also a nested annotation's form).
    fn kt_annotation_body(&mut self, a: &JAnnotation) {
        self.kt_class_ref(a.ty);
        match a.elements.as_slice() {
            [] => {}
            [e] if &*e.name == "value"
                && !matches!(e.value, JElementValue::Array(_))
                && e.method.is_none_or(|m| self.aliases.method(m).is_none()) =>
            {
                self.out.w("(");
                self.kt_element_value(&e.value, &JType::Null);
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
                        self.kt_ident_nav(&name, NavKind::Call, NavTarget::Method(m));
                    } else {
                        self.kt_ident(&name);
                    }
                    self.out.w(" = ");
                    self.kt_element_value(&e.value, &JType::Null);
                }
                self.out.w(")");
            }
        }
    }

    /// An annotation argument: a constant, `X::class`, `E.X`, a nested annotation, `[..]`.
    fn kt_element_value(&mut self, v: &JElementValue, _ty: &JType) {
        if !self.enter() {
            self.out.w("/* dex-rs: nesting too deep */ `dexrs$tooDeep`");
            return;
        }
        match v {
            JElementValue::Lit(l) => self.kt_literal(l),
            JElementValue::Class(t) => {
                self.kt_class_literal_ty(t);
                self.out.w("::class");
            }
            JElementValue::Enum(f) => {
                if let Some(sym) = self.symbols.get_field(*f) {
                    self.kt_class_ref(sym.class);
                    self.out.w(".");
                }
                let name = self.aliases.field_name(self.symbols, *f);
                self.kt_ident_nav(name, NavKind::FieldRead, NavTarget::Field(*f));
            }
            JElementValue::Annotation(a) => self.kt_annotation_body(a),
            JElementValue::Array(items) => {
                self.out.w("[");
                for (i, x) in items.iter().enumerate() {
                    if i > 0 {
                        self.out.w(", ");
                    }
                    self.kt_element_value(x, &JType::Null);
                }
                self.out.w("]");
            }
            JElementValue::Raw(text) => {
                self.kt_marker(text);
            }
        }
        self.leave();
    }
}

/// The declaration navigation target of a Kotlin property (its backing field, else its
/// getter, else its setter).
fn prop_decl_nav(p: &PropertyAst) -> Option<(NavKind, NavTarget)> {
    if let Some(f) = p.field {
        Some((NavKind::DeclField, NavTarget::Field(f)))
    } else if let Some(g) = p.getter {
        Some((NavKind::DeclMethod, NavTarget::Method(g)))
    } else {
        p.setter
            .map(|s| (NavKind::DeclMethod, NavTarget::Method(s)))
    }
}

/// Where modifiers print.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ModCtx {
    /// A class header.
    Class {
        is_iface: bool,
        is_data_obj: bool,
        is_local: bool,
    },
    /// A member.
    Member,
    /// A member whose `@Throws` annotation has already been emitted (deduplicated).
    MemberNoThrows { has_body: bool },
}

/// Whether `jvm_name` is kotlinc's automatic mangling of `base_name`: `$<module>` for
/// `internal` members, `-<hash>` (optionally followed by `$<module>`) for value-class
/// signatures (`docs/KOTLIN.md` §5.1).
/// Whether the getter (`getter`) or setter of property `prop` with `modifiers`, named
/// `jvm_name` on the JVM, prints in Kotlin: its default name, a name kotlinc mangles itself
/// (`internal`), or a `@get:`/`@set:JvmName`, which an open, abstract or overriding property
/// cannot carry (`docs/KOTLIN.md` §5.1).
#[must_use]
pub fn kotlin_accessor_name_prints(
    modifiers: &KModifiers,
    prop: &str,
    jvm_name: &str,
    getter: bool,
    internal: bool,
) -> bool {
    let default_name = if getter {
        default_getter_name(prop)
    } else {
        default_setter_name(prop)
    };
    jvm_name == default_name
        || is_auto_mangled_jvm_name(&default_name, jvm_name, internal)
        || (!matches!(modifiers.modality, Modality::Open | Modality::Abstract)
            && !modifiers.flags.contains(KFlags::OVERRIDE))
}

fn is_auto_mangled_jvm_name(base_name: &str, jvm_name: &str, is_internal: bool) -> bool {
    let Some(rest) = jvm_name.strip_prefix(base_name) else {
        return false;
    };
    if let Some(after_dash) = rest.strip_prefix('-') {
        return !after_dash.is_empty();
    }
    if is_internal {
        if let Some(after_dollar) = rest.strip_prefix('$') {
            return !after_dollar.is_empty();
        }
    }
    false
}

/// Whether Kotlin's `JvmAbi` treats property name `prop` as using the `is`-prefix rule
/// (`isActive`, `is_a`, `is1`, not `island`).
fn starts_with_is_prefix(prop: &str) -> bool {
    prop.strip_prefix("is")
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| !c.is_ascii_lowercase())
}

/// Kotlin's default JVM getter name for property `prop` (`docs/KOTLIN.md` §5.1).
fn default_getter_name(prop: &str) -> String {
    if starts_with_is_prefix(prop) {
        prop.to_owned()
    } else {
        let mut out = String::with_capacity(prop.len() + 3);
        out.push_str("get");
        push_capitalized_ascii(&mut out, prop);
        out
    }
}

/// Kotlin's default JVM setter name for property `prop` (`docs/KOTLIN.md` §5.1).
fn default_setter_name(prop: &str) -> String {
    let mut out = String::with_capacity(prop.len() + 3);
    out.push_str("set");
    if let Some(rest) = prop
        .strip_prefix("is")
        .filter(|_| starts_with_is_prefix(prop))
    {
        out.push_str(rest);
    } else {
        push_capitalized_ascii(&mut out, prop);
    }
    out
}

fn push_capitalized_ascii(out: &mut String, s: &str) {
    let mut chars = s.chars();
    if let Some(first) = chars.next() {
        out.push(first.to_ascii_uppercase());
        out.push_str(chars.as_str());
    }
}

/// Unwraps the Java-only `if (true) { throw ...; }` guard that `stubs::fill` places in tier-3/4
/// constructors so kotlinc's definite-assignment analysis sees the unconditional `Nothing` exit.
fn unwrap_stub_guarded_throw(stmts: &[Stmt]) -> &[Stmt] {
    if let [Stmt::If { cond, then, else_ }] = stmts {
        if else_.is_empty()
            && matches!(
                cond.kind,
                crate::expr::ExprKind::Lit(crate::literal::Literal::Bool(true))
            )
            && matches!(then.as_slice(), [Stmt::Throw(_)])
        {
            return then;
        }
    }
    stmts
}
