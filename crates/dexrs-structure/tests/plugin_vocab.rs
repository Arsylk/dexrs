//! The plugin phase's vocabulary end to end (`docs/DEOBF.md` §2.2, `docs/STRUCTURE.md` §2
//! step 5): hand-built IRs with `Text` constants and `Extern` calls of declared, inherited
//! and generic framework methods structured, typed, printed and recompiled; and the R8
//! shape of a `new-instance` kept for its class initialisation, printed as
//! `dexrs$init(X.class)` through the whole pipeline and recompiled.
//!
//! The programs are smali assembled at test time with the jadx distribution's smali jar
//! (`SMALI_LIB` overrides its directory) and joined to the embedded framework class set;
//! a test without java, the jar or a JDK is skipped with the reason printed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests assert on inputs they built themselves"
)]

mod common;

use std::path::PathBuf;
use std::process::Command;

use dexrs_ast::{ClassAst, JParam, JType, MethodAst, MethodKind, PrintContext, Tier, UnitAst};
use dexrs_decompile::DecompileOptions;
use dexrs_idioms::{Scope, UnitFacts, check_types, java_type};
use dexrs_ir::{
    ConstValue, ExternMethod, Fuel, InvokeKind, InvokeTarget, IrBuilder, MethodIr, MethodMeta, Op,
    Terminator, TypeHint,
};
use dexrs_model::{AccessFlags, ClassSet, CodeUnit, Program, Role};
use dexrs_structure::{OutputTarget, Typing, check_completeness, structure_tier};
use dexrs_testkit::ScratchDir;
use dexrs_types::{DeclaredTypes, UnitSignatures, infer, resolve_framework_method};

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// Assembles `classes` (file name, smali text) into `classes.dex` in a scratch directory;
/// `None`, with the reason printed, when java or the smali jar is missing.
fn assemble(name: &str, classes: &[(&str, &str)]) -> Option<(ScratchDir, PathBuf)> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("{name}: skipped, no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let scratch = ScratchDir::new(&format!("structure-{name}"));
    let src = scratch.join("src");
    std::fs::create_dir_all(&src).unwrap();
    for (file, text) in classes {
        std::fs::write(src.join(file), text).unwrap();
    }
    let dex = scratch.join("classes.dex");
    let out = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .arg("a")
        .arg("-o")
        .arg(&dex)
        .arg(&src)
        .output();
    match out {
        Ok(o) if o.status.success() && dex.is_file() => Some((scratch, dex)),
        Ok(o) => panic!(
            "{name}: smali failed: {}",
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => {
            eprintln!("{name}: skipped, java cannot run: {e}");
            None
        }
    }
}

/// The embedded framework class set.
fn framework() -> ClassSet {
    dexrs_decompile::embedded_framework().expect("the embedded set")
}

/// A finished program of the DEX file's entries with `set` joined and its reverse-reference
/// index built, as the pipeline wants it.
fn program<'a>(entries: &'a [dexrs_container::DexEntry<'_>], set: &'a ClassSet) -> Program<'a> {
    let mut program = Program::new();
    program.set_framework(set).unwrap();
    for entry in entries {
        let dex = entry.open().unwrap();
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap();
    }
    program.finish().unwrap();
    program.build_xrefs();
    program
}

/// Compiles `sources` (path under the source root, text) with the JDK's javac, `--release
/// 17`, against `android.jar` when the SDK has it: `None` without a JDK, else javac's
/// diagnostics when it rejects them.
fn javac(name: &str, sources: &[(&str, &str)]) -> Option<Result<(), String>> {
    let jdk = match dexrs_testkit::jdk() {
        Ok(jdk) => jdk,
        Err(why) => {
            eprintln!("{name}: skipped the javac check: {why}");
            return None;
        }
    };
    let scratch = ScratchDir::new(&format!("structure-javac-{name}"));
    let mut files = Vec::new();
    for (path, text) in sources {
        let file = scratch.join("src").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        files.push(file);
    }
    let mut cmd = Command::new(&jdk.javac);
    cmd.args([
        "--release",
        "17",
        "-nowarn",
        "-proc:none",
        "-encoding",
        "UTF-8",
    ]);
    if let Ok(android) = dexrs_testkit::android_jar() {
        cmd.arg("-cp").arg(android);
    }
    let out = cmd
        .arg("-d")
        .arg(scratch.join("classes"))
        .args(&files)
        .output()
        .expect("run javac");
    Some(if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ))
    })
}

/// `pkg/Host`: a static method `m(StringBuilder, List<String>)` whose body the tests write
/// as IR, and a static method `n()` they replace too.
const HOST: &str = r#".class public Lpkg/Host;
.super Ljava/lang/Object;
.source "Host.java"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static m(Ljava/lang/StringBuilder;Ljava/util/List;)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/StringBuilder;",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/String;"
        }
    .end annotation
    const/4 v0, 0
    return-object v0
.end method
"#;

/// The IR of `Host.m` the deobfuscation stage could have made (`docs/DEOBF.md` §2.1):
///
/// ```text
/// sb.setLength(0);                    // extern: declared on AbstractStringBuilder
/// String s = (String) list.get(0);    // extern: List<String>.get, generic
/// return "len=\ud800".concat(String.valueOf(s.length()));  // texts and externs
/// ```
fn host_ir(p: &Program<'_>) -> MethodIr {
    let s = p.symbols();
    let ty = |d: &str| s.lookup_type(d).unwrap_or_else(|| panic!("type {d}"));
    let (sb, list, string, object) = (
        ty("Ljava/lang/StringBuilder;"),
        ty("Ljava/util/List;"),
        ty("Ljava/lang/String;"),
        ty("Ljava/lang/Object;"),
    );
    let m = s
        .lookup_method_desc(
            "Lpkg/Host;->m(Ljava/lang/StringBuilder;Ljava/util/List;)Ljava/lang/String;",
        )
        .unwrap();
    let meta = MethodMeta {
        registers: 6,
        ins: 2,
        outs: 2,
        units: 40,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(m, meta);
    let e = b.new_block(CodeUnit(0));
    let sb_v = b.new_param(TypeHint::Exact(sb));
    let list_v = b.new_param(TypeHint::Exact(list));
    let zero = b.new_value(TypeHint::Int32);
    b.push_inst(
        e,
        Op::Const {
            dst: zero,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    let ext = |b: &mut IrBuilder, class, name: &str, descriptor: &str| {
        b.add_extern(ExternMethod {
            class,
            name: name.into(),
            descriptor: descriptor.into(),
        })
    };
    let set_length = ext(&mut b, sb, "setLength", "(I)V");
    let get = ext(&mut b, list, "get", "(I)Ljava/lang/Object;");
    let length = ext(&mut b, string, "length", "()I");
    let value_of = ext(&mut b, string, "valueOf", "(I)Ljava/lang/String;");
    let concat = ext(
        &mut b,
        string,
        "concat",
        "(Ljava/lang/String;)Ljava/lang/String;",
    );
    let args = b.operands(&[sb_v, zero]);
    b.push_inst(
        e,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Extern(set_length),
            args,
        },
        CodeUnit(1),
    );
    let got = b.new_value(TypeHint::Exact(object));
    let args = b.operands(&[list_v, zero]);
    b.push_inst(
        e,
        Op::Invoke {
            dst: Some(got),
            kind: InvokeKind::Interface,
            target: InvokeTarget::Extern(get),
            args,
        },
        CodeUnit(4),
    );
    let cast = b.new_value(TypeHint::Exact(string));
    b.push_inst(
        e,
        Op::CheckCast {
            dst: cast,
            obj: got,
            ty: string,
        },
        CodeUnit(8),
    );
    let n = b.new_value(TypeHint::Int32);
    let args = b.operands(&[cast]);
    b.push_inst(
        e,
        Op::Invoke {
            dst: Some(n),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Extern(length),
            args,
        },
        CodeUnit(10),
    );
    let text = b.add_text("len=".encode_utf16().chain([0xD800]).collect::<Vec<u16>>());
    let prefix = b.new_value(TypeHint::Exact(string));
    b.push_inst(
        e,
        Op::Const {
            dst: prefix,
            value: ConstValue::Text(text),
        },
        CodeUnit(14),
    );
    let digits = b.new_value(TypeHint::Exact(string));
    let args = b.operands(&[n]);
    b.push_inst(
        e,
        Op::Invoke {
            dst: Some(digits),
            kind: InvokeKind::Static,
            target: InvokeTarget::Extern(value_of),
            args,
        },
        CodeUnit(16),
    );
    let joined = b.new_value(TypeHint::Exact(string));
    let args = b.operands(&[prefix, digits]);
    b.push_inst(
        e,
        Op::Invoke {
            dst: Some(joined),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Extern(concat),
            args,
        },
        CodeUnit(20),
    );
    b.set_term(e, Terminator::Return(Some(joined)), Some(CodeUnit(24)));
    b.finish().unwrap()
}

#[test]
fn the_resolver_walks_superclasses_and_superinterfaces() {
    let set = framework();
    let Some((_scratch, dex)) = assemble("resolver", &[("Host.smali", HOST)]) else {
        return;
    };
    let artifact = common::open(&dex);
    let entries = common::entries(&artifact);
    let p = program(&entries, &set);
    let s = p.symbols();
    let sb = s.lookup_type("Ljava/lang/StringBuilder;").unwrap();
    // Declared by a superclass: StringBuilder lists no setLength(I)V of its own.
    let own = p
        .framework_methods(sb, "setLength")
        .iter()
        .any(|m| &*m.descriptor == "(I)V");
    let (declaring, decl) = resolve_framework_method(&p, sb, "setLength", "(I)V").unwrap();
    assert_eq!(declaring == sb, own);
    assert!(decl.access.is_public());
    // Declared by a superinterface: String's chain has no chars(), CharSequence has it.
    let string = s.lookup_type("Ljava/lang/String;").unwrap();
    if let Some((declaring, _)) =
        resolve_framework_method(&p, string, "chars", "()Ljava/util/stream/IntStream;")
    {
        let d = s.type_desc(declaring);
        assert!(
            d == "Ljava/lang/String;" || d == "Ljava/lang/CharSequence;",
            "{d}"
        );
    }
    let list = s.lookup_type("Ljava/util/List;").unwrap();
    let (declaring, _) =
        resolve_framework_method(&p, list, "isEmpty", "()Z").expect("Collection.isEmpty");
    assert!(
        matches!(
            s.type_desc(declaring),
            "Ljava/util/List;" | "Ljava/util/Collection;"
        ),
        "{}",
        s.type_desc(declaring)
    );
    assert_eq!(
        resolve_framework_method(&p, sb, "noSuchMethod", "()V"),
        None
    );
    assert_eq!(resolve_framework_method(&p, sb, "setLength", "(J)V"), None);
}

#[test]
fn texts_and_externs_type_structure_print_and_recompile() {
    let set = framework();
    let Some((_scratch, dex)) = assemble("externs", &[("Host.smali", HOST)]) else {
        return;
    };
    let artifact = common::open(&dex);
    let entries = common::entries(&artifact);
    let p = program(&entries, &set);
    let s = p.symbols();
    let ir = host_ir(&p);
    dexrs_ir::verify_with(&ir, s).unwrap();
    // Types: the extern's generic declaration under its key; inference over it.
    let sigs = UnitSignatures::of_irs(&p, [&ir]);
    let get_key = ExternMethod {
        class: s.lookup_type("Ljava/util/List;").unwrap(),
        name: "get".into(),
        descriptor: "(I)Ljava/lang/Object;".into(),
    };
    let g = sigs.extern_method(&get_key).expect("List.get is described");
    assert!(g.from_signature, "List.get is generic: {g:?}");
    assert_eq!(s.type_desc(g.declaring), "Ljava/util/List;");
    let decl = DeclaredTypes::of_method(&ir, &p, &sigs);
    let table = infer(&ir, &p, &decl, &sigs, &mut Fuel::new(10_000_000));
    assert!(!table.budget_exhausted());
    // Structure: externs become extern calls, the text a string literal.
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let structured = structure_tier(
        &ir,
        &types,
        &p,
        OutputTarget::Java,
        Tier::Expression,
        &mut Fuel::new(10_000_000),
    )
    .unwrap();
    check_completeness(&ir, &structured, &mut Fuel::new(10_000_000)).unwrap();
    dexrs_ast::verify(&structured.body, MethodKind::Static).unwrap();
    let mut externs = 0;
    dexrs_idioms::walk::for_each_expr(&structured.body.stmts, &mut |e| {
        assert!(
            !matches!(
                e.kind,
                dexrs_ast::ExprKind::Call {
                    target: InvokeTarget::Extern(_),
                    ..
                }
            ),
            "no call keeps an extern target"
        );
        if matches!(e.kind, dexrs_ast::ExprKind::ExternCall { .. }) {
            externs += 1;
        }
    });
    assert_eq!(externs, 5);
    // The unit as the skeleton would lay it out.
    let plan = dexrs_decompile::plan(
        &p,
        &DecompileOptions::default(),
        &dexrs_decompile::Hooks::none(),
    );
    let host = p.class_id(s.lookup_type("Lpkg/Host;").unwrap()).unwrap();
    let def = p.class_by_id(host);
    let mut class = ClassAst::new(host, def.ty, def.access);
    class.superclass = def.superclass.map(JType::class);
    let string = JType::class(s.lookup_type("Ljava/lang/String;").unwrap());
    let mut m = MethodAst::new(
        ir.method,
        MethodKind::Static,
        AccessFlags::PUBLIC.with(AccessFlags::STATIC),
        string.clone(),
    );
    m.body = structured.body;
    for k in 0..structured.params {
        m.params.push(JParam {
            local: dexrs_ast::LocalId::from_index(k).unwrap(),
            annotations: Vec::new(),
        });
    }
    class.members.push(dexrs_ast::MemberAst::Method(m));
    let unit = UnitAst {
        top: host,
        classes: vec![class],
    };
    // check_types and java_type over the extern calls.
    let lift = |_| None;
    let facts = UnitFacts {
        program: &p,
        plan: &plan,
        sigs: &sigs,
        methods: &[],
        lift_other: &lift,
        unit: plan.unit_of(host).unwrap(),
    };
    let class = &unit.classes[0];
    let dexrs_ast::MemberAst::Method(method) = &class.members[0] else {
        panic!("the method");
    };
    let scope = Scope::for_method(&facts, &unit, class, method);
    check_types(&method.body, &scope).unwrap();
    if let Some(dexrs_ast::Stmt::Return(Some(r))) = method.body.stmts.last() {
        assert_eq!(java_type(r, &scope), string, "concat returns a String");
    }
    // Printed and recompiled.
    let options = dexrs_ast::PrintOptions::default();
    let ctx = PrintContext {
        symbols: s,
        aliases: plan.aliases(),
        env: plan.env(),
        options: &options,
    };
    let out = dexrs_ast::print_java(&unit, &ctx);
    for want in [
        ".setLength(0);",
        ".get(0)",
        ".length()",
        "String.valueOf(",
        "\"len=\\ud800\".concat(",
    ] {
        assert!(out.text.contains(want), "{want} not in\n{}", out.text);
    }
    if let Some(r) = javac("externs", &[(&out.path, &out.text)]) {
        r.unwrap_or_else(|e| panic!("javac rejects:\n{}\n{e}", out.text));
    }
}

/// `pkg/Log`: the counter the static initialisers below bump, so that a call observes
/// which of them ran.
const LOG: &str = r#".class public Lpkg/Log;
.super Ljava/lang/Object;
.source "Log.java"

.field public static hits:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static bump(I)I
    .registers 2
    sget v0, Lpkg/Log;->hits:I
    add-int/2addr v0, p0
    sput v0, Lpkg/Log;->hits:I
    return v0
.end method
"#;

/// `pkg/Victim`, a concrete class whose static initialiser bumps the counter by 1.
const VICTIM: &str = r#".class public Lpkg/Victim;
.super Ljava/lang/Object;
.source "Victim.java"

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 1
    invoke-static {v0}, Lpkg/Log;->bump(I)I
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
"#;

/// `pkg/Abs`, an abstract class whose static initialiser bumps the counter by 10.
const ABS: &str = r#".class public abstract Lpkg/Abs;
.super Ljava/lang/Object;
.source "Abs.java"

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 10
    invoke-static {v0}, Lpkg/Log;->bump(I)I
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
"#;

/// `pkg/Iface`, an interface whose static initialiser bumps the counter by 100.
const IFACE: &str = r#".class public interface abstract Lpkg/Iface;
.super Ljava/lang/Object;
.source "Iface.java"

.field public static final SEEN:I

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 100
    invoke-static {v0}, Lpkg/Log;->bump(I)I
    move-result v0
    sput v0, Lpkg/Iface;->SEEN:I
    return-void
.end method
"#;

/// `pkg/Toucher`: `touch()`, `touchAbs()` and `touchIface()` each keep a `new-instance`
/// without its constructor call (R8 proved the object unused) and return the counter;
/// `names(Class)` names what the class-initialisation helper's body calls, so that the
/// program interns them (an R8-shrunk program that needs the helper does not always).
const TOUCH: &str = r#".class public Lpkg/Toucher;
.super Ljava/lang/Object;
.source "Toucher.java"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static touch()I
    .registers 2
    new-instance v0, Lpkg/Victim;
    sget v1, Lpkg/Log;->hits:I
    return v1
.end method

.method public static touchAbs()I
    .registers 2
    new-instance v0, Lpkg/Abs;
    sget v1, Lpkg/Log;->hits:I
    return v1
.end method

.method public static touchIface()I
    .registers 2
    new-instance v0, Lpkg/Iface;
    sget v1, Lpkg/Log;->hits:I
    return v1
.end method

.method public static names(Ljava/lang/Class;)V
    .registers 4
    :try_start
    invoke-virtual {p0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v1
    const/4 v2, 1
    invoke-static {v0, v2, v1}, Ljava/lang/Class;->forName(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;
    :try_end
    .catch Ljava/lang/ClassNotFoundException; {:try_start .. :try_end} :handler
    return-void
    :handler
    move-exception v0
    new-instance v1, Ljava/lang/NoClassDefFoundError;
    invoke-virtual {v0}, Ljava/lang/ClassNotFoundException;->getMessage()Ljava/lang/String;
    move-result-object v2
    invoke-direct {v1, v2}, Ljava/lang/NoClassDefFoundError;-><init>(Ljava/lang/String;)V
    throw v1
.end method
"#;

/// `pkg/ClassToucher`: `touch()` keeps a `new-instance java.lang.Class`, which ART refuses
/// to allocate.
const CLASS_TOUCH: &str = r#".class public Lpkg/ClassToucher;
.super Ljava/lang/Object;
.source "ClassToucher.java"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static touch()I
    .registers 2
    new-instance v0, Ljava/lang/Class;
    sget v1, Lpkg/Log;->hits:I
    return v1
.end method
"#;

/// The classes of the class-initialisation shapes, assembled into one DEX file.
const CLASS_INIT: [(&str, &str); 6] = [
    ("Log.smali", LOG),
    ("Victim.smali", VICTIM),
    ("Abs.smali", ABS),
    ("Iface.smali", IFACE),
    ("Toucher.smali", TOUCH),
    ("ClassToucher.smali", CLASS_TOUCH),
];

/// The text of the method declared by the line holding `head` in a printed unit: the
/// comments right before it, its declaration and its body (through the line that closes it
/// at the declaration's indentation).
fn method_text<'t>(unit: &'t str, head: &str) -> &'t str {
    let lines: Vec<&str> = unit.split_inclusive('\n').collect();
    let at = lines
        .iter()
        .position(|l| l.contains(head))
        .unwrap_or_else(|| panic!("{head} not in\n{unit}"));
    let indent = &lines[at][..lines[at].len() - lines[at].trim_start().len()];
    let mut first = at;
    while first > 0 {
        let t = lines[first - 1].trim_start();
        if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            first -= 1;
        } else {
            break;
        }
    }
    let close = format!("{indent}}}");
    let last = (at..lines.len())
        .find(|&k| lines[k].trim_end() == close)
        .unwrap_or(lines.len() - 1);
    let begin: usize = lines[..first].iter().map(|l| l.len()).sum();
    let end: usize = lines[..=last].iter().map(|l| l.len()).sum();
    &unit[begin..end]
}

/// A method of the export that prints below the statement tier (a listing or a stub, the
/// fallback of `docs/DECOMPILE.md` §13.3): binary class name, member name and descriptor.
type Fallback = (String, String, String);

/// Decompiles every unit of the class-initialisation DEX file (`dexrs-decompile`'s plan
/// and units, default options): `(path, text)` by class descriptor, in `CLASS_INIT` order,
/// and the methods that print below the statement tier.
fn decompile_class_init(p: &Program<'_>) -> (Vec<(String, String)>, Vec<Fallback>) {
    let s = p.symbols();
    let opts = DecompileOptions::default();
    let plan = dexrs_decompile::plan(p, &opts, &dexrs_decompile::Hooks::none());
    let mut sources = Vec::new();
    let mut fallbacks = Vec::new();
    for name in [
        "Lpkg/Log;",
        "Lpkg/Victim;",
        "Lpkg/Abs;",
        "Lpkg/Iface;",
        "Lpkg/Toucher;",
        "Lpkg/ClassToucher;",
    ] {
        let class = p.class_id(s.lookup_type(name).unwrap()).unwrap();
        let out = dexrs_decompile::decompile_unit(
            p,
            &plan,
            plan.unit_of(class).unwrap(),
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap();
        for m in out.methods.iter().filter(|m| m.tier > Tier::Statement) {
            // `Lpkg/Toucher;->touchAbs()I`
            let (class, member) = m.name.split_once("->").unwrap();
            let at = member.find('(').unwrap();
            let binary = class[1..class.len() - 1].replace('/', ".");
            fallbacks.push((binary, member[..at].to_owned(), member[at..].to_owned()));
        }
        sources.push((out.path, out.text));
    }
    (sources, fallbacks)
}

#[test]
fn an_allocation_kept_for_class_initialisation_prints_dexrs_init_and_recompiles() {
    let set = framework();
    let Some((_scratch, dex)) = assemble("class-init", &CLASS_INIT) else {
        return;
    };
    let artifact = common::open(&dex);
    let entries = common::entries(&artifact);
    let p = program(&entries, &set);
    let (sources, fallbacks) = decompile_class_init(&p);
    let toucher = &sources[4].1;
    // A concrete class: the allocation's one effect, its class initialisation.
    let touch = method_text(toucher, "int touch()");
    assert!(touch.contains("dexrs$init(Victim.class);"), "{toucher}");
    assert!(
        !touch.contains("dex-rs: tier"),
        "touch() dropped a tier:\n{toucher}"
    );
    for want in ["private static void dexrs$init(Class<?> ", "Class.forName("] {
        assert!(toucher.contains(want), "{want} not in\n{toucher}");
    }
    // An abstract class, an interface, java.lang.Class: new-instance throws before it
    // initialises anything, so no tier prints the allocation (`docs/STRUCTURE.md` §2 step 5:
    // a structuring failure), and nothing initialises the class.
    for (unit, head, class) in [
        (toucher, "int touchAbs()", "Abs"),
        (toucher, "int touchIface()", "Iface"),
        (&sources[5].1, "int touch()", "Class"),
    ] {
        let m = method_text(unit, head);
        assert!(
            !m.contains("dexrs$init("),
            "{head} initialises {class}:\n{unit}"
        );
        assert!(m.contains("dex-rs: tier"), "{head} kept its tier:\n{unit}");
    }
    assert_eq!(
        fallbacks
            .iter()
            .map(|(c, n, d)| format!("{c}.{n}{d}"))
            .collect::<Vec<_>>(),
        [
            "pkg.Toucher.touchAbs()I",
            "pkg.Toucher.touchIface()I",
            "pkg.ClassToucher.touch()I"
        ],
        "only the allocations that throw drop a tier"
    );
    let refs: Vec<(&str, &str)> = sources
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    if let Some(r) = javac("class-init", &refs) {
        r.unwrap_or_else(|e| panic!("javac rejects:\n{toucher}\n{e}"));
    }
}

/// The original sources of the class-initialisation shapes (`docs/DECOMPILE.md` §13.3 runs
/// the original classes): `Toucher` allocates with `new`, which javac completes with the
/// constructor call R8 removed. Javac refuses `new` of an abstract class or an interface,
/// so the original classes are compiled twice, as a JVM sees separately compiled classes:
/// first with `Abs` and `Iface` as plain classes (`ORIGINAL_FIRST`), then with
/// `ORIGINAL_SECOND`'s abstract `Abs` and interface `Iface` over them; `new Abs` and
/// `new Iface` then throw `InstantiationError` (JVMS §6.5 `new`) before either class is
/// initialised, as `new-instance` does in ART.
const ORIGINAL_FIRST: [(&str, &str); 5] = [
    (
        "pkg/Log.java",
        "package pkg;\n\npublic class Log {\n    public static int hits;\n\n    \
         public static int bump(int k) {\n        hits += k;\n        return hits;\n    }\n}\n",
    ),
    (
        "pkg/Victim.java",
        "package pkg;\n\npublic class Victim {\n    static {\n        Log.bump(1);\n    }\n}\n",
    ),
    (
        "pkg/Abs.java",
        "package pkg;\n\npublic class Abs {\n    static {\n        Log.bump(10);\n    }\n}\n",
    ),
    (
        "pkg/Iface.java",
        "package pkg;\n\npublic class Iface {\n    public static final int SEEN = Log.bump(100);\n}\n",
    ),
    (
        "pkg/Toucher.java",
        "package pkg;\n\npublic class Toucher {\n    \
         public static int touch() {\n        new Victim();\n        return Log.hits;\n    }\n\n    \
         public static int touchAbs() {\n        new Abs();\n        return Log.hits;\n    }\n\n    \
         public static int touchIface() {\n        new Iface();\n        return Log.hits;\n    }\n\n    \
         public static void names(Class<?> c) {\n        try {\n            \
         Class.forName(c.getName(), true, c.getClassLoader());\n        } \
         catch (ClassNotFoundException e) {\n            \
         throw new NoClassDefFoundError(e.getMessage());\n        }\n    }\n}\n",
    ),
];

/// The second compilation of the original classes: see [`ORIGINAL_FIRST`].
const ORIGINAL_SECOND: [(&str, &str); 2] = [
    (
        "pkg/Abs.java",
        "package pkg;\n\npublic abstract class Abs {\n    static {\n        Log.bump(10);\n    }\n}\n",
    ),
    (
        "pkg/Iface.java",
        "package pkg;\n\npublic interface Iface {\n    int SEEN = Log.bump(100);\n}\n",
    ),
];

/// Runs javacheck's `compile` (the §13.2 javac options) over `sources` written under
/// `dir/src`, into `dir/classes`, with `classpath`; panics with the diagnostics when javac
/// reports an error.
fn compile_with_javacheck(
    jc: &dexrs_testkit::Javacheck,
    dir: &std::path::Path,
    sources: &[(&str, &str)],
    classpath: &[PathBuf],
) -> PathBuf {
    use dexrs_testkit::JsonValue;
    let mut files = Vec::new();
    for (path, text) in sources {
        let file = dir.join("src").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        files.push(file.display().to_string());
    }
    let out = dir.join("classes");
    let r = jc
        .run_with_timeout(
            "compile",
            &JsonValue::object([
                ("sources", JsonValue::strs(&files)),
                (
                    "classpath",
                    JsonValue::strs(classpath.iter().map(|p| p.display().to_string())),
                ),
                ("output", JsonValue::str(&out.display().to_string())),
            ]),
            std::time::Duration::from_secs(600),
        )
        .unwrap();
    assert_eq!(
        r.get("success").and_then(JsonValue::as_bool),
        Some(true),
        "javac rejects {}:\n{}",
        dir.display(),
        r.to_pretty()
    );
    out
}

#[test]
fn dexrs_init_runs_as_the_allocation_does() {
    // `docs/DECOMPILE.md` §13.3 over the class-initialisation shapes (ROADMAP plugin stage 1,
    // backlog (a)): the original classes and the recompiled export called side by side.
    use dexrs_testkit::JsonValue;
    let Some(jc) = dexrs_testkit::javacheck_or_skip("dexrs_init_runs_as_the_allocation_does")
    else {
        return;
    };
    let set = framework();
    let Some((_scratch, dex)) = assemble("class-init-exec", &CLASS_INIT) else {
        return;
    };
    let artifact = common::open(&dex);
    let entries = common::entries(&artifact);
    let p = program(&entries, &set);
    let scratch = ScratchDir::new("structure-class-init-exec");
    // The original classes, compiled twice (see ORIGINAL_FIRST).
    let original = compile_with_javacheck(jc, &scratch.join("original"), &ORIGINAL_FIRST, &[]);
    let second = compile_with_javacheck(
        jc,
        &scratch.join("original-second"),
        &ORIGINAL_SECOND,
        std::slice::from_ref(&original),
    );
    for class in ["Abs", "Iface"] {
        let name = format!("pkg/{class}.class");
        std::fs::copy(second.join(&name), original.join(&name)).unwrap();
    }
    // The export (ClassToucher has no original; R may hold classes the original lacks),
    // recompiled as §13.2's final round does.
    let (sources, fallbacks) = decompile_class_init(&p);
    let refs: Vec<(&str, &str)> = sources
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let mut classpath = vec![original.clone()];
    if let Ok(android) = dexrs_testkit::android_jar() {
        classpath.push(android);
    }
    let recompiled = compile_with_javacheck(jc, &scratch.join("recompiled"), &refs, &classpath);
    // The subjects that reach a method printed below the statement tier are
    // fallback-tainted (§13.3): here the methods themselves, which nothing else calls. A
    // tainted subject is not compared, so the set is what the export dropped, never a
    // list of what the test expects to drop.
    let tainted: Vec<JsonValue> = fallbacks
        .iter()
        .map(|(class, name, descriptor)| {
            JsonValue::object([
                ("class", JsonValue::str(class)),
                ("name", JsonValue::str(name)),
                ("descriptor", JsonValue::str(descriptor)),
            ])
        })
        .collect();
    let input = JsonValue::object([
        ("variant", JsonValue::str("class-init")),
        (
            "sets",
            JsonValue::Array(vec![JsonValue::object([
                ("name", JsonValue::str("class-init")),
                (
                    "original",
                    JsonValue::strs([original.display().to_string()]),
                ),
                (
                    "recompiled",
                    JsonValue::strs([recompiled.display().to_string()]),
                ),
                ("fallback_tainted", JsonValue::Array(tainted)),
            ])]),
        ),
    ]);
    let result = jc
        .run_with_timeout("exec", &input, std::time::Duration::from_secs(900))
        .unwrap();
    let sets = result.get("sets").map(JsonValue::items).unwrap_or_default();
    let [set] = sets else {
        panic!("one set: {}", result.to_pretty());
    };
    assert!(set.get("error").is_none(), "{}", result.to_pretty());
    let count = |v: &JsonValue, key: &str| v.get(key).and_then(JsonValue::as_u64).unwrap_or(0);
    let totals = result.get("totals").unwrap();
    assert_eq!(count(totals, "differences"), 0, "{}", result.to_pretty());
    assert_eq!(count(totals, "subjects_unrun"), 0, "{}", result.to_pretty());
    assert_eq!(count(totals, "abandoned"), 0, "{}", result.to_pretty());
    assert_ne!(
        result.get("budget_exhausted").and_then(JsonValue::as_bool),
        Some(true)
    );
    let subjects = set
        .get("subjects")
        .map(JsonValue::items)
        .unwrap_or_default();
    let find = |class: &str, name: &str| {
        subjects
            .iter()
            .find(|s| {
                s.get("class").and_then(JsonValue::as_string).as_deref() == Some(class)
                    && s.get("name").and_then(JsonValue::as_string).as_deref() == Some(name)
            })
            .unwrap_or_else(|| panic!("no subject {class}.{name}: {}", result.to_pretty()))
    };
    // touch() executed and agreed: the original's `new Victim()` and the recompiled
    // `dexrs$init(Victim.class)` both run Victim's initialiser once, and return 1.
    let touch = find("pkg.Toucher", "touch");
    assert!(count(touch, "executed") >= 1, "{}", touch.to_pretty());
    assert_eq!(count(touch, "differences"), 0, "{}", touch.to_pretty());
    // The abstract class and the interface: the original throws InstantiationError, the
    // recompiled method is the fallback, never an initialiser the original does not run.
    for name in ["touchAbs", "touchIface"] {
        let s = find("pkg.Toucher", name);
        assert!(count(s, "fallback_reached") >= 1, "{}", s.to_pretty());
        assert_eq!(count(s, "differences"), 0, "{}", s.to_pretty());
    }
    // The initialisers themselves run alike.
    for class in ["pkg.Victim", "pkg.Abs", "pkg.Iface"] {
        let s = find(class, "<clinit>");
        assert!(count(s, "executed") >= 1, "{}", s.to_pretty());
    }
}

/// `pkg/Effects`: static methods whose bodies the effect-order tests write as IR (`cmp`,
/// `tern`, `chars`); the control callees `ctlLong` and `ctlInt`, methods with ids standing
/// in for the framework methods the externs name; and `refs`, whose body interns the
/// classes those externs are declared on and `StringBuilder.setLength(I)V`, so the control
/// IR can call it by id.
const EFFECTS: &str = r#".class public Lpkg/Effects;
.super Ljava/lang/Object;
.source "Effects.java"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static cmp(Ljava/lang/String;JLjava/lang/StringBuilder;)I
    .registers 5
    const/4 v0, 0
    return v0
.end method

.method public static tern(ZLjava/lang/String;Ljava/lang/StringBuilder;)I
    .registers 4
    const/4 v0, 0
    return v0
.end method

.method public static chars(Ljava/lang/String;)I
    .registers 2
    const/4 v0, 0
    return v0
.end method

.method public static ctlLong(Ljava/lang/String;)J
    .registers 3
    const-wide/16 v0, 0
    return-wide v0
.end method

.method public static ctlInt(Ljava/lang/String;)I
    .registers 2
    const/4 v0, 0
    return v0
.end method

.method public static refs(Ljava/lang/Long;Ljava/lang/Integer;Ljava/lang/StringBuilder;)V
    .registers 4
    const/4 v0, 0
    invoke-virtual {p2, v0}, Ljava/lang/StringBuilder;->setLength(I)V
    return-void
.end method
"#;

/// Which callee an effect-order IR calls: the framework method as an `Extern` entry, or
/// the control method of `pkg/Effects` by id (the Phase 3 vocabulary).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Callee {
    Extern,
    Method,
}

/// An IR of a static method of `pkg/Effects` under construction: each instruction takes
/// the next code units.
struct EffectsIr<'p> {
    b: IrBuilder,
    s: &'p dexrs_model::Symbols,
    at: u32,
}

impl<'p> EffectsIr<'p> {
    fn new(p: &'p Program<'_>, desc: &str, ins: u16) -> Self {
        let s = p.symbols();
        let m = s
            .lookup_method_desc(&format!("Lpkg/Effects;->{desc}"))
            .unwrap_or_else(|| panic!("method {desc}"));
        let meta = MethodMeta {
            registers: ins + 4,
            ins,
            outs: 2,
            units: 200,
            ..MethodMeta::default()
        };
        Self {
            b: IrBuilder::new(m, meta),
            s,
            at: 0,
        }
    }

    fn ty(&self, d: &str) -> dexrs_model::TypeId {
        self.s.lookup_type(d).unwrap_or_else(|| panic!("type {d}"))
    }

    fn exact(&self, d: &str) -> TypeHint {
        TypeHint::Exact(self.ty(d))
    }

    fn next(&mut self) -> CodeUnit {
        let at = CodeUnit(self.at);
        self.at += 3;
        at
    }

    fn block(&mut self) -> dexrs_ir::BlockId {
        let at = self.next();
        self.b.new_block(at)
    }

    fn int(&mut self, blk: dexrs_ir::BlockId, x: i32) -> dexrs_ir::ValueId {
        let dst = self.b.new_value(TypeHint::Int32);
        let at = self.next();
        self.b.push_inst(
            blk,
            Op::Const {
                dst,
                value: ConstValue::I32(x),
            },
            at,
        );
        dst
    }

    /// A static call of `class.name(descriptor)` (an extern) or of the control method
    /// `control` of `pkg/Effects` (by id), defining a value with hint `hint`.
    fn call(
        &mut self,
        blk: dexrs_ir::BlockId,
        callee: Callee,
        (class, name, descriptor): (&str, &str, &str),
        control: &str,
        args: &[dexrs_ir::ValueId],
        hint: TypeHint,
    ) -> dexrs_ir::ValueId {
        let target = match callee {
            Callee::Extern => {
                let class = self.ty(class);
                InvokeTarget::Extern(self.b.add_extern(ExternMethod {
                    class,
                    name: name.into(),
                    descriptor: descriptor.into(),
                }))
            }
            Callee::Method => InvokeTarget::Method(
                self.s
                    .lookup_method_desc(&format!("Lpkg/Effects;->{control}"))
                    .unwrap_or_else(|| panic!("method {control}")),
            ),
        };
        let dst = self.b.new_value(hint);
        let args = self.b.operands(args);
        let at = self.next();
        self.b.push_inst(
            blk,
            Op::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target,
                args,
            },
            at,
        );
        dst
    }

    /// `sb.setLength(0)`: an extern call, or the call by id for the control.
    fn set_length(&mut self, blk: dexrs_ir::BlockId, callee: Callee, sb: dexrs_ir::ValueId) {
        let zero = self.int(blk, 0);
        let target = match callee {
            Callee::Extern => {
                let class = self.ty("Ljava/lang/StringBuilder;");
                InvokeTarget::Extern(self.b.add_extern(ExternMethod {
                    class,
                    name: "setLength".into(),
                    descriptor: "(I)V".into(),
                }))
            }
            Callee::Method => InvokeTarget::Method(
                self.s
                    .lookup_method_desc("Ljava/lang/StringBuilder;->setLength(I)V")
                    .unwrap(),
            ),
        };
        let args = self.b.operands(&[sb, zero]);
        let at = self.next();
        self.b.push_inst(
            blk,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target,
                args,
            },
            at,
        );
    }

    fn ret(&mut self, blk: dexrs_ir::BlockId, v: dexrs_ir::ValueId) {
        let at = self.next();
        self.b.set_term(blk, Terminator::Return(Some(v)), Some(at));
    }

    fn finish(self) -> MethodIr {
        self.b.finish().unwrap()
    }
}

/// `int cmp(String s, long j, StringBuilder sb)`:
///
/// ```text
/// v = parseLong(s); c = cmp-long v, j; sb.setLength(0); if (c < 0) return 1; return 2;
/// ```
///
/// The comparison is folded for the `if`, but the call between makes it a value first, so
/// its operands are read twice: the call that defines `v` must still run once.
fn cmp_ir(p: &Program<'_>, callee: Callee) -> MethodIr {
    let mut x = EffectsIr::new(p, "cmp(Ljava/lang/String;JLjava/lang/StringBuilder;)I", 4);
    let (string, long, sb_ty) = (
        x.exact("Ljava/lang/String;"),
        x.exact("J"),
        x.exact("Ljava/lang/StringBuilder;"),
    );
    let e = x.block();
    let s = x.b.new_param(string);
    let j = x.b.new_param(long);
    let sb = x.b.new_param(sb_ty);
    let v = x.call(
        e,
        callee,
        ("Ljava/lang/Long;", "parseLong", "(Ljava/lang/String;)J"),
        "ctlLong(Ljava/lang/String;)J",
        &[s],
        long,
    );
    let c = x.b.new_value(TypeHint::Int32);
    let at = x.next();
    x.b.push_inst(
        e,
        Op::Compare {
            dst: c,
            op: dexrs_ir::CmpOp::CmpLong,
            lhs: v,
            rhs: j,
        },
        at,
    );
    x.set_length(e, callee, sb);
    let (t, f) = (x.block(), x.block());
    let at = x.next();
    x.b.set_term(
        e,
        Terminator::If {
            cond: dexrs_ir::Cond::Lt,
            lhs: c,
            rhs: None,
            then_: t,
            else_: f,
        },
        Some(at),
    );
    let one = x.int(t, 1);
    x.ret(t, one);
    let two = x.int(f, 2);
    x.ret(f, two);
    x.finish()
}

/// `int tern(boolean z, String s, StringBuilder sb)`:
///
/// ```text
/// x = z ? parseInt(s) : 0; sb.setLength(0); return x;
/// ```
///
/// The conditional expression holds a call, so it may not move past the later call.
fn tern_ir(p: &Program<'_>, callee: Callee) -> MethodIr {
    let mut x = EffectsIr::new(p, "tern(ZLjava/lang/String;Ljava/lang/StringBuilder;)I", 3);
    let (boolean, string, sb_ty, int) = (
        x.exact("Z"),
        x.exact("Ljava/lang/String;"),
        x.exact("Ljava/lang/StringBuilder;"),
        x.exact("I"),
    );
    let e = x.block();
    let z = x.b.new_param(boolean);
    let s = x.b.new_param(string);
    let sb = x.b.new_param(sb_ty);
    let (zero_arm, call_arm, join) = (x.block(), x.block(), x.block());
    let at = x.next();
    x.b.set_term(
        e,
        Terminator::If {
            cond: dexrs_ir::Cond::Eq,
            lhs: z,
            rhs: None,
            then_: zero_arm,
            else_: call_arm,
        },
        Some(at),
    );
    let zero = x.int(zero_arm, 0);
    x.b.set_term(zero_arm, Terminator::Goto(join), None);
    let parsed = x.call(
        call_arm,
        callee,
        ("Ljava/lang/Integer;", "parseInt", "(Ljava/lang/String;)I"),
        "ctlInt(Ljava/lang/String;)I",
        &[s],
        int,
    );
    x.b.set_term(call_arm, Terminator::Goto(join), None);
    let phi = x.b.new_value(TypeHint::Int32);
    let start = x.b.block_start(join).unwrap();
    let pi = x.b.push_inst(
        join,
        Op::Phi {
            dst: phi,
            args: dexrs_ir::Operands::EMPTY,
        },
        start,
    );
    let preds: Vec<_> = x.b.preds(join).iter().map(|p| p.block).collect();
    let args: Vec<_> = preds
        .iter()
        .map(|&b| if b == zero_arm { zero } else { parsed })
        .collect();
    x.b.set_phi_args(pi, &args);
    x.set_length(join, callee, sb);
    x.ret(join, phi);
    x.finish()
}

/// `int chars(String s)`: `s.toCharArray(); return s.toCharArray().length;` with
/// `toCharArray` an extern whose result type, `char[]`, the program need not intern: once
/// as a statement (its value unused) and once as a value.
fn chars_ir(p: &Program<'_>) -> MethodIr {
    let mut x = EffectsIr::new(p, "chars(Ljava/lang/String;)I", 1);
    let string = x.exact("Ljava/lang/String;");
    let e = x.block();
    let s = x.b.new_param(string);
    let class = x.ty("Ljava/lang/String;");
    let to_chars = x.b.add_extern(ExternMethod {
        class,
        name: "toCharArray".into(),
        descriptor: "()[C".into(),
    });
    let args = x.b.operands(&[s]);
    let at = x.next();
    x.b.push_inst(
        e,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Extern(to_chars),
            args,
        },
        at,
    );
    let arr = x.b.new_value(TypeHint::Ref);
    let args = x.b.operands(&[s]);
    let at = x.next();
    x.b.push_inst(
        e,
        Op::Invoke {
            dst: Some(arr),
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Extern(to_chars),
            args,
        },
        at,
    );
    let n = x.b.new_value(TypeHint::Int32);
    let at = x.next();
    x.b.push_inst(e, Op::ArrayLength { dst: n, array: arr }, at);
    x.ret(e, n);
    x.finish()
}

/// Infers and structures `ir` at the expression tier (the completeness check and
/// `dexrs_ast::verify` passing) and prints it as the only member of its class, `int`-typed
/// and static: the structured body and the printed unit.
fn structure_and_print(p: &Program<'_>, ir: &MethodIr) -> (dexrs_structure::Structured, String) {
    let s = p.symbols();
    dexrs_ir::verify_with(ir, s).unwrap();
    let sigs = UnitSignatures::of_irs(p, [ir]);
    let decl = DeclaredTypes::of_method(ir, p, &sigs);
    let table = infer(ir, p, &decl, &sigs, &mut Fuel::new(10_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let structured = structure_tier(
        ir,
        &types,
        p,
        OutputTarget::Java,
        Tier::Expression,
        &mut Fuel::new(10_000_000),
    )
    .unwrap();
    check_completeness(ir, &structured, &mut Fuel::new(10_000_000)).unwrap();
    dexrs_ast::verify(&structured.body, MethodKind::Static).unwrap();
    let plan = dexrs_decompile::plan(
        p,
        &DecompileOptions::default(),
        &dexrs_decompile::Hooks::none(),
    );
    let class = p.class_id(s.lookup_type("Lpkg/Effects;").unwrap()).unwrap();
    let def = p.class_by_id(class);
    let mut c = ClassAst::new(class, def.ty, def.access);
    c.superclass = def.superclass.map(JType::class);
    let mut m = MethodAst::new(
        ir.method,
        MethodKind::Static,
        AccessFlags::PUBLIC.with(AccessFlags::STATIC),
        JType::INT,
    );
    m.body = structured.body.clone();
    for k in 0..structured.params {
        m.params.push(JParam {
            local: dexrs_ast::LocalId::from_index(k).unwrap(),
            annotations: Vec::new(),
        });
    }
    c.members.push(dexrs_ast::MemberAst::Method(m));
    let unit = UnitAst {
        top: class,
        classes: vec![c],
    };
    let options = dexrs_ast::PrintOptions::default();
    let ctx = PrintContext {
        symbols: s,
        aliases: plan.aliases(),
        env: plan.env(),
        options: &options,
    };
    (structured, dexrs_ast::print_java(&unit, &ctx).text)
}

/// The printed unit with every spelling of the call under test (`names`) replaced by
/// `CALL(`, so an extern call and the control call compare equal.
fn normalised(text: &str, names: &[&str]) -> String {
    let mut out = text.to_owned();
    for n in names {
        out = out.replace(n, "CALL(");
    }
    out
}

/// How many calls of `name` the body holds, as an extern call or a call by id.
fn calls_named(p: &Program<'_>, body: &dexrs_ast::Body, name: &str) -> usize {
    let s = p.symbols();
    let mut n = 0;
    dexrs_idioms::walk::for_each_expr(&body.stmts, &mut |e| match &e.kind {
        dexrs_ast::ExprKind::ExternCall { name: x, .. } if &**x == name => n += 1,
        dexrs_ast::ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } if s
            .get_method(*m)
            .and_then(|m| s.get_string(m.name))
            .is_some_and(|x| x == name) =>
        {
            n += 1;
        }
        _ => {}
    });
    n
}

#[test]
fn an_extern_call_has_an_effect_as_a_call_by_id_has() {
    let set = framework();
    let Some((_scratch, dex)) = assemble("effects", &[("Effects.smali", EFFECTS)]) else {
        return;
    };
    let artifact = common::open(&dex);
    let entries = common::entries(&artifact);
    let p = program(&entries, &set);
    // A folded comparison made a value: the extern operand is evaluated once, stored in a
    // variable first, exactly as the call by id.
    let (ext, ext_text) = structure_and_print(&p, &cmp_ir(&p, Callee::Extern));
    let (ctl, ctl_text) = structure_and_print(&p, &cmp_ir(&p, Callee::Method));
    assert_eq!(calls_named(&p, &ext.body, "parseLong"), 1, "{ext_text}");
    assert_eq!(calls_named(&p, &ctl.body, "ctlLong"), 1, "{ctl_text}");
    assert_eq!(
        normalised(&ext_text, &["Long.parseLong("]),
        normalised(&ctl_text, &["Effects.ctlLong(", "ctlLong("]),
        "the extern form differs from the call by id"
    );
    // A conditional expression holding an extern call stays before the later call.
    let (ext, ext_text) = structure_and_print(&p, &tern_ir(&p, Callee::Extern));
    let (ctl, ctl_text) = structure_and_print(&p, &tern_ir(&p, Callee::Method));
    assert_eq!(calls_named(&p, &ext.body, "parseInt"), 1, "{ext_text}");
    assert_eq!(calls_named(&p, &ctl.body, "ctlInt"), 1, "{ctl_text}");
    let (call, later) = (
        ext_text.find("parseInt(").unwrap(),
        ext_text.find("setLength(").unwrap(),
    );
    assert!(call < later, "the call moved past setLength:\n{ext_text}");
    assert_eq!(
        normalised(&ext_text, &["Integer.parseInt("]),
        normalised(&ctl_text, &["Effects.ctlInt(", "ctlInt("]),
        "the extern form differs from the call by id"
    );
}

#[test]
fn an_extern_result_of_an_uninterned_primitive_array_is_typed_by_its_descriptor() {
    let set = framework();
    let Some((_scratch, dex)) = assemble("extern-array", &[("Effects.smali", EFFECTS)]) else {
        return;
    };
    let artifact = common::open(&dex);
    let entries = common::entries(&artifact);
    let p = program(&entries, &set);
    assert_eq!(
        p.symbols().lookup_type("[C"),
        None,
        "the test needs a program that does not intern char[]"
    );
    let (structured, text) = structure_and_print(&p, &chars_ir(&p));
    let mut seen = 0;
    dexrs_idioms::walk::for_each_expr(&structured.body.stmts, &mut |e| {
        if let dexrs_ast::ExprKind::ExternCall { name, .. } = &e.kind {
            assert_eq!(&**name, "toCharArray");
            assert_eq!(e.ty, JType::CHAR.array_of(), "{text}");
            seen += 1;
        }
    });
    assert_eq!(seen, 2, "{text}");
    assert!(text.contains(".toCharArray();"), "{text}");
    assert!(text.contains(".toCharArray().length"), "{text}");
}
