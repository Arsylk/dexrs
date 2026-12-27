//! The stage over smali-assembled methods (`tests/data/stage`) and hand-built facts: folds
//! (§6), the fold boundary (§6.3, §6.4, §6.1's decoys), removals and sweeps (§7.1 to §7.3),
//! opaque branches and catch-edge pruning (§7.4, IR.md §2), records (§12.2), the method
//! comment and the report (§12.3), the options that gate them (§12.1), the budget, and the
//! stage's purity (§1.1). Every cleaned IR passes `verify_with`. The smali assembler is the
//! jadx distribution's `smali` jar; the tests skip, saying why, when it or `java` is missing.
//! Besides the files of `tests/data/stage`, the DEX holds one generated class, `s.G` (see
//! [`generated`]): methods too repetitive to write out, for the budget tests.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use dexrs_container::{Artifact, Bytes};
use dexrs_deobf::{
    ClassFacts, DeobfOptions, EvalFacts, FORNAME_KEY, FRAMEWORK_INIT_KEY, Flow, TRUST_READ_KEYS,
    TrustRule, clean_method, method_notes, stage_report,
};
use dexrs_ir::{BlockId, ConstValue, Fuel, MethodIr, Op, Terminator};
use dexrs_model::{ClassSet, FieldId, MethodId, Program, Role, TypeId};
use dexrs_plugin::{
    FoldKind, FoldRoot, MemberRef, MethodDeobf, MethodOutcome, StageMethod, StageOutcome,
    WireArray, WireValue,
};

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// The cases of `s.G.wide`: a switch this wide made the sweep's dominance queries quadratic.
const WIDE_CASES: usize = 12_000;

/// The sites of each repeated access in `s.G`.
const SITES: usize = 64;

/// The replayed table arguments of `s.G.tableArgs`.
const REPLAYS: usize = 4;

/// The two sizes of the generated reflective methods of `s.G`, in sites: the cost per site
/// of the larger may not grow past a small factor of the smaller's.
const REFLECTIVE: [usize; 2] = [250, 1000];

/// The length of the string `s.G.bigString` returns.
const BIG: usize = 4000;

/// One reflective site of the generated methods: `s.G.class.getMethod("m", new
/// Class[]{String.class}).invoke(null, new Object[]{"x"})`, with `v2` holding 1 and `v4` 0.
const REFLECTIVE_SITE: &str = "    const-class v0, Ls/G;
    const-string v1, \"m\"
    new-array v3, v2, [Ljava/lang/Class;
    const-class v5, Ljava/lang/String;
    aput-object v5, v3, v4
    invoke-virtual {v0, v1, v3}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    new-array v3, v2, [Ljava/lang/Object;
    const-string v5, \"x\"
    aput-object v5, v3, v4
    const/4 v6, 0
    invoke-virtual {v0, v6, v3}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
";

/// One lookup site of `s.G.lookups*`: the handle of `s.G.class.getMethod("m", new
/// Class[]{String.class})` stored to `s.G.h`, so that it stays read.
const LOOKUP_SITE: &str = "    const-class v0, Ls/G;
    const-string v1, \"m\"
    new-array v3, v2, [Ljava/lang/Class;
    const-class v5, Ljava/lang/String;
    aput-object v5, v3, v4
    invoke-virtual {v0, v1, v3}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    sput-object v0, Ls/G;->h:Ljava/lang/reflect/Method;
";

/// The generated class `s.G`:
///
/// - `tableLengths()I`: [`SITES`] reads of `S.TABLE`'s length, summed;
/// - `tableHashes()V`: [`SITES`] discarded `Arrays.hashCode(S.TABLE)` calls;
/// - `tableArgs()I`: [`REPLAYS`] calls `S.isTable(S.TABLE)`, summed;
/// - `wide(I)V`: a switch of [`WIDE_CASES`] cases, each an unused read of `C.f` (whose class
///   is not init-pure, so no read may go and none dominates another);
/// - `m(Ljava/lang/String;)V`: an empty public static target, and `h`, a static `Method`;
/// - `reflOne<K>()V`, for each K of [`REFLECTIVE`]: K [`REFLECTIVE_SITE`]s in one block;
/// - `reflBlocks<K>(I)V`: the same with an `if-eqz` ending a block after each site;
/// - `lookups<K>()V`: K [`LOOKUP_SITE`]s, each handle stored to `h`;
/// - `bigString()Ljava/lang/String;` returns a constant of [`BIG`] characters, and
///   `bigLength()I` its length.
fn generated() -> String {
    use std::fmt::Write as _;
    let mut g = String::from(
        ".class public final Ls/G;\n.super Ljava/lang/Object;\n.source \"G.java\"\n\n",
    );
    g.push_str(".field public static h:Ljava/lang/reflect/Method;\n\n");
    g.push_str(".method public static m(Ljava/lang/String;)V\n    .registers 1\n    return-void\n.end method\n\n");
    for k in REFLECTIVE {
        writeln!(
            g,
            ".method public static reflOne{k}()V\n    .registers 7\n    const/4 v2, 1\n    const/4 v4, 0"
        )
        .unwrap();
        for _ in 0..k {
            g.push_str(REFLECTIVE_SITE);
        }
        g.push_str("    return-void\n.end method\n\n");
        writeln!(
            g,
            ".method public static reflBlocks{k}(I)V\n    .registers 8\n    const/4 v2, 1\n    const/4 v4, 0"
        )
        .unwrap();
        for j in 0..k {
            g.push_str(REFLECTIVE_SITE);
            writeln!(g, "    if-eqz p0, :b{j}\n    :b{j}").unwrap();
        }
        g.push_str("    return-void\n.end method\n\n");
        writeln!(
            g,
            ".method public static lookups{k}()V\n    .registers 6\n    const/4 v2, 1\n    const/4 v4, 0"
        )
        .unwrap();
        for _ in 0..k {
            g.push_str(LOOKUP_SITE);
        }
        g.push_str("    return-void\n.end method\n\n");
    }
    writeln!(
        g,
        ".method public static bigString()Ljava/lang/String;\n    .registers 1\n    const-string v0, \"{}\"\n    return-object v0\n.end method\n",
        "a".repeat(BIG)
    )
    .unwrap();
    g.push_str(".method public static bigLength()I\n    .registers 1\n    invoke-static {}, Ls/G;->bigString()Ljava/lang/String;\n    move-result-object v0\n    invoke-virtual {v0}, Ljava/lang/String;->length()I\n    move-result v0\n    return v0\n.end method\n\n");
    g.push_str(".method public static tableLengths()I\n    .registers 3\n    const/4 v0, 0\n");
    for _ in 0..SITES {
        g.push_str(
            "    sget-object v1, Ls/S;->TABLE:[I\n    array-length v2, v1\n    add-int/2addr v0, v2\n",
        );
    }
    g.push_str("    return v0\n.end method\n\n");
    g.push_str(".method public static tableHashes()V\n    .registers 1\n");
    for _ in 0..SITES {
        g.push_str(
            "    sget-object v0, Ls/S;->TABLE:[I\n    invoke-static {v0}, Ljava/util/Arrays;->hashCode([I)I\n",
        );
    }
    g.push_str("    return-void\n.end method\n\n");
    g.push_str(".method public static tableArgs()I\n    .registers 3\n    const/4 v0, 0\n");
    for _ in 0..REPLAYS {
        g.push_str(
            "    sget-object v1, Ls/S;->TABLE:[I\n    invoke-static {v1}, Ls/S;->isTable([I)I\n    move-result v2\n    add-int/2addr v0, v2\n",
        );
    }
    g.push_str("    return v0\n.end method\n\n");
    g.push_str(".method public static wide(I)V\n    .registers 2\n    packed-switch p0, :table\n    return-void\n");
    for k in 0..WIDE_CASES {
        writeln!(g, "    :c{k}\n    sget v0, Ls/C;->f:I\n    return-void").unwrap();
    }
    g.push_str("    :table\n    .packed-switch 0x0\n");
    for k in 0..WIDE_CASES {
        writeln!(g, "        :c{k}").unwrap();
    }
    g.push_str("    .end packed-switch\n.end method\n");
    g
}

/// The assembled `classes.dex`, once per test binary; `None` when it cannot be built. It is
/// assembled in a directory of its own under the target directory's temporary directory,
/// read, and the directory removed.
fn dex() -> Option<&'static [u8]> {
    static DEX: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    DEX.get_or_init(|| {
        let lib =
            std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
        if !lib.join("smali-3.0.10.jar").is_file() {
            eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
            return None;
        }
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("dexrs-deobf-stage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("assembly directory");
        let out = dir.join("classes.dex");
        let gen_smali = dir.join("G.smali");
        std::fs::write(&gen_smali, generated()).expect("write G.smali");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/stage");
        let run = Command::new("java")
            .arg("-cp")
            .arg(format!("{}/*", lib.display()))
            .arg("com.android.tools.smali.smali.Main")
            .args(["a", "--api", "26", "-o"])
            .arg(&out)
            .arg(&src)
            .arg(&gen_smali)
            .output();
        let bytes = match run {
            Ok(o) if o.status.success() && out.is_file() => {
                Some(std::fs::read(&out).expect("read classes.dex"))
            }
            Ok(o) => {
                let _ = std::fs::remove_dir_all(&dir);
                panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr))
            }
            Err(e) => {
                eprintln!("skipped: java cannot run: {e}");
                None
            }
        };
        std::fs::remove_dir_all(&dir).expect("remove the assembly directory");
        bytes
    })
    .as_deref()
}

/// The Java fixtures of `tests/data/stage/java` (reflective calls, §8.2), compiled with
/// `javac --release 17` and `d8 --min-api 21` into one DEX, once per test binary; `None`
/// (the reason printed) when `javac` or `d8` cannot run. Built under the target directory's
/// temporary directory, read, and the directory removed.
fn java_dex() -> Option<&'static [u8]> {
    static DEX: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    DEX.get_or_init(|| {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/stage/java");
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("dexrs-deobf-stage-java-{}", std::process::id()));
        let classes = dir.join("classes");
        std::fs::create_dir_all(&classes).expect("build directory");
        let mut sources: Vec<PathBuf> = std::fs::read_dir(src.join("r"))
            .expect("java sources")
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "java"))
            .collect();
        sources.sort();
        let javac = Command::new("javac")
            .args(["--release", "17", "-g", "-d"])
            .arg(&classes)
            .args(&sources)
            .output();
        match javac {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                let _ = std::fs::remove_dir_all(&dir);
                panic!("javac failed: {}", String::from_utf8_lossy(&o.stderr))
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                eprintln!("skipped: javac cannot run: {e}");
                return None;
            }
        }
        let mut class_files: Vec<PathBuf> = std::fs::read_dir(classes.join("r"))
            .expect("classes")
            .flatten()
            .map(|e| e.path())
            .collect();
        class_files.sort();
        let out = dir.join("out");
        std::fs::create_dir_all(&out).expect("d8 output");
        let d8 = Command::new("d8")
            .args(["--min-api", "21", "--debug", "--output"])
            .arg(&out)
            .args(&class_files)
            .output();
        let bytes = match d8 {
            Ok(o) if o.status.success() => std::fs::read(out.join("classes.dex")).ok(),
            Ok(o) => {
                let _ = std::fs::remove_dir_all(&dir);
                panic!("d8 failed: {}", String::from_utf8_lossy(&o.stderr))
            }
            Err(e) => {
                eprintln!("skipped: d8 cannot run: {e}");
                None
            }
        };
        std::fs::remove_dir_all(&dir).expect("remove the build directory");
        bytes
    })
    .as_deref()
}

/// Runs `f` over the program of the Java fixtures.
fn with_java<R>(f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let dex = java_dex()?;
    let artifact =
        Artifact::from_bytes("classes.dex", Bytes::from_vec(dex.to_vec())).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                true,
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    Some(f(&program))
}

fn framework() -> &'static ClassSet {
    static SET: OnceLock<ClassSet> = OnceLock::new();
    SET.get_or_init(|| dexrs_decompile::embedded_framework().expect("embedded framework"))
}

fn with_program<R>(f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let dex = dex()?;
    let artifact =
        Artifact::from_bytes("classes.dex", Bytes::from_vec(dex.to_vec())).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                true,
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    Some(f(&program))
}

fn method(p: &Program<'_>, class: &str, name: &str, desc: &str) -> MethodId {
    let s = p.symbols();
    let ty = s.lookup_type(class).expect("class");
    let proto = s.lookup_proto_desc(desc).expect("proto");
    s.lookup_method(ty, name, proto)
        .unwrap_or_else(|| panic!("no {class}.{name}{desc}"))
}

/// The resolved definition id of field `name` of `class`.
fn field(p: &Program<'_>, class: &str, name: &str) -> FieldId {
    let s = p.symbols();
    let ty = s.lookup_type(class).unwrap();
    let cd = p.class(ty).unwrap();
    cd.fields
        .iter()
        .find(|f| s.get_field(f.id).and_then(|x| s.get_string(x.name)) == Some(name))
        .map(|f| f.id)
        .unwrap()
}

fn ty(p: &Program<'_>, class: &str) -> TypeId {
    p.symbols().lookup_type(class).unwrap()
}

fn opts() -> DeobfOptions {
    DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    }
}

/// Lifts `class.name desc` and cleans it under `facts` and `o`; checks the stage left the
/// lifted IR as it was and that a cleaned IR passes `verify_with`.
fn clean_with(
    p: &Program<'_>,
    facts: &EvalFacts,
    o: &DeobfOptions,
    class: &str,
    name: &str,
    desc: &str,
    fuel: u64,
) -> (MethodIr, StageOutcome) {
    let m = method(p, class, name, desc);
    let ir = dexrs_lift::lift_method(p, m, &mut Fuel::new(5_000_000)).unwrap();
    let before = ir.clone();
    let lift = |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    };
    let out = clean_method(p, facts, &ir, o, &lift, &mut Fuel::new(fuel));
    assert_eq!(ir, before, "clean changed its input");
    if let StageOutcome::Cleaned { ir: c, .. } = &out {
        if let Err(e) = dexrs_ir::verify_with(c, p.symbols()) {
            panic!("{name}: {e}\n{}", dexrs_ir::print(c, p.symbols()));
        }
    }
    // Pure: the same input gives the same outcome.
    let again = clean_method(p, facts, &ir, o, &lift, &mut Fuel::new(fuel));
    assert_eq!(out, again, "{name}: clean is not a function of its inputs");
    (ir, out)
}

/// Cleans `class.name desc` once under `facts` with `fuel` units: the outcome and the fuel it
/// used. A cleaned IR must pass `verify_with`.
fn clean_used(
    p: &Program<'_>,
    facts: &EvalFacts,
    class: &str,
    name: &str,
    desc: &str,
    fuel: u64,
) -> (StageOutcome, u64) {
    clean_used_with(p, facts, &opts(), class, name, desc, fuel)
}

/// [`clean_used`] under options `o`.
fn clean_used_with(
    p: &Program<'_>,
    facts: &EvalFacts,
    o: &DeobfOptions,
    class: &str,
    name: &str,
    desc: &str,
    fuel: u64,
) -> (StageOutcome, u64) {
    let m = method(p, class, name, desc);
    let ir = dexrs_lift::lift_method(p, m, &mut Fuel::new(50_000_000)).unwrap();
    let lift = |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    };
    let mut budget = Fuel::new(fuel);
    let out = clean_method(p, facts, &ir, o, &lift, &mut budget);
    if let StageOutcome::Cleaned { ir: c, .. } = &out {
        if let Err(e) = dexrs_ir::verify_with(c, p.symbols()) {
            panic!("{name}: {e}");
        }
    }
    (out, fuel - budget.remaining())
}

fn clean(p: &Program<'_>, facts: &EvalFacts, name: &str, desc: &str) -> StageOutcome {
    clean_with(p, facts, &opts(), "Ls/S;", name, desc, 10_000_000).1
}

fn cleaned(out: &StageOutcome) -> (&MethodIr, &MethodDeobf) {
    match out {
        StageOutcome::Cleaned { ir, record } => (ir, record),
        other => panic!("not cleaned: {other:?}"),
    }
}

fn record(out: &StageOutcome) -> &MethodDeobf {
    match out {
        StageOutcome::Cleaned { record, .. }
        | StageOutcome::Unchanged { record }
        | StageOutcome::Refused { record, .. } => record,
        StageOutcome::Fatal(f) => panic!("fatal: {f}"),
    }
}

fn kinds(r: &MethodDeobf) -> Vec<FoldKind> {
    r.folds.iter().map(|f| f.kind).collect()
}

/// The value the cleaned IR returns, when it returns a constant.
fn returned(p: &Program<'_>, ir: &MethodIr) -> Option<WireValue> {
    let rets: Vec<_> = ir
        .blocks
        .iter()
        .filter_map(|b| match b.term {
            Terminator::Return(Some(v)) => Some(v),
            _ => None,
        })
        .collect();
    let [v] = rets[..] else { return None };
    let def = ir.value(v)?.def.inst()?;
    match ir.inst(def)?.op {
        Op::Const {
            value: ConstValue::I32(x),
            ..
        } => Some(WireValue::Int(x)),
        Op::Const { dst, .. } => ir
            .const_string(p.symbols(), dst)
            .map(|u| WireValue::String(u.into_owned().into_boxed_slice())),
        _ => None,
    }
}

fn has_op(ir: &MethodIr, pred: impl Fn(&Op) -> bool) -> bool {
    ir.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|&i| ir.inst(i).is_some_and(|x| pred(&x.op)))
}

fn invokes(ir: &MethodIr) -> usize {
    ir.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|&&i| matches!(ir.inst(i).map(|x| x.op), Some(Op::Invoke { .. })))
        .count()
}

#[test]
fn arithmetic_folds_and_its_feeders_go_with_the_binding_moved() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "arith", "()I");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(22)));
        assert!(
            !has_op(ir, |o| matches!(o, Op::Binary { .. })),
            "{}",
            dexrs_ir::print(ir, p.symbols())
        );
        assert!(kinds(r).contains(&FoldKind::Constant));
        // The local `b` holds constants now.
        assert!(!ir.local_bindings.is_empty());
        for b in &ir.local_bindings {
            let def = ir.value(b.value).unwrap().def.inst().unwrap();
            assert!(matches!(ir.inst(def).unwrap().op, Op::Const { .. }));
        }
        // fold-consts off: nothing folds.
        let off = DeobfOptions {
            fold_consts: false,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &off,
            "Ls/S;",
            "arith",
            "()I",
            10_000_000,
        );
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
    });
}

#[test]
fn helper_calls_fold_with_their_root_and_leave_when_pure() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "helper", "()I");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(42)));
        assert_eq!(
            invokes(ir),
            0,
            "the pure call of the method's own class goes"
        );
        let fold = r
            .folds
            .iter()
            .find(|f| f.kind == FoldKind::HelperCall)
            .unwrap();
        assert_eq!(fold.value, Some(WireValue::Int(42)));
        assert_eq!(
            fold.root,
            FoldRoot::Call {
                class: "Ls/S;".into(),
                name: "twice".into(),
                descriptor: "(I)I".into(),
                receiver: None,
                args: vec![WireValue::Int(21)],
            }
        );
        assert!(kinds(r).contains(&FoldKind::Removal));
        assert!(
            method_notes(r, &opts()).is_empty(),
            "numeric folds get no comment"
        );
        // fold-helper-calls off: the call stays.
        let off = DeobfOptions {
            fold_helper_calls: false,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &off,
            "Ls/S;",
            "helper",
            "()I",
            10_000_000,
        );
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        // cleanup off: the value folds, the call stays.
        let off = DeobfOptions {
            cleanup: false,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &off,
            "Ls/S;",
            "helper",
            "()I",
            10_000_000,
        );
        let (ir, r) = cleaned(&out);
        assert_eq!(invokes(ir), 1);
        assert!(!kinds(r).contains(&FoldKind::Removal));
    });
}

#[test]
fn a_call_of_another_class_leaves_only_when_its_initialisation_is_init_pure() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "otherHelper", "()I");
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(15)));
        assert_eq!(
            invokes(ir),
            1,
            "T's initialisation is neither guaranteed nor init-pure"
        );
        let mut facts = EvalFacts::new();
        facts.set_init_pure(ty(p, "Ls/T;"));
        let out = clean(p, &facts, "otherHelper", "()I");
        let (ir, _) = cleaned(&out);
        assert_eq!(invokes(ir), 0);
    });
}

#[test]
fn stores_are_kept_and_refused() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "storing", "()I");
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        assert!(record(&out).refusals.contains_key("store"));
    });
}

#[test]
fn constant_conditions_take_one_edge() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "branch", "(I)I");
        let (ir, r) = cleaned(&out);
        assert!(
            ir.blocks
                .iter()
                .all(|b| !matches!(b.term, Terminator::If { .. })),
            "{}",
            dexrs_ir::print(ir, p.symbols())
        );
        let branch = r.folds.iter().find(|f| f.kind == FoldKind::Branch).unwrap();
        assert_eq!(branch.value, Some(WireValue::Boolean(false)));
        // Only the not-taken arm's `+ 1` is left.
        let adds: Vec<i32> = ir
            .insts
            .iter()
            .filter_map(|i| match i.op {
                Op::Const {
                    value: ConstValue::I32(x),
                    ..
                } => Some(x),
                _ => None,
            })
            .collect();
        assert_eq!(adds, [1], "{}", dexrs_ir::print(ir, p.symbols()));
    });
}

#[test]
fn a_removed_throwing_call_takes_its_catch_edge_and_handler() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "guarded", "()I");
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(20)));
        assert!(ir.blocks.iter().all(|b| b.catches.is_empty()));
        assert!(!has_op(ir, |o| matches!(o, Op::Exception { .. })));
    });
}

#[test]
fn a_phi_of_a_try_block_is_not_folded_there() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "phiInTry", "(I)I");
        assert!(
            record(&out).refusals.contains_key("unrepresentable"),
            "{out:?}"
        );
        // clean_with checked that whatever it cleaned verifies.
    });
}

#[test]
fn a_string_the_method_compares_by_reference_is_not_folded() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "identity", "(Ljava/lang/String;)Z");
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        assert!(record(&out).refusals.contains_key("identity"));
    });
}

#[test]
fn a_decoy_name_keeps_its_expression() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "decoy", "()Ljava/lang/Class;");
        assert!(record(&out).refusals.contains_key("decoy"), "{out:?}");
        assert!(
            !record(&out)
                .folds
                .iter()
                .any(|f| f.value == Some(WireValue::String(vec![1].into())))
        );
        let off = DeobfOptions {
            suppress_decoy_lookups: false,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &off,
            "Ls/S;",
            "decoy",
            "()Ljava/lang/Class;",
            10_000_000,
        );
        assert!(!record(&out).refusals.contains_key("decoy"));
    });
}

/// The facts of class `Ls/S;`: initialised by nothing that runs `except`.
fn s_facts(p: &Program<'_>, during: &[MethodId]) -> EvalFacts {
    let mut facts = EvalFacts::new();
    facts.set_class(
        ty(p, "Ls/S;"),
        ClassFacts {
            init_pure: true,
            during: during.iter().copied().collect(),
            during_everything: false,
            clinit: None,
        },
    );
    facts
}

#[test]
fn static_tables_and_scalars_fold_outside_their_initialisation() {
    with_program(|p| {
        let s = ty(p, "Ls/S;");
        let mut facts = s_facts(p, &[]);
        facts.insert_static(
            field(p, "Ls/S;", "TABLE"),
            s,
            WireValue::Array(WireArray::Int(vec![1, 2, 3, 4])),
        );
        facts.insert_static(field(p, "Ls/S;", "NAME"), s, WireValue::string("nm"));
        facts.insert_static(field(p, "Ls/S;", "COUNT"), s, WireValue::Int(41));
        let out = clean(p, &facts, "table", "()I");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(3)));
        let fold = r
            .folds
            .iter()
            .find(|f| f.kind == FoldKind::Constant)
            .unwrap();
        assert_eq!(
            fold.root,
            FoldRoot::StaticElement {
                field: MemberRef::new("Ls/S;", "TABLE", "[I"),
                indices: vec![2],
            }
        );
        assert!(!has_op(ir, |o| matches!(
            o,
            Op::ArrayGet { .. } | Op::StaticGet { .. }
        )));
        // A bare read of a static is a plain value (§6.2): never a replacement, so `name()`
        // and `count()` keep their reads, with no record and no comment.
        for (name, desc) in [("name", "()Ljava/lang/String;"), ("count", "()I")] {
            let out = clean(p, &facts, name, desc);
            assert!(
                matches!(out, StageOutcome::Unchanged { .. }),
                "{name}: {out:?}"
            );
            assert!(record(&out).folds.is_empty(), "{name}");
            assert!(method_notes(record(&out), &opts()).is_empty(), "{name}");
        }
        // A phi of two reads of the same static is plain too.
        let out = clean(p, &facts, "countPhi", "(I)I");
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        // What an evaluated operation computes from them folds, and the read goes with it.
        let out = clean(p, &facts, "nameLength", "()I");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(2)));
        assert_eq!(kinds(r).first(), Some(&FoldKind::JdkCall));
        assert!(!has_op(ir, |o| matches!(o, Op::StaticGet { .. })));
        let out = clean(p, &facts, "countPlusOne", "()I");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(42)));
        assert_eq!(kinds(r).first(), Some(&FoldKind::Constant));
        // A read whose computation may run during S's initialisation: refused, clinit-order.
        let name = method(p, "Ls/S;", "nameLength", "()I");
        let mut during = s_facts(p, &[name]);
        during.insert_static(field(p, "Ls/S;", "NAME"), s, WireValue::string("nm"));
        let out = clean(p, &during, "nameLength", "()I");
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        assert!(record(&out).refusals.contains_key("clinit-order"));
        // No fact: mutable.
        let out = clean(p, &EvalFacts::new(), "count", "()I");
        assert!(record(&out).refusals.contains_key("mutable"));
        // A table passed to a call is the array the callee reads from the static, not a
        // copy: `isTable(TABLE)` is 1.
        let out = clean(p, &facts, "tableArg", "()I");
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(1)));
    });
}

#[test]
fn an_instance_string_is_plain_and_what_is_computed_from_it_folds() {
    with_program(|p| {
        let mut facts = EvalFacts::new();
        facts.insert_instance_string(
            field(p, "Ls/T;", "tag"),
            "tagged".encode_utf16().collect::<Vec<_>>(),
        );
        // The read alone is a plain value (§6.2): it stays as written.
        let (_, out) = clean_with(
            p,
            &facts,
            &opts(),
            "Ls/S;",
            "field",
            "(Ls/T;)Ljava/lang/String;",
            10_000_000,
        );
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        // Its length folds; the read stays (it may throw).
        let (_, out) = clean_with(
            p,
            &facts,
            &opts(),
            "Ls/S;",
            "fieldLength",
            "(Ls/T;)I",
            10_000_000,
        );
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(6)));
        assert!(
            has_op(ir, |o| matches!(o, Op::InstanceGet { .. })),
            "the read may throw"
        );
    });
}

#[test]
fn builders_and_objects_the_method_builds_fold_by_replay() {
    with_program(|p| {
        let none = EvalFacts::new();
        let out = clean(p, &none, "builder", "()Ljava/lang/String;");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::string("ab")));
        assert!(kinds(r).contains(&FoldKind::Builder));
        assert!(
            !has_op(ir, |o| matches!(o, Op::NewInstance { .. })),
            "the dead builder goes"
        );
        assert_eq!(method_notes(r, &opts()).len(), 1);
        let out = clean(p, &none, "random", "()I");
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(130)));
        let out = clean(p, &none, "chars", "()Ljava/lang/String;");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::string("hi")));
        assert!(kinds(r).contains(&FoldKind::JdkCall));
        assert!(
            !has_op(ir, |o| matches!(
                o,
                Op::NewInstance { .. } | Op::NewArray { .. } | Op::Invoke { .. }
            )),
            "the string's construction and its array go: {}",
            dexrs_ir::print(ir, p.symbols())
        );
    });
}

#[test]
fn a_discarded_pure_call_goes() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "discarded", "()V");
        let (ir, r) = cleaned(&out);
        assert_eq!(invokes(ir), 0);
        assert_eq!(kinds(r), [FoldKind::Removal]);
    });
}

#[test]
fn a_method_out_of_fuel_keeps_its_ir_and_no_fold_record() {
    with_program(|p| {
        let (_, out) = clean_with(p, &EvalFacts::new(), &opts(), "Ls/S;", "helper", "()I", 5);
        match out {
            StageOutcome::Refused { reason, record } => {
                assert_eq!(reason, "budget");
                assert!(record.folds.is_empty());
                assert!(record.refusals.contains_key("budget"));
            }
            other => panic!("{other:?}"),
        }
    });
}

#[test]
fn the_report_counts_every_method_in_a_fixed_order() {
    with_program(|p| {
        let none = EvalFacts::new();
        let a = clean(p, &none, "helper", "()I");
        let b = clean(p, &none, "storing", "()I");
        let ma = method(p, "Ls/S;", "helper", "()I");
        let mb = method(p, "Ls/S;", "storing", "()I");
        let methods = [
            (
                ma,
                StageMethod {
                    outcome: MethodOutcome::Cleaned,
                    record: record(&a),
                },
            ),
            (
                mb,
                StageMethod {
                    outcome: MethodOutcome::Unchanged,
                    record: record(&b),
                },
            ),
        ];
        let report = stage_report(p, &none, &methods, &opts());
        let keys: Vec<&str> = report.members().iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            [
                "assumptions",
                "folds",
                "rewrites",
                "refusals",
                "outcomes",
                "facts",
                "would_fold",
                "methods"
            ]
        );
        let json = report.to_json().to_json();
        assert!(
            json.contains(r#""outcomes":{"cleaned":1,"unchanged":1}"#),
            "{json}"
        );
        assert!(json.contains(r#""helper-call":1"#), "{json}");
        assert!(json.contains(r#""refusals":{"store":1}"#), "{json}");
        assert!(json.contains(r#""method":"Ls/S;->helper()I""#), "{json}");
        assert!(
            !json.contains("storing"),
            "an unchanged method is not listed: {json}"
        );
        assert_eq!(report, stage_report(p, &none, &methods, &opts()));
    });
}

#[test]
fn a_call_in_a_loop_over_state_built_before_it_does_not_fold() {
    with_program(|p| {
        let none = EvalFacts::new();
        // next(st) advances st on every iteration: no fold, and the call stays.
        let out = clean(p, &none, "stateLoop", "(I)I");
        let r = record(&out);
        assert!(
            !kinds(r).contains(&FoldKind::HelperCall),
            "a loop-carried state folded: {out:?}"
        );
        if let StageOutcome::Cleaned { ir, .. } = &out {
            assert_eq!(invokes(ir), 1, "{}", dexrs_ir::print(ir, p.symbols()));
        }
        // A read-only member in the same loop: its earlier calls change nothing, it folds.
        let out = clean(p, &none, "hashLoop", "(I)I");
        let (_, r) = cleaned(&out);
        let fold = r
            .folds
            .iter()
            .find(|f| f.kind == FoldKind::JdkCall)
            .unwrap_or_else(|| panic!("{out:?}"));
        assert_eq!(fold.value, Some(WireValue::Int(32)));
        // A read in the loop keeps the contents known.
        let out = clean(p, &none, "readLoop", "(I)I");
        let (ir, _) = cleaned(&out);
        assert!(
            !has_op(ir, |o| matches!(o, Op::ArrayGet { .. })),
            "{}",
            dexrs_ir::print(ir, p.symbols())
        );
    });
}

#[test]
fn an_object_drawn_from_in_a_loop_is_not_replayed() {
    with_program(|p| {
        let none = EvalFacts::new();
        for (name, desc) in [("drawLoop", "(I)I"), ("rejectLoop", "()I")] {
            let out = clean(p, &none, name, desc);
            if let StageOutcome::Cleaned { ir, .. } = &out {
                assert_eq!(
                    returned(p, ir),
                    None,
                    "{name} folded the first draw: {}",
                    dexrs_ir::print(ir, p.symbols())
                );
                assert!(has_op(ir, |o| matches!(o, Op::Invoke { .. })));
            }
            assert!(
                !kinds(record(&out)).contains(&FoldKind::JdkCall),
                "{name}: {out:?}"
            );
        }
        // The straight-line draw still folds (`random`, 130).
        let out = clean(p, &none, "random", "()I");
        assert_eq!(returned(p, cleaned(&out).0), Some(WireValue::Int(130)));
    });
}

#[test]
fn a_phi_of_a_handler_entry_without_code_is_not_folded_there() {
    with_program(|p| {
        // clean_with checks that the cleaned IR, if any, passes verify_with (invariant 7).
        let out = clean(p, &EvalFacts::new(), "phiInHandler", "(I)I");
        assert!(
            record(&out).refusals.contains_key("unrepresentable"),
            "{out:?}"
        );
    });
}

#[test]
fn a_builder_whose_discarded_observer_may_throw_stays() {
    with_program(|p| {
        let none = EvalFacts::new();
        let out = clean(p, &none, "builderThrows", "()Ljava/lang/String;");
        if let StageOutcome::Cleaned { ir, .. } = &out {
            assert!(
                has_op(ir, |o| matches!(o, Op::NewInstance { .. })),
                "{}",
                dexrs_ir::print(ir, p.symbols())
            );
            let s = p.symbols();
            let char_at = ir.insts.iter().any(|i| match i.op {
                Op::Invoke { target, .. } => {
                    target
                        .method()
                        .and_then(|m| s.get_method(m))
                        .and_then(|m| s.get_string(m.name))
                        == Some("charAt")
                }
                _ => false,
            });
            assert!(char_at, "charAt(5) throws in the original");
        }
        // A discarded length() cannot throw: that builder goes.
        let out = clean(p, &none, "builderLength", "()Ljava/lang/String;");
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::string("ab")));
        assert!(!has_op(ir, |o| matches!(o, Op::NewInstance { .. })));
    });
}

#[test]
fn a_call_declared_to_return_object_folds_with_fold_object_invokes() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "objectCall", "()Ljava/lang/String;");
        let (ir, r) = cleaned(&out);
        let fold = r
            .folds
            .iter()
            .find(|f| f.kind == FoldKind::HelperCall)
            .unwrap();
        assert_eq!(fold.value, Some(WireValue::string("hello")));
        assert_eq!(invokes(ir), 0, "{}", dexrs_ir::print(ir, p.symbols()));
        let off = DeobfOptions {
            fold_object_invokes: false,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &off,
            "Ls/S;",
            "objectCall",
            "()Ljava/lang/String;",
            10_000_000,
        );
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        assert!(record(&out).refusals.contains_key("unrepresentable"));
    });
}

#[test]
fn a_switch_folded_to_its_default_records_its_key() {
    with_program(|p| {
        let out = clean(p, &EvalFacts::new(), "switchDefault", "()I");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(9)));
        let branch = r.folds.iter().find(|f| f.kind == FoldKind::Branch).unwrap();
        assert_eq!(branch.value, Some(WireValue::Int(3)));
    });
}

#[test]
fn removals_count_the_framework_assumption_unless_a_kept_access_guarantees_it() {
    with_program(|p| {
        let none = EvalFacts::new();
        let assumed = |out: &StageOutcome| {
            record(out)
                .refusals
                .get(FRAMEWORK_INIT_KEY)
                .copied()
                .unwrap_or(0)
        };
        // Both reads go; the second's dominating access goes too.
        let out = clean(p, &none, "charsets", "()I");
        let (ir, _) = cleaned(&out);
        assert!(!has_op(ir, |o| matches!(o, Op::StaticGet { .. })));
        assert_eq!(assumed(&out), 2, "{out:?}");
        // The first read stays and guarantees the initialisation the second skips.
        let out = clean(p, &none, "charsetKept", "()Ljava/nio/charset/Charset;");
        let (ir, _) = cleaned(&out);
        assert_eq!(
            ir.insts
                .iter()
                .filter(|i| matches!(i.op, Op::StaticGet { .. }))
                .count(),
            1
        );
        assert_eq!(assumed(&out), 0, "{out:?}");
        // A folded `new String(..)` removes its new-instance, which initialises String.
        let out = clean(p, &none, "chars", "()Ljava/lang/String;");
        assert_eq!(assumed(&out), 1, "{out:?}");
    });
}

#[test]
fn reads_of_a_large_table_cost_no_copy_and_replays_charge_its_elements() {
    with_program(|p| {
        const N: usize = 1_000_000;
        let mut facts = s_facts(p, &[]);
        facts.insert_static(
            field(p, "Ls/S;", "TABLE"),
            ty(p, "Ls/S;"),
            WireValue::Array(WireArray::Int(vec![1; N])),
        );
        let n = N as u64;
        // Lengths: every site reads the facts' array; the stage's work does not grow with
        // the table.
        let (out, used) = clean_used(p, &facts, "Ls/G;", "tableLengths", "()I", 50_000_000);
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int((SITES * N) as i32)));
        assert!(
            used < n,
            "{SITES} reads of a {N}-element table used {used} fuel"
        );
        // Discarded table arguments: no root call, no replay, no work.
        let (out, used) = clean_used(p, &facts, "Ls/G;", "tableHashes", "()V", 50_000_000);
        assert!(!matches!(out, StageOutcome::Refused { .. }), "{out:?}");
        assert!(used < n, "{SITES} discarded calls used {used} fuel");
        // Replayed table arguments: each replay imports the table and is charged for it.
        let (out, used) = clean_used(p, &facts, "Ls/G;", "tableArgs", "()I", 50_000_000);
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(REPLAYS as i32)));
        assert!(
            used >= REPLAYS as u64 * n,
            "{REPLAYS} replays used {used} fuel"
        );
        // A budget the replays do not fit in: they share at most half of it, those past the
        // share are refused (`size`), and the method still completes.
        let (out, used) = clean_used(p, &facts, "Ls/G;", "tableArgs", "()I", REPLAYS as u64 * n);
        assert!(!matches!(out, StageOutcome::Refused { .. }), "{out:?}");
        assert!(record(&out).refusals.contains_key("size"), "{out:?}");
        assert!(used <= REPLAYS as u64 * n);
    });
}

#[test]
fn a_wide_switch_of_initialising_reads_stays_within_the_budget() {
    with_program(|p| {
        // No read may go (C is not init-pure and no read dominates another). With one
        // dominance test per pair of reads the sweep needed WIDE_CASES² units and was
        // refused for the budget.
        let (out, used) = clean_used(p, &EvalFacts::new(), "Ls/G;", "wide", "(I)V", 50_000_000);
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        let n = WIDE_CASES as u64;
        assert!(used < 100 * n, "{WIDE_CASES} cases used {used} fuel");
        // The fuel is charged as the sweep goes: a budget that covers the knowledge pass but
        // not the sweep refuses.
        let (out, _) = clean_used(p, &EvalFacts::new(), "Ls/G;", "wide", "(I)V", 4 * n);
        assert!(
            matches!(
                out,
                StageOutcome::Refused {
                    reason: "budget",
                    ..
                }
            ),
            "{out:?}"
        );
    });
}

#[test]
fn fuel_just_above_the_first_charge_refuses_and_keeps_the_ir() {
    with_program(|p| {
        let m = method(p, "Ls/S;", "helper", "()I");
        let ir = dexrs_lift::lift_method(p, m, &mut Fuel::new(5_000_000)).unwrap();
        let first = (ir.insts.len() + ir.blocks.len()) as u64;
        // clean_with checks that the input IR is unchanged.
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &opts(),
            "Ls/S;",
            "helper",
            "()I",
            first + 1,
        );
        match out {
            StageOutcome::Refused { reason, record } => {
                assert_eq!(reason, "budget");
                assert!(record.folds.is_empty());
            }
            other => panic!("{other:?}"),
        }
    });
}

#[test]
fn dominance_spans_agree_with_normal_completion_dominance() {
    with_program(|p| {
        let s = p.symbols();
        let mut checked = 0usize;
        for class in ["Ls/S;", "Ls/T;", "Ls/C;"] {
            let cd = p.class(ty(p, class)).unwrap();
            for md in &cd.methods {
                let Ok(ir) = dexrs_lift::lift_method(p, md.id, &mut Fuel::new(5_000_000)) else {
                    continue;
                };
                let flow = Flow::new(&ir);
                let n = ir.blocks.len() as u32;
                for a in (0..n).map(BlockId) {
                    for b in (0..n).map(BlockId) {
                        let by_span = flow
                            .completion_span(a)
                            .zip(flow.start_order(b))
                            .is_some_and(|((first, last), q)| first <= q && q <= last);
                        assert_eq!(
                            by_span,
                            flow.block_dominates_normally(a, b),
                            "{class} {:?}: {a:?} over {b:?}",
                            s.get_method(md.id).and_then(|m| s.get_string(m.name))
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 100);
    });
}

#[test]
fn ranked_reachability_agrees_with_a_search_of_every_block() {
    with_program(|p| {
        let mut checked = 0usize;
        for class in ["Ls/S;", "Ls/T;", "Ls/C;", "Ls/K;"] {
            let cd = p.class(ty(p, class)).unwrap();
            for md in &cd.methods {
                let Ok(ir) = dexrs_lift::lift_method(p, md.id, &mut Fuel::new(5_000_000)) else {
                    continue;
                };
                let flow = Flow::new(&ir);
                let n = ir.blocks.len();
                for a in (0..n as u32).map(BlockId) {
                    // Every block reachable from `a` by at least one edge.
                    let mut seen = vec![false; n];
                    let mut stack: Vec<BlockId> =
                        ir.blocks[a.index()].succs.iter().map(|s| s.block).collect();
                    while let Some(b) = stack.pop() {
                        if !std::mem::replace(&mut seen[b.index()], true) {
                            stack.extend(ir.blocks[b.index()].succs.iter().map(|s| s.block));
                        }
                    }
                    for b in (0..n as u32).map(BlockId) {
                        assert_eq!(
                            flow.reaches_any(a, &[b]).0,
                            seen[b.index()],
                            "{class}: {a:?} to {b:?}"
                        );
                        checked += 1;
                    }
                    let all: Vec<BlockId> = (0..n as u32).map(BlockId).collect();
                    assert_eq!(flow.reaches_any(a, &all).0, seen.iter().any(|&x| x));
                }
            }
        }
        assert!(checked > 100);
    });
}

/// The outcome's kind, for messages.
fn outcome_kind(out: &StageOutcome) -> &'static str {
    match out {
        StageOutcome::Cleaned { .. } => "cleaned",
        StageOutcome::Unchanged { .. } => "unchanged",
        StageOutcome::Refused { reason, .. } => reason,
        StageOutcome::Fatal(_) => "fatal",
    }
}

#[test]
fn reflective_sites_and_array_arguments_cost_a_bounded_amount_each() {
    with_program(|p| {
        // Each site's de-indirection, lookups and `used after` tests looked at the whole
        // method (its block, or every block), so the cost per site grew with the number of
        // sites and a method of 1,000 was refused for the budget at `Budgets::deobf` (50 M).
        // Now each costs its own distance: the cost per site is bounded and does not grow.
        let [small, large] = REFLECTIVE;
        // Measured (one block and many alike): 273 and 278 units per site with 250 or 1,000
        // reflective sites, all of which go; 79 per lookup. Before, 14,017 and 55,267 per site
        // in one block, 7,549 and 29,299 in many, 3,600 and 14,100 per lookup.
        for (family, desc, bound) in [
            ("reflOne", "()V", 1_000u64),
            ("reflBlocks", "(I)V", 1_000),
            ("lookups", "()V", 400),
        ] {
            let mut per_site = Vec::new();
            for k in REFLECTIVE {
                let name = format!("{family}{k}");
                let (out, used) =
                    clean_used(p, &EvalFacts::new(), "Ls/G;", &name, desc, 50_000_000);
                assert!(
                    matches!(
                        out,
                        StageOutcome::Cleaned { .. } | StageOutcome::Unchanged { .. }
                    ),
                    "{name}: {} {:?}",
                    outcome_kind(&out),
                    record(&out).refusals
                );
                assert!(
                    !record(&out).refusals.contains_key("budget-share"),
                    "{name}: {:?}",
                    record(&out).refusals
                );
                let each = used / k as u64;
                assert!(each < bound, "{name}: {used} fuel, {each} per site");
                // Every reflective site was decided and cleaned, none left for the budget.
                if let StageOutcome::Cleaned { ir, .. } = &out {
                    assert!(!reflective(p, ir), "{name}");
                }
                if family != "lookups" {
                    assert!(matches!(out, StageOutcome::Cleaned { .. }), "{name}");
                }
                per_site.push(each);
            }
            assert!(
                per_site[1] < 2 * per_site[0],
                "{family}: {} per site at {small} sites, {} at {large}",
                per_site[0],
                per_site[1]
            );
        }
        // Each phase alone (measured: 156 units per site, and 112): de-indirection without the
        // sweeps over one block, every site made direct; and the knowledge pass and sweeps
        // without de-indirection over a block per site, whose `used after` test of each array
        // argument searched every block (before, about 4,200 units per site at 1,000 sites).
        for (label, family, desc, o, directs) in [
            (
                "no cleanup",
                "reflOne",
                "()V",
                DeobfOptions {
                    cleanup: false,
                    cleanup_orphan_arrays: false,
                    ..opts()
                },
                true,
            ),
            (
                "no de-indirection",
                "reflBlocks",
                "(I)V",
                DeobfOptions {
                    deindirect_reflection: false,
                    ..opts()
                },
                false,
            ),
        ] {
            let mut per_site = Vec::new();
            for k in REFLECTIVE {
                let name = format!("{family}{k}");
                let (out, used) =
                    clean_used_with(p, &EvalFacts::new(), &o, "Ls/G;", &name, desc, 50_000_000);
                assert!(
                    !matches!(out, StageOutcome::Refused { .. }),
                    "{label} {name}: {out:?}"
                );
                let made = kinds(record(&out))
                    .iter()
                    .filter(|k| **k == FoldKind::DeIndirection)
                    .count();
                assert_eq!(made, if directs { k } else { 0 }, "{label} {name}");
                let each = used / k as u64;
                assert!(each < 500, "{label} {name}: {used} fuel, {each} per site");
                per_site.push(each);
            }
            assert!(
                per_site[1] < 2 * per_site[0],
                "{label} {family}: {} per site at {small} sites, {} at {large}",
                per_site[0],
                per_site[1]
            );
        }
    });
}

#[test]
fn a_phase_refused_for_its_share_with_fuel_left_counts_budget_share() {
    with_program(|p| {
        // `bigLength` calls `bigString`, whose result exports BIG units: a share that holds
        // fewer is refused by the evaluator without being emptied. That refusal is the
        // phase's, not the method's: the stage goes on and counts `budget-share`, and only a
        // method whose own fuel ran out is refused for the budget.
        let mut share = 0;
        let mut completed = 0;
        for budget in (20..=2 * BIG as u64).step_by(20) {
            let (out, used) = clean_used(p, &EvalFacts::new(), "Ls/G;", "bigLength", "()I", budget);
            if let StageOutcome::Refused { reason, .. } = &out {
                assert_eq!(*reason, "budget", "{budget}: {out:?}");
                assert_eq!(used, budget, "{budget}: refused with fuel left: {out:?}");
            } else {
                completed += 1;
                if record(&out).refusals.contains_key("budget-share") {
                    share += 1;
                }
            }
        }
        assert!(share > 0, "no budget gave budget-share");
        assert!(completed > 0);
        // With enough fuel the length folds.
        let (out, _) = clean_used(
            p,
            &EvalFacts::new(),
            "Ls/G;",
            "bigLength",
            "()I",
            50_000_000,
        );
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::Int(BIG as i32)));
    });
}

// ---- De-indirection (docs/DEOBF.md §8.2), the valueOf/xxxValue collapse and the
// reflective-scaffolding sweep (§7.3), over the Java fixtures of tests/data/stage/java.

/// Whether row `id` of DEOBF §3.6 holds at `min-sdk` 21 (the reflect unit records P11, P12,
/// P16 and P17 in `platform::ROWS`; a row not recorded takes its fallback).
fn row(id: &str) -> bool {
    dexrs_deobf::platform::ROWS
        .iter()
        .any(|r| r.id == id && r.confirmed && u32::from(r.from_api) <= 21)
}

/// Cleans `r.R.name desc` (or another class of the Java fixtures) under empty facts.
fn clean_r(p: &Program<'_>, class: &str, name: &str, desc: &str) -> StageOutcome {
    clean_with(p, &EvalFacts::new(), &opts(), class, name, desc, 50_000_000).1
}

/// The methods (`class.name`) the IR calls directly.
fn calls(p: &Program<'_>, ir: &MethodIr) -> Vec<String> {
    let s = p.symbols();
    ir.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|&i| match ir.inst(i)?.op {
            Op::Invoke { target, .. } => Some(match target {
                dexrs_ir::InvokeTarget::Method(m) => {
                    let sym = s.get_method(m)?;
                    format!(
                        "{}.{}",
                        s.type_desc(sym.class),
                        s.get_string(sym.name).unwrap_or("")
                    )
                }
                dexrs_ir::InvokeTarget::Extern(x) => {
                    let e = ir.extern_method(x)?;
                    format!("{}.{}", s.type_desc(e.class), e.name)
                }
                _ => return None,
            }),
            _ => None,
        })
        .collect()
}

/// Whether the IR still calls `Method.invoke`.
fn reflective(p: &Program<'_>, ir: &MethodIr) -> bool {
    calls(p, ir)
        .iter()
        .any(|c| c == "Ljava/lang/reflect/Method;.invoke")
}

/// Asserts `out` made its reflective call direct, calling `target` (`class.name`), with a
/// de-indirection record and no `Method.invoke` left; returns the cleaned IR.
fn made_direct<'o>(p: &Program<'_>, out: &'o StageOutcome, target: &str) -> &'o MethodIr {
    let (ir, r) = cleaned(out);
    assert!(
        !reflective(p, ir),
        "{target}: {}",
        dexrs_ir::print(ir, p.symbols())
    );
    assert!(
        calls(p, ir).iter().any(|c| c == target),
        "{target}: {:?}",
        calls(p, ir)
    );
    assert!(kinds(r).contains(&FoldKind::DeIndirection), "{r:?}");
    ir
}

/// Asserts `out` left the reflective call as it was, counting `reason`.
fn stays(p: &Program<'_>, out: &StageOutcome, reason: &str) {
    if let StageOutcome::Cleaned { ir, .. } = out {
        assert!(
            reflective(p, ir),
            "{reason}: {}",
            dexrs_ir::print(ir, p.symbols())
        );
    }
    assert!(
        record(out).refusals.contains_key(reason),
        "expected {reason}: {:?}",
        record(out).refusals
    );
}

#[test]
fn a_reflective_call_the_evaluator_completes_folds_or_is_made_direct() {
    with_java(|p| {
        // §8.1: with P11 and P17 confirmed the evaluator runs `m.invoke(null, 2, 3)` through
        // the resolved handle; its `intValue()` folds (a reflective chain), and the call, its
        // lookup on the class literal (§7.3), the argument array and its boxes all go.
        let out = clean_r(p, "Lr/R;", "constArgs", "()I");
        let (ir, r) = cleaned(&out);
        if row("P11") && row("P17") {
            assert_eq!(
                returned(p, ir),
                Some(WireValue::Int(5)),
                "{}",
                dexrs_ir::print(ir, p.symbols())
            );
            assert!(calls(p, ir).is_empty(), "{:?}", calls(p, ir));
            assert!(kinds(r).contains(&FoldKind::ReflectiveChain), "{r:?}");
        } else {
            // §8.2 (6), first case: the evaluator runs `add(2, 3)` to normal completion; the
            // re-boxing and its `intValue()` collapse to `return add(2, 3)`.
            let ir = made_direct(p, &out, "Lr/R;.add");
            assert_eq!(
                calls(p, ir),
                ["Lr/R;.add"],
                "{}",
                dexrs_ir::print(ir, p.symbols())
            );
        }
        // Read as an `Object`, the result is a box, which does not fold (§6.3): the call is
        // made direct, by the first case of §8.2 (6), and its primitive result boxed back.
        let out = clean_r(p, "Lr/R;", "asObject", "()Ljava/lang/Object;");
        let ir = made_direct(p, &out, "Lr/R;.add");
        assert_eq!(
            calls(p, ir),
            ["Lr/R;.add", "Ljava/lang/Integer;.valueOf"],
            "{}",
            dexrs_ir::print(ir, p.symbols())
        );
        assert!(!has_op(ir, |o| matches!(o, Op::NewArray { .. })));
        // Off, nothing is made direct.
        let off = DeobfOptions {
            deindirect_reflection: false,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &off,
            "Lr/R;",
            "asObject",
            "()Ljava/lang/Object;",
            50_000_000,
        );
        if let StageOutcome::Cleaned { ir, .. } = &out {
            assert!(reflective(p, ir));
        }
    });
}

#[test]
fn a_call_whose_handler_only_unwraps_the_cause_goes_direct_and_loses_its_edge() {
    with_java(|p| {
        // §8.2 (6), second case: rests on P17 (its fallback uses only the first case).
        for (name, desc) in [
            ("iteHandler", "(I)I"),
            ("reference", "(Ljava/lang/String;)Ljava/lang/String;"),
            ("voidTarget", "(I)V"),
            ("nested", "(I)I"),
            ("handleByReflection", "(I)I"),
            ("peeled", "(I)I"),
        ] {
            let out = clean_r(p, "Lr/R;", name, desc);
            if row("P17") {
                let target = if name == "reference" {
                    "Lr/R;.echo"
                } else if name == "voidTarget" {
                    "Lr/R;.sink"
                } else {
                    "Lr/R;.add"
                };
                let ir = made_direct(p, &out, target);
                // The handler that only unwrapped is gone with its edges, unless other code of
                // its try range stays (`reference` concatenates).
                assert!(
                    name == "reference" || !has_op(ir, |o| matches!(o, Op::Exception { .. })),
                    "{name}: {}",
                    dexrs_ir::print(ir, p.symbols())
                );
            } else {
                stays(p, &out, "deindirect-throws");
            }
        }
        // Neither case: nothing unwraps, a handler catches what the target throws, a handler
        // does more than rethrow, one unwrapping handler for two reflective layers.
        for (name, desc) in [
            ("noHandler", "(I)I"),
            ("broadHandler", "(I)I"),
            ("loggingHandler", "(I)I"),
            ("peeledOnce", "(I)I"),
        ] {
            let out = clean_r(p, "Lr/R;", name, desc);
            stays(p, &out, "deindirect-throws");
        }
    });
}

#[test]
fn a_handle_that_does_not_resolve_stays() {
    with_java(|p| {
        // §8.2 (1): no such method; a name the stage does not know.
        let out = clean_r(p, "Lr/R;", "unresolved", "(I)I");
        stays(p, &out, "deindirect-unresolved");
        let out = clean_r(p, "Lr/R;", "computedName", "(Ljava/lang/String;)I");
        stays(p, &out, "deindirect-unresolved");
    });
}

#[test]
fn a_private_target_goes_direct_only_from_its_own_class() {
    with_java(|p| {
        // §8.2 (2): `setAccessible(true)` does not make the direct call legal Java.
        let out = clean_r(p, "Lr/Other;", "otherSecret", "(I)I");
        stays(p, &out, "deindirect-access");
        let out = clean_r(p, "Lr/R;", "ownSecret", "(I)I");
        if row("P17") {
            let ir = made_direct(p, &out, "Lr/R;.secret");
            // The lookup goes with its `setAccessible` only when P11 holds (§7.3).
            let lookups = calls(p, ir)
                .iter()
                .filter(|c| c.as_str() == "Ljava/lang/Class;.getDeclaredMethod")
                .count();
            assert_eq!(lookups, usize::from(!row("P11")));
        } else {
            stays(p, &out, "deindirect-throws");
        }
        // A public target from another class.
        let out = clean_r(p, "Lr/Other;", "otherAdd", "(I)I");
        if row("P17") {
            made_direct(p, &out, "Lr/R;.add");
        } else {
            stays(p, &out, "deindirect-throws");
        }
    });
}

#[test]
fn the_receiver_must_be_of_the_targets_class_and_non_null_unless_p12_holds() {
    with_java(|p| {
        // §8.2 (3): an `Object` receiver would need a cast.
        let out = clean_r(p, "Lr/R;", "instObject", "(Ljava/lang/Object;I)I");
        stays(p, &out, "deindirect-receiver");
        // A receiver of the class: non-null proven (`new R()`), or by P12.
        let out = clean_r(p, "Lr/R;", "instNew", "(I)I");
        if row("P17") {
            made_direct(p, &out, "Lr/R;.inst");
        } else {
            stays(p, &out, "deindirect-throws");
        }
        let out = clean_r(p, "Lr/R;", "instRecv", "(Lr/R;I)I");
        if !row("P12") {
            stays(p, &out, "deindirect-receiver");
        } else if row("P17") {
            let ir = made_direct(p, &out, "Lr/R;.inst");
            // §8.2 (5): the kind from the declaration.
            assert!(has_op(ir, |o| matches!(
                o,
                Op::Invoke {
                    kind: dexrs_model::InvokeKind::Virtual,
                    target: dexrs_ir::InvokeTarget::Method(_),
                    ..
                }
            )));
        }
        // A framework target on a receiver proven non-null, by the no-throw list (§8.2 (6),
        // first case: `setLength(0)`), when the API-level table covers it or P16 holds.
        let out = clean_r(p, "Lr/R;", "clearLocal", "()Ljava/lang/String;");
        let ir = made_direct(p, &out, "Ljava/lang/StringBuilder;.setLength");
        // The lookup of a framework member that §3.1's table lists at or below `min-sdk` goes
        // when §3.6 P19 holds (plugin run P4c): it throws nothing on any release in range.
        assert_eq!(
            calls(p, ir)
                .iter()
                .any(|c| c == "Ljava/lang/Class;.getMethod"),
            !row("P19")
        );
        let out = clean_r(p, "Lr/R;", "clearVia", "(Ljava/lang/StringBuilder;)V");
        if row("P12") {
            made_direct(p, &out, "Ljava/lang/StringBuilder;.setLength");
        } else {
            stays(p, &out, "deindirect-receiver");
        }
    });
}

#[test]
fn the_arguments_must_convert_as_method_invoke_converts_them() {
    with_java(|p| {
        // §8.2 (4): `null` for a primitive; an `Object` for a `String`; a missing argument; an
        // array a loop passes again, or a call may write first; a box not proven non-null.
        for (name, desc) in [
            ("nullPrimitive", "()I"),
            ("wrongReference", "(Ljava/lang/Object;)Ljava/lang/String;"),
            ("arity", "(I)I"),
            ("inLoop", "(I)I"),
            ("escaping", "(I)I"),
            ("boxArg", "(Ljava/lang/Integer;)I"),
        ] {
            let out = clean_r(p, "Lr/R;", name, desc);
            stays(p, &out, "deindirect-args");
        }
        // An `Integer` for a `long` parameter: only by widening, which P17 confirms.
        let out = clean_r(p, "Lr/R;", "widened", "(I)J");
        if row("P17") {
            let ir = made_direct(p, &out, "Lr/R;.widen");
            assert!(has_op(ir, |o| matches!(
                o,
                Op::Unary {
                    op: dexrs_ir::UnOp::IntToLong,
                    ..
                }
            )));
        } else {
            stays(p, &out, "deindirect-args");
        }
    });
}

#[test]
fn an_interface_target_is_called_through_the_interface() {
    with_java(|p| {
        // §8.2 (5) for a framework interface method, which the program names only through a
        // reflection string: an `Extern` call (§2.1).
        let out = clean_r(p, "Lr/R;", "viaInterface", "(Ljava/lang/Runnable;)I");
        if row("P17") && row("P12") && row("P16") {
            let ir = made_direct(p, &out, "Ljava/lang/Runnable;.run");
            assert!(has_op(ir, |o| matches!(
                o,
                Op::Invoke {
                    kind: dexrs_model::InvokeKind::Interface,
                    target: dexrs_ir::InvokeTarget::Extern(_),
                    ..
                }
            )));
        } else if let StageOutcome::Cleaned { ir, .. } = &out {
            assert!(reflective(p, ir));
        }
    });
}

#[test]
fn a_box_and_its_unboxing_collapse() {
    with_java(|p| {
        // `Integer.valueOf(Integer.parseInt(s)).intValue()` is `Integer.parseInt(s)`.
        let out = clean_r(p, "Lr/R;", "unbox", "(Ljava/lang/String;)I");
        let (ir, r) = cleaned(&out);
        assert_eq!(calls(p, ir), ["Ljava/lang/Integer;.parseInt"]);
        assert!(kinds(r).contains(&FoldKind::DeIndirection));
        // Another primitive's member is a conversion, not collapsed.
        let out = clean_r(p, "Lr/R;", "unboxOther", "(I)J");
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        // Off with `deindirect-reflection`.
        let off = DeobfOptions {
            deindirect_reflection: false,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &off,
            "Lr/R;",
            "unbox",
            "(Ljava/lang/String;)I",
            50_000_000,
        );
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
    });
}

#[test]
fn reflective_scaffolding_goes_when_it_resolves_to_a_program_member() {
    with_java(|p| {
        // §7.3: a class-literal lookup of a program member read by nothing goes; read by
        // `setAccessible` only, it goes with it when P11 holds.
        let out = clean_r(p, "Lr/R;", "scaffold", "()V");
        let (ir, _) = cleaned(&out);
        let left = calls(p, ir);
        assert!(
            !left.iter().any(|c| c == "Ljava/lang/Class;.getMethod"),
            "{left:?}"
        );
        assert_eq!(
            left.iter()
                .any(|c| c == "Ljava/lang/Class;.getDeclaredMethod"),
            !row("P11"),
            "{left:?}"
        );
        // A framework member's lookup goes too when §3.6 P19 holds and §3.1's table lists the
        // member and its class at or below `min-sdk`: it then throws nothing on any release in
        // range (plugin run P4c). Below P19's level it stays: there it may throw.
        let out = clean_r(p, "Lr/R;", "frameworkScaffold", "()V");
        if row("P19") {
            let (ir, _) = cleaned(&out);
            assert!(calls(p, ir).is_empty(), "{:?}", calls(p, ir));
        } else {
            assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        }
        let before_p19 = DeobfOptions {
            min_sdk: 8,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &before_p19,
            "Lr/R;",
            "frameworkScaffold",
            "()V",
            50_000_000,
        );
        assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        // `Class.forName` of a framework class goes (its initialisation rests on §4.1's
        // assumption); of a program class only when §7.1 (c) guarantees its initialisation
        // at the call (rewrite 1 of plugin run P5): here the calling method's own class `R`.
        // tests/stage5.rs holds the negative (a class nothing initialises).
        let out = clean_r(p, "Lr/R;", "forNames", "()V");
        let (ir, r) = cleaned(&out);
        assert!(calls(p, ir).is_empty(), "{:?}", calls(p, ir));
        assert!(r.refusals.contains_key(FRAMEWORK_INIT_KEY), "{r:?}");
        assert_eq!(r.refusals.get(FORNAME_KEY).copied(), Some(1), "{r:?}");
        // Off with `cleanup-reflection` (or without `deindirect-reflection`), nothing goes.
        for off in [
            DeobfOptions {
                cleanup_reflection: false,
                ..opts()
            },
            DeobfOptions {
                deindirect_reflection: false,
                ..opts()
            },
        ] {
            let (_, out) = clean_with(
                p,
                &EvalFacts::new(),
                &off,
                "Lr/R;",
                "scaffold",
                "()V",
                50_000_000,
            );
            assert!(matches!(out, StageOutcome::Unchanged { .. }), "{out:?}");
        }
    });
}

#[test]
fn every_fixture_method_cleans_purely_and_verifies() {
    with_java(|p| {
        // Every method of the Java fixtures: clean_with checks purity and verify_with.
        let s = p.symbols();
        for cd in p.classes() {
            for md in &cd.methods {
                if md.code.is_none() {
                    continue;
                }
                let Some(sym) = s.get_method(md.id) else {
                    continue;
                };
                let class = s.type_desc(sym.class).to_owned();
                let name = s.get_string(sym.name).unwrap_or("").to_owned();
                let desc = s.proto_descriptor(sym.proto);
                let out = clean_r(p, &class, &name, &desc);
                assert!(
                    !matches!(out, StageOutcome::Refused { .. }),
                    "{class}.{name}{desc}: {out:?}"
                );
            }
        }
    });
}

/// The code units of the `sget`s and `aget`s of `ir`, in order.
fn reads_at(ir: &MethodIr) -> (Vec<dexrs_model::CodeUnit>, Vec<dexrs_model::CodeUnit>) {
    let (mut sgets, mut agets) = (Vec::new(), Vec::new());
    for b in ir.block_ids() {
        for (_, i) in ir.insts_of(b) {
            match i.op {
                Op::StaticGet { .. } => sgets.push(i.at),
                Op::ArrayGet { .. } => agets.push(i.at),
                _ => {}
            }
        }
    }
    (sgets, agets)
}

/// The values the cleaned `<clinit>` of `s.K` stores, by field name, when constants.
fn stored(p: &Program<'_>, ir: &MethodIr) -> std::collections::BTreeMap<String, i64> {
    let s = p.symbols();
    let mut out = std::collections::BTreeMap::new();
    for b in ir.block_ids() {
        for (_, i) in ir.insts_of(b) {
            if let Op::StaticPut { field, value, .. } = i.op {
                let name = s
                    .get_field(field)
                    .and_then(|f| s.get_string(f.name))
                    .unwrap_or("")
                    .to_owned();
                let def = ir.value(value).and_then(|v| v.def.inst());
                if let Some(Op::Const { value: c, .. }) = def.and_then(|d| ir.inst(d)).map(|x| x.op)
                {
                    match c {
                        ConstValue::I32(x) => {
                            out.insert(name, i64::from(x));
                        }
                        ConstValue::I64(x) => {
                            out.insert(name, x);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

#[test]
fn reads_of_its_own_statics_in_clinit_fold_from_the_simulation() {
    with_program(|p| {
        let clinit = method(p, "Ls/K;", "<clinit>", "()V");
        let ir = dexrs_lift::lift_method(p, clinit, &mut Fuel::new(5_000_000)).unwrap();
        let (sgets, agets) = reads_at(&ir);
        assert_eq!((sgets.len(), agets.len()), (3, 2));
        let table = WireValue::Array(WireArray::Long(vec![0x10, 0x20, 0x30, 0x40]));
        // Without the facts' reads nothing folds: the class's own statics have no recorded
        // value inside its initialisation.
        let out = clean_with(
            p,
            &EvalFacts::new(),
            &opts(),
            "Ls/K;",
            "<clinit>",
            "()V",
            10_000_000,
        )
        .1;
        if let StageOutcome::Cleaned { ir, .. } = &out {
            assert!(
                stored(p, ir).is_empty(),
                "{}",
                dexrs_ir::print(ir, p.symbols())
            );
        }
        // With them: the element read right after the table's read folds from the array as it
        // was there (0x30 ^ 0x55 = 101); the scalar plus one folds (102); the element read
        // after a store folds only from its own recorded value.
        let mut facts = EvalFacts::new();
        facts.insert_clinit_read(clinit, sgets[0], table.clone(), Some(TrustRule::Writes));
        facts.insert_clinit_read(clinit, sgets[1], WireValue::Int(101), None);
        facts.insert_clinit_read(clinit, sgets[2], table.clone(), None);
        let out = clean_with(p, &facts, &opts(), "Ls/K;", "<clinit>", "()V", 10_000_000).1;
        let (cir, r) = cleaned(&out);
        let got = stored(p, cir);
        assert_eq!(
            got.get("c"),
            Some(&101),
            "{}",
            dexrs_ir::print(cir, p.symbols())
        );
        assert_eq!(got.get("d"), Some(&102));
        assert_eq!(got.get("e"), None, "a store came between the reads");
        // The table read alone is a plain value (§6.2): it is no fold record's.
        assert!(
            r.folds
                .iter()
                .filter(|f| f.kind != FoldKind::Removal)
                .all(|f| f.at != sgets[0] && f.at != sgets[1]),
            "{r:?}"
        );
        // The read admitted only because of `trust-statics` rule (a) is counted.
        assert_eq!(r.refusals.get(TRUST_READ_KEYS[0]), Some(&1), "{r:?}");
        facts.insert_clinit_read(clinit, agets[1], WireValue::Long(0x20), None);
        let out = clean_with(p, &facts, &opts(), "Ls/K;", "<clinit>", "()V", 10_000_000).1;
        let (cir, _) = cleaned(&out);
        assert_eq!(stored(p, cir).get("e"), Some(&0x23));
        // The facts may record an element read without the read of the static that holds the
        // array (a later instruction of the prefix writes an array): the element folds.
        let mut only = EvalFacts::new();
        only.insert_clinit_read(clinit, agets[1], WireValue::Long(0x20), None);
        let alone = clean_with(p, &only, &opts(), "Ls/K;", "<clinit>", "()V", 10_000_000).1;
        let (cir, r) = cleaned(&alone);
        assert_eq!(stored(p, cir).get("e"), Some(&0x23));
        // A read in the class's own `<clinit>` the facts did not record is no refusal.
        assert!(!r.refusals.contains_key("clinit-order"), "{r:?}");
        // The report states the fifth assumption and counts the read under rule (a).
        let m = method(p, "Ls/K;", "<clinit>", "()V");
        let rep = stage_report(
            p,
            &facts,
            &[(
                m,
                StageMethod {
                    outcome: MethodOutcome::Cleaned,
                    record: record(&out),
                },
            )],
            &opts(),
        )
        .to_json();
        let trust = rep
            .get("assumptions")
            .and_then(|a| a.get("trust_statics"))
            .unwrap();
        assert_eq!(
            trust
                .get("reads")
                .and_then(|r| r.get(TrustRule::Writes.name()))
                .and_then(dexrs_plugin::json::JsonValue::as_u64),
            Some(1),
            "{}",
            trust.to_json()
        );
        let stated = rep
            .get("assumptions")
            .and_then(|a| a.get("stated"))
            .map_or(0, |s| s.items().len());
        assert_eq!(stated, 5);
        let strict = DeobfOptions {
            trust_statics: false,
            ..opts()
        };
        let rep = stage_report(p, &facts, &[], &strict).to_json();
        let stated = rep
            .get("assumptions")
            .and_then(|a| a.get("stated"))
            .map_or(0, |s| s.items().len());
        assert_eq!(stated, 4);
    });
}

#[test]
fn a_call_that_cannot_throw_loses_the_catch_edges_of_its_block() {
    with_java(|p| {
        // §8.2 (6), first case, in a try range: the direct call and the re-boxing of its
        // result cannot throw, so the block keeps no catch edge and the handler goes.
        let out = clean_r(p, "Lr/R;", "guarded", "()Ljava/lang/Object;");
        let ir = made_direct(p, &out, "Lr/R;.add");
        assert!(
            calls(p, ir)
                .iter()
                .any(|c| c == "Ljava/lang/Integer;.valueOf"),
            "{}",
            dexrs_ir::print(ir, p.symbols())
        );
        assert!(
            !has_op(ir, |o| matches!(o, Op::Exception { .. })),
            "{}",
            dexrs_ir::print(ir, p.symbols())
        );
    });
}

/// The number of catch edges of the block of the first call to `target` (`class.name`).
fn catches_at_call(p: &Program<'_>, ir: &MethodIr, target: &str) -> usize {
    let s = p.symbols();
    for b in &ir.blocks {
        for &i in &b.insts {
            let Some(Op::Invoke {
                target: dexrs_ir::InvokeTarget::Method(m),
                ..
            }) = ir.inst(i).map(|x| x.op)
            else {
                continue;
            };
            let Some(sym) = s.get_method(m) else { continue };
            let name = format!(
                "{}.{}",
                s.type_desc(sym.class),
                s.get_string(sym.name).unwrap_or("")
            );
            if name == target {
                return b.catches.len();
            }
        }
    }
    panic!("no call to {target}: {}", dexrs_ir::print(ir, p.symbols()))
}

#[test]
fn what_the_target_initialises_names_and_throws_decides_condition_6() {
    with_java(|p| {
        // §8.2 (6), first case, and §7.1 (c): `Boom`'s initialisation fails. `Method.invoke`
        // initialises the target's class itself and throws the error unwrapped, as the direct
        // call does, so the call is made direct; the error still reaches the handlers of the
        // call's block (`catch (Throwable t)`), which therefore keeps its catch edge.
        let out = clean_r(p, "Lr/R;", "initFails", "()Ljava/lang/String;");
        let ir = made_direct(p, &out, "Lr/Boom;.f");
        assert!(
            catches_at_call(p, ir, "Lr/Boom;.f") > 0,
            "{}",
            dexrs_ir::print(ir, p.symbols())
        );
        // A target whose evaluated path starts that initialisation: the error is thrown inside
        // the target, which `Method.invoke` wraps and the direct call would not.
        let out = clean_r(p, "Lr/R;", "initFailsInside", "()I");
        stays(p, &out, "deindirect-throws");
        // A target that names `Base64` (API 26) at min-sdk 21: an older device throws a
        // linkage error inside the target, which `Method.invoke` wraps.
        let out = clean_r(p, "Lr/R;", "apiLevel", "()Ljava/lang/String;");
        stays(p, &out, "deindirect-throws");
        // At min-sdk 26 the member is on every device: the first case holds, and the direct
        // call, which has no effect, goes with its lookup (§7.3).
        let o26 = DeobfOptions {
            min_sdk: 26,
            ..opts()
        };
        let (_, out) = clean_with(
            p,
            &EvalFacts::new(),
            &o26,
            "Lr/R;",
            "apiLevel",
            "()Ljava/lang/String;",
            50_000_000,
        );
        let (ir, _) = cleaned(&out);
        assert!(!reflective(p, ir), "{}", dexrs_ir::print(ir, p.symbols()));
        // §8.2 (4): a peeled layer's inner argument array of primitives is no `Object[]`; the
        // outer `Method.invoke` throws `IllegalArgumentException`.
        let out = clean_r(p, "Lr/R;", "peelPrimitive", "()Ljava/lang/String;");
        stays(p, &out, "deindirect-args");
        // §8.2 (6), second case: a program target may throw a checked exception it does not
        // declare, which the `IOException` handler would catch from the direct call while the
        // original rethrows it past that handler.
        let out = clean_r(p, "Lr/R;", "sneakyCaller", "(Z)Ljava/lang/String;");
        stays(p, &out, "deindirect-throws");
    });
}

/// A JVM helper whose every call is an infrastructure failure.
struct FailingHelper(dexrs_plugin::JdkIdentity);

impl dexrs_plugin::JdkOracle for FailingHelper {
    fn identity(&self) -> &dexrs_plugin::JdkIdentity {
        &self.0
    }

    fn call(
        &self,
        _req: &dexrs_plugin::JdkRequest,
    ) -> Result<dexrs_plugin::JdkReply, dexrs_plugin::JdkFailure> {
        Err(dexrs_plugin::JdkFailure::new("the helper crashed"))
    }
}

#[test]
fn a_helper_failure_stops_the_method_with_fatal() {
    with_java(|p| {
        // §3.4: an infrastructure failure of the helper is never "not folded".
        let m = method(p, "Lr/R;", "big", "()Ljava/lang/String;");
        let ir = dexrs_lift::lift_method(p, m, &mut Fuel::new(5_000_000)).unwrap();
        let lift = |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
            let mut own = Fuel::new(5_000_000);
            let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
            fuel.consume(5_000_000 - own.remaining()).ok()?;
            ir
        };
        let helper = FailingHelper(dexrs_plugin::JdkIdentity {
            vendor: "test".into(),
            version: "0".into(),
        });
        let out = dexrs_deobf::clean_method_with(
            p,
            &EvalFacts::new(),
            &ir,
            &opts(),
            &lift,
            Some(&helper),
            &mut Fuel::new(10_000_000),
        );
        assert!(matches!(out, StageOutcome::Fatal(_)), "{out:?}");
        // Without a helper the same method is only not folded (helper-absent).
        let out = clean_method(
            p,
            &EvalFacts::new(),
            &ir,
            &opts(),
            &lift,
            &mut Fuel::new(10_000_000),
        );
        assert!(!matches!(out, StageOutcome::Fatal(_)), "{out:?}");
    });
}
