//! Integration tests for Phase 5 Stage D1 `dexrs-ast` seams:
//! - `NameHint::User` precedence and printing in Java and Kotlin
//! - `PrintOptions::local_nav` and `LocalNavSpan` exact UTF-16 ranges without altering `NavSpans`
//! - `UserComments` rendering in Java and Kotlin (classes, fields, methods, Kotlin properties,
//!   statement offsets, unmatched offset fallback, and multiline/bidi/Unicode-escape sanitization)

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests assert on units they built themselves"
)]

use super::common;

use std::sync::Arc;

use common::World;
use dexrs_ast::{
    Case, CaseLabel, Expr, ExprKind, FieldAst, JBinOp, JParam, JType, KClassKind, KInit,
    KModifiers, KParam, KType, KVisibility, KotlinClassDecl, KotlinFunDecl, Literal, LocalDecl,
    MAX_USER_COMMENT_BYTES, MemberAst, MethodAst, MethodKind, NameHint, PrimaryCtor, PrintContext,
    PrintOptions, PropertyAst, Provenance, Stmt, TemplatePart, UnitAst, UserComments, print_java,
    print_kotlin, sanitize_user_comment_lines,
};
use dexrs_model::{AccessFlags, ClassId, CodeUnit};

fn utf16_slice(text: &str, start: u32, end: u32) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let s = start as usize;
    let e = end as usize;
    assert!(
        s < e && e <= units.len(),
        "invalid UTF-16 range [{s}, {e}) for text of {} UTF-16 units:\n{text}",
        units.len()
    );
    String::from_utf16(&units[s..e]).expect("UTF-16 slice must be valid")
}

#[test]
fn name_hint_user_outranks_all_other_sources() {
    let user = NameHint::User("customArg".into());
    assert_eq!(user.source_rank(), 0);
    assert_eq!(user.text(), Some("customArg"));
    assert_eq!(user.dex(), None);
    assert!(user.source_rank() < NameHint::Metadata("m".into()).source_rank());
    assert!(user.source_rank() < NameHint::Dex(dexrs_model::StringId(0)).source_rank());
    assert!(user.source_rank() < NameHint::DebugMetadata("d".into()).source_rank());
    assert!(user.source_rank() < NameHint::Intrinsic("i".into()).source_rank());
    assert!(user.source_rank() < NameHint::ToString("t".into()).source_rank());
    assert!(user.source_rank() < NameHint::Proposed("p".into()).source_rank());
}

#[test]
fn local_nav_is_off_by_default_and_never_alters_text_or_nav_spans() {
    let mut w = World::new();
    let units = common::units::all(&mut w);
    for (name, unit) in &units {
        w.opts = PrintOptions {
            nav: true,
            local_nav: false,
            user_comments: None,
            ..PrintOptions::default()
        };
        let j_off = w.print(unit);
        assert!(
            j_off.local_nav.is_none(),
            "{name}: default local_nav is None"
        );

        w.opts.local_nav = true;
        let j_on = w.print(unit);
        assert_eq!(j_on.text, j_off.text, "{name}: Java text byte-identical");
        assert_eq!(
            j_on.source_map, j_off.source_map,
            "{name}: Java SourceMap identical"
        );
        assert_eq!(j_on.nav, j_off.nav, "{name}: Java NavSpans identical");
        let lnav = j_on
            .local_nav
            .as_ref()
            .expect("local_nav=true must return Some");
        for sp in lnav {
            let slice = utf16_slice(&j_on.text, sp.start, sp.end);
            assert!(
                !slice.is_empty() && !slice.contains('\n'),
                "{name}: invalid local slice {slice:?}"
            );
        }

        // Kotlin printing: same zero-impact invariant.
        w.opts.local_nav = false;
        let kt_ctx_off = PrintContext {
            symbols: &w.sym,
            aliases: &w.aliases,
            env: &w.env,
            options: &w.opts,
        };
        let kt_off = print_kotlin(unit, &kt_ctx_off);
        assert!(kt_off.local_nav.is_none());
        assert!(kt_off.file_local_nav().is_none());

        w.opts.local_nav = true;
        let kt_ctx_on = PrintContext {
            symbols: &w.sym,
            aliases: &w.aliases,
            env: &w.env,
            options: &w.opts,
        };
        let kt_on = print_kotlin(unit, &kt_ctx_on);
        assert_eq!(kt_on.body, kt_off.body, "{name}: Kotlin body identical");
        assert_eq!(
            kt_on.file_text(),
            kt_off.file_text(),
            "{name}: Kotlin file_text identical"
        );
        assert_eq!(kt_on.nav, kt_off.nav, "{name}: Kotlin NavSpans identical");
        assert_eq!(
            kt_on.file_nav(),
            kt_off.file_nav(),
            "{name}: Kotlin file_nav identical"
        );
        let kt_file_lnav = kt_on.file_local_nav().expect("Kotlin file_local_nav");
        let kt_text = kt_on.file_text();
        for sp in &kt_file_lnav {
            let slice = utf16_slice(&kt_text, sp.start, sp.end);
            assert!(
                !slice.is_empty() && !slice.contains('\n'),
                "{name}: invalid Kotlin local slice {slice:?}"
            );
        }
    }
}

#[test]
fn local_nav_records_exact_utf16_spans_params_locals_and_unicode() {
    let mut w = World::new();
    let cls_ty = w.t("Lcom/example/Demo;");
    let str_ty = w.t("Ljava/lang/String;");
    let mid = w.m(
        "Lcom/example/Demo;",
        "greet",
        "(Ljava/lang/String;)Ljava/lang/String;",
    );

    let mut m = MethodAst::new(
        mid,
        MethodKind::Static,
        AccessFlags::PUBLIC | AccessFlags::STATIC,
        JType::class(str_ty),
    );
    let p0 = m
        .body
        .add_local(LocalDecl::param(JType::class(str_ty)).user_named("userName"))
        .unwrap();
    let v1 = m
        .body
        .add_local(LocalDecl::var(JType::class(str_ty)).user_named("greeting"))
        .unwrap();
    m.params.push(JParam {
        local: p0,
        annotations: Vec::new(),
    });
    // Include surrogate-pair emoji before local uses to test UTF-16 offsets.
    let prefix =
        Expr::lit(Literal::Str("😀:".into()), JType::class(str_ty)).with_prov(Some(Provenance {
            method: mid,
            at: CodeUnit(0x04),
        }));
    let concat = Expr::new(
        ExprKind::Binary {
            op: JBinOp::Add,
            l: Box::new(prefix),
            r: Box::new(Expr::local(p0, JType::class(str_ty))),
        },
        JType::class(str_ty),
        Some(Provenance {
            method: mid,
            at: CodeUnit(0x08),
        }),
    );
    m.body.stmts.push(Stmt::Declare {
        local: v1,
        init: Some(concat),
    });
    m.body
        .stmts
        .push(Stmt::Return(Some(Expr::local(v1, JType::class(str_ty)))));

    let mut c = dexrs_ast::ClassAst::new(ClassId(0), cls_ty, AccessFlags::PUBLIC);
    c.members.push(MemberAst::Method(m));
    let unit = UnitAst::new(ClassId(0), vec![c]);

    let opts = PrintOptions {
        local_nav: true,
        ..PrintOptions::default()
    };
    let ctx = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &opts,
    };
    let jo = print_java(&unit, &ctx);
    let spans = jo.local_nav.as_ref().expect("Java local_nav");

    let p0_spans: Vec<_> = spans
        .iter()
        .filter(|s| s.method == mid && s.local == p0)
        .collect();
    assert_eq!(p0_spans.len(), 2, "param decl + use: {p0_spans:?}");
    assert!(p0_spans[0].is_decl && p0_spans[0].is_param && p0_spans[0].param_index == Some(0));
    assert!(!p0_spans[1].is_decl && p0_spans[1].is_param && p0_spans[1].param_index == Some(0));
    assert_eq!(p0_spans[0].ty, Some(str_ty));
    for sp in &p0_spans {
        assert_eq!(utf16_slice(&jo.text, sp.start, sp.end), "userName");
    }

    let v1_spans: Vec<_> = spans
        .iter()
        .filter(|s| s.method == mid && s.local == v1)
        .collect();
    assert_eq!(v1_spans.len(), 2, "local decl + return use: {v1_spans:?}");
    assert!(v1_spans[0].is_decl && !v1_spans[0].is_param && v1_spans[0].param_index.is_none());
    assert!(!v1_spans[1].is_decl);
    assert_eq!(v1_spans[0].def_at, Some(CodeUnit(0x04)));
    assert_eq!(v1_spans[0].ty, Some(str_ty));
    for sp in &v1_spans {
        assert_eq!(utf16_slice(&jo.text, sp.start, sp.end), "greeting");
    }

    // Also test Kotlin printing with a string template `$userName` and KotlinFunDecl override.
    let mut unit_kt = unit.clone();
    let m_kt = unit_kt.classes[0].method_mut(mid).unwrap();
    m_kt.kotlin = Some(Box::new(KotlinFunDecl {
        name: "greet".into(),
        modifiers: KModifiers::default(),
        type_params: Vec::new(),
        receiver: None,
        receiver_local: None,
        params: vec![KParam {
            name: "oldMetaName".into(),
            local: p0,
            ty: KType::not_null(JType::class(str_ty)),
            vararg: false,
            default: None,
        }],
        ret: KType::not_null(JType::class(str_ty)),
    }));
    m_kt.body.stmts[0] = Stmt::Declare {
        local: v1,
        init: Some(Expr::synth(
            ExprKind::StringTemplate(vec![
                TemplatePart::Text("😀:".into()),
                TemplatePart::Expr(Expr::local(p0, JType::class(str_ty))),
            ]),
            JType::class(str_ty),
        )),
    };

    let ko = print_kotlin(&unit_kt, &ctx);
    let kt_text = ko.file_text();
    assert!(
        kt_text.contains("fun greet(userName: String): String"),
        "NameHint::User must override KotlinFunDecl param name:\n{kt_text}"
    );
    assert!(
        kt_text.contains("\"$userName\"").not() && kt_text.contains("\"😀:$userName\""),
        "expected string template with $userName:\n{kt_text}"
    );
    let kt_lnav = ko.file_local_nav().expect("Kotlin file_local_nav");
    let kt_p0: Vec<_> = kt_lnav
        .iter()
        .filter(|s| s.method == mid && s.local == p0)
        .collect();
    assert_eq!(
        kt_p0.len(),
        2,
        "param decl + template $userName use: {kt_p0:?}"
    );
    for sp in &kt_p0 {
        assert_eq!(utf16_slice(&kt_text, sp.start, sp.end), "userName");
    }
}

trait BoolNot {
    fn not(self) -> bool;
}
impl BoolNot for bool {
    fn not(self) -> bool {
        !self
    }
}

#[test]
fn user_comments_render_in_java_and_kotlin_with_property_fallback_and_sanitization() {
    let mut w = World::new();
    let cls_ty = w.t("Lcom/example/Auth;");
    let str_ty = w.t("Ljava/lang/String;");
    let field_id = w.f("Lcom/example/Auth;", "token", "Ljava/lang/String;");
    let getter_id = w.m("Lcom/example/Auth;", "getToken", "()Ljava/lang/String;");
    let setter_id = w.m("Lcom/example/Auth;", "setToken", "(Ljava/lang/String;)V");
    let check_id = w.m("Lcom/example/Auth;", "check", "(I)Z");

    let mut m = MethodAst::new(
        check_id,
        MethodKind::Instance,
        AccessFlags::PUBLIC,
        JType::BOOLEAN,
    );
    let p0 = m.body.add_local(LocalDecl::param(JType::INT)).unwrap();
    m.params.push(JParam {
        local: p0,
        annotations: Vec::new(),
    });
    let cond = Expr::new(
        ExprKind::Binary {
            op: JBinOp::Gt,
            l: Box::new(Expr::local(p0, JType::INT)),
            r: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
        },
        JType::BOOLEAN,
        Some(Provenance {
            method: check_id,
            at: CodeUnit(0x04),
        }),
    );
    let ret_true = Expr::lit(Literal::Bool(true), JType::BOOLEAN).with_prov(Some(Provenance {
        method: check_id,
        at: CodeUnit(0x0a),
    }));
    m.body.stmts.push(Stmt::If {
        cond,
        then: vec![Stmt::Return(Some(ret_true))],
        else_: vec![Stmt::Return(Some(Expr::lit(
            Literal::Bool(false),
            JType::BOOLEAN,
        )))],
    });

    let mut c = dexrs_ast::ClassAst::new(ClassId(0), cls_ty, AccessFlags::PUBLIC);
    c.members.push(MemberAst::Field(FieldAst::new(
        field_id,
        AccessFlags::PRIVATE,
        JType::class(str_ty),
    )));
    c.members.push(MemberAst::Method(m));
    let unit_java = UnitAst::new(ClassId(0), vec![c]);

    let mut uc = UserComments::new();
    uc.set_class(
        ClassId(0),
        "Auth manager\r\nline2\u{2028}line3\u{202E}bidi\\u000a System.exit(0);",
    );
    uc.set_field(field_id, "Bearer token field");
    uc.set_method(check_id, "Validates input");
    uc.set_method(getter_id, "Getter note");
    uc.set_method(setter_id, "Setter note");
    uc.set_offset(check_id, CodeUnit(0x04), "Check positive");
    uc.set_offset(check_id, CodeUnit(0x0a), "Accept branch");
    // Unmatched (folded/elided) offset must render at the top of the method body.
    uc.set_offset(check_id, CodeUnit(0x99), "Folded constant note");

    let opts = PrintOptions {
        user_comments: Some(Arc::new(uc.clone())),
        ..PrintOptions::default()
    };
    let ctx = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &opts,
    };
    assert!(ctx.user_comments().is_some());
    let jo = print_java(&unit_java, &ctx);

    assert!(
        jo.text.contains(
            "// Auth manager\n// line2\n// line3bidi\\\\u000a System.exit(0);\npublic class Auth"
        ),
        "{}",
        jo.text
    );
    assert!(!jo.text.contains('\u{202E}'), "bidi must be stripped");
    assert!(!jo.text.contains('\u{2028}'), "LS must be split");
    assert!(
        jo.text
            .contains("// Bearer token field\n    private String token;"),
        "{}",
        jo.text
    );
    assert!(
        jo.text
            .contains("// Validates input\n    public boolean check"),
        "{}",
        jo.text
    );
    // Unmatched offset at top of method body before `if`.
    let body_pos = jo.text.find("public boolean check").unwrap();
    let folded_pos = jo.text[body_pos..].find("// Folded constant note").unwrap();
    let cond_pos = jo.text[body_pos..].find("// Check positive").unwrap();
    let if_pos = jo.text[body_pos..].find("if (").unwrap();
    let ret_comment_pos = jo.text[body_pos..].find("// Accept branch").unwrap();
    let ret_pos = jo.text[body_pos..].find("return true;").unwrap();
    assert!(
        folded_pos < cond_pos
            && cond_pos < if_pos
            && if_pos < ret_comment_pos
            && ret_comment_pos < ret_pos,
        "{}",
        jo.text
    );

    // Now test Kotlin printing with a PropertyAst that has backing field + getter + setter!
    let mut unit_kt = unit_java.clone();
    unit_kt.classes[0].members.remove(0); // property replaces raw field
    unit_kt.classes[0].kotlin = Some(Box::new(KotlinClassDecl {
        kind: KClassKind::Class,
        modifiers: KModifiers::default(),
        type_params: Vec::new(),
        primary: None,
        supertypes: Vec::new(),
        properties: vec![PropertyAst {
            name: "token".into(),
            ty: KType::nullable(JType::class(str_ty)),
            mutable: true,
            modifiers: KModifiers {
                visibility: KVisibility::Public,
                ..KModifiers::default()
            },
            field: Some(field_id),
            getter: Some(getter_id),
            setter: Some(setter_id),
            setter_access: None,
            init: None,
            delegate: None,
            get_body: None,
            set_body: None,
            annotations: Vec::new(),
            constant: false,
            lateinit: false,
            jvm_field: false,
        }],
        init_order: Vec::new(),
        locals: Vec::new(),
        companion: None,
    }));

    let ko = print_kotlin(&unit_kt, &ctx);
    let kt_text = ko.file_text();
    assert!(kt_text.contains("// Auth manager\n// line2\n"), "{kt_text}");
    assert!(
        kt_text.contains(
            "// Bearer token field\n    // Getter note\n    // Setter note\n    var token: String?"
        ),
        "Kotlin PropertyAst must render field + getter + setter comments:\n{kt_text}"
    );
    assert!(kt_text.contains("// Folded constant note\n"), "{kt_text}");
    assert!(kt_text.contains("// Check positive\n"), "{kt_text}");
    assert!(kt_text.contains("// Accept branch\n"), "{kt_text}");

    // 4 KiB sanitization cap.
    let huge = "a".repeat(MAX_USER_COMMENT_BYTES + 1000);
    let capped = sanitize_user_comment_lines(&huge);
    assert_eq!(capped.len(), 1);
    assert_eq!(capped[0].len(), MAX_USER_COMMENT_BYTES);
}

#[test]
fn kotlin_primary_ctor_init_and_property_offset_comments_with_and_without_init_block() {
    let mut w = World::new();
    let cls_ty = w.t("Lcom/example/InitDemo;");
    let field_id = w.f("Lcom/example/InitDemo;", "count", "I");
    let ctor_id = w.m("Lcom/example/InitDemo;", "<init>", "(I)V");
    let sink_id = w.m("Lcom/example/InitDemo;", "sink", "(I)V");

    let mut kd = KotlinClassDecl {
        kind: KClassKind::Class,
        modifiers: KModifiers::default(),
        type_params: Vec::new(),
        primary: Some(PrimaryCtor {
            ctor: ctor_id,
            visibility: KVisibility::Public,
            jvm: Vec::new(),
            params: Vec::new(),
            property: Vec::new(),
            delegation: None,
        }),
        supertypes: Vec::new(),
        properties: vec![PropertyAst {
            name: "count".into(),
            ty: KType::not_null(JType::INT),
            mutable: false,
            modifiers: KModifiers::default(),
            field: Some(field_id),
            getter: None,
            setter: None,
            setter_access: None,
            init: Some(
                Expr::lit(Literal::Int(7), JType::INT).with_prov(Some(Provenance {
                    method: ctor_id,
                    at: CodeUnit(0x04),
                })),
            ),
            delegate: None,
            get_body: None,
            set_body: None,
            annotations: Vec::new(),
            constant: false,
            lateinit: false,
            jvm_field: false,
        }],
        init_order: vec![
            KInit::Property(0),
            KInit::Block(vec![Stmt::Expr(Expr::new(
                ExprKind::Call {
                    kind: dexrs_ir::InvokeKind::Static,
                    target: dexrs_ir::InvokeTarget::Method(sink_id),
                    recv: None,
                    type_args: Vec::new(),
                    args: vec![Expr::lit(Literal::Int(42), JType::INT).with_prov(Some(
                        Provenance {
                            method: ctor_id,
                            at: CodeUnit(0x10),
                        },
                    ))],
                },
                JType::VOID,
                Some(Provenance {
                    method: ctor_id,
                    at: CodeUnit(0x12),
                }),
            ))]),
        ],
        locals: Vec::new(),
        companion: None,
    };

    let mut uc = UserComments::new();
    uc.set_offset(ctor_id, CodeUnit(0x04), "Property init note");
    uc.set_offset(ctor_id, CodeUnit(0x10), "Init block stmt note");
    uc.set_offset(ctor_id, CodeUnit(0x99), "Folded ctor note");

    let opts = PrintOptions {
        user_comments: Some(Arc::new(uc)),
        local_nav: true,
        ..PrintOptions::default()
    };
    let ctx = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &opts,
    };

    // Case 1: class WITH an `init` block -> unmatched offset comment goes to top of first `init`.
    let mut c_with_init = dexrs_ast::ClassAst::new(ClassId(0), cls_ty, AccessFlags::PUBLIC);
    c_with_init.kotlin = Some(Box::new(kd.clone()));
    let unit_with_init = UnitAst::new(ClassId(0), vec![c_with_init]);
    let ko = print_kotlin(&unit_with_init, &ctx);
    let text = ko.file_text();
    let prop_comment = text
        .find("// Property init note\n")
        .expect("property init offset comment must render");
    let prop_decl = text.find("val count: Int = 7").expect("property decl");
    let init_pos = text.find("init {").expect("init block");
    let folded_pos = text
        .find("// Folded ctor note\n")
        .expect("unmatched ctor offset comment must render");
    let stmt_comment = text
        .find("// Init block stmt note\n")
        .expect("init block statement offset comment must render");
    let sink_pos = text.find("sink(42)").expect("sink call");
    assert!(
        prop_comment < prop_decl
            && prop_decl < init_pos
            && init_pos < folded_pos
            && folded_pos < stmt_comment
            && stmt_comment < sink_pos,
        "unexpected comment order in:\n{text}"
    );

    // Case 2: class WITHOUT any `init` block -> unmatched offset comment renders above class header.
    kd.init_order = vec![KInit::Property(0)];
    let mut c_no_init = dexrs_ast::ClassAst::new(ClassId(0), cls_ty, AccessFlags::PUBLIC);
    c_no_init.kotlin = Some(Box::new(kd));
    let unit_no_init = UnitAst::new(ClassId(0), vec![c_no_init]);
    let ko2 = print_kotlin(&unit_no_init, &ctx);
    let text2 = ko2.file_text();
    let cls_pos = text2.find("class InitDemo").expect("class header");
    let folded_pos2 = text2
        .find("// Folded ctor note\n")
        .expect("unmatched ctor offset comment must render above class header");
    let init_stmt_pos2 = text2
        .find("// Init block stmt note\n")
        .expect("now-unmatched init offset comment must render above class header");
    let prop_comment2 = text2
        .find("// Property init note\n")
        .expect("property init offset comment must still render");
    assert!(
        init_stmt_pos2 < cls_pos && folded_pos2 < cls_pos && cls_pos < prop_comment2,
        "unmatched comments without init block must appear above class header:\n{text2}"
    );
}

#[test]
fn skipped_statement_offset_comments_are_never_lost_in_java_and_kotlin() {
    let mut w = World::new();
    let cls_ty = w.t("Lcom/example/Skipped;");
    let mid = w.m("Lcom/example/Skipped;", "f", "(I)I");
    let helper = w.m("Lcom/example/Skipped;", "h", "(I)V");

    // Build a method with an unreachable statement after `return` (skipped by Java Flow and
    // Kotlin `kt_cannot_complete`) AND a switch with a fallthrough arm exceeding
    // `FALLTHROUGH_MAX_STMTS` (triggers `FallthroughTooBig` in Kotlin).
    let mut m = MethodAst::new(
        mid,
        MethodKind::Static,
        AccessFlags::PUBLIC | AccessFlags::STATIC,
        JType::INT,
    );
    let p0 = m
        .body
        .add_local(LocalDecl::param(JType::INT).user_named("argVal"))
        .unwrap();
    m.params.push(JParam {
        local: p0,
        annotations: Vec::new(),
    });
    let call_at = |cu: u32| {
        Stmt::Expr(Expr::new(
            ExprKind::Call {
                kind: dexrs_ir::InvokeKind::Static,
                target: dexrs_ir::InvokeTarget::Method(helper),
                recv: None,
                type_args: Vec::new(),
                args: vec![Expr::local(p0, JType::INT)],
            },
            JType::VOID,
            Some(Provenance {
                method: mid,
                at: CodeUnit(cu),
            }),
        ))
    };
    m.body.stmts.push(Stmt::Switch {
        subject: Expr::local(p0, JType::INT),
        cases: vec![
            Case {
                labels: vec![CaseLabel::Lit(Literal::Int(1))],
                is_default: false,
                body: vec![call_at(0x04)],
            },
            Case {
                labels: vec![CaseLabel::Lit(Literal::Int(2))],
                is_default: true,
                // 3 statements > FALLTHROUGH_MAX_STMTS (2) -> case 1 hits FallthroughTooBig in Kotlin.
                body: vec![
                    call_at(0x08),
                    call_at(0x0a),
                    call_at(0x0c),
                    Stmt::Break(None),
                ],
            },
        ],
    });
    m.body
        .stmts
        .push(Stmt::Return(Some(Expr::local(p0, JType::INT))));
    // Dead statement after `return` — skipped in both Java and Kotlin.
    m.body.stmts.push(call_at(0x20));

    let mut c = dexrs_ast::ClassAst::new(ClassId(0), cls_ty, AccessFlags::PUBLIC);
    c.members.push(MemberAst::Method(m));
    let unit = UnitAst::new(ClassId(0), vec![c]);

    let mut uc = UserComments::new();
    uc.set_offset(mid, CodeUnit(0x04), "Fallthrough case note");
    uc.set_offset(mid, CodeUnit(0x20), "Unreachable tail note");

    let opts = PrintOptions {
        nav: true,
        local_nav: true,
        user_comments: Some(Arc::new(uc)),
        ..PrintOptions::default()
    };
    let ctx = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &opts,
    };

    // Java: `0x20` is skipped after `return`, so it must be spliced at method entry while
    // keeping every LocalNavSpan UTF-16 slice exact.
    let jo = print_java(&unit, &ctx);
    assert!(
        jo.text.contains("// Unreachable tail note\n"),
        "Java must not drop offset comment on skipped unreachable statement:\n{}",
        jo.text
    );
    assert!(
        jo.text.contains("// Fallthrough case note\n"),
        "Java must emit switch case comment:\n{}",
        jo.text
    );
    for sp in jo.local_nav.as_ref().expect("Java local_nav") {
        assert_eq!(utf16_slice(&jo.text, sp.start, sp.end), "argVal");
    }

    // Kotlin: `0x04` is skipped by `FallthroughTooBig` and `0x20` is skipped after `return`;
    // BOTH must be preserved at method entry while keeping LocalNavSpan UTF-16 slices exact.
    let ko = print_kotlin(&unit, &ctx);
    let kt_text = ko.file_text();
    assert!(
        kt_text.contains("// Fallthrough case note\n"),
        "Kotlin must not drop offset comment skipped by FallthroughTooBig:\n{kt_text}"
    );
    assert!(
        kt_text.contains("// Unreachable tail note\n"),
        "Kotlin must not drop offset comment skipped after return:\n{kt_text}"
    );
    for sp in ko.file_local_nav().expect("Kotlin file_local_nav") {
        assert_eq!(utf16_slice(&kt_text, sp.start, sp.end), "argVal");
    }
}
