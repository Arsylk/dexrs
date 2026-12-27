//! Navigation span tests for Java and Kotlin printing (`PrintOptions::nav`, `NavSpans`,
//! `KotlinOutput::file_nav`, and `AliasTable` rename provenance helpers).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests assert on units they built themselves"
)]

use super::common;

use common::World;
use dexrs_ast::{
    AliasTable, Body, ClassAlias, CtorKind, Expr, ExprKind, FieldAst, JAnnotation,
    JAnnotationElement, JClassKind, JElementValue, JEnumConstant, JParam, JRecordComponent,
    JRefQualifier, JType, JTypeArg, KArg, KBlock, KCall, KCatch, KClassKind, KModifiers, KParam,
    KType, KTypeArg, KVisibility, KotlinClassDecl, KotlinFunDecl, Literal, LocalDecl, LocalId,
    MemberAst, MemberKey, MethodAst, MethodKind, NavKind, NavSpans, NavTarget, PrimaryCtor,
    PrintContext, PropRef, PropertyAst, PropertyId, RefTarget, Stmt, SynthMethodAst, UnitAst,
    WhenArm, WhenCond, WhenExpr, WhenOrigin, WhenSubject, print_kotlin,
};
use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, ClassId};

fn utf16_slice(text: &str, start: u32, end: u32) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let s = start as usize;
    let e = end as usize;
    assert!(
        s < e && e <= units.len(),
        "invalid UTF-16 range [{s}, {e}) for text of {} UTF-16 units:\n{text}",
        units.len()
    );
    String::from_utf16(&units[s..e]).expect("UTF-16 slice must be valid UTF-16")
}

fn find_span(nav: &NavSpans, text: &str, kind: NavKind, target: NavTarget) -> Option<String> {
    nav.spans
        .iter()
        .find(|s| s.kind == kind && s.target == target)
        .map(|s| utf16_slice(text, s.start, s.end))
}

fn all_slices(nav: &NavSpans, text: &str, kind: NavKind, target: NavTarget) -> Vec<String> {
    nav.spans
        .iter()
        .filter(|s| s.kind == kind && s.target == target)
        .map(|s| utf16_slice(text, s.start, s.end))
        .collect()
}

fn assert_all_spans_non_empty_and_in_bounds(nav: &NavSpans, text: &str) {
    let total = text.encode_utf16().count() as u32;
    for s in &nav.spans {
        assert!(
            s.start < s.end && s.end <= total,
            "span {s:?} out of bounds (total UTF-16 = {total})"
        );
        let slice = utf16_slice(text, s.start, s.end);
        assert!(
            !slice.is_empty() && !slice.contains('\n'),
            "span {s:?} covers non-identifier {slice:?}"
        );
    }
}

#[test]
fn nav_false_produces_none_and_nav_true_keeps_text_and_source_map_byte_identical() {
    let mut w = World::new();
    let units = common::units::all(&mut w);
    for (name, unit) in &units {
        w.opts.nav = false;
        let java_off = w.print(unit);
        assert!(java_off.nav.is_none(), "{name}: nav=false must return None");

        w.opts.nav = true;
        let java_on = w.print(unit);
        let nav_on = java_on.nav.as_ref().expect("nav=true must return Some");
        assert_eq!(
            java_on.text, java_off.text,
            "{name}: nav=true must not alter Java text"
        );
        assert_eq!(
            java_on.source_map, java_off.source_map,
            "{name}: nav=true must not alter Java SourceMap"
        );
        assert_all_spans_non_empty_and_in_bounds(nav_on, &java_on.text);

        // Determinism: printing again yields identical nav spans.
        let java_on_2 = w.print(unit);
        assert_eq!(java_on.nav, java_on_2.nav, "{name}: Java nav deterministic");

        // Same invariants for Kotlin printing on the same units.
        w.opts.nav = false;
        let kt_ctx_off = PrintContext {
            symbols: &w.sym,
            aliases: &w.aliases,
            env: &w.env,
            options: &w.opts,
        };
        let kt_off = print_kotlin(unit, &kt_ctx_off);
        assert!(kt_off.nav.is_none());
        assert!(kt_off.file_nav().is_none());
        assert!(kt_off.import_targets.is_empty());

        w.opts.nav = true;
        let kt_ctx_on = PrintContext {
            symbols: &w.sym,
            aliases: &w.aliases,
            env: &w.env,
            options: &w.opts,
        };
        let kt_on = print_kotlin(unit, &kt_ctx_on);
        assert_eq!(kt_on.body, kt_off.body, "{name}: nav=true Kotlin body");
        assert_eq!(
            kt_on.file_text(),
            kt_off.file_text(),
            "{name}: nav=true Kotlin file_text"
        );
        assert_eq!(
            kt_on.source_map, kt_off.source_map,
            "{name}: nav=true Kotlin SourceMap"
        );
        let body_nav = kt_on.nav.as_ref().expect("nav=true Kotlin body nav");
        assert_all_spans_non_empty_and_in_bounds(body_nav, &kt_on.body);
        let file_nav = kt_on.file_nav().expect("nav=true Kotlin file_nav");
        assert_all_spans_non_empty_and_in_bounds(&file_nav, &kt_on.file_text());

        let kt_on_2 = print_kotlin(unit, &kt_ctx_on);
        assert_eq!(kt_on.nav, kt_on_2.nav);
        assert_eq!(kt_on.file_nav(), kt_on_2.file_nav());
    }
}

#[test]
fn java_nav_covers_every_nav_kind_with_exact_utf16_identifier_slices() {
    let mut w = World::new();
    w.opts.nav = true;

    let cls_desc = "Lcom/app/Demo;";
    let helper_desc = "Lorg/ext/Helper;";
    let list_desc = "Ljava/util/List;";
    let io_desc = "Ljava/io/IOException;";
    let anno_desc = "Lorg/ext/Tag;";
    let enum_desc = "Lcom/app/Color;";
    let iface_desc = "Lorg/ext/Iface;";
    let base_desc = "Lorg/ext/Base;";

    let helper_ty = w.t(helper_desc);
    let list_ty = w.t(list_desc);
    let io_ty = w.t(io_desc);
    let anno_ty = w.t(anno_desc);
    let iface_ty = w.t(iface_desc);
    let base_ty = w.t(base_desc);

    let count_f = w.f(cls_desc, "count", "I");
    let red_f = w.f(enum_desc, "RED", enum_desc);
    let tag_val_m = w.m(anno_desc, "label", "()Ljava/lang/String;");
    let helper_ctor = w.m(helper_desc, "<init>", "()V");
    let helper_run = w.m(helper_desc, "run", "(I)V");
    let base_ctor = w.m(base_desc, "<init>", "()V");
    let demo_ctor = w.m(cls_desc, "<init>", "()V");
    let demo_work = w.m(cls_desc, "work", "(Ljava/lang/Object;)Ljava/util/List;");

    let mut cls = w.class(cls_desc, AccessFlags::PUBLIC);
    let cls_id = cls.id;
    cls.superclass = Some(JType::class(base_ty));
    cls.interfaces = vec![JType::class(iface_ty)];
    cls.annotations.push(JAnnotation {
        ty: anno_ty,
        elements: vec![
            JAnnotationElement {
                name: "label".into(),
                method: Some(tag_val_m),
                value: JElementValue::Lit(Literal::string("hi 😀")),
            },
            JAnnotationElement {
                name: "color".into(),
                method: None,
                value: JElementValue::Enum(red_f),
            },
            JAnnotationElement {
                name: "cls".into(),
                method: None,
                value: JElementValue::Class(JType::class(helper_ty)),
            },
        ],
    });
    cls.members.push(MemberAst::Field(FieldAst {
        id: count_f,
        access: AccessFlags::PRIVATE,
        ty: JType::INT,
        init: Some(Expr::lit(Literal::Int(1), JType::INT)),
        locals: Vec::new(),
        annotations: Vec::new(),
        comments: Vec::new(),
        hidden: None,
        kotlin_non_null: false,
    }));

    // Explicit constructor calling `super()` with `ctor: Some(base_ctor)`.
    let mut ctor_m = MethodAst::new(
        demo_ctor,
        MethodKind::Constructor,
        AccessFlags::PUBLIC,
        JType::VOID,
    );
    ctor_m.body.stmts.push(Stmt::CtorCall {
        kind: dexrs_ast::CtorKind::Super,
        outer: None,
        ctor: Some(base_ctor),
        args: Vec::new(),
        implicit: false,
    });
    cls.members.push(MemberAst::Method(ctor_m));

    // Method exercising every reference kind, after a surrogate-pair string literal ("😀").
    let obj_ty = w.j("Ljava/lang/Object;");
    let str_ty = w.j("Ljava/lang/String;");
    let list_of_helper = JType::Class {
        ty: list_ty,
        args: vec![JTypeArg::Type(JType::class(helper_ty))],
        outer: None,
    };
    let mut work = MethodAst::new(
        demo_work,
        MethodKind::Instance,
        AccessFlags::PUBLIC,
        list_of_helper.clone(),
    );
    work.throws = vec![JType::class(io_ty)];
    let p_obj = LocalId(0);
    let l_emoji = LocalId(1);
    let l_h = LocalId(2);
    let l_c = LocalId(3);
    let l_ex = LocalId(4);
    let l_arr = LocalId(5);
    let l_ref = LocalId(6);
    work.body.locals = vec![
        LocalDecl::param(obj_ty.clone()),
        LocalDecl::var(str_ty.clone()),
        LocalDecl::var(JType::class(helper_ty)),
        LocalDecl::var(JType::class(w.t("Ljava/lang/Class;"))),
        LocalDecl::var(JType::class(io_ty)),
        LocalDecl::var(JType::class(helper_ty).array_of()),
        LocalDecl::var(obj_ty.clone()),
    ];
    work.params = vec![JParam {
        local: p_obj,
        annotations: Vec::new(),
    }];

    let this_expr = Expr::synth(ExprKind::This, JType::class(cls.ty));
    let count_field_expr = Expr::synth(
        ExprKind::Field {
            obj: Some(Box::new(this_expr.clone())),
            field: count_f,
        },
        JType::INT,
    );

    work.body.stmts = vec![
        // Non-BMP emoji shifts UTF-16 code units vs UTF-8 bytes.
        Stmt::Declare {
            local: l_emoji,
            init: Some(w.string("😀😀")),
        },
        // FieldWrite: this.count = 2;
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(count_field_expr.clone()),
                op: None,
                value: Expr::lit(Literal::Int(2), JType::INT).into(),
            },
            JType::INT,
        )),
        // New (with ctor MethodId): Helper h = new Helper();
        Stmt::Declare {
            local: l_h,
            init: Some(Expr::synth(
                ExprKind::New {
                    outer: None,
                    ty: JType::class(helper_ty),
                    ctor: Some(helper_ctor),
                    args: Vec::new(),
                    body: None,
                },
                JType::class(helper_ty),
            )),
        },
        // Call + FieldRead: h.run(this.count);
        Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::local(l_h, JType::class(helper_ty)))),
                target: InvokeTarget::Method(helper_run),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: vec![count_field_expr],
            },
            JType::VOID,
        )),
        // InstanceOf + Cast: if (obj instanceof Helper) { ((Helper) obj).run(0); }
        Stmt::If {
            cond: Expr::synth(
                ExprKind::InstanceOf {
                    e: Box::new(Expr::local(p_obj, obj_ty.clone())),
                    ty: JType::class(helper_ty),
                },
                JType::BOOLEAN,
            ),
            then: vec![Stmt::Expr(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(Expr::synth(
                        ExprKind::Cast {
                            ty: JType::class(helper_ty),
                            e: Box::new(Expr::local(p_obj, obj_ty.clone())),
                        },
                        JType::class(helper_ty),
                    ))),
                    target: InvokeTarget::Method(helper_run),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: vec![Expr::lit(Literal::Int(0), JType::INT)],
                },
                JType::VOID,
            ))],
            else_: Vec::new(),
        },
        // ClassLit: Class c = Helper.class;
        Stmt::Declare {
            local: l_c,
            init: Some(Expr::synth(
                ExprKind::ClassLit(JType::class(helper_ty)),
                JType::class(w.t("Ljava/lang/Class;")),
            )),
        },
        // NewArray: Helper[] arr = new Helper[1];
        Stmt::Declare {
            local: l_arr,
            init: Some(Expr::synth(
                ExprKind::NewArray {
                    ty: JType::class(helper_ty).array_of(),
                    dims: vec![Expr::lit(Literal::Int(1), JType::INT)],
                    init: None,
                },
                JType::class(helper_ty).array_of(),
            )),
        },
        // MethodRef: Object ref = Helper::new;
        Stmt::Declare {
            local: l_ref,
            init: Some(Expr::synth(
                ExprKind::MethodRef {
                    qualifier: JRefQualifier::Type(JType::class(helper_ty)),
                    method: Some(helper_ctor),
                    type_args: Vec::new(),
                },
                obj_ty.clone(),
            )),
        },
        // Try/Catch: try { } catch (IOException ex) { }
        Stmt::Try {
            resources: Vec::new(),
            body: Vec::new(),
            catches: vec![dexrs_ast::CatchClause {
                types: vec![JType::class(io_ty)],
                param: l_ex,
                body: Vec::new(),
            }],
            finally: None,
        },
        Stmt::Return(Some(Expr::lit(Literal::Null, list_of_helper))),
    ];
    cls.members.push(MemberAst::Method(work));

    // Also include a nested enum and record in the unit to test DeclField on enum constant & record component.
    let mut en = w.class(enum_desc, AccessFlags::PUBLIC | AccessFlags::ENUM);
    en.kind = JClassKind::Enum;
    en.enum_constants.push(JEnumConstant {
        field: red_f,
        args: Vec::new(),
        locals: Vec::new(),
        body: None,
        annotations: Vec::new(),
        comments: Vec::new(),
    });
    let en_id = en.id;

    let rec_desc = "Lcom/app/Pair;";
    let rec_x = w.f(rec_desc, "x", "I");
    let mut rec = w.class(rec_desc, AccessFlags::PUBLIC | AccessFlags::FINAL);
    rec.kind = JClassKind::Record;
    rec.record_components.push(JRecordComponent {
        field: rec_x,
        ty: JType::INT,
        varargs: false,
        annotations: Vec::new(),
    });
    let rec_id = rec.id;

    cls.members.push(MemberAst::Class(en_id));
    cls.members.push(MemberAst::Class(rec_id));

    let unit = UnitAst {
        top: cls_id,
        classes: vec![cls, en, rec],
        kotlin: None,
    };

    let out = w.print(&unit);
    let nav = out.nav.as_ref().expect("nav must be Some");
    let text = &out.text;
    assert_all_spans_non_empty_and_in_bounds(nav, text);

    // Every single NavKind checked for exact UTF-16 identifier slice:
    assert_eq!(
        find_span(nav, text, NavKind::Import, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Import, NavTarget::Type(list_ty)).as_deref(),
        Some("List")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclClass, NavTarget::Class(cls_id)).as_deref(),
        Some("Demo")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclClass, NavTarget::Class(en_id)).as_deref(),
        Some("Color")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclClass, NavTarget::Class(rec_id)).as_deref(),
        Some("Pair")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclField, NavTarget::Field(count_f)).as_deref(),
        Some("count")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclField, NavTarget::Field(red_f)).as_deref(),
        Some("RED")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclField, NavTarget::Field(rec_x)).as_deref(),
        Some("x")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclMethod, NavTarget::Method(demo_ctor)).as_deref(),
        Some("Demo")
    );
    assert_eq!(
        find_span(nav, text, NavKind::DeclMethod, NavTarget::Method(demo_work)).as_deref(),
        Some("work")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Call, NavTarget::Method(base_ctor)).as_deref(),
        Some("super")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Call, NavTarget::Method(helper_run)).as_deref(),
        Some("run")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Call, NavTarget::Method(tag_val_m)).as_deref(),
        Some("label")
    );
    assert_eq!(
        find_span(nav, text, NavKind::FieldWrite, NavTarget::Field(count_f)).as_deref(),
        Some("count")
    );
    assert_eq!(
        find_span(nav, text, NavKind::FieldRead, NavTarget::Field(count_f)).as_deref(),
        Some("count")
    );
    assert_eq!(
        find_span(nav, text, NavKind::FieldRead, NavTarget::Field(red_f)).as_deref(),
        Some("RED")
    );
    assert_eq!(
        all_slices(nav, text, NavKind::New, NavTarget::Method(helper_ctor)),
        vec!["Helper", "new"]
    );
    assert_eq!(
        find_span(nav, text, NavKind::New, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Cast, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        find_span(nav, text, NavKind::InstanceOf, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        all_slices(nav, text, NavKind::ClassLit, NavTarget::Type(helper_ty)),
        vec!["Helper", "Helper"]
    );
    assert_eq!(
        find_span(nav, text, NavKind::Catch, NavTarget::Type(io_ty)).as_deref(),
        Some("IOException")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Type, NavTarget::Type(base_ty)).as_deref(),
        Some("Base")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Type, NavTarget::Type(iface_ty)).as_deref(),
        Some("Iface")
    );
    assert_eq!(
        find_span(nav, text, NavKind::Type, NavTarget::Type(anno_ty)).as_deref(),
        Some("Tag")
    );
    assert_eq!(
        find_span(nav, text, NavKind::TypeArg, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
}

#[test]
fn kotlin_nav_covers_every_nav_kind_including_properties_and_file_imports() {
    let mut w = World::new();
    w.opts.nav = true;

    let cls_desc = "Lcom/app/KtDemo;";
    let helper_desc = "Lorg/ext/Helper;";
    let io_desc = "Ljava/io/IOException;";
    let list_desc = "Ljava/util/List;";
    let other_desc = "Lorg/ext/Other;";

    let helper_ty = w.t(helper_desc);
    let io_ty = w.t(io_desc);
    let list_ty = w.t(list_desc);
    let other_ty = w.t(other_desc);

    let prop_f = w.f(cls_desc, "value", "I");
    let prop_get = w.m(cls_desc, "getValue", "()I");
    let prop_set = w.m(cls_desc, "setValue", "(I)V");
    let cross_f = w.f(other_desc, "extVal", "I");
    let helper_ctor = w.m(helper_desc, "<init>", "()V");
    let helper_ping = w.m(helper_desc, "ping", "(I)V");
    let java_get_name = w.m(helper_desc, "getName", "()Ljava/lang/String;");
    let java_set_name = w.m(helper_desc, "setName", "(Ljava/lang/String;)V");
    let str_len = w.m("Ljava/lang/String;", "length", "()I");
    let ctor_id = w.m(cls_desc, "<init>", "(I)V");
    let work_id = w.m(cls_desc, "work", "(Ljava/lang/Object;)Ljava/util/List;");

    let mut cls = w.class(cls_desc, AccessFlags::PUBLIC | AccessFlags::FINAL);
    let cls_id = cls.id;

    let prop_id = PropertyId {
        class: cls_id,
        index: 0,
    };
    let cross_prop_id = PropertyId {
        class: ClassId(99),
        index: 0,
    };
    w.env.add_kotlin_property(cross_prop_id, "extVal");
    w.env.add_kotlin_property_owner(cross_prop_id, other_ty);
    w.env
        .add_kotlin_property_members(cross_prop_id, Some(cross_f), None, None);

    let prop = PropertyAst {
        name: "value".into(),
        ty: KType::not_null(JType::INT),
        mutable: true,
        constant: false,
        lateinit: false,
        jvm_field: false,
        modifiers: KModifiers::default(),
        annotations: Vec::new(),
        field: Some(prop_f),
        getter: Some(prop_get),
        setter: Some(prop_set),
        init: None,
        delegate: None,
        get_body: None,
        set_body: None,
        setter_access: None,
    };
    let p_init_local = LocalId(0);
    cls.kotlin = Some(Box::new(KotlinClassDecl {
        kind: KClassKind::Class,
        modifiers: KModifiers::default(),
        type_params: Vec::new(),
        primary: Some(PrimaryCtor {
            ctor: ctor_id,
            visibility: dexrs_ast::KVisibility::Public,
            params: vec![KParam {
                local: p_init_local,
                name: "value".into(),
                ty: KType::not_null(JType::INT),
                vararg: false,
                default: None,
            }],
            property: vec![Some(0)],
            delegation: None,
            jvm: Vec::new(),
        }),
        supertypes: Vec::new(),
        properties: vec![prop],
        init_order: Vec::new(),
        locals: vec![LocalDecl::param(JType::INT)],
        companion: None,
    }));

    let obj_ty = w.j("Ljava/lang/Object;");
    let str_ty = w.j("Ljava/lang/String;");
    let list_kty = KType {
        ty: JType::class(list_ty),
        nullable: false,
        flexible: false,
        mutable: false,
        args: vec![KTypeArg::Type(KType::not_null(JType::class(helper_ty)))],
        fun_type: None,
    };

    let p_arg = LocalId(0);
    let l_emoji = LocalId(1);
    let l_h = LocalId(2);
    let l_ex = LocalId(3);
    let l_ref = LocalId(4);
    let mut work = MethodAst::new(
        work_id,
        MethodKind::Instance,
        AccessFlags::PUBLIC,
        JType::class(list_ty),
    );
    work.throws = vec![JType::class(io_ty)];
    work.body.locals = vec![
        LocalDecl::param(obj_ty.clone()),
        LocalDecl::var(str_ty.clone()),
        LocalDecl::var(JType::class(helper_ty)),
        LocalDecl::var(JType::class(io_ty)),
        LocalDecl::var(obj_ty.clone()),
    ];
    work.params = vec![JParam {
        local: p_arg,
        annotations: Vec::new(),
    }];
    work.kotlin = Some(Box::new(KotlinFunDecl {
        name: "work".into(),
        modifiers: KModifiers::default(),
        type_params: Vec::new(),
        receiver: None,
        receiver_local: None,
        params: vec![KParam {
            local: p_arg,
            name: "arg".into(),
            ty: KType::nullable(obj_ty.clone()),
            vararg: false,
            default: None,
        }],
        ret: list_kty,
    }));

    let this_expr = Expr::synth(ExprKind::This, JType::class(cls.ty));
    let prop_read = Expr::synth(
        ExprKind::PropertyRead {
            recv: Some(Box::new(this_expr.clone())),
            prop: PropRef::Kotlin(prop_id),
        },
        JType::INT,
    );
    let cross_prop_read = Expr::synth(
        ExprKind::PropertyRead {
            recv: None,
            prop: PropRef::Kotlin(cross_prop_id),
        },
        JType::INT,
    );
    let java_prop = Expr::synth(
        ExprKind::PropertyRead {
            recv: Some(Box::new(Expr::local(l_h, JType::class(helper_ty)))),
            prop: PropRef::JavaGetter {
                get: java_get_name,
                set: Some(java_set_name),
            },
        },
        str_ty.clone(),
    );

    work.body.stmts = vec![
        Stmt::Declare {
            local: l_emoji,
            init: Some(w.string("😀")),
        },
        // Kotlin property write + read: this.value = Other.extVal
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(prop_read.clone()),
                op: None,
                value: Box::new(cross_prop_read),
            },
            JType::VOID,
        )),
        // New: val h = Helper()
        Stmt::Declare {
            local: l_h,
            init: Some(Expr::synth(
                ExprKind::New {
                    outer: None,
                    ty: JType::class(helper_ty),
                    ctor: Some(helper_ctor),
                    args: Vec::new(),
                    body: None,
                },
                JType::class(helper_ty),
            )),
        },
        // KCall + Kotlin property read: h.ping(this.value)
        Stmt::Expr(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: Some(Expr::local(l_h, JType::class(helper_ty))),
                target: helper_ping,
                kind: InvokeKind::Virtual,
                args: vec![KArg {
                    name: None,
                    param: 0,
                    value: prop_read,
                }],
                default: None,
                suspend: false,
                composable: false,
            })),
            JType::VOID,
        )),
        // Java synthetic property read & write: h.name = h.name
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(java_prop.clone()),
                op: None,
                value: Box::new(java_prop),
            },
            JType::VOID,
        )),
        // Mapped builtin property call: emoji.length
        Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::local(l_emoji, str_ty.clone()))),
                target: InvokeTarget::Method(str_len),
                kind: InvokeKind::Virtual,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::INT,
        )),
        // SafeCast + when is: (arg as? Helper)
        Stmt::Expr(Expr::synth(
            ExprKind::SafeCast {
                e: Box::new(Expr::local(p_arg, obj_ty.clone())),
                ty: Box::new(KType::not_null(JType::class(helper_ty))),
            },
            JType::class(helper_ty),
        )),
        // When with Is condition
        Stmt::Expr(Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: Some(WhenSubject {
                    binding: None,
                    e: Expr::local(p_arg, obj_ty.clone()),
                }),
                arms: vec![WhenArm {
                    conds: vec![WhenCond::Is {
                        ty: KType::not_null(JType::class(helper_ty)),
                        negated: false,
                    }],
                    body: KBlock {
                        stmts: Vec::new(),
                        value: Some(Box::new(Expr::synth(
                            ExprKind::ClassLit(JType::class(helper_ty)),
                            JType::class(w.t("Ljava/lang/Class;")),
                        ))),
                    },
                }],
                else_: None,
                exhaustive: None,
                origin: WhenOrigin::Chain,
            })),
            JType::VOID,
        )),
        // CallableRef to constructor: ::Helper
        Stmt::Declare {
            local: l_ref,
            init: Some(Expr::synth(
                ExprKind::CallableRef {
                    recv: None,
                    target: RefTarget::Ctor(helper_ctor),
                    origin: None,
                },
                obj_ty,
            )),
        },
        // TryExpr with catch
        Stmt::Expr(Expr::synth(
            ExprKind::TryExpr {
                body: Box::new(KBlock {
                    stmts: Vec::new(),
                    value: None,
                }),
                catches: vec![KCatch {
                    ty: JType::class(io_ty),
                    param: l_ex,
                    body: KBlock {
                        stmts: Vec::new(),
                        value: None,
                    },
                }],
                finally: None,
            },
            JType::VOID,
        )),
        Stmt::Return(Some(Expr::lit(Literal::Null, JType::class(list_ty)))),
    ];
    cls.members.push(MemberAst::Method(work));

    let unit = UnitAst {
        top: cls_id,
        classes: vec![cls],
        kotlin: None,
    };

    let ctx = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &w.opts,
    };
    let out = print_kotlin(&unit, &ctx);
    let text = out.file_text();
    let nav = out.file_nav().expect("file_nav must be Some");
    assert_all_spans_non_empty_and_in_bounds(&nav, &text);

    // Imports in file_nav:
    assert_eq!(
        find_span(&nav, &text, NavKind::Import, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Import, NavTarget::Type(io_ty)).as_deref(),
        Some("IOException")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Import, NavTarget::Type(other_ty)).as_deref(),
        Some("Other")
    );
    // Declarations:
    assert_eq!(
        find_span(&nav, &text, NavKind::DeclClass, NavTarget::Class(cls_id)).as_deref(),
        Some("KtDemo")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::DeclField, NavTarget::Field(prop_f)).as_deref(),
        Some("value")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::DeclMethod, NavTarget::Method(work_id)).as_deref(),
        Some("work")
    );
    // Properties, calls, mapped builtins:
    assert_eq!(
        find_span(&nav, &text, NavKind::FieldWrite, NavTarget::Field(prop_f)).as_deref(),
        Some("value")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::FieldRead, NavTarget::Field(prop_f)).as_deref(),
        Some("value")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::FieldRead, NavTarget::Field(cross_f)).as_deref(),
        Some("extVal")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(helper_ping)).as_deref(),
        Some("ping")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(java_get_name)).as_deref(),
        Some("name")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(java_set_name)).as_deref(),
        Some("name")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(str_len)).as_deref(),
        Some("length")
    );
    // New, Cast, InstanceOf, ClassLit, Catch, Type, TypeArg:
    assert_eq!(
        all_slices(&nav, &text, NavKind::New, NavTarget::Method(helper_ctor)),
        vec!["Helper", "Helper"]
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Cast, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::InstanceOf, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::ClassLit, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::ClassLit, NavTarget::Type(io_ty)).as_deref(),
        Some("IOException")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Catch, NavTarget::Type(io_ty)).as_deref(),
        Some("IOException")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Type, NavTarget::Type(list_ty)).as_deref(),
        Some("List")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::TypeArg, NavTarget::Type(helper_ty)).as_deref(),
        Some("Helper")
    );
}

#[test]
fn alias_table_rename_accessors_report_only_renamed_entries() {
    let mut w = World::new();
    let ty_renamed = w.t("La/b;");
    let ty_nested_only = w.t("La/Outer$Inner;");
    let ty_outer = w.t("La/Outer;");
    let f_renamed = w.f("La/b;", "x", "I");
    let f_plain = w.f("La/b;", "y", "I");
    let m_renamed = w.m("La/b;", "a", "()V");
    let m_plain = w.m("La/b;", "b", "()V");

    let mut aliases = AliasTable::new();
    assert!(aliases.is_empty());
    aliases.set_class(ty_renamed, ClassAlias::top_level("a", "C0").renamed("a.b"));
    aliases.set_class(ty_nested_only, ClassAlias::member("a", ty_outer, "Inner"));
    aliases.rename_field(f_renamed, "f0", "x");
    aliases.rename_method(m_renamed, "m0", "a");
    assert!(!aliases.is_empty());

    assert_eq!(aliases.class_rename(ty_renamed), Some(("C0", "a.b")));
    assert_eq!(aliases.class_rename(ty_nested_only), None);
    assert_eq!(aliases.class_rename(ty_outer), None);
    assert_eq!(aliases.field_rename(f_renamed), Some(("f0", "x")));
    assert_eq!(aliases.field_rename(f_plain), None);
    assert_eq!(aliases.method_rename(m_renamed), Some(("m0", "a")));
    assert_eq!(aliases.method_rename(m_plain), None);
}

#[test]
fn empty_ident_at_line_start_keeps_java_text_and_source_map_identical_with_nav() {
    let mut w = World::new();
    let enum_desc = "Lcom/app/E;";
    let tag_ty = w.t("Lcom/app/Tag;");
    let empty_f = w.f(enum_desc, "", enum_desc);

    let mut en = w.class(enum_desc, AccessFlags::PUBLIC | AccessFlags::ENUM);
    en.kind = JClassKind::Enum;
    en.enum_constants.push(JEnumConstant {
        field: empty_f,
        args: Vec::new(),
        locals: Vec::new(),
        body: None,
        annotations: vec![JAnnotation {
            ty: tag_ty,
            elements: Vec::new(),
        }],
        comments: Vec::new(),
    });
    let unit = UnitAst {
        top: en.id,
        classes: vec![en],
        kotlin: None,
    };

    w.opts.nav = false;
    let off = w.print(&unit);
    w.opts.nav = true;
    let on = w.print(&unit);

    assert_eq!(on.text, off.text);
    assert_eq!(on.source_map, off.source_map);
    let nav = on.nav.as_ref().expect("nav=true must return Some");
    assert_all_spans_non_empty_and_in_bounds(nav, &on.text);
}

#[test]
fn java_colliding_import_strings_are_deterministic_and_keep_both_targets() {
    let mut w = World::new();
    w.opts.nav = true;

    let cls_desc = "Lcom/app/Holder;";
    let ty_dotted_simple = w.t("La/b.C;");
    let ty_nested_pkg = w.t("La/b/C;");
    let f1 = w.f(cls_desc, "f1", "La/b.C;");
    let f2 = w.f(cls_desc, "f2", "La/b/C;");

    let mut cls = w.class(cls_desc, AccessFlags::PUBLIC);
    cls.members.push(MemberAst::Field(FieldAst {
        id: f1,
        access: AccessFlags::PUBLIC,
        ty: JType::class(ty_dotted_simple),
        init: None,
        locals: Vec::new(),
        annotations: Vec::new(),
        comments: Vec::new(),
        hidden: None,
        kotlin_non_null: false,
    }));
    cls.members.push(MemberAst::Field(FieldAst {
        id: f2,
        access: AccessFlags::PUBLIC,
        ty: JType::class(ty_nested_pkg),
        init: None,
        locals: Vec::new(),
        annotations: Vec::new(),
        comments: Vec::new(),
        hidden: None,
        kotlin_non_null: false,
    }));
    let unit = UnitAst {
        top: cls.id,
        classes: vec![cls],
        kotlin: None,
    };

    let first = w.print(&unit);
    let first_nav = first.nav.as_ref().expect("nav must be Some");
    let first_imports: Vec<NavTarget> = first_nav
        .spans
        .iter()
        .filter(|s| s.kind == NavKind::Import)
        .map(|s| s.target)
        .collect();
    assert_eq!(
        first_imports,
        vec![
            NavTarget::Type(ty_dotted_simple),
            NavTarget::Type(ty_nested_pkg)
        ]
    );

    for _ in 0..50 {
        let out = w.print(&unit);
        assert_eq!(out.nav, first.nav);
    }
}

#[test]
fn kotlin_nav_covers_property_accessors_constructors_synth_ctor_and_outer_super() {
    let mut w = World::new();
    w.opts.nav = true;

    let outer_desc = "Lcom/app/Outer;";
    let base_desc = "Lcom/app/Base;";
    let cls_desc = "Lcom/app/Box;";

    let outer_ty = w.t(outer_desc);
    let base_ty = w.t(base_desc);
    let base_ctor = w.m(base_desc, "<init>", "()V");
    let outer_foo = w.m(outer_desc, "foo", "()V");

    let primary_ctor = w.m(cls_desc, "<init>", "(I)V");
    let secondary_ctor = w.m(cls_desc, "<init>", "()V");

    // 1. Backing-field-less var property with custom get() and set(value).
    let comp_get = w.m(cls_desc, "getComputed", "()I");
    let comp_set = w.m(cls_desc, "setComputed", "(I)V");
    // 2. Backing-field property with `private set` (no custom set body).
    let priv_f = w.f(cls_desc, "privSet", "I");
    let priv_get = w.m(cls_desc, "getPrivSet", "()I");
    let priv_set = w.m(cls_desc, "setPrivSet", "(I)V");
    // 3. Setter-only property (field: None, getter: None, setter: Some).
    let write_only_set = w.m(cls_desc, "setWriteOnly", "(I)V");
    let use_m = w.m(cls_desc, "useAll", "()V");

    let mut cls = w.class(cls_desc, AccessFlags::PUBLIC);
    let cls_id = cls.id;
    cls.superclass = Some(JType::class(base_ty));

    let computed_pid = PropertyId {
        class: cls_id,
        index: 0,
    };

    let mut get_body = Body::new();
    get_body
        .stmts
        .push(Stmt::Return(Some(Expr::lit(Literal::Int(7), JType::INT))));

    let mut set_body = Body::new();
    set_body.locals.push(LocalDecl::param(JType::INT));

    let computed_prop = PropertyAst {
        name: "computed".into(),
        ty: KType::not_null(JType::INT),
        mutable: true,
        constant: false,
        lateinit: false,
        jvm_field: false,
        modifiers: KModifiers::default(),
        annotations: Vec::new(),
        field: None,
        getter: Some(comp_get),
        setter: Some(comp_set),
        init: None,
        delegate: None,
        get_body: Some(get_body),
        set_body: Some(set_body),
        setter_access: None,
    };

    let priv_set_prop = PropertyAst {
        name: "privSet".into(),
        ty: KType::not_null(JType::INT),
        mutable: true,
        constant: false,
        lateinit: false,
        jvm_field: false,
        modifiers: KModifiers::default(),
        annotations: Vec::new(),
        field: Some(priv_f),
        getter: Some(priv_get),
        setter: Some(priv_set),
        init: Some(Expr::lit(Literal::Int(0), JType::INT)),
        delegate: None,
        get_body: None,
        set_body: None,
        setter_access: Some(KVisibility::Private),
    };

    let write_only_prop = PropertyAst {
        name: "writeOnly".into(),
        ty: KType::not_null(JType::INT),
        mutable: true,
        constant: false,
        lateinit: false,
        jvm_field: false,
        modifiers: KModifiers::default(),
        annotations: Vec::new(),
        field: None,
        getter: None,
        setter: Some(write_only_set),
        init: None,
        delegate: None,
        get_body: None,
        set_body: None,
        setter_access: None,
    };

    cls.kotlin = Some(Box::new(KotlinClassDecl {
        kind: KClassKind::Class,
        modifiers: KModifiers::default(),
        type_params: Vec::new(),
        primary: Some(PrimaryCtor {
            ctor: primary_ctor,
            visibility: KVisibility::Private,
            params: vec![KParam {
                local: LocalId(0),
                name: "x".into(),
                ty: KType::not_null(JType::INT),
                vararg: false,
                default: None,
            }],
            property: vec![None],
            delegation: None,
            jvm: Vec::new(),
        }),
        supertypes: vec![KType::not_null(JType::class(base_ty))],
        properties: vec![computed_prop, priv_set_prop, write_only_prop],
        init_order: Vec::new(),
        locals: vec![LocalDecl::param(JType::INT)],
        companion: None,
    }));

    // Secondary constructor delegating to primary constructor via `this(0)`.
    let mut sec_ctor = MethodAst::new(
        secondary_ctor,
        MethodKind::Constructor,
        AccessFlags::PUBLIC,
        JType::VOID,
    );
    sec_ctor.body.stmts.push(Stmt::CtorCall {
        kind: CtorKind::This,
        outer: None,
        ctor: Some(primary_ctor),
        args: vec![Expr::lit(Literal::Int(0), JType::INT)],
        implicit: false,
    });
    cls.members.push(MemberAst::Method(sec_ctor));

    // Synthesized secondary constructor delegating to `super()`.
    let mut synth_body = Body::new();
    synth_body.stmts.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(base_ctor),
        args: Vec::new(),
        implicit: false,
    });
    cls.members.push(MemberAst::Synth(SynthMethodAst {
        name: SynthMethodAst::CONSTRUCTOR_NAME.into(),
        cause: MemberKey::Class(cls_id),
        access: AccessFlags::PUBLIC,
        type_params: Vec::new(),
        ret: JType::VOID,
        params: Vec::new(),
        throws: Vec::new(),
        body: synth_body,
        comments: Vec::new(),
        constructor: true,
    }));

    // Method calling `this.computed = this.computed`, `super@Outer.foo()`, and ExternCall `super@Outer.bar()`.
    let mut use_fn = MethodAst::new(
        use_m,
        MethodKind::Instance,
        AccessFlags::PUBLIC,
        JType::VOID,
    );
    let this_expr = Expr::synth(ExprKind::This, JType::class(cls.ty));
    let comp_expr = Expr::synth(
        ExprKind::PropertyRead {
            recv: Some(Box::new(this_expr)),
            prop: PropRef::Kotlin(computed_pid),
        },
        JType::INT,
    );
    use_fn.body.stmts = vec![
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(comp_expr.clone()),
                op: None,
                value: Box::new(comp_expr),
            },
            JType::VOID,
        )),
        Stmt::Expr(Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(Expr::synth(
                    ExprKind::OuterSuper(outer_ty),
                    JType::class(outer_ty),
                ))),
                target: InvokeTarget::Method(outer_foo),
                kind: InvokeKind::Super,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::VOID,
        )),
        Stmt::Expr(Expr::synth(
            ExprKind::ExternCall {
                class: outer_ty,
                name: "bar".into(),
                descriptor: "()V".into(),
                kind: InvokeKind::Super,
                recv: Some(Box::new(Expr::synth(
                    ExprKind::OuterSuper(outer_ty),
                    JType::class(outer_ty),
                ))),
                args: Vec::new(),
                type_args: Vec::new(),
            },
            JType::VOID,
        )),
    ];
    cls.members.push(MemberAst::Method(use_fn));

    let unit = UnitAst {
        top: cls_id,
        classes: vec![cls],
        kotlin: None,
    };

    // Verify nav=false vs nav=true byte identity on text and source_map.
    w.opts.nav = false;
    let ctx_off = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &w.opts,
    };
    let kt_off = print_kotlin(&unit, &ctx_off);
    assert!(kt_off.nav.is_none());

    w.opts.nav = true;
    let ctx_on = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &w.opts,
    };
    let kt_on = print_kotlin(&unit, &ctx_on);
    assert_eq!(kt_on.file_text(), kt_off.file_text());
    assert_eq!(kt_on.source_map, kt_off.source_map);

    let text = kt_on.file_text();
    let nav = kt_on.file_nav().expect("file_nav must be Some");
    assert_all_spans_non_empty_and_in_bounds(&nav, &text);

    // Non-public primary constructor & secondary constructor both emit DeclMethod on "constructor".
    assert_eq!(
        find_span(
            &nav,
            &text,
            NavKind::DeclMethod,
            NavTarget::Method(primary_ctor)
        )
        .as_deref(),
        Some("constructor")
    );
    assert_eq!(
        find_span(
            &nav,
            &text,
            NavKind::DeclMethod,
            NavTarget::Method(secondary_ctor)
        )
        .as_deref(),
        Some("constructor")
    );
    // Secondary constructor `this(0)` and synthesized constructor `super()` emit Call spans.
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(primary_ctor)).as_deref(),
        Some("this")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(base_ctor)).as_deref(),
        Some("super")
    );

    // Backing-field-less property: DeclMethod on property name + `get` for getter, `set` for setter;
    // Call spans at read/write sites match those MethodIds.
    assert_eq!(
        all_slices(
            &nav,
            &text,
            NavKind::DeclMethod,
            NavTarget::Method(comp_get)
        ),
        vec!["computed", "get"]
    );
    assert_eq!(
        all_slices(
            &nav,
            &text,
            NavKind::DeclMethod,
            NavTarget::Method(comp_set)
        ),
        vec!["set"]
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(comp_get)).as_deref(),
        Some("computed")
    );
    assert_eq!(
        find_span(&nav, &text, NavKind::Call, NavTarget::Method(comp_set)).as_deref(),
        Some("computed")
    );

    // Property with backing field + `private set` emits DeclField on name and DeclMethod on `set`.
    assert_eq!(
        find_span(&nav, &text, NavKind::DeclField, NavTarget::Field(priv_f)).as_deref(),
        Some("privSet")
    );
    assert_eq!(
        find_span(
            &nav,
            &text,
            NavKind::DeclMethod,
            NavTarget::Method(priv_set)
        )
        .as_deref(),
        Some("set")
    );

    // Setter-only property falls back to setter DeclMethod on property name.
    assert_eq!(
        find_span(
            &nav,
            &text,
            NavKind::DeclMethod,
            NavTarget::Method(write_only_set)
        )
        .as_deref(),
        Some("writeOnly")
    );

    // Both `super@Outer.foo()` (Call) and `super@Outer.bar()` (ExternCall) emit Type on `Outer`.
    assert_eq!(
        all_slices(&nav, &text, NavKind::Type, NavTarget::Type(outer_ty)),
        vec!["Outer", "Outer"]
    );
}

#[test]
fn java_obscured_type_emits_nav_span_on_marker() {
    let mut w = World::new();
    let host_desc = "Lp/Host;";
    let obscured_desc = "Li0/d;";
    let conflict_desc = "Lp/Host$i0;";
    let inner_d_desc = "Lp/Host$d;";

    let cls_ty = w.t(host_desc);
    let obscured_ty = w.t(obscured_desc);
    let conflict_ty = w.t(conflict_desc);
    let inner_d_ty = w.t(inner_d_desc);
    let obscured_ctor = w.m(obscured_desc, "<init>", "()V");
    let f_id = w.f(host_desc, "f", obscured_desc);
    let m_id = w.m(host_desc, "make", "()V");

    let mut cls = w.class(host_desc, AccessFlags::PUBLIC);
    let cls_id = cls.id;
    let inner = w.class(conflict_desc, AccessFlags::PUBLIC);
    let inner_d = w.class(inner_d_desc, AccessFlags::PUBLIC);
    w.aliases.set_class(
        conflict_ty,
        ClassAlias {
            package: "p".into(),
            simple: "i0".into(),
            nesting: dexrs_ast::ClassNesting::Member,
            outer: Some(cls_ty),
            renamed_from: None,
        },
    );
    w.aliases.set_class(
        inner_d_ty,
        ClassAlias {
            package: "p".into(),
            simple: "d".into(),
            nesting: dexrs_ast::ClassNesting::Member,
            outer: Some(cls_ty),
            renamed_from: None,
        },
    );
    cls.members.push(MemberAst::Class(inner.id));
    cls.members.push(MemberAst::Class(inner_d.id));
    let mut f = FieldAst::new(f_id, AccessFlags::PUBLIC, JType::class(obscured_ty));
    f.init = Some(Expr::synth(
        ExprKind::New {
            outer: None,
            ty: JType::class(obscured_ty),
            ctor: Some(obscured_ctor),
            args: Vec::new(),
            body: None,
        },
        JType::class(obscured_ty),
    ));
    cls.members.push(MemberAst::Field(f));
    let mut m = MethodAst::new(m_id, MethodKind::Instance, AccessFlags::PUBLIC, JType::VOID);
    m.body.stmts.push(Stmt::Expr(Expr::synth(
        ExprKind::Cast {
            e: Box::new(Expr::lit(Literal::Null, JType::Null)),
            ty: JType::class(obscured_ty),
        },
        JType::class(obscured_ty),
    )));
    cls.members.push(MemberAst::Method(m));

    let unit = UnitAst {
        top: cls_id,
        classes: vec![cls, inner, inner_d],
        kotlin: None,
    };
    w.opts.nav = false;
    let out_off = w.print(&unit);
    assert!(out_off.nav.is_none());
    assert!(
        out_off.text.contains("dexrs$obscured"),
        "expected obscured marker in:\n{}",
        out_off.text
    );

    w.opts.nav = true;
    let out_on = w.print(&unit);
    assert_eq!(out_on.text, out_off.text);
    assert_eq!(out_on.source_map, out_off.source_map);
    let nav = out_on.nav.expect("nav must be Some");
    assert_all_spans_non_empty_and_in_bounds(&nav, &out_on.text);
    assert_eq!(
        find_span(
            &nav,
            &out_on.text,
            NavKind::Type,
            NavTarget::Type(obscured_ty)
        )
        .as_deref(),
        Some("dexrs$obscured")
    );
    assert_eq!(
        find_span(
            &nav,
            &out_on.text,
            NavKind::New,
            NavTarget::Method(obscured_ctor)
        )
        .as_deref(),
        Some("dexrs$obscured")
    );
    assert_eq!(
        find_span(
            &nav,
            &out_on.text,
            NavKind::Cast,
            NavTarget::Type(obscured_ty)
        )
        .as_deref(),
        Some("dexrs$obscured")
    );
}
