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
    ClassFacts, DeobfOptions, EvalFacts, FRAMEWORK_INIT_KEY, Flow, clean_method, method_notes,
    stage_report,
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

/// The generated class `s.G`:
///
/// - `tableLengths()I`: [`SITES`] reads of `S.TABLE`'s length, summed;
/// - `tableHashes()V`: [`SITES`] discarded `Arrays.hashCode(S.TABLE)` calls;
/// - `tableArgs()I`: [`REPLAYS`] calls `S.isTable(S.TABLE)`, summed;
/// - `wide(I)V`: a switch of [`WIDE_CASES`] cases, each an unused read of `C.f` (whose class
///   is not init-pure, so no read may go and none dominates another).
fn generated() -> String {
    use std::fmt::Write as _;
    let mut g = String::from(
        ".class public final Ls/G;\n.super Ljava/lang/Object;\n.source \"G.java\"\n\n",
    );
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
    let m = method(p, class, name, desc);
    let ir = dexrs_lift::lift_method(p, m, &mut Fuel::new(50_000_000)).unwrap();
    let lift = |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    };
    let mut budget = Fuel::new(fuel);
    let out = clean_method(p, facts, &ir, &opts(), &lift, &mut budget);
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
        let out = clean(p, &facts, "name", "()Ljava/lang/String;");
        let (ir, r) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::string("nm")));
        assert_eq!(
            method_notes(r, &opts()),
            vec!["dex-rs deobf: 1 folds; strings: \"nm\"".into()] as Vec<Box<str>>
        );
        // A read that may run during S's initialisation: refused, clinit-order.
        let name = method(p, "Ls/S;", "name", "()Ljava/lang/String;");
        let mut during = s_facts(p, &[name]);
        during.insert_static(field(p, "Ls/S;", "NAME"), s, WireValue::string("nm"));
        let out = clean(p, &during, "name", "()Ljava/lang/String;");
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
fn an_instance_string_folds_and_its_read_stays() {
    with_program(|p| {
        let mut facts = EvalFacts::new();
        facts.insert_instance_string(
            field(p, "Ls/T;", "tag"),
            "tagged".encode_utf16().collect::<Vec<_>>(),
        );
        let (_, out) = clean_with(
            p,
            &facts,
            &opts(),
            "Ls/S;",
            "field",
            "(Ls/T;)Ljava/lang/String;",
            10_000_000,
        );
        let (ir, _) = cleaned(&out);
        assert_eq!(returned(p, ir), Some(WireValue::string("tagged")));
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
        let (out, _) = clean_used(p, &facts, "Ls/G;", "tableArgs", "()I", REPLAYS as u64 * n);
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
