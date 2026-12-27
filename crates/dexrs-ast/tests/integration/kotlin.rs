//! Integration tests for the Kotlin AST additions, verifier and printer (`docs/KOTLIN.md`
//! §5, §8).
//!
//! Covers every rule of §5.1–§5.6 (every mapped-builtins entry included), nested `/*`
//! comment escaping, and the Compose forms (`@Composable`, `@Composable` lambda,
//! `remember(p) { .. }`, `key(a, b) { .. }`), compiling the printed units in batched
//! `kotlinc` calls and checking §5.6's bytecode bindings with `javap`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::print_stderr,
    reason = "tests assert on units they built themselves"
)]

use super::common;

use std::path::{Path, PathBuf};
use std::process::Command;

use dexrs_ast::{
    BuiltinForm, ClassAst, ConcatMode, ElvisDefault, Expr, ExprKind, FacadeDecl, FacadeKind,
    FieldAst, GroupId, JBinOp, JString, JType, JUnOp, JavaFold, JvmAnnotation, JvmDefaultMode,
    KArg, KBlock, KCall, KCatch, KClassKind, KFlags, KFunType, KInit, KLambda, KLocal, KModifiers,
    KNull, KParam, KType, KTypeArg, KVisibility, KotlinClassDecl, KotlinFunDecl, KotlinOutput,
    KotlinUnit, LambdaOrigin, LambdaParam, Literal, LocalDecl, LocalId, MemberAst, MethodKind,
    Modality, NameHint, PrimaryCtor, PrintContext, PrintOptions, PropRef, PropertyAst, PropertyId,
    RangeKind, RefTarget, Stmt, TemplatePart, UnitAst, WhenArm, WhenCond, WhenExpr, WhenOrigin,
    WhenSubject, is_kotlin_hard_keyword, is_kotlin_identifier, java_property_name,
    kotlin_cast_prints_non_null, kotlin_name, mapped_builtin, print_java, print_kotlin,
    verify_kotlin_class, verify_kotlin_method,
};
use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, ClassId};

use common::{Mb, World, decl, expr, int, local, ret};

fn b(op: JBinOp, l: Expr, r: Expr) -> Expr {
    let ty = match op {
        JBinOp::Eq
        | JBinOp::Ne
        | JBinOp::Lt
        | JBinOp::Le
        | JBinOp::Gt
        | JBinOp::Ge
        | JBinOp::CondAnd
        | JBinOp::CondOr => JType::BOOLEAN,
        _ => l.ty.clone(),
    };
    Expr::synth(
        ExprKind::Binary {
            op,
            l: Box::new(l),
            r: Box::new(r),
        },
        ty,
    )
}

const PUB: AccessFlags = AccessFlags::PUBLIC;

fn print_kt(w: &World, u: &UnitAst) -> KotlinOutput {
    let ctx = PrintContext {
        symbols: &w.sym,
        aliases: &w.aliases,
        env: &w.env,
        options: &w.opts,
    };
    print_kotlin(u, &ctx)
}

fn kt_unit(top: ClassId, classes: Vec<ClassAst>, facade: Option<FacadeDecl>) -> UnitAst {
    UnitAst {
        top,
        classes,
        kotlin: Some(KotlinUnit {
            group: GroupId(0),
            facade,
            module: "test".into(),
            jvm_default: JvmDefaultMode::Enable,
            concat: ConcatMode::Indy,
        }),
    }
}

fn find_kotlinc() -> Option<PathBuf> {
    let out = Command::new("kotlinc").arg("-version").output().ok()?;
    (out.status.success() || !out.stderr.is_empty()).then(|| PathBuf::from("kotlinc"))
}

fn find_compose_jars() -> Option<(PathBuf, PathBuf, Option<PathBuf>)> {
    let plugin = PathBuf::from("/usr/share/kotlin/lib/compose-compiler-plugin.jar");
    if !plugin.is_file() {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let base = home
        .join(".gradle/caches/modules-2/files-2.1/androidx.compose.runtime/runtime-android/1.7.6");
    let aar = std::fs::read_dir(&base)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path().join("runtime-release.aar"))
        .find(|p| p.is_file())?;
    let coll_base =
        home.join(".gradle/caches/modules-2/files-2.1/androidx.collection/collection-jvm/1.4.4");
    let coll = std::fs::read_dir(&coll_base).ok().and_then(|rd| {
        rd.filter_map(Result::ok)
            .map(|e| e.path().join("collection-jvm-1.4.4.jar"))
            .find(|p| p.is_file())
    });
    Some((plugin, aar, coll))
}

fn extract_aar_classes_jar(aar: &Path, dst: &Path) -> bool {
    let status = Command::new("unzip")
        .args(["-q", "-o", "-j"])
        .arg(aar)
        .arg("classes.jar")
        .arg("-d")
        .arg(dst)
        .status();
    status.is_ok_and(|s| s.success()) && dst.join("classes.jar").is_file()
}

fn make_work_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dexrs-ast-kt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Builds a unit exercising §5.1 (names, keywords, backticks, package segments, `field`
/// and `it` renaming), §5.2 (metadata declarations: data class, primary ctor, properties,
/// init block, extension fun, object, data object, enum, sealed, facade), §5.3 (types,
/// nullability, `as T?` vs `as T`, primitive conversions), and §5.4 (literals, string
/// templates, nested `/*` comments in class, method, notes and statement comments).
fn unit_names_decls_literals(w: &mut World) -> UnitAst {
    let cls = "Lcom/in/test/Decls;";
    let str_t = w.j("Ljava/lang/String;");
    let obj_t = w.j("Ljava/lang/Object;");
    let list_t = w.j("Ljava/util/List;");

    let mut c = w.class(cls, PUB);
    c.comments
        .push("outer /* nested /* comment */ still */ ok".into());

    let mut kd = KotlinClassDecl::new(KClassKind::Class);
    kd.modifiers.flags = KFlags::DATA;
    let p_in = LocalId(0);
    let p_val = LocalId(1);
    kd.locals.push(LocalDecl {
        name_hint: Some(NameHint::Metadata("in".into())),
        ..LocalDecl::param(JType::INT)
    });
    kd.locals.push(LocalDecl {
        name_hint: Some(NameHint::Metadata("data".into())),
        ..LocalDecl::param(str_t.clone())
    });
    let ctor_id = w.m(cls, "<init>", "(ILjava/lang/String;)V");
    kd.primary = Some(PrimaryCtor {
        ctor: ctor_id,
        visibility: KVisibility::Public,
        params: vec![
            KParam {
                local: p_in,
                name: "in".into(),
                ty: KType::not_null(JType::INT),
                default: Some(int(7)),
                vararg: false,
            },
            KParam {
                local: p_val,
                name: "data".into(),
                ty: KType::nullable(str_t.clone()),
                default: None,
                vararg: false,
            },
        ],
        property: vec![Some(0), Some(1)],
        delegation: None,
        jvm: Vec::new(),
    });
    let f_in = w.f(cls, "in", "I");
    let f_data = w.f(cls, "data", "Ljava/lang/String;");
    let f_extra = w.f(cls, "a-b", "I");
    kd.properties.push(PropertyAst {
        name: "in".into(),
        ty: KType::not_null(JType::INT),
        mutable: false,
        field: Some(f_in),
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: None,
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    kd.properties.push(PropertyAst {
        name: "data".into(),
        ty: KType::nullable(str_t.clone()),
        mutable: true,
        field: Some(f_data),
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: None,
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    // Property with custom getter/setter and backticked name `a-b`, testing `field` renaming
    // inside accessor body.
    let mut getter_body = dexrs_ast::Body::new();
    let loc_field = getter_body
        .add_local(LocalDecl {
            name_hint: Some(NameHint::Proposed("field".into())),
            is_final: true,
            kotlin: Some(KLocal {
                ty: KType::not_null(JType::INT),
                null: KNull::NotNull,
                explicit_type: false,
            }),
            ..LocalDecl::var(JType::INT)
        })
        .unwrap();
    getter_body.stmts.push(decl(loc_field, Some(int(42))));
    getter_body.stmts.push(ret(local(loc_field, &JType::INT)));
    kd.properties.push(PropertyAst {
        name: "a-b".into(),
        ty: KType::not_null(JType::INT),
        mutable: false,
        field: Some(f_extra),
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: None,
        delegate: None,
        get_body: Some(getter_body),
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    kd.init_order.push(KInit::Block(vec![Stmt::Comment(
        "init /* nested */ comment".into(),
    )]));
    c.kotlin = Some(Box::new(kd));

    // Method exercising literals, string templates, nested comments, casts (`as T?` vs `as T`),
    // primitive conversions, and types.
    let m_lit = w.m(
        cls,
        "literalsAndTypes",
        "(Ljava/lang/Object;C)Ljava/lang/String;",
    );
    let mut mb = Mb::new(m_lit, MethodKind::Instance, PUB, str_t.clone());
    mb.m.comments.push("method /* nested */ comment".into());
    mb.m.notes.push("note with /* nested */ and */ end".into());
    let p_obj = mb.param(w, obj_t.clone(), "obj");
    let p_ch = mb.param(w, JType::CHAR, "ch");
    mb.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "literalsAndTypes".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![
            KParam {
                local: p_obj,
                name: "obj".into(),
                ty: KType::nullable(obj_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_ch,
                name: "ch".into(),
                ty: KType::not_null(JType::CHAR),
                default: None,
                vararg: false,
            },
        ],
        ret: KType::not_null(str_t.clone()),
    }));

    // Locals with `LocalDecl::kotlin` (inferred and explicit)
    let v_min_i = mb.var(w, JType::INT, Some("minI"));
    mb.m.body.locals[v_min_i.index()].is_final = true;
    mb.m.body.locals[v_min_i.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::INT),
        null: KNull::NotNull,
        explicit_type: false,
    });
    mb.push(decl(
        v_min_i,
        Some(Expr::lit(Literal::Int(i32::MIN), JType::INT)),
    ));

    let v_min_l = mb.var(w, JType::LONG, Some("minL"));
    mb.m.body.locals[v_min_l.index()].is_final = true;
    mb.m.body.locals[v_min_l.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::LONG),
        null: KNull::NotNull,
        explicit_type: true,
    });
    mb.push(decl(
        v_min_l,
        Some(Expr::lit(Literal::Long(i64::MIN), JType::LONG)),
    ));

    let v_byte = mb.var(w, JType::BYTE, Some("bVal"));
    mb.m.body.locals[v_byte.index()].is_final = true;
    mb.m.body.locals[v_byte.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::BYTE),
        null: KNull::NotNull,
        explicit_type: true,
    });
    mb.push(decl(
        v_byte,
        Some(Expr::lit(Literal::Byte(-12), JType::BYTE)),
    ));

    let v_short = mb.var(w, JType::SHORT, Some("sVal"));
    mb.m.body.locals[v_short.index()].is_final = true;
    mb.m.body.locals[v_short.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::SHORT),
        null: KNull::NotNull,
        explicit_type: true,
    });
    mb.push(decl(
        v_short,
        Some(Expr::lit(Literal::Short(-5), JType::SHORT)),
    ));

    let v_flt = mb.var(w, JType::FLOAT, Some("fVal"));
    mb.m.body.locals[v_flt.index()].is_final = true;
    mb.push(decl(
        v_flt,
        Some(Expr::lit(Literal::float(f32::NAN), JType::FLOAT)),
    ));

    let v_dbl = mb.var(w, JType::DOUBLE, Some("dVal"));
    mb.m.body.locals[v_dbl.index()].is_final = true;
    mb.push(decl(
        v_dbl,
        Some(Expr::lit(Literal::double(f64::INFINITY), JType::DOUBLE)),
    ));

    // Char -> Int (.code), Char -> Long (.code.toLong()), Int -> Char (.toChar()),
    // Double -> Byte (.toInt().toByte())
    let v_code = mb.var(w, JType::INT, Some("code"));
    mb.m.body.locals[v_code.index()].is_final = true;
    mb.push(decl(
        v_code,
        Some(Expr::synth(
            ExprKind::Cast {
                ty: JType::INT,
                e: Box::new(local(p_ch, &JType::CHAR)),
            },
            JType::INT,
        )),
    ));
    let v_clong = mb.var(w, JType::LONG, Some("clong"));
    mb.m.body.locals[v_clong.index()].is_final = true;
    mb.push(decl(
        v_clong,
        Some(Expr::synth(
            ExprKind::Cast {
                ty: JType::LONG,
                e: Box::new(local(p_ch, &JType::CHAR)),
            },
            JType::LONG,
        )),
    ));
    let v_d2b = mb.var(w, JType::BYTE, Some("d2b"));
    mb.m.body.locals[v_d2b.index()].is_final = true;
    mb.push(decl(
        v_d2b,
        Some(Expr::synth(
            ExprKind::Cast {
                ty: JType::BYTE,
                e: Box::new(Expr::lit(Literal::double(3.5), JType::DOUBLE)),
            },
            JType::BYTE,
        )),
    ));

    // Reference cast of unknown local -> `as String?`; of known non-null string literal -> `as CharSequence`
    let cs_t = w.j("Ljava/lang/CharSequence;");
    let cast_nullable = Expr::synth(
        ExprKind::Cast {
            ty: str_t.clone(),
            e: Box::new(local(p_obj, &obj_t)),
        },
        str_t.clone(),
    );
    let cast_non_null = Expr::synth(
        ExprKind::Cast {
            ty: cs_t.clone(),
            e: Box::new(Expr::lit(Literal::string("hi$there\x0c"), str_t.clone())),
        },
        cs_t.clone(),
    );
    assert!(!kotlin_cast_prints_non_null(&local(p_obj, &obj_t)));
    assert!(kotlin_cast_prints_non_null(&Expr::lit(
        Literal::string("hi"),
        str_t.clone()
    )));
    let v_s1 = mb.var(w, str_t.clone(), Some("s1"));
    mb.m.body.locals[v_s1.index()].is_final = true;
    mb.m.body.locals[v_s1.index()].kotlin = Some(KLocal {
        ty: KType::nullable(str_t.clone()),
        null: KNull::Nullable,
        explicit_type: true,
    });
    mb.push(decl(v_s1, Some(cast_nullable)));

    let v_cs = mb.var(w, cs_t.clone(), Some("cs"));
    mb.m.body.locals[v_cs.index()].is_final = true;
    mb.m.body.locals[v_cs.index()].kotlin = Some(KLocal {
        ty: KType::not_null(cs_t.clone()),
        null: KNull::NotNull,
        explicit_type: true,
    });
    mb.push(decl(v_cs, Some(cast_non_null)));

    // Raw generic type prints with star projection: `val rawList: MutableList<*>? = null`
    let v_raw = mb.var(w, list_t.clone(), Some("rawList"));
    mb.m.body.locals[v_raw.index()].is_final = true;
    mb.push(decl(v_raw, Some(Expr::lit(Literal::Null, JType::Null))));

    // String template with `$` text and expression interpolation
    let tmpl = Expr::synth(
        ExprKind::StringTemplate(vec![
            TemplatePart::Text(JString::from("cost=$")),
            TemplatePart::Expr(local(v_code, &JType::INT)),
            TemplatePart::Text(JString::from("_")),
            TemplatePart::Expr(local(v_s1, &str_t)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_cs, &cs_t)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_min_i, &JType::INT)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_min_l, &JType::LONG)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_byte, &JType::BYTE)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_short, &JType::SHORT)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_flt, &JType::FLOAT)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_dbl, &JType::DOUBLE)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_clong, &JType::LONG)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_d2b, &JType::BYTE)),
            TemplatePart::Text(JString::from(":")),
            TemplatePart::Expr(local(v_raw, &list_t)),
        ]),
        str_t.clone(),
    );
    mb.push(ret(tmpl));

    c.members.push(mb.done());

    // Extension function with receiver_local printed as `this`, plus `$` in `@JvmName`.
    let m_ext = w.m(cls, "ext$fn", "(Ljava/lang/String;)I");
    let mut mb2 = Mb::new(m_ext, MethodKind::Instance, PUB, JType::INT);
    let p_recv = mb2.param(w, str_t.clone(), "recv");
    let len_m = w.m("Ljava/lang/String;", "length", "()I");
    mb2.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "extLen".into(),
        modifiers: KModifiers {
            jvm: vec![JvmAnnotation::Name("ext$fn".into())],
            ..KModifiers::default()
        },
        type_params: vec![],
        receiver: Some(KType::not_null(str_t.clone())),
        receiver_local: Some(p_recv),
        params: vec![],
        ret: KType::not_null(JType::INT),
    }));
    mb2.push(ret(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(local(p_recv, &str_t))),
            target: InvokeTarget::Method(len_m),
            kind: InvokeKind::Virtual,
            type_args: vec![],
            args: vec![],
        },
        JType::INT,
    )));
    c.members.push(mb2.done());

    // Verify the class and methods with `verify_kotlin_*`.
    verify_kotlin_class(&c, false, Some(&w.sym)).unwrap();
    for m in c.methods() {
        verify_kotlin_method(&c, m, Some(&w.sym)).unwrap();
    }

    kt_unit(c.id, vec![c], None)
}

/// Builds a unit exercising §5.5: ternary, `is`/`!is`, arrays (1D, arrayLit, multi-dim
/// constant), bitwise/shift precedence, `for` without & with `continue` (1-stmt update),
/// `ForIn` + `Range` (`..`, `..<`, `downTo`, `step`) + `In`/`!in`, `switch` -> `when`
/// (grouped cases, fallthrough within limit, non-trailing `break` wrapped in `do`),
/// labeled block inside unlabeled loop (forcing loop label synthesis), `synchronized`,
/// multi-catch `try`, `assert`, `SafeCall`, `Elvis`, `NotNull`, `SafeCast`, `When` expr,
/// `IfExpr`, `TryExpr`, `Run`, `KLambda` with `it` and `return@lam`.
fn unit_stmt_expr_diffs(w: &mut World) -> UnitAst {
    let cls = "Lcom/in/test/Stmts;";
    let str_t = w.j("Ljava/lang/String;");
    let obj_t = w.j("Ljava/lang/Object;");
    let exc_a = w.j("Ljava/lang/IllegalArgumentException;");
    let exc_b = w.j("Ljava/lang/IllegalStateException;");
    let run_t = w.j("Ljava/lang/Runnable;");

    let mut c = w.class(cls, PUB);
    let kd = KotlinClassDecl::new(KClassKind::Class);
    c.kotlin = Some(Box::new(kd));

    let m_id = w.m(cls, "exercise", "(IILjava/lang/Object;Ljava/lang/String;)I");
    let mut mb = Mb::new(m_id, MethodKind::Instance, PUB, JType::INT);
    let p_a = mb.param(w, JType::INT, "a");
    let p_b = mb.param(w, JType::INT, "b");
    let p_o = mb.param(w, obj_t.clone(), "o");
    let p_s = mb.param(w, str_t.clone(), "s");
    mb.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "exercise".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![
            KParam {
                local: p_a,
                name: "a".into(),
                ty: KType::not_null(JType::INT),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_b,
                name: "b".into(),
                ty: KType::not_null(JType::INT),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_o,
                name: "o".into(),
                ty: KType::nullable(obj_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_s,
                name: "s".into(),
                ty: KType::nullable(str_t.clone()),
                default: None,
                vararg: false,
            },
        ],
        ret: KType::not_null(JType::INT),
    }));

    // 1. Ternary -> `if (c) a else b`, plus bitwise precedence `a + (b and 255)`, `(a and b) or 1`, `~a`, `a shl 2`
    let v_acc = mb.var(w, JType::INT, Some("acc"));
    mb.m.body.locals[v_acc.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::INT),
        null: KNull::NotNull,
        explicit_type: false,
    });
    let tern = Expr::synth(
        ExprKind::Cond {
            c: Box::new(b(JBinOp::Gt, local(p_a, &JType::INT), int(0))),
            t: Box::new(b(
                JBinOp::Add,
                local(p_a, &JType::INT),
                b(JBinOp::And, local(p_b, &JType::INT), int(255)),
            )),
            e: Box::new(b(
                JBinOp::Or,
                b(
                    JBinOp::And,
                    local(p_a, &JType::INT),
                    local(p_b, &JType::INT),
                ),
                Expr::synth(
                    ExprKind::Unary {
                        op: JUnOp::BitNot,
                        e: Box::new(local(p_b, &JType::INT)),
                    },
                    JType::INT,
                ),
            )),
        },
        JType::INT,
    );
    mb.push(decl(v_acc, Some(tern)));

    // 2. `is` and `!is` (`Unary { Not, InstanceOf }`) + `SafeCast` + `Elvis`
    let is_str = Expr::synth(
        ExprKind::InstanceOf {
            e: Box::new(local(p_o, &obj_t)),
            ty: str_t.clone(),
        },
        JType::BOOLEAN,
    );
    let not_is = Expr::synth(
        ExprKind::Unary {
            op: JUnOp::Not,
            e: Box::new(is_str),
        },
        JType::BOOLEAN,
    );
    let safe_cast = Expr::synth(
        ExprKind::SafeCast {
            e: Box::new(local(p_o, &obj_t)),
            ty: Box::new(KType::not_null(str_t.clone())),
        },
        str_t.clone(),
    );
    let len_m = w.m("Ljava/lang/String;", "length", "()I");
    let safe_len = Expr::synth(
        ExprKind::SafeCall {
            recv: Box::new(safe_cast),
            call: Box::new(Expr::synth(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(len_m),
                    kind: InvokeKind::Virtual,
                    type_args: vec![],
                    args: vec![],
                },
                JType::INT,
            )),
        },
        JType::INT,
    );
    let elvis_len = Expr::synth(
        ExprKind::Elvis {
            value: Box::new(safe_len),
            default: Box::new(ElvisDefault::Expr(int(0))),
        },
        JType::INT,
    );
    mb.push(Stmt::If {
        cond: not_is,
        then: vec![expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(local(v_acc, &JType::INT)),
                op: Some(JBinOp::Add),
                value: Box::new(elvis_len),
            },
            JType::INT,
        ))],
        else_: vec![],
    });

    // 3. Arrays: `IntArray(3)`, `arrayOfNulls<String>(2)`, `intArrayOf(1, 2)`, `Array(2) { IntArray(3) }`
    let ia_t = JType::INT.array_of();
    let sa_t = str_t.clone().array_of();
    let iaa_t = ia_t.clone().array_of();
    let set_inferred = |mb: &mut Mb, id: LocalId, ty: JType| {
        mb.m.body.locals[id.index()].is_final = true;
        mb.m.body.locals[id.index()].kotlin = Some(KLocal {
            ty: KType::not_null(ty),
            null: KNull::NotNull,
            explicit_type: false,
        });
    };
    let v_ia = mb.var(w, ia_t.clone(), Some("ia"));
    set_inferred(&mut mb, v_ia, ia_t.clone());
    mb.push(decl(
        v_ia,
        Some(Expr::synth(
            ExprKind::NewArray {
                ty: ia_t.clone(),
                dims: vec![int(3)],
                init: None,
            },
            ia_t.clone(),
        )),
    ));
    let v_sa = mb.var(w, sa_t.clone(), Some("sa"));
    set_inferred(&mut mb, v_sa, sa_t.clone());
    mb.push(decl(
        v_sa,
        Some(Expr::synth(
            ExprKind::NewArray {
                ty: sa_t.clone(),
                dims: vec![int(2)],
                init: None,
            },
            sa_t.clone(),
        )),
    ));
    let v_lit = mb.var(w, ia_t.clone(), Some("ilit"));
    set_inferred(&mut mb, v_lit, ia_t.clone());
    mb.push(decl(
        v_lit,
        Some(Expr::synth(
            ExprKind::ArrayLit(vec![int(1), int(2)]),
            ia_t.clone(),
        )),
    ));
    let v_md = mb.var(w, iaa_t.clone(), Some("md"));
    set_inferred(&mut mb, v_md, iaa_t.clone());
    mb.push(decl(
        v_md,
        Some(Expr::synth(
            ExprKind::NewArray {
                ty: iaa_t.clone(),
                dims: vec![int(2), int(3)],
                init: None,
            },
            iaa_t.clone(),
        )),
    ));
    // Read `.size` on `v_ia`, `v_sa`, `v_lit`, `v_md`
    mb.push(expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(local(v_acc, &JType::INT)),
            op: Some(JBinOp::Add),
            value: Box::new(b(
                JBinOp::Add,
                Expr::synth(
                    ExprKind::ArrayLength(Box::new(local(v_ia, &ia_t))),
                    JType::INT,
                ),
                b(
                    JBinOp::Add,
                    Expr::synth(
                        ExprKind::ArrayLength(Box::new(local(v_sa, &sa_t))),
                        JType::INT,
                    ),
                    b(
                        JBinOp::Add,
                        Expr::synth(
                            ExprKind::ArrayLength(Box::new(local(v_lit, &ia_t))),
                            JType::INT,
                        ),
                        Expr::synth(
                            ExprKind::ArrayLength(Box::new(local(v_md, &iaa_t))),
                            JType::INT,
                        ),
                    ),
                ),
            )),
        },
        JType::INT,
    )));

    // 4. `for (int i = 0; i < a; i++)` with a `continue` inside (1-stmt update duplicated!)
    let v_i = mb.var(w, JType::INT, Some("i"));
    mb.push(Stmt::For {
        init: vec![decl(v_i, Some(int(0)))],
        cond: Some(b(
            JBinOp::Lt,
            local(v_i, &JType::INT),
            local(p_a, &JType::INT),
        )),
        update: vec![Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(local(v_i, &JType::INT)),
            },
            JType::INT,
        )],
        body: vec![
            Stmt::If {
                cond: b(JBinOp::Eq, local(v_i, &JType::INT), int(2)),
                then: vec![Stmt::Continue(None)],
                else_: vec![],
            },
            expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(local(v_acc, &JType::INT)),
                    op: Some(JBinOp::Add),
                    value: Box::new(local(v_i, &JType::INT)),
                },
                JType::INT,
            )),
        ],
        label: None,
    });

    // 5. `ForIn` with `downTo` + `step`, and `In` / `!in` with `..<`
    let v_k = mb.var(w, JType::INT, Some("k"));
    mb.push(Stmt::ForIn {
        var: v_k,
        range: Expr::synth(
            ExprKind::Range {
                from: Box::new(int(10)),
                to: Box::new(int(0)),
                kind: RangeKind::DownTo,
                step: Some(Box::new(int(2))),
            },
            obj_t.clone(),
        ),
        body: vec![Stmt::If {
            cond: Expr::synth(
                ExprKind::In {
                    e: Box::new(local(v_k, &JType::INT)),
                    range: Box::new(Expr::synth(
                        ExprKind::Range {
                            from: Box::new(int(0)),
                            to: Box::new(int(5)),
                            kind: RangeKind::Until,
                            step: None,
                        },
                        obj_t.clone(),
                    )),
                    negated: false,
                },
                JType::BOOLEAN,
            ),
            then: vec![expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(local(v_acc, &JType::INT)),
                    op: Some(JBinOp::Add),
                    value: Box::new(local(v_k, &JType::INT)),
                },
                JType::INT,
            ))],
            else_: vec![],
        }],
        label: None,
    });

    // 6. Java `switch` with empty grouped case, short fallthrough (within limits), and a
    //    nested `break` forcing a `do { when ... } while (false)` wrapper.
    mb.push(Stmt::Switch {
        subject: local(p_a, &JType::INT),
        cases: vec![
            dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(1))],
                is_default: false,
                body: vec![],
            },
            dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(2))],
                is_default: false,
                body: vec![expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(local(v_acc, &JType::INT)),
                        op: Some(JBinOp::Add),
                        value: Box::new(int(10)),
                    },
                    JType::INT,
                ))],
            },
            dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(3))],
                is_default: false,
                body: vec![
                    Stmt::If {
                        cond: b(JBinOp::Gt, local(p_b, &JType::INT), int(0)),
                        then: vec![Stmt::Break(None)],
                        else_: vec![],
                    },
                    expr(Expr::synth(
                        ExprKind::Assign {
                            target: Box::new(local(v_acc, &JType::INT)),
                            op: Some(JBinOp::Add),
                            value: Box::new(int(30)),
                        },
                        JType::INT,
                    )),
                    Stmt::Break(None),
                ],
            },
            dexrs_ast::Case {
                labels: vec![],
                is_default: true,
                body: vec![Stmt::Break(None)],
            },
        ],
    });

    // 7. Labeled block inside an unlabeled loop containing unlabeled `break` and `continue`
    //    targeting the loop (must synthesise a label on the loop!).
    let v_j = mb.var(w, JType::INT, Some("j"));
    mb.push(decl(v_j, Some(int(0))));
    mb.push(Stmt::While {
        cond: b(JBinOp::Lt, local(v_j, &JType::INT), int(5)),
        body: vec![
            expr(Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::PostInc,
                    e: Box::new(local(v_j, &JType::INT)),
                },
                JType::INT,
            )),
            Stmt::Labeled {
                label: dexrs_ast::LabelId(0),
                stmt: Box::new(Stmt::Nested(vec![
                    Stmt::If {
                        cond: b(JBinOp::Eq, local(v_j, &JType::INT), int(1)),
                        then: vec![Stmt::Break(Some(dexrs_ast::LabelId(0)))],
                        else_: vec![],
                    },
                    Stmt::If {
                        cond: b(JBinOp::Eq, local(v_j, &JType::INT), int(2)),
                        then: vec![Stmt::Continue(None)],
                        else_: vec![],
                    },
                    Stmt::If {
                        cond: b(JBinOp::Eq, local(v_j, &JType::INT), int(4)),
                        then: vec![Stmt::Break(None)],
                        else_: vec![],
                    },
                ])),
            },
        ],
        label: None,
    });

    // 8. `synchronized(this) { ... }`, multi-catch `try`, `assert(c) { m }`, `When` expr,
    //    `IfExpr`, `TryExpr`, `Run`, reference `===`, `KLambda` with `return@lam`.
    let v_ex = mb.var(w, exc_a.clone(), Some("ex"));
    mb.push(Stmt::Synchronized {
        lock: Expr::synth(ExprKind::This, w.j(cls)),
        body: vec![Stmt::Try {
            resources: vec![],
            body: vec![Stmt::Assert {
                cond: b(JBinOp::Ge, local(v_acc, &JType::INT), int(-1000)),
                message: Some(Expr::lit(Literal::string("bad"), str_t.clone())),
            }],
            catches: vec![dexrs_ast::CatchClause {
                types: vec![exc_a.clone(), exc_b.clone()],
                param: v_ex,
                body: vec![expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(local(v_acc, &JType::INT)),
                        op: None,
                        value: Box::new(int(0)),
                    },
                    JType::INT,
                ))],
            }],
            finally: Some(vec![]),
        }],
    });

    // `When` expression with subject binding, `IfExpr`, `TryExpr`, `Run`, `NotNull`, `KLambda`
    let v_subj = mb.var(w, str_t.clone(), Some("subj"));
    let v_tex = mb.var(w, exc_a.clone(), Some("tex"));
    let when_e = Expr::synth(
        ExprKind::When(Box::new(WhenExpr {
            subject: Some(WhenSubject {
                e: local(p_s, &str_t),
                binding: Some(v_subj),
            }),
            arms: vec![
                WhenArm {
                    conds: vec![WhenCond::Null],
                    body: KBlock::value(int(0)),
                },
                WhenArm {
                    conds: vec![WhenCond::Is {
                        ty: KType::not_null(str_t.clone()),
                        negated: false,
                    }],
                    body: KBlock::value(Expr::synth(
                        ExprKind::Call {
                            recv: Some(Box::new(local(v_subj, &str_t))),
                            target: InvokeTarget::Method(len_m),
                            kind: InvokeKind::Virtual,
                            type_args: vec![],
                            args: vec![],
                        },
                        JType::INT,
                    )),
                },
            ],
            else_: Some(KBlock::value(int(-1))),
            origin: WhenOrigin::Chain,
            exhaustive: None,
        })),
        JType::INT,
    );
    let if_e = Expr::synth(
        ExprKind::IfExpr {
            cond: Box::new(b(
                JBinOp::Eq,
                local(p_o, &obj_t),
                Expr::lit(Literal::Null, JType::Null),
            )),
            then: Box::new(KBlock::value(int(1))),
            else_: Box::new(KBlock::value(int(2))),
        },
        JType::INT,
    );
    let try_e = Expr::synth(
        ExprKind::TryExpr {
            body: Box::new(KBlock::value(int(3))),
            catches: vec![KCatch {
                ty: exc_a,
                param: v_tex,
                body: KBlock::value(int(4)),
            }],
            finally: None,
        },
        JType::INT,
    );
    let run_e = Expr::synth(
        ExprKind::Run(Box::new(KBlock {
            stmts: vec![],
            value: Some(Box::new(b(
                JBinOp::Add,
                when_e,
                b(JBinOp::Add, if_e, try_e),
            ))),
        })),
        JType::INT,
    );
    let r_lam = mb.var(w, run_t.clone(), Some("rlam"));
    mb.m.body.locals[r_lam.index()].is_final = true;
    mb.m.body.locals[r_lam.index()].kotlin = Some(KLocal {
        ty: KType::not_null(run_t.clone()),
        null: KNull::NotNull,
        explicit_type: true,
    });
    let klam = Expr::synth(
        ExprKind::KLambda(Box::new(KLambda {
            params: vec![],
            body: KBlock::stmts(vec![Stmt::Return(None)]),
            suspend: false,
            composable: false,
            receiver: None,
            sam_ctor: Some(w.t("Ljava/lang/Runnable;")),
            origin: LambdaOrigin::Impl(m_id),
        })),
        run_t,
    );
    mb.push(decl(r_lam, Some(klam)));
    mb.push(ret(b(JBinOp::Add, local(v_acc, &JType::INT), run_e)));

    c.members.push(mb.done());
    verify_kotlin_method(&c, c.methods().next().unwrap(), Some(&w.sym)).unwrap();
    kt_unit(c.id, vec![c], None)
}

/// Builds a unit exercising EVERY rule of §5.6 and EVERY entry of the mapped-builtins
/// table, to be compiled with `kotlinc` and checked with `javap -c`.
fn unit_sec56_bindings(w: &mut World) -> UnitAst {
    let cls = "Lcom/in/test/Bindings;";
    let str_t = w.j("Ljava/lang/String;");
    let cs_t = w.j("Ljava/lang/CharSequence;");
    let obj_t = w.j("Ljava/lang/Object;");
    let list_t = w.j("Ljava/util/List;");
    let coll_t = w.j("Ljava/util/Collection;");
    let map_t = w.j("Ljava/util/Map;");
    let entry_t = w.j("Ljava/util/Map$Entry;");
    let set_t = w.j("Ljava/util/Set;");
    let num_t = w.j("Ljava/lang/Number;");
    let thr_t = w.j("Ljava/lang/Throwable;");
    let enum_t = w.j("Ljava/lang/Thread$State;");
    let cls_t = w.j("Ljava/lang/Class;");
    let exec_t = w.j("Ljava/util/concurrent/ExecutorService;");
    let fut_t = w.j("Ljava/util/concurrent/Future;");
    let bean_t = w.j("Lcom/in/test/JavaBean;");
    let shad_t = w.j("Lcom/in/test/ShadowedBean;");

    // Record supertypes so `mapped_builtin` resolves subtypes too (`Thread.State extends Enum`,
    // `ArrayList extends List`).
    let enum_base = w.t("Ljava/lang/Enum;");
    let state_ty = w.t("Ljava/lang/Thread$State;");
    w.env.add_supertypes(state_ty, &[enum_base]);
    let shad_ty = w.t("Lcom/in/test/ShadowedBean;");
    w.env.add_field_name(shad_ty, "x");
    let thread_ty = w.t("Ljava/lang/Thread;");
    w.aliases.set_class(
        state_ty,
        dexrs_ast::ClassAlias::member("java.lang", thread_ty, "State"),
    );

    let mut c = w.class(cls, PUB);
    c.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Class)));

    // Method 1: every mapped-builtins table entry
    let m_bi = w.m(
        cls,
        "builtins",
        "(Ljava/util/List;Ljava/lang/String;Ljava/lang/CharSequence;Ljava/util/Collection;Ljava/util/Map;Ljava/util/Map$Entry;Ljava/lang/Number;Ljava/lang/Thread$State;Ljava/lang/Throwable;Ljava/lang/Object;)I",
    );
    let mut mb = Mb::new(m_bi, MethodKind::Instance, PUB, JType::INT);
    let p_list = mb.param(w, list_t.clone(), "list");
    let p_str = mb.param(w, str_t.clone(), "s");
    let p_cs = mb.param(w, cs_t.clone(), "cs");
    let p_coll = mb.param(w, coll_t.clone(), "coll");
    let p_map = mb.param(w, map_t.clone(), "map");
    let p_ent = mb.param(w, entry_t.clone(), "ent");
    let p_num = mb.param(w, num_t.clone(), "num");
    let p_en = mb.param(w, enum_t.clone(), "en");
    let p_th = mb.param(w, thr_t.clone(), "th");
    let p_obj = mb.param(w, obj_t.clone(), "o");

    let mut k_list = KType::not_null(list_t.clone());
    k_list.mutable = true;
    k_list.args = vec![KTypeArg::Type(KType::not_null(str_t.clone()))];
    let mut k_coll = KType::not_null(coll_t.clone());
    k_coll.args = vec![KTypeArg::Type(KType::not_null(str_t.clone()))];
    let mut k_map = KType::not_null(map_t.clone());
    k_map.args = vec![
        KTypeArg::Type(KType::not_null(str_t.clone())),
        KTypeArg::Type(KType::not_null(str_t.clone())),
    ];
    let mut k_ent = KType::not_null(entry_t.clone());
    k_ent.args = vec![
        KTypeArg::Type(KType::not_null(str_t.clone())),
        KTypeArg::Type(KType::not_null(str_t.clone())),
    ];
    mb.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "builtins".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![
            KParam {
                local: p_list,
                name: "list".into(),
                ty: k_list,
                default: None,
                vararg: false,
            },
            KParam {
                local: p_str,
                name: "s".into(),
                ty: KType::not_null(str_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_cs,
                name: "cs".into(),
                ty: KType::not_null(cs_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_coll,
                name: "coll".into(),
                ty: k_coll,
                default: None,
                vararg: false,
            },
            KParam {
                local: p_map,
                name: "map".into(),
                ty: k_map,
                default: None,
                vararg: false,
            },
            KParam {
                local: p_ent,
                name: "ent".into(),
                ty: k_ent,
                default: None,
                vararg: false,
            },
            KParam {
                local: p_num,
                name: "num".into(),
                ty: KType::not_null(num_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_en,
                name: "en".into(),
                ty: KType::not_null(enum_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_th,
                name: "th".into(),
                ty: KType::not_null(thr_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_obj,
                name: "o".into(),
                ty: KType::not_null(obj_t.clone()),
                default: None,
                vararg: false,
            },
        ],
        ret: KType::not_null(JType::INT),
    }));

    let vcall = |w: &mut World,
                 cls: &str,
                 name: &str,
                 proto: &str,
                 recv: Expr,
                 args: Vec<Expr>,
                 ret_t: JType| {
        let mid = w.m(cls, name, proto);
        Expr::synth(
            ExprKind::Call {
                recv: Some(Box::new(recv)),
                target: InvokeTarget::Method(mid),
                kind: InvokeKind::Virtual,
                type_args: vec![],
                args,
            },
            ret_t,
        )
    };

    // 1. List.remove(int) -> removeAt(0)
    mb.push(expr(vcall(
        w,
        "Ljava/util/List;",
        "remove",
        "(I)Ljava/lang/Object;",
        local(p_list, &list_t),
        vec![int(0)],
        obj_t.clone(),
    )));
    // 2. String.length(), CharSequence.length() -> .length
    let e_slen = vcall(
        w,
        "Ljava/lang/String;",
        "length",
        "()I",
        local(p_str, &str_t),
        vec![],
        JType::INT,
    );
    let e_clen = vcall(
        w,
        "Ljava/lang/CharSequence;",
        "length",
        "()I",
        local(p_cs, &cs_t),
        vec![],
        JType::INT,
    );
    // 3. Collection.size(), Map.size() -> .size
    let e_csize = vcall(
        w,
        "Ljava/util/Collection;",
        "size",
        "()I",
        local(p_coll, &coll_t),
        vec![],
        JType::INT,
    );
    let e_msize = vcall(
        w,
        "Ljava/util/Map;",
        "size",
        "()I",
        local(p_map, &map_t),
        vec![],
        JType::INT,
    );
    // 4. Map.keySet(), values(), entrySet() -> .keys, .values, .entries
    mb.push(expr(vcall(
        w,
        "Ljava/util/Map;",
        "keySet",
        "()Ljava/util/Set;",
        local(p_map, &map_t),
        vec![],
        set_t.clone(),
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/util/Map;",
        "values",
        "()Ljava/util/Collection;",
        local(p_map, &map_t),
        vec![],
        coll_t.clone(),
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/util/Map;",
        "entrySet",
        "()Ljava/util/Set;",
        local(p_map, &map_t),
        vec![],
        set_t.clone(),
    )));
    // 5. String.charAt(int), CharSequence.charAt(int) -> .get(0)
    mb.push(expr(vcall(
        w,
        "Ljava/lang/String;",
        "charAt",
        "(I)C",
        local(p_str, &str_t),
        vec![int(0)],
        JType::CHAR,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/CharSequence;",
        "charAt",
        "(I)C",
        local(p_cs, &cs_t),
        vec![int(0)],
        JType::CHAR,
    )));
    // 6. Number.intValue(), longValue(), shortValue(), byteValue(), floatValue(), doubleValue()
    let e_ni = vcall(
        w,
        "Ljava/lang/Number;",
        "intValue",
        "()I",
        local(p_num, &num_t),
        vec![],
        JType::INT,
    );
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Number;",
        "longValue",
        "()J",
        local(p_num, &num_t),
        vec![],
        JType::LONG,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Number;",
        "shortValue",
        "()S",
        local(p_num, &num_t),
        vec![],
        JType::SHORT,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Number;",
        "byteValue",
        "()B",
        local(p_num, &num_t),
        vec![],
        JType::BYTE,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Number;",
        "floatValue",
        "()F",
        local(p_num, &num_t),
        vec![],
        JType::FLOAT,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Number;",
        "doubleValue",
        "()D",
        local(p_num, &num_t),
        vec![],
        JType::DOUBLE,
    )));
    // 7. Enum.ordinal(), Enum.name() (via subtype Thread.State!)
    let e_ord = vcall(
        w,
        "Ljava/lang/Thread$State;",
        "ordinal",
        "()I",
        local(p_en, &enum_t),
        vec![],
        JType::INT,
    );
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Thread$State;",
        "name",
        "()Ljava/lang/String;",
        local(p_en, &enum_t),
        vec![],
        str_t.clone(),
    )));
    // 8. Throwable.getMessage(), Throwable.getCause()
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Throwable;",
        "getMessage",
        "()Ljava/lang/String;",
        local(p_th, &thr_t),
        vec![],
        str_t.clone(),
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Throwable;",
        "getCause",
        "()Ljava/lang/Throwable;",
        local(p_th, &thr_t),
        vec![],
        thr_t.clone(),
    )));
    // 9. Object.getClass() -> .javaClass
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Object;",
        "getClass",
        "()Ljava/lang/Class;",
        local(p_obj, &obj_t),
        vec![],
        cls_t.clone(),
    )));
    // 10. Map.Entry.getKey(), getValue() -> .key, .value
    mb.push(expr(vcall(
        w,
        "Ljava/util/Map$Entry;",
        "getKey",
        "()Ljava/lang/Object;",
        local(p_ent, &entry_t),
        vec![],
        obj_t.clone(),
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/util/Map$Entry;",
        "getValue",
        "()Ljava/lang/Object;",
        local(p_ent, &entry_t),
        vec![],
        obj_t.clone(),
    )));
    // 11. Object.wait(), wait(long), wait(long, int), notify(), notifyAll() -> `(o as java.lang.Object).wait()`
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Object;",
        "wait",
        "()V",
        local(p_obj, &obj_t),
        vec![],
        JType::VOID,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Object;",
        "wait",
        "(J)V",
        local(p_obj, &obj_t),
        vec![Expr::lit(Literal::Long(1), JType::LONG)],
        JType::VOID,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Object;",
        "wait",
        "(JI)V",
        local(p_obj, &obj_t),
        vec![Expr::lit(Literal::Long(1), JType::LONG), int(2)],
        JType::VOID,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Object;",
        "notify",
        "()V",
        local(p_obj, &obj_t),
        vec![],
        JType::VOID,
    )));
    mb.push(expr(vcall(
        w,
        "Ljava/lang/Object;",
        "notifyAll",
        "()V",
        local(p_obj, &obj_t),
        vec![],
        JType::VOID,
    )));

    let sum = b(
        JBinOp::Add,
        e_slen,
        b(
            JBinOp::Add,
            e_clen,
            b(
                JBinOp::Add,
                e_csize,
                b(JBinOp::Add, e_msize, b(JBinOp::Add, e_ni, e_ord)),
            ),
        ),
    );
    mb.push(ret(sum));
    c.members.push(mb.done());

    // Method 2: SAM argument (`ex.submit(Callable { 42 })` binds to `submit(Callable)` NOT `submit(Runnable)`!)
    let m_sam = w.m(
        cls,
        "samSubmit",
        "(Ljava/util/concurrent/ExecutorService;)Ljava/util/concurrent/Future;",
    );
    let mut mb2 = Mb::new(m_sam, MethodKind::Instance, PUB, fut_t.clone());
    let p_ex = mb2.param(w, exec_t.clone(), "ex");
    let mut k_fut = KType::not_null(fut_t.clone());
    k_fut.args = vec![KTypeArg::Star];
    mb2.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "samSubmit".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![KParam {
            local: p_ex,
            name: "ex".into(),
            ty: KType::not_null(exec_t.clone()),
            default: None,
            vararg: false,
        }],
        ret: k_fut,
    }));
    let submit_m = w.m(
        "Ljava/util/concurrent/ExecutorService;",
        "submit",
        "(Ljava/util/concurrent/Callable;)Ljava/util/concurrent/Future;",
    );
    let callable_ty = w.t("Ljava/util/concurrent/Callable;");
    let sam_lam = Expr::synth(
        ExprKind::KLambda(Box::new(KLambda {
            params: vec![],
            body: KBlock::value(int(42)),
            suspend: false,
            composable: false,
            receiver: None,
            sam_ctor: Some(callable_ty),
            origin: LambdaOrigin::Impl(m_sam),
        })),
        JType::class(callable_ty),
    );
    mb2.push(ret(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(local(p_ex, &exec_t))),
            target: InvokeTarget::Method(submit_m),
            kind: InvokeKind::Interface,
            type_args: vec![],
            args: vec![sam_lam],
        },
        fut_t,
    )));
    c.members.push(mb2.done());

    // Method 3: Java property syntax (unshadowed `getURL`/`isActive`/`getName` vs shadowed `getX`)
    let m_prop = w.m(
        cls,
        "javaProps",
        "(Lcom/in/test/JavaBean;Lcom/in/test/ShadowedBean;)I",
    );
    let mut mb3 = Mb::new(m_prop, MethodKind::Instance, PUB, JType::INT);
    let p_bean = mb3.param(w, bean_t.clone(), "bean");
    let p_shad = mb3.param(w, shad_t.clone(), "shad");
    mb3.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "javaProps".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![
            KParam {
                local: p_bean,
                name: "bean".into(),
                ty: KType::not_null(bean_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_shad,
                name: "shad".into(),
                ty: KType::not_null(shad_t.clone()),
                default: None,
                vararg: false,
            },
        ],
        ret: KType::not_null(JType::INT),
    }));
    let m_get_url = w.m("Lcom/in/test/JavaBean;", "getURL", "()Ljava/lang/String;");
    let m_is_act = w.m("Lcom/in/test/JavaBean;", "isActive", "()Z");
    let m_get_name = w.m("Lcom/in/test/JavaBean;", "getName", "()Ljava/lang/String;");
    let m_get_x = w.m("Lcom/in/test/ShadowedBean;", "getX", "()I");
    mb3.push(expr(Expr::synth(
        ExprKind::PropertyRead {
            recv: Some(Box::new(local(p_bean, &bean_t))),
            prop: PropRef::JavaGetter {
                get: m_get_url,
                set: None,
            },
        },
        str_t.clone(),
    )));
    mb3.push(expr(Expr::synth(
        ExprKind::PropertyRead {
            recv: Some(Box::new(local(p_bean, &bean_t))),
            prop: PropRef::JavaGetter {
                get: m_is_act,
                set: None,
            },
        },
        JType::BOOLEAN,
    )));
    mb3.push(expr(Expr::synth(
        ExprKind::PropertyRead {
            recv: Some(Box::new(local(p_bean, &bean_t))),
            prop: PropRef::JavaGetter {
                get: m_get_name,
                set: None,
            },
        },
        str_t.clone(),
    )));
    mb3.push(ret(Expr::synth(
        ExprKind::PropertyRead {
            recv: Some(Box::new(local(p_shad, &shad_t))),
            prop: PropRef::JavaGetter {
                get: m_get_x,
                set: None,
            },
        },
        JType::INT,
    )));
    c.members.push(mb3.done());

    // Method 4: Class literals (`int.class`, `Integer.class`, `Object.class`, `String.class`, `List.class`)
    let m_clit = w.m(cls, "classLits", "()[Ljava/lang/Class;");
    let mut mb4 = Mb::new(m_clit, MethodKind::Instance, PUB, cls_t.clone().array_of());
    let mut k_cls_arr = KType::not_null(cls_t.clone().array_of());
    k_cls_arr.args = vec![KTypeArg::Type(KType::nullable(cls_t.clone()))];
    mb4.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "classLits".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: k_cls_arr,
    }));
    let int_box = w.j("Ljava/lang/Integer;");
    mb4.push(ret(Expr::synth(
        ExprKind::ArrayLit(vec![
            Expr::synth(ExprKind::ClassLit(JType::INT), cls_t.clone()),
            Expr::synth(ExprKind::ClassLit(int_box), cls_t.clone()),
            Expr::synth(ExprKind::ClassLit(obj_t.clone()), cls_t.clone()),
            Expr::synth(ExprKind::ClassLit(str_t.clone()), cls_t.clone()),
            Expr::synth(ExprKind::ClassLit(list_t.clone()), cls_t.clone()),
        ]),
        cls_t.clone().array_of(),
    )));
    c.members.push(mb4.done());

    // Method 5: Tidy hex integer literals (§5.6: `-256 shl n` -> `-0x100 shl n`, `0x7FFFFFFF and x`,
    // `Int.MIN_VALUE and x`, `-256L shl n`, `Long.MIN_VALUE and y`).
    let m_hex = w.m(cls, "hexOps", "(IIJ)J");
    let mut mb5 = Mb::new(m_hex, MethodKind::Instance, PUB, JType::LONG);
    let p_x = mb5.param(w, JType::INT, "x");
    let p_n = mb5.param(w, JType::INT, "n");
    let p_y = mb5.param(w, JType::LONG, "y");
    mb5.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "hexOps".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![
            KParam {
                local: p_x,
                name: "x".into(),
                ty: KType::not_null(JType::INT),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_n,
                name: "n".into(),
                ty: KType::not_null(JType::INT),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_y,
                name: "y".into(),
                ty: KType::not_null(JType::LONG),
                default: None,
                vararg: false,
            },
        ],
        ret: KType::not_null(JType::LONG),
    }));
    let i_shl = b(JBinOp::Shl, int(-256), local(p_n, &JType::INT));
    let i_and1 = b(JBinOp::And, int(0x7FFF_FFFF), local(p_x, &JType::INT));
    let i_and2 = b(JBinOp::And, int(i32::MIN), local(p_x, &JType::INT));
    let i_sum = b(JBinOp::Add, i_shl, b(JBinOp::Add, i_and1, i_and2));
    let i_to_l = Expr::synth(
        ExprKind::Cast {
            ty: JType::LONG,
            e: Box::new(i_sum),
        },
        JType::LONG,
    );
    let l_shl = Expr::synth(
        ExprKind::Binary {
            op: JBinOp::Shl,
            l: Box::new(Expr::lit(Literal::Long(-256), JType::LONG)),
            r: Box::new(local(p_n, &JType::INT)),
        },
        JType::LONG,
    );
    let l_and = Expr::synth(
        ExprKind::Binary {
            op: JBinOp::And,
            l: Box::new(Expr::lit(Literal::Long(i64::MIN), JType::LONG)),
            r: Box::new(local(p_y, &JType::LONG)),
        },
        JType::LONG,
    );
    mb5.push(ret(b(JBinOp::Add, i_to_l, b(JBinOp::Add, l_shl, l_and))));
    c.members.push(mb5.done());

    for m in c.methods() {
        verify_kotlin_method(&c, m, Some(&w.sym)).unwrap();
    }
    kt_unit(c.id, vec![c], None)
}

/// Builds a Compose unit: `@Composable` declaration taking a `@Composable () -> Unit`
/// lambda, `remember(p) { .. }`, `key(a, b) { .. }`, and a `@Composable` caller passing
/// a `@Composable` lambda (`docs/KOTLIN.md` §4.4, §5, §11 D5/D10/D12).
fn unit_compose_forms(w: &mut World) -> UnitAst {
    let cls = "Lcom/in/test/ComposeFormsKt;";
    let str_t = w.j("Ljava/lang/String;");
    let fn0_t = w.j("Lkotlin/jvm/functions/Function0;");

    let mut c = w.class(cls, PUB);
    c.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Class)));

    // @Composable fun greeting(name: String, count: Int, content: @Composable () -> Unit): Int
    let m_greet = w.m(
        cls,
        "greeting",
        "(Ljava/lang/String;ILkotlin/jvm/functions/Function0;)I",
    );
    let mut mb = Mb::new(m_greet, MethodKind::Static, PUB, JType::INT);
    let p_name = mb.param(w, str_t.clone(), "name");
    let p_cnt = mb.param(w, JType::INT, "count");
    let p_body = mb.param(w, fn0_t.clone(), "content");
    let comp_fn_ty = KType {
        ty: fn0_t.clone(),
        nullable: false,
        flexible: false,
        mutable: false,
        args: vec![],
        fun_type: Some(Box::new(KFunType {
            receiver: None,
            params: vec![],
            ret: KType::not_null(JType::VOID),
            suspend: false,
            composable: true,
        })),
    };
    mb.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "greeting".into(),
        modifiers: KModifiers {
            flags: KFlags::COMPOSABLE,
            ..KModifiers::default()
        },
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![
            KParam {
                local: p_name,
                name: "name".into(),
                ty: KType::not_null(str_t.clone()),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_cnt,
                name: "count".into(),
                ty: KType::not_null(JType::INT),
                default: None,
                vararg: false,
            },
            KParam {
                local: p_body,
                name: "content".into(),
                ty: comp_fn_ty,
                default: None,
                vararg: false,
            },
        ],
        ret: KType::not_null(JType::INT),
    }));

    // val cached = remember(name) { name.length }
    let len_m = w.m("Ljava/lang/String;", "length", "()I");
    let v_cached = mb.var(w, JType::INT, Some("cached"));
    mb.m.body.locals[v_cached.index()].is_final = true;
    mb.m.body.locals[v_cached.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::INT),
        null: KNull::NotNull,
        explicit_type: false,
    });
    let rem_e = Expr::synth(
        ExprKind::Remember {
            keys: vec![local(p_name, &str_t)],
            calc: Box::new(KBlock::value(Expr::synth(
                ExprKind::Call {
                    recv: Some(Box::new(local(p_name, &str_t))),
                    target: InvokeTarget::Method(len_m),
                    kind: InvokeKind::Virtual,
                    type_args: vec![],
                    args: vec![],
                },
                JType::INT,
            ))),
        },
        JType::INT,
    );
    mb.push(decl(v_cached, Some(rem_e)));

    // key(name, count) { content.invoke() }
    let invoke_m = w.m(
        "Lkotlin/jvm/functions/Function0;",
        "invoke",
        "()Ljava/lang/Object;",
    );
    mb.push(Stmt::ComposeKey {
        keys: vec![local(p_name, &str_t), local(p_cnt, &JType::INT)],
        body: vec![expr(Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: Some(local(p_body, &fn0_t)),
                target: invoke_m,
                kind: InvokeKind::Interface,
                args: vec![],
                suspend: false,
                composable: true,
                default: None,
            })),
            JType::VOID,
        ))],
    });
    mb.push(ret(b(
        JBinOp::Add,
        local(v_cached, &JType::INT),
        local(p_cnt, &JType::INT),
    )));
    c.members.push(mb.done());

    // @Composable fun caller() { greeting(name = "hi", count = 1, content = @Composable { }) }
    let m_call = w.m(cls, "caller", "()I");
    let mut mb2 = Mb::new(m_call, MethodKind::Static, PUB, JType::INT);
    mb2.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "caller".into(),
        modifiers: KModifiers {
            flags: KFlags::COMPOSABLE,
            ..KModifiers::default()
        },
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::INT),
    }));
    let v_rem = mb2.var(w, JType::INT, Some("rem"));
    mb2.m.body.locals[v_rem.index()].is_final = true;
    mb2.m.body.locals[v_rem.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::INT),
        null: KNull::NotNull,
        explicit_type: true,
    });
    let comp_lam = Expr::synth(
        ExprKind::KLambda(Box::new(KLambda {
            params: vec![],
            // Include `val rem: Int = remember { return 42 }` inside a `@Composable` lambda
            // to verify `@remember` return labeling (crossinline) and no spurious `lam0@` on
            // the outer lambda.
            body: KBlock::stmts(vec![decl(
                v_rem,
                Some(Expr::synth(
                    ExprKind::Remember {
                        keys: vec![],
                        calc: Box::new(KBlock::stmts(vec![ret(int(42))])),
                    },
                    JType::INT,
                )),
            )]),
            suspend: false,
            composable: true,
            receiver: None,
            sam_ctor: None,
            origin: LambdaOrigin::Impl(m_call),
        })),
        fn0_t,
    );
    mb2.m.compose = Some(Box::new(dexrs_ast::ComposeElision::default()));
    mb2.push(ret(Expr::synth(
        ExprKind::KCall(Box::new(KCall {
            recv: None,
            target: m_greet,
            kind: InvokeKind::Static,
            args: vec![
                KArg {
                    param: 0,
                    name: Some("name".into()),
                    value: Expr::lit(Literal::string("hi"), str_t),
                },
                KArg {
                    param: 1,
                    name: Some("count".into()),
                    value: int(1),
                },
                KArg {
                    param: 2,
                    name: Some("content".into()),
                    value: comp_lam,
                },
            ],
            suspend: false,
            composable: true,
            default: None,
        })),
        JType::INT,
    )));
    c.members.push(mb2.done());

    for m in c.methods() {
        verify_kotlin_method(&c, m, Some(&w.sym)).unwrap();
    }
    let facade = FacadeDecl {
        class: c.id,
        kind: FacadeKind::File,
        jvm_name: Some("ComposeFormsKt".into()),
    };
    kt_unit(c.id, vec![c], Some(facade))
}

#[test]
fn kotlin_names_source_ranks_and_mapped_builtins_table() {
    assert!(is_kotlin_identifier("foo"));
    assert!(is_kotlin_identifier("data"));
    assert!(!is_kotlin_identifier("in"));
    assert!(!is_kotlin_identifier("___"));
    assert!(is_kotlin_hard_keyword("when"));
    assert!(!is_kotlin_hard_keyword("data"));
    assert_eq!(kotlin_name("in").as_deref(), Some("`in`"));
    assert_eq!(kotlin_name("a-b").as_deref(), Some("`a-b`"));
    assert_eq!(kotlin_name("$x").as_deref(), Some("`$x`"));
    assert_eq!(kotlin_name("1abc").as_deref(), Some("`1abc`"));
    assert_eq!(kotlin_name("a.b"), None);
    assert_eq!(java_property_name("getURL", false).as_deref(), Some("url"));
    assert_eq!(
        java_property_name("isActive", true).as_deref(),
        Some("isActive")
    );

    // NameHint::source_rank (§2.4)
    assert_eq!(NameHint::Metadata("a".into()).source_rank(), 2);
    assert_eq!(NameHint::Dex(dexrs_model::StringId(0)).source_rank(), 3);
    assert_eq!(NameHint::DebugMetadata("a".into()).source_rank(), 4);
    assert_eq!(NameHint::Intrinsic("a".into()).source_rank(), 5);
    assert_eq!(NameHint::ToString("a".into()).source_rank(), 6);
    assert_eq!(NameHint::Proposed("a".into()).source_rank(), 7);

    // Every mapped-builtins table row resolves directly and through subtypes
    let mut w = World::new();
    let arr_list = w.t("Ljava/util/ArrayList;");
    let list_ty = w.t("Ljava/util/List;");
    w.env.add_supertypes(arr_list, &[list_ty]);
    let m_rem = w.m("Ljava/util/ArrayList;", "remove", "(I)Ljava/lang/Object;");
    let mb = mapped_builtin(&w.sym, &w.env, m_rem).unwrap();
    assert_eq!(mb.name, "removeAt");
    assert_eq!(mb.form, BuiltinForm::Call);

    let m_wait = w.m("Ljava/lang/Object;", "wait", "()V");
    let mb_w = mapped_builtin(&w.sym, &w.env, m_wait).unwrap();
    assert_eq!(mb_w.name, "wait");
    assert_eq!(mb_w.form, BuiltinForm::JavaReceiver("java.lang.Object"));

    let m_int = w.m("Ljava/lang/Integer;", "intValue", "()I");
    let mb_i = mapped_builtin(&w.sym, &w.env, m_int).unwrap();
    assert_eq!(mb_i.name, "toInt");
    assert_eq!(mb_i.form, BuiltinForm::Call);
}

#[test]
fn kotlin_no_form_markers_and_java_fold_neutrality() {
    let mut w = World::new();
    let cls = "Lp/NoForm;";
    let mut c = w.class(cls, AccessFlags::NONE); // package-private class -> no_form
    // Static field: prints in a companion object, no marker
    let sf = FieldAst::new(
        w.f(cls, "S", "I"),
        AccessFlags::PUBLIC | AccessFlags::STATIC,
        JType::INT,
    );
    c.members.push(MemberAst::Field(sf));
    // Method with non-constant multi-dim array -> no_form
    let m = w.m(cls, "md", "(II)[[I");
    let mut mb = Mb::new(
        m,
        MethodKind::Instance,
        PUB,
        JType::INT.array_of().array_of(),
    );
    let pa = mb.param(&mut w, JType::INT, "a");
    let pb = mb.param(&mut w, JType::INT, "b");
    mb.push(ret(Expr::synth(
        ExprKind::NewArray {
            ty: JType::INT.array_of().array_of(),
            dims: vec![local(pa, &JType::INT), local(pb, &JType::INT)],
            init: None,
        },
        JType::INT.array_of().array_of(),
    )));
    c.members.push(mb.done());

    // Method with switch fallthrough > 2 statements -> no_form
    let m_sw = w.m(cls, "sw", "(I)V");
    let mut mb_sw = Mb::new(m_sw, MethodKind::Instance, PUB, JType::VOID);
    let ps = mb_sw.param(&mut w, JType::INT, "x");
    let v_tmp = mb_sw.var(&mut w, JType::INT, Some("t"));
    mb_sw.push(decl(v_tmp, Some(int(0))));
    let inc = || {
        expr(Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(local(v_tmp, &JType::INT)),
            },
            JType::INT,
        ))
    };
    mb_sw.push(Stmt::Switch {
        subject: local(ps, &JType::INT),
        cases: vec![
            dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(1))],
                is_default: false,
                body: vec![inc()],
            },
            dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(2))],
                is_default: false,
                body: vec![inc(), inc(), inc(), Stmt::Break(None)],
            },
        ],
    });
    c.members.push(mb_sw.done());

    // Method with for-loop 2-statement update + continue -> no_form
    let m_for = w.m(cls, "fl", "(I)V");
    let mut mb_for = Mb::new(m_for, MethodKind::Instance, PUB, JType::VOID);
    let pf = mb_for.param(&mut w, JType::INT, "n");
    let vi = mb_for.var(&mut w, JType::INT, Some("i"));
    let vj = mb_for.var(&mut w, JType::INT, Some("j"));
    mb_for.push(decl(vj, Some(int(0))));
    mb_for.push(Stmt::For {
        init: vec![decl(vi, Some(int(0)))],
        cond: Some(b(
            JBinOp::Lt,
            local(vi, &JType::INT),
            local(pf, &JType::INT),
        )),
        update: vec![
            Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::PostInc,
                    e: Box::new(local(vi, &JType::INT)),
                },
                JType::INT,
            ),
            Expr::synth(
                ExprKind::Unary {
                    op: JUnOp::PostInc,
                    e: Box::new(local(vj, &JType::INT)),
                },
                JType::INT,
            ),
        ],
        body: vec![Stmt::Continue(None)],
        label: None,
    });
    c.members.push(mb_for.done());

    let u = kt_unit(c.id, vec![c], None);
    let out = print_kt(&w, &u);
    assert!(
        out.no_form
            .iter()
            .any(|(_, r)| r.contains("package-private class")),
        "no_form: {:?}",
        out.no_form
    );
    assert!(
        out.body
            .contains("companion object {\n        @JvmField var S: Int = 0\n    }"),
        "{}",
        out.body
    );
    assert!(
        out.no_form
            .iter()
            .any(|(_, r)| r.contains("multi-dimensional array")),
        "no_form: {:?}",
        out.no_form
    );
    assert!(
        out.no_form
            .iter()
            .any(|(_, r)| r.contains("switch fallthrough")),
        "no_form: {:?}",
        out.no_form
    );
    assert!(
        out.no_form
            .iter()
            .any(|(_, r)| r.contains("for loop update with continue")),
        "no_form: {:?}",
        out.no_form
    );

    // Java printing ignores `ClassAst::folds` and `kotlin_log` (byte-identical).
    let mut w2 = World::new();
    let mut jc = w2.class("Lp/Plain;", PUB);
    let u_before = UnitAst::new(jc.id, vec![jc.clone()]);
    jc.folds.push(JavaFold::EnumConstant {
        field: w2.f("Lp/Plain;", "A", "Lp/Plain;"),
        ctor: w2.m("Lp/Plain;", "<init>", "()V"),
    });
    jc.kotlin_log.push(("test", dexrs_ast::KLog::Rewrite));
    let u_after = UnitAst::new(jc.id, vec![jc]);
    let ctx = PrintContext {
        symbols: &w2.sym,
        aliases: &w2.aliases,
        env: &w2.env,
        options: &w2.opts,
    };
    assert_eq!(print_java(&u_before, &ctx), print_java(&u_after, &ctx));
}

/// Builds a unit exercising inner class (`outer.In()`, `this@Outer`), `super<I>.hi()`,
/// `data object` + `ObjectRef`, `suspend fun` + `CoroutineContext`, `CallableRef`
/// (method, ctor, property), and implicit-`it` `KLambda` renaming a nested `it` local.
fn unit_extras(w: &mut World) -> UnitAst {
    let iface = "Lcom/in/test/Iface;";
    let outer = "Lcom/in/test/Outer;";
    let inner = "Lcom/in/test/Outer$Inner;";
    let obj_cls = "Lcom/in/test/Outer$Single;";
    let str_t = w.j("Ljava/lang/String;");
    let iface_ty = w.t(iface);
    let outer_ty = w.t(outer);
    let inner_ty = w.t(inner);
    let obj_ty = w.t(obj_cls);
    w.env.add_interface(iface_ty);
    w.aliases.set_class(
        inner_ty,
        dexrs_ast::ClassAlias::member("com.in.test", outer_ty, "Inner"),
    );
    w.aliases.set_class(
        obj_ty,
        dexrs_ast::ClassAlias::member("com.in.test", outer_ty, "Single"),
    );

    // interface Iface { fun hi(): Int = 1 }
    let mut c_if = w.class(iface, PUB | AccessFlags::INTERFACE | AccessFlags::ABSTRACT);
    c_if.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Interface)));
    let m_hi = w.m(iface, "hi", "()I");
    let mut mb_hi = Mb::new(m_hi, MethodKind::Instance, PUB, JType::INT);
    mb_hi.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "hi".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::INT),
    }));
    mb_hi.push(ret(int(1)));
    c_if.members.push(mb_hi.done());

    // inner class Inner { fun me(): Outer = this@Outer }
    let mut c_in = w.class(inner, PUB);
    let mut kd_in = KotlinClassDecl::new(KClassKind::Class);
    kd_in.modifiers.flags = KFlags::INNER;
    c_in.kotlin = Some(Box::new(kd_in));
    let m_me = w.m(inner, "me", "()Lcom/in/test/Outer;");
    let mut mb_me = Mb::new(m_me, MethodKind::Instance, PUB, JType::class(outer_ty));
    mb_me.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "me".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::class(outer_ty)),
    }));
    mb_me.push(ret(Expr::synth(
        ExprKind::OuterThis(outer_ty),
        JType::class(outer_ty),
    )));
    c_in.members.push(mb_me.done());

    // data object Single
    let mut c_obj = w.class(obj_cls, PUB);
    let mut kd_obj = KotlinClassDecl::new(KClassKind::DataObject);
    kd_obj.modifiers.flags = KFlags::DATA;
    c_obj.kotlin = Some(Box::new(kd_obj));

    // open class Outer : Iface { val prop: Int = 5; ... }
    let mut c_out = w.class(outer, PUB);
    let mut kd_out = KotlinClassDecl::new(KClassKind::Class);
    kd_out.modifiers.modality = Modality::Open;
    kd_out
        .supertypes
        .push(KType::not_null(JType::class(iface_ty)));
    let f_prop = w.f(outer, "prop", "I");
    kd_out.properties.push(PropertyAst {
        name: "prop".into(),
        ty: KType::not_null(JType::INT),
        mutable: false,
        field: Some(f_prop),
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: Some(int(5)),
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    kd_out.init_order.push(KInit::Property(0));
    c_out.kotlin = Some(Box::new(kd_out));

    // override fun hi(): Int = super<Iface>.hi()
    let m_ohi = w.m(outer, "hi", "()I");
    let mut mb_ohi = Mb::new(m_ohi, MethodKind::Instance, PUB, JType::INT);
    mb_ohi.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "hi".into(),
        modifiers: KModifiers {
            flags: KFlags::OVERRIDE,
            ..KModifiers::default()
        },
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::INT),
    }));
    mb_ohi.push(ret(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::synth(
                ExprKind::Super,
                JType::class(iface_ty),
            ))),
            target: InvokeTarget::Method(m_hi),
            kind: InvokeKind::Super,
            type_args: vec![],
            args: vec![],
        },
        JType::INT,
    )));
    c_out.members.push(mb_ohi.done());

    // fun refs(): Any { this.Inner(); Single; String::length; ::Outer; Outer::prop; val f: (Int) -> Int = { val it2 = it; it2 } }
    let m_refs = w.m(outer, "refs", "()Ljava/lang/Object;");
    let obj_t = w.j("Ljava/lang/Object;");
    let mut mb_r = Mb::new(m_refs, MethodKind::Instance, PUB, obj_t.clone());
    mb_r.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "refs".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(obj_t.clone()),
    }));
    let ctor_out = w.m(outer, "<init>", "()V");
    let len_m = w.m("Ljava/lang/String;", "length", "()I");
    mb_r.push(expr(Expr::synth(
        ExprKind::New {
            outer: Some(Box::new(Expr::synth(
                ExprKind::This,
                JType::class(outer_ty),
            ))),
            ty: JType::class(inner_ty),
            ctor: None,
            args: vec![],
            body: None,
        },
        JType::class(inner_ty),
    )));
    mb_r.push(expr(Expr::synth(
        ExprKind::ObjectRef(obj_ty),
        JType::class(obj_ty),
    )));
    mb_r.push(expr(Expr::synth(
        ExprKind::CallableRef {
            recv: None,
            target: RefTarget::Method(len_m),
            origin: None,
        },
        obj_t.clone(),
    )));
    mb_r.push(expr(Expr::synth(
        ExprKind::CallableRef {
            recv: None,
            target: RefTarget::Ctor(ctor_out),
            origin: None,
        },
        obj_t.clone(),
    )));
    mb_r.push(expr(Expr::synth(
        ExprKind::CallableRef {
            recv: None,
            target: RefTarget::Property(PropRef::Kotlin(PropertyId {
                class: c_out.id,
                index: 0,
            })),
            origin: None,
        },
        obj_t.clone(),
    )));
    // Implicit-`it` lambda containing a local hinted `"it"` -> renamed to `it2`!
    let p_it = mb_r.var(w, JType::INT, Some("it"));
    let v_nested_it = mb_r.var(w, JType::INT, Some("it"));
    mb_r.m.body.locals[v_nested_it.index()].is_final = true;
    mb_r.m.body.locals[v_nested_it.index()].kotlin = Some(KLocal {
        ty: KType::not_null(JType::INT),
        null: KNull::NotNull,
        explicit_type: false,
    });
    let fn1_t = w.j("Lkotlin/jvm/functions/Function1;");
    let v_fn = mb_r.var(w, fn1_t.clone(), Some("f"));
    mb_r.m.body.locals[v_fn.index()].is_final = true;
    mb_r.m.body.locals[v_fn.index()].kotlin = Some(KLocal {
        ty: KType {
            ty: fn1_t.clone(),
            nullable: false,
            flexible: false,
            mutable: false,
            args: vec![],
            fun_type: Some(Box::new(KFunType {
                receiver: None,
                params: vec![KType::not_null(JType::INT)],
                ret: KType::not_null(JType::INT),
                suspend: false,
                composable: false,
            })),
        },
        null: KNull::NotNull,
        explicit_type: true,
    });
    let it_lam = Expr::synth(
        ExprKind::KLambda(Box::new(KLambda {
            params: vec![LambdaParam {
                local: p_it,
                typed: false,
                it: true,
            }],
            body: KBlock {
                stmts: vec![decl(v_nested_it, Some(local(p_it, &JType::INT)))],
                value: Some(Box::new(local(v_nested_it, &JType::INT))),
            },
            suspend: false,
            composable: false,
            receiver: None,
            sam_ctor: None,
            origin: LambdaOrigin::Impl(m_refs),
        })),
        fn1_t,
    );
    mb_r.push(decl(v_fn, Some(it_lam)));
    mb_r.push(ret(local(v_fn, &obj_t)));
    c_out.members.push(mb_r.done());

    // suspend fun work(): Any { return coroutineContext }
    let m_susp = w.m(outer, "work", "()Ljava/lang/Object;");
    let mut mb_s = Mb::new(m_susp, MethodKind::Instance, PUB, obj_t.clone());
    mb_s.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "work".into(),
        modifiers: KModifiers {
            flags: KFlags::SUSPEND,
            ..KModifiers::default()
        },
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(obj_t.clone()),
    }));
    mb_s.push(ret(Expr::synth(ExprKind::CoroutineContext, obj_t)));
    c_out.members.push(mb_s.done());

    c_out.members.push(MemberAst::Class(c_in.id));
    c_out.members.push(MemberAst::Class(c_obj.id));
    // Also place `Iface` as a member of a separate facade or inside `Outer`? Wait: `Outer`
    // extends `Iface`, so make `Iface` its own top-level file! Actually returning two units
    // or putting `Iface` in a second unit is cleanest; let's attach `Iface` as a sibling file
    // or nest `Iface` as a member? `class Outer : Outer.Iface` works in Kotlin too! Wait:
    // simpler — return `c_if` via a separate helper or keep `unit_extras` returning `(UnitAst, UnitAst)`.
    let _ = str_t;
    for m in c_out.methods() {
        verify_kotlin_method(&c_out, m, Some(&w.sym)).unwrap();
    }
    let _ = c_if;
    kt_unit(c_out.id, vec![c_out, c_in, c_obj], None)
}

fn unit_iface(w: &mut World) -> UnitAst {
    let iface = "Lcom/in/test/Iface;";
    let mut c_if = w.class(iface, PUB | AccessFlags::INTERFACE | AccessFlags::ABSTRACT);
    c_if.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Interface)));
    let m_hi = w.m(iface, "hi", "()I");
    let mut mb_hi = Mb::new(m_hi, MethodKind::Instance, PUB, JType::INT);
    mb_hi.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "hi".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::INT),
    }));
    mb_hi.push(ret(int(1)));
    c_if.members.push(mb_hi.done());
    kt_unit(c_if.id, vec![c_if], None)
}

#[test]
fn kotlin_printer_compiles_with_kotlinc_and_binds_sec56_members() {
    let Some(kotlinc) = find_kotlinc() else {
        eprintln!("skipping kotlinc test: kotlinc not found on PATH");
        return;
    };

    let mut w = World::new();
    w.opts = PrintOptions {
        tidy: true,
        ..PrintOptions::default()
    };
    let u_decls = unit_names_decls_literals(&mut w);
    let u_stmts = unit_stmt_expr_diffs(&mut w);
    let u_bind = unit_sec56_bindings(&mut w);
    let u_iface = unit_iface(&mut w);
    let u_extras = unit_extras(&mut w);

    let out_decls = print_kt(&w, &u_decls);
    let out_stmts = print_kt(&w, &u_stmts);
    let out_bind = print_kt(&w, &u_bind);
    let out_iface = print_kt(&w, &u_iface);
    let out_extras = print_kt(&w, &u_extras);

    // Text-level sanity checks before compiling
    let t_decls = out_decls.file_text();
    let t_stmts = out_stmts.file_text();
    let t_bind = out_bind.file_text();
    let t_iface = out_iface.file_text();
    let t_extras = out_extras.file_text();
    assert!(
        out_decls.no_form.is_empty(),
        "decls no_form: {:?}",
        out_decls.no_form
    );
    assert!(
        out_stmts.no_form.is_empty(),
        "stmts no_form: {:?}",
        out_stmts.no_form
    );
    assert!(
        out_bind.no_form.is_empty(),
        "bind no_form: {:?}",
        out_bind.no_form
    );
    assert!(
        out_iface.no_form.is_empty(),
        "iface no_form: {:?}",
        out_iface.no_form
    );
    assert!(
        out_extras.no_form.is_empty(),
        "extras no_form: {:?}",
        out_extras.no_form
    );
    assert!(t_extras.contains("data object Single"), "{t_extras}");
    assert!(!t_extras.contains("data data object"), "{t_extras}");
    assert!(t_extras.contains("this@Outer"), "{t_extras}");
    assert!(t_extras.contains("super<Iface>.hi()"), "{t_extras}");
    assert!(
        t_extras.contains("import kotlin.coroutines.coroutineContext"),
        "{t_extras}"
    );
    assert!(t_extras.contains("val it2 = it"), "{t_extras}");

    // Nested comment escaping (§5.4)
    assert!(
        t_decls.contains("outer / * nested / * comment * / still * / ok"),
        "{t_decls}"
    );
    assert!(
        t_decls.contains("note with / * nested * / and * / end"),
        "{t_decls}"
    );
    // Backtick escaping & package segment escaping (§5.1)
    assert!(t_decls.contains("package com.`in`.test"), "{t_decls}");
    assert!(t_decls.contains("val `in`: Int = 7"), "{t_decls}");
    assert!(t_decls.contains("val `a-b`: Int"), "{t_decls}");
    // `field` renamed inside property getter (§5.1)
    assert!(!t_decls.contains("val field = 42"), "{t_decls}");
    assert!(t_decls.contains("val field2 = 42"), "{t_decls}");
    // Casts: nullable `as String?` vs known non-null `as CharSequence` (§5.3)
    assert!(t_decls.contains("obj as String?"), "{t_decls}");
    assert!(
        t_decls.contains("\"hi\\$there\\u000c\" as CharSequence"),
        "{t_decls}"
    );
    // §5.6 text checks
    assert!(t_bind.contains("list.removeAt(0)"), "{t_bind}");
    assert!(
        t_bind.contains("(o as java.lang.Object).wait()"),
        "{t_bind}"
    );
    assert!(t_bind.contains("Callable { 42 }"), "{t_bind}");
    assert!(t_bind.contains("bean.url"), "{t_bind}");
    assert!(t_bind.contains("bean.isActive"), "{t_bind}");
    assert!(t_bind.contains("bean.name"), "{t_bind}");
    assert!(t_bind.contains("shad.getX()"), "{t_bind}");
    assert!(t_bind.contains("java.lang.Integer.TYPE"), "{t_bind}");
    assert!(t_bind.contains("Int::class.javaObjectType"), "{t_bind}");
    assert!(t_bind.contains("Any::class.java"), "{t_bind}");
    assert!(t_bind.contains("-0x100 shl n"), "{t_bind}");
    assert!(t_bind.contains("0x7FFFFFFF and x"), "{t_bind}");
    assert!(t_bind.contains("Int.MIN_VALUE and x"), "{t_bind}");

    // Source map offset check
    let fsm = out_decls.file_source_map();
    assert!(!fsm.spans.is_empty());

    // Compile Java helper classes for the Java property syntax tests (`JavaBean`, `ShadowedBean`),
    // then batch-compile all three printed Kotlin units in ONE `kotlinc` invocation!
    let dir = make_work_dir("std");
    let java_dir = dir.join("java");
    let kt_dir = dir.join("kt");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&java_dir).unwrap();
    std::fs::create_dir_all(&kt_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();

    // Note: Java does not allow `in` as a package identifier? Wait: `in` IS a valid Java
    // identifier! (Only Kotlin makes `in` a hard keyword!)
    std::fs::write(
        java_dir.join("JavaBean.java"),
        "package com.in.test;\npublic class JavaBean {\n  public String getURL() { return \"u\"; }\n  public boolean isActive() { return true; }\n  public String getName() { return \"n\"; }\n}\n",
    )
    .unwrap();
    std::fs::write(
        java_dir.join("ShadowedBean.java"),
        "package com.in.test;\npublic class ShadowedBean {\n  public int x = 1;\n  public int getX() { return 2; }\n}\n",
    )
    .unwrap();
    let javac = Command::new("javac")
        .arg("-d")
        .arg(&out_dir)
        .arg(java_dir.join("JavaBean.java"))
        .arg(java_dir.join("ShadowedBean.java"))
        .output()
        .expect("run javac");
    assert!(
        javac.status.success(),
        "javac failed:\n{}",
        String::from_utf8_lossy(&javac.stderr)
    );

    let f_decls = kt_dir.join("Decls.kt");
    let f_stmts = kt_dir.join("Stmts.kt");
    let f_bind = kt_dir.join("Bindings.kt");
    let f_iface = kt_dir.join("Iface.kt");
    let f_extras = kt_dir.join("Extras.kt");
    std::fs::write(&f_decls, &t_decls).unwrap();
    std::fs::write(&f_stmts, &t_stmts).unwrap();
    std::fs::write(&f_bind, &t_bind).unwrap();
    std::fs::write(&f_iface, &t_iface).unwrap();
    std::fs::write(&f_extras, &t_extras).unwrap();

    let kt_res = Command::new(&kotlinc)
        .args(["-jvm-target", "17", "-nowarn", "-classpath"])
        .arg(&out_dir)
        .arg("-d")
        .arg(&out_dir)
        .arg(&f_decls)
        .arg(&f_stmts)
        .arg(&f_bind)
        .arg(&f_iface)
        .arg(&f_extras)
        .output()
        .expect("run kotlinc");
    assert!(
        kt_res.status.success(),
        "kotlinc failed!\nstderr:\n{}\n--- Decls.kt ---\n{t_decls}\n--- Stmts.kt ---\n{t_stmts}\n--- Bindings.kt ---\n{t_bind}\n--- Iface.kt ---\n{t_iface}\n--- Extras.kt ---\n{t_extras}",
        String::from_utf8_lossy(&kt_res.stderr)
    );

    // Verify §5.6 bytecode bindings with `javap -c` on `Bindings.class`!
    let bind_class = out_dir.join("com/in/test/Bindings.class");
    let javap = Command::new("javap")
        .args(["-c", "-p"])
        .arg(&bind_class)
        .output()
        .expect("run javap");
    assert!(javap.status.success(), "javap failed");
    let bc = String::from_utf8_lossy(&javap.stdout);

    for expected in [
        // Mapped builtins (§5.6)
        "java/util/List.remove:(I)Ljava/lang/Object;",
        "java/lang/String.length:()I",
        "java/lang/CharSequence.length:()I",
        "java/util/Collection.size:()I",
        "java/util/Map.size:()I",
        "java/util/Map.keySet:()Ljava/util/Set;",
        "java/util/Map.values:()Ljava/util/Collection;",
        "java/util/Map.entrySet:()Ljava/util/Set;",
        "java/lang/String.charAt:(I)C",
        "java/lang/CharSequence.charAt:(I)C",
        "java/lang/Number.intValue:()I",
        "java/lang/Number.longValue:()J",
        "java/lang/Number.shortValue:()S",
        "java/lang/Number.byteValue:()B",
        "java/lang/Number.floatValue:()F",
        "java/lang/Number.doubleValue:()D",
        "java/lang/Thread$State.ordinal:()I",
        "java/lang/Thread$State.name:()Ljava/lang/String;",
        "java/lang/Throwable.getMessage:()Ljava/lang/String;",
        "java/lang/Throwable.getCause:()Ljava/lang/Throwable;",
        "java/lang/Object.getClass:()Ljava/lang/Class;",
        "java/util/Map$Entry.getKey:()Ljava/lang/Object;",
        "java/util/Map$Entry.getValue:()Ljava/lang/Object;",
        "java/lang/Object.wait:()V",
        "java/lang/Object.wait:(J)V",
        "java/lang/Object.wait:(JI)V",
        "java/lang/Object.notify:()V",
        "java/lang/Object.notifyAll:()V",
        // SAM argument bound to Callable overload, NOT Runnable
        "java/util/concurrent/ExecutorService.submit:(Ljava/util/concurrent/Callable;)Ljava/util/concurrent/Future;",
        // Java property syntax (unshadowed & shadowed fallback)
        "com/in/test/JavaBean.getURL:()Ljava/lang/String;",
        "com/in/test/JavaBean.isActive:()Z",
        "com/in/test/JavaBean.getName:()Ljava/lang/String;",
        "com/in/test/ShadowedBean.getX:()I",
        // Class literals (§5.6)
        "java/lang/Integer.TYPE:Ljava/lang/Class;",
        "class java/lang/Integer",
        "class java/lang/Object",
        "class java/lang/String",
        "class java/util/List",
        // Tidy hex integer literals: `-0x100 shl n` is `ishl`, NOT `lshl`
        "ishl",
        "iand",
        "lshl",
        "land",
    ] {
        assert!(
            bc.contains(expected),
            "§5.6 binding missing `{expected}` in javap output:\n{bc}"
        );
    }
    // Make sure `List.remove(Object)` was NOT bound, and `ShadowedBean.x` field was NOT read.
    assert!(
        !bc.contains("java/util/List.remove:(Ljava/lang/Object;)"),
        "List.remove(int) bound to wrong overload!\n{bc}"
    );
    assert!(
        !bc.contains("com/in/test/ShadowedBean.x:I"),
        "ShadowedBean.getX() bound to field x!\n{bc}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compose_forms_compile_with_compose_compiler_plugin() {
    let Some(kotlinc) = find_kotlinc() else {
        eprintln!("skipping compose test: kotlinc not found on PATH");
        return;
    };
    let Some((plugin, aar, coll)) = find_compose_jars() else {
        eprintln!("skipping compose test: Compose plugin or runtime 1.7.6 AAR not found");
        return;
    };

    let mut w = World::new();
    let u = unit_compose_forms(&mut w);
    let out = print_kt(&w, &u);
    assert!(out.no_form.is_empty(), "compose no_form: {:?}", out.no_form);
    let text = out.file_text();
    assert!(text.contains("@file:JvmName(\"ComposeFormsKt\")"), "{text}");
    assert!(
        text.contains("import androidx.compose.runtime.Composable"),
        "{text}"
    );
    assert!(
        text.contains("import androidx.compose.runtime.remember"),
        "{text}"
    );
    assert!(
        text.contains("import androidx.compose.runtime.key"),
        "{text}"
    );
    assert!(text.contains("@Composable fun greeting("), "{text}");
    assert!(text.contains("remember(name)"), "{text}");
    assert!(text.contains("key(name, count)"), "{text}");
    assert!(
        text.contains("/* dex-rs: Compose boilerplate elided */"),
        "expected §4.4 Compose elision comment:\n{text}"
    );
    assert!(
        text.contains("return@remember 42"),
        "expected return@remember inside remember calc:\n{text}"
    );
    assert!(
        !text.contains("lam0@"),
        "outer composable lambda should not get a return label for remember's return:\n{text}"
    );

    let dir = make_work_dir("compose");
    let jar_dir = dir.join("jar");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&jar_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();
    if !extract_aar_classes_jar(&aar, &jar_dir) {
        eprintln!("skipping compose test: unzip failed on {}", aar.display());
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let runtime_jar = jar_dir.join("classes.jar");
    let mut cp = runtime_jar.to_string_lossy().into_owned();
    if let Some(c) = coll {
        cp.push(':');
        cp.push_str(&c.to_string_lossy());
    }

    let kt_file = dir.join("ComposeForms.kt");
    std::fs::write(&kt_file, &text).unwrap();

    let res = Command::new(&kotlinc)
        .args(["-jvm-target", "17", "-nowarn"])
        .arg(format!("-Xplugin={}", plugin.display()))
        .args(["-classpath", &cp])
        .arg("-d")
        .arg(&out_dir)
        .arg(&kt_file)
        .output()
        .expect("run kotlinc with compose plugin");
    assert!(
        res.status.success(),
        "kotlinc + compose plugin failed!\nstderr:\n{}\n--- ComposeForms.kt ---\n{text}",
        String::from_utf8_lossy(&res.stderr)
    );

    // Verify Compose plugin transformed `@Composable fun greeting` to take `Composer`!
    let cls_file = out_dir.join("com/in/test/ComposeFormsKt.class");
    let javap = Command::new("javap")
        .args(["-s", "-p"])
        .arg(&cls_file)
        .output()
        .expect("run javap");
    assert!(javap.status.success(), "javap failed");
    let sigs = String::from_utf8_lossy(&javap.stdout);
    assert!(
        sigs.contains("Landroidx/compose/runtime/Composer;"),
        "Compose plugin did not inject Composer parameter:\n{sigs}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn kotlin_cast_prints_non_null_covers_all_kotlin_exprs() {
    let mut w = World::new();
    let obj_t = w.j("Ljava/lang/Object;");
    let str_t = w.j("Ljava/lang/String;");
    let m = w.m("Lp/C;", "f", "()V");
    let obj_ty = w.t("Lp/Obj;");

    let non_null_exprs = vec![
        Expr::synth(
            ExprKind::NotNull(Box::new(Expr::lit(Literal::Null, obj_t.clone()))),
            obj_t.clone(),
        ),
        Expr::synth(
            ExprKind::StringTemplate(vec![TemplatePart::Text(JString::from("hi"))]),
            str_t.clone(),
        ),
        Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params: vec![],
                body: KBlock::stmts(vec![]),
                suspend: false,
                composable: false,
                receiver: None,
                sam_ctor: None,
                origin: LambdaOrigin::Impl(m),
            })),
            obj_t.clone(),
        ),
        Expr::synth(
            ExprKind::CallableRef {
                recv: None,
                target: RefTarget::Method(m),
                origin: None,
            },
            obj_t.clone(),
        ),
        Expr::synth(ExprKind::ObjectRef(obj_ty), obj_t.clone()),
        Expr::synth(
            ExprKind::Range {
                from: Box::new(int(0)),
                to: Box::new(int(5)),
                kind: RangeKind::Closed,
                step: None,
            },
            obj_t.clone(),
        ),
        Expr::synth(
            ExprKind::In {
                e: Box::new(int(1)),
                range: Box::new(int(2)),
                negated: false,
            },
            JType::BOOLEAN,
        ),
        Expr::synth(ExprKind::CoroutineContext, obj_t.clone()),
    ];
    for e in &non_null_exprs {
        assert!(kotlin_cast_prints_non_null(e), "expected non-null: {e:?}");
        let cast = Expr::synth(
            ExprKind::Cast {
                ty: str_t.clone(),
                e: Box::new(e.clone()),
            },
            str_t.clone(),
        );
        assert!(kotlin_cast_prints_non_null(&cast));
        let prim_cast = Expr::synth(
            ExprKind::Cast {
                ty: JType::INT,
                e: Box::new(e.clone()),
            },
            JType::INT,
        );
        assert!(!kotlin_cast_prints_non_null(&prim_cast));
    }
    assert!(!kotlin_cast_prints_non_null(&Expr::lit(
        Literal::Null,
        obj_t
    )));
}

#[test]
fn kotlin_robustness_deep_nesting_malformed_and_linear_scaling() {
    // 1. Small-stack (2 MiB) deep nesting checks for all previously overflowing paths.
    let handle = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            // (a) 30,000-dim JType::Array in ClassLit (kt_class_literal_ty) and annotation return (kt_annotation_type)
            let mut w = World::new();
            let obj_t = w.j("Ljava/lang/Object;");
            let mut deep_arr1 = obj_t.clone();
            let mut deep_arr2 = obj_t.clone();
            for _ in 0..30_000 {
                deep_arr1 = deep_arr1.array_of();
                deep_arr2 = deep_arr2.array_of();
            }
            let mut c = w.class("Lp/Deep;", PUB);
            let m = w.m("Lp/Deep;", "lit", "()Ljava/lang/Class;");
            let mut mb = Mb::new(m, MethodKind::Instance, PUB, w.j("Ljava/lang/Class;"));
            mb.push(ret(Expr::synth(
                ExprKind::ClassLit(deep_arr1),
                w.j("Ljava/lang/Class;"),
            )));
            c.members.push(mb.done());
            let mut ann = w.class(
                "Lp/DeepAnn;",
                PUB | AccessFlags::INTERFACE | AccessFlags::ABSTRACT | AccessFlags::ANNOTATION,
            );
            ann.kind = dexrs_ast::JClassKind::Annotation;
            let am = w.m("Lp/DeepAnn;", "v", "()[Ljava/lang/Object;");
            let amb = Mb::new(
                am,
                MethodKind::Instance,
                PUB | AccessFlags::ABSTRACT,
                deep_arr2,
            );
            ann.members.push(amb.done());
            let u1 = kt_unit(c.id, vec![c], None);
            let out1 = print_kt(&w, &u1);
            assert!(
                !out1.too_deep.is_empty(),
                "30k-dim ClassLit must hit too_deep"
            );
            assert!(out1.body.contains("dexrs$tooDeep"));
            let u2 = kt_unit(ann.id, vec![ann], None);
            let out2 = print_kt(&w, &u2);
            assert!(
                !out2.too_deep.is_empty(),
                "30k-dim annotation type must hit too_deep"
            );
            assert!(out2.body.contains("dexrs$tooDeep"));
            std::mem::forget((u1, u2));

            // (b) 40,000-deep Cast chain in kotlin_cast_prints_non_null and print_kotlin
            let mut w_cast = World::new();
            let ot = w_cast.j("Ljava/lang/Object;");
            let mut deep_cast = Expr::synth(ExprKind::This, ot.clone());
            for _ in 0..40_000 {
                deep_cast = Expr::synth(
                    ExprKind::Cast {
                        ty: ot.clone(),
                        e: Box::new(deep_cast),
                    },
                    ot.clone(),
                );
            }
            assert!(kotlin_cast_prints_non_null(&deep_cast));
            let mut cc = w_cast.class("Lp/DeepCast;", PUB);
            let mc = w_cast.m("Lp/DeepCast;", "f", "()Ljava/lang/Object;");
            let mut mbc = Mb::new(mc, MethodKind::Instance, PUB, ot);
            mbc.push(ret(deep_cast));
            cc.members.push(mbc.done());
            let uc = kt_unit(cc.id, vec![cc], None);
            let outc = print_kt(&w_cast, &uc);
            assert!(!outc.too_deep.is_empty());
            std::mem::forget(uc);

            // (c) 5,000-dim NewArray (kt_new_array)
            let mut w_na = World::new();
            let mut na_ty = JType::INT;
            for _ in 0..5_000 {
                na_ty = na_ty.array_of();
            }
            let dims: Vec<Expr> = (0..5_000).map(|_| int(1)).collect();
            let mut cna = w_na.class("Lp/DeepNewArr;", PUB);
            let mna = w_na.m("Lp/DeepNewArr;", "f", "()Ljava/lang/Object;");
            let obj_na = w_na.j("Ljava/lang/Object;");
            let mut mbna = Mb::new(mna, MethodKind::Instance, PUB, obj_na.clone());
            mbna.push(ret(Expr::synth(
                ExprKind::NewArray {
                    ty: na_ty,
                    dims,
                    init: None,
                },
                obj_na,
            )));
            cna.members.push(mbna.done());
            let una = kt_unit(cna.id, vec![cna], None);
            let outna = print_kt(&w_na, &una);
            assert!(
                !outna.too_deep.is_empty(),
                "5k-dim NewArray must hit too_deep"
            );
            std::mem::forget(una);

            // (d) 10,000-deep NotNull spine as second statement (expr_starts_continuation)
            let mut w_nn = World::new();
            let ot2 = w_nn.j("Ljava/lang/Object;");
            let mut deep_nn = Expr::synth(ExprKind::This, ot2.clone());
            for _ in 0..10_000 {
                deep_nn = Expr::synth(ExprKind::NotNull(Box::new(deep_nn)), ot2.clone());
            }
            let mut cnn = w_nn.class("Lp/DeepCont;", PUB);
            let mnn = w_nn.m("Lp/DeepCont;", "f", "()V");
            let mut mbnn = Mb::new(mnn, MethodKind::Instance, PUB, JType::VOID);
            mbnn.push(expr(int(1)));
            mbnn.push(expr(deep_nn));
            cnn.members.push(mbnn.done());
            let unn = kt_unit(cnn.id, vec![cnn], None);
            let outnn = print_kt(&w_nn, &unn);
            assert!(!outnn.too_deep.is_empty());
            std::mem::forget(unn);
        })
        .expect("spawn 2MiB stack thread");
    handle.join().expect("deep nesting thread panicked");

    // 2. Nested bitwise compound assignment on ArrayIndex must NOT blow up exponentially.
    {
        let mut w = World::new();
        let mut c = w.class("Lp/BitAssign;", PUB);
        let m = w.m("Lp/BitAssign;", "f", "([I)V");
        let mut mb = Mb::new(m, MethodKind::Instance, PUB, JType::VOID);
        let p_a = mb.param(&mut w, JType::INT.array_of(), "a");
        let mut cur = int(0);
        for _ in 0..25 {
            cur = Expr::synth(
                ExprKind::Assign {
                    target: Box::new(Expr::synth(
                        ExprKind::ArrayIndex {
                            arr: Box::new(local(p_a, &JType::INT.array_of())),
                            idx: Box::new(cur),
                        },
                        JType::INT,
                    )),
                    op: Some(JBinOp::And),
                    value: Box::new(int(1)),
                },
                JType::INT,
            );
        }
        mb.push(expr(cur));
        c.members.push(mb.done());
        let u = kt_unit(c.id, vec![c], None);
        let out = print_kt(&w, &u);
        assert!(
            out.body.len() < 2048,
            "nested compound bitwise assign blew up to {} bytes",
            out.body.len()
        );
        assert!(
            out.no_form
                .iter()
                .any(|(_, r)| r.contains("compound bitwise assignment")),
            "expected no_form for complex compound bitwise target: {:?}",
            out.no_form
        );
    }

    // 3. Large property count in KotlinClassDecl prints linearly (not O(P^2)).
    let measure_props = |n: usize| -> std::time::Duration {
        let mut w = World::new();
        let mut c = w.class("Lp/ManyProps;", PUB);
        let mut kd = KotlinClassDecl::new(KClassKind::Class);
        for i in 0..n {
            kd.properties.push(PropertyAst {
                name: format!("p{i}").into(),
                ty: KType::not_null(JType::INT),
                mutable: false,
                field: None,
                getter: None,
                setter: None,
                setter_access: None,
                lateinit: false,
                constant: false,
                jvm_field: false,
                init: Some(int(i as i32)),
                delegate: None,
                get_body: None,
                set_body: None,
                annotations: vec![],
                modifiers: KModifiers::default(),
            });
            kd.init_order.push(KInit::Property(i as u32));
        }
        c.kotlin = Some(Box::new(kd));
        let u = kt_unit(c.id, vec![c], None);
        let t0 = std::time::Instant::now();
        let out = print_kt(&w, &u);
        let dt = t0.elapsed();
        assert!(out.body.contains("val p0: Int = 0"));
        dt
    };
    let t_small = measure_props(1_000);
    let t_large = measure_props(4_000);
    // 4x input should scale roughly 4x (allow generous 12x slack for loaded CI; O(P^2) is ~16x+).
    let bound = t_small
        .mul_f64(12.0)
        .max(std::time::Duration::from_millis(200));
    assert!(
        t_large <= bound,
        "kt_class_code scaled super-linearly: 1k={t_small:?}, 4k={t_large:?}"
    );

    // 4. Malformed Kotlin trees print without panicking.
    {
        let mut w = World::new();
        let mut c = w.class("Lp/Malformed;", PUB);
        let mut kd = KotlinClassDecl::new(KClassKind::Class);
        kd.init_order.push(KInit::Property(999)); // out-of-range property index
        c.kotlin = Some(Box::new(kd));
        let m = w.m("Lp/Malformed;", "bad", "()V");
        let mut mb = Mb::new(m, MethodKind::Instance, PUB, JType::VOID);
        // Unknown local, empty NewArray, non-array NewArray, unknown PropertyId
        mb.push(expr(Expr::synth(ExprKind::Local(LocalId(42)), JType::INT)));
        mb.push(expr(Expr::synth(
            ExprKind::NewArray {
                ty: JType::INT,
                dims: vec![],
                init: None,
            },
            JType::INT,
        )));
        mb.push(expr(Expr::synth(
            ExprKind::NewArray {
                ty: JType::INT.array_of(),
                dims: vec![],
                init: None,
            },
            JType::INT.array_of(),
        )));
        mb.push(expr(Expr::synth(
            ExprKind::PropertyRead {
                recv: None,
                prop: PropRef::Kotlin(PropertyId {
                    class: ClassId(999),
                    index: 77,
                }),
            },
            JType::INT,
        )));
        c.members.push(mb.done());
        let u = kt_unit(c.id, vec![c], None);
        let out = print_kt(&w, &u);
        assert!(out.body.contains("class Malformed"));
    }
}

#[test]
fn kotlin_review_regressions_compile_with_kotlinc() {
    let Some(kotlinc) = find_kotlinc() else {
        eprintln!("skipping kotlinc regression test: kotlinc not found on PATH");
        return;
    };

    let mut w = World::new();
    let str_t = w.j("Ljava/lang/String;");
    let obj_t = w.j("Ljava/lang/Object;");
    let thr_t = w.j("Ljava/lang/Throwable;");
    let close_t = w.j("Ljava/io/Closeable;");
    let run_t = w.j("Ljava/lang/Runnable;");
    let list_t = w.j("Ljava/util/List;");
    let arr_list_t = w.j("Ljava/util/ArrayList;");
    let arr_list_ty = w.t("Ljava/util/ArrayList;");
    let list_ty = w.t("Ljava/util/List;");
    let thr_ty = w.t("Ljava/lang/Throwable;");
    w.env.add_supertypes(arr_list_ty, &[list_ty]);

    // Unit 1: Root-package class `RootCls`
    let root_cls_desc = "LRootCls;";
    let root_cls_t = w.j(root_cls_desc);
    let mut c_root = w.class(root_cls_desc, PUB);
    c_root.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Class)));
    let u_root = kt_unit(c_root.id, vec![c_root], None);

    // Unit 2: Cross-package facade `other.HelperKt` with top-level fun `topFn` and property `topProp`
    let helper_desc = "Lother/HelperKt;";
    let helper_ty = w.t(helper_desc);
    w.env.add_kotlin_facade(helper_ty);
    let mut c_helper = w.class(helper_desc, PUB);
    let mut kd_h = KotlinClassDecl::new(KClassKind::Class);
    let f_top = w.f(helper_desc, "topProp", "I");
    kd_h.properties.push(PropertyAst {
        name: "topProp".into(),
        ty: KType::not_null(JType::INT),
        mutable: false,
        field: Some(f_top),
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: Some(int(7)),
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    kd_h.init_order.push(KInit::Property(0));
    c_helper.kotlin = Some(Box::new(kd_h));
    let m_top_fn = w.m(helper_desc, "topFn", "()I");
    let mut mb_tf = Mb::new(
        m_top_fn,
        MethodKind::Static,
        PUB | AccessFlags::STATIC,
        JType::INT,
    );
    mb_tf.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "topFn".into(),
        modifiers: KModifiers::default(),
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::INT),
    }));
    mb_tf.push(ret(int(99)));
    c_helper.members.push(mb_tf.done());
    let helper_prop_id = PropertyId {
        class: c_helper.id,
        index: 0,
    };
    w.env.add_kotlin_property(helper_prop_id, "topProp");
    w.env.add_kotlin_property_owner(helper_prop_id, helper_ty);
    let u_helper = kt_unit(
        c_helper.id,
        vec![c_helper],
        Some(FacadeDecl {
            class: ClassId(1),
            kind: FacadeKind::File,
            jvm_name: Some("HelperKt".into()),
        }),
    );

    // Unit 3: Type-param shadowing + raw generic `p.Box<T>` referencing `q.T` and raw `p.Box`
    let q_t_desc = "Lq/T;";
    let q_t_j = w.j(q_t_desc);
    let mut c_qt = w.class(q_t_desc, PUB);
    c_qt.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Class)));
    let u_qt = kt_unit(c_qt.id, vec![c_qt], None);

    let box_desc = "Lp/Box;";
    let box_j = w.j(box_desc);
    let mut c_box = w.class(box_desc, PUB);
    let mut kd_box = KotlinClassDecl::new(KClassKind::Class);
    kd_box.type_params.push(dexrs_ast::KTypeParam {
        name: "T".into(),
        variance: dexrs_ast::KVariance::Invariant,
        reified: false,
        bounds: vec![],
    });
    c_box.kotlin = Some(Box::new(kd_box));
    let m_box = w.m(box_desc, "use", "(Lq/T;Lp/Box;)Lq/T;");
    let mut mb_box = Mb::new(m_box, MethodKind::Instance, PUB, q_t_j.clone());
    let p_qt = mb_box.param(&mut w, q_t_j.clone(), "t");
    let p_bx = mb_box.param(&mut w, box_j.clone(), "b");
    mb_box.push(expr(local(p_bx, &box_j)));
    mb_box.push(ret(local(p_qt, &q_t_j)));
    c_box.members.push(mb_box.done());
    let u_box = kt_unit(c_box.id, vec![c_box], None);

    // Unit 4: Main regression class `p.Reg` covering:
    // - Try-with-resources (two sequential TWR with same local name + multi-resource TWR with catch/finally)
    // - Elvis with jumping default inside `==`
    // - Switch with non-final default & Byte/Char subjects with Literal::Int labels
    // - While { Switch { if (c) break; x ?: break } }
    // - TryExpr::finally with return inside lambda & unlabeled break inside labeled block in loop
    // - Method refs (array ctor, Throwable::message, MutableList::removeAt, JavaReceiver wait)
    // - Callable refs (bound ctor outer::Inner, cross-package facade ::topFn, JavaReceiver)
    // - Cross-unit facade property access `topProp`
    // - Object final methods (getClass/wait on interface Runnable without Object in supertypes)
    // - Root-package `RootCls` referenced from `package p`
    // - Simple bitwise compound assignment (`x &= 0xFF`)
    let reg_desc = "Lp/Reg;";
    let inner_desc = "Lp/Reg$In;";
    let reg_ty = w.t(reg_desc);
    let inner_ty = w.t(inner_desc);
    w.aliases
        .set_class(inner_ty, dexrs_ast::ClassAlias::member("p", reg_ty, "In"));
    let mut c_reg = w.class(reg_desc, PUB);
    let mut kd_reg = KotlinClassDecl::new(KClassKind::Class);
    kd_reg.modifiers.modality = Modality::Open;
    // Property with custom getter/setter JVM name -> `@get:JvmName` / `@set:JvmName`
    let g_m = w.m(reg_desc, "customGetX", "()I");
    let s_m = w.m(reg_desc, "customSetX", "(I)V");
    kd_reg.properties.push(PropertyAst {
        name: "x".into(),
        ty: KType::not_null(JType::INT),
        mutable: true,
        field: None,
        getter: Some(g_m),
        setter: Some(s_m),
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: Some(int(1)),
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    kd_reg.init_order.push(KInit::Property(0));
    c_reg.kotlin = Some(Box::new(kd_reg));

    // Inner class `inner class In`
    let mut c_in = w.class(inner_desc, PUB);
    let mut kd_in = KotlinClassDecl::new(KClassKind::Class);
    kd_in.modifiers.flags = KFlags::INNER;
    c_in.kotlin = Some(Box::new(kd_in));
    c_reg.members.push(MemberAst::Class(c_in.id));

    // `internal open fun internalOp()` whose JVM name is `internalOp$test` -> MUST NOT emit @JvmName!
    let m_int_op = w.m(reg_desc, "internalOp$test", "()I");
    let mut mb_io = Mb::new(m_int_op, MethodKind::Instance, PUB, JType::INT);
    mb_io.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "internalOp".into(),
        modifiers: KModifiers {
            visibility: KVisibility::Internal,
            modality: Modality::Open,
            flags: KFlags::NONE,
            jvm: vec![],
        },
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::INT),
    }));
    mb_io.push(ret(int(1)));
    c_reg.members.push(mb_io.done());

    // Function with BOTH `m.throws = [Throwable]` AND `JvmAnnotation::Throws([Throwable])` -> deduplicated `@Throws(Throwable::class)`
    let m_thr = w.m(reg_desc, "mayThrow", "()V");
    let mut mb_thr = Mb::new(m_thr, MethodKind::Instance, PUB, JType::VOID);
    mb_thr.m.throws.push(thr_t.clone());
    mb_thr.m.kotlin = Some(Box::new(KotlinFunDecl {
        name: "mayThrow".into(),
        modifiers: KModifiers {
            jvm: vec![JvmAnnotation::Throws(vec![thr_ty])],
            ..KModifiers::default()
        },
        type_params: vec![],
        receiver: None,
        receiver_local: None,
        params: vec![],
        ret: KType::not_null(JType::VOID),
    }));
    c_reg.members.push(mb_thr.done());

    // Sequential try-with-resources + multi-resource TWR with catch/finally
    let m_twr = w.m(reg_desc, "twr", "(Ljava/io/Closeable;Ljava/io/Closeable;)I");
    let mut mb_twr = Mb::new(m_twr, MethodKind::Instance, PUB, JType::INT);
    let p_c1 = mb_twr.param(&mut w, close_t.clone(), "c1");
    let p_c2 = mb_twr.param(&mut w, close_t.clone(), "c2");
    let r1 = mb_twr.var(&mut w, close_t.clone(), Some("r"));
    let r2 = mb_twr.var(&mut w, close_t.clone(), Some("r"));
    let r3 = mb_twr.var(&mut w, close_t.clone(), Some("rA"));
    let r4 = mb_twr.var(&mut w, close_t.clone(), Some("rB"));
    let ce = mb_twr.var(&mut w, thr_t.clone(), Some("ex"));
    mb_twr.push(Stmt::Try {
        resources: vec![dexrs_ast::TryResource {
            local: r1,
            init: Some(local(p_c1, &close_t)),
        }],
        body: vec![],
        catches: vec![],
        finally: None,
    });
    mb_twr.push(Stmt::Try {
        resources: vec![dexrs_ast::TryResource {
            local: r2,
            init: Some(local(p_c2, &close_t)),
        }],
        body: vec![],
        catches: vec![],
        finally: None,
    });
    mb_twr.push(Stmt::Try {
        resources: vec![
            dexrs_ast::TryResource {
                local: r3,
                init: Some(local(p_c1, &close_t)),
            },
            dexrs_ast::TryResource {
                local: r4,
                init: Some(local(p_c2, &close_t)),
            },
        ],
        body: vec![],
        catches: vec![dexrs_ast::CatchClause {
            types: vec![thr_t.clone()],
            param: ce,
            body: vec![],
        }],
        finally: Some(vec![]),
    });
    mb_twr.push(ret(int(0)));
    c_reg.members.push(mb_twr.done());

    // Elvis jumping default precedence + Switch non-final default & Byte/Char subjects + While/Switch/Elvis break + TryExpr finally
    let m_ctrl = w.m(reg_desc, "ctrl", "(Ljava/lang/Integer;BCI)I");
    let mut mb_ctrl = Mb::new(m_ctrl, MethodKind::Instance, PUB, JType::INT);
    let int_box_t = w.j("Ljava/lang/Integer;");
    let p_ni = mb_ctrl.param(&mut w, int_box_t.clone(), "ni");
    let p_b = mb_ctrl.param(&mut w, JType::BYTE, "b");
    let p_ch = mb_ctrl.param(&mut w, JType::CHAR, "ch");
    let p_x = mb_ctrl.param(&mut w, JType::INT, "x");
    let v_acc = mb_ctrl.var(&mut w, JType::INT, Some("acc"));
    mb_ctrl.push(decl(v_acc, Some(int(3))));
    // Simple local bitwise compound assign: `acc = acc and 0xFF`
    mb_ctrl.push(expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(local(v_acc, &JType::INT)),
            op: Some(JBinOp::And),
            value: Box::new(int(0xFF)),
        },
        JType::INT,
    )));
    // `(ni ?: return 0) == 1`
    let elv_ret = Expr::synth(
        ExprKind::Elvis {
            value: Box::new(local(p_ni, &w.j("Ljava/lang/Integer;"))),
            default: Box::new(ElvisDefault::Return(Some(int(0)))),
        },
        JType::INT,
    );
    mb_ctrl.push(Stmt::If {
        cond: b(JBinOp::Eq, elv_ret, int(1)),
        then: vec![ret(int(1))],
        else_: vec![],
    });
    // Switch with default FIRST (and falling through into case 2)
    mb_ctrl.push(Stmt::Switch {
        subject: local(p_x, &JType::INT),
        cases: vec![
            dexrs_ast::Case {
                labels: vec![],
                is_default: true,
                body: vec![expr(int(1))],
            },
            dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(2))],
                is_default: false,
                body: vec![expr(int(2)), Stmt::Break(None)],
            },
        ],
    });
    // Byte switch with Literal::Int labels
    mb_ctrl.push(Stmt::Switch {
        subject: local(p_b, &JType::BYTE),
        cases: vec![
            dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(1))],
                is_default: false,
                body: vec![Stmt::Break(None)],
            },
            dexrs_ast::Case {
                labels: vec![],
                is_default: true,
                body: vec![Stmt::Break(None)],
            },
        ],
    });
    // Char switch with Literal::Int labels
    mb_ctrl.push(Stmt::Switch {
        subject: local(p_ch, &JType::CHAR),
        cases: vec![dexrs_ast::Case {
            labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(65))],
            is_default: false,
            body: vec![Stmt::Break(None)],
        }],
    });
    // While { Switch { if (x == 0) break; ni ?: break } }
    mb_ctrl.push(Stmt::While {
        cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
        body: vec![Stmt::Switch {
            subject: local(p_x, &JType::INT),
            cases: vec![dexrs_ast::Case {
                labels: vec![dexrs_ast::CaseLabel::Lit(Literal::Int(1))],
                is_default: false,
                body: vec![
                    Stmt::If {
                        cond: b(JBinOp::Eq, local(p_x, &JType::INT), int(0)),
                        then: vec![Stmt::Break(None)],
                        else_: vec![],
                    },
                    expr(Expr::synth(
                        ExprKind::Elvis {
                            value: Box::new(local(p_ni, &w.j("Ljava/lang/Integer;"))),
                            default: Box::new(ElvisDefault::Break(None)),
                        },
                        JType::INT,
                    )),
                ],
            }],
        }],
        label: None,
    });
    // Lambda with `return` inside `TryExpr::finally`
    let v_fn = mb_ctrl.var(&mut w, obj_t.clone(), Some("fnv"));
    mb_ctrl.m.body.locals[v_fn.index()].kotlin = Some(KLocal {
        ty: KType {
            ty: obj_t.clone(),
            nullable: false,
            flexible: false,
            mutable: false,
            args: vec![],
            fun_type: Some(Box::new(KFunType {
                receiver: None,
                params: vec![],
                ret: KType::not_null(JType::INT),
                suspend: false,
                composable: false,
            })),
        },
        null: KNull::NotNull,
        explicit_type: true,
    });
    let lam_try_fin = Expr::synth(
        ExprKind::KLambda(Box::new(KLambda {
            params: vec![],
            body: KBlock::value(Expr::synth(
                ExprKind::TryExpr {
                    body: Box::new(KBlock::value(int(1))),
                    catches: vec![],
                    finally: Some(vec![ret(int(2))]),
                },
                JType::INT,
            )),
            suspend: false,
            composable: false,
            receiver: None,
            sam_ctor: None,
            origin: LambdaOrigin::Impl(m_ctrl),
        })),
        obj_t.clone(),
    );
    mb_ctrl.push(decl(v_fn, Some(lam_try_fin)));
    // Unlabeled `break` inside `TryExpr::finally` inside labeled block inside unlabeled loop
    mb_ctrl.push(Stmt::While {
        cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
        body: vec![Stmt::Labeled {
            label: dexrs_ast::LabelId(9),
            stmt: Box::new(Stmt::Nested(vec![expr(Expr::synth(
                ExprKind::TryExpr {
                    body: Box::new(KBlock::value(int(1))),
                    catches: vec![],
                    finally: Some(vec![Stmt::Break(None)]),
                },
                JType::INT,
            ))])),
        }],
        label: None,
    });
    mb_ctrl.push(ret(local(v_acc, &JType::INT)));
    c_reg.members.push(mb_ctrl.done());

    // Method refs, callable refs, cross-unit facade prop, Object final methods on Runnable, RootCls import
    let m_refs = w.m(reg_desc, "refs", "(Ljava/lang/Runnable;LRootCls;)I");
    let mut mb_refs = Mb::new(m_refs, MethodKind::Instance, PUB, JType::INT);
    let p_run = mb_refs.param(&mut w, run_t.clone(), "r");
    let p_root = mb_refs.param(&mut w, root_cls_t.clone(), "rc");
    // Runnable.getClass() without Object in env.supertypes -> r?.javaClass / r.javaClass
    let m_run_getcls = w.m("Ljava/lang/Runnable;", "getClass", "()Ljava/lang/Class;");
    mb_refs.push(expr(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::synth(
                ExprKind::NotNull(Box::new(local(p_run, &run_t))),
                run_t.clone(),
            ))),
            target: InvokeTarget::Method(m_run_getcls),
            kind: InvokeKind::Virtual,
            type_args: vec![],
            args: vec![],
        },
        w.j("Ljava/lang/Class;"),
    )));
    // Runnable.wait() without Object in env.supertypes -> (r!! as java.lang.Object).wait()
    let m_run_wait = w.m("Ljava/lang/Runnable;", "wait", "()V");
    mb_refs.push(expr(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::synth(
                ExprKind::NotNull(Box::new(local(p_run, &run_t))),
                run_t,
            ))),
            target: InvokeTarget::Method(m_run_wait),
            kind: InvokeKind::Virtual,
            type_args: vec![],
            args: vec![],
        },
        JType::VOID,
    )));
    // Array constructor method refs: `int[]::new`, `String[]::new`
    let f_arr1 = mb_refs.var(&mut w, obj_t.clone(), Some("fArr1"));
    mb_refs.m.body.locals[f_arr1.index()].kotlin = Some(KLocal {
        ty: KType {
            ty: obj_t.clone(),
            nullable: false,
            flexible: false,
            mutable: false,
            args: vec![],
            fun_type: Some(Box::new(KFunType {
                receiver: None,
                params: vec![KType::not_null(JType::INT)],
                ret: KType::not_null(JType::INT.array_of()),
                suspend: false,
                composable: false,
            })),
        },
        null: KNull::NotNull,
        explicit_type: true,
    });
    mb_refs.push(decl(
        f_arr1,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: dexrs_ast::JRefQualifier::Type(JType::INT.array_of()),
                method: None,
                type_args: vec![],
            },
            obj_t.clone(),
        )),
    ));
    let f_arr2 = mb_refs.var(&mut w, obj_t.clone(), Some("fArr2"));
    mb_refs.m.body.locals[f_arr2.index()].kotlin = Some(KLocal {
        ty: KType {
            ty: obj_t.clone(),
            nullable: false,
            flexible: false,
            mutable: false,
            args: vec![],
            fun_type: Some(Box::new(KFunType {
                receiver: None,
                params: vec![KType::not_null(JType::INT)],
                ret: KType::not_null(str_t.clone().array_of()),
                suspend: false,
                composable: false,
            })),
        },
        null: KNull::NotNull,
        explicit_type: true,
    });
    mb_refs.push(decl(
        f_arr2,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: dexrs_ast::JRefQualifier::Type(str_t.clone().array_of()),
                method: None,
                type_args: vec![],
            },
            obj_t.clone(),
        )),
    ));
    // Mapped-builtin method refs: Throwable::getMessage -> Throwable::message, List::remove(I) -> MutableList<*>::removeAt
    let m_get_msg = w.m(
        "Ljava/lang/Throwable;",
        "getMessage",
        "()Ljava/lang/String;",
    );
    let m_list_rem = w.m("Ljava/util/List;", "remove", "(I)Ljava/lang/Object;");
    mb_refs.push(expr(Expr::synth(
        ExprKind::MethodRef {
            qualifier: dexrs_ast::JRefQualifier::Type(thr_t.clone()),
            method: Some(m_get_msg),
            type_args: vec![],
        },
        obj_t.clone(),
    )));
    mb_refs.push(expr(Expr::synth(
        ExprKind::MethodRef {
            qualifier: dexrs_ast::JRefQualifier::Type(list_t.clone()),
            method: Some(m_list_rem),
            type_args: vec![],
        },
        obj_t.clone(),
    )));
    // CallableRef: bound inner ctor `this::In`, cross-package facade `::topFn`, JavaReceiver `Any::wait`
    let m_in_ctor = w.m(inner_desc, "<init>", "()V");
    mb_refs.push(expr(Expr::synth(
        ExprKind::CallableRef {
            recv: Some(Box::new(Expr::synth(ExprKind::This, w.j(reg_desc)))),
            target: RefTarget::Ctor(m_in_ctor),
            origin: None,
        },
        obj_t.clone(),
    )));
    mb_refs.push(expr(Expr::synth(
        ExprKind::CallableRef {
            recv: None,
            target: RefTarget::Method(m_top_fn),
            origin: None,
        },
        obj_t.clone(),
    )));
    let m_obj_wait = w.m("Ljava/lang/Object;", "wait", "()V");
    let f_wait = mb_refs.var(&mut w, obj_t.clone(), Some("fWait"));
    mb_refs.m.body.locals[f_wait.index()].kotlin = Some(KLocal {
        ty: KType {
            ty: obj_t.clone(),
            nullable: false,
            flexible: false,
            mutable: false,
            args: vec![],
            fun_type: Some(Box::new(KFunType {
                receiver: None,
                params: vec![KType::not_null(obj_t.clone())],
                ret: KType::not_null(JType::VOID),
                suspend: false,
                composable: false,
            })),
        },
        null: KNull::NotNull,
        explicit_type: true,
    });
    mb_refs.push(decl(
        f_wait,
        Some(Expr::synth(
            ExprKind::CallableRef {
                recv: None,
                target: RefTarget::Method(m_obj_wait),
                origin: None,
            },
            obj_t.clone(),
        )),
    ));
    // Cross-unit facade property read `topProp` + RootCls use
    mb_refs.push(expr(local(p_root, &root_cls_t)));
    mb_refs.push(ret(Expr::synth(
        ExprKind::PropertyRead {
            recv: None,
            prop: PropRef::Kotlin(helper_prop_id),
        },
        JType::INT,
    )));
    c_reg.members.push(mb_refs.done());
    let u_reg = kt_unit(c_reg.id, vec![c_reg, c_in], None);

    // Unit 5: Subclasses & declarations (JVM-faithful & metadata):
    // - `object ObjSub : Reg()` (object extending class without primary -> `()`!)
    // - `class PrimSub(val a: Int) : Reg()` (primary with `delegation: None` -> `()`!)
    // - `enum class EmptyEnum { ; val k: Int = 1 }` (empty-constant enum with Kotlin prop -> `;`!)
    // - `class JvmSub` (JVM-faithful: final field without init printed as `val` assigned in ctor,
    //   `override fun toString(): String`)
    // - `object JvmObj` (static final String = null NOT `const val`)
    // - `enum class JvmEnum` (non-final method with enum entry body -> `open fun`)
    // - `class MyList : ArrayList<String>()` calling `super.size`, `super.removeAt(0)` and `MyErr : Throwable()` calling `super.message`
    let obj_sub_desc = "Lp/ObjSub;";
    let mut c_objsub = w.class(obj_sub_desc, PUB);
    c_objsub.superclass = Some(w.j(reg_desc));
    let mut kd_objsub = KotlinClassDecl::new(KClassKind::Object);
    kd_objsub.supertypes.push(KType::not_null(w.j(reg_desc)));
    c_objsub.kotlin = Some(Box::new(kd_objsub));
    let u_objsub = kt_unit(c_objsub.id, vec![c_objsub], None);

    let prim_sub_desc = "Lp/PrimSub;";
    let mut c_primsub = w.class(prim_sub_desc, PUB);
    c_primsub.superclass = Some(w.j(reg_desc));
    let mut kd_ps = KotlinClassDecl::new(KClassKind::Class);
    kd_ps.supertypes.push(KType::not_null(w.j(reg_desc)));
    kd_ps.locals.push(LocalDecl {
        name_hint: Some(NameHint::Metadata("a".into())),
        ..LocalDecl::param(JType::INT)
    });
    kd_ps.properties.push(PropertyAst {
        name: "a".into(),
        ty: KType::not_null(JType::INT),
        mutable: false,
        field: None,
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: None,
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    kd_ps.primary = Some(PrimaryCtor {
        ctor: w.m(prim_sub_desc, "<init>", "(I)V"),
        visibility: KVisibility::Public,
        params: vec![KParam {
            local: LocalId(0),
            name: "a".into(),
            ty: KType::not_null(JType::INT),
            default: None,
            vararg: false,
        }],
        property: vec![Some(0)],
        delegation: None,
        jvm: Vec::new(),
    });
    c_primsub.kotlin = Some(Box::new(kd_ps));
    let u_primsub = kt_unit(c_primsub.id, vec![c_primsub], None);

    let empty_enum_desc = "Lp/EmptyEnum;";
    let mut c_ee = w.class(
        empty_enum_desc,
        PUB | AccessFlags::FINAL | AccessFlags::ENUM,
    );
    c_ee.kind = dexrs_ast::JClassKind::Enum;
    let mut kd_ee = KotlinClassDecl::new(KClassKind::Enum);
    kd_ee.properties.push(PropertyAst {
        name: "k".into(),
        ty: KType::not_null(JType::INT),
        mutable: false,
        field: None,
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: false,
        init: Some(int(1)),
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: vec![],
        modifiers: KModifiers::default(),
    });
    kd_ee.init_order.push(KInit::Property(0));
    c_ee.kotlin = Some(Box::new(kd_ee));
    let u_ee = kt_unit(c_ee.id, vec![c_ee], None);

    // JVM-faithful class with final field without init (assigned in ctor) + override toString()
    let jvm_sub_desc = "Lp/JvmSub;";
    let mut c_js = w.class(jvm_sub_desc, PUB);
    let f_fin = w.f(jvm_sub_desc, "fin", "I");
    c_js.members.push(MemberAst::Field(FieldAst::new(
        f_fin,
        PUB | AccessFlags::FINAL,
        JType::INT,
    )));
    let m_js_ctor = w.m(jvm_sub_desc, "<init>", "(I)V");
    let mut mb_jsc = Mb::new(m_js_ctor, MethodKind::Constructor, PUB, JType::VOID);
    let p_v = mb_jsc.param(&mut w, JType::INT, "v");
    mb_jsc.push(Stmt::CtorCall {
        kind: dexrs_ast::CtorKind::Super,
        ctor: Some(w.m("Ljava/lang/Object;", "<init>", "()V")),
        outer: None,
        args: vec![],
        implicit: true,
    });
    mb_jsc.push(expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(Expr::synth(ExprKind::This, w.j(jvm_sub_desc)))),
                    field: f_fin,
                },
                JType::INT,
            )),
            op: None,
            value: Box::new(local(p_v, &JType::INT)),
        },
        JType::INT,
    )));
    c_js.members.push(mb_jsc.done());
    let m_ts = w.m(jvm_sub_desc, "toString", "()Ljava/lang/String;");
    w.env.add_override(m_ts);
    let mut mb_ts = Mb::new(m_ts, MethodKind::Instance, PUB, str_t.clone());
    mb_ts.push(ret(Expr::lit(Literal::string("ok"), str_t.clone())));
    c_js.members.push(mb_ts.done());
    let u_js = kt_unit(c_js.id, vec![c_js], None);

    // Object with static final String S = null (must NOT emit `const val`)
    let jvm_obj_desc = "Lp/JvmObj;";
    let mut c_jo = w.class(jvm_obj_desc, PUB);
    c_jo.kotlin = Some(Box::new(KotlinClassDecl::new(KClassKind::Object)));
    let mut f_null = FieldAst::new(
        w.f(jvm_obj_desc, "NULL_STR", "Ljava/lang/String;"),
        PUB | AccessFlags::STATIC | AccessFlags::FINAL,
        str_t.clone(),
    );
    f_null.init = Some(Expr::lit(Literal::Null, str_t.clone()));
    c_jo.members.push(MemberAst::Field(f_null));
    let u_jo = kt_unit(c_jo.id, vec![c_jo], None);

    // JVM-faithful enum with entry body overriding non-final method `label()`
    let jvm_enum_desc = "Lp/JvmEnum;";
    let jvm_enum_a_desc = "Lp/JvmEnum$A;";
    let mut c_je = w.class(jvm_enum_desc, PUB | AccessFlags::ENUM);
    c_je.kind = dexrs_ast::JClassKind::Enum;
    let mut c_je_a = w.class(jvm_enum_a_desc, AccessFlags::FINAL);
    let m_lbl_a = w.m(jvm_enum_a_desc, "label", "()Ljava/lang/String;");
    w.env.add_override(m_lbl_a);
    let mut mb_la = Mb::new(m_lbl_a, MethodKind::Instance, PUB, str_t.clone());
    mb_la.push(ret(Expr::lit(Literal::string("A"), str_t.clone())));
    c_je_a.members.push(mb_la.done());
    c_je.named_enum_constants.push((
        0,
        dexrs_ast::JEnumConstantNamed {
            name: "A".into(),
            args: vec![],
            locals: vec![],
            body: Some(c_je_a.id),
            annotations: vec![],
            comments: vec![],
        },
    ));
    let m_lbl = w.m(jvm_enum_desc, "label", "()Ljava/lang/String;");
    let mut mb_l = Mb::new(m_lbl, MethodKind::Instance, PUB, str_t.clone());
    mb_l.push(ret(Expr::lit(Literal::string("base"), str_t.clone())));
    c_je.members.push(mb_l.done());
    let u_je = kt_unit(c_je.id, vec![c_je, c_je_a], None);

    // Super mapped builtins: `MyList : ArrayList<String>()` calling `super.size` and `super.removeAt(0)`,
    // `MyErr : Throwable()` calling `super.message`
    let my_list_desc = "Lp/MyList;";
    let mut c_ml = w.class(my_list_desc, PUB);
    c_ml.superclass = Some(arr_list_t.clone());
    let mut kd_ml = KotlinClassDecl::new(KClassKind::Class);
    kd_ml.supertypes.push(KType {
        ty: arr_list_t.clone(),
        nullable: false,
        flexible: false,
        mutable: true,
        args: vec![KTypeArg::Type(KType::not_null(str_t.clone()))],
        fun_type: None,
    });
    c_ml.kotlin = Some(Box::new(kd_ml));
    let m_ml_go = w.m(my_list_desc, "go", "()I");
    let mut mb_ml = Mb::new(m_ml_go, MethodKind::Instance, PUB, JType::INT);
    let m_al_size = w.m("Ljava/util/ArrayList;", "size", "()I");
    let m_al_rem = w.m("Ljava/util/ArrayList;", "remove", "(I)Ljava/lang/Object;");
    let col_ty = w.t("Ljava/util/Collection;");
    w.env.add_supertypes(list_ty, &[col_ty]);
    mb_ml.push(expr(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::synth(ExprKind::Super, arr_list_t.clone()))),
            target: InvokeTarget::Method(m_al_rem),
            kind: InvokeKind::Super,
            type_args: vec![],
            args: vec![int(0)],
        },
        obj_t,
    )));
    mb_ml.push(ret(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::synth(ExprKind::Super, arr_list_t))),
            target: InvokeTarget::Method(m_al_size),
            kind: InvokeKind::Super,
            type_args: vec![],
            args: vec![],
        },
        JType::INT,
    )));
    c_ml.members.push(mb_ml.done());
    let u_ml = kt_unit(c_ml.id, vec![c_ml], None);

    let my_err_desc = "Lp/MyErr;";
    let mut c_me = w.class(my_err_desc, PUB);
    c_me.superclass = Some(thr_t.clone());
    let mut kd_me = KotlinClassDecl::new(KClassKind::Class);
    kd_me.supertypes.push(KType::not_null(thr_t.clone()));
    c_me.kotlin = Some(Box::new(kd_me));
    let m_me_msg = w.m(my_err_desc, "msg", "()Ljava/lang/String;");
    let mut mb_me = Mb::new(m_me_msg, MethodKind::Instance, PUB, str_t.clone());
    mb_me.push(ret(Expr::synth(
        ExprKind::Call {
            recv: Some(Box::new(Expr::synth(ExprKind::Super, thr_t))),
            target: InvokeTarget::Method(m_get_msg),
            kind: InvokeKind::Super,
            type_args: vec![],
            args: vec![],
        },
        str_t,
    )));
    c_me.members.push(mb_me.done());
    let u_me = kt_unit(c_me.id, vec![c_me], None);

    let units: Vec<(&str, KotlinOutput)> = vec![
        ("RootCls.kt", print_kt(&w, &u_root)),
        ("Helper.kt", print_kt(&w, &u_helper)),
        ("T.kt", print_kt(&w, &u_qt)),
        ("Box.kt", print_kt(&w, &u_box)),
        ("Reg.kt", print_kt(&w, &u_reg)),
        ("ObjSub.kt", print_kt(&w, &u_objsub)),
        ("PrimSub.kt", print_kt(&w, &u_primsub)),
        ("EmptyEnum.kt", print_kt(&w, &u_ee)),
        ("JvmSub.kt", print_kt(&w, &u_js)),
        ("JvmObj.kt", print_kt(&w, &u_jo)),
        ("JvmEnum.kt", print_kt(&w, &u_je)),
        ("MyList.kt", print_kt(&w, &u_ml)),
        ("MyErr.kt", print_kt(&w, &u_me)),
    ];

    // Targeted text assertions for every fixed finding
    let by_name =
        |n: &str| -> String { units.iter().find(|(k, _)| *k == n).unwrap().1.file_text() };
    let t_box = by_name("Box.kt");
    assert!(
        !t_box.contains("import q.T"),
        "type param T must block import q.T:\n{t_box}"
    );
    assert!(
        t_box.contains("Box<*>?"),
        "raw Kotlin generic Box must print Box<*>:\n{t_box}"
    );
    let t_reg = by_name("Reg.kt");
    assert!(
        t_reg.contains("import RootCls"),
        "root-package RootCls must be imported from package p:\n{t_reg}"
    );
    assert!(
        t_reg.contains("import other.topFn") && t_reg.contains("import other.topProp"),
        "cross-package facade refs must import:\n{t_reg}"
    );
    assert!(
        t_reg.contains("@get:JvmName(\"customGetX\")")
            && t_reg.contains("@set:JvmName(\"customSetX\")"),
        "custom property accessors must emit @get:/@set:JvmName:\n{t_reg}"
    );
    assert!(
        !t_reg.contains("@JvmName(\"internalOp"),
        "internal open fun must not emit @JvmName:\n{t_reg}"
    );
    assert_eq!(
        t_reg.matches("@Throws(Throwable::class)").count(),
        1,
        "@Throws(Throwable::class) must appear once and use kotlin.Throwable:\n{t_reg}"
    );
    assert!(
        t_reg.contains("addSuppressed"),
        "TWR must use addSuppressed:\n{t_reg}"
    );
    assert!(
        t_reg.contains("(ni ?: return 0) == 1"),
        "Elvis jumping default must be parenthesised inside ==:\n{t_reg}"
    );
    assert!(
        t_reg.contains("when (b.toInt())") && t_reg.contains("when (ch.code)"),
        "Byte/Char switch with Int labels must widen subject:\n{t_reg}"
    );
    assert!(
        t_reg.contains("this::In") && t_reg.contains("::topFn"),
        "bound ctor and facade callable refs:\n{t_reg}"
    );
    assert!(
        t_reg.contains("Throwable::message") && t_reg.contains("MutableList<*>::removeAt"),
        "mapped builtin method refs:\n{t_reg}"
    );
    assert!(
        t_reg.contains("r!!.javaClass") && t_reg.contains("(r!! as java.lang.Object).wait()"),
        "Object final methods on Runnable without Object in supertypes:\n{t_reg}"
    );
    let t_jo = by_name("JvmObj.kt");
    assert!(
        !t_jo.contains("const val"),
        "String = null must not emit const val:\n{t_jo}"
    );
    let t_js = by_name("JvmSub.kt");
    assert!(
        t_js.contains("val fin: Int\n") && t_js.contains("override fun toString(): String"),
        "final field without init -> val, override toString -> non-null String:\n{t_js}"
    );
    let t_je = by_name("JvmEnum.kt");
    assert!(
        t_je.contains("open fun label("),
        "non-final enum method with entry body must print open:\n{t_je}"
    );
    let t_ml = by_name("MyList.kt");
    assert!(
        t_ml.contains("super.removeAt(0)") && t_ml.contains("super.size"),
        "super mapped builtins:\n{t_ml}"
    );
    let t_me = by_name("MyErr.kt");
    assert!(
        t_me.contains("super.message"),
        "super Throwable.getMessage -> super.message:\n{t_me}"
    );

    // Compile all 13 units in ONE batched kotlinc call!
    let dir = make_work_dir("regressions");
    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut cmd = Command::new(&kotlinc);
    cmd.args(["-jvm-target", "17", "-nowarn", "-d"])
        .arg(&out_dir);
    for (name, out) in &units {
        assert!(
            out.no_form.is_empty(),
            "{name} had unexpected no_form: {:?}",
            out.no_form
        );
        let p = dir.join(name);
        std::fs::write(&p, out.file_text()).unwrap();
        cmd.arg(p);
    }
    let res = cmd.output().expect("run kotlinc on regression units");
    let mut dump = String::new();
    for (name, out) in &units {
        use std::fmt::Write as _;
        let _ = write!(dump, "\n--- {name} ---\n{}", out.file_text());
    }
    assert!(
        res.status.success(),
        "kotlinc failed on regression units!\nstderr:\n{}{dump}",
        String::from_utf8_lossy(&res.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn annotation_class_suppresses_element_body_methods() {
    let mut w = World::new();
    let str_t = w.j("Ljava/lang/String;");
    let ann_desc = "Lp/MyAnn;";
    let mut c = w.class(
        ann_desc,
        PUB | AccessFlags::INTERFACE | AccessFlags::ABSTRACT | AccessFlags::ANNOTATION,
    );
    c.kind = dexrs_ast::JClassKind::Annotation;
    let m_val = w.m(ann_desc, "value", "()Ljava/lang/String;");
    let mb_val = Mb::new(
        m_val,
        MethodKind::Instance,
        PUB | AccessFlags::ABSTRACT,
        str_t,
    );
    c.members.push(mb_val.done());
    let m_num = w.m(ann_desc, "count", "()I");
    let mb_num = Mb::new(
        m_num,
        MethodKind::Instance,
        PUB | AccessFlags::ABSTRACT,
        JType::INT,
    );
    c.members.push(mb_num.done());
    let u = kt_unit(c.id, vec![c], None);
    let out = print_kt(&w, &u);
    let text = out.file_text();
    assert!(
        text.contains("annotation class MyAnn("),
        "expected annotation class header:\n{text}"
    );
    assert!(
        !text.contains("fun value(") && !text.contains("fun count("),
        "annotation class must not emit body methods for elements:\n{text}"
    );
}

/// A local typed by a class whose simple name is a Java identifier that no Kotlin identifier
/// extends (here a CJK letter) is named from the fallback base `obj`; the namer once searched
/// every number for a free `中<n>` (minutes per local on packer samples).
#[test]
fn kotlin_local_named_from_a_type_kotlin_cannot_spell() {
    let mut w = World::new();
    let odd = w.j("Lp/中;");
    let mut c = w.class("Lp/Cjk;", PUB);
    let m = w.m("Lp/Cjk;", "f", "()V");
    let void_t = w.j("V");
    let mut mb = Mb::new(m, MethodKind::Instance, PUB, void_t);
    let v = mb.var(&mut w, odd.clone(), None);
    mb.push(decl(v, Some(Expr::lit(Literal::Null, odd))));
    c.members.push(mb.done());
    let u = kt_unit(c.id, vec![c], None);
    let text = print_kt(&w, &u).body;
    assert!(
        text.contains("var obj") || text.contains("val obj"),
        "{text}"
    );
}

/// Leftover statics (§5.2): a `private const`, a `val` the companion's `init` stores, a native
/// method and forwarders join the companion (a renamed one, and a new one), references name
/// the class (`Host.go` binds to the companion although an instance `go` accepts the same
/// argument), a statics-only class is an `object`, and an inner class keeps the marker.
#[test]
fn leftover_statics_print_in_the_companion() {
    let mut w = World::new();
    let host = "Lp/Host;";
    let priv_static = AccessFlags::PRIVATE | AccessFlags::STATIC;
    let pub_static = PUB | AccessFlags::STATIC;
    let str_t = w.j("Ljava/lang/String;");
    let obj_t = w.j("Ljava/lang/Object;");
    let host_t = w.j(host);
    let call = |m, kind, recv: Option<Expr>, args: Vec<Expr>, ty: JType| {
        Expr::synth(
            ExprKind::Call {
                recv: recv.map(Box::new),
                target: InvokeTarget::Method(m),
                kind,
                type_args: vec![],
                args,
            },
            ty,
        )
    };

    let mut c = w.class(host, PUB | AccessFlags::FINAL);
    let mut tag = FieldAst::new(
        w.f(host, "tag", "Ljava/lang/String;"),
        priv_static | AccessFlags::FINAL,
        str_t.clone(),
    );
    tag.init = Some(Expr::lit(Literal::string("t"), str_t.clone()));
    c.members.push(MemberAst::Field(tag));
    let late = w.f(host, "late", "Ljava/lang/Object;");
    c.members.push(MemberAst::Field(FieldAst::new(
        late,
        priv_static | AccessFlags::FINAL,
        obj_t.clone(),
    )));
    let go_inst = w.m(host, "go", "(Ljava/lang/Object;)I");
    let mut mb = Mb::new(go_inst, MethodKind::Instance, PUB, JType::INT);
    let _ = mb.param(&mut w, obj_t.clone(), "o");
    mb.push(ret(int(1)));
    c.members.push(mb.done());
    let go = w.m(host, "go", "(Lp/Host;)I");
    let mut mb = Mb::new(go, MethodKind::Static, pub_static, JType::INT);
    let _ = mb.param(&mut w, host_t.clone(), "h");
    mb.push(ret(int(2)));
    c.members.push(mb.done());
    let nat = w.m(host, "nat", "(Lp/Host;)V");
    let mut mb = Mb::new(
        nat,
        MethodKind::Static,
        priv_static | AccessFlags::NATIVE,
        JType::VOID,
    );
    let _ = mb.param(&mut w, host_t.clone(), "h");
    c.members.push(mb.done());
    let run = w.m(host, "run", "()I");
    let mut mb = Mb::new(run, MethodKind::Instance, PUB, JType::INT);
    let this = || Expr::synth(ExprKind::This, host_t.clone());
    mb.push(expr(call(
        nat,
        InvokeKind::Static,
        None,
        vec![this()],
        JType::VOID,
    )));
    mb.push(ret(call(
        go,
        InvokeKind::Static,
        None,
        vec![this()],
        JType::INT,
    )));
    c.members.push(mb.done());

    // The class's own companion, renamed to the name of a static method.
    let mut comp = w.class(
        "Lp/Host$go;",
        PUB | AccessFlags::STATIC | AccessFlags::FINAL,
    );
    let mut kd = KotlinClassDecl::new(KClassKind::Companion(Some("go".into())));
    kd.init_order.push(KInit::Block(vec![expr(Expr::synth(
        ExprKind::Assign {
            target: Box::new(Expr::synth(
                ExprKind::Field {
                    obj: None,
                    field: late,
                },
                obj_t.clone(),
            )),
            op: None,
            value: Box::new(Expr::lit(Literal::string("v"), str_t.clone())),
        },
        obj_t.clone(),
    ))]));
    comp.kotlin = Some(Box::new(kd));
    let mut outer = KotlinClassDecl::new(KClassKind::Class);
    outer.companion = Some(comp.id);
    c.kotlin = Some(Box::new(outer));
    c.members.push(MemberAst::Class(comp.id));

    // Only statics, no constructor: an object. An inner class: the marker.
    let table = "Lp/Host$Table;";
    let mut t = w.class(table, PUB | AccessFlags::STATIC | AccessFlags::SYNTHETIC);
    t.members.push(MemberAst::Field(FieldAst::new(
        w.f(table, "map", "Ljava/lang/Object;"),
        pub_static | AccessFlags::FINAL,
        obj_t.clone(),
    )));
    c.members.push(MemberAst::Class(t.id));
    let inner = "Lp/Host$In;";
    let mut i = w.class(inner, PUB | AccessFlags::FINAL);
    let in_c = w.m(inner, "<init>", "()V");
    i.members
        .push(Mb::new(in_c, MethodKind::Constructor, PUB, JType::VOID).done());
    let in_m = w.m(inner, "st", "()V");
    i.members
        .push(Mb::new(in_m, MethodKind::Static, pub_static, JType::VOID).done());
    c.members.push(MemberAst::Class(i.id));

    let top = c.id;
    let out = print_kt(&w, &kt_unit(top, vec![c, comp, t, i], None));
    let body = &out.body;
    for want in [
        "private const val tag: String = \"t\"",
        "private val late: Any?\n",
        "this.late = \"v\"",
        "@JvmStatic fun go(h: Host?): Int",
        "@JvmStatic private external fun nat(h: Host?)",
        "Host.nat(this)",
        "return Host.go(this)",
        "object `Host$Table` {",
        "inner class `Host$In` {",
    ] {
        assert!(body.contains(want), "missing {want:?} in\n{body}");
    }
    let marked: Vec<_> = out.no_form.iter().map(|(_, r)| &**r).collect();
    assert_eq!(
        marked,
        ["no Kotlin form: static method outside an object"],
        "{body}"
    );

    let Some(kotlinc) = find_kotlinc() else {
        eprintln!("skipping kotlinc check: kotlinc not found on PATH");
        return;
    };
    // The inner class's marker is a comment only: the text still compiles.
    let dir = make_work_dir("statics");
    std::fs::write(dir.join("Host.kt"), out.file_text()).unwrap();
    let res = Command::new(&kotlinc)
        .args(["-nowarn", "-d"])
        .arg(&dir)
        .arg(dir.join("Host.kt"))
        .output()
        .expect("run kotlinc");
    assert!(
        res.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&res.stderr),
        out.file_text()
    );
    let javap = Command::new("javap")
        .args(["-p", "-c", "-cp"])
        .arg(&dir)
        .arg("p.Host")
        .output()
        .expect("run javap");
    let code = String::from_utf8_lossy(&javap.stdout);
    for want in [
        "private static final java.lang.String tag;",
        "private static final java.lang.Object late;",
        "public static final int go(p.Host);",
        "private static final native void nat(p.Host);",
    ] {
        assert!(code.contains(want), "missing {want:?} in\n{code}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
